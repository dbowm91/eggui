# Chat Milestone 007 — Projects as first-class workspaces

Status: **closed** (2026-11-09) at implementation commit `41deeb3`; see the [closure record](../../closure/chat/007-status.md). The hard dependency Chat M006 is closed in the same commit. [ADR-0012](../../adrs/ADR-0012-project-identity-and-project-instructions.md) is accepted, so the project identity and project-instruction decisions are settled.

Repository baseline at planning: `7c1c858` on `main` (2026-11-09), schema 14, export format 5. Baseline gates: 319 Rust tests, 399 web tests, 48 Playwright tests on Chromium. Reassess immediately before implementation; M006 will move the sidebar and app-state files.

Source roadmap: [`plans/subsystems/chat-roadmap.md`](../../subsystems/chat-roadmap.md)

Long-term requirements: [`plans/000-long-term-specification.md`](../../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../../002-long-term-roadmap.md), governance [`plans/003-planning-process.md`](../../003-planning-process.md).

Applicable ADRs: [ADR-0012](../../adrs/ADR-0012-project-identity-and-project-instructions.md) authorizes project identity, project instructions, schema 15, and export format 6. [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md) governs project memory isolation and deletion. [ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md) keeps Incognito as memory-off on a saved chat. [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) governs the CSP, Bits UI/Lucide, focus, and visual gates. [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) keeps the SPA compiled and embedded.

Primary class: capability

Companion plans: Chat M006 (`006-sidebar-navigation-shell.md`) is a hard dependency; it owns the resizable/collapsible sidebar shell, the undated Recents list, and the icon-only chat pin. M007 replaces the project chips inside that shell with project rows and adds project data. No other active plan.

## 1. Objective

Turn projects from a filter chip into a durable workspace with an identity, a lifecycle, and instructions. The owner can pin a project into the mixed Pinned section, give it an icon and color, start a chat inside it from the row, rename it, open project settings, change its memory mode, edit project instructions that apply to future runs, and delete it without deleting its chats. The same data survives export/restore and remains isolated from global memory and other projects.

Owner decisions recorded for this plan (2026-11-09):

- “Custom settings” means **project instructions only**; no per-project model, tool, web-search, or UI defaults.
- Pinned projects sit in the **Pinned section alongside pinned chats**, with no separate subgroup.
- Recents remains the **combined list** from M006, including chats assigned to projects.
- Deleting a project **keeps its chats** and moves them to Recents.
- The first slice keeps the **100 most recent conversation** cap; no pagination.
- Icons are **project-only**, optional, and not added to individual chats.

## 2. Readiness and dependencies

HARD: Chat M006 is closed. ADR-0012 is accepted. The baseline gates in section 11 are green at the implementation baseline.

INTERFACE: the existing `memory_mode` values and UI copy (`web/src/lib/memory.ts:45-57`); the conversation-instruction bound and snapshot pattern (`crates/eggui-store/src/lib.rs:2214`, `:2469`); the four run-creation paths and their snapshot behavior; the `instructions_snapshot` renderer (`crates/eggui-server/src/main.rs:3394`); the 1–5 import range and format selector (`crates/eggui-store/src/lib.rs:1873`, `:4555`); Bits UI Dialog; Lucide; the CSP.

SOFT: none.

OPERATIONAL: Chromium remains the required browser. A live provider smoke for project instructions is optional but recommended; the mock provider's `/__test/last-request` is sufficient for the automated gate. Record what remains untested.

## 3. Current implementation evidence

Inspected at `7c1c858`.

- Projects are `folders`. `FolderRecord` has only `id`, `name`, `created_at_ms`, and `memory_mode` (`crates/eggui-store/src/lib.rs:141-148`). `list_folders` selects those four columns and orders by name (`:1759-1777`); `create_folder` inserts name and timestamp (`:1779-1798`).
- The only folder mutation is `set_folder_memory_mode` (`crates/eggui-store/src/lib.rs:1112-1145`). The HTTP route is `PATCH /api/v1/folders/{id}` and accepts only `memory_mode` (`crates/eggui-server/src/main.rs:526-527`, `:2128-2149`). There is no rename, delete, pin, icon, color, or instructions endpoint.
- `create_conversation` takes no input and returns `folder_id: None`, `folder_name: None` (`crates/eggui-store/src/lib.rs:641-651`). `POST /api/v1/conversations` has no body extractor (`crates/eggui-server/src/main.rs:2765-2770`). The web client always creates an unfiled chat (`web/src/lib/api.ts:322-324`).
- The web `Folder` type has the same four fields (`web/src/lib/api.ts:24`). Projects render as filter chips plus an inline name-only create form (`web/src/lib/components/layout/SidebarContent.svelte:125-155`). There is no project row, menu, settings dialog, or icon.
- Project memory policy is already implemented end to end: the three modes are in the schema (`crates/eggui-store/migrations/0009_scoped_memory.sql`), the rules and copy live in `architecture/memory.md` and `web/src/lib/memory.ts`, and Settings → Memory exposes a per-project mode select plus project-memory counts (`web/src/lib/components/settings/MemoryManager.svelte:278-330`). The chat context panel shows the active mode and links to that Settings section (`web/src/lib/components/chat/ContextPanel.svelte:197-222`).
- Project instructions are not implemented. There is no `folders.instructions` column. The terminology says a project owns project-specific instructions (`plans/001-terminology-and-domain-model.md:10`), and ADR-0008 says they are explicit owner controls (`plans/adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md:52`), but no code reads or writes them.
- Conversation instructions are bounded to 8,000 bytes after trimming (`crates/eggui-store/src/lib.rs:2214-2220`) and snapshot per run. The same query is duplicated in `regenerate_message` (`:2448-2486`), `generate_for_user_message` (`:2488-2520`), and `begin_run` (`:2817-2882`); `retry_run` copies the prior snapshot (`:2960-2993`). The renderer wraps the snapshot at `crates/eggui-server/src/main.rs:3394-3405`.
- `RunRecord` lives in `eggui-core` and has `instructions_snapshot` with a serde default (`crates/eggui-core/src/lib.rs:574-591`). `row_run` reads 14 columns and indexes the snapshot at position 10 (`crates/eggui-store/src/lib.rs:5095-5120`). Adding a run column requires updating every run `SELECT`, not just the INSERT.
- Export formats are 3 (baseline), 4 (snapshots), and 5 (widgets), selected by the data present (`crates/eggui-store/src/lib.rs:1873-1886`); import accepts 1–5 (`:4555`). The checksum covers the serialized `data` object, so a new field changes the checksum. `FolderRecord` and `RunRecord` are both exported directly (`:429-442`).
- Deleting a folder currently has no store method. Foreign keys are on (`crates/eggui-store/src/lib.rs:3272`): `conversation_folders` cascades, `memories.folder_id` cascades (`crates/eggui-store/migrations/0010_memory_extraction.sql:51`), and `project_summaries.folder_id` cascades (`:17-22`). Conversations survive a folder delete, which is the owner's chosen behavior.
- The memory worker treats a missing folder as `project_only` because `folder_memory_mode` returns `None` and the worker unwraps to that default (`crates/eggui-server/src/memory_worker.rs:379-388`). A queued job after a project delete can therefore attempt to insert project memory with a deleted folder id and hit a foreign-key failure. M007 must make a missing folder a skip.
- The app CSP is `style-src 'self'` (`crates/eggui-server/src/plugins.rs:2253`). Project icon colors must use data attributes and CSS tokens, never inline styles. Project icon keys must be validated so they cannot inject markup or CSS.
- The existing browser suite depends on `Projects`, `Create project`, `All chats`, `Pinned conversations`, `Show archive`, and the project filter (`web/e2e/foundation.spec.ts:163`, `:586-608`; `web/e2e/memory.spec.ts:113-121`).

## 4. Invariants that must not regress

- Project memory isolation is unchanged. A project chat reads only its project memory and, under `inherit_global`, eligible global memory; it never writes global memory. `off` reads and writes none. No project can read another project's memory.
- Project instructions are explicit owner text, not memory. Extraction, summarization, retrieval, import, and the memory-search tool never rewrite or append to them.
- Project instructions never grant tools, credentials, network access, or permission to ignore the untrusted-data boundaries. The prompt states this.
- Each run's project and conversation instruction snapshots are immutable. Editing a project affects future runs only; replay, branches, exports, and retries keep the original snapshots.
- A retry reproduces the original prompt, including a null project snapshot from before M007.
- Project instructions never cross projects. An unfiled chat receives none. Moving a chat changes future runs only.
- Deleting a project keeps its conversations and unfiles them. Project-scoped memories, the project summary, and the project instructions are deleted; global memory is untouched.
- A queued or running memory job whose project disappeared must skip, not retry forever or write orphaned memory.
- Project icon and color are presentation metadata. They do not affect authorization, retrieval, tools, provider context, or memory.
- No chat-level icons. No per-project model/tool/web-search/UI defaults.
- Export format 6 carries the new fields; formats 1–5 still import; a bundle below 6 carrying project metadata is rejected, not silently truncated.
- No generation event, message part, provider tool, route path, CSP directive, or memory scope changes. The only provider-context change is the bounded project-instruction system block.
- The app origin executes no project-authored HTML, SVG, or CSS. Icon keys and color keys are validated; unknown keys fall back in the client.
- Every new control is keyboard reachable with a visible focus ring and an accessible name. The settings dialog is a real modal with focus management and Escape handling.
- The mobile drawer keeps its focus trap; opening a dialog from it closes the drawer first.

## 5. Scope

IN:

- Schema 15: `folders.pinned`, `folders.icon`, `folders.color`, `folders.instructions`, and `runs.project_instructions_snapshot`, with an additive migration and defaults.
- A unified folder update and a folder delete in the store; a project-scoped create-conversation transaction.
- `PATCH /api/v1/folders/{id}` extended to name, pinned, icon, color, instructions, and memory mode; `DELETE /api/v1/folders/{id}`; optional `folder_id` on `POST /api/v1/conversations`.
- Export format 6 and the matching import validation, round-trip, merge, and replace behavior.
- Project rows in the Pinned and Projects sections, with icon, name, new-chat button, and a menu for Rename, Project settings, Pin/Unpin, and Delete.
- A project settings dialog with name, icon/color picker, project instructions, memory mode, and a link to project memories.
- A curated project icon set and color palette rendered through CSS data attributes.
- Project instructions captured per run and rendered before conversation instructions.
- Memory-worker missing-folder handling.
- Tests, documentation, screenshots, and closure evidence.

OUT:

- Chat-level icons or per-chat colors.
- Per-project default model, connection, web-search, UI, plugin, or attachment settings.
- Project sharing, membership, invitations, or remote access.
- Project files/attachments, templates, or project-scoped prompts beyond instructions.
- Manual project ordering or pin-time ordering.
- Custom hex colors, custom SVG upload, or emoji pickers.
- Conversation-list pagination or a server-side project filter.
- A project route/page; the project row keeps the existing in-memory filter.
- Deleting a project's chats; the owner chose to keep them.
- Deep-research project instructions; the existing separate path is unchanged.
- Automatic instruction rewriting, summarization, or optimization.
- Any CSP relaxation, inline style attribute, or new runtime dependency.

## 6. Required production changes

### 6.1 Schema 15 migration

Add `crates/eggui-store/migrations/0015_project_identity_and_instructions.sql`:

```sql
ALTER TABLE folders ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0 CHECK(pinned IN (0,1));
ALTER TABLE folders ADD COLUMN icon TEXT NOT NULL DEFAULT 'folder'
    CHECK(length(CAST(icon AS BLOB)) BETWEEN 1 AND 32);
ALTER TABLE folders ADD COLUMN color TEXT NOT NULL DEFAULT 'slate'
    CHECK(length(CAST(color AS BLOB)) BETWEEN 1 AND 32);
ALTER TABLE folders ADD COLUMN instructions TEXT
    CHECK(instructions IS NULL OR length(CAST(instructions AS BLOB)) <= 8000);
ALTER TABLE runs ADD COLUMN project_instructions_snapshot TEXT
    CHECK(project_instructions_snapshot IS NULL
          OR length(CAST(project_instructions_snapshot AS BLOB)) <= 8000);
PRAGMA user_version=15;
```

- Bump `SCHEMA_VERSION` in `crates/eggui-store/src/lib.rs:21` to 15 and add the migration step after 0014 in the ladder (`:3106-3118`).
- Do not rebuild `folders` or `runs`; additive `ALTER TABLE` only. Existing projects receive the defaults; existing runs receive `NULL`.
- The database length checks are a floor. The store and HTTP layer enforce trimming, non-empty names, key shape, and the 8,000-byte instruction bound with user-facing errors.
- No index is added; the folder table is small and the sidebar loads all projects.

Gate: a schema 14 fixture with folders, conversations, memories, and runs opens at 15; defaults are present; old rows are otherwise unchanged; a schema 15 database refuses to open under a schema 14 binary.

### 6.2 Records and store mutations

- Extend `FolderRecord` (`crates/eggui-store/src/lib.rs:141`) with `pinned: bool`, `icon: String`, `color: String`, and `instructions: Option<String>`, each with a serde default (`false`, `"folder"`, `"slate"`, `None`) so format 1–5 imports and old JSON remain readable. Update all `FolderRecord` construction sites and their test fixtures.
- Extend every folder `SELECT` and constructor: `list_folders`, `create_folder`, `set_folder_memory_mode`, export, and import. `list_folders` orders `pinned DESC, name COLLATE NOCASE, id` so the Pinned section and the store agree.
- Add `update_folder(id, name, pinned, icon, color, instructions, memory_mode)`:
  - One immediate transaction; verify the folder exists; apply only the provided fields; return the updated record or `None`.
  - Trim the name and instructions. Reject an empty name, a name over 80 bytes, or a duplicate name with distinct safe errors.
  - Validate `icon` and `color` with `^[a-z][a-z0-9-]{0,31}$`; reject other values. Do not use a closed allowlist in Rust; the client owns the renderable catalog and falls back on unknown keys.
  - Trim instructions; store `NULL` for an empty value; reject over 8,000 bytes.
  - Validate `memory_mode` against the existing three values.
  - Keep the existing `set_folder_memory_mode` as a thin wrapper for callers and tests, or replace all callers deliberately.
- Add `delete_folder(id) -> bool`:
  - One immediate transaction; verify existence; `DELETE FROM folders WHERE id`.
  - Foreign keys cascade `conversation_folders`, project `memories`, and `project_summaries`. Conversations survive.
  - Do not delete global memory. Do not delete `memory_jobs`; the worker must skip a missing folder (6.10).
- Add `create_conversation_in_folder(folder_id: Option<String>) -> ConversationSummary`:
  - One immediate transaction; if a folder is provided, verify it exists.
  - Insert the conversation, Main branch, and `conversation_folders` assignment together.
  - Return the summary with the folder id and name populated; reuse the existing row shape.
  - Keep `create_conversation()` as a wrapper for `None` to avoid churn in existing tests.
- Add `project_instructions_snapshot` to `RunRecord` in `crates/eggui-core/src/lib.rs:574` with `#[serde(default)]`. Update `row_run` (`crates/eggui-store/src/lib.rs:5095`), every run `SELECT`/INSERT, and the test-only `RunRecord` constructors in `crates/eggui-server/src/memory.rs:404` and `crates/eggui-server/src/main.rs:10957`; the compiler catches any missed literal.
- Add a store helper `instruction_snapshots(tx, conversation_id) -> (Option<String>, Option<String>)` that joins `conversations` to `conversation_folders`/`folders`, trims both fields, and maps empty to `None`. Use it in the three creation paths that read current text; `retry_run` copies both columns from the prior run instead.

Gate: every field patches independently and in combination; an empty instructions patch clears it; 8,000 bytes succeeds and 8,001 fails; duplicate and missing names return distinct errors; list order is pinned-first; a folder delete leaves conversations and global memory intact while project memory and the summary disappear.

### 6.3 HTTP API

- Replace the folder patch body (`crates/eggui-server/src/main.rs:2128`) with optional `name`, `pinned`, `icon`, `color`, `instructions`, and `memory_mode`. Reject an empty patch with `400 empty_project_patch`. Map:
  - missing id → `404 folder_not_found`;
  - empty/oversized/duplicate name → `400 invalid_project_name` / `duplicate_project_name`;
  - bad icon/color shape → `400 invalid_project_icon` / `invalid_project_color`;
  - oversized instructions → `400 invalid_project_instructions`;
  - bad memory mode → `400 invalid_project_memory_mode`;
  - success → `200` with the updated folder.
- Add `DELETE /api/v1/folders/{id}` on the existing path: `204` on success, `404` when missing. No body. Document that chats survive.
- Change `POST /api/v1/conversations` to accept an optional JSON body (`Option<Json<CreateConversationRequest>>` or an equivalent extractor), so a request with no body still creates an unfiled chat and the current web client's `{}` continues to work. An unknown folder returns `404 folder_not_found` and creates nothing. Return `201` with the summary including `folder_id`/`folder_name`.
- Keep all error messages free of SQL details. The store's constraint errors must be mapped, not passed through.
- Do not add a new route path; the existing folder patch path gains a delete method and the conversation create path gains an optional body.

Gate: each route returns the documented status and shape; a malformed key never reaches the database; a create-in-project is atomic; a missing folder leaves no conversation.

### 6.4 Project rows and navigation

- Extend the web `Folder` type (`web/src/lib/api.ts:24`) with `pinned: boolean`, `icon: string`, `color: string`, and `instructions: string | null`. Update every fixture.
- Add `updateFolder` input fields (keep the existing name for the folder API), `deleteFolder`, and `createConversation(folderId?)` to `web/src/lib/api.ts`. Update `updateFolderMemoryMode` and the memory tests.
- Add `AppState` methods:
  - `saveProject(id, patch)`: call `updateFolder`, replace the folder in `folders`, and refresh the conversation list plus the current conversation when the name changed. Refresh memory status/memories when `memory_mode` changed.
  - `deleteProject(id)`: confirm in the component, call `deleteFolder`, remove the folder, clear `selectedFolderId` when it matches, refresh the conversation list and the current conversation, and show a toast.
  - `setProjectPinned(id, pinned)`: optimistic folder update, `PATCH`, reload folders on success, rollback and toast on failure.
  - `newConversationInFolder(id)`: call `createConversation(id)`, insert the summary, select it, navigate, close the sidebar, and focus the composer.
  - `beginProjectRename(id)`, `saveProjectRename(event)`, `cancelProjectRename()`: inline name editing with Enter/Escape and a busy guard.
- Add derived getters: `pinnedProjects` (pinned folders by name) and `unpinnedProjects` (unpinned folders by name).
- In `SidebarContent.svelte`:
  - Pinned section: one mixed list; render it when either a pinned chat or a pinned project exists. Pinned projects first by name, then pinned chats by updated time. No subgroup headings.
  - Projects section: an `All chats` reset (kept when at least one project exists, as today), the create form, and unpinned project rows by name. If a filter is active, the active row is visibly selected.
  - Recents: the M006 list; a project-assigned chat shows its project icon and name in the existing meta line. Chats remain in the combined list.
  - Project row: icon, name, icon-only “New chat in <project>” button (`SquarePen` or `MessageSquarePlus`), and an ellipsis menu with Rename, Project settings, Pin/Unpin project, and Delete project (danger, last, separated).
  - Rename turns the name into an input in place. Enter saves, Escape cancels, blur cancels. Errors restore the previous name and toast.
  - Delete uses the existing confirm dialog: “Delete project “X”? Its chats will move to Recents. Project memory, the project summary, and its instructions will be deleted. This cannot be undone.” Confirm label “Delete project”.
  - Clicking the project name filters the sidebar as today; clicking it again or `All chats` clears the filter.
- Display the project icon with its name in the sidebar rows, the context-panel project section, and Settings → Memory project rows. The chat header currently shows only the memory-mode badge; add the icon and name there only if the subtitle stays readable at 390px, otherwise leave it text-only and record the choice. The icon is decorative (`aria-hidden`); the name remains text.
- Keep the top New chat behavior unchanged (unfiled). The per-project button is the only new way to start a filed chat.

Gate: pinning a project moves it into the mixed Pinned list; unpinning returns it to Projects; New chat in project creates a filed chat in one request; rename updates the row and any conversation meta; delete keeps the chats and clears the filter; the menu is keyboard reachable; the row is usable at 240px.

### 6.5 Icons and colors

- Add `web/src/lib/project-catalog.ts` with 24–26 curated Lucide icons and 8–10 named colors. Suggested icon keys: `folder`, `briefcase`, `book-open`, `graduation-cap`, `code`, `flask-conical`, `lightbulb`, `pen-line`, `palette`, `chart-line`, `globe`, `home`, `heart`, `star`, `rocket`, `target`, `calendar`, `music`, `camera`, `gamepad-2`, `dumbbell`, `utensils`, `plane`, `leaf`, `shield`, `wrench`. Confirm each export exists at the pinned `@lucide/svelte` version.
- Suggested color keys: `slate`, `blue`, `violet`, `green`, `amber`, `orange`, `rose`, `teal`, `cyan`. Each maps to a theme-aware CSS token across the five appearances (light, dark, cyber-red, cyber-green, cyber-blue), with contrast that keeps the icon legible against the sidebar surface; the icon remains decorative beside the name.
- Add `ProjectIcon.svelte`: resolve the key to a component; unknown keys fall back to `Folder`; unknown colors fall back to `slate`; set `data-icon`/`data-color`; `aria-hidden="true"`.
- Add `ProjectIconPicker.svelte`: a labelled icon grid and color row, implemented as radio groups or buttons with `aria-pressed`; visible focus; selected state; a Reset action to `folder`/`slate`. No custom hex or SVG upload.
- Add CSS for each color key using `[data-color="..."]`; no inline styles. Keep the default color neutral.
- Tree-shake: import only the curated icons; measure the built bundle delta and record it.

Gate: selecting an icon/color previews immediately, saves, survives reload/export, and falls back safely for an unknown key; the picker is keyboard navigable; the icon/color path authors no inline style attribute; axe reports no serious/critical finding in the picker.

### 6.6 Project settings dialog

- Add `web/src/lib/project-settings.svelte.ts` (a controller with `open`, `folderId`, `openFor`, `close`) and `web/src/lib/components/layout/ProjectSettingsDialog.svelte`, mounted once in `App.svelte` next to the other global dialogs. Use Bits UI `Dialog` with the existing `withoutStyle` helper.
- The sidebar menu's Project settings item calls `openFor(folder.id)` after closing the mobile drawer. If the folder disappears while open, close the dialog.
- The dialog contains:
  - A header button showing the current icon/color, labelled “Change project icon”, which expands an inline icon/color panel below the header. Do not use a nested dialog or popover: one focus trap is simpler and safer inside the settings dialog. The dialog body scrolls when the panel is open at 390px.
  - A required name input (1–80 bytes; server enforces bytes).
  - A project-instructions textarea, optional, with the 8,000-byte hint and the copy “Applies to future runs in this project. Conversation instructions are applied after project instructions. Instructions are not memory and are not rewritten automatically.”
  - A memory-mode select with the three existing options and explanations; a link “Review project memories” that closes the dialog and calls `app.openMemorySettings(folderId)`.
  - Save and Cancel. Save sends one patch with the changed fields, disables while busy, keeps the dialog open on error with an inline message, and shows “Project updated.” on success.
- Cancel discards everything, including an icon preview. There is no dirty-state prompt in this slice; Escape and the overlay behave like Cancel.
- Focus the name input on open; restore focus to the triggering control on close; trap focus in the dialog; close on Escape.
- The dialog must fit 390px and work in light and dark.
- Do not duplicate the project memory mode editor into a second source of truth: both the dialog and Settings → Memory call the same `PATCH` and update `app.folders`. If the memory mode changes, refresh memory status and memories exactly as `updateFolderMemoryMode` does today.

Gate: opening from the menu focuses the name; changing icon/color/name/instructions/memory and saving updates the sidebar and reloads correctly; an invalid name or oversized instructions keeps the dialog open with a safe message; Cancel leaves everything unchanged; the mobile drawer closes first; keyboard and axe gates pass.

### 6.7 Project instructions in the run path

- Add `project_instructions_snapshot` to `RunRecord` (`crates/eggui-core/src/lib.rs:574`), `row_run` (`crates/eggui-store/src/lib.rs:5095`), and every run `SELECT`/INSERT. Update the TypeScript `Run` type (`web/src/lib/api.ts:253`) with the optional field; no UI reads it in this milestone.
- Capture both snapshots in `regenerate_message` (`:2448`), `generate_for_user_message` (`:2488`), and `begin_run` (`:2817`) using the shared `instruction_snapshots` helper. `retry_run` (`:2960`) copies both columns from the failed run, never re-reads the project.
- Render at `crates/eggui-server/src/main.rs:3394`:
  - If `project_instructions_snapshot` is `None`, keep the current conversation-only wrapper and block byte-for-byte unchanged.
  - If it is `Some`, emit one system message: a short preamble that the blocks steer tone/task and do not grant tools, credentials, or permission to ignore untrusted-data boundaries; then `<<<PROJECT INSTRUCTIONS>>> ... <<<END PROJECT INSTRUCTIONS>>>`; then, when present, `<<<CONVERSATION INSTRUCTIONS>>> ... <<<END CONVERSATION INSTRUCTIONS>>>`.
  - Increment `leading_system_messages` once.
- Keep the blocks before the model-UI, attachment, memory, and evidence blocks. Project instructions are not memory and do not replace the memory block.
- Apply the bound at both write and render time. The combined text can reach 16,000 bytes; test the provider request with both blocks at the limit.
- Do not apply project instructions to deep research or to tool prompts beyond the normal chat system message. Do not add a provider tool or an event/part.
- Moving a conversation changes future runs only. Editing a project does not mutate existing `RunRecord`s.

Gate: a project chat's provider request contains the project block before the conversation block; a global chat contains none; project A's text never appears in project B; a conversation-only prompt is unchanged; retry reproduces the original snapshots; a pre-M007 failed run retries with a null project snapshot.

### 6.8 Export and import format 6

- `FolderRecord` and `RunRecord` serialize the new fields automatically. Update the format selector (`crates/eggui-store/src/lib.rs:1873-1886`):
  - `6` when any folder is pinned, has a non-default icon/color, has instructions, or any run has a project snapshot;
  - otherwise `5` for widget data, `4` for snapshots, `3` for the baseline.
- Update import acceptance from `1..=5` to `1..=6` (`:4555`).
- Validate imported folder names, icon/color shape, instruction bounds, memory mode, and run-snapshot bounds. If `format_version < 6` and any project metadata or project snapshot is present, reject with a clear format error; do not drop it.
- Merge: match an existing folder by name and keep its local metadata; insert new folders with imported metadata. Preserve the existing `folder_assignments` remap. Replace: clear folders and insert metadata, preserving the current explicit-replace guards.
- Update the checksum/round-trip tests and the export record counts if the preview reports project metadata. Keep drafts excluded.
- Update `architecture/search-and-export.md` and `architecture/conversation-storage.md` in the same change.

Gate: a format 6 bundle round-trips project pin/icon/color/instructions and run snapshots; a format 5 bundle imports unchanged; a format 5 bundle carrying project metadata is rejected; merge preserves local metadata; replace restores it; checksum mismatch is rejected.

### 6.9 Memory worker missing folder

- In `crates/eggui-server/src/memory_worker.rs:379-388`, distinguish `None` from the three modes. If the conversation has a folder and `folder_memory_mode` returns `None`, return `JobOutcome::Skipped("project removed")` instead of defaulting to `project_only`.
- Also map a folder-foreign-key failure during the memory write to `Skipped("project removed")` when the folder no longer exists. A folder can be deleted between the mode check and the insert; that race must not become an endless retry.
- Keep the existing `off` skip and the global/no-folder path unchanged.
- Add a test that deletes a folder with a queued job for one of its conversations and asserts the job settles as skipped without inserting project memory or failing forever; add a second test for the check-then-delete race if the helper can be exercised deterministically.
- Do not delete `memory_jobs` on folder delete; the jobs remain keyed to their conversations. Settle queued and running jobs for the folder's conversations as `cancelled` with the `project removed` reason inside the delete transaction: the assignment cascade makes those chats look global afterwards, so an unsettled job would promote project text into global memory. Only the job state and reason change; the rows are preserved.

Gate: no foreign-key error, no orphaned project memory, no retry loop, and no promotion of project text into global memory; global memory and the surviving conversation are untouched.

## 7. Ordered work packages

Each package is independently verifiable and leaves the app shippable behind the previous package.

### Work package A — schema, records, and store

Changes: 6.1, 6.2, and the missing-folder skip in 6.9.

Evidence: 14 → 15 migration fixture; folder list/update/delete tests; create-in-folder; run snapshot helper and retry; memory-worker skip.

### Work package B — HTTP and web client

Changes: 6.3 and the API client portions of 6.4.

Evidence: route status/error tests; create-in-project atomicity; typed client tests; no SQL text in errors.

### Work package C — export and import 6

Changes: 6.8.

Evidence: 3/4/5/6 round trips, guard, merge collision, replace, checksum, docs.

### Work package D — project rows and lifecycle

Changes: 6.4 UI portions and the list/getter changes.

Evidence: mixed Pinned list, Projects list, new chat, rename, pin, delete, filter reset, combined Recents, keyboard, 240px width.

### Work package E — icon/color and settings dialog

Changes: 6.5 and 6.6.

Evidence: catalog, picker, preview/save, unknown fallback, memory-mode save, instructions field, mobile/dark/axe.

### Work package F — project instructions prompt

Changes: 6.7.

Evidence: provider request order, no leak, unchanged conversation-only wrapper, 16,000-byte limit, retry, pre-M007 null snapshot.

### Work package G — documentation and closure

Changes: section 12; screenshots; full gates; closure record.

Evidence: the command set in section 11; light/dark desktop and 390px screenshots; a manual delete/restore check; recorded known limits.

## 8. Failure, cancellation, and concurrency semantics

- Folder updates are one immediate transaction. A concurrent update from Settings → Memory and the project dialog is last-write-wins; there is no version column. The UI applies the server response, so it does not mix fields from two responses.
- A duplicate name, invalid key, oversized instruction, or unknown memory mode returns a specific 400 and leaves the row unchanged. A missing folder returns 404.
- Delete is one transaction. Conversations survive because `conversation_folders` cascades away; project memories and the project summary cascade. An active generation in a surviving conversation is not cancelled. The deleting UI clears a matching `selectedFolderId`, reloads the conversation list and current detail, and moves focus to the Projects header.
- If a project is deleted while the settings dialog is open, the dialog closes on the next folder refresh. If it is deleted while New chat in project is in flight, the create transaction fails with 404 and creates nothing; the UI reloads folders and conversations.
- Pinning is optimistic. A failure restores the previous `pinned` value and toasts; it never leaves a ghost row or a stale order.
- Project settings saves are pessimistic: Save disables, applies the server response, and keeps the dialog open on failure. Cancel changes nothing. The icon preview is local until Save.
- Editing project instructions while a run is streaming does not alter that run. The run uses its snapshot. The next run uses the new text. Retry uses the failed run's snapshot.
- Export reads a transactionally consistent snapshot. A concurrent folder edit either appears fully or not at all. An import is one transaction; a failure leaves the database unchanged.
- Merge import on a folder-name collision keeps the local folder's metadata. This is intentional: merge must not overwrite owner identity or instructions. Replace is the explicit overwrite path.
- Unknown icon/color keys can arrive from a future or hand-edited bundle. The client falls back to `folder`/`slate`; the server rejects only malformed key shapes, not unknown but well-formed keys.
- Two browser tabs can edit the same project. Last write wins; a refresh shows the winner. No realtime channel is added.
- The settings dialog opens after the mobile drawer closes, so two focus traps never compete. Opening it from a desktop row leaves the sidebar focus return target intact.
- No new timer, worker, network poll, or background task is introduced. Memory work is the existing worker; its missing-folder path becomes a skip.

## 9. Compatibility and migration

- Schema 14 → 15 is additive. A schema 15 database refuses to open under a schema 14 binary; backups and restores must use a schema-aware binary. Existing folders get `pinned = 0`, `icon = 'folder'`, `color = 'slate'`, and `instructions = NULL`; existing runs get a null project snapshot.
- Export format 6 is a superset of 5. Import accepts 1–6. A format 5 bundle imports unchanged. A below-6 bundle carrying project metadata is rejected. The checksum covers the new fields.
- Merge preserves local project metadata on a name collision; new projects carry imported metadata. Replace carries all metadata.
- Existing conversation instructions, run snapshots, branches, exports, memory modes, and incognito behavior are unchanged. A conversation-only prompt is byte-for-byte unchanged.
- No event envelope, message part, provider tool, route path, CSP source, memory scope, or attachment rule changes. The only provider-context change is the bounded project-instruction block for project chats.
- Existing `eggui.*` localStorage keys are untouched. M006's `eggui.sidebarWidth` and `eggui.sidebarSections` are preserved.
- Existing project chips are replaced by rows in the same section; the `All chats` reset and filter semantics remain. Existing e2e labels are kept or deliberately updated.
- The first-slice conversation cap remains 100; project rows do not add pagination or server-side filtering.

## 10. Required tests

Focused Rust/store:

- Migration 14 → 15: defaults, `user_version`, old folder/run rows intact, schema 15 refuses a 14 binary.
- `list_folders`: pinned-first order, name tie-break, no row loss.
- `update_folder`: each field alone and combined; trim; empty instructions clears; 8,000/8,001 bytes; icon/color shape; memory-mode enum; duplicate name; missing id; no partial write on error.
- `delete_folder`: conversations survive and are unfiled; project memories and project summary gone; global memory intact; missing id.
- `create_conversation_in_folder`: assignment, summary fields, missing folder, no orphan.
- Run snapshots: project+conversation, project only, conversation only, none; all three creation paths; retry copies both; a pre-M007 run retries with null; moving a conversation affects future runs only; existing run rows unchanged.
- Export/import: format 6 round trip; formats 3/4/5 import; below-6 metadata guard; merge collision; replace; checksum; run snapshot.
- Memory worker: deleted folder with a queued job skips without FK failure or orphan memory.

Focused server:

- `PATCH /api/v1/folders/{id}` statuses and safe messages for every validation branch.
- `DELETE /api/v1/folders/{id}` 204/404; chats survive.
- `POST /api/v1/conversations` with no body, a folder, and a missing folder.
- Prompt assembly: project block before conversation; delimiters; no cross-project leak; unchanged conversation-only wrapper; 16,000-byte combined limit; deep research unchanged.

Focused web:

- `api.test.ts`: widened `Folder`, patch fields, delete, create-with-folder.
- `project-catalog.test.ts`: known map, unknown icon/color fallback, label coverage.
- Project settings form validation: name, instructions byte boundary, memory mode, save payload, cancel.
- App-state: save/delete/pin/new-chat, filter reset, folder refresh, conversation refresh, error rollback.
- Pinned/Projects split and combined Recents with project-assigned chats.

Broad:

- Rust: unchanged suite plus the new store/server tests.
- Web: `svelte-check`, Vitest, production build.
- Playwright: project create defaults; settings name/icon/color/instructions/memory save and reload; mixed Pinned ordering; New chat in project; rename; pin/unpin; delete keeps chats and clears the filter; combined Recents with a project marker; mock-provider `/__test/last-request` proves the project block precedes the conversation block and is absent for a global chat; light/dark; 390px; CSP console; axe on the dialog/picker.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
cd web && EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
```

Run a single spec with `cd web && EGGUI_E2E_PORT=4177 npx playwright test e2e/projects.spec.ts --reporter=line`. Rebuild `web/dist` before a live-server check. A live provider smoke should send one project-instruction run and inspect the provider request; never log or commit a key.

## 12. Documentation updates

- `architecture/chat-flow.md`: project rows, mixed Pinned section, project new-chat entry, project settings, icon/color, rename/delete, combined Recents, and the first-slice 100 cap.
- `architecture/conversation-storage.md`: schema 15, the folder identity/instruction fields, the run project snapshot, delete cascade with chats surviving, and export format 6.
- `architecture/search-and-export.md`: formats 3–6, the format-6 guard, merge collision behavior, and the checksum implication.
- `architecture/memory.md`: project settings as the surface for memory mode, deletion cascade, instructions separated from memory, and the missing-folder worker skip.
- `architecture/supported-features.md`: projects, project instructions, export formats 3–6, and the project icon/color surface.
- `docs/local-operations.md`: schema 15 and export format 6 in the backup/restore and portability notes.
- `plans/subsystems/chat-roadmap.md` and `plans/registry.md`: promote M007 only after M006 closes; move it to closed only after the closure record exists.
- New closure record only. Do not edit closed closure records or their screenshots.

## 13. Acceptance criteria

The owner can create a project, pin it into the mixed Pinned section, choose an icon and color, start a chat from the project row, rename it, open project settings, set the memory mode, write project instructions, and delete the project while keeping its chats. Project rows and chat rows remain usable at 240px and in the mobile drawer. The icon and color survive reload and export/restore. Unknown icon keys fall back rather than break the row.

A project chat's next provider request contains the project instructions before the conversation instructions, and the conversation-only wrapper is unchanged for chats without project instructions. Project A's text never appears in project B. Retry reproduces the original snapshots. Deleting the project leaves the chats and global memory intact while project memory, the project summary, and the instructions are gone; a queued memory job skips.

No chat-level icons, per-project model/tool defaults, project sharing, chat deletion on project delete, pagination, new route path, event/part change, provider tool, or CSP change is added. Existing memory isolation, incognito behavior, conversation instructions, exports 1–5, and the M006 sidebar behavior stay green.

## 14. Stop conditions

- M006 is not closed, or its sidebar structure changes while M007 is in progress; stop and re-baseline.
- The migration cannot be additive without rebuilding `folders` or `runs`; stop and re-plan rather than editing migration 0014 or older.
- Project instructions require a new provider tool, event, message part, or memory block; stop and split the feature.
- Export format 6 cannot round-trip formats 3–5 or cannot reject below-6 metadata safely; stop.
- Deleting a project must delete chats to satisfy the owner; this plan is wrong and needs a new decision and store work.
- The icon/color picker needs inline styles, custom CSS, or a CSP exception; stop and narrow the palette.
- Project settings requires a new route page rather than a dialog; stop and plan the route separately.
- A project instruction change can alter an existing run, replay, branch, or retry; stop and fix the snapshot boundary.
- The memory-worker missing-folder path can delete global memory or silently drop a legitimate job; stop.
- The combined project + conversation system block exceeds the provider's usable context or destabilizes tool calls; stop and lower the project bound or split the message.

## 15. Closure evidence required

`plans/closure/chat/007-status.md` with: the implementation commit; a requirements-to-evidence matrix for 6.1–6.9; light/dark desktop and 390px screenshots of project rows, the mixed Pinned list, the project menu, the settings dialog, the icon picker, rename, delete confirmation, new chat in project, and a project chat; the exact Rust/web/Playwright counts; the mock-provider request evidence for instruction order and cross-project isolation; migration and export/import evidence; CSP/axe results; and the known limits (Chromium only, first-slice 100 cap, no chat icons, no per-project defaults, no live provider smoke unless run, no Safari/Firefox drag, multi-tab last-write-wins). Recommendation `closed` requires the schema, prompt, delete, icon/settings, and browser gates.

## 16. Handoff notes

Implement M006 first and re-read the sidebar after it lands. Work packages A–C are the data spine; do not start the UI until the store, routes, and format 6 are green. Work package F is the only provider-context change; keep its diff separate from the UI so a prompt regression is unambiguous. Project deletion keeps chats by owner decision; do not add a delete-chats checkbox. The mixed Pinned list has no subgroup headings; projects sort first by name, then chats by updated time. Do not expand this plan into chat icons, per-project defaults, sharing, or pagination.

The most likely regressions are a missed run `SELECT` after adding the snapshot column, an old retry picking up current project text, a folder delete that leaves memory jobs retrying, an export checksum mismatch, and an icon key that reaches the DOM without validation. Test those before visual polish.
