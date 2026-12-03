# Bots M027 — closure record

Status: **conditionally closed**, with the real-VM network qualification not run
and stated below.

Implemented on 2026-12-03. Migration 0062 is additive. Commits:
`efb5ee6` (storage, runner, check surface) and `74b2b52` (client contract and
panel).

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
- **Docs.** `architecture/bots.md:668` covers the modes, the defaults, the
  remaining isolation and the no-token rule.

## Requirements matrix (plan §12)

| # | Requirement | Evidence |
|---|---|---|
| 1 | Migration 0062 applies to schema 61; old rows read `sh`/`none` and still run | `migration_0062_keeps_existing_checks_shell_and_offline`; store suite 337/337 |
| 2 | New checks default `python`/`nat` and run `python3 -I` | `new_bot_checks_default_to_python_nat_and_derive_paths_by_language`; wrapper test selects the interpreter for both modes |
| 3 | A Python check fetches a page, compares a marker and wakes only on change | **Not run on a real VM** (see below); the fixture path exercises wake/quiet evaluation but not Python or egress |
| 4 | The same check with `network = none` cannot connect and records a quiet run | **Not run on a real VM** |
| 5 | The VM environment is exactly `HOME`, `PATH`, `LANG`; no provider variable | `check_run_spec` assertions in `coding/check_runner_tests.rs` |
| 6 | Caps and the two-per-pass bound are unchanged | Existing check tests; no cap constant changed |
| 7 | Every §10 command passes; the real-VM qualification is recorded | Commands pass; the real-VM part is the outstanding item below |

## Commands and results

    cargo fmt --all -- --check                            passed
    cargo clippy -p eggui-server --all-targets -- -D warnings   passed (workspace clippy also passed)
    cargo test -p eggui-store -- --test-threads=1         337 passed, 0 failed
    cargo test -p eggui-server coding:: -- --test-threads=1    141 passed, 2 ignored
    cargo test -p eggui-server bots::checks -- --test-threads=1    17 passed
    cargo test -p eggui-server -- --test-threads=1        1054 passed, 0 failed, 6 ignored (286 s)
    cargo run -q -p eggui-core --bin client-api-schema    exit 0; only the expected schema and TS files changed
    npm --prefix web run check                            0 errors, 0 warnings
    npm --prefix web run test                             1084 passed (109 files)

## Real-VM qualification — not run

The plan classifies §9's real-VM cases as operational, not part of the
automated gate, and this pass did not start a coding VM. Outstanding:

1. `python3 --version` inside a check workspace.
2. A check with `network = nat` fetching a page served on the host and waking on a
   marker change.
3. The same check with `network = none` failing to connect and recording a quiet
   run.

The end-to-end harness still sets `EGGUI_TEST_CHECK_RUNNER=fixture`, so it
proves dispatch, not guest execution. Until 1–3 are recorded, this plan stays
conditionally closed; M028 is not blocked by them because it depends on the
runner interface, which is implemented and tested.

## Divergences

- `run` and `run_check_once` accept the stored `&str` values and parse them
  inside the runner instead of taking typed enums at the boundary. Validation
  still happens before any VM start, and unknown values are typed failures.
- The migration dispatcher treats a database that already has both columns (a
  replayed fixture with a rewound `user_version`) as complete. A manually
  half-migrated schema is not covered.
- The old six-argument `create_check` helper remains test-only, pinning legacy
  fixtures to `sh`/`none`; production paths use the mode-aware helper.

## Known risks

- Changing a check's language requires a new script and rewrites the derived
  path; the previous file is removed after the row update.
- A stored mode is validated on every run, so a corrupted row fails the run with
  a bounded sentence instead of executing with an unexpected mode.

## Recommendation

Conditionally closed. Code, storage, client and automated gates are complete;
the three real-VM checks above remain the only outstanding evidence.
