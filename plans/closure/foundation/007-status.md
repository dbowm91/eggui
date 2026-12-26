# Foundation M007 — Bug-hunt corrective: memory-job terminal guards, check script cleanup, check-run retention, and web action/library races

Status: **closed**, 2026-12-26. No schema or export-format bump; no HTTP route or DTO shape change. Implementation commit: `cfc08f461f55c02a61a7448232e8c9a5574d489c` on `feat/auto-20261224-ac618ae5` (baseline `e72a82d`; separate prior tabs/agents UI work at `8224980` kept intact). Pre-existing modified and untracked screenshots under `plans/closure/**` (380 entries) were neither changed nor claimed by this work.

Plan: [007-bug-hunt-corrective](../../implementation/foundation/007-bug-hunt-corrective.md). Roadmap: [foundation roadmap](../../subsystems/foundation-roadmap.md). Bug register: `bugs.md` (cycle-4 report; removed after plan creation per process).

## What changed

| Work package | Change and evidence |
|---|---|
| WP1 — Memory-job terminal guards (C4-01) | `crates/eggui-store/src/lib.rs` `finish_memory_job` (`:11249`), `retry_memory_job` (`:11280`), `finish_memory_maintenance_job` (`:11703`) and `retry_memory_maintenance_job` (`:11725`) now update only a `state='running'` row; `retry_memory_job` moves its compaction span only when the job update changed a row, and `retry_memory_maintenance_job` reads attempts and updates inside one `TransactionBehavior::Immediate` transaction ended with `commit_timed`. A late settlement after `cancel_memory_jobs_for_conversation`/folder or bot deletion leaves the job `cancelled`, attempts unchanged, and the span `queued`. Tests: `continuity.rs:1061` (cancelled extraction ignores late finish/retry; span stays queued), `:1140` (first terminal state wins; running retries requeue below the cap and fail at 3), `:1219` (cancelled maintenance ignores finish/retry; running maintenance retry is atomic, capped, and first terminal state wins); the two `memory_worker` tests that invoke the test-only `process_job` now claim their job first, matching the worker. |
| WP1 — Check-run retention (C4-12 store) | `lib.rs` adds `BOT_CHECK_RUN_RETENTION: i64 = 200` (`:554`) beside the scheduled-task constant and `prune_bot_check_runs(keep)` (`:9559`): clamps `keep` to `1..=200`, runs in an Immediate transaction, keeps the newest `keep` finished rows per `check_id` ordered `started_at_ms DESC, rowid DESC`, always preserves in-flight rows (`finished_at_ms IS NULL`), leaves other checks untouched, and lets `bot_program_calls` cascade with a pruned run. Test: `lib.rs:41748` inserts five finished runs for one check, two for another and an in-flight run, seeds program calls on the oldest and newest run, then asserts exact retained ids, in-flight preservation, untouched second check, cascade removal, and the clamp. |
| WP2 — Check script cleanup (C4-11) | `crates/eggui-server/src/bots/checks.rs` `delete_check` (`:620`) removes the script best-effort after the row delete: `relative_check_script` (`:636`) accepts only a plain relative path whose first component is `checks` with a further normal component and no RootDir/Prefix/ParentDir/CurDir (unit test `:2026` covers valid, nested, and rejected traversal/absolute/other-root paths), and `remove_check_script` (`:655`) resolves the bot check workspace, ignores `NotFound`, and logs lookup/unlink failures without failing the 204. The existing create/list/update/pause/delete test now asserts the script file is gone after delete (`:2018`) and still asserts a second delete is `NotFound`. |
| WP2 — Maintenance retention call (C4-12 server) | `crates/eggui-server/src/scheduled_tasks.rs` daily `maintenance` calls `prune_bot_check_runs(eggui_store::BOT_CHECK_RUN_RETENTION)` (`:456`) and logs a failure without aborting the pass. Test: `daily_maintenance_prunes_bot_check_runs_to_the_retention_window` (`:1993`) seeds 201 finished runs, confirms 201 rows before the pass, and asserts exactly 200 after `maintenance`. |
| WP3 — Scheduled action serialization (C4-21) | `web/src/lib/scheduled-state.svelte.ts` adds an early any-busy guard to `patchTask` (`:337`), `runNow` (`:363`), `stopRun` (`:378`) and `remove` (`:392`), plus a per-action ownership token (`:339`, cleared only when still owned at `:350` etc.) that `reset()` bumps so a pre-reset action cannot clear a newer action's busy state. `ScheduledTasksPage.svelte` derives `busy = $derived(scheduledState.actionBusy !== '')` (`:36`) and disables menu Edit/Pause/Resume/Run now/Stop/Delete (`:234`–`:256`) and detail Edit/Pause/Resume/Run now (`:275`–`:284`) while busy, keeping existing disabled conditions. Tests: `scheduled-state.test.ts:323` (deferred patch blocks runNow/stopRun/remove/patchTask; busy stays owned; reset ownership `:345`) and new `web/src/lib/components/scheduled/scheduled-tasks-page.test.ts` (menu and detail actions disabled while busy; enabled when idle). |
| WP3 — Pet library races and sign-out reset (C4-22) | `web/src/lib/pets/pet-library.svelte.ts` adds `epoch`, `loadToken` and `mutationVersion` (`:29`–`:33`); `load` (`:58`) applies only if all three are still current and clears `loading` only for its own token; `upload` (`:84`) and `remove` (`:101`) ignore a response after reset and bump `mutationVersion` on success; `reset()` (`:116`) bumps all three and clears uploaded/loading/error. `app-state.svelte.ts` imports `petLibrary` (`:186`) and calls `petLibrary.reset()` in `teardownWorkspace()` beside `petState.reset()` (`:2742`). Tests: new `web/src/lib/pets/pet-library-race.test.ts:56` (stale list keeps an upload, does not resurrect a removal, newest of two loads wins, reset clears/ignores load+error and late upload/toast) and `app-state.auth.test.ts:180,232` seeds uploaded pets/error before sign-out and asserts both are cleared. |
| WP4 — Gate repair and docs | `web/src/lib/library-focus.test.ts:184` narrows the optional `query` argument (`query?.offset`) — a cycle-3 test type error surfaced by this cycle's `npm run check` gate; type-only, runtime behaviour unchanged. Docs updated in this closure commit: `architecture/bots.md` (check deletion removes its script; daily maintenance keeps the newest 200 finished runs, in-flight preserved, program calls cascade) and `docs/local-operations.md` (same retention and script cleanup in the operational summary). |

## Requirements-to-evidence matrix (plan §12)

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | C4-01: cancelled memory job (extraction or maintenance) unchanged by late finish/retry; double finish keeps first terminal state; normal flows/span behaviour still pass; deletion cannot requeue into global memory | **Met.** `lib.rs:11249,11280,11703,11725`; tests `continuity.rs:1061,1140,1219`; focused continuity 13 passed; full workspace suite green. |
| 2 | C4-11: deleting one check removes row and script; second delete `NotFound`; no path outside the check workspace unlinked; coverage passes | **Met.** `checks.rs:620,636,655`; tests `:2018` and `:2026`; focused `bots::checks` 21 passed (3 ignored). |
| 3 | C4-12: after more than 200 finished runs pruning keeps exactly the newest 200 per check, leaves other checks and in-flight runs untouched, cascades program calls, maintenance invokes prune, tests pass | **Met.** `lib.rs:554,9559,41748`; `scheduled_tasks.rs:456,1993`; focused store bot-check 8 passed and maintenance prune 1 passed. |
| 4 | C4-21: a second scheduled action cannot start while one is busy; busy cleared only by its owner; all action controls disable while busy; state and component tests pass | **Met.** `scheduled-state.svelte.ts:337,363,378,392`; `ScheduledTasksPage.svelte:36,234–256,275–284`; tests `scheduled-state.test.ts:323,345` and `scheduled-tasks-page.test.ts`. |
| 5 | C4-22: stale list cannot drop an upload, resurrect a removal or overwrite a newer load; sign-out clears server pets; stale responses/errors cannot write after reset; tests pass | **Met.** `pet-library.svelte.ts:29,58,84,101,116`; `app-state.svelte.ts:186,2742`; tests `pet-library-race.test.ts:56` and `app-state.auth.test.ts:180,232`. |
| 6 | Full web/Rust gates, focused Chromium E2E pass; closure written; changes committed/pushed explicitly without closure screenshots; cycle decision recorded | **Met.** Results below; implementation commit `cfc08f461f55c02a61a7448232e8c9a5574d489c`; this record, plan status, registry and behavior docs follow in the closure/docs commit; cycle 5 proceeds under the owner's instruction. |

## Verification gates

| Command | Recorded result |
|---|---|
| `cargo fmt --all -- --check` | pass, exit 0 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass, exit 0 |
| `cargo test --workspace --all-targets --locked -- --test-threads=1` | pass — 10 test binaries: **2,361 passed, 0 failed, 13 ignored**, exit 0 (log `/tmp/c4-workspace-tests.log`) |
| Focused Rust during implementation | continuity 13 passed; store bot-check 8 passed; server `bots::checks` 21 passed, 3 ignored; maintenance prune 1 passed; memory_worker 25 passed (all re-covered by the full workspace run) |
| `npm run check` (in `web`) | pass — svelte-check 0 errors, 0 warnings; `check:client-api-types` clean |
| `npm run test` (in `web`) | pass — **158 test files, 1,504 tests** (was 156 files / 1,494 tests; +2 files / +10 tests for cycle-4 regressions) |
| `npm run build` (in `web`) | pass — built in 6.88s, exit 0 |
| `npm run asset-budget` (in `web`) | PASS |
| `npm run check:client-api-types` (in `web`) | pass, exit 0 |
| Focused Chromium E2E — scheduled, pets, bots on isolated ports 4183–4186 (state `./e2e/.auth/state-4183.json`) | pass — **29 passed (6.2m)**, exit 0 (log `/tmp/c4-e2e.log`). `scheduled` and `bots` ran from temporary copies redirecting screenshots to `/tmp/cycle4-e2e`; temp copies and evidence directory removed. |

## Migration and compatibility

- No database schema migration, no route or DTO shape change, no new dependency.
- Memory job/span semantics for normal flows are unchanged; only late settlement after cancellation becomes a no-op, maintenance retry is atomic, and cancelled jobs keep their existing `JobOutcome::Skipped` span behaviour.
- Check deletion still returns 204/`NotFound` with identical row cascades; only an orphaned `checks/...` script is removed best-effort inside the bot's check workspace.
- Check-run retention is a bounded daily prune mirroring scheduled-task runs; no hot-path delete, no change to list clamps or deletion cascades.
- Web changes are client-only with no persisted state change; the pet library reset runs only in workspace teardown.

## Known limits and risks

- Memory job cancellation intentionally leaves compaction spans `queued` (existing `JobOutcome::Skipped` semantics); the span retry sweep still selects only `failed`/`unextractable` spans and was not changed.
- Check script removal is best-effort after the row delete: a workspace lookup or unlink failure is logged and does not fail the 204, and a stored path outside the validated `checks/...` shape is skipped (logged).
- Check-run pruning runs once per daily maintenance pass, so a check can briefly hold more than 200 finished runs between passes; the bound is enforced on each pass and the newest 200 are always retained.
- Focused E2E was Chromium only; cross-browser responsive/axe/media suites were not rerun in this cycle.
- The remaining web surfaces (MessageItem, provider/connection editors, plugin/MCP settings panels) are carried to cycle 5; this audit does not claim them clean.
- The 380 pre-existing `plans/closure/**` screenshot changes remain untouched and uncommitted; `bugs.md` is absent as required after plan creation.

## Recommendation

**closed.** All six acceptance items are met. The owner's instruction authorizes continuing bug-hunt cycles up to five or until no bugs are found, so cycle 5 proceeds next.
