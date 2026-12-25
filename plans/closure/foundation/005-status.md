# Foundation M005 — Bug-hunt corrective: closure record

Status: **closed**, 2026-12-25. No schema or export-format bump; the only wire change is that the server now honors the already-generated `ScheduledTaskPatch.in_minutes` field. Implementation commit: `499782e3511804125663e0fac16434699d7381ef` on `feat/auto-20261224-ac618ae5` (baseline `f451c2f`; separate prior tabs/agents UI work at `8224980`). Pre-existing modified screenshots under `plans/closure/**` (380 entries) were neither changed nor claimed by this work.

Plan: [005-bug-hunt-corrective](../../implementation/foundation/005-bug-hunt-corrective.md). Roadmap: [foundation roadmap](../../subsystems/foundation-roadmap.md). Bug register: `bugs.md` (cycle-2 report; removed after plan creation per process).

## What changed

| Work package | Change and evidence |
|---|---|
| WP1 — Integrations (INT-01–INT-03) | `images.rs` adds `IMAGE_RESPONSE_MAX_BYTES` (`:32`) sized for the 12 MiB decoded cap plus base64/JSON overhead and reads image responses under it while keeping the post-decode cap; tests at `:437`, `:445`, `:465`, `:483`. `sse.rs` normalizes CR/CRLF and counts comments/blank lines toward `MAX_SSE_EVENT_BYTES`; `openai.rs` trims `[DONE]`; tests `sse.rs:133/151/162/216`, `openai.rs:1721/2426`. `eggsearch.rs` accumulates SSE RPC frames at blank lines through `dispatch_rpc_sse_event` (`:987`); tests at `:2741`, `:2770`, `:2783`, `:2841`. Docs `architecture/providers-and-events.md`, `architecture/attachments.md`. |
| WP2 — Storage and attachments (STO-01–STO-03) | `blob_ops/migrate.rs` refuses a missing or empty legacy directory without flipping; `blob_service.rs::lock_migration_directory` (`:290`) holds the data-directory lock and attachment barrier; lock tests `blob_service.rs:436/456`; refusal tests `blob_ops/gate.rs:2520/2563`; migration procedure updated in `docs/hosting-deployment.md`. New `blob_ops/pending.rs` registry (`:37`, `:55`, `:68`, `:103`) is marked around bucket writes and consulted by `blob_ops/gc.rs:168`; tests `pending.rs:117/139`, `gate.rs:2594/2700/2818`. `main.rs::attachment_disposition` (`:5989`) emits RFC 5987 `filename*` with a sanitized ASCII fallback; test `:61478`. |
| WP3 — Store, memory and bots (MEM-01–MEM-03, BOT-01) | `agent_memory.rs` prompt-context queries filter `retention_class IN ('hot','warm')` (`:2757`, `:2759`, `:2769`, `:2775`); test `:4271`. `portable.rs` adds optional `cold_at_ms`/`retention_class` without a format bump; tests `portable_tests.rs:2484/2580/2684`. `agent_grants.rs` expired-grant renewal predicate with test `:1890`. `bots/budget.rs` fails closed in `budget_exhausted` (`:383`) and `current_budget_result` (`:515`); tests `:1242/1280`. `main.rs` adds `bot_budget_refusal` (`:12852`), fail-closed `root_agent_budget_exhausted` (`:24272`) and `agent_budget_exhausted` (`:24359`); tests `:44999`, `:45035`, `:45075`. |
| WP4 — Control plane (CTL-01–CTL-04) | `placement_admin.rs` refuses cross-node HTTP moves with 409 `account_move_required` (`:351`, `:380`); tests `:603`, `:619`, `:659`; placement wording updated in `docs/hosting-deployment.md`. Both session-touch implementations are guarded and monotonic; contract test `contract.rs:2336`. Fenced `redirect_work_item` added to SQLite (`work_queue.rs:375`), backend dispatch (`backend.rs:1723`) and Postgres (`postgres/work_queue.rs:315`), used by `worker_fleet.rs:1153`; contract test `contract.rs:2433`. Postgres `lock_account` returns `Result` and propagates `?`; test `postgres/nodes.rs:534`. |
| WP5 — Coding sandbox (COD-01–COD-02) | `coding/workspace.rs::changed_paths` (`:861`) clears inherited env and runs git with `GIT_CONFIG_NOSYSTEM`, `GIT_CONFIG_GLOBAL=/dev/null`, `--no-optional-locks` and `core.fsmonitor=false`/`core.hooksPath=/dev/null`; tests `host_tests.rs:1832/1863`. `coding/host.rs` replaces the unbounded guest notification channel with a bounded 64-entry channel with awaited backpressure, ordered close marker and cleanup; tests `host_tests.rs:1395/1425/1447`. |
| WP6 — Web state and conversation (WEB-01–WEB-08, WEB-11) | `app-state.svelte.ts` scopes upload progress/storage and pending attachments per owner, latches retry/regenerate through `submissionInFlight` exposed as `app.submitting`, and captures the widget-send owner/draft with warning and restore. `space-state.svelte.ts` guards save, checklist, revisions and asset operations by page token and adds `reset()`. `owner-queue-state.svelte.ts` guards refresh/quarantine generations, forces post-mutation refresh and resets; `agents-state.svelte.ts` guards action rollback/reload/pending by route/action version. `WorkItemsPage.svelte` pages to a deep-linked item and reports absence. `app-state.svelte.ts`/ `ConnectionEditor.svelte` add the save latch and disabled controls. `MessageList.svelte`/`MessageItem.svelte` disable retry/regenerate through `app.submitting`. |
| WP7 — Web settings, scheduled tasks and editors (WEB-09, WEB-10, WEB-12–WEB-16) | `WorkspaceManagerDialog.svelte` adds scan/delete tokens and disabled controls. `scheduled.ts` derives remaining one-time minutes and `scheduled_tasks.rs` (`:1316`, `:1342`, `:1451`, `:1549`, `:1574`) honors `in_minutes`. `BrowserSettings.svelte` tracks dirty text; `ForcePasswordChange.svelte` shows inline mismatch feedback; `PageEditableText.svelte`/`PageBlockEditor.svelte` restore the original on Escape and suppress the blur commit; `inline-format.ts`/`markdown.ts` share safe-link rules and serialize inline code with raw text and a longer fence. |
| Verification corrections | The prior `8224980` UI commit moved Settings from the profile menu to the sidebar but missed two E2E expectations: `web/e2e/foundation.spec.ts:645` now opens Settings from the sidebar button, and `web/e2e/coding-workspaces.spec.ts:64` asserts the Connections menu item as the profile-menu landmark. Both pass. |

## Requirements-to-evidence matrix (plan §12)

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | INT-01: default-connection image response above the old 2 MiB limit succeeds; decoded >12 MiB refused; docs and tests | **Met.** `IMAGE_RESPONSE_MAX_BYTES` (`images.rs:32`) and boundary tests `:437`, `:445`, `:465`, `:483`; docs updated in `architecture/attachments.md` and `architecture/providers-and-events.md`. |
| 2 | INT-02: CR-only/CRLF/multiline SSE and `[DONE]` variants; comments count toward 64 KiB cap | **Met.** `sse.rs` tests `:133`, `:151`, `:162`, `:216`; `openai.rs` `:863`, `:1721`, `:2426`; docs updated. |
| 3 | INT-03: multi-line/no-space SSE RPC events accepted with bounded reads | **Met.** `eggsearch.rs:987`; tests `:2741`, `:2770`, `:2783`, `:2841`; bounded-read test remains. |
| 4 | STO-01: missing/empty legacy records refuse without flipping; migration holds lock/barrier offline; docs match | **Met.** `gate.rs:2520/2563`, `blob_service.rs:436/456`, `migrate.rs` refusal paths; `docs/hosting-deployment.md` stop-server/lock/cache procedure. |
| 5 | STO-02: GC never deletes an object between PUT and publication; pending tracking race-safe; ordinary GC works after TTL | **Met.** `blob_ops/pending.rs` RAII registry, `gc.rs:168`; tests `pending.rs:117/139`, `gate.rs:2594/2700/2818`; ordinary collection path unchanged. |
| 6 | STO-03: Content-Disposition encodes spaces/non-ASCII/quotes per RFC 5987 | **Met.** `main.rs:5989`, test `:61478` covering spaces, UTF-8, quotes/backslashes, `*`, apostrophe and ASCII names. |
| 7 | MEM-01: cold/archived memory with null `cold_at_ms` excluded from context; hot/warm remain | **Met.** Context queries at `agent_memory.rs:2757/2759/2769/2775`; test `:4271`. |
| 8 | MEM-02: portable round-trip preserves retention/cold fields; legacy bundles import fail-closed; no format break | **Met.** Optional serde fields in `portable.rs`; tests `portable_tests.rs:2484/2580/2684`; no `format_version` bump. |
| 9 | MEM-03: expired autonomous grant renews; active grant deduplicates | **Met.** `agent_grants.rs` expiry predicate; test `:1890`. |
| 10 | BOT-01: budget gates fail closed; non-bot chats unaffected; conservative tests | **Met.** `budget.rs:383/515` and tests `:1242/1280`; `main.rs:12852/24272/24359` and tests `:44999/45035/45075`. |
| 11 | CTL-01: cross-node HTTP placement refused with 409; initial/same-node allowed; docs/tests updated; CLI intact | **Met.** `placement_admin.rs:351/380`; tests `:603/619/659`; `docs/hosting-deployment.md`; full `account_move` and `two_node` suites pass. |
| 12 | CTL-02: session touches monotonic and cannot revive revoked/expired sessions; SQLite/PG parity | **Met.** `lib.rs:929`, `postgres/sessions.rs:43`, `contract.rs:2336`; full control suite passes. |
| 13 | CTL-03: stale redirect cannot overwrite a live lease; fenced in both backends; no duplicate execution | **Met.** `work_queue.rs:375`, `backend.rs:1723`, `postgres/work_queue.rs:315`, `worker_fleet.rs:1153`, `contract.rs:2433`; `worker_fleet` gate tests pass. |
| 14 | CTL-04: Postgres advisory-lock errors return `ControlError` instead of panicking | **Met.** `postgres/nodes.rs:26` returns `Result`; callers propagate; test `:534`. |
| 15 | COD-01: host `git status` ignores guest `.git/config`/fsmonitor; classification unchanged | **Met.** `workspace.rs:861`; tests `host_tests.rs:1832/1863`. |
| 16 | COD-02: guest notification queue bounded, backpressured, ordered, close markers reliable | **Met.** Bounded channel in `coding/host.rs`; tests `host_tests.rs:1395/1425/1447`; focused coding suite 158 passed, 3 ignored. |
| 17 | WEB-01/02/03/04/05/06: cross-conversation/page/agent/queue races guarded; teardown resets state; deferred tests pass | **Met.** `app-state.bug-hunt.test.ts:363/388/409/430`; `space-state.test.ts:378–518`; `OwnerQueue.test.ts:90/107/124/140`; `agents-state.test.ts:125/153/176/200`; teardown assertion in `app-state.auth.test.ts:118`. |
| 18 | WEB-07/08/11: deep links surface absence; widget send preserves/warns draft; connection editor cannot double-submit | **Met.** `WorkItemsPage.test.ts:119/138`; widget tests `app-state.bug-hunt.test.ts:451/469/487`; `app-state.connection-save.test.ts:54/75`. |
| 19 | WEB-09/10: workspace scan/delete cannot cross workspaces; one-time edit honors new time/past validation | **Met.** `workspace-manager.test.ts:177`; `scheduled.test.ts:157`, `scheduled-task-editor.test.ts:36`, `main.rs:48418`, `scheduled_tasks.rs:1316–1574`. |
| 20 | WEB-12/13/14/15/16: browser draft dirty tracking, password mismatch feedback, editable-text Escape cancel, safe links, inline-code fences | **Met.** `browser-settings.test.ts:132`; `ForcePasswordChange.test.ts:8`; `PageEditor.test.ts:166`; `inline-format.test.ts:106`; `markdown.test.ts:87/92`. |
| 21 | Full web/Rust gates, focused E2E pass; closure written; explicit commit/push; cycle decision recorded | **Met.** Results below; implementation commit `499782e`; this record plus plan/registry follow in the closure commit; focused Chromium 52 distinct tests pass after the two E2E corrections; a third cycle proceeds under the owner's instruction. |

## Verification gates

| Command | Recorded result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass (log `/tmp/eggui-c2-clippy.log`, exit 0) |
| `cargo test --workspace --all-targets --locked -- --test-threads=1` | pass — 10 binaries: **2,350 passed, 0 failed, 13 ignored** (log `/tmp/eggui-c2-rust-test.log`, exit 0) |
| Focused BOT-01 and scheduled filters | pass — `budget_gate` 4 passed, `start_run_refuses_a_bot` 2 passed, `scheduled_task_patch` 2 passed |
| `npm run check` (in `web`) | pass — svelte-check 0 errors, 0 warnings (`/tmp/eggui-c2-web-check-final.log`) |
| `npm run test` (in `web`) | pass — **155 test files, 1,488 tests** (`/tmp/eggui-c2-web-test-final.log`) |
| `npm run build` (in `web`) | pass — built in 6.06s (`/tmp/eggui-c2-web-build.log`) |
| `npm run asset-budget` (in `web`) | PASS (`/tmp/eggui-c2-web-budget.log`) |
| `npm run check:client-api-types` (in `web`) | pass, exit 0 |
| Focused Chromium E2E (foundation, agents-console, space-m001, space-page-checklist, tasks, scheduled, agents-queue-actions, auth, m004-lazy-chat; ports 4183–4186, state `./e2e/.auth/state-4183.json`) | initial 50 passed / 1 failed (stale profile-menu Settings locator at `foundation.spec.ts:645`); after fixing `foundation.spec.ts` and `coding-workspaces.spec.ts:64`, rerun 2 passed (31.4s), exit 0. **52 distinct selected tests pass** (logs `/tmp/eggui-c2-e2e.log`, `/tmp/eggui-c2-e2e-rerun.log`). |

## Migration and compatibility

- No database schema migration. Portable export adds serde-optional `cold_at_ms`/`retention_class` fields without changing `format_version`; legacy bundles import fail-closed and checksum verification is unchanged.
- `ScheduledTaskPatch.in_minutes` was already in the generated client type; the server now honors it for one-time reschedules and rejects past/zero values with the existing `invalid_schedule` 400.
- Attachment migration now requires the server stopped (data-directory lock with `data_dir_in_use` refusal) and holds the attachment barrier; `docs/hosting-deployment.md` documents the stop/migrate/restart procedure and backend cache.
- No new dependencies.

## Known limits and risks

- Live S3 migration and live-VM coding tests remain gated/ignored under the existing suite (13 ignored); local contract tests cover migration, GC-pending, coding git and notification logic.
- Pending-publication tracking is in-process and clears on completion/error/drop; a `SIGKILL` between bucket PUT and catalogue publication remains the documented un-catalogued-object window, with GC's existing age check as fallback.
- The focused E2E gate was Chromium only; cross-browser responsive/axe/media suites were not rerun in this cycle.
- 380 pre-existing `plans/closure/**` screenshot changes remain untouched and uncommitted.
- The prior UI commit `8224980` remains separate; this cycle's implementation is `499782e` and the closure record/plan/registry are the follow-up docs commit.

## Recommendation

**closed.** All 21 acceptance items are met. The owner's instruction authorizes continuing bug-hunt cycles up to five or until no bugs are found, so cycle 3 proceeds next.
