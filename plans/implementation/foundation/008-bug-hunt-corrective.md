# Foundation M008 — Bug-hunt corrective: scheduled-task model binding validation and web state/race corrections

Status: **closed**, 2026-12-26. Repository baseline: `ddac316` on `feat/auto-20261224-ac618ae5` (cycle-4 closure; working tree clean except 380 pre-existing `plans/closure/**` screenshot entries). The cycle-5 `bugs.md` report is the source for this plan and is removed after plan creation. Implementation commit: `d7851df5c739b4ac711b255efca097897fd9a965`; closure record: [008-status.md](../../closure/foundation/008-status.md).
Process: [planning process](../../003-planning-process.md). No new ADR. No schema migration and no public API shape change.

## 1. Objective

Correct every confirmed defect found by the cycle-5 bug hunt: a scheduled-task `PATCH` that accepts an unknown or half model binding unlike create; plugin actions that share one busy id with no serialization and a plugin-list load with no request ordering; the add-from-library picker that applies stale search responses and leaks its debounce timer; an MCP kill-switch toggle whose refresh path no-ops while busy; in-flight model discovery that resurrects a deleted connection's cache and toast; editing a past prompt that irreversibly overwrites the unsent composer draft; and an import flow that re-reads the mode after validation and after the async apply while the select stays enabled.

Primary classes: correctness and data safety — input validation parity, concurrency/race safety, stale-response ownership, and preserving owner text across edits.

## 2. Readiness and dependencies

- **Hard:** none. All affected crates and web modules exist; no new dependency is required.
- **Interface:** No HTTP route or DTO shape change; no database migration. The scheduled-task PATCH route accepts the same JSON shape and now refuses half/unknown model bindings with the existing error codes (`invalid_task`, `connection_not_found`).
- **Operational:** Node 22.23.5 at `/opt/homebrew/opt/node@22/bin`; build `web/dist` before Rust gates; use isolated E2E ports 4183–4186 and default `target/e2e-data`/`target/e2e-config`; never touch the unrelated server on ports 4173/4174 (PID 26933). Commit explicit paths only; preserve the 380 pre-existing `plans/closure/**` screenshot entries untouched and never `git add -A`.

## 3. Inspected current-state evidence

Cycle-5 verification confirmed the following source contracts (line references are baseline pre-change):

- **Scheduled tasks:** `crates/eggui-server/src/scheduled_tasks.rs:1356-1413` (`create_task` verifies `state.providers.connection(&input.model_connection_id).await.is_some()` and returns 400 `connection_not_found`), `:1475-1610` (`patch_task` copies `model_connection_id`/`model_id` straight into the patch at `:1490-1491`), `:590-600` (`start_task_run` skips with `connection_not_found`), `crates/eggui-store/src/lib.rs:17416-17540` (`update_scheduled_task` validates the pair only when both fields are `Some` at `:17450-17454`), `:1208-1217` (`validate_model_reference` checks only non-empty/length). Sibling pattern: `crates/eggui-server/src/bots/mod.rs:477-512` (pair or neither, trimmed, existing connection). Handler test module: `crates/eggui-server/src/main.rs:46983-47024,48480-48680`.
- **Plugin state/UI:** `web/src/lib/app-state.svelte.ts:656-666` (plugin busy/loading fields), `:3769-3780` (`loadPlugins`, no token), `:3782-3796` (`addPlugin`, `pluginAddBusy`), `:3798-3812` (`updatePlugin`), `:3814-3828` (`removePlugin`), `:3830-3844` (`testPlugin`) — all unguarded and clearing `pluginBusyId` unconditionally; `:2727-2765` (`teardownWorkspace` resets `plugins`/`pluginsLoaded` only); `web/src/lib/components/settings/PluginSettings.svelte:223,227,234,242,298-299` (row disabling only matches its own id; add submit checks only `pluginAddBusy`). Tests: `web/src/lib/app-state.plugins.test.ts:85-126` (sequential only), `web/src/lib/components/settings/plugin-settings.test.ts`.
- **Add-from-library dialog:** `web/src/lib/components/chat/AddFromLibraryDialog.svelte:28-70` (`timer`, un-tokened `load`, reset effect, debounce, `attach`). No test references the component.
- **MCP state/UI:** `web/src/lib/mcp-state.svelte.ts:47-57` (`load` returns early while `loading || busy`), `:61-69` (`setKillSwitch` sets `busy='kill'` then `await this.load()`), `:106-133` (`remove`/`review` call `apply(await mcpList())` directly), `:137-141` (`refreshReview`). UI: `web/src/lib/components/settings/McpServersSection.svelte:32-36` (focus reload), `:123-133` (kill switch checkbox, `data-testid`). Test: `web/src/lib/components/settings/mcp-servers.test.ts:154-166` (mocks `mcpList` before clicking and asserts only the API call).
- **Connection discovery:** `web/src/lib/app-state.svelte.ts:3903-3919` (`loadModels` writes cache/storage after await), `:5452-5464` (`removeConnection` deletes connection, cache and storage), `:5475-5486` (`testConnection` writes cache/storage/toast after await), `web/src/lib/components/connections/ConnectionCard.svelte:35,40` (Test disabled only for its own id; Remove unguarded). No test references `loadModels`/`testConnection`.
- **Edit prompt/draft:** `web/src/lib/app-state.svelte.ts:4425-4431` (`editPrompt` overwrites `messageDraft`), `:4433-4437` (`cancelEdit` clears to `''`), `:5265-5277` (`saveDraft`/`saveDraftValue` persist to `eggui.draft.{conversationId}` and server), `:4027-4036` (edit submit clears `editingMessageId`), `:4067-4080` (post-send draft cleanup removes storage and calls `clearDraftApi`), `:2912-2924` (conversation switch clears `editingMessageId`), `:3922-3940` (`sendMessage` clears the draft when it still equals the submitted text), `:489` (`editingMessageId` field); `web/src/lib/components/chat/MessageItem.svelte:309`, `web/src/lib/components/chat/Composer.svelte:219-223,262-266,327-332`. No test references `editPrompt`/`cancelEdit`.
- **Import mode:** `web/src/lib/app-state.svelte.ts:680-683` (import fields), `:5295-5345` (`selectImportFile`, `preflightImport` uses `this.importMode` once, `applyImport` re-reads it for confirm/apply/post-clear), `web/src/lib/components/settings/SettingsPage.svelte:859-888` (mode select never disabled; buttons disabled by `importing`). No test references `importMode`/`preflightImport`/`applyImport`.
- **Baseline checks (cycle 4):** Rust fmt/clippy clean, 2,361 workspace tests passed / 0 failed / 13 ignored; web check 0 errors, 158 files / 1,504 tests passed, build and asset budget pass, client-api-types pass; focused Chromium E2E 29 passed.

## 4. Invariants and non-goals

- Scheduled-task PATCH keeps all existing field behavior (title, instructions, schedule edit, pause/resume, web_search, notification mode) and success status. A model binding moves as one pair: either neither field is sent (unchanged), or both are sent as non-empty trimmed strings and the connection exists. A one-field or empty/unknown binding returns 400 and leaves the stored task unchanged. Do not add model-id discovery validation (an offline owner can pin a known model id, matching bot patching).
- Plugin actions stay one-at-a-time across add/update/remove/test: a second action is a no-op instead of issuing overlapping requests; the busy indicator is owned by the first action until it settles; a stale load never overwrites a newer plugin list; teardown invalidates in-flight actions/loads. No plugin API route changes.
- Add-from-library dialog keeps its debounce (200 ms), 8-slot limit, selection/overflow semantics and attach behavior; only stale-response handling and timer/open cleanup change.
- MCP kill-switch still calls `setMcpKillSwitch` once, toasts the same success wording on success, and never lets a focus reload race a write; only the post-toggle list refresh applies the authoritative `mcpList()` result directly.
- Connection discovery keeps the existing explicit-only discovery model and cache format; removing a connection mid-discovery discards the late result/error/toast and cannot recreate the cache entry. Behavior for connections absent from `this.connections` at request start stays unchanged.
- Editing a past prompt remains non-destructive to the unsent composer draft: the pre-edit draft returns on cancel, on a switch away from the chat, and after a successful edit submit; edit submit still clears the draft that was submitted as an edit and normal sends still clear the draft normally. No change to when attachment uploads are disabled while editing.
- Import mode remains merge by default; changing the mode after validation invalidates the validation and preview so the owner re-validates under the chosen mode, and the select is disabled while importing. The apply path uses one captured mode for confirmation, request and post-import clearing; failure leaves the validated draft retryable.
- Reviewed non-goals/known limits (not fixed in M008; do not re-report): session-gate fail-open on undeclared future routes, router-process health/metrics listeners, slow-drip provider deadlines, cross-midnight charge day key, plugin metadata override, `cancel_run` handler-level deadline, agent connection existence deferred to dispatch, and web surfaces not fully re-audited in cycle 5 (Space pages, Library pages, admin/agents/queue UI, widget internals).

## 5. Expected changes by work package

### WP1 — Server: scheduled-task PATCH model binding validation (C5-R1)

- **C5-R1 (`crates/eggui-server/src/scheduled_tasks.rs`):** in `patch_task`, before applying the patch, validate the model pair when either `input.model_connection_id` or `input.model_id` is present:
  - `(Some(connection_id), Some(model_id))`: trim both; require non-empty `connection_id` (≤128 bytes) and `model_id` (≤512 bytes / store limits); require `state.providers.connection(&connection_id).await.is_some()`; otherwise return `api_error(StatusCode::BAD_REQUEST, "invalid_task", ...)` for an empty/oversized value or `api_error(StatusCode::BAD_REQUEST, "connection_not_found", "That provider connection was not found.")` for an unknown connection. Write the trimmed pair into `patch.model_connection_id` / `patch.model_id`.
  - `(Some(_), None)` or `(None, Some(_))`: return 400 `invalid_task` with a message stating that a model binding needs both a connection and a model.
  - `(None, None)`: leave both `None` (update unchanged), as today.
  - Keep all later checks (state, schedule, notification mode) and the store call unchanged; validation happens before any mutation or reschedule notification.
- **Tests (`crates/eggui-server/src/main.rs` test module beside `scheduled_task_patch_pauses_resumes_and_edits_without_losing_the_next_run`):** add a handler test that creates a scheduled task fixture and asserts: unknown connection with a model id → 400 `connection_not_found` and the stored binding unchanged; only `model_id` → 400 `invalid_task` and unchanged; only `model_connection_id` → 400 `invalid_task` and unchanged; empty model id → 400 `invalid_task`; a valid full pair (using the fixture connection or a second created connection) → 200 and the stored pair/task view updated to the trimmed values. Keep existing patch tests passing.

### WP2 — Web state: plugin serialization/load token, MCP refresh, connection delete race, edit draft backup, import mode capture (C5-W1 state, C5-W3, C5-W4, C5-W5, C5-W6 state)

- **C5-W1 (`web/src/lib/app-state.svelte.ts`):**
  - Add `private pluginActionToken = 0;` and `private pluginsLoadToken = 0;`.
  - `loadPlugins()`: capture `const token = ++this.pluginsLoadToken`; only the current token applies `this.plugins`/`this.pluginsLoaded`, sets `pluginsError`, or clears `pluginsLoading`. A stale load returns without touching state.
  - `updatePlugin`, `removePlugin`, `testPlugin`: early-return (`undefined`/`false`) when `this.pluginBusyId || this.pluginAddBusy`; capture `const token = ++this.pluginActionToken`; set `pluginBusyId = id`; clear it in `finally` only when `this.pluginActionToken === token`. Keep return values, error handling and `loadPlugins()` calls.
  - `addPlugin`: early-return `undefined` when `this.pluginAddBusy || this.pluginBusyId`; capture the same action token; clear `pluginAddBusy` only when still owned.
  - `teardownWorkspace()`: bump both tokens, clear `pluginBusyId`, `pluginAddBusy`, `pluginsLoading` and `pluginsError` beside the existing `plugins`/`pluginsLoaded` reset so sign-out cannot leave a stale busy state or let an old finish clear a new action.
  - Tests (`web/src/lib/app-state.plugins.test.ts`): deferred `api.testPlugin` for A then an attempted `updatePlugin('second', ...)` → `patchPlugin` not called, busy stays A; resolve A → busy clears and the update succeeds. Deferred `api.plugins` loads started in order and resolved in reverse → `app.plugins` reflects the last-started load; stale error does not overwrite a newer list. A reset/teardown-style token bump prevents a stale settlement from clearing a newer busy flag.
- **C5-W3 (`web/src/lib/mcp-state.svelte.ts`):** in `setKillSwitch`, after `setMcpKillSwitch` succeeds and `this.enabled` updates, fetch the authoritative list directly (`this.apply(await mcpList())`, set `this.loaded = true`) instead of calling the busy-guarded `load()`; handle a list-refresh failure by recording `this.error` with the existing list-load fallback message while still toasting the kill-switch success; a `setMcpKillSwitch` failure keeps the existing error path. Do not change `load()`'s busy guard or the other write paths.
  - Test (`web/src/lib/components/settings/mcp-servers.test.ts`): after the kill-switch click, `setMcpKillSwitch` resolves `{ enabled: false }` and `mcpList` returns a changed payload (e.g., server status/tool count changed); assert the rendered server reflects the refreshed payload and `mcpList` was called for the refresh.
- **C5-W4 (`web/src/lib/app-state.svelte.ts`):**
  - `loadModels(connectionId, selectDefault)`: capture `const known = this.connections.some(item => item.id === connectionId);` before awaiting; after `fetchModels` (and in the catch), if `known && !this.connections.some(item => item.id === connectionId)`, return without writing `modelsByConnection`, storage, default-model selection or `fail(cause)`; the `finally` continues to clear `checkingId` only when it still owns it. Preserve current behavior when `known` is false.
  - `testConnection(connection)`: capture the same `known` before awaiting; after `checkConnection`/`fetchModels` and in the catch/finally, discard cache writes, storage writes and success/error toasts when `known && !this.connections.some(item => item.id === connection.id)`; keep the `checkingId` ownership guard.
  - Tests (new `web/src/lib/app-state.connections.test.ts` or an existing app-state test file with the API mocks): mock `api.checkConnection`, `api.fetchModels` (and connections/delete as needed) with deferred promises; start `testConnection` for a connection present in `app.connections`, run `removeConnection` (confirm dialog mocked true) and resolve the check/models → assert no `modelsByConnection[id]`, no `eggui.models.{id}` storage entry, no success/error toast, and no selected-model change; assert the same for `loadModels` started before removal. Also assert a still-present connection still caches and selects as before.
- **C5-W5 (`web/src/lib/app-state.svelte.ts`):**
  - Add a non-reactive `private editDraftBackup: { content: string; ownerId: string } | null = null;` (or equivalent) beside the editing fields.
  - `editPrompt(id, content)`: if not already editing, stash `{ content: this.messageDraft, ownerId: this.selectedConversationId || this.draftOwnerId }`; if already editing to another message, keep the original stash. Set `editingMessageId`, `messageDraft = content`, `draftOwnerId = this.selectedConversationId` as today.
  - Add helper(s) to restore and persist the stashed draft under its owner (localStorage `eggui.draft.{ownerId}` plus the debounced `saveDraft` call, clearing any pending draft-save timer first).
  - `cancelEdit()`: restore the stashed content/owner into `messageDraft`/`draftOwnerId` and persist it under the current chat when it matches the edit owner; clear the stash and `editingMessageId`; with no stash behave as today (empty draft).
  - Conversation switch (`selectConversation`): before resetting editing state, if an edit is active, abandon it by restoring the stashed draft under the edit's owner (memory + storage + server), clear the stash and `editingMessageId`, and ensure the normal load of the newly selected conversation still replaces the composer with that chat's own draft (do not misattribute the restored text to the new chat).
  - Successful edit submit (`sendText` edit branch): after the edit branch/generation succeeds and the edit id is cleared, restore the stashed draft to the composer and persist it for that owner; skip the normal post-send `removeStorage(eggui.draft.*)`/`clearDraftApi` draft deletion for that edit submission while still clearing the submitted run's attachment draft keys. `sendMessage` must not clear the restored draft when it is left in `messageDraft` (capture whether the submission was an edit before calling `sendText`, or otherwise distinguish the restored draft from the submitted edit text).
  - Clear the stash on `clearConversation`/teardown and when a non-edit flow replaces the draft (`continueEditingCodingArtifact`); do not change `leaseConversation` semantics unexpectedly (if a lease switches chats during an edit, the abandoned edit restores to its own chat and the lease still restores the held chat draft afterwards).
  - Tests (new `web/src/lib/app-state.edit-draft.test.ts` or an existing app-state test file with the API mocks): type/set an unsent draft in a loaded conversation, `editPrompt('m1', 'old content')`, assert the composer shows the edit content and the original draft is stashed; `cancelEdit()` → `messageDraft` is the original draft, editing cleared, `eggui.draft.{id}` localStorage (and scheduled mock `saveDraft`) carries the original text. Simulate typing during edit (which overwrites storage) and verify cancel restores it. Switch to another conversation mid-edit and assert the original draft is restored under the original conversation's storage and the new chat gets its own draft. Drive a successful edit submission through `sendMessage`/`sendText` with mocked `createEditMessage`/`generateFromMessage` and assert the original draft returns to the composer and storage while the edit run starts; also assert an ordinary send still clears the draft.
- **C5-W6 (`web/src/lib/app-state.svelte.ts`):**
  - Add `importPreviewMode = $state<'merge' | 'replace' | null>(null);` (or equivalent private tracking) beside the import fields.
  - `selectImportFile`: reset `importPreviewMode = null` with the preview/draft.
  - `preflightImport`: capture `const mode = this.importMode` before the await, call `importBundle(bundle, mode, true)`, and on success record `importBundleDraft`, `importPreviewMode = mode`, and the preview; on failure leave prior state consistent (do not store the draft).
  - Add `setImportMode(mode: 'merge' | 'replace')`: ignore while `importing`; if the mode changes, set `importMode` and invalidate a validated draft (`importBundleDraft = null`, `importPreview = ''`, `importPreviewMode = null`) so the owner re-validates under the new mode.
  - `applyImport`: guard `!importBundleDraft || importing || importPreviewMode !== importMode` (the last should be unreachable through the setter but keeps validation/apply consistent); capture `const mode = this.importMode` once and use it for the replace confirmation, the `importBundle(..., mode, false)` call and the post-import `clearConversation()`/title decision. Clear `importPreviewMode` on success (and leave the draft/preview retryable on failure).
  - Tests (new `web/src/lib/app-state.import.test.ts`): mock `importBundle` (and list/folders/memory/draft APIs as needed) and `confirmDialog.ask`. Validate in merge mode, call `setImportMode('replace')` → validated draft/preview cleared and a second validate uses replace; apply → `importBundle` called with replace, preview false, and replace confirmation requested. Start `applyImport` in merge mode with a deferred `importBundle`, mutate `importMode` to `'replace'` while in flight, resolve → the merge apply clears no conversation (captured mode wins), and the `applyImport` confirm path was merge. Assert `setImportMode` is ignored while `importing`.

### WP3 — Web components: plugin controls, library dialog token/timer, import select (C5-W1 UI, C5-W2, C5-W6 UI)

- **C5-W1 UI (`web/src/lib/components/settings/PluginSettings.svelte`):** derive `const busy = $derived(app.pluginBusyId !== '' || app.pluginAddBusy);` (or equivalent) and use it to disable every row's Test/Enable/Remove controls while any plugin action is busy (keeping `Testing…` shown only for `app.pluginBusyId === plugin.id` and keeping Test disabled when `!plugin.enabled`); disable the Add plugin submit while `busy || !app.online`. Keep existing confirmation wording and flows.
  - Test (`web/src/lib/components/settings/plugin-settings.test.ts`): with two plugins seeded and `app.pluginBusyId = 'fixture'`, assert the other plugin's Test/Enable/Remove controls are disabled while the busy row shows `Testing…`; after clearing busy or resolving, controls enable. Existing single-plugin tests stay green.
- **C5-W2 (`web/src/lib/components/chat/AddFromLibraryDialog.svelte`):** add `let loadToken = 0;`; in `load()` capture `const token = ++loadToken` and ignore non-current resolutions, errors and loading clears; in the open/reset `$effect`, clear any pending debounce timer and bump `loadToken` when the dialog closes, and return a cleanup that clears the timer and bumps the token so unmount/close cannot apply a late response or fire a debounce after close. Keep `onSearch` debounce behavior (clear previous timer, schedule 200 ms) and existing selection/attach/overflow behavior.
  - Test (new `web/src/lib/components/chat/add-from-library-dialog.test.ts`): mock `../../api` `libraryAssets` with deferred promises; render with `open: true` (portal-aware `document.body` queries if bits-ui portals), type query A then query B so B resolves first, resolve A later, assert the displayed list is B's assets and that attaching uses B's assets. Also close the dialog with a pending debounce timer and assert no `libraryAssets` call fires for that pending search; a stale response after close does not throw or repopulate the reopened list before the new load resolves.
- **C5-W6 UI (`web/src/lib/components/settings/SettingsPage.svelte`):** bind the import mode select to `value={app.importMode}` with `onchange={(event) => app.setImportMode((event.currentTarget as HTMLSelectElement).value as 'merge' | 'replace')}` and `disabled={app.importing}`; keep the Validate/Apply buttons disabled while importing and the button label derived from `app.importMode`. The preview text should remain truthful for the validated mode (if a mode is shown, derive from the validated state, not a changed select).
  - Test: add a focused component test (in a new settings import test or in the existing settings component test that renders `SettingsPage` under the data section, following `bots-settings.test.ts` route/section setup) asserting the Import mode select is disabled while `app.importing` is true and enabled otherwise, and that Validate/Apply controls reflect `importing`. If rendering the full SettingsPage in the data section proves impractical in jsdom, cover the state transitions in WP2 and keep the template disabled binding with a minimal render assertion; record the choice in closure.

### WP4 — Verification, docs and closure

Run focused tests per package, then all web/Rust gates, focused Chromium E2E specs, update docs/closure, commit explicit paths and push. `bugs.md` is deleted before implementation begins; the closure record maps every finding ID to code/tests/evidence. Docs: update `architecture/scheduled-tasks.md` where it describes task creation/editing and the `connection_not_found` skip (state that PATCH validates a full existing model binding like create), and update any wording in `architecture/mcp.md` or plugin/import docs only if the fixes change documented behavior; otherwise leave docs unchanged and record the review.

## 6. Ordered work packages

1. **WP1 Rust server** — C5-R1 `patch_task` validation and handler regression tests; run focused `cargo test -p eggui-server scheduled_task` tests and `cargo check`.
2. **WP2 Web state** — C5-W1/C5-W3/C5-W4/C5-W5/C5-W6 app-state and MCP state fixes with deferred-promise regression tests; run focused vitest specs.
3. **WP3 Web components** — C5-W1 UI disabling, C5-W2 dialog tokens/timer + new component test, C5-W6 select disabling + test; run focused vitest specs and `npm run check`.
4. **WP4 Gates/docs/closure** — full web suite/check/build/asset-budget/client-types, Rust fmt/clippy/workspace tests, focused Chromium E2E (redirecting evidence writes to `/tmp` and cleaning temp copies), update docs/plan/registry/closure, commit explicit paths, push, then record the final cycle decision (stop after at most 5 cycles).

## 7. Crash, cancel, error, and concurrency semantics

- Scheduled task PATCH: validation runs before the store transaction; an invalid half/unknown binding returns 400 and changes nothing (title, schedule, state unaffected). A valid pair is persisted exactly as trimmed; run-time `connection_not_found` skipping remains the fallback for a connection deleted later.
- Plugin actions: one mutation (add/update/remove/test) at a time; a second call while busy returns its normal failure/undefined value without issuing an API request; the busy indicator clears only for the owning action token; plugin list loads are last-started-wins and a stale error never overwrites a newer list; teardown invalidates both tokens and clears busy/loading/error.
- MCP kill switch: a successful toggle updates `enabled`, applies the authoritative list from `mcpList()`, and toasts success; if the list refresh fails the kill-switch change still stands and the panel reports the list error; a failed toggle records/toasts the error and leaves `enabled` unchanged.
- Connection discovery: a late model list or check result for a connection that existed at request start and was removed before settlement is discarded entirely (cache, storage, default selection, toast); the `checkingId` owner guard still prevents one connection from clearing another's busy state; discovery for connections never in the list behaves as before.
- Edit draft: the stashed pre-edit draft is restored on cancel, on a conversation switch mid-edit (under the original chat), and after a successful edit submit; the composer shows the edit text while editing; ordinary sends keep clearing the submitted draft; teardown/clear drops the stash so nothing restores across sign-out.
- Import mode: the mode used for validation is recorded; changing it invalidates preview/validated draft; the select is disabled during import; one captured mode drives confirmation, apply and post-import clearing, so a concurrent mode state change cannot mismatch the applied mode. A failed import leaves the validated draft/preview retryable and does not clear the conversation.

## 8. Migration and compatibility

- No database schema migration; no route/DTO shape change; no new dependency.
- Scheduled task PATCH accepts the same payload; previously accepted half/unknown bindings now return 400 (intentional validation parity with create/bot patch). Existing tasks with an already-broken binding continue to skip their runs with `connection_not_found`.
- Web: no persisted state format change. New plugin action/load tokens, edit-draft stash and import preview-mode tracking are client-memory only; draft storage restoration uses the existing `eggui.draft.{id}` key and `saveDraft`/`clearDraft` API. The library picker keeps its search API and debounce; the MCP state keeps its API and server authority.
- Docs: update only wording affected by scheduled-task model validation (and any MCP/plugin/import doc if behavior described there changes); add closure evidence, plan status and registry updates.

## 9. Focused and broad tests

- Rust focused: `cargo test -p eggui-server scheduled_task -- --test-threads=1` (includes the new PATCH binding tests and existing scheduled handler tests), plus any focused test module name chosen. Add a regression test for C5-R1.
- Web focused: `npx vitest run src/lib/app-state.plugins.test.ts src/lib/components/settings/plugin-settings.test.ts src/lib/components/chat/add-from-library-dialog.test.ts src/lib/components/settings/mcp-servers.test.ts src/lib/app-state.connections.test.ts src/lib/app-state.edit-draft.test.ts src/lib/app-state.import.test.ts` (exact filenames as created), then `npm run check` and `npm run test`.
- Broad: `npm run check`, `npm run test`, `npm run build`, `npm run asset-budget`, `npm run check:client-api-types`; `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --all-targets --locked -- --test-threads=1`.
- E2E focused Chromium on isolated ports 4183–4186 after WAL checkpoint, using temp evidence-redirected copies for specs that write `plans/closure/**`: run the settings/plugins/MCP/connections/scheduled/import-related specs touched by these fixes (identify exact spec names in `web/e2e` during implementation); do not leave temp specs or evidence changes outside `/tmp`, and never touch PID 26933 on 4173/4174.

## 10. Verification commands

```bash
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
cd /Users/davidbowman/projects/eggui/.worktrees/feat-auto-20261224-ac618ae5
# focused while iterating
cargo test -p eggui-server scheduled_task -- --test-threads=1
cd web && npx vitest run src/lib/app-state.plugins.test.ts src/lib/components/settings/plugin-settings.test.ts src/lib/components/chat/add-from-library-dialog.test.ts src/lib/components/settings/mcp-servers.test.ts src/lib/app-state.connections.test.ts src/lib/app-state.edit-draft.test.ts src/lib/app-state.import.test.ts && npm run check && npm run test && npm run build && npm run asset-budget && npm run check:client-api-types && cd ..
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

- Review `architecture/scheduled-tasks.md` (task model reference and `connection_not_found` section) and update to state that PATCH validates a full, existing model binding; adjust any affected wording in `architecture/mcp.md`, plugin/import sections of `architecture/*.md`, or `docs/local-operations.md` only if the fixes change documented behavior.
- Add `plans/closure/foundation/008-status.md` with a seven-finding requirements-to-evidence matrix (C5-R1, C5-W1..C5-W6), exact gate commands/counts, focused E2E results, known limits, and recommendation, and record the final cycle decision.
- Update `plans/implementation/foundation/008-bug-hunt-corrective.md` status with the implementation commit/evidence and update `plans/registry.md` Foundation corrective row.
- Delete `bugs.md` after plan creation.

## 12. Acceptance

1. C5-R1: PATCH with an unknown connection returns 400 `connection_not_found` and leaves the task unchanged; a one-field or empty binding returns 400 `invalid_task` and leaves the task unchanged; a valid full pair updates and returns 200; existing scheduled-task patch behavior (title/instructions/schedule/pause/resume/mode) still passes.
2. C5-W1: a second plugin mutation while any plugin action is busy does not issue an overlapping API request and does not clear the owner's busy state; plugin list loads apply last-started-wins; teardown/reset invalidates stale actions; all plugin row actions and the add button disable while busy; state and component tests pass.
3. C5-W2: a stale library search response cannot replace a newer result; closing/unmounting clears the debounce timer and invalidates in-flight loads; attaching uses the assets matching the displayed query; component test passes.
4. C5-W3: toggling the MCP kill switch refreshes the server list from the authoritative `mcpList()` response and updates the rendered state; success/error handling remains truthful; component test passes.
5. C5-W4: a model discovery/test resolving after its connection was removed writes no cache or storage entry, selects no model, and toasts nothing; connections present at settlement still cache/select/toast as before; state tests pass.
6. C5-W5: cancelling an edit, switching conversations mid-edit, or successfully submitting an edit restores the pre-edit draft under its owner; ordinary sends still clear the submitted draft; state tests pass.
7. C5-W6: changing the import mode after validation invalidates the validated draft/preview; applying uses one captured mode for confirmation, request and post-import clearing; the select is disabled while importing; state and component tests (or recorded practical alternative) pass.
8. Full web gates (`check`, `test`, `build`, `asset-budget`, `check:client-api-types`), Rust fmt/clippy/workspace tests, and focused Chromium E2E pass; closure record written; changes committed/pushed explicitly without closure screenshots; final cycle decision recorded.

## 13. Stop conditions

- Stop if scheduled-task PATCH validation would require changing the API shape, adding a migration, or rejecting existing valid UI/API payloads (the web editor sends both fields; internal callers must keep working).
- Stop if serializing plugin actions would change established UX beyond disabling controls/no-op returns, or if it breaks the existing add/review confirmation flow.
- Stop if the library dialog cannot be rendered in the jsdom test harness without adding test-only production hooks; record a state-level alternative and verify the token/timer logic directly instead of weakening the component.
- Stop if restoring the edit draft would conflict with the conversation-lease or attachment-draft flows; report the conflict before redesigning those flows.
- Stop if import invalidation or mode capture would change the documented import semantics (merge/replace transactions, dry-run preview) or require server changes; record the decision.
- Stop if new failures appear outside the plan; record them separately instead of masking.

## 14. Closure evidence and handoff

Write `plans/closure/foundation/008-status.md` with a seven-finding requirements-to-evidence matrix (C5-R1, C5-W1..C5-W6), exact commands/results, focused E2E results, known risks, and recommendation, and record that this is cycle 5 of the owner's up-to-five-cycle bug-hunt instruction (stop after this cycle). Keep the cycle-4 closure commit `ddac316` and prior history intact; commit explicit paths only (never stage `plans/closure/**` screenshots), push to `origin feat/auto-20261224-ac618ae5`, and report the final outcome.
