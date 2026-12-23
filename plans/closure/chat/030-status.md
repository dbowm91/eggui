# Chat M030 closure status — visual review remediation

Status: **closed** (2026-12-20). All twenty review findings have a verified disposition:
nineteen corrective fixes are implemented and finding 20 (mobile Admin users table scrolling inside
its wrapper) was already correct and receives regression coverage only. The focused browser gate passes
7/7, the broad relevant browser set passes 43/43, the library browser spec passes 4/4, and the web
suite passes 149 files / 1,400 tests.

Repository baseline: branch `reconcile/space-main-20261220`, HEAD
`bc7d1133004510cd68de36f468054e986c0ccbfd`. The work is **uncommitted** in the working tree
because no commit or push was requested. No schema, migration, API, event, export or dependency change
was made: schema stays 78, export format stays 13, `MEMORY_RETRIEVAL_VERSION` stays 4, and
`web/src/lib/client-api.generated.ts` is untouched. The server embed was rebuilt after `web/dist`
changed so the isolated browser stack served the corrected frontend.

## Owner decision

The first full Library browser run reproduced a conflict between the new copy and an existing test.
`web/e2e/library.spec.ts` uploads a CSV through a chat, saves it to Library, deletes that source chat,
and expected “Source chat deleted”. Deleting the chat clears `source_conversation_id`,
`source_message_id` and `source_run_id` through the existing `ON DELETE SET NULL` foreign keys;
the row keeps `origin=uploaded`, which is indistinguishable from a direct upload. A frontend-only helper
cannot retain the deleted-chat state without a backend/schema marker, which the M030 plan forbids.

On 2026-12-20 the owner chose **“Accept Not from a chat”**: an uploaded Library file whose source chat
has been deleted now reads “Not from a chat”, and `web/e2e/library.spec.ts` was updated to assert that
semantics instead of “Source chat deleted”. The full Library spec then passed 4/4. “Source chat deleted”
remains the copy for generated Library assets (and any asset that still carries a source message/run id)
whose conversation link is gone. This is an intentional copy-semantics change, not a schema or API change.

## Requirements-to-evidence matrix

| # | Finding | Implementation and focused evidence | Result |
|---|---|---|---|
| 1 | Mobile Scheduled editor used bare controls and a duplicate chevron | `ScheduledTaskEditor.svelte` uses the shared `.input`, `.select` and `.textarea` classes, drops `.task-select-wrap` and the manual chevron, and constrains the grid with `minmax(0, 1fr)` and `min-width: 0`. `scheduled-task-editor.test.ts` and M030 test 4 cover it; [screenshot 10](030/screenshots/10-scheduled-editor-390.png). | Verified |
| 2 | Saving a default model did not reach the open chat | `app-state.svelte.ts` updates the open selection in `chooseDefault` and adopts a saved default only for conversation/branch paths without a run model. `app-state.route.test.ts` and M030 test 6 cover it; [screenshot 18](030/screenshots/18-chat-default-model-desktop.png). | Verified |
| 3 | Project memory settings opened the wrong Settings tab | `app-state.svelte.ts` navigates to `#/settings/memory` and keeps the project-row focus/reveal; M030 test 6 stays on `#/settings/memory`, focuses and reveals the row; [screenshot 21](030/screenshots/21-memory-settings-focused-390.png). | Verified |
| 4 | Headingless page body was wider than its title | `PageEditor.svelte` puts the title, block body and section preview in the same `min(100%, 42rem)` column. `PageEditor.test.ts` and M030 test 5 cover it; [desktop](030/screenshots/11-page-headingless-desktop.png) and [phone](030/screenshots/15-page-editor-390.png). | Verified |
| 5 | Coding workspace-limit inputs did not align | `SettingsPage.svelte` uses `align-items: flex-start` and `.deadline-submit { align-self: flex-end }`; all seven fields use `.input`. M030 test 3 checks 1440 and 390; [desktop](030/screenshots/07-coding-limits-desktop.png) and [phone](030/screenshots/08-coding-limits-390.png). | Verified |
| 6 | Single-section Coding tab rendered an empty jump strip | `SettingsPage.svelte` renders the index only when the active tab has more than one section; M030 test 3 asserts zero on Coding and presence on Data. | Verified |
| 7 | Attachments listed 70 rows with no filter or collapse | `SettingsPage.svelte` and `settings-display.ts` filter all rows and default to six collapsed rows with Show all N / Show fewer and a no-match state. `settings-display.test.ts` and M030 test 3 cover it; [screenshot 06](030/screenshots/06-capabilities-desktop.png). | Verified |
| 8 | Chat details repeated Inheritance and wrapped Effective context awkwardly | `ContextPanel.svelte` has one Mode row, one explanation and a stacked full-width `.context-effective-row`. `context-panel.test.ts` and M030 test 6 cover 1440 and 390; [desktop](030/screenshots/19-chat-details-desktop.png) and [phone](030/screenshots/20-chat-details-390.png). | Verified |
| 9 | Search preference said On beside a disabled service | `SearchSettings.svelte` and `settings-display.ts` render `On · service unavailable` when the preference is on and the service is off. `settings-display.test.ts` and M030 test 3 verify it; [screenshot 09](030/screenshots/09-search-status-390.png). | Verified |
| 10 | Page refresh copy exposed “page API” | `space-api.ts` and `PageRefreshControls.svelte` use owner-facing copy; `space-api.test.ts`, `PageRefreshControls.test.ts` and M030 test 5 verify no “page API”; [page details](030/screenshots/12-page-details-desktop.png). | Verified |
| 11 | Revisions loaded behind a closed Details drawer | `SpacePage.svelte` opens Details before awaiting the revision list; `SpacePage.test.ts` and M030 test 5 verify the drawer and revision list; [screenshot 13](030/screenshots/13-page-revisions-desktop.png). | Verified |
| 12 | Read aloud was a dead “coming soon” action | `MessageItem.svelte` removes the Volume2 import, button and toast while keeping save-page toasts. M030 test 6 verifies Copy response, Save as page and Response actions remain and no Read aloud control/text exists. | Verified |
| 13 | Library direct uploads said “Source chat deleted” | `library.ts` and `LibraryDetail.svelte` classify linked / deleted / none; `library.test.ts`, M030 test 7 and the owner decision above cover it. Direct uploads show “Not from a chat”; generated assets with a deleted source show “Source chat deleted”; [direct](030/screenshots/22-library-direct-upload-desktop.png) and [generated](030/screenshots/23-library-deleted-chat-desktop.png). | Verified |
| 14 | Page Archive used native `window.confirm` | `SpacePage.svelte` uses the shared confirmation dialog; `SpacePage.test.ts`, M030 test 5 and updated `space-m001.spec.ts` verify the dialog title, description, cancel and confirm; [screenshot 14](030/screenshots/14-page-archive-dialog-desktop.png). | Verified |
| 15 | Keyless connection carried a red “No key” badge | `ConnectionCard.svelte` uses neutral `.badge` text Keyless; authenticated connections keep `Key set`. `ConnectionCard.test.ts` and M030 test 6 cover it; [screenshot 17](030/screenshots/17-connections-keyless-desktop.png). | Verified |
| 16 | Mobile Page editor header was crowded and the title clipped mid-word | `PageEditor.svelte` uses an auto-growing wrapping textarea title, a one-column mobile header with a scrollable format bar and right-aligned save, and Enter/newline normalization. `PageEditor.test.ts` and M030 test 5 cover it; [screenshot 15](030/screenshots/15-page-editor-390.png). | Verified |
| 17 | Empty and populated sidebar labels used different casing | `app.css` removes uppercase and letter spacing from `.sidebar-label`; empty, populated and phone labels all render “Projects” in sentence case at weight 700. M030 test 1 covers it; [empty](030/screenshots/01-sidebar-empty-desktop.png), [populated](030/screenshots/02-sidebar-populated-desktop.png), [drawer](030/screenshots/03-sidebar-drawer-390.png). | Verified |
| 18 | Empty Notifications panel showed “Mark all read” | `NotificationPanel.svelte` renders Mark all read only when notifications exist; M030 test 7 verifies the empty message and zero Mark all read buttons; [screenshot 24](030/screenshots/24-notifications-empty-desktop.png). | Verified |
| 19 | Settings and Administration tab strips clipped at phone width | `app.css` wraps `.settings-tabs` at `max-width: 640px`; `SettingsTabs.svelte` drops the obsolete scroll-into-view effect. All seven Settings tabs, all six Admin tabs and the selected tab are covered by M030 test 2; [Settings](030/screenshots/04-settings-tabs-390.png) and [Admin](030/screenshots/05-admin-users-390.png). | Verified |
| 20 | Mobile Admin users table could overflow the document | Existing `.admin-users-table-scroll` already scrolls inside its wrapper (`overflow-x: auto`); no product change. M030 test 2 asserts wrapper scroll, no document overflow and all tabs reachable; [screenshot 05](030/screenshots/05-admin-users-390.png). | Verified working; regression coverage added |

## Commands and results

All commands ran from the reconciled worktree with Node 22 on `PATH`. Browser commands targeted the
isolated stack at `127.0.0.1:4293` with the mock provider at `127.0.0.1:4295`; the live server on
`4173` and the existing Vite server on `5173` were not touched. The bootstrap password was read by
Playwright from the isolated review directory and is not recorded here.

| Command | Result |
|---|---|
| `git diff --check` | Pass; clean after all source, test and record edits. |
| `cd web && npm run check` | Pass; client-api type check passed and `svelte-check found 0 errors and 0 warnings`. |
| `cd web && npm run test` | **149 test files passed, 1,400 tests passed**. |
| `cd web && npm run build` | Pass after the product edits; Vite wrote `web/dist`. Not repeated after the e2e-only spec edits because no product source changed. |
| `touch crates/eggui-server/src/main.rs && cargo build --locked -p eggui-server --features test-fixtures` | Pass; forced the embedded `web/dist` rebuild without changing Rust content. |
| `npx playwright test e2e/m030-visual-review.spec.ts --reporter=list` | **7 passed**; includes explicit console/page-error assertions. |
| Broad browser set: `settings-mobile.spec.ts`, `admin-console.spec.ts`, `scheduled.spec.ts`, `sidebar.spec.ts`, `space-m001.spec.ts`–`space-m004.spec.ts`, `space-phone-list.spec.ts`, `space-phone-pages.spec.ts`, `mobile-styling.spec.ts`, `tasks.spec.ts` | **43 passed** in one run after updating the Space M001 archive test to use the shared dialog. |
| `npx playwright test e2e/library.spec.ts --reporter=list` | **4 passed** after the owner decision updated the deleted-source expectation. |
| `git status --short` | Product, plan, tests and closure evidence remain uncommitted; no untracked files outside the M030 work and its evidence. |

No baseline-build comparison run was made for the new browser assertions, so this record does not claim
that they were proven red against `bc7d113`. The broad browser specs write screenshots into historical
closure directories; those tracked files were restored after the runs and the generated untracked frames
were removed, leaving only the M030 evidence directory and the intended source/test changes.

## Browser measurements

Machine-readable values are in [browser-measurements.json](030/browser-measurements.json).

- Sidebar labels: empty, populated and 390 drawer all report text `Projects`, `text-transform: none`,
  `letter-spacing: normal`, weight `700`, size `12px`.
- Settings and Admin tabs at 390: `flex-wrap: wrap`, `overflow-x: visible`, `white-space: normal`,
  `scrollWidth = clientWidth = 358`; every tab is inside 390 and the selected tab is visible.
- Admin users table at 390: wrapper `overflow-x: auto`, `scrollWidth 863`, `clientWidth 356`,
  `scrollLeftAfter 80`, with no document overflow.
- Capabilities: six collapsed rows, 70 expanded rows, 70 total; filtering to `page-refresh-model` found
  one matching row beyond the collapsed slice, and clearing the query restored six rows.
- Coding limits: seven `.input` fields at both widths; `align-items: flex-start`,
  `submit align-self: flex-end`, no document overflow; the first field is fully inside the desktop
  viewport after the scroll reset.
- Scheduled editor at 390: nine controls all carry shared field classes; five selects have one native
  arrow, no manual chevron, 1px border and ~9px radius; the dialog body has
  `scrollWidth = clientWidth = 356` and its footer is reachable by scrolling the dialog.
- Page editor: desktop title tag is `TEXTAREA`, title and body widths both 672, left/right edges identical,
  no document pane overflow. At 390 the title is 314.81 by 179, `overflow-wrap: anywhere`,
  `clientHeight 178` and `scrollHeight 179`; the header is one 358px column, save is right-aligned, and
  the document does not overflow.
- Context panel: 1440 effective row is stacked at 298px with one-line label and one-line value;
  at 390 it is stacked at 336.8px with one-line label and value; `overflow-wrap: normal` and
  `word-break: normal`.
- Notifications: exact empty text is present and `Mark all read` buttons = 0.

## Evidence frames

- Sidebar: [01 empty desktop](030/screenshots/01-sidebar-empty-desktop.png),
  [02 populated desktop](030/screenshots/02-sidebar-populated-desktop.png),
  [03 phone drawer](030/screenshots/03-sidebar-drawer-390.png).
- Settings and Admin: [04 Settings tabs 390](030/screenshots/04-settings-tabs-390.png),
  [05 Admin users 390](030/screenshots/05-admin-users-390.png),
  [06 capabilities desktop](030/screenshots/06-capabilities-desktop.png),
  [07 Coding limits desktop](030/screenshots/07-coding-limits-desktop.png),
  [08 Coding limits 390](030/screenshots/08-coding-limits-390.png),
  [09 Search status 390](030/screenshots/09-search-status-390.png).
- Scheduled: [10 Scheduled editor 390](030/screenshots/10-scheduled-editor-390.png).
- Page editor and details: [11 headingless desktop](030/screenshots/11-page-headingless-desktop.png),
  [12 page details desktop](030/screenshots/12-page-details-desktop.png),
  [13 revisions desktop](030/screenshots/13-page-revisions-desktop.png),
  [14 archive dialog desktop](030/screenshots/14-page-archive-dialog-desktop.png),
  [15 page editor 390](030/screenshots/15-page-editor-390.png),
  [16 page details 390](030/screenshots/16-page-details-390.png).
- Connections and chat: [17 keyless connection](030/screenshots/17-connections-keyless-desktop.png),
  [18 default model](030/screenshots/18-chat-default-model-desktop.png),
  [19 chat details desktop](030/screenshots/19-chat-details-desktop.png),
  [20 chat details 390](030/screenshots/20-chat-details-390.png),
  [21 memory settings 390](030/screenshots/21-memory-settings-focused-390.png).
- Library and notifications: [22 direct upload](030/screenshots/22-library-direct-upload-desktop.png),
  [23 generated asset after source deletion](030/screenshots/23-library-deleted-chat-desktop.png),
  [24 empty notifications](030/screenshots/24-notifications-empty-desktop.png).

## Migration impact and known risks

- Migration impact: **none**. No schema, migration, API, event, export or dependency change; no
  hand-edited generated client artifact.
- The uploaded-file deleted-source copy is intentionally “Not from a chat” per the owner decision.
  “Source chat deleted” remains for generated assets and for source ids that survive without a conversation.
- The focused screenshots include the connection-discovery toast at the top right because the fixture
  connection is discovered in the test; it does not cover any asserted control.
- The Scheduled mobile dialog is taller than the 844px viewport; its footer is reached by scrolling the
  dialog body, as measured, rather than being visible in the first frame.
- New browser assertions were not compared against the baseline build; no baseline-red claim is made.
- The working tree is uncommitted and no commit or push was performed.

## Disposition

**Closed.** The owner decision resolved the Library conflict; every focused, broad and unit gate passes,
and the registry and roadmap record M030 as closed.