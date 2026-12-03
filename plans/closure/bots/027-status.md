# Bots M027 — closure record

Status: **closed** (2026-12-03). Migration 0062 is additive. Commits: `efb5ee6`
(storage, runner, check surface), `74b2b52` (client contract and panel),
`4bcc9f7` (the check workspace image) and `ba23fff`/`dec976e` (the real-VM
qualification and its shared fixtures).

Plan: [Bots M027](../../implementation/bots/027-networked-python-checks.md).
Decision: [ADR-0039](../../adrs/ADR-0039-networked-scripts-and-broker-mediated-tool-programs.md)
decisions 2–3, accepted 2026-12-03.

## Implementation scope

- **Storage.** `crates/eggui-store/migrations/0062_bot_check_language_network.sql`
  adds `bot_checks.language` (`sh`|`python`, default `sh`) and `bot_checks.network`
  (`none`|`nat`, default `none`); `SCHEMA_VERSION` is 62. Existing rows
  therefore keep shell and no egress. `NewBotCheck`/`BotCheckPatch` carry optional
  modes, and a create that omits them writes `python`/`nat`. The derived path is
  `checks/<id>.sh` or `checks/<id>.py` and is validated against the stored
  language, so a caller still cannot name a path.
- **Runner.** `coding/check_runner.rs` parses the stored strings, validates the
  path against the language, and chooses `/bin/sh -lc` or `python3 -I` in the
  existing marker wrapper. `coding/supervisor.rs` threads the mode into
  `check_run_spec` (`supervisor.rs:2225`); the environment is still exactly
  `HOME`, `PATH`, `LANG`, the user is root, the workspace mount is unchanged,
  and there is no provider descriptor or credential.
- **Check image.** The check VM runs `CHECK_WORKSPACE_IMAGE`
  (`docker.io/library/python:3.12-slim`, `coding/workspace.rs:46`) rather than
  the coding workspace image. The plan assumed the coding image already ships
  Python; it does not, and a Python check in it exited 127 before its first
  line. The two references are separate so a coding image change cannot take
  Python away from checks and a check image cannot change what a coding
  workspace contains.
- **Check surface.** `bots/checks.rs` carries the two fields on `BotCheckView`,
  accepts optional `language`/`network` in `bot_check` create and update, requires a
  new script when the language changes, rewrites the derived path and removes the
  old file. An unknown stored value is a bounded check error, not a panic. The
  `bot_check` tool definition advertises both optional fields with their
  defaults (`main.rs:6662`).
- **Client.** `client_api_dtos.rs` adds `BotCheckLanguage` and `BotCheckNetwork` and
  two required fields on `BotCheck`; schema and generated TypeScript were
  regenerated and contain only those additions. `BotChecksPanel.svelte` shows
  "Python · network on" or "sh · network off".
- **Docs.** `architecture/bots.md:668` covers the modes, the defaults, the check
  image, the remaining isolation and the no-token rule.

## Requirements matrix (plan §12)

| # | Requirement | Evidence |
|---|---|---|
| 1 | Migration 0062 applies to schema 61; old rows read `sh`/`none` and still run | `migration_0062_keeps_existing_checks_shell_and_offline`; store suite 341/341 |
| 2 | New checks default `python`/`nat` and run `python3 -I` | `new_bot_checks_default_to_python_nat_and_derive_paths_by_language`; wrapper test selects the interpreter for both modes |
| 3 | A Python check fetches a page, compares a marker and wakes only on change | `live_python_check_wakes_only_when_the_served_page_changes` on a real VM: the first run matches and wakes, the unchanged page stays quiet with the same digest, a rewritten page matches again. The wake is the store's coalescing open wake, so no second row is opened |
| 4 | The same check with `network = none` cannot connect and records a quiet run | `live_python_check_network_is_bounded_by_the_selected_mode`: the same script under `none` reports `NAT_FAILED URLError <urlopen error [Errno 101] Network is unreachable>`. The quiet run itself is `a_quiet_run_enqueues_no_wake` |
| 5 | The VM environment is exactly `HOME`, `PATH`, `LANG`; no provider variable | `check_run_spec` assertions in `coding/check_runner_tests.rs` |
| 6 | Caps and the two-per-pass bound are unchanged | Existing check tests; no cap constant changed |
| 7 | Every §10 command passes; the real-VM qualification is recorded | Both sections below |

## Commands and results

    cargo fmt --all -- --check                              passed
    cargo clippy --workspace --all-targets -- -D warnings   passed
    cargo test -p eggui-store -- --test-threads=1           341 passed, 0 failed
    cargo test -p eggui-integrations                        47 passed, 0 failed
    cargo test -p eggui-server -- --test-threads=1          1081 passed, 0 failed, 10 ignored (295 s)
    cargo run -q -p eggui-core --bin client-api-schema      exit 0; no diff
    npm --prefix web run check                              0 errors, 0 warnings
    npm --prefix web run test                               1084 passed (109 files)

The six live tests are among the ten ignored; they run on demand with
`-- --ignored --nocapture --test-threads=1 live_` against the installed runtime.

## Real-VM qualification — recorded

macOS 26 on Apple silicon with the installed runtime 0.1.1 (kernel 6.18.56,
vminit 0.54.0). `docker.io/library/python:3.12-slim` is pulled on first use (18.8 s
cold) and served from the image store afterwards.

    EGGUI_LIVE_RUNTIME_DIR="$HOME/.local/share/eggui/coding/runtime" \
      cargo test -p eggui-server --bin eggui -- --ignored --nocapture \
      --test-threads=1 live_

The check-specific cases, as the run printed them:

1. **Interpreter present.** `python3 --version` in the check workspace reports
   `PYTHON_OK 3.12.16`.
2. **Egress on.** With `network = nat` the guest fetches a host-served page at
   `http://192.168.64.1:<port>/marker` and reports `NAT_OK`. `192.168.64.1` is the
   VM's NAT gateway, which is this host; the guest has no other route.
3. **Egress off.** The same script with `network = none` reports
   `NAT_FAILED URLError <urlopen error [Errno 101] Network is unreachable>`.
4. **Wake on change.** A Python check with condition `changed` runs through
   `run_now` and the real store: `matched` with one wake on the first run,
   `quiet` with the same digest on the unchanged page, `matched` again after the
   page is rewritten. Three runs took 2.36 s in total.

The host server is a `python3 -m http.server` child. An in-process listener inside
the unsigned test binary is refused by the macOS application firewall, so the
system interpreter serves the page.

## Divergences

- **Checks run in their own image.** The plan states the coding image already
  ships Python 3 and makes the change "two columns, a spawn and the launch mode".
  The qualification found `node:22-bookworm-slim` has no interpreter at all
  (`/bin/sh: 1: python3: not found`, exit 127), which the fixture runner could not
  show because it never starts a VM. `CHECK_WORKSPACE_IMAGE` was added as a
  separate constant instead of changing `WORKSPACE_IMAGE`, so coding workspaces
  keep their toolchain and checks get an interpreter without sharing a tag. The
  isolation assertions are unchanged apart from the image they name.
- `run` and `run_check_once` accept the stored `&str` values and parse them
  inside the runner instead of taking typed enums at the boundary. Validation
  still happens before any VM start, and unknown values are typed failures.
- The migration dispatcher treats a database that already has both columns (a
  replayed fixture with a rewound `user_version`) as complete. A manually
  half-migrated schema is not covered.
- The old six-argument `create_check` helper remains test-only, pinning legacy
  fixtures to `sh`/`none`; production paths use the mode-aware helper.
- The plan's real-VM cases were classed "operational, not the automated gate". They
  are now ignored tests, so they stay out of the default gate but are reproducible
  with one command.

## Known risks

- Changing a check's language requires a new script and rewrites the derived
  path; the previous file is removed after the row update.
- A stored mode is validated on every run, so a corrupted row fails the run with
  a bounded sentence instead of executing with an unexpected mode.
- The check image is pulled on first use. A host that cannot pull it records the
  runner's coded failure and wakes once, like any other runtime failure.

## Recommendation

Closed. Code, storage, client, every automated gate and all three real-VM cases
are recorded above.
