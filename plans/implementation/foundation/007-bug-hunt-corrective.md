# Foundation M007 — Bug-hunt corrective: memory-job terminal guards, check script cleanup, check-run retention, and web action/library races

Status: **closed**, 2026-12-26. Repository baseline: `e72a82d` on `feat/auto-20261224-ac618ae5` (cycle-3 closure; working tree clean except 380 pre-existing `plans/closure/**` screenshot entries). The cycle-4 `bugs.md` report is the source for this plan and is removed after plan creation. Implementation commit: `cfc08f461f55c02a61a7448232e8c9a5574d489c`; closure record: [007-status.md](../../closure/foundation/007-status.md).
Process: [planning process](../../003-planning-process.md). No new ADR. No schema migration and no public API shape change.

## 1. Objective

Correct every confirmed defect found by the cycle-4 bug hunt: memory extraction/maintenance jobs whose terminal transitions have no `state='running'` predicate (a cancelled job can be flipped to done/failed or requeued — including re-extracting a deleted folder's chat into global memory), bot-check deletion that leaves the script file orphaned in the check workspace, unbounded `bot_check_runs`/`bot_program_calls` history, scheduled-task actions that share a clobberable `actionBusy` without any-busy guards or disabled controls (the WEB-20 class), and pet-library load races plus missing sign-out reset (a stale list overwrites uploads/removals and a previous account's pets survive teardown).

Primary classes: correctness and data safety — state-machine integrity, bounded storage/retention, concurrency/race safety, and cross-account isolation.

## 2. Readiness and dependencies

- **Hard:** none. All affected crates and web modules exist; no new dependency is required.
- **Interface:** No HTTP route or DTO shape changes; no database migration (store methods only). The scheduled-task API and editor payload stay unchanged; only client-side busy serialization/disabled state changes. Pet server routes stay unchanged; only the client-side pet library state machine changes.
- **Operational:** Node 22.23.5 at `/opt/homebrew/opt/node@22/bin`; build `web/dist` before Rust gates; use isolated E2E ports 4183–4186 and default `target/e2e-data`/`target/e2e-config`; never touch the unrelated server on ports 4173/4174 (PID 26933). Commit explicit paths only; preserve the 380 pre-existing `plans/closure/**` screenshot entries untouched and never `git add -A`.

## 3. Inspected current-state evidence

Cycle-4 verification confirmed the following source contracts (line references are baseline pre-change):

- Memory jobs: `crates/eggui-store/src/lib.rs:11196-11281` (`claim_memory_job` state-guarded, `finish_memory_job`/`retry_memory_job` updates by id only), `:11645-11728` (maintenance claim/finish/retry; retry is a non-transactional read-then-update), `:6103-6108` (`delete_folder` cancels queued+running jobs with `PROJECT_DELETED`), `:6722-6727` (`delete_bot` cancels), `:11304-11314` (`cancel_memory_jobs_for_conversation`), `:10438-10540` and `crates/eggui-store/src/continuity.rs:408-596` (compaction spans, `ensure_compaction_extraction`, `retry_compaction_extraction_spans` selecting `failed`/`unextractable` spans only), `crates/eggui-server/src/memory_worker.rs:357-435,493-512` (unconditional settlement from claimed jobs); tests `continuity.rs:922-1105` finish only once from `running`.
- Bot checks: `crates/eggui-server/src/bots/checks.rs:620-630` (`delete_check` deletes the row only), `:613-615` (language-change unlink precedent), `:497` (create rollback), `:300-315` (storage-quota write), `:1551-1563` (DELETE route), `:1306-1317` (tool `delete`), `:32` (`MAX_BOT_CHECK_SCRIPT_BYTES = 32 KiB`), `crates/eggui-store/src/lib.rs:23734-23745` (`validate_bot_check_script_path` derives `checks/<id>.sh|.py`), `crates/eggui-store/src/lib.rs:9390-9572` (run insert/settle/list clamp; no prune), `crates/eggui-store/migrations/0033_bot_checks.sql:53-66` and `0063_bot_program_calls.sql:14-29` (cascade schema), `lib.rs:19293` (`foreign_keys=ON`), `:41827-41831` (cascade test), `lib.rs:553,17931-17945` and `crates/eggui-server/src/scheduled_tasks.rs:424-460` (sibling retention/prune in daily maintenance), `crates/eggui-server/src/bots/program.rs:20,23` (16 calls/run, 64 KiB result cap).
- Web scheduled tasks: `web/src/lib/scheduled-state.svelte.ts:334-398` (four actions set/clear `actionBusy` with no guard), `web/src/lib/components/scheduled/ScheduledTasksPage.svelte:236-256,274-285` (menu/detail controls; only Run now/Stop compare `actionBusy === task.id`), `web/src/lib/scheduled-state.test.ts` (stale-load tests only), `web/src/lib/components/bots/bots-settings.test.ts` (component-test harness precedent).
- Web pets: `web/src/lib/pets/pet-library.svelte.ts:52-85` (unguarded `load`/`upload`/`remove`), `web/src/lib/components/pets/Pet.svelte:473`, `PetLayer.svelte:63`, `PetPicker.svelte:32-47`, `web/src/lib/app-state.svelte.ts:185,2726-2745` (`teardownWorkspace` resets `petState`, not `petLibrary`), `web/src/lib/pets/pet-library.test.ts` (sync tests only).
- Baseline checks (cycle 3): Rust fmt/clippy clean, 2,355 workspace tests passed / 0 failed / 13 ignored; web check 0 errors, 1,494 tests passed, build and asset budget pass, client-api-types pass; focused E2E 42 passed.

## 4. Invariants and non-goals

- Memory job claims stay state-guarded; only a job currently in `running` may transition to done/failed/queued through the worker settlement APIs. A job cancelled by folder/bot deletion or `cancel_memory_jobs_for_conversation` must stay `cancelled` when a late finish/retry arrives. Cancelled jobs intentionally leave compaction spans `queued` (existing `JobOutcome::Skipped` behaviour); do not add span state changes on a 0-row finish and do not change the span retry sweep.
- Bot-check execution semantics are unchanged: run claiming, script execution, wake enqueueing, output digests and retention of rows on deletion cascade stay. `delete_check` remains idempotent from the route (`find_check` → `NotFound` when absent); file removal is best-effort after the row delete and must never remove a path outside the check workspace.
- Bot-check retention is a bounded daily prune mirroring scheduled task runs (`BOT_CHECK_RUN_RETENTION = 200`); no hot-path delete, no schema migration, no change to `list_bot_check_runs` clamps or check/bot deletion cascades.
- Scheduled-task UI keeps existing flows, editor validation and the local editor busy latch; only action serialization and disabled states change. `saveTask` is not serialized by `actionBusy`.
- Pet library keeps bundled pets available regardless of server state; load failures keep the bundled list and show the error. Reset clears server-provided pets on sign-out; bundled sheets are never removed. No new pet feature or endpoint.
- Reviewed non-goals/known limits (not fixed in M007; do not re-report): session-gate fail-open on undeclared future routes, router-process health/metrics listeners, slow-drip provider deadlines, cross-midnight charge day key, plugin metadata override, prior M005/M006 known-limits lists, and the remaining web components carried to cycle 5 (MessageItem, provider/connection editors, plugin/MCP settings panels).

## 5. Expected changes by work package

### WP1 — Store: memory-job terminal guards and check-run retention (C4-01, C4-12 store side)

- **C4-01 (`crates/eggui-store/src/lib.rs`):**
  - `finish_memory_job`: change the job UPDATE to `... WHERE id=?1 AND state='running'`; keep the compaction-span update only when `changed == 1` and the new state is `done`/`failed`.
  - `retry_memory_job`: in the existing Immediate transaction, add `AND state='running'` to both terminal/requeue UPDATE statements; update the compaction span only when the corresponding job update changed a row. Keep the attempts cap (`>= 3`) and backoff formula unchanged.
  - `finish_memory_maintenance_job`: add `AND state='running'` to the UPDATE.
  - `retry_memory_maintenance_job`: wrap the read of `attempts` and the guard in a `TransactionBehavior::Immediate` transaction ended with `commit_timed` (claim idiom at `:11650-11661`); add `AND state='running'` to the terminal and requeue UPDATEs; preserve the attempts cap and capped backoff.
  - Do not change function signatures or return types.
  - Tests (`crates/eggui-store/src/continuity.rs` or a store test module): claim → `cancel_memory_jobs_for_conversation` → late `finish_memory_job("done")`/`retry_memory_job` leaves state `cancelled`, attempts unchanged, span `queued`; double `finish` keeps the first terminal state (`done` then `failed` stays `done`); maintenance job enqueue/claim → mark cancelled (via `store.call` update or a helper) → late finish/retry leaves `cancelled`; retry from `running` still requeues below the cap and fails at the cap.
- **C4-12 retention (store):** add `pub const BOT_CHECK_RUN_RETENTION: i64 = 200;` beside `SCHEDULED_TASK_RUN_RETENTION` (`lib.rs:553`) and `pub async fn prune_bot_check_runs(&self, keep: i64) -> Result<usize, StoreError>`: clamp `keep` to `1..=BOT_CHECK_RUN_RETENTION`, delete rows from `bot_check_runs` with `finished_at_ms IS NOT NULL` that are not in the newest `keep` per `check_id` ordered by `started_at_ms DESC, rowid DESC` (set-based window/partition query or per-check bounded delete; `bot_program_calls` cascade via the existing foreign key). Test: insert > keep finished runs for one check, a few for another check, one in-flight row, and `bot_program_calls` for an old and a newest run; call `prune_bot_check_runs(BOT_CHECK_RUN_RETENTION)` and assert exact retained counts/ids, in-flight preservation, second check untouched, old program calls removed and newest kept.

### WP2 — Server: check script cleanup and maintenance retention call (C4-11, C4-12 server side)

- **C4-11 (`crates/eggui-server/src/bots/checks.rs`):** in `delete_check`, after `state.store.delete_bot_check(check.id)` returns `true`, look up the bot's check workspace (`state.store.bot_check_workspace(bot.id.clone())`, treating a lookup error as non-fatal and logging with `tracing::warn!`), then remove `workspace.root_path` joined with `check.script_path`. Guard the join: accept only a plain relative `script_path` whose first component is `checks` and which has no `RootDir`/`Prefix`/`ParentDir`/`CurDir` components; if the stored value fails validation, skip removal (log). Ignore `NotFound` on unlink; do not fail the HTTP 204. Keep the language-change unlink at `:613-615` as-is (do not refactor unrelated code).
  - Tests: extend `checks_create_list_update_pause_and_delete` or add a focused test asserting the script file exists after create, is gone after `delete_check`, a second `delete_check` returns `NotFound`, and the workspace/row itself is still removed on bot deletion (existing test unchanged).
- **C4-12 (`crates/eggui-server/src/scheduled_tasks.rs`):** in daily `maintenance`, call `state.store.prune_bot_check_runs(eggui_store::BOT_CHECK_RUN_RETENTION).await` alongside the scheduled-task/notification prunes, logging failures without aborting the pass. No change to `run_bot_maintenance` or the five-minute pass.

### WP3 — Web: scheduled action serialization and pet library races/reset (C4-21, C4-22)

- **C4-21 (`web/src/lib/scheduled-state.svelte.ts`, `web/src/lib/components/scheduled/ScheduledTasksPage.svelte`):** add early any-busy guards to `patchTask` (return `false`), `runNow`, `stopRun` and `remove` (return early) so only one scheduled action runs at a time and `actionBusy` is set only by the owning action and cleared only by it. In `ScheduledTasksPage.svelte`, derive `busy = $derived(scheduledState.actionBusy !== '')` and disable the task action controls while busy: menu Edit, Pause/Resume, Run now, Stop current run, Delete; detail Edit, Pause/Resume, Run now. Keep the existing disabled conditions (`disabled`, `task.state !== 'active'`) combined with `busy`. Do not serialize `saveTask`.
  - Tests: extend `web/src/lib/scheduled-state.test.ts` (mock `patchScheduledTask`, `runScheduledTaskNow`, `cancelScheduledTaskRun`, `deleteScheduledTask` in the existing `vi.mock('./api')` factory and set defaults in `beforeEach`): a deferred `patchTask('task-a', {state:'paused'})` blocks `runNow('task-b')` (no API call; `actionBusy` stays `'task-a'`), resolving it clears `actionBusy`; likewise `remove`/`stopRun` no-op while busy. Add `web/src/lib/components/scheduled/scheduled-tasks-page.test.ts` (follow `bots-settings.test.ts` patterns with `@testing-library/svelte`, router route `scheduled`, seeded `scheduledState`) asserting Pause/Resume/Run now/Delete/Edit controls are disabled while `scheduledState.actionBusy` is non-empty.
- **C4-22 (`web/src/lib/pets/pet-library.svelte.ts`, `web/src/lib/app-state.svelte.ts`):** add `epoch`, `loadToken` and `mutationVersion` fields to `PetLibrary`:
  - `load()`: capture `epoch = this.epoch`, `token = ++this.loadToken`, `seenMutation = this.mutationVersion`; clear `error` and set `loading`; after `listPets()` apply `uploaded` only if epoch/token/mutation are still current; set `error` only if epoch/token are current; clear `loading` only if `token === this.loadToken`.
  - `upload(file, name, description)`: capture `epoch`; after `uploadPet` succeeds, return `false` if epoch changed; otherwise increment `mutationVersion`, append the sprite and return `true`; only toast the error if epoch is still current.
  - `remove(id)`: capture `epoch`; after `deletePet` succeeds, return if epoch changed; otherwise increment `mutationVersion` and filter; ignore settlement/toast after reset.
  - add `reset()`: increment epoch, `loadToken` and `mutationVersion`; clear `uploaded`, `loading`, and `error`. Import `petLibrary` in `app-state.svelte.ts` and call `petLibrary.reset()` inside `teardownWorkspace()` beside `petState.reset()`.
  - Tests: new `web/src/lib/pets/pet-library-race.test.ts` (mock `../api` with deferred `listPets`/`uploadPet`/`deletePet` and real `petSpritesheetUrl`): stale list cannot drop a completed upload; stale list cannot resurrect a removed pet; two concurrent loads apply the newest; `reset()` clears and ignores an in-flight load/upload; error state is not written after reset. Extend `web/src/lib/app-state.auth.test.ts` to seed `petLibrary.uploaded` before sign-out teardown and assert it is cleared.

### WP4 — Verification, docs and closure

Run focused tests per package, then all web/Rust gates, focused Chromium E2E specs, update docs/closure, commit explicit paths and push. `bugs.md` is deleted before implementation begins; the closure record maps every finding ID to code/tests/evidence.

## 6. Ordered work packages

1. **WP1 Store** — C4-01 guards + C4-12 prune store method and regression tests; run focused `cargo test -p eggui-store` continuity/memory/bot-check tests.
2. **WP2 Server** — C4-11 `delete_check` unlink + C4-12 maintenance call and tests; run focused `cargo test -p eggui-server bots::checks` and maintained-task tests.
3. **WP3 Web** — C4-21 scheduled serialization/disabled controls + component test; C4-22 pet library tokens/reset + teardown; run focused vitest specs, `npm run check`.
4. **WP4 Gates/docs/closure** — full web suite/check/build/asset-budget/client-types, Rust fmt/clippy/workspace tests, focused Chromium E2E (redirecting evidence writes to `/tmp` and cleaning temp copies), update docs/plan/registry/closure, commit explicit paths, push, then decide whether cycle 5 is warranted (stop after at most 5 cycles or when no bugs are found).

## 7. Crash, cancel, error, and concurrency semantics

- Memory jobs: a claimed job is the only owner of its `running` row; external cancellation wins and late settlement is a no-op on the job row (and never requeues). Atomic maintenance retry decisions prevent read-then-write races. Claimed jobs are never moved back to `queued` by a stale finish, so deleted-folder extraction cannot leak into global memory.
- Check deletion: row deletion commits first; the workspace lookup/unlink is best-effort and can only remove a validated `checks/...` relative path inside the bot's check workspace; missing file or lookup error does not fail the 204.
- Check-run retention: only finished rows can be pruned; at least the newest 200 per check survive; in-flight runs are preserved; program calls cascade with their run; prune failure is logged and does not abort daily maintenance.
- Scheduled tasks: a second task action while any action is in flight is a no-op; `actionBusy` stays owned by the first action until it settles (success or failure); all action controls disable while any action is busy; editor save remains independently latched.
- Pet library: results of a load that began before a mutation/reset are discarded; after reset no stale response or error can write into the new session; bundled pets always remain available; concurrent uploads both apply.

## 8. Migration and compatibility

- No database schema migration; no route/DTO change; no new dependency.
- Store SQL changes are predicate additions and one new delete query over existing tables/indexes.
- Memory job/span semantics for normal (uncancelled) flows are unchanged; only late settlement after cancellation becomes a no-op, and maintenance retry becomes atomic.
- Check deletion still returns 204/NotFound with identical row cascades; only an orphaned file is now removed best-effort.
- Web: no persisted state format change; `petLibrary.reset()` and the token fields are client-only; scheduled-action serialization changes only disabled/interaction behaviour.
- Docs: update only wording affected by check-run retention, check deletion cleanup, or scheduled/pet state if present (e.g. `docs/architecture/bots.md`); add closure evidence, plan status and registry updates.

## 9. Focused and broad tests

- Rust focused: `cargo test -p eggui-store continuity::tests -- --test-threads=1`, focused bot-check store tests (`cargo test -p eggui-store bot_check -- --test-threads=1`), `cargo test -p eggui-server bots::checks -- --test-threads=1`, focused maintenance tests. Add a regression test for every finding (C4-01, C4-11, C4-12).
- Web focused: `npx vitest run web/src/lib/scheduled-state.test.ts web/src/lib/components/scheduled/scheduled-tasks-page.test.ts web/src/lib/pets/pet-library-race.test.ts web/src/lib/pets/pet-library.test.ts web/src/lib/app-state.auth.test.ts`, then `npm run check` and `npm run test`.
- Broad: `npm run check`, `npm run test`, `npm run build`, `npm run asset-budget`, `npm run check:client-api-types`; `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --all-targets --locked -- --test-threads=1`.
- E2E focused Chromium on isolated ports 4183–4186 after WAL checkpoint, using temp evidence-redirected copies for specs that write `plans/closure/**` (scheduled/tasks and pets specs touched by the web fixes); do not leave temp specs or evidence changes outside `/tmp`.

## 10. Verification commands

```bash
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
cd /Users/davidbowman/projects/eggui/.worktrees/feat-auto-20261224-ac618ae5
# focused while iterating
cargo test -p eggui-store continuity::tests -- --test-threads=1
cargo test -p eggui-store bot_check -- --test-threads=1
cargo test -p eggui-server bots::checks -- --test-threads=1
cd web && npx vitest run src/lib/scheduled-state.test.ts src/lib/components/scheduled/scheduled-tasks-page.test.ts src/lib/pets/pet-library-race.test.ts src/lib/pets/pet-library.test.ts src/lib/app-state.auth.test.ts && npm run check && npm run test && npm run build && npm run asset-budget && npm run check:client-api-types && cd ..
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
```

E2E (after WAL checkpoint; never kill PID 26933 on 4173/4174):

```bash
sqlite3 target/e2e-data/accounts/76f6fb30-a518-4e93-90f8-a8a0ed7ea041/eggui.sqlite3 'PRAGMA wal_checkpoint(TRUNCATE);' >/dev/null
cd web
EGGUI_E2E_PORT=4183 EGGUI_MOCK_PROVIDER_PORT=4184 EGGUI_WIDGET_PORT=4185 EGGUI_FIXTURE_PLUGIN_PORT=4186 EGGUI_E2E_STATE_PATH=./e2e/.auth/state-4183.json npx playwright test --project=chromium e2e/<spec>.spec.ts --reporter=line
```

## 11. Docs

- Update `docs/architecture/bots.md` (or the owning bot-check doc) only where it states check-run history/retention or deletion cleanup; keep wording accurate for the 200-run daily retention and script cleanup.
- Add `plans/closure/foundation/007-status.md` with a five-finding requirements-to-evidence matrix (C4-01, C4-11, C4-12, C4-21, C4-22), exact gate commands/counts, focused E2E results, known limits, and recommendation.
- Update `plans/implementation/foundation/007-bug-hunt-corrective.md` status with the implementation commit/evidence and update `plans/registry.md` Foundation corrective row.
- Delete `bugs.md` after plan creation (already done in this step).

## 12. Acceptance

1. C4-01: a cancelled memory job (extraction or maintenance) is not changed by a late `finish_memory_job`/`retry_memory_job`/`finish_memory_maintenance_job`/`retry_memory_maintenance_job`; double finish keeps the first terminal state; normal claim/finish/retry flows and span behaviour still pass; cancellation during folder deletion cannot requeue extraction into global memory.
2. C4-11: deleting one check removes its row and its script file; a second delete returns `NotFound`; no file outside the check workspace can be unlinked; daily maintenance invokes the prune; store and server tests pass.
3. C4-12: after more than 200 finished runs, pruning keeps exactly the newest 200 finished runs per check (plus any in-flight run), leaves other checks untouched, and removes program calls via cascade; daily maintenance invokes the prune; store and server tests pass.
4. C4-21: a second scheduled task action cannot start while any scheduled action is busy; `actionBusy` is cleared only by the owning action; all scheduled task action controls disable while busy; state and component tests pass.
5. C4-22: a stale pet list cannot drop an upload, resurrect a removal, or overwrite a newer load; sign-out teardown clears server-provided pets and stale responses/errors cannot write after reset; tests pass.
6. Full web gates (`check`, `test`, `build`, `asset-budget`, `check:client-api-types`), Rust fmt/clippy/workspace tests, and focused Chromium E2E pass; closure record written; changes committed/pushed explicitly without closure screenshots; cycle decision recorded (continue up to 5 cycles or stop when no bugs found).

## 13. Stop conditions

- Stop if the memory-job guard would change compaction-span semantics or break existing continuity/span retry tests; report the conflict before proceeding.
- Stop if check script removal cannot be bounded to the check workspace or would require a schema change; report before widening the unlink.
- Stop if bot-check retention would require a migration or hot-path deletion beyond the bounded daily prune; propose a bounded design.
- Stop if a web fix requires changing established UX contracts beyond busy disabling/serialization and pet-library reset; record the decision.
- Stop if new failures appear outside the plan; record them separately instead of masking.

## 14. Closure evidence and handoff

Write `plans/closure/foundation/007-status.md` with a five-finding requirements-to-evidence matrix (C4-01, C4-11, C4-12, C4-21, C4-22), exact commands/results, focused E2E results, known risks, and recommendation. Keep the cycle-3 closure commit `e72a82d` and unrelated UI commit `8224980` history intact; commit explicit paths only (never stage `plans/closure/**` screenshots), push to `origin feat/auto-20261224-ac618ae5`, then decide whether cycle 5 is warranted (up to 5 cycles or until no bugs are discovered).
