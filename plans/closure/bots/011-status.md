# Bots M011 — Bot checks: closure record

Status: **closed**, 2026-11-14. A bot can turn a repeated “check this” into a
deterministic script it owns; EggUI runs it in an offline check VM on an interval,
stores the exit code, a digest and a bounded excerpt, and enqueues a wake only when
a `nonzero`, `changed` or `always` condition matches. The check makes no model call;
only the wake run is charged. Schema 33.

Plan: [011-bot-checks](../../implementation/bots/011-bot-checks.md).
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
ADRs: [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md).

## What changed

| Area | Change |
|---|---|
| Storage | Schema 33: `coding_workspaces.kind` (`coding` \| `check`), `bot_checks`, `bot_check_runs`, `bot_check_workspaces`; interval 300–86,400 s, condition `nonzero`/`changed`/`always`, state `active`/`paused`. |
| Workspace | One check workspace per bot, created lazily with `kind='check'`, `conversation_id NULL`, title `Checks · <name>`. It counts against the workspace cap; a create without a free slot is refused rather than evicting a running coding workspace. The coding manager lists only `kind='coding'`. |
| Runner | `WorkspaceSupervisor::run_check_once` builds a one-shot `RunSpec` with the workspace image, `NetworkMode::None`, `seed_dir: None`, `user: root` and only `HOME=/workspace`, `PATH`, `LANG` — no provider descriptor or variables. The wrapper runs `/bin/sh -lc` over `checks/<id>.sh` and writes `$?`, stdout and stderr to `/workspace/.eggui-check/`; the helper passes guest exit codes through. Output is read bounded (64 KiB per stream), sanitized, digested (SHA-256 over stdout + NUL + stderr). A timeout stops the helper and records `timed_out`. |
| Service | `bots/checks.rs`: create/update/list/delete/run-now, the due pass (at most two per five-minute pass), the condition evaluation, the first-failure rule, skipped Busy/cap runs, and the wake enqueue. A check is claimed by advancing `next_run_at_ms` before it starts. `run_now` uses the same single-check path and runs immediately. |
| Wake | The existing `notification` trigger with `Check "<name>" matched: exit <code> · <excerpt> · run <id>`; a failed run wakes only on the first consecutive failure. Coalescing, the daily ceiling and the idle backoff apply unchanged. |
| Tool | `bot_check` is advertised only in bot runs: `create|update|list|pause|resume|delete|run_now` with `name`, `script` (≤ 32 KiB), `interval_seconds`, `condition`, `check_id`. The server derives the script path; the model never supplies one. |
| Routes | `GET/POST /api/v1/bots/{id}/checks`, `PATCH/DELETE …/checks/{check_id}`, `POST …/checks/{check_id}/run` (runs immediately, 202), `GET …/checks/{check_id}/runs`. Errors: `bot_check_not_found`, `invalid_bot_check`, `bot_check_busy`, `check_workspace_unavailable`, `coding_unavailable`. |
| Web | A Checks panel in Settings Bots: state, interval, condition, last run outcome/exit, next run, digest, a bounded excerpt, Run now/Pause/Resume/Delete, and a read-only script preview with Copy. |
| Lifecycle | Paused or retired bots do not run scheduled checks (an explicit owner Run now still does). Deleting the bot deletes its checks, runs, mapping and check workspace. |

## Evidence

### Final line gates

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | **891 passed**: core 14, integrations 27, server 666, store 184 |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | **831 passed** (68 files) |
| `npm --prefix web run build` | built |
| `npm --prefix web run test:e2e -- bots.spec.ts` | **9 passed** (4 M001–M004 + 4 M007–M010 + the M011 check gate), screenshot 14 |

### Tests added

Store: create/list/update/pause/delete, unique `(bot_id,name)`, due only for active
bots, claim exclusivity, run insert/finish/list and the summary, wake-link backfill,
interrupted-run recovery, bot-delete cascade, workspace kind default/check round-trip,
schema 32→33 on a populated database.

Runner: path validation (absolute/`..`/wrong prefix refused), the wrapper command,
marker parsing, digest, bound and sanitize, timeout/busy mapping, the fixture
selection, `ensure_check_workspace` idempotence, title and cap.

Service and tool: 16 service tests and 2 tool tests — quiet no wake, nonzero match
with the reason, first `changed` run wakes and unchanged does not, `always`, first
failure wakes and the second does not, paused/retired, Busy/cap skipped, routes and
payloads, bot delete removes the workspace and rows.

Web: 10 panel tests — list, empty, pause/resume, delete confirm, run-now POST before
reload, failed-run sentence, script preview/copy, error/retry.

### Browser gate

`a check runs deterministically and wakes the bot only on a match` binds a model,
creates a failing check through the owner route, runs it, waits for the `matched`
run with exit 1 and a wake id, asserts a `notification` wake whose reason contains
`Check "Feed"`, opens Settings and asserts the panel's last run, exit, excerpt and
script preview, then creates a quiet check and asserts `quiet` with no wake.
Screenshot: `screenshots/14-bot-check-panel.png`.

### Live VM qualification

Against the real server with the coding kernel (no fixture runner), a throwaway bot
created a check with `echo live; exit 0` (`always`) and ran it: **12.3 s**, exit 0,
output `live`, outcome `matched`, a wake enqueued, and the bot delete returned 204
with the check workspace cleaned up. This is the one-shot offline VM path end to end.

## Requirements to evidence

| Acceptance criterion (§12) | Evidence |
|---|---|
| Create/update/pause/resume/delete a check with a script, 5 min–24 h interval and a condition; the owner can see and manage it. | Store and service tests; the `bot_check` tool tests; the owner routes; the browser gate's panel. |
| A due check runs deterministically in the offline check VM with no provider descriptor and no network, makes no model call, and stores exit/digest/excerpt. | The runner's boundary test (offline, minimal env, no seed), the live VM run, and the service tests; the check makes no provider call by construction. |
| A match enqueues exactly one wake with the result; a quiet run enqueues none; repeated failures do not storm. | Service tests (matched/quiet/changed/always, first-failure) and the browser gate (matched wake; quiet no wake). |
| A check cannot reach the host, the network or provider credentials; the path is derived; output is bounded. | `run_check_once` spec (`NetworkMode::None`, no provider env, `seed_dir: None`), `validate_script_path`, bounded reads/digest, and the store's `checks/<id>.sh` enforcement. |
| A restart or crash never duplicates or loses a check run; paused/retired checks do not run; deleting the bot removes checks, runs and the workspace. | The claim-before-run, interrupted-run recovery, paused/retired service tests, and the bot-delete test plus the live 204 cleanup. |
| The check workspace never evicts a running coding workspace; the cap defers cleanly. | `ensure_check_workspace`'s cap check and the Busy/cap skipped-run tests; the coding manager filters `kind='check'`. |
| All gates pass. | The table above. |

## Known limits and deviations

- The real VM is a live qualification, not a CI gate: the browser gate uses the
  test-fixtures runner (enabled only by `--features test-fixtures` plus
  `EGGUI_TEST_CHECK_RUNNER=fixture`). A host without the coding runtime records a
  failed run and wakes only on the first failure.
- The check uses the workspace image (`node:22-bookworm-slim`), not the CodeGG agent
  image; a shell check does not need the agent. A future check that needs the agent
  toolchain would need its own image choice.
- A host-side helper failure (exit 64–67) with no wrapper `exit` file is surfaced as
  a non-zero result; output beyond 64 KiB per stream is truncated before hashing.
- The check workspace counts against the 8-workspace cap. Creating a check without a
  free slot is refused; a due run that finds the running cap full records a
  `skipped` run with `workspace_busy` and retries in about a minute.
- An explicit owner Run now on a paused check still runs; only scheduled due runs
  honor pause/retire.
- The first-failure wake reason is `Check "<name>" failed: <message> · run <id>`;
  the plan fixed only the matched format.
