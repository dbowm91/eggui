# Bots M011 — Bot checks: deterministic scripts that wake the bot only when they matter

Status: **closed**, 2026-11-14 — see [the closure record](../../closure/bots/011-status.md). Post-line capability, independent of M005/M006.

Repository baseline: `1ddadd3` with the uncommitted Bots M001–M010 working tree, the
QOL changes (Eggbot default) and the wake-pacing change (schema 32, cap 288 and the
idle backoff). Preserve all of it; this plan is additive and takes schema 33.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md). Applicable ADRs:
[ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md) (the VM sandbox),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (bots),
[ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md) (the Agents Rule of
Two and the capability boundary). Process: [planning process](../../003-planning-process.md) §5.

Primary class: capability with a security boundary.

## 1. Objective

Let a bot turn a repeated “check this” into a deterministic script it owns, run by
EggUI on a schedule in an offline check VM, and wake the bot **only when the result
matters** — a non-zero exit, changed output, or an explicit heartbeat. The check
itself makes no model call; the only model call is the wake it enqueues, which
carries the check's name, exit code and a bounded excerpt. A bot with nothing to do
stays quiet; a bot with a real signal wakes with the evidence.

## 2. Readiness and dependencies

HARD: Bots M003 (the wake queue and `bot_schedule_wake`), M007 (metering of the wake
run), M009 (the five-minute bot maintenance pass and lease/watchdog), M010 (the
explicit model binding), Coding M002/M003 (the workspace supervisor, the pinned
image and the VM runtime). The bot delete route (M001/M010) must remove checks.

INTERFACE: `bots::maintain` (the five-minute pass, `bots/mod.rs`); the wake queue
`enqueue_bot_wake` and `enqueue_for_conversation` (`bots/wakes.rs`); the wake trigger
CHECK already accepts `notification` (`migrations/0028_bot_wakes.sql`); the coding
workspace row (`coding_workspaces`, `conversation_id` nullable, `title`, `root_path`,
`home_path`); `RuntimeManager::run`/`RunSpec` (`coding/runtime_manager.rs`) and the
offline network mapping (`coding/host.rs`, `CodingNetwork::Offline` →
`NetworkMode::None`); the tool availability matrix (`ToolAvailability`,
`run_tool_definitions` in `main.rs`); the bot delete route (`bots::delete_bot`).

SOFT: M005 (grants) may later gate check creation for owners who want approvals; this
plan treats a check as an extension of the existing coding capability inside the VM.
M006 (CodeGG events) could later replace the poll with a finished-job event; this
plan is self-contained and does not depend on it.

OPERATIONAL: a real kernel/VM for the live qualification; a fixture check runner for
the browser gate; a bot with a model binding (for the wake); a check script that
exits non-zero, one that changes output, and one that stays quiet.

## 3. Inspected current-state evidence

- Neither bot runs nor scheduled-task runs have a shell/exec tool. `build_software`
  is a CodeGG agent turn, not a command runner (`main.rs`, the tool definitions and
  `handle_build_software`). Every scheduled task ends in `begin_run` +
  `spawn_dispatch_run` (`scheduled_tasks.rs`), so there is no deterministic path.
- The coding VM persists files (`coding/workspace.rs`: root dir plus `home.ext4`)
  but not processes: dropping stdin stops the helper (`coding/supervisor.rs`). Idle
  stop is 15 minutes; warm boot is ~1.98 s; defaults are 2 vCPU / 2 GiB; the running
  cap is 2 and the total cap is 8.
- The CodeGG host launch is fixed at `codegg host --stdio` and injects the provider
  descriptor (`coding/host.rs`, `coding/mod.rs`). `RuntimeManager::run` with a
  `RunSpec.command` can boot the VM with a one-shot command, but no caller passes
  arbitrary argv today.
- The wake trigger CHECK already includes `notification` (`0028_bot_wakes.sql`).
  `enqueue_for_conversation` uses it for task/notification events, and
  `enqueue_bot_wake` coalesces into the open wake, merges the reason and enforces
  the daily cap. The brief renders `Trigger:` and `Reason:` (`bots/brief.rs`).
- The five-minute bot pass (`bots::maintain`, M009) already owns lease watchdog,
  compaction and dreaming; it is the natural cadence for due checks.
- `bot_checks` and a check workspace do not exist: no table, route or tool.
- CodeGG's embedded host protocol is turn-only; the daemon's deterministic shell
  jobs and `BackgroundJobCompleted` events are not reachable from EggUI (survey,
  pinned `1ca8f7b01`). The M006 finished-job event does not exist.

## 4. Invariants and non-goals

Invariants:

- A check runs **only** in the bot's dedicated check workspace, from a script path
  derived from the check id. The model never supplies a path; a name is a validated
  slug. No host path, no `..`, no absolute path, no symlink escape.
- The check VM runs **offline** (`NetworkMode::None`) with **no provider
  descriptor**, no provider credentials in its environment, and only the workspace
  root/home mounted. The script cannot reach the network, the host, or a provider.
- Output is bounded: a stored excerpt (≤ 2 KiB), a digest over stdout+stderr, and a
  wake reason (≤ 2,000 chars) that names the check, the exit code and a truncated
  excerpt. The full output never enters the brief; a script that needs more writes a
  file in its workspace.
- The condition is deterministic: `nonzero` (exit ≠ 0), `changed` (digest differs
  from the last run; the first run counts as changed), `always` (heartbeat). A
  `quiet` run enqueues nothing.
- A run is claimed by advancing `next_run_at_ms` before it starts, so a crash cannot
  double-run it. At most one run per check at a time; at most two checks per
  five-minute pass.
- A wake is enqueued only on a match, through the existing `notification` trigger;
  the wake row records the check run id. Coalescing, the daily cap and the idle
  backoff apply unchanged.
- A failed run (spawn error, timeout, non-zero exit under `changed`/`always`?) wakes
  only on the **first** consecutive failure; further consecutive failures are
  recorded without a wake until the check recovers and fails again.
- A paused or retired bot's checks do not run. Resuming the bot makes them due.
- Deleting the bot deletes its checks, runs and check workspace. Deleting a check
  cancels its in-flight run and removes its rows.
- The check workspace never evicts a running coding workspace; if the running cap is
  full, the check defers to the next pass. It may use the existing LRU idle-stop
  policy for an idle workspace.
- The check makes **no model call** and charges no tokens; only the wake run is
  charged (M007).

Non-goals: host-side script execution; network access from checks; a general cron
syntax (an interval plus an optional daily window is enough); a general job runner;
replacing scheduled tasks; CodeGG job delegation (M006); an owner-only check without
a bot; an in-app script IDE; a per-check token budget (the check has no model).

## 5. Expected changes

Storage (schema 33):

```sql
ALTER TABLE coding_workspaces ADD COLUMN kind TEXT NOT NULL DEFAULT 'coding'
  CHECK(kind IN ('coding','check'));

CREATE TABLE bot_checks (
  id TEXT PRIMARY KEY,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 60),
  script_path TEXT NOT NULL,          -- relative, derived: checks/<id>.sh
  interval_seconds INTEGER NOT NULL CHECK(interval_seconds BETWEEN 300 AND 86400),
  condition TEXT NOT NULL CHECK(condition IN ('nonzero','changed','always')),
  state TEXT NOT NULL DEFAULT 'active' CHECK(state IN ('active','paused')),
  next_run_at_ms INTEGER,
  last_run_at_ms INTEGER,
  last_exit_code INTEGER,
  last_output_digest TEXT,
  consecutive_failures INTEGER NOT NULL DEFAULT 0,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  UNIQUE(bot_id, name)
);
CREATE INDEX bot_checks_due ON bot_checks(state, next_run_at_ms);

CREATE TABLE bot_check_runs (
  id TEXT PRIMARY KEY,
  check_id TEXT NOT NULL REFERENCES bot_checks(id) ON DELETE CASCADE,
  started_at_ms INTEGER NOT NULL,
  finished_at_ms INTEGER,
  exit_code INTEGER,
  output_digest TEXT,
  output_excerpt TEXT,
  outcome TEXT NOT NULL CHECK(outcome IN ('matched','quiet','failed','skipped')),
  wake_id TEXT REFERENCES bot_wakes(id) ON DELETE SET NULL,
  error_code TEXT,
  error_message TEXT
);
CREATE INDEX bot_check_runs_check ON bot_check_runs(check_id, started_at_ms);

CREATE TABLE bot_check_workspaces (
  bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
  workspace_id TEXT NOT NULL REFERENCES coding_workspaces(id) ON DELETE CASCADE,
  created_at_ms INTEGER NOT NULL
);
```

Server:

- `bots/checks.rs`: create/update/list/pause/resume/delete/run-now, the due query,
  the condition evaluation, the digest, the failure transition, and the wake enqueue.
- `coding/check_runner.rs`: `run_once(workspace, script_path, timeout)` using a
  `RunSpec` with the workspace image (`WORKSPACE_IMAGE`, the same base the coding
  workspace boots), the workspace root/home, `NetworkMode::None`, a
  minimal env (`HOME`, `PATH`, `LANG`) and **no provider variables**. The runner
  returns the exit code, stdout/stderr (bounded) and a digest. If the helper does not
  surface the exit code, the wrapper writes `$?` and the bounded output to
  `/workspace/.eggui-check/` and the host reads them from `root_path` after the VM
  exits; the plan prefers the native exit status if it is available.
- Creating the first check requires the coding runtime and a free workspace slot;
  without either the tool returns `coding_unavailable` or
  `check_workspace_unavailable` and creates nothing.
- `bots::maintain` gains a check pass: due checks for `active` bots, at most two per
  pass, each claimed by `UPDATE ... WHERE id=? AND next_run_at_ms<=?` before starting.
  The next run is `now + interval_seconds`; a deferral (workspace cap) leaves the
  check due and records nothing until it can run.
- The wake reason: `Check "<name>" matched: exit <code> · <excerpt> · run <id>`;
  trigger `notification`; the run row stores the wake id.
- The `bot_check` tool is advertised only in bot runs (like `bot_schedule_wake`) with
  `action: create|update|list|pause|resume|delete|run_now`. `create` takes `name`,
  `script` (text ≤ 32 KiB), `interval_seconds`, `condition`; the server derives the
  path and writes the file. `update` takes the id plus any of script/interval/
  condition/name. `run_now` runs the check immediately through the same single-check
  path as the scheduled pass, so the owner sees the result in seconds. The tool result
  carries the id, the digest and the next run.
- Routes: `GET/POST /api/v1/bots/{id}/checks`, `PATCH/DELETE
  /api/v1/bots/{id}/checks/{check_id}`, `POST .../checks/{check_id}/run` (runs the
  check immediately, 202, the panel reloads), `GET .../checks/{check_id}/runs`.
- The bot delete route also deletes the check workspace (`kind='check'`); the coding
  manager filters `kind='coding'` so checks do not appear as coding workspaces.

Web:

- A Checks panel in Settings Bots: the list with state, interval, condition, last and
  next run, last exit/digest, a bounded excerpt, and pause/resume/delete/run-now.
  The script preview is read-only with its digest; the bot edits it through the tool.
  A failed check shows the error sentence; a paused check is muted.

## 6. Ordered work packages

- WP1 — Schema 33, store types/accessors, the migration and the upgrade test.
- WP2 — The check workspace (`kind='check'`, lazy create, title, cap handling) and
  `check_runner::run_once` with the offline/no-descriptor launch, timeout, exit code
  and bounded output. Resolve the exit-status question first.
- WP3 — The runner: due query, claim, condition (`nonzero`/`changed`/`always`),
  digest, run rows, the first-failure rule, paused/retired rules, at most two per
  pass, and the wake enqueue with the bounded reason.
- WP4 — The `bot_check` tool and availability; create/update/list/pause/resume/
  delete/run-now; script validation and the derived path.
- WP5 — Owner routes and the bot-delete/workspace cleanup; the coding-manager
  filter.
- WP6 — The Checks panel and its tests.
- WP7 — Docs and closure evidence.

## 7. Crash, cancel, error and concurrency semantics

- A crash after a run starts leaves the run row `started`; on startup it is marked
  `failed/interrupted` once, and the next run is the check's existing
  `next_run_at_ms`. No duplicate run.
- A timeout kills the VM command, records `failed/timeout`, and advances the next
  run. The first consecutive failure wakes; later ones do not.
- A bot paused/retired between due and run is skipped without a run row (the due
  query joins `bots.state='active'`).
- The workspace cap defers a due check to the next pass; after N deferrals it records
  one `failed/workspace_unavailable` and backs off one interval.
- Deleting a check while a run is in flight marks the run cancelled and deletes the
  rows; the VM process is stopped at the next boundary.
- The script path is derived, so a concurrent update cannot point the runner outside
  the workspace. A script update takes effect on the next run; an in-flight run uses
  the file it started with.
- The wake enqueue is idempotent per run (`wake_id` on the run row); a retry does not
  enqueue twice.

## 8. Migration and compatibility

Schema 33 is additive. Existing coding workspaces default to `kind='coding'`; the
new tables are empty. No existing route changes shape; the new routes are additive.
The `bot_check` tool is advertised only in bot runs, so an older web build and an
older provider see nothing new. The `notification` wake trigger is already valid.
A bot with no checks behaves exactly as today. Deleting a bot with checks removes
them; a check workspace is a normal workspace row with `kind='check'`.

## 9. Focused tests

- Store: create/list/update/pause/delete, unique name, due query, cascade on bot
  delete, schema 32→33 upgrade on a populated DB.
- Runner logic with a fake runner: exit 0 with stable output → `quiet`, no wake;
  exit 1 → `matched`, one wake with the reason; changed digest → `matched`;
  unchanged → `quiet`; first `changed` run → `matched`; timeout → `failed/timeout`
  and one first-failure wake; a second consecutive failure → no wake; recovery then
  failure → wake again.
- Security: the launch has `NetworkMode::None`, no provider variables, and only the
  check workspace; a script attempting DNS/connect fails; the script path is
  `checks/<id>.sh` regardless of the name; an oversized script is refused; the
  excerpt is sanitized and bounded.
- Workspace: lazy create with `kind='check'`; a stopped workspace starts for a run;
  the running cap defers; a running coding workspace is never stopped; the coding
  manager filters checks.
- Wake: the `notification` trigger is accepted; the reason carries the name/exit/
  excerpt; coalescing merges; the brief shows it; the check makes no model call and
  the wake charges normally.
- Web: the list, pause/resume/delete/run-now, the failed sentence, the digest and
  excerpt, the empty state.
- Bot delete: checks, runs, mapping and the check workspace are gone; the coding
  workspace is unaffected.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`npm --prefix web run check`; `npm --prefix web run test`; `npm --prefix web run
build`; a browser gate for the Checks panel and a wake reason. The browser gate uses
a test-fixtures check runner (no VM); the real VM is a live qualification with the
kernel: create a bot, create a `echo changed` check with `always` or `changed`, run
it, assert the wake and the reason; then a quiet check asserts no wake. Restart
evidence: a due check with a stopped workspace recovers; an in-flight run is marked
interrupted once.

## 11. Documentation

`architecture/bots.md` gains the check primitive, the security boundary (offline, no
descriptor, derived path, bounded output), the condition and failure rules, the
workspace/cap interaction and the wake reason. `plans/001-terminology-and-domain-model.md`
gains **bot check**. The roadmap and registry are updated; the closure record records
the live VM evidence.

## 12. Acceptance criteria

- The bot can create, update, pause, resume and delete a check with a script, an
  interval of 5 minutes to 24 hours, and a `nonzero`/`changed`/`always` condition; the
  owner can see and manage it.
- A due check runs deterministically in the offline check VM with no provider
  descriptor and no network, makes no model call, and stores an exit code, a digest
  and a bounded excerpt.
- A condition match enqueues exactly one wake with the check result; a quiet run
  enqueues none; repeated failures do not storm.
- A check cannot reach the host, the network or provider credentials; the script path
  is derived and validated; output is bounded.
- A restart or crash never duplicates or loses a check run; a paused/retired bot's
  checks do not run; deleting the bot removes checks, runs and the workspace.
- The check workspace never evicts a running coding workspace; the cap defers
  cleanly.
- All gates pass.

## 13. Stop conditions

Stop for a check that can reach the network, the host or a provider; an unbounded or
unsanitized output; a model call made by the check itself; a wake without a condition
match; a duplicate run after restart; a check that stops or evicts a running coding
workspace; a script path that is not derived from the check id; a check that runs for
a paused or retired bot.

## 14. Closure and handoff

Closure requires `plans/closure/bots/011-status.md` with a requirements-to-evidence
matrix, exact commands and results, a real-VM run matrix (quiet, nonzero, changed,
timeout, offline), a security test (no network, no descriptor, derived path), restart
evidence, a browser capture of the Checks panel and a wake reason, and known risks
(exit-status propagation, VM cost/interval, workspace cap). Then update the roadmap,
the registry and the terminology, and inspect M005 for readiness.
