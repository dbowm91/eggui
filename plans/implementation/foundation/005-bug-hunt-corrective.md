# Foundation M005 — Bug-hunt corrective: integration bounds, storage/control safety, memory fidelity, coding isolation and web races

Status: **closed**, 2026-12-25. Implementation commit: `499782e3511804125663e0fac16434699d7381ef`; closure: [005-status](../../closure/foundation/005-status.md). No planned schema or API break; portable export gains optional fields. Repository baseline: `f451c2f` on `feat/auto-20261224-ac618ae5`; the unrelated prior tabs/agents UI work is committed separately as `8224980`. The 2026-12-24 cycle-2 `bugs.md` report was the source for this plan and is removed after plan creation.
Process: [planning process](../../003-planning-process.md). No new ADR.

## 1. Objective

Correct every confirmed defect found by the cycle-2 bug hunt: oversized image responses versus transport caps, SSE/RPC framing tolerance, attachment backend migration/GC races and header encoding, memory retention export/import and query fidelity, expired grant renewal, fail-closed bot budgets, control-plane split-brain placement, session-touch revival, work-item redirect clobbering, Postgres advisory-lock panic, host git-config execution and unbounded guest notification memory, and the listed web state/settings/editor races and feedback gaps.

Primary classes: correctness and security — response bounds, crash/concurrency safety, data fidelity, tenant/session isolation, host escape prevention and client request ownership.

## 2. Readiness and dependencies

- **Hard:** none. All affected crates and web modules are already present; no new dependency is required.
- **Interface:** existing HTTP API shapes stay unchanged except the already-generated `ScheduledTaskPatch.in_minutes` field is now honored by the server; no client API type regeneration is expected unless the Rust DTO changes its shape. Portable export gains serde-optional retention/cold fields without a format-version bump, following the existing `retention_class` pattern: old bundles still deserialize and import, while older readers reject new bundles via the checksum.
- **Operational:** Node 22.23.5 at `/opt/homebrew/opt/node@22/bin`; build `web/dist` before Rust gates; use isolated E2E ports 4183–4186 and default `target/e2e-data`/`target/e2e-config`; never touch the other worktree server on ports 4173/4174. Commit explicit paths only; preserve `plans/closure/**` screenshots and never `git add -A`.

## 3. Inspected current-state evidence

Cycle-2 verification confirmed the following source contracts (line references are baseline pre-change):

- Integrations: `crates/eggui-integrations/src/images.rs:24,88,96,106,121-124,397`; `catalog.rs:113-115`; `sse.rs:1-160`; `openai.rs:630-750`; `eggsearch.rs:880-1010`; docs `architecture/providers-and-events.md:9,96-97`, `architecture/attachments.md:85-86`.
- Storage: `crates/eggui-server/src/blob_ops/migrate.rs:191-196`; `blob_ops/gate.rs:1-260`; `blob_service.rs:80-380`; `main.rs:3330-3470,3860-3970,4160-4320,4420-4570,5556-5922,11446-11665`; `coding/artifacts.rs:930-1000`; `local_ops.rs:130-210`; `accounts/paths.rs`, `accounts/runtime.rs`, `accounts/registry.rs:130-325`; `docs/hosting-deployment.md:640-730`.
- Store/memory/bots: `crates/eggui-store/src/agent_memory.rs:456-464,547,559,2757-2775`; `bot_memory_maintenance.rs:195,255,280`; `portable.rs:167-207,262-265,1452-1490`; `agent_grants.rs:280-303,482,859-867`; `crates/eggui-server/src/bots/budget.rs:380-393,497`; `main.rs:12760-12800,24135-24170`; `architecture/bots.md:182-192`.
- Control plane: `crates/eggui-server/src/placement_admin.rs:1-430`; `account_move.rs:760-940,1595-1650`; `crates/eggui-control/src/lib.rs:905-970`; `postgres/sessions.rs:1-120`; `work_queue.rs:80-270`; `postgres/work_queue.rs:56-75`; `placement.rs:432-621`; `postgres/nodes.rs:1-80,280-490`; `session_touch.rs`; `worker_fleet.rs:1100-1200`; `docs/hosting-deployment.md:140-185,390-485`.
- Coding: `crates/eggui-server/src/coding/workspace.rs:800-930`; `coding/host.rs:1120-1300,1520-1650`; `coding/host_tests.rs:1672-1698`; empirical probe in `/tmp/git-filter-probe` confirmed default `git status` executes guest `core.fsmonitor`.
- Web state: `web/src/lib/app-state.svelte.ts:2680-3010,3890-4290,4320-4500,5030-5170,5285-5375`; `space-state.svelte.ts:1-700`; `owner-queue-state.svelte.ts`; `agents-state.svelte.ts`; `WorkItemsPage.svelte:80-210`; `MessageList.svelte:140-190`; `WidgetSurface.svelte:86`; `scheduled.ts`, `ScheduledTaskEditor.svelte`, `ScheduledTaskPatch`/`scheduled_tasks.rs:1300-1590`, `schedule.rs:390-480`; `WorkspaceManagerDialog.svelte:1-370`; `ConnectionEditor.svelte`; `BrowserSettings.svelte:1-140`; `ForcePasswordChange.svelte:1-130`; `PageEditableText.svelte`; `PageBlockEditor.svelte:1-390`; `PageEditor.svelte:240-340`; `inline-format.ts`; `markdown.ts:1-230`.
- Baseline checks: web 153 files / 1,450 tests passed; Rust 2,312 passed, 13 ignored, 0 failed.

## 4. Invariants and non-goals

- Preserve existing API shapes, event ordering/replay, auth boundaries, audit logs, and serialized chat/provider formats. Only the scheduled-task patch honors an already-existing schema field; no new route or response shape is planned.
- Image responses may be larger than ordinary text responses, but decoded image bytes must still obey `IMAGE_OUTPUT_MAX_BYTES`; bounds must be checked before buffering/decoding past the cap.
- Attachment migration must never turn a missing/empty legacy directory into a successful zero-record backend flip; a running server must not keep serving a stale cached backend after an offline flip.
- GC must not delete an object while an upload/persist is between S3 PUT and row publication; pending publication must be marked before PUT and serialized with deletion.
- Portable export/import must preserve retention class and cold timestamps for episodes and summary nodes; legacy bundles without the fields still import fail-closed as `archive`/no cold timestamp; new bundles remain checksum-valid.
- Budget gates must fail closed for bot-owned/root-agent-owned runs on ledger errors or missing budget rows. Ordinary non-bot chats remain unaffected.
- HTTP account placement must never change `node_id` to a different node behind an operator's back without the explicit export/import/place procedure; initial placement and same-node re-placement remain allowed.
- Session touch writes must be monotonic and must not revive a revoked session or a session already expired at the touch's enqueue time.
- Work-item redirect must be fenced against stale leases; a losing/stale redirect must not overwrite a live row or permit duplicate execution.
- Host `git` for `changed_paths` must ignore guest-controlled config, hooks, fsmonitor, pager and optional index locks; it must still classify git/non-git directories as before.
- Guest notification channels must be bounded; backpressure must preserve notification ordering and a reliable close marker without unbounded host memory.
- Web fixes must prevent cross-conversation/page/agent/workspace state bleed, prevent duplicate submissions, preserve typed drafts unless explicitly confirmed, and keep existing successful flows unchanged.

Reviewed non-goals/known limits (not fixed in M005; recorded so they are not re-reported): S3 shipped-dir fallback, unsigned S3 access, router login username enumeration, cross-midnight charge day key, global cold sweep after folder consolidation, fail-open memory policy for incognito/folder defaults, plugin `readOnlyHint` override, multi-bot `owner_root_agent` selection, SQLite pool round-robin performance, slow-drip provider total deadlines, browser DNS-rebinding TOCTOU, artifact capture race with live guest sessions.

## 5. Expected changes by work package

### WP1 — Integrations (INT-01, INT-02, INT-03)

- **INT-01:** In `crates/eggui-integrations/src/images.rs`, read image-generation responses with an image-specific body limit sized for `IMAGE_OUTPUT_MAX_BYTES` base64 + JSON overhead (e.g. `4 * ceil(IMAGE_OUTPUT_MAX_BYTES / 3) + 64 KiB`), using `connection.max_response_bytes.max(image_limit)` or a dedicated bounded read path. Keep the post-decode 12 MiB check and reject decoded output over the cap. Update `architecture/providers-and-events.md` / `architecture/attachments.md` if they state the transport cap. Tests: default 2 MiB connection succeeds for a >1.5 MiB decoded image (within 12 MiB); decoded output over 12 MiB fails with the existing too-large error; no full-body over-cap buffering.
- **INT-02:** In `sse.rs`, normalize CR/LF/CRLF line endings, count comment/blank lines toward the 64 KiB event-byte cap, and keep byte-split/multiline data behavior documented at `architecture/providers-and-events.md:9`. In `openai.rs`, recognize `[DONE]` after trimming whitespace (and for multiline data where applicable). Add tests for CR-only streams, CRLF splits across chunks, repeated comment lines exceeding 64 KiB, and `[DONE]` with trailing whitespace/multiline framing. Audit every `SseDecoder` consumer and keep event ordering/error mapping intact.
- **INT-03:** In `eggsearch.rs`, replace the per-line JSON parse in `post_rpc` with an SSE frame accumulator: collect all `data:` lines (accepting `data: ` and `data:`), ignore comments/other fields, dispatch on blank-line boundary by joining data with `\n` and parsing the resulting JSON (with a safe fallback for non-SSE JSON responses). Preserve the bounded read from RUST-01. Tests: multi-line JSON event, no-space `data:{...}`, comment/keepalive handling, malformed frame error, and bounded response behavior.

### WP2 — Server storage and attachments (STO-01, STO-02, STO-03)

- **STO-01:** In `blob_ops/migrate.rs`, make `read_legacy_records` return an error on a missing legacy directory/index instead of `Ok(Vec::new())` unless the caller has a validated empty-directory case. Only flip the account backend after the records are loaded and migrated. In `blob_service.rs`, acquire the attachment barrier and the data-directory/server lock for the migration CLI (or otherwise refuse while the server holds the lock) so a live process cannot keep writing local rows; make sure the lock is released on error. In `docs/hosting-deployment.md`, update the migration procedure to stop the server, run migration, and restart, explaining that the running server caches the account backend. Tests: missing legacy records refuses and leaves backend local; successful migration flips and reads back records; lock contention/stop-server behavior is covered where the existing test harness permits.
- **STO-02:** Add pending-publication tracking shared between upload/persist paths and GC. In `AttachmentBackend`/`AttachmentStore` (`main.rs` around `3330-3470,4160-4570`), mark an object pending before the S3 PUT and keep it marked until the database row is published (or the operation fails/cleans up), using an RAII guard or equivalent. Cover staged uploads (`prepare_file` through `publish_file`, including error paths), non-staged `AttachmentBackend::put`, generated images and `put_artifact`. In `sweep_blob_objects`/`blob_ops::gc`, skip objects currently pending and serialize the pending check with deletion so a new mark cannot race a delete after the check (use an async-capable registry/guard or a shared lock held across the reference check + delete). Do not hold a `std::sync::Mutex` across an await on a hot request path. Add a deterministic seam/test proving GC skips a pending object and that a completed publication is still collected later; keep the 24h TTL behavior otherwise.
- **STO-03:** Replace `url::form_urlencoded::byte_serialize` in `attachment_disposition` with RFC 5987 attr-char percent encoding for `filename*` (space = `%20`) while retaining a safe ASCII fallback `filename` with quotes/backslashes/control characters sanitized. Tests: spaces, non-ASCII UTF-8, quotes/backslashes, existing ASCII names.

### WP3 — Store, memory and bots (MEM-01, MEM-02, MEM-03, BOT-01)

- **MEM-01:** Add `AND retention_class IN ('hot','warm')` to all four episode/summary queries in `agent_memory_context_with_cursor` (episodes and summary levels at `agent_memory.rs:2757-2775`), matching the sibling readers. Add a store test that a cold/archived row with `cold_at_ms IS NULL` is excluded while hot/warm rows remain included.
- **MEM-02:** In `portable.rs`, add serde-optional `cold_at_ms: Option<i64>` to `PortableMemoryEpisode` and `retention_class: Option<String>` + `cold_at_ms: Option<i64>` to `PortableMemorySummaryNode`, following the existing `retention_class` comment/pattern (`#[serde(default, skip_serializing_if = "Option::is_none")]`). Export the new columns from `memory_episodes`/`memory_summary_nodes`; import them in the existing `format_version >= 9` path, keeping legacy missing values fail-closed (`retention_class.unwrap_or("archive")`, `cold_at_ms` as None) and inserting retention/cold for new bundles. Do not bump `format_version`; verify old bundles without the fields still import and new bundles round-trip retention/cold. Add tests for episode + summary-node retention/cold preservation and legacy bundle behavior.
- **MEM-03:** In `agent_grants.rs:859-867`, include the expiry predicate `(expires_at_ms IS NULL OR expires_at_ms > ?3)` (using the current `now`) in the existing-grant probe so an expired autonomous grant does not block a new grant. Preserve ordering/revocation behavior. Test: create an expired grant, call `grant_autonomous_capability` again, and verify a fresh active grant is held; an active existing grant still deduplicates.
- **BOT-01:** Make budget gates fail closed. In `bots/budget.rs`, `budget_exhausted` must return true for `Ok(None)` and store errors (log the error) while preserving the positive-allowance false path. In `main.rs`, `start_run` must not treat a `bot_for_conversation` store error as an ordinary non-bot chat and must refuse bot runs when `bot_budget` errors or returns no row for an existing bot (use an existing failure response pattern/status; record a clear error code). In `root_agent_budget_exhausted`, propagate parent lookup errors/cycles, missing/err budget and `root_agent_usage_rollup` errors as exhausted (fail closed) rather than defaulting to zero. Keep non-bot chats unaffected. Add tests for missing/deleted bot budget rows and for the fail-closed helpers where the test state can inject a closed/failing store.

### WP4 — Control plane (CTL-01, CTL-02, CTL-03, CTL-04)

- **CTL-01:** In `placement_admin::move_account`, read the current placement before writing. If a placement exists on a different node, refuse the HTTP move with a conflict (`409`, stable code such as `account_move_required`) explaining that cross-node moves require the operator `account export`/`import`/`place` procedure (or the CLI `account place`), so the target cannot become ready with stale bytes and the move journal/`complete_move` is not bypassed. Keep initial placement (no current placement) and same-node re-placement allowed. Keep the lower-level `account_move::place_account` behavior for the CLI/export-import flow. Update the `placement_admin.rs` header/doc and the route row/paragraph in `docs/hosting-deployment.md`. Add handler/helper tests for cross-node refusal, initial placement and same-node behavior, and ensure the CLI tests (`account_move.rs:1595`, `two_node.rs`) still pass.
- **CTL-02:** Fix `touch_session` in both `crates/eggui-control/src/lib.rs` and `postgres/sessions.rs`: update only `WHERE id=?1 AND revoked_at_ms IS NULL AND expires_at_ms > ?2` (using the touch's enqueue `last_seen_at_ms`), with monotonic `last_seen_at_ms = MAX(last_seen_at_ms, ?2)` (Postgres `GREATEST`) and `expires_at_ms = MAX(expires_at_ms, ?3)` so delayed/out-of-order touches cannot shorten or revive. Add SQLite tests (and Postgres contract tests if available) for revoked sessions, already-expired-at-enqueue sessions, and monotonic updates. Keep the async writer bounded/coalesced.
- **CTL-03:** Add a fenced work-item redirect operation in the control plane (SQLite + Postgres + `backend.rs` dispatch): update only a row matching `id`, `state='leased'`, the expected `lease_owner`, and `attempts`, setting `node_id` to the owning node, state back to queued, attempts decremented, and clearing lease/error fields as appropriate; return whether the row moved. Replace the `WrongNode` clone/upsert path in `worker_fleet.rs:1144-1159` with this fenced redirect. Ensure a stale redirect after lease reclaim cannot overwrite the live row, and the item is not executed twice. Add SQLite tests for successful redirect, stale lease-owner no-clobber, stale attempts no-clobber and queue claim after redirect; add Postgres parity where the test harness supports it.
- **CTL-04:** Change `postgres/nodes.rs::lock_account` from `.expect(...)` to `Result<(), ControlError>` and propagate `?` through `place_account`, `begin_move`, `complete_move` and `abort_move` (any helper callers). Keep SQLite behavior unchanged. Add a compile/behavior check; where Postgres test support exists, cover lock failure propagation.

### WP5 — Coding sandbox (COD-01, COD-02)

- **COD-01:** Harden `coding/workspace.rs::changed_paths()`: use `Command::new("git")` with sanitized env (`env_clear`, restore `PATH`), `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_PAGER=cat`, and args `--no-optional-locks -c core.fsmonitor=false -c core.hooksPath=/dev/null -c core.pager=cat -C <root> status --porcelain`. Keep the 10s timeout and output cap; preserve the existing git-repo vs non-repo return behavior. Add a regression test that writes a workspace `.git/config` with a `core.fsmonitor` script touching a sentinel file and asserts `changed_paths` does not create the sentinel, plus existing git-status tests (including non-repo). Ensure no inherited `GIT_*` env from the server leaks in.
- **COD-02:** Replace the unbounded guest notification channel in `coding/host.rs` with a bounded `mpsc::channel` (capacity 64 or documented equivalent). Make frame handling await `send` for backpressure, preserve per-session notification ordering, and make `mark_closed` enqueue a close marker reliably: use `try_send` and, when full, spawn a task that awaits `send(closed_event())` so the marker follows queued events without blocking the caller. Update the reader loop to await frame handling and ensure channel closure/cleanup releases memory. Add a flood test proving a guest can enqueue only the bounded number of notifications without a consumer and recovery/drain still delivers events in order.

### WP6 — Web state, conversation and workspace/interaction races (WEB-01–WEB-08, WEB-11)

- **WEB-01 (`app-state.svelte.ts`):** In `uploadOne`, capture the owner conversation/key at upload start. Persist completion to the owner's pending-attachment key regardless of current selection, but append/mutate visible `pendingAttachments`/progress only if that owner is still selected. Ensure success/error cleanup does not touch the newly selected conversation's composer or uploads. Add deferred-upload tests: start in A, switch to B, finish A, assert B is unchanged and switching back to A shows A's file.
- **WEB-02 (`space-state.svelte.ts`):** In `save`, `toggleChecklist`, `createAssetReference`, `addAssetReference`, `removeAsset`, and `loadRevisions`, capture the page id and `pageToken` before awaits and guard every post-await mutation/error/notice/revision application (`pageToken` unchanged and `current?.id === pageId`). Late responses for A must not overwrite B's `current`, drafts, dirty/base content, saving flags or revisions. Add tests with deferred API promises and page switches.
- **WEB-03 (`app-state.svelte.ts`, `MessageList.svelte`):** Add a synchronous in-flight latch to `retryLastRun` and `regenerate` (shared with or analogous to `sendText`), snapshot the owner conversation/run before the await, and apply `activeRun`, live state, `setConversationGenerating` and `monitorRun` only when the owner is still selected (while still tracking the run for its own conversation where the existing design requires it). Prevent double-submit; disable the retry/regenerate controls while generating/submitting. Add tests for double-click dedupe and switching chats during the POST.
- **WEB-04 (`owner-queue-state.svelte.ts`):** Add a request generation/token to `refresh` so post-mutation `answer`/`answerRootQuestion`/`promote`/`reject` force a fresh fetch and stale pre-mutation responses cannot win; ensure `inFlight` clearing only applies to the current generation. Token-guard `loadQuarantine` against out-of-order results. Make `reset()` bump the generation, clear `inFlight`, and invalidate quarantine/refresh work. Add tests with deferred fetches and a reset during pending work.
- **WEB-05 (`agents-state.svelte.ts`):** Guard `runAction` rollback, error assignment and `actionPending` clearing by the route/request identity or version captured at action start; never restore an old tree/detail or clear a newer action's pending flag after navigating to agent B or starting a newer load/action. Keep the success path's current behavior. Add a deferred action test that navigates/loads B before failure and asserts B's state survives.
- **WEB-06 (`app-state.svelte.ts`, `space-state.svelte.ts`):** Add `spaceState.reset()` that clears pages/current/drafts/tokens/errors/flags and invalidates in-flight requests (using the same token/generation approach as WEB-02). Import/call `ownerQueueState.reset()`, `agentsState.reset()` and `spaceState.reset()` from `teardownWorkspace()` alongside the existing resets. Add a teardown test with pending state/requests asserting all three are cleared/invalidated.
- **WEB-07 (`WorkItemsPage.svelte`):** In `loadUntilRequested`, keep paging until the requested item is found or the cursor is exhausted (within a safe total bound), and when it is not found surface a visible “item not found” notice instead of silently clearing `requestedItemId` and selecting the first row. Preserve filter/selection behavior and update `WorkItemsPage.test.ts`.
- **WEB-08 (`app-state.svelte.ts`):** In `sendWidgetText`, capture the owner conversation before the confirmation await and verify it is still selected before mutating/sending; snapshot any existing typed draft/owner. If the composer has a non-empty draft, make the confirmation state that the widget message will replace it (or otherwise avoid silent loss); on cancellation/failure restore the prior draft/owner per explicit behavior. Add tests for prior typed draft + confirm, owner switch during confirmation, and send failure.
- **WEB-11 (`app-state.svelte.ts`, `ConnectionEditor.svelte`):** Add a synchronous `connectionSaving` latch set before the save await and cleared in `finally`; guard `saveConnection()` against re-entry. Disable submit and relevant close/cancel/preset controls while saving in `ConnectionEditor` (keep offline behavior). Add a deferred-save test proving two quick submits issue one POST and the editor re-enables after resolution/failure.

### WP7 — Web settings, scheduled tasks and editor rendering (WEB-09, WEB-10, WEB-12–WEB-16)

- **WEB-09 (`WorkspaceManagerDialog.svelte`):** Add a scan request token/owner check to `toggleClean`/`scan`; ignore stale scan responses whose workspace no longer matches `cleaningId`, and disable clean/delete actions while a scan or delete is busy as appropriate. Ensure `deleteSelected`/`deleteEntry` always operate on the current workspace's tree and do not use another workspace's stale artifact/root entries. Add a deferred-scan test: start A, switch to B, resolve A's scan, assert B's listing/deletion targets remain intact.
- **WEB-10 (`scheduled.ts`, `ScheduledTaskEditor.svelte`, `scheduled_tasks.rs`):** Add `in_minutes: Option<i64>` to server `PatchTaskInput`, include it in `schedule_fields_present`, and pass it into `ScheduleRequest`; ensure the patch/build path prefers the new `in_minutes` for one-time tasks (matching create semantics and future validation). Derive the editor's `draftFromTask` minutes from the remaining time until `once_at_ms` (bounded 1..10080 with a sensible fallback when past/missing) instead of hardcoding 60. Keep generated `ScheduledTaskPatch` compatible (already exposes `in_minutes`). Add frontend and Rust tests for editing a one-time task to a new future time and rejecting a past time.
- **WEB-12 (`BrowserSettings.svelte`):** Track a dirty flag / last-synced value so `hostsText` is initialized from `app.browserAllowedHosts` only when not editing (and after a successful save), rather than overwriting unsaved typing whenever `browserAllowedHosts` identity changes on an unrelated settings update (such as Headed toggle). Add a component/state test if existing coverage permits.
- **WEB-13 (`ForcePasswordChange.svelte`):** When confirmation is non-empty and does not match, render a visible inline mismatch message, set `aria-invalid` and `aria-describedby` on the confirmation field, and keep the submit disabled (explaining why). Ensure matching clears the message/attributes. Add a component test if present.
- **WEB-14 (`PageEditableText.svelte`, `PageBlockEditor.svelte`):** Snapshot the original HTML/source on edit start; Escape must restore the original content and cancel pending changes, and the blur triggered by Escape must not commit the restored value again. Wire `oncancel` from `PageBlockEditor` (including pending new-block cleanup) so the parent's source/draft and focus state are restored consistently. Add a component test for Escape vs blur.
- **WEB-15 (`inline-format.ts`, `markdown.ts`):** Introduce a shared safe-link helper allowing `http:`/`https:` and scheme-less relative links (`/`, `#`, relative paths), and apply it in `applyInlineLink` and `markdown.ts` `case 'a'`; unwrap unsafe schemes (`javascript:`, `data:`, etc.) to their inner text when serializing. Keep DOMPurify rendering unchanged. Update `inline-format.test.ts`/`markdown.test.ts`.
- **WEB-16 (`markdown.ts`):** In `case 'code'`, serialize raw `element.textContent` (not already-escaped `inner`) and choose a backtick fence longer than the longest backtick run in the text with CommonMark-required padding, so literal backticks round-trip correctly. Add markdown serialization/round-trip tests.

### WP8 — Verification, docs and closure

Run focused tests per package, then all web/Rust gates, focused E2E specs, update docs and closure. `bugs.md` is deleted before implementation begins; closure records map every finding ID to code/tests/evidence.

## 6. Ordered work packages

1. **WP1 Integrations** — image body cap, SSE/DONE/comment accounting, Eggsearch SSE RPC parser; run `cargo test -p eggui-integrations`.
2. **WP2 Storage** — migration safety, GC pending publication seam, RFC 5987 disposition; run focused `eggui-server` tests.
3. **WP3 Store/memory/bots** — memory retention filter, portable fidelity, grant expiry, fail-closed budgets; run `cargo test -p eggui-store` and focused `eggui-server` budget tests.
4. **WP4 Control plane** — placement refusal, touch_session guards, fenced redirect, advisory lock Result; run `cargo test -p eggui-control` plus focused server placement/worker tests.
5. **WP5 Coding** — git hardening and bounded notification channel; run `cargo test -p eggui-server coding::` plus host tests.
6. **WP6 Web state/conversation** — WEB-01–WEB-08 and WEB-11; run focused Vitest specs, then `npm run check`.
7. **WP7 Web settings/editor** — WEB-09, WEB-10, WEB-12–WEB-16; run focused Vitest specs, then `npm run check`.
8. **WP8 Gates, docs, closure** — full web and Rust suites, build/asset-budget/client-types, focused Chromium E2E (with evidence redirected to `/tmp` where specs hardcode repo paths), write `plans/closure/foundation/005-status.md`, update plan status/registry if needed, commit explicit paths, push, then decide whether another cycle is warranted.

## 7. Crash, cancel, error, and concurrency semantics

- Pending publication guards clear on every success/error/cancellation path; GC deletion is ordered with pending registration, never deleting a marked object and never treating a pending object as unreferenced. A crashed process leaves no durable pending marker; GC's existing age check remains the fallback.
- Migration errors leave the account backend unchanged; the CLI lock is released on error; a running server is refused rather than allowed to keep a stale backend cache.
- Budget store failures terminate/refuse the bot or root-agent run conservatively rather than allowing provider calls; ordinary chats never take that path.
- Cross-node HTTP placement returns 409 before mutating; the CLI export/import/place flow retains its move journal and `complete_move` semantics.
- Session touches are monotonic and guarded by revocation/enqueue expiry; delayed writes cannot reset `last_seen` backwards or revive an expired/revoked session.
- Redirected work items are only updated by the matching lease owner/attempts; stale workers observe no-op and cannot clobber a newer lease.
- Guest notification backpressure blocks the guest reader rather than growing host memory; close markers remain ordered after queued notifications.
- Web ownership guards use captured owner/token values; late responses/errors never mutate a newer selection. Reset/generation bumps invalidate in-flight work so sign-out cannot repopulate state.
- Editable-text Escape restores the pre-edit value and suppresses the blur commit; unsafe links unwrap without leaving executable Markdown.

## 8. Migration and compatibility

- **Portable export:** New optional fields appear in new bundles; missing fields in legacy bundles remain accepted and import fail-closed (`archive` retention, no cold timestamp). No format-version bump; checksum protection remains. Existing bundle tests and format ladder tests must pass.
- **Scheduled tasks:** Server accepts `in_minutes` in patch input (already in generated schema); existing clients that omit it keep prior behavior. One-time edit now updates `once_at_ms` via the normal schedule builder. No schema migration.
- **No DB schema migrations:** All Rust changes operate on existing columns/tables. No client API DTO shape change is expected beyond server honoring an existing field; regenerate types only if the generated interface actually changes.
- **Docs:** `docs/hosting-deployment.md` migration and placement sections; `architecture/providers-and-events.md`/`architecture/attachments.md` if limit wording changes; plan status and closure record.

## 9. Focused and broad tests

- Rust focused: `cargo test -p eggui-integrations`; `cargo test -p eggui-store`; `cargo test -p eggui-control`; focused `eggui-server` test filters for storage/migration/GC, memory context, budget, placement, worker fleet, coding workspace/host. Add regression tests for every finding listed above (unit where pure, integration/seam where concurrency/locking is involved).
- Web focused: new/extended Vitest specs for each WEB finding, including deferred promises for race paths; run `npm run test -- <spec>` or `npx vitest run <spec>` as appropriate while iterating.
- Broad: `npm run check`, `npm run test`, `npm run build`, `npm run asset-budget`, `npm run check:client-api-types`; `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --all-targets --locked -- --test-threads=1`.
- E2E focused Chromium on isolated ports 4183–4186 after WAL checkpoint, using temp evidence-redirected copies for specs that write `plans/closure/**` (`agents-console`, `library`, `space-m001`, `tab-scroll`, `attachments-m005`, `tasks`, `responsive-a11y`, etc.). Do not leave temp specs behind.

## 10. Verification commands

```bash
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
cd /Users/davidbowman/projects/eggui/.worktrees/feat-auto-20261224-ac618ae5
# focused packages while iterating
cargo test -p eggui-integrations
cargo test -p eggui-store
cargo test -p eggui-control
cargo test -p eggui-server <filter> -- --test-threads=1
cd web && npm run check && npm run test && npm run build && npm run asset-budget && npm run check:client-api-types && cd ..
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

- `docs/hosting-deployment.md`: stop-server attachment migration procedure and backend-cache note; placement route semantics and cross-node conflict; session-touch guarantee remains accurate after SQL fix.
- `architecture/providers-and-events.md`, `architecture/attachments.md`: image transport cap and SSE framing wording if needed.
- `plans/closure/foundation/005-status.md`: requirements-to-evidence matrix for all 32 findings, exact commands/results, known limits, recommendation.
- `plans/implementation/foundation/005-bug-hunt-corrective.md`: mark closed with implementation commit/evidence at completion.
- `bugs.md`: deleted after plan creation per process.

## 12. Acceptance

1. INT-01: a default-connection image response above the old 2 MiB limit (decoded <=12 MiB) succeeds; decoded >12 MiB is refused; docs match; tests prove the boundary.
2. INT-02: CR-only/CRLF/multiline SSE input and `[DONE]` variants behave per docs; comment lines count toward the 64 KiB event cap.
3. INT-03: Eggsearch RPC accepts multi-line/no-space SSE JSON events while retaining bounded reads and error behavior.
4. STO-01: missing legacy records refuse without flipping; migration holds the required lock/barrier and runs offline per docs; no live server can keep a stale backend silently.
5. STO-02: GC never deletes an object between PUT and publication; pending tracking is race-safe and tested; ordinary collection still works after TTL.
6. STO-03: `Content-Disposition` encodes spaces/non-ASCII/quotes correctly per RFC 5987.
7. MEM-01: cold/archived memory with null `cold_at_ms` is excluded from agent prompt context; hot/warm remain.
8. MEM-02: portable round-trip preserves episode and summary-node retention/cold fields; legacy bundles still import fail-closed; no format break.
9. MEM-03: expired autonomous grant can be renewed; active grant still deduplicates.
10. BOT-01: budget gates fail closed on store errors/missing rows; non-bot chats unaffected; tests cover conservative refusal.
11. CTL-01: HTTP placement refuses cross-node move with 409 and leaves placement untouched; initial/same-node placement still work; docs and tests updated; CLI flow intact.
12. CTL-02: delayed/out-of-order session touches are monotonic and cannot revive revoked/expired sessions; SQLite/PG parity tests.
13. CTL-03: stale work-item redirect cannot overwrite a live lease; successful redirect is fenced and tested in both backends; no duplicate execution.
14. CTL-04: Postgres advisory lock errors return `ControlError` instead of panicking.
15. COD-01: host `git status` ignores guest `.git/config`/fsmonitor; malicious-config test passes; git/non-git classification unchanged.
16. COD-02: guest notification queue is bounded, backpressured, ordered, and close markers reliable; flood test passes.
17. WEB-01/02/03/04/05/06: all listed cross-conversation/page/agent/queue races are guarded; teardown resets owner queue, agents and space state; deferred-promise regression tests pass.
18. WEB-07/08/11: deep links surface not-found instead of silent drop; widget send preserves/warns about drafts and owner; connection editor cannot double-submit; tests pass.
19. WEB-09/10: workspace scan/delete cannot cross workspaces; editing one-time task honors new time/past validation; tests and server patch tests pass.
20. WEB-12/13/14/15/16: browser draft dirty tracking, password mismatch feedback, editable-text Escape cancel, safe inline links and inline-code fence serialization are implemented with tests.
21. Full web gates, Rust fmt/clippy/test, and focused E2E pass; closure record written; changes committed/pushed explicitly without closure screenshots; cycle decision recorded.

## 13. Stop conditions

- Stop if a fix requires a schema migration, a public API shape change beyond `in_minutes`, or a new external dependency; report the requirement instead.
- Stop if portable checksum/format compatibility cannot be preserved with optional fields; report the exact bundle compatibility constraint.
- Stop if GC pending tracking cannot be made race-free without holding a lock across unrelated S3 operations; propose a bounded design before weakening the guarantee.
- Stop if a web fix requires changing an established UX contract (e.g., widget draft replacement) in a way not stated here; record the decision rather than silently altering behavior.
- Stop if new failures appear outside the plan; record them separately instead of masking.

## 14. Closure evidence and handoff

Write `plans/closure/foundation/005-status.md` with a 32-finding requirements-to-evidence matrix, exact gate commands/counts, focused E2E results, known limits, and recommendation. Keep the prior UI commit `8224980` separate from the bug-hunt commit. Commit explicit paths only; push both commits; decide whether a third bug-hunt cycle is warranted (stop after at most 5 cycles or when no bugs are found).
