# Chat M007 Closure — Projects as first-class workspaces

Status: **closed**

Plan: [Chat M007](../../implementation/chat/007-projects-as-first-class-workspaces.md)

ADRs: [ADR-0012](../../adrs/ADR-0012-project-identity-and-project-instructions.md) authorizes the identity, instructions, schema 15, and export format 6; [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md) governs scoped memory; [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) governs the CSP and accessible primitives.

Baseline: `7c1c858` on `main` (2026-11-09), schema 14, export format 5. Implementation commit: `41deeb3`. Chat M006, the hard dependency, is closed in `plans/closure/chat/006-status.md` against the same commit.

Owner decisions implemented as recorded: project instructions only (no per-project model/tool defaults), pinned projects mixed into the Pinned section with no subgroup, Recents kept as one combined list, project delete keeps its chats, the 100-conversation first-slice cap, and project-only icons.

## Implementation summary

- **Schema 15** (`crates/eggui-store/migrations/0015_project_identity_and_instructions.sql`): additive `folders.pinned`, `folders.icon`, `folders.color`, `folders.instructions`, and `runs.project_instructions_snapshot`, each with a database check. No table rebuild, no index.
- **Store**: `FolderRecord` gained the four fields with serde defaults; every folder `SELECT`/constructor/export/import was extended; `list_folders` orders `pinned DESC, name COLLATE NOCASE, id`; `update_folder` applies only the provided fields inside one immediate transaction with fixed, SQL-free error strings; `delete_folder` returns a boolean; `create_conversation_in_folder` files a chat atomically; `instruction_snapshots` reads and trims both texts for the three creation paths, and `retry_run` copies both snapshots instead of re-reading.
- **HTTP**: `PATCH /api/v1/folders/{id}` accepts `name`, `pinned`, `icon`, `color`, `instructions`, `memory_mode` and maps each validation failure to its documented code (`empty_project_patch`, `invalid_project_name`, `duplicate_project_name`, `invalid_project_icon`, `invalid_project_color`, `invalid_project_instructions`, `invalid_project_memory_mode`, `folder_not_found`). `DELETE /api/v1/folders/{id}` returns 204/404. `POST /api/v1/conversations` reads an optional body with an optional `folder_id`, so a body-less request still creates an unfiled chat and an unknown project returns 404 without creating anything. No new route path.
- **Web**: the `Folder` type and client gained the new fields plus `deleteFolder`, a wider `updateFolder`, and `createConversation(folderId)`. `AppState` gained `pinnedProjects`/`unpinnedProjects`, `saveProject`, `setProjectPinned`, `deleteProject`, `newConversationInFolder`, and inline rename. The sidebar's project chips became rows with an icon, name, icon-only new-chat button, and a Rename / Project settings / Pin project / Delete project menu. Pinned projects sort first by name in the mixed Pinned list.
- **Icons and colors**: `project-catalog.ts` holds 26 curated Lucide icons and 9 named colors, validated by the shared slug shape. `ProjectIcon` resolves the key (unknown keys fall back to folder/slate) and sets `data-color`; colors are CSS tokens mixed with the theme text color, so one rule covers all five appearances. `ProjectIconPicker` is an inline grid plus color row with `aria-pressed` and a reset.
- **Project settings**: one Bits UI dialog with an inline identity button that expands the picker, a name field, a bounded instructions textarea with a byte counter, the memory-mode select with its explanation, a link to the project's memories, and Save/Cancel. Validation and patch building live in `project-settings.svelte.ts` so they are unit-testable; Save sends only changed fields, stays open on error with an inline message, and the dialog closes if the project disappears.
- **Prompt**: `branch_messages_for_provider` emits one system block when a project snapshot exists — a preamble that the blocks do not grant tools, credentials, or permission to ignore untrusted-data boundaries, then `<<<PROJECT INSTRUCTIONS>>>`, then `<<<CONVERSATION INSTRUCTIONS>>>` when present — and increments `leading_system_messages` once. A conversation-only run keeps its previous wrapper byte-for-byte. Project instructions never apply to deep research.
- **Export/import**: format 6 is selected when any project is pinned, carries a non-default icon or color, has instructions, or any run has a project snapshot. Import accepts 1–6 and rejects a below-6 bundle that carries project metadata instead of dropping it. Merge keeps the local project's identity on a name collision; replace restores everything.
- **Memory worker**: a missing folder is `Skipped("project removed")` rather than a silent `project_only` default, and a folder foreign-key failure during the write maps to the same skip.

## Plan contradiction resolved: pending jobs on project delete

Plan §6.9 assumed a queued job would still see the deleted folder id and skip. With the assignment cascade, the surviving chat looks unfiled, so an unsettled job would have extracted **global** memory from a project chat after the delete. `delete_folder` now settles queued and running jobs for the folder's conversations as `cancelled` with the `project removed` reason inside the delete transaction, and keeps the rows. The worker's missing-folder and foreign-key skips remain as defence in depth for imported or raced assignments. Plan §6.9 and its gate were amended to match.

## Requirements to evidence

| Requirement | Evidence |
| --- | --- |
| 6.1 schema 15, defaults, additive migration | Migration file applied by the browser server on an existing schema-14 data directory; store tests assert `user_version = 15`, that existing folders read `pinned = 0`/`icon = 'folder'`/`color = 'slate'`/null instructions, that old run rows keep a null project snapshot, and that a schema 15 database is refused by a schema 14 binary |
| 6.1 database floor plus store validation | Checks cap icon/color length and instructions at 8,000 bytes; store tests cover trimming, empty-name rejection, the 80-byte name bound, duplicate names, the 8,000/8,001-byte instruction boundary, key shape, and the three memory modes |
| 6.2 `list_folders` order | Store test asserts pinned-first then name, including a pin toggle that reorders |
| 6.2 `update_folder` | Store tests patch each field alone and in combination, verify no partial write on error, clear instructions with an empty value, and return `None` for a missing id |
| 6.2 `delete_folder` keeps chats | Store test asserts the conversation survives unfiled, project memory and the project summary are gone, global memory is untouched, and the job row is `cancelled` with `project removed` |
| 6.2 create in project | Store and server tests assert the assignment and summary fields, and that a missing project creates nothing |
| 6.2 run snapshots | Store/server tests cover project+conversation, project only, conversation only, and none across the three creation paths; retry copies both snapshots; a pre-M007 failed run retries with a null project snapshot |
| 6.3 route contracts | Server tests assert every documented status and error code, that a malformed key never reaches the database, that a delete of a missing folder is 404, and that create-with-folder is atomic |
| 6.4 project rows and lifecycle | `projects.spec.ts` creates a project, pins it into the mixed Pinned list with a pinned chat (project first, no headings), unpins it, starts a chat from the row (`folder_id` set in one request), filters with the row and clears the filter, renames inline with the tab row and chat meta updating, and deletes with the confirmation copy while the chat survives in Recents and the filter clears |
| 6.5 icons and colors | Catalog unit tests cover 26 unique keys, 9 named colors, known resolution, and fallback for unknown, malformed, empty, and markup-shaped keys. The browser test selects Launch/Violet, saves, reloads, asserts the persisted key through the API and `data-color`, and asserts the icon element has no `style` attribute |
| 6.5 picker accessibility | Buttons expose `aria-pressed`; axe reports no critical or serious finding in the dialog with the picker open at 390px |
| 6.6 settings dialog | `projects.spec.ts` opens it from the menu, asserts the name is focused, expands the picker, saves name/icon/color/instructions/memory mode, reopens after reload with every value restored, then cancels with no change. Unit tests cover `validateProjectDraft` and `projectPatch` (byte bounds, trimming, clearing instructions, changed-fields-only) |
| 6.6 mobile behaviour | A 390px run opens the menu from the drawer, closes the drawer, opens the settings dialog, fits without horizontal overflow, and passes axe |
| 6.7 prompt order and isolation | `projects.spec.ts` sends a real fixture run from a project chat and asserts the provider request contains the project block before the conversation block, and that a global chat and a second project never see the first project's text. Server tests assert the same order, the unchanged conversation-only wrapper, and the 16,000-byte combined bound |
| 6.8 export format 6 | Store tests assert format selection (6 only when project data exists, otherwise 5/4/3), a format 6 round trip of pin/icon/color/instructions and run snapshots, formats 3/4/5 importing unchanged, the below-6 metadata rejection, merge keeping local metadata, replace restoring it, and checksum rejection |
| 6.9 memory worker | Server tests assert a deleted folder with a pending job settles as skipped without an orphaned memory or a retry loop, and that the check-then-delete foreign-key race settles the same way |

## Screenshots

`plans/closure/chat/007/screenshots/`:

- `project-row.png` — a new project row with icon, new-chat, and menu affordances.
- `project-settings.png` — the settings dialog with identity, name, instructions, byte counter, and memory mode.
- `project-icon-picker.png` — the inline 26-icon grid and 9-color row with selected states.
- `project-settings-reopened.png` — values restored after reload.
- `pinned-mixed.png` — a pinned project above a pinned chat in one Pinned section.
- `new-chat-in-project.png` — a chat filed by the project row, with the project named in the context panel.
- `project-renamed.png` — inline rename reflected in the row and the chat meta line.
- `project-delete-confirm.png` — the delete confirmation naming the kept chats and the deleted project data.
- `project-deleted.png` — the chat surviving in Recents with the project gone.
- `project-row-390.png` — the project row inside the 390px drawer.
- `project-settings-390.png` — the dialog with the picker open at 390px.

## Validation

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 11 passed; eggui-integrations 25 passed; eggui-server 229 passed; eggui-store 69 passed
  334 passed, 0 failed (319 before this milestone)

npm --prefix web run check
  svelte-check: 0 errors, 0 warnings

npm --prefix web run test
  38 files passed, 446 tests passed

npm --prefix web run build
  passed; JS 1,429.92 kB (435.56 kB gzip), CSS 132.71 kB (23.92 kB gzip)

EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
  58 passed, 0 failed, including the five project tests and the five sidebar tests
```

The bundle delta from the icon catalog is bounded by explicit named imports of 26 icons; no barrel import was added. The produced JS grew from 1,429.65 kB to 1,429.92 kB (+0.27 kB) and the CSS from 132.69 kB to 132.71 kB while the catalog, picker, settings dialog, and project rows were added.

Migration and export evidence is in the store test names and the browser server starting against the existing schema-14 `target/e2e-data` directory and migrating it in place.

CSP and axe: the settings and picker flows raise no console or page error, the icon path asserts no inline `style` attribute, and axe reports no critical or serious finding in the dialog.

## Known limits

- Chromium only; Safari/Firefox project rows, drag, and dialogs are untested.
- The first-slice conversation cap remains 100; no pagination and no server-side project filter.
- No chat-level icons, per-project model/tool/web-search defaults, project sharing, project attachments, custom hex colors, or SVG upload.
- Two tabs editing the same project are last-write-wins; there is no realtime channel or version column.
- The chat header stays text-only for the project memory badge; the icon and project name were added to the sidebar rows, the context panel, and Settings → Memory instead, because the 390px header subtitle loses readability with an extra element.
- No live provider smoke was run for project instructions; the mock provider's `/__test/last-request` proves the request shape and order.
- A merge import keeps the local project's identity on a name collision by design, so an import cannot silently overwrite owner instructions.
- The project settings dialog uses the shared translucent glass surface; legibility was checked by axe in the dark theme, not measured against every theme/background combination.

## Recommendation

`closed`. The schema, prompt, delete, icon/settings, and browser gates all pass, and the only deviations from the plan are the recorded job-settlement fix, the chat-header icon decision, and the picker axe check being exercised at 390px.
