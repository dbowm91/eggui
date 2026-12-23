# Chat M030 — Visual review remediation across the shell, Settings, Space pages, Library, and connections

Status: **closed** (2026-12-20; [closure record](../../closure/chat/030-status.md)). Corrective plan
raised by the owner's visual and capability review of the reconciled tree on 2026-12-20. It carries the
twenty presentation, wiring and copy findings the review recorded; finding 20 is already verified working
and receives a regression gate only. No schema, no API, no event, no export change. Implementation and
evidence are in the closure record. The owner accepted “Not from a chat” on 2026-12-20 for an uploaded
Library file whose source chat was deleted; the existing Library browser assertion was updated to that
semantics.

Repository baseline: branch `reconcile/space-main-20261220`, HEAD
`bc7d1133004510cd68de36f468054e986c0ccbfd`. The worktree is clean at that commit. The branch has
no upstream, so nothing is pushed.

Process: [planning process](../003-planning-process.md) §2, §5. Source direction:
[chat roadmap](../subsystems/chat-roadmap.md) M030; [frontend design system ADR-0003](../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md),
[local asset library ADR-0016](../adrs/ADR-0016-local-asset-library.md) and
[local frontend client contract ADR-0029](../adrs/ADR-0029-local-frontend-client-contract.md) are
unchanged. No new ADR is needed: this is a presentation and wiring correction over existing primitives
and routes.

Primary class: the web client's presentation, control wiring, and user-facing copy across the shell,
Settings, Space pages, Library, and connections.

Dependencies: hard — none. interface — none. soft — none. The work is one corrective pass, split into
disjoint file-ownership packages so parallel work does not edit the same file.

## 1. Objective

The 2026-12-20 visual review drove the running app at 1440×900 and 390×844, exercised all seven
Settings tabs, all six Administration tabs, all four Agents tabs, Connections, chat send and save-page,
project create/move/home/settings, Library upload/storage/file detail, the command palette, message search,
notifications, archive, the mobile drawer, Page new/export/details/insert/move-panel/archive, and the
Scheduled dialog. Twenty findings remained after the review. The correction makes each one true in the
product and leaves a regression test for every changed surface.

| # | Surface | Finding | Disposition |
|---|---|---|---|
| 1 | Scheduled | Mobile task editor uses bare native controls, has a duplicate chevron, and its form can clip | Fix |
| 2 | Connections / chat | Saving a default model does not propagate to the open chat | Fix |
| 3 | Project settings | Open project memory settings navigates to the wrong Settings tab | Fix |
| 4 | Page editor | Headingless page body is wider than the title on desktop | Fix |
| 5 | Coding settings | Workspace limits inputs do not share a baseline | Fix |
| 6 | Coding settings | A single-section tab still renders an empty jump strip | Fix |
| 7 | Data & schedule | Attachments lists 70 rows with no filter or collapse | Fix |
| 8 | Chat details | Project memory repeats Inheritance and wraps Effective context awkwardly | Fix |
| 9 | Search settings | Preference says On beside “Web search is disabled.” | Fix |
| 10 | Page refresh | Refresh copy says “page API” to the owner | Fix |
| 11 | Page More menu | Revisions loads without opening the Details drawer | Fix |
| 12 | Chat message | Read aloud is a dead “coming soon” action | Fix |
| 13 | Library file detail | Direct uploads say “Source chat deleted” | Fix |
| 14 | Page More menu | Archive uses native `window.confirm` | Fix |
| 15 | Connections | A keyless connection carries a red “No key” badge | Fix |
| 16 | Page editor (mobile) | Header crowds and long titles clip mid-word | Fix |
| 17 | Sidebar | Empty Projects is uppercase and populated sections are not | Fix |
| 18 | Notifications | Empty state still renders “Mark all read” | Fix |
| 19 | Settings / Admin (mobile) | Tab strips clip at phone width with no affordance | Fix |
| 20 | Admin users (mobile) | Users table scrolls inside its wrapper | Verified working; regression gate only |

## 2. Inspected current-state evidence

All paths are relative to the repository root. Findings were read from the source and measured in the
isolated review instance; no tracked file has been changed yet.

1. **Scheduled editor.** `web/src/lib/components/scheduled/ScheduledTaskEditor.svelte` imports
   `ChevronDown` at line 4, wraps the timezone select in `.task-select-wrap` at lines 278–291 and paints
   a second chevron, and uses bare inputs/selects/textareas with no `.input`/`.select`/`.textarea`
   classes. `.task-editor-body` is a `display:grid` at lines 379–384; `.task-select-wrap` does not
   prevent a long timezone option from sizing the grid column. At 390×844 the editor is reachable only after
   the dialog opens and its controls do not match the app's styled fields.
2. **Default model.** `web/src/lib/components/connections/ConnectionCard.svelte:79-86` calls
   `app.chooseDefault(connection, model)`. `web/src/lib/app-state.svelte.ts:5056-5071` writes
   `defaultModel` and storage, without touching `selectedConnectionId` or `selectedModelId`.
   `applySavedDefault()` returns early while a connection is selected (`:5057`), and is called only from
   `loadConnections()` (`:2711`). The open chat therefore keeps the previous composer model.
3. **Project memory route.** `web/src/lib/app-state.svelte.ts:2265-2279` navigates to
   `/settings` and then tries to reveal `memory-project-${folderId}`. Memory project settings live on
   `/settings/memory`, so the reveal finds no target. Call sites are
   `web/src/lib/components/chat/ContextPanel.svelte:445` and
   `web/src/lib/components/project/ProjectSettingsDialog.svelte:102`.
4. **Headingless body width.** `web/src/lib/components/space/PageEditor.svelte:921-923` caps width for
   `.space-document > .page-section-preview` and `.space-document-title`. A page with no section
   headings renders `PageBlockEditor` directly in `.space-document`; its root is `.page-blocks`
   (`PageBlockEditor.svelte:269`), so it gets the document's full content width. Measured at 1440×900:
   title x=641–1313, body x=592–1362, document x=528–1426.
5. **Coding limits form.** `web/src/lib/components/settings/SettingsPage.svelte:439-545` renders the
   Coding workspace limits. `.deadline-controls` at `:1056-1068` is `display:flex; align-items:flex-end`;
   field min-width rules are at `:1074-1078`. Measured input top y values are 680, 680, 641, 661, 680 and
   the next row is 807/826 because hint heights differ; bottoms align instead of the inputs.
6. **Single-section jump strip.** `SettingsPage.svelte:33` defines `sectionItems`; `:248-252` refreshes
   it from `.settings-section h2[id]`; the nav is rendered unconditionally at `:985-989`. The Coding tab
   has one section and still shows a jump strip.
7. **Attachments list.** `SettingsPage.svelte:43-57` derives `capabilityRows` from every connection and
   model; `:750-765` renders all rows with no filter and no collapse. With 70 models the Attachments
   heading is at y=275 and Storage begins at y=6240. The custom override form and Storage section follow.
8. **Chat details.** `web/src/lib/components/chat/ContextPanel.svelte:417-449` renders a Mode row at
   `:424`, a duplicate Inheritance badge row at `:425-430`, an explanation at `:432`, and an extra
   paragraph at `:433-438` that repeats `memoryModeExplanations.inherit_global`
   (`web/src/lib/memory.ts:96-102`). The effective-context row at `:456` joins its label and the value
   `{app.contextMeasure} · {tokens} / {tokens} tokens` in one flex row; global CSS
   `web/src/app.css:5709-5737` gives `dd` a 65% max-width with `overflow-wrap:anywhere`, so both the
   label and the word “tokens” break across lines.
9. **Search effective state.** `web/src/lib/components/settings/SearchSettings.svelte:86-102` binds the
   checkbox to `app.webSearchEnabled`, labels it `On` / `Off` at `:99`, and shows
   `app.eggsearchMessage` at `:102`. `app-state.svelte.ts:2565-2578` sets `eggsearchEnabled` from the
   service status. With `EGGUI_EGGSEARCH_URL=off` the preference can be on while
   `app.eggsearchEnabled` is false, producing “On” beside “Web search is disabled.”
10. **Refresh copy.** `web/src/lib/space-api.ts:180-194` `refreshOutcomeLabel` returns
    `'not reported by the page API.'` for a missing outcome.
    `web/src/lib/components/space/PageRefreshControls.svelte:132` labels the row “Last outcome” and
    `:147` says “Existing schedule status is not included in the page API.”
    `web/src/lib/components/space/SpacePage.svelte:450` also renders the same label.
11. **Revisions.** `SpacePage.svelte:43` declares `detailsOpen`; the More menu item at `:494` calls
    `spaceState.loadRevisions()` only; the Details drawer at `:638-659` renders only while
    `detailsOpen`. The menu action loads data that the owner cannot see.
12. **Read aloud.** `web/src/lib/components/chat/MessageItem.svelte:3` imports `Volume2`; the button at
    `:245-253` says “Read aloud (coming soon)” and only raises a toast. `toasts` remains used by the
    save-page path at lines 85 and 88.
13. **Library direct upload.** `web/src/lib/components/library/LibraryDetail.svelte:100-110` shows
    “Source chat deleted” whenever `asset.source_conversation_id` is absent, including direct uploads.
    `web/src/lib/library.ts:77-79` `libraryOriginLabel` distinguishes generated from uploaded;
    `LibraryAsset` also carries `origin`, `source_message_id` and `source_run_id`.
14. **Archive confirm.** `SpacePage.svelte:272-285` calls native
    `window.confirm('Archive this page and all of its subpages?')`. The shared
    `web/src/lib/confirm.svelte.ts` exports `confirmDialog`, rendered by
    `web/src/lib/components/ui/ConfirmDialog.svelte`; `confirmDialog.ask({ title, message, confirmLabel,
    cancelLabel?, danger?, optionLabel?, optionHelp? })` resolves to a boolean.
15. **Keyless badge.** `ConnectionCard.svelte:26-29` selects `badge--danger` and the label “No key” when
    `!authentication_configured`, and `Key set` when configured.
16. **Page editor header and title.** `PageEditor.svelte:697-725` places `PageFormatBar` and
    `.space-editor-save` (Insert, Details, Saved status, Save) in `.space-editor-head`.
    `PageFormatBar.svelte:27-64` has four buttons in `.page-format-bar` (CSS `:67-95`). Mobile CSS at
    `PageEditor.svelte:991-1006` only sets `flex-wrap: wrap` and smaller gaps, so groups wrap by
    accident. The title at `:756-765` is a single-line `<input>` styled at `:926-941`; at 390×844 the
    frame `27-page-mobile.png` shows “Review the workspace and sho” clipped mid-word with no ellipsis.
17. **Sidebar label casing.** `SidebarContent.svelte:561-563` renders the empty Projects section as
    `<p class="sidebar-label"><span>Projects</span></p>`; `SidebarSection.svelte:25-41` renders a
    populated section's label inside `.sidebar-label button.sidebar-section-toggle`. Global
    `web/src/app.css:1207-1218` gives `.sidebar-label` `text-transform: uppercase` and
    `letter-spacing: 0.08em`. Chromium's UA stylesheet resets `text-transform: none` and
    `letter-spacing: normal` on `<button>`, confirmed with a computed-style probe against the installed
    Playwright Chromium. The populated sidebar frames `12-populated-sidebar.png` and
    `42-mobile-drawer.png` show sentence-case “Projects” and “Recents”, while the empty state shows
    uppercase “PROJECTS”. Archived is also a `<p class="sidebar-label">` and inherits uppercase.
18. **Notifications empty state.** `NotificationPanel.svelte:49-57` renders “Mark all read” unconditionally
    and only disables it when `unread === 0`. The empty panel at :42-97 therefore still carries an action
    that cannot do anything.
19. **Mobile tab strips.** `web/src/app.css:5024-5056` makes `.settings-tabs` a single flex row with
    `overflow-x: auto` and `white-space: nowrap`. `SettingsTabs.svelte:16-19` describes the strip as a
    766-pixel row in a 358-pixel window and scrolls the selected tab into view. `AdminTabs.svelte:34` uses
    the same class with `admin-tabs`. On phone widths the strip clips without showing that it scrolls.
20. **Admin tables.** `AdminUsers.svelte:279-338` wraps the table in `.admin-users-table-scroll`;
    `:360` sets `min-width: 0; overflow-x: auto`. At 390×844 the document itself does not overflow and
    the wrapper scrolls horizontally. This was verified working during the review; no layout change belongs to
    this plan.

## 3. Invariants and non-goals

- No backend, database, migration, API route, event, export format, authentication, tool, or permission
  change. Schema remains 78, export format 13, `MEMORY_RETRIEVAL_VERSION` 4, MSRV 1.89.0, and frozen
  migrations are untouched.
- No change to what any setting means, to memory mode semantics, to archive/delete behavior, to refresh
  scheduling, or to Library retention. Only presentation, navigation target, feedback, and dead-control
  cleanup change.
- The Settings tab split, its `role="tablist"` keyboard behavior, and its row arithmetic are preserved;
  wrapping the strip must not drop tab targets, accessible names, or selected-tab visibility.
- The page title remains a single logical line of text: newlines are never stored or rendered, the 160
  character bound remains, `Page title` remains the accessible name, and focus/select behavior from
  `SpacePage.svelte` still works.
- Page Archive keeps its confirmation question and cancel/confirm outcomes; only the dialog primitive changes.
- The dead Read aloud control is removed; save-page toasts remain.
- The 20th finding is not changed. No unrelated native confirm (for example section delete in
  `PageEditor.svelte`) is migrated in this pass.
- No generated artifact is hand-edited. `web/src/lib/client-api.generated.ts` stays generated by
  `npm run generate:client-api-types`.
- Tests are not weakened, skipped, or widened to accept both states.

## 4. Expected changes

| Group | Files | Work |
|---|---|---|
| A | `ConnectionCard.svelte`, `app-state.svelte.ts`, `ContextPanel.svelte`, `MessageItem.svelte`, `LibraryDetail.svelte`, `library.ts` and their unit tests | Default propagation, memory route, context details, dead action, Library source state, Keyless badge |
| B | `SettingsPage.svelte`, `SearchSettings.svelte`, `ScheduledTaskEditor.svelte`, `SettingsTabs.svelte`, `NotificationPanel.svelte`, `web/src/app.css` and their unit tests | Styled scheduled fields, section strip visibility, capability filter/collapse, deadline alignment, effective search label, tab wrap, notification empty action, sidebar label casing |
| C | `SpacePage.svelte`, `PageEditor.svelte`, `PageRefreshControls.svelte`, `space-api.ts`, `PageFormatBar.svelte` (only if needed) and their unit tests | Headingless width, revisions drawer, archive dialog, refresh copy, mobile header/title, title auto-grow |
| D | `web/e2e/m030-visual-review.spec.ts` (new), targeted assertions in existing specs only if needed | Browser gates, screenshots, mobile/desktop evidence |

No file appears in two groups. `web/src/app.css` is owned only by Group B; Group A styles its effective
context row inside `ContextPanel.svelte` or uses a class Group B adds, coordinated before integration.
`SpacePage.svelte` and `PageEditor.svelte` are owned only by Group C; `PageFormatBar.svelte` is
included in Group C so the header layout has one owner.

## 5. Work packages

### WP1 — Connections, chat details, Library and contextual state (Group A)

1. **Default model propagates.** In `app-state.svelte.ts`, make `chooseDefault` set
   `selectedConnectionId` and `selectedModelId` for the open chat before or as it writes `defaultModel`
   and storage. Keep the existing conversation-load behavior intact: opening a conversation or branch that
   already has its own run model still restores that run's model; a conversation with no run model adopts
   the new default. Add unit coverage with an already-open chat asserting the composer selection changes
   immediately, and a browser assertion that selecting a default in Connections updates the open chat's model
   picker without a reload. Exercise conversation open/branch after selection to prove no overwrite
   regression.
2. **Project memory route.** Change the navigation target in `app-state.svelte.ts` to
   `/settings/memory`, then reveal and focus `memory-project-${folderId}` (falling back to the
   `memory-projects-heading` anchor). Confirm both call sites still work from ContextPanel and
   ProjectSettingsDialog, including a project without a memory row.
3. **Context details cleanup.** Remove the duplicate Inheritance row and the extra explanation paragraph
   in `ContextPanel.svelte`; keep one Mode row and one explanation derived from the existing
   `memoryModeExplanations` map. Give the Effective context row a dedicated class and stack its label and
   value full-width so neither the label nor “tokens” breaks in a narrow column; leave other detail rows
   aligned as before. Add unit assertions proving there is one inheritance explanation, one row, and that the
   effective row carries the full value. Verify the context panel at desktop and mobile widths.
4. **Remove Read aloud.** Delete the `Volume2` import and the “Read aloud (coming soon)” button and its
   toast from `MessageItem.svelte`. Keep `toasts` because save-page still uses it. Add a unit or browser
   assertion that no Read aloud control is present in a message action row.
5. **Library source state.** Add a helper in `library.ts` that classifies the source chat as
   `linked` when `source_conversation_id` exists, `deleted` when the asset is generated or carries a
   source message/run id without a conversation, and `none` for a direct upload. Render the linked link
   for `linked`, “Source chat deleted” only for `deleted`, and a neutral “Not from a chat” row for
   `none` (or omit the row for `none` if the detail layout reads better; keep one consistent copy).
   Add unit tests for all three classifications and a browser assertion for a direct upload; keep the
   existing deleted-chat assertion passing.
6. **Keyless badge.** In `ConnectionCard.svelte`, use the neutral `.badge` class and label `Keyless`
   when `!authentication_configured`; keep `badge--success` and `Key set` when configured. Add a unit
   or browser assertion that a keyless connection has no `badge--danger` and no “No key” label.

### WP2 — Settings, scheduled editor, shell CSS and notifications (Group B)

1. **Scheduled editor fields.** In `ScheduledTaskEditor.svelte`, add the app field classes
   (`input`, `select`, `textarea`) to every text/number/date input, select and instructions textarea;
   remove the `ChevronDown` import, the `.task-select-wrap` wrapper and its CSS; set
   `grid-template-columns: minmax(0, 1fr)` on the form/body grid and `min-width: 0` on grid children so
   a long timezone option cannot widen the dialog. Verify the editor at 390×844 has styled controls, one
   chevron, no horizontal overflow, and editing still saves through `web/e2e/scheduled.spec.ts`.
2. **Single-section jump strip.** In `SettingsPage.svelte`, render the section nav only when
   `sectionItems.length > 1`; keep it for tabs with two or more sections and update `sectionItems` when
   the active tab changes. Add a unit/browser assertion that Coding has no jump strip and General (or
   another multi-section tab) does.
3. **Attachments filter and collapse.** Add `capabilityQuery` and `capabilityExpanded` state to
   `SettingsPage.svelte`. Derive a filtered list across all rows by model, connection, detected capability,
   source and override; render a labelled search field and a visible count; default to a collapsed first
   slice (six rows) with “Show all N” and “Show fewer” controls; when a query is present search all rows,
   show every match, and show a no-match message. Keep the custom override form and Storage section.
   Add a unit test or browser fixture with 70 models proving a match beyond the first six is found by
   query and that Show all reveals all rows.
4. **Deadline controls alignment.** Change `.deadline-controls` in `SettingsPage.svelte` from
   bottom alignment to top-aligned columns (for example `align-items: flex-start` with a grid or
   consistent field wrappers and a deliberate button row) so the inputs share a baseline despite different
   hint heights; verify at 1440×900 and 390×844. Inspect `SearchSettings.svelte:381-393` for the same
   class and apply the shared rule there if it has the same ragged layout.
5. **Search effective label.** In `SearchSettings.svelte:86-102`, show `On · service unavailable` when
   `app.webSearchEnabled && !app.eggsearchEnabled`; keep `On` when both are true, `Off` when the
   preference is off, and keep the service hint. Add unit/browser coverage with the service disabled.
6. **Tab strip wrapping.** In `web/src/app.css`, at `max-width: 640px` make `.settings-tabs` wrap
   (`flex-wrap: wrap; overflow-x: visible; white-space: normal`) with sensible gap/padding so every tab is
   visible on Settings and Administration at 390 pixels and the document does not overflow horizontally.
   Update `SettingsTabs.svelte`'s obsolete scrolling comment and the `scrollIntoView` effect if wrapping
   makes it unnecessary; keep focus/selection behavior and tab keyboard navigation. Verify all seven Settings
   tabs and all six Administration tabs.
7. **Sidebar label casing.** In `web/src/app.css:1207-1218`, remove
   `text-transform: uppercase` and `letter-spacing: 0.08em` from `.sidebar-label` so the empty
   Projects and Archived labels are sentence-case and match the populated button labels; confirm populated
   labels keep their 700 weight and the empty section still renders the create form. Add a browser or unit
   assertion that both the empty and populated Projects labels render with the same casing.
8. **Notifications empty state.** In `NotificationPanel.svelte:49-57`, render “Mark all read” only when
   there is at least one notification; keep the empty state heading/message/footer. Add unit or browser
   coverage that the empty panel has no Mark all read and a non-empty panel does.

### WP3 — Space pages, page editor and refresh copy (Group C)

1. **Headingless body width.** In `PageEditor.svelte` CSS, apply the same
   `width: min(100%, 42rem); margin-inline: auto` constraint to the headingless body's
   `.page-blocks` root as to the title and section previews. Keep heading sections unchanged. Add a unit
   test asserting the body root is constrained, and a browser measurement at 1440×900 showing title and body
   share the centered width; confirm mobile alignment remains aligned.
2. **Revisions opens Details.** In `SpacePage.svelte`, add an `openRevisions()` function that sets
   `detailsOpen = true`, awaits `tick()`, then calls `spaceState.loadRevisions()` (and focuses or
   scrolls the details panel if the existing pattern does so). Wire the More → Revisions item to it.
   Add a unit test clicking More → Revisions, asserting `.space-details` is present and
   `listPageRevisions` was called; keep the existing details helper behavior.
3. **Archive uses the shared dialog.** In `SpacePage.svelte`, import `confirmDialog` from
   `../../confirm.svelte` and replace `window.confirm` in the Archive action with
   `await confirmDialog.ask({ title: 'Archive page?', message: 'Archive this page and all of its subpages?',
   confirmLabel: 'Archive page', danger: true })`. Proceed only on `true`; keep cancel as a no-op and
   preserve focus/navigation after confirmation. Add a unit test that the confirm dialog opens, cancel does
   not archive, and confirm archives; do not touch section delete's own dialog.
4. **Refresh copy.** Replace the internal API wording in `space-api.ts` and `PageRefreshControls.svelte`
   with owner-facing copy: a missing outcome reads “No refresh outcome recorded.” and the note explains that
   the schedule status/global switch is not part of this page's refresh without saying “page API.”
   Update or add tests in the relevant space API and PageRefreshControls test files, and keep the
   SpacePage render consistent.
5. **Mobile page editor header.** In `PageEditor.svelte`, at `max-width: 639px` make
   `.space-editor-head` a predictable one-column grid: the format bar occupies its own row with
   `min-width: 0` and horizontal scrolling if its four buttons ever exceed the width, and the
   Insert/Details/Saved/Save group occupies its own non-wrapping row aligned to the end; remove accidental
   `flex-wrap` crowding. Keep desktop layout as one row. `PageFormatBar.svelte` may gain
   `min-width: 0; max-width: 100%; overflow-x: auto` so it never pushes the header wider.
6. **Long title readability.** Replace the single-line `<input id="space-page-title">` with a
   single-line logical auto-growing `<textarea>` (`rows="1"`, `resize: none`, `overflow: hidden`,
   `display: block`, border-free styling matching the current title, `font: inherit`). Prevent Enter
   from inserting a newline and normalize pasted newlines to spaces; keep `maxlength="160"`, the
   accessible name “Page title”, `onTitleChange` semantics, and auto-size the height to
   `scrollHeight` after input and when the document width changes (window resize/ResizeObserver). Update
   `SpacePage.svelte`'s `#space-page-title` queries so focus/select works on the textarea. Add unit
   tests for typing, Enter, pasted newlines and height growth, and browser assertions at 390×844 and
   1440×900 that the title wraps fully without mid-word clipping and stays aligned with the document.

### WP4 — Browser gates and visual evidence (Group D, after WP1–WP3)

Add `web/e2e/m030-visual-review.spec.ts` as a focused gate against the isolated stack at 1440×900 and
390×844. It must assert real DOM outcomes, not visibility alone:

- default model propagates to an already-open chat and survives reload;
- project memory settings land on `#/settings/memory` and focus/reveal the project row;
- ContextPanel has one inheritance explanation, one Mode row, and an effective row that does not wrap
  its label or “tokens”; no Read aloud control;
- Library direct upload shows neutral source copy, deleted-chat copy still appears for a linked asset;
- keyless connection has neutral Keyless badge;
- Scheduled editor at 390 has styled controls, one chevron, no horizontal overflow;
- Coding has no jump strip; a multi-section tab still has one;
- Attachments search finds a row beyond the first six and Show all reveals all rows;
- Coding limits inputs align at the same top y on desktop and mobile;
- Search shows `On · service unavailable` with the service off;
- page refresh copy contains no “page API”;
- Page More → Revisions opens `.space-details` and shows revisions;
- Page Archive opens the shared alert dialog (not a browser dialog) and cancel leaves the page;
- mobile Page editor header rows are predictable and a long title is fully visible (wrapped or cleanly
  ellipsized), not clipped mid-word;
- empty and populated Projects sidebar labels render with the same casing; notifications empty panel has
  no Mark all read; Settings and Administration tabs are all visible without clipped edges or document
  overflow;
- Admin users table wrapper scrolls at 390 while the document does not overflow.

Capture fresh first-screen and relevant-interaction frames at both widths under
`plans/closure/chat/030/screenshots/`. Where practical, confirm the new assertions fail against the
baseline build; report accurately if a baseline run is not made.

### WP5 — Documentation and closure (parent after integration)

Write `plans/closure/chat/030-status.md` with the requirements-to-evidence matrix for all 20 findings,
exact commands and results, browser frames, migration impact (none), known risks and disposition. Update
this plan to **implemented/closed**, `plans/registry.md` (move M030 from ready to the closed narrative
and add the closure table row), and `plans/subsystems/chat-roadmap.md` M030 bullet.

## 6. Crash, cancel, error and concurrency semantics

- Choosing a default model performs no network mutation beyond the existing settings write; if storage
  fails, the in-memory selection still reflects the chosen default and the existing error surface applies.
- Opening project memory settings while the Settings page is loading waits for the route change and then
  reveals the row; if the project has no memory row, it lands on the memory projects heading without
  throwing.
- Closing the page archive dialog or cancelling it performs no mutation or navigation; errors from archive
  continue through the existing handler.
- Opening Revisions awaits the drawer render before loading; a failed list request shows the existing error
  surface inside the open drawer.
- Auto-growing the title observes width changes without timers; resizing or unmounting cleans up the
  observer.
- Wrapping Settings/Admin tabs changes only layout; tab keyboard navigation, focus, and route selection
  remain synchronous.
- The capability filter reads all rows, not only the rendered slice, so a query cannot miss a row hidden by
  collapse.
- No concurrent writes are introduced; all work packages touch disjoint files.

## 7. Migration and compatibility

None. No SQL migration, schema change, API contract change, event shape, export format, or dependency
change. The web client remains generated against the frozen client contract; `web/src/lib/client-api.generated.ts`
is not edited by hand. The current baseline constraints stay: schema 78, export format 13,
`MEMORY_RETRIEVAL_VERSION = 4`, M031 wake-retry API, frozen migrations, `--locked`, and Node 22.

## 8. Tests and verification commands

Focused unit tests (run from `web` with Node 22):

```sh
export PATH="/opt/homebrew/opt/node@22/bin:$PATH"
cd web
npm run test -- src/lib/library.test.ts src/lib/components/chat/context-panel.test.ts \
  src/lib/components/space/PageEditor.test.ts src/lib/components/space/SpacePage.test.ts \
  src/lib/components/space/PageRefreshControls.test.ts src/lib/space-api.test.ts \
  src/lib/components/settings/settings-tabs.test.ts
```

Add whichever focused test files Group B creates for Settings, Search, Scheduled and Notifications to
that invocation. Broad web gates:

```sh
npm run check
npm run test
npm run build
```

No Rust source is changed, but the server embeds `web/dist` at compile time. Before any browser gate:

```sh
cargo build -p eggui-server --features test-fixtures
```

Browser gate against an isolated stack on ports separate from the live server (`4173`) and the existing Vite
server (`5173`): restart only the isolated server, mock provider and Vite stack after the build, then run

```sh
export PATH="/opt/homebrew/opt/node@22/bin:$PATH"
cd web
EGGUI_E2E_BASE_URL=http://127.0.0.1:5293 npx playwright test e2e/m030-visual-review.spec.ts --reporter=list
```

The exact isolated stack uses `EGGUI_CONFIG_DIR` and `EGGUI_DATA_DIR` under a temporary review
directory, `EGGUI_BOOTSTRAP_ADMIN_PASSWORD` set to a local isolated test value that is never recorded in
source or logs, `EGGUI_EGGSEARCH_URL=off`, `EGGUI_TEST_CHECK_RUNNER=fixture`, and ports 4293/4294/4295
(server/widget/mock provider) plus 5293 for Vite. Never point the gate at 4173 or 5173. Broad relevant
browser specs: `settings-mobile.spec.ts`, `admin-console.spec.ts`, `scheduled.spec.ts`,
`sidebar.spec.ts`, `library.spec.ts`, `space-m001.spec.ts`–`space-m004.spec.ts`,
`space-phone-list.spec.ts`, `space-phone-pages.spec.ts`, `mobile-styling.spec.ts`,
`tasks.spec.ts`, and the new spec. Run them against the same isolated stack; do not run the whole suite
if it would require touching a live service. If a broad spec has a pre-existing failure, record it and
triage against baseline honestly.

## 9. Acceptance

1. All 19 corrective findings are implemented in the product and all 20 have regression coverage (item 20
   is a regression-only assertion).
2. Focused unit tests pass; `npm run check`, `npm run test`, and `npm run build` pass.
3. The focused browser gate passes at 1440×900 and 390×844 with fresh frames and no console errors.
4. The broad relevant browser specs pass on the isolated stack, or any pre-existing failure is recorded and
   triaged against baseline.
5. No schema/API/event/export change, no hand-edited generated artifact, no test weakening, no live-server
   touch, and no secret in the record.
6. The closure record contains the requirements-to-evidence matrix, exact commands, results, browser
   measurements, migration impact (none), known risks and disposition; registry and roadmap are updated
   atomically.

## 10. Stop conditions

Stop and tell the owner if: a fix requires a backend, schema, permission, or API change; a test can only
pass by weakening an assertion; the page title change breaks existing title focus/select behavior or stores
newlines; wrapping the Settings/Admin tabs drops a tab target or breaks keyboard navigation; the isolated
stack cannot be started without touching the live server; or a broad browser failure cannot be triaged against
the baseline after reasonable investigation.

## 11. Closure evidence and handoff

Implementation commit(s) and the closure record live under `plans/closure/chat/030-status.md` and
`plans/closure/chat/030/screenshots/`. The closure record must state what was actually run, what was not
run, any pre-existing failures, and whether any assertion was shown to bite against the baseline. Do not
claim closure from source inspection alone. Handoff after closure: no follow-on plan is created unless a
stop condition fires; the owner-visible result is the reconciled app at `bc7d113` plus this corrective
pass, and the registry/roadmap reflect the real status. Closure record:
[030-status.md](../../closure/chat/030-status.md) — **closed** after the owner decision above. All
changes remain in the uncommitted working tree; no commit or push was made because none was requested.
