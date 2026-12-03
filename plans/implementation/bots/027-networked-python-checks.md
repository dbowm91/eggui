# Bots M027 — Networked Python checks

Status: **closed** (2026-12-03), implemented at `efb5ee6`, `74b2b52` and
`4bcc9f7` and qualified on a real VM at `ba23fff`/`dec976e`; closure record at
[plans/closure/bots/027-status.md](../../closure/bots/027-status.md). Schema 62
(additive). Checks run in their own `docker.io/library/python:3.12-slim` image,
not the coding image, which ships no interpreter.
Repository baseline `cc0b7a4`, clean tree.

Source roadmap: [bots-roadmap](../subsystems/bots-roadmap.md).
Applicable ADRs: ADR-0039 decisions 2–3;
[ADR-0019](../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (a check is
not a wake and spends no tokens); [ADR-0018](../adrs/ADR-0018-own-vm-runtime-helper.md)
(the VM runtime).
Process: [planning process](../003-planning-process.md) §2.

Primary class: capability — the check surface gains a language and egress.

## 1. Objective

Let a check be a Python script that can reach the network, so a watcher is ordinary
code: fetch a page or an API, compare against the last result, and wake the bot only
when the condition matches. Keep the existing shell checks working unchanged.

The existing check mechanism is the right host for this. It already runs one script
per check in a dedicated workspace, claims before running, stores a bounded result
with an exit code and digest, evaluates `nonzero`/`changed`/`always`, and
enqueues a wake only on a match (`crates/eggui-server/src/bots/checks.rs`,
`architecture/bots.md:666`). What it cannot do is read anything outside the VM.

## 2. Readiness and dependencies

- **Hard:** ADR-0039 decisions 2–3 accepted.
- **Interface:** the check workspace image, `localhost/codegg-coding:0.1.0`, which
  already ships Python 3, Node 22, git and curl
  (`runtime/eggui-coding-image/README.md:34`, `:57`, `:181`).
- **Operational:** the owner's server and data directory are not used by the tests;
  a real-VM qualification runs on alternate ports and a throwaway data directory.

## 3. Inspected current-state evidence

- `crates/eggui-server/src/coding/check_runner.rs` documents "an offline coding
  VM", fixes `CHECK_SCRIPT_SUFFIX = ".sh"`, validates `checks/<name>.sh` and calls
  `run_check_once`.
- `crates/eggui-server/src/coding/supervisor.rs:1178`–`1184` states the launch is
  "deliberately narrower than a coding start": the workspace image, the workspace
  root/home only, `NetworkMode::None`, no seed directory, and an environment of
  exactly `HOME`, `PATH` and `LANG`.
- `bot_checks` columns: `id, bot_id, name, script_path, interval_seconds,
  condition, state, next_run_at_ms, last_run_at_ms, last_exit_code,
  last_output_digest, consecutive_failures, created_at_ms, updated_at_ms`.
- The five-minute pass runs at most two due checks per pass
  (`bots/checks.rs`, `run_due` and `CHECKS_PER_PASS`).
- `bot_check` derives the script path from the check id; the model never supplies
  a path (`architecture/bots.md:682`).
- The offline boundary is asserted in `coding/check_runner_tests.rs:175`.

## 4. Invariants and non-goals

**Invariants.** A check is still not a wake and spends no tokens. One check runs in
its own workspace, one at a time, claimed before it starts. The script path is
derived, never model-supplied. Output stays bounded (2 KiB stored excerpt, 64 KiB
per stream). A check's harness effect is still a wake; side effects are limited to
what the script does on the network. No provider credential is present in the VM.
A paused or retired bot's checks do not run.

**Non-goals.** Tool calls from the script (M028). A UI for editing scripts. JS
execution. Changing the wake queue, budgets or coalescing. Letting the model choose
a host path. Installing packages from the network during a run. Making the check a
full coding workspace.

## 5. Expected changes

**Storage — migration 0062 (additive).**

    ALTER TABLE bot_checks ADD COLUMN language TEXT NOT NULL DEFAULT 'sh'
      CHECK(language IN ('sh','python'));
    ALTER TABLE bot_checks ADD COLUMN network TEXT NOT NULL DEFAULT 'none'
      CHECK(network IN ('none','nat'));

Existing rows read `sh`/`none`. New rows are inserted with `python`/`nat`
unless the caller says otherwise, so the default changes for new work without
silently widening stored scripts.

**Server.** `bot_check` accepts optional `language` and `network`; the derived
path becomes `checks/<id>.py` or `checks/<id>.sh`; `validate_script_path`
checks the extension against the language. `run_due` passes the mode through.
`run_check_once` gains a `NetworkMode` parameter and keeps the rest of the
launch unchanged.

**Runner.** The wrapper spawns `python3 -I <path>` for Python and keeps
`/bin/sh -lc <path>` for shell. The marker directory, exit file, stream caps and
digest are unchanged.

**Web.** The check panel shows the language and whether network is on; no new route
or editor.

**Docs.** `architecture/bots.md` "Bot checks" and the security-boundary sentence.

## 6. Ordered work packages

**WP1 — Schema and store.** Migration 0062, `BotCheck` fields, insert/patch
plumbing, default rules for new rows. Acceptance: an old row reads `sh`/`none`;
a new row defaults to `python`/`nat`; the store round-trips both.

**WP2 — Tool and validation.** `bot_check` arguments, path derivation and
extension validation, interval floor unchanged (300 s). Acceptance: a Python check
writes `checks/<id>.py` and cannot name another path; an unknown language is
refused with a sentence.

**WP3 — Runner and launch.** `check_runner::run` takes the language;
`run_check_once` takes the network mode. Acceptance: the runtime helper receives
`--network nat` or `none`; the environment is still exactly `HOME`, `PATH`,
`LANG`; the script type is chosen by the stored language.

**WP4 — Tests, docs and qualification.** Unit tests for the spec and path; a
fixture-runner test for both languages; a real-VM qualification with a page served
from the host on an alternate port, recorded in the closure.

## 7. Crash, cancel, error and concurrency semantics

The claim-before-run rule is unchanged, so a crash cannot double-run a check. A
timeout records `timeout` and increments `consecutive_failures` as today. A
Python traceback is bounded stderr, not a run failure. The two-per-pass cap still
bounds concurrency; this plan does not raise it (M028 revisits it). A workspace cap
full defers the check and records one skipped attempt.

## 8. Migration and compatibility

Migration 0062 is additive; no row changes language or gains egress. The old
`.sh` checks keep running through the shell branch. A downgrade is not supported;
the columns are nullable-free with defaults, so an older binary that does not select
them still reads the table.

## 9. Tests

- Store: migration, defaults, round-trip.
- Tool: path derivation for both languages, refusal of a mismatched extension,
  interval bounds.
- Runner: the network mode reaches the helper; the environment stays minimal; the
  Python branch runs a script that prints and exits non-zero.
- Check evaluation: `changed` on a Python check uses the stdout digest;
  `nonzero` uses the exit code; `always` wakes.
- Fixture: a watcher that fetches a page, compares a marker and wakes only on a
  change.
- Real VM (operational, not the automated gate): `python3 --version` in the check
  workspace; a fetch of a page served on `0.0.0.0:<port>`; the same check with
  `network = none` fails to connect and records a quiet run.

## 10. Verification commands (planned)

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test -p eggui-store -- --test-threads=1
    cargo test -p eggui-server -- --test-threads=1
    cargo run -q -p eggui-core --bin client-api-schema
    npm --prefix web run check

## 11. Docs

`architecture/bots.md`: the check section gains language, network mode, the
defaults and the reason the offline mode remains available. The security section
states what the VM still cannot reach: provider credentials, the host filesystem
outside the workspace, and the server process.

## 12. Acceptance

1. Migration 0062 applies to a schema-61 database; existing checks read
   `sh`/`none` and still run.
2. A new check defaults to `python`/`nat` and runs `python3 -I` over its
   derived path.
3. A Python check fetches a page, compares a marker and wakes only on a change.
4. The same check with `network = none` cannot connect and records a quiet run.
5. The environment in the VM is exactly `HOME`, `PATH`, `LANG`; no provider
   variable is present.
6. Caps and the two-per-pass bound are unchanged.
7. Every command in §10 passes; the real-VM qualification is recorded with its
   output.

## 13. Stop conditions

Stop if the coding image does not actually expose `python3` (the README says it
does; verify before WP3); if the helper cannot pass `--network nat` for a check
workspace without widening the coding launch; or if a reviewer reintroduces an
allowlist for watcher URLs — a watcher's URL is its source code, and ADR-0039
removed the list.

## 14. Closure and handoff

Closure needs the implementation commit, the migration id, the requirements matrix,
the commands and results, the real-VM evidence, and a note that the check remains a
non-token-spending path. M028 depends on this plan; do not start it before WP3 is
green.
