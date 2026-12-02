# Chat M011 — Workspace chrome and page-layout corrections

Status: **conditionally closed** (2026-12-02, [closure record](../../closure/chat/011-status.md)).
Implemented in the uncommitted working tree on `feat/reconcile-agent-web-memory-20261122`
(base `56e0bab`), so this plan cites no implementation commit. No schema, no API, no
event, no export change. Repository baseline `41a74f3`, schema 60. The 2026-12-02
implementation review of this milestone found three code defects and two evidence
defects; [Chat M015](015-sidebar-row-menu-focus-and-portal-parity.md) plans the
corrective work and is **ready**, unstarted.
Companion research:
[2026-12-01 chrome and layout defects](../../research/2026-12-01-web-chrome-and-page-layout-defects.md)
(V1–V4).

Repository baseline: `41a74f3` on `feat/reconcile-agent-web-memory-20261122`, schema 60.
Preserve the sidebar, the projects, the palettes and the schedules exactly as they are
outside the four surfaces named here.

Source roadmap: [Chat Experience Roadmap](../../subsystems/chat-roadmap.md).
Applicable decisions:
[ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)
(accessible primitives and design-system constraints),
[ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) (the
local compiled SPA),
[ADR-0012](../../adrs/ADR-0012-project-identity-and-project-instructions.md) (the
project surfaces that already carry the memory mode this plan removes from the header).
Process: [planning process](../../003-planning-process.md) §2.

Primary class: polish, accessibility.

## 1. Objective

Four owner-reported visual defects each have one mechanism, and one pass over the web
shell removes all four:

1. **The chat header stops repeating the application.** The secondary line under the
   conversation title duplicates the composer's model picker, the project settings'
   memory mode and the context panel, and it is the only place the branch control
   exists. It goes, and the branch control moves to a place that works at every width.
2. **The primary sidebar action stops scrolling away.** `New chat` is the first child
   of the element that scrolls, so it leaves the viewport as soon as the chat list is
   long. It becomes a fixed band at the top of the sidebar, in the desktop sidebar and
   in the mobile drawer.
3. **A per-chat menu is never clipped.** The row menu is an un-portalled popover inside
   an `overflow-y: auto` ancestor, so a row near the bottom produces a menu that is
   partly or wholly invisible and never reaches the footer band. It moves to a real
   layer with collision-aware placement.
4. **Pages that fill the shell stop handing their spare height to a filter row.** The
   Scheduled page is a grid with a definite height and default `align-content: stretch`,
   so a taller window makes the filter pills taller. The rows return to content size and
   the page keeps scrolling.

The pass is deliberately narrow: no new component library, no new route, no data
change, and no change to what any filter, branch or menu item *does*.

## 2. Readiness and dependencies

- **HARD:** none. No ADR, no schema, no migration, no dependency change.
- **INTERFACE:** bits-ui `^2.20.6` `DropdownMenu.Portal` and `DropdownMenu.Content`
  (the API is already in use at `ChatWorkspace.svelte:109-110`); the sized-page
  contract in `app.css:5152-5164`; `app.activateBranch` (`app-state.svelte.ts:3819`);
  the `:root` theme tokens used by the glass surfaces; `conversationMenuId` as the
  single open menu (`SidebarContent.svelte:53`).
- **SOFT:** none. WP1–WP4 touch disjoint rules and can land in any order, but WP3 and
  WP2 both move things inside `SidebarContent.svelte` and are easier to review in the
  order given.
- **OPERATIONAL:** Chromium Playwright is the visual gate. `playwright.config.ts:20`
  declares one `Desktop Chrome` project, so the two states this milestone needs — a
  phone-width drawer and a tall window — are `page.setViewportSize` calls inside the
  specs, not a second project.

## 3. Inspected current-state evidence

| Surface | Evidence | What it shows |
|---|---|---|
| Header | `ChatWorkspace.svelte:145-172`, `app.css:1957-2001` | `.chat-subtitle` renders message count, connection, model id, project memory badge and the `Version` select under the title; `min-height: 50px` floors the header |
| Header, mobile | `app.css:4995-4997` | `.chat-subtitle { display: none }` below 720px, so the app is already usable without the line — and the branch control is unreachable there |
| Duplicate surfaces | `Composer.svelte:412`, `ProjectSettingsDialog.svelte:54`, `MemoryManager.svelte:487-509`, `ContextPanel.svelte:424-432` | The model picker, the editable memory mode and the explained memory mode all already exist elsewhere |
| Sidebar scroll | `app.css:947-952`, `SidebarContent.svelte:362-367` | `.sidebar-body` is the scrollport; `.sidebar-primary` is its first child |
| Sidebar footer | `app.css:1210-1217` | `.sidebar-footer` is a non-scrolling sibling: the fixed-band pattern already exists |
| Drawer | `app.css:1759-1769` | `.drawer-content` is `z-index: 80`; its close button is absolute at `top: 12px`; `.sidebar-body` gets `padding-top: 52px` to clear it |
| Row menu | `SidebarContent.svelte:165-216`, `app.css:1089, 1588-1597` | `DropdownMenu.ContentStatic`, `.conversation-row { position: relative }`, `top: calc(100% + 4px)`: always downward, always clipped by `.sidebar-body` |
| Menu form | `SidebarContent.svelte:103-116, 202-213` | The menu hosts a create-project form; `createProjectAndMove` closes the menu and restores the draft on failure |
| Page sizing | `app.css:5119-5122, 5152-5163` | `.app-content` is a flex column; five pages including `.scheduled-page` are `flex: 1; min-height: 0; overflow-y: auto` |
| Filter sizing | `ScheduledTasksPage.svelte:335-342, 381-395` | `.scheduled-page` is a grid with no `align-content`; `.scheduled-filters` is a flex row with default `align-items: stretch`; pills have no fixed height |
| House precedent | `ChatWorkspace.svelte:109-110`, `app.css:1303-1309, 4167-4170` | A portalled menu, an upward-opening footer menu and a sticky element with an opaque background all already exist in this codebase |

The 49.65px-versus-50px header arithmetic and the ~66px wrapped case are in the
research note; they are estimates from declared values, and §12 turns them into
measurements to take rather than results already obtained.

## 4. Invariants and non-goals

Invariants:

- No owner data, route, API, event, export or schema change. Refreshing the page after
  any work package leaves every chat, project, branch, schedule and setting identical.
- Every control that leaves the header remains reachable at every width, by keyboard,
  from the surface that now owns it. The branch control in particular must work below
  720px, which it does not today.
- The sized-page contract is preserved: a page in `app.css:5152-5164` keeps
  `flex: 1; min-height: 0; overflow-y: auto` and still scrolls internally, so no page can
  run past the bottom of the window again.
- A menu is reachable and fully visible for every row, including the last visible row,
  and it overlays the footer band rather than being clipped by the scrollport.
- Keyboard and pointer parity: `New chat`, the row menu, the branch items and every
  filter keep their current tab order, activation keys and labels.
- The sticky band uses existing theme tokens only, so all six palettes (Light, Dark and
  the four M009 dark palettes) render it without a new colour literal.
- Removing the subtitle removes its `$derived` values and any now-unused import; the
  build must not keep dead bindings.

Non-goals:

- No change to chat-row density, sidebar section order, project home, the composer, or
  the palettes.
- No change to filter values, filter order, schedule semantics or the Scheduled page's
  data flow.
- The `*subtitle` classes in `ChartView.svelte` and `ScheduledTasksPage.svelte` are not
  the chat header's line and are out of scope.
- No renumbering of Scheduled Tasks M002, no new Scheduled Tasks milestone, and no
  change to that roadmap.
- No mobile Playwright project, no visual-regression snapshot baseline, no CSS
  framework, no component extraction beyond the two small ones named in WP2 and WP3.
- No change to the profile menu, the MCP Apps theme contract or the plugin bridge.

## 5. Expected changes

| File | Change |
|---|---|
| `web/src/lib/components/chat/ChatWorkspace.svelte` | Delete `.chat-subtitle`; drop the four bindings that exist only for it (`projectFolder`, `messageCount`, `branchCount`, and the `memoryMode*` import); add a `Version` group to the existing conversation menu when `branches.length > 1` |
| `web/src/lib/app-state.svelte.ts` | Remove `changeBranch(event)`, whose only caller is the deleted select; `activateBranch(branchId)` becomes the single entry point |
| `web/src/lib/components/layout/SidebarContent.svelte` | Wrap `.sidebar-primary` and `.sidebar-search` in one sticky band; replace `ContentStatic` with `Portal` + `Content`; keep the form and its focus/close behavior |
| `web/src/app.css` | Header floor and subtitle rule removal (base and 720px); the sidebar band and its drawer variant; the menu's layer and width modifier; `.menu-content--static` removal |
| `web/src/lib/components/scheduled/ScheduledTasksPage.svelte` | `align-content: start` on `.scheduled-page`; `align-items: center` on `.scheduled-filters` |
| `web/src/app.css` (sized-page rule) | **Unchanged.** WP4 fixes the page, not the shared contract |
| `web/e2e/sidebar.spec.ts`, `web/e2e/scheduled.spec.ts`, `web/e2e/navigation.spec.ts` | The four measured assertions in §9 |
| `web/src/lib/components/layout/sidebar-chrome.test.ts`, `web/src/lib/components/chat/chat-header.test.ts` (new, names indicative) | Structure-level unit assertions from §9 |

No Rust file changes in any work package.

## 6. Work packages

Each work package is independently verifiable: it has its own focused test, its own
browser assertion, and it leaves the app shippable.

### WP1 — The header stops repeating the app (V1)

1. Delete the `.chat-subtitle` block (`ChatWorkspace.svelte:145-172`). Four
   bindings exist only for it and all four go with it: `projectFolder` (`:11`),
   `messageCount` (`:27`), `branchCount` (`:28`) and the
   `memoryModeExplanations`/`memoryModeLabels` import (`:5`). `svelte-check` must stay
   clean, which is how a missed use surfaces.
2. Move branch switching into the conversation menu that already exists in the title row
   (`:105-142`). When `app.conversationDetail?.branches.length > 1`, render a
   `DropdownMenu.Group` headed `Version` with one item per branch; the selected branch
   carries a check mark and `aria-checked`, and the item calls
   `app.activateBranch(branch.id)` directly. Do not synthesize a select event.
3. Remove `changeBranch` from `app-state.svelte.ts:3814-3817` once no caller remains.
4. Delete `.chat-subtitle` from `app.css:1993-2001` and from the 720px block
   (`:4995-4997`). Lower `.chat-header`'s `min-height` from 50px to 40px
   (`:1957-1961`) and the 720px override from 46px to 40px (`:4983-4987`).

Verify: a conversation with one branch shows no `Version` group; one with three shows
three items with one checked; activating another branch swaps the transcript; no
`.chat-subtitle` node exists at any width.

### WP2 — One fixed band at the top of the sidebar (V2)

1. Wrap the primary action and the search control in a `.sidebar-primary-band`
   (`SidebarContent.svelte:363-372`). The nav rows, sections and footer stay where they
   are.
2. Make the band `position: sticky; top: 0` inside `.sidebar-body`, with an opaque
   background built from existing tokens, a bottom hairline that reads against both the
   glass sidebar and the drawer, and a z-index below the drawer's close button.
3. The band must bleed over the body's padding (`padding: 12px 10px 10px`,
   `app.css:947-952`) or scrolled rows will show through the 10px side gutters: give the
   band a matching negative inline margin and its own padding rather than changing the
   body's padding.
4. Give `.sidebar-body` a `scroll-padding-top` equal to the band's height, so keyboard
   focus on the first visible row scrolls it *below* the band instead of under it.
5. Drawer variant: keep the close button where it is, and move the 52px reservation from
   `.drawer-content .sidebar-body` (`app.css:1767-1769`) into the band
   (`padding-top: 52px` under `.drawer-content .sidebar-primary-band`). The band then
   sticks at `top: 0` in both scopes, its background covers the strip the close button
   occupies, and content never scrolls through that strip. Rejected alternative: leaving
   the reservation on the body and sticking the band at `top: 52px`, which lets chat rows
   scroll through the 52px strip above the band.

Verify: `New chat`'s box stays inside the sidebar viewport at `scrollTop = 0` and at
maximum scroll, in the desktop sidebar and in the drawer; no row is visible through the
band; tabbing into the list scrolls the focused row clear of the band.

### WP3 — A row menu on a real layer (V3)

1. Replace `DropdownMenu.ContentStatic` with `DropdownMenu.Portal` +
   `DropdownMenu.Content` (`SidebarContent.svelte:175-216`), keeping
   `onOpenChange` and `conversationMenuId` exactly as they are so only one menu is open.
   Set `sideOffset={4}`, `align="end"` and a `collisionPadding` matching the sidebar
   gutter; bits-ui then flips the menu above the trigger and shifts it inside the
   viewport where a downward menu would not fit.
2. Replace `.menu-content--static` (`app.css:1588-1597`) with a modifier for this menu
   (`width: 232px; max-height: min(60vh, 420px); overflow-y: auto`). The width and the
   internal scroll are behaviour the owner already has; do not lose them.
3. Give the portalled menu an explicit layer above the mobile drawer. The shared popup
   layer is `z-index: 80` (`app.css:1548-1552`) and `.drawer-content` is also `80`
   (`:1774`); a portal escapes the drawer's box, so the menu needs a documented value
   above it. Declare the value once with a comment naming both surfaces it must beat.
4. Keep the create-project form working across the portal: focus must land on the input
   when the menu is opened by keyboard, `Enter` must submit, `createProjectAndMove`
   must still close the menu and restore the draft on failure
   (`SidebarContent.svelte:103-116`), and the A007 regression — a menu whose DOM stayed
   inside the wrong row — must not return.
5. If the portal cannot keep step 4 (for example a focus-trap regression in bits-ui
   `2.20`), the fallback is a `position: fixed` popover positioned from the trigger's
   bounding rect with the same markup. Do not fall back to `ContentStatic`, which cannot
   escape the scrollport at all.

Verify: the menu for the last visible row is fully inside the viewport, overlaps the
footer band, is keyboard-traversable, closes on `Escape` and outside click, and still
creates and moves a project.

### WP4 — Pages that fill the shell stop absorbing height (V4)

1. `.scheduled-page` gains `align-content: start` (`ScheduledTasksPage.svelte:335-342`)
   so its three auto rows stay at content size and the page's own
   `overflow-y: auto` handles the rest.
2. `.scheduled-filters` gains `align-items: center`
   (`ScheduledTasksPage.svelte:381-385`) so a pill can never stretch even if a future
   row is taller than its content.
3. Audit the other four pages named in `app.css:5152-5164` — `.agents-page`,
   `.owner-queue-page`, `.library-page`, `.group-board` — for the same class: a root that
   is `display: grid`, a definite height from the shared rule, and no `align-content`.
   Fix only the pages where the symptom reproduces, and record the audit as a table in
   the closure record. Do not add `align-content` to a page that is not a grid.
4. Do not change the shared sized-page rule. It is what keeps long lists scrollable.

Verify: at 1024×768 and 1440×1200 the filter pills have equal heights and do not grow
with the window; a long task list still scrolls inside the page.

### WP5 — Documentation and closure evidence

Write `plans/closure/chat/011-status.md` with the requirements-to-evidence matrix, the
measured boxes from §9, the audit table from WP4, and before/after screenshots at the
three viewports. Update the chat roadmap and the registry. No ADR: no transport,
storage, protocol, licensing or dependency decision is involved.

## 7. Crash, cancel, error and concurrency semantics

This milestone adds no background work, no persistence and no network call of its own.

- The band and the page alignment are pure layout with no state; a crash or reload
  leaves nothing half-applied.
- The row menu keeps its existing contract: one open menu
  (`conversationMenuId`), closed by `Escape`, outside click, and route change. A
  failed `createProjectAndMove` restores the draft name and reopens nothing; the error
  path at `SidebarContent.svelte:113-116` is preserved across the portal.
- The branch menu item awaits `app.activateBranch`, which aborts a live run's monitor
  exactly as the select did (`app-state.svelte.ts:3819-3826`). A failed branch
  activation must leave the previous selection visible, not a blank transcript.
- Two surfaces cannot fight for the sticky band: the drawer unmounts the desktop
  sidebar's content through the existing `Dialog`, and both render
  `SidebarContent` with their own scope class.

## 8. Migration and compatibility

No migration, no schema, no portable-export format change, no API or event change, and
no new dependency. Compatibility matters in three places only:

- **Widths.** The header must not regress at 721-900px, where the subtitle currently
  wraps. The gate covers 1024×768 and 1280×800 plus the 390×844 drawer.
- **Palettes.** The sticky band and the menu background must read in all six palettes;
  the band may only use existing tokens. `.menu-content` already derives its surface
  from the same tokens, so the portalled menu inherits the treatment.
- **Keyboard users.** The branch control changes from a native `<select>` to menu items.
  The new items must expose `aria-checked` and keep `Enter`/`Space` activation; a
  native select's type-ahead is not reproduced, and that loss is recorded in the closure
  record rather than hidden.

## 9. Tests

Focused (new or extended, indicative names):

- `chat-header.test.ts` — the header renders no `.chat-subtitle`; a one-branch
  conversation shows no `Version` group; a three-branch conversation shows three items
  with exactly one `aria-checked="true"`; clicking an item calls `activateBranch` with
  that id.
- `sidebar-chrome.test.ts` — the primary band precedes the nav rows in the DOM and sits
  outside the element that scrolls; the row menu renders through a portal (its parent is
  not the row); the create-project form still submits.
- `scheduled.test.ts` (unit) — the five filters still produce the expected task sets;
  no behaviour change is allowed by this pass.

Browser (extend the existing specs):

- `sidebar.spec.ts` — at 1280×800 and at 390×844 in the drawer: `New chat` is inside the
  viewport at `scrollTop = 0` and after scrolling to the last row; the last row's menu
  is fully inside the viewport and its box reaches below the footer's top edge;
  `Escape` closes it; creating a project from it moves the chat.
- `navigation.spec.ts` — the header exposes no subtitle text; a two-branch conversation
  switches branch from the actions menu at 390×844.
- `scheduled.spec.ts` — at 1024×768 and 1440×1200 the five pills have equal heights and
  the height difference between the two viewports is at most 2px; the list scrolls inside
  the page.
- `@axe-core/playwright` — the chat surface, the sidebar, the open drawer and
  `#/scheduled` report no new violations.

Broad: `npm --prefix web run check`, `npm --prefix web run test` (the full unit suite),
`npm --prefix web run build`, and the whole `web/e2e` suite. No Rust gate is required
because no Rust changes; if the implementation does touch Rust, add
`cargo test --workspace --all-targets -- --test-threads=1`.

## 10. Verification commands

```sh
cd /Users/davidbowman/projects/eggui
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm --prefix web run check          # svelte-check + generated client types
npm --prefix web run test           # vitest, full unit suite
npm --prefix web run build          # production bundle
cd web && npx playwright test e2e/sidebar.spec.ts e2e/navigation.spec.ts e2e/scheduled.spec.ts
```

Two operational notes for whoever runs the browser gate, both observed on this machine
rather than read from the config:

- The config's `webServer` entries allow 10s to start (playwright.config.ts:27 and 35).
  When they time out, start `web/e2e/mock-provider.mjs`, `web/e2e/fixture-plugin.mjs` and
  `cargo run -p eggui-server --features test-fixtures -- serve --bind 127.0.0.1:4173` by
  hand with the same environment, background them with `nohup … & disown`, and let
  `reuseExistingServer` pick them up.
- A Playwright run builds with `--features test-fixtures` and overwrites
  `target/debug/eggui`. Rebuild the plain binary afterwards:
  `touch crates/eggui-server/src/main.rs && cargo build -p eggui-server`.

## 11. Docs

- `plans/subsystems/chat-roadmap.md` — M011 in the milestone list and in the status line.
- `plans/registry.md` — the Chat row and a ready-plan entry, next to the research note.
- `plans/closure/chat/011-status.md` on closure.
- No change to `plans/subsystems/scheduled-tasks-roadmap.md`, no ADR, and no change to
  `docs/`.

## 12. Acceptance

1. No element with class `chat-subtitle` exists on any saved conversation at any width,
   and no message count, model id or connection name is rendered in the header.
2. The header's measured height at 1280×800 is at most 44px and is not greater than its
   pre-change height at 1024×768 and at 1280×800. If the action row rather than the title
   row sets the height at one of those widths, the closure record states which and by how
   much, instead of claiming the target was met.
3. A conversation with two or more branches can switch branch from the conversation
   menu at 1280×800 and at 390×844 in the drawer, with the transcript updating and
   exactly one item marked as current.
4. In the desktop sidebar and in the drawer, `New chat` is fully inside the viewport at
   `scrollTop = 0` and after scrolling to the last chat, and no chat row is visible
   through the band.
5. The menu for the last visible chat row is fully inside the viewport, its bottom edge
   is below the footer's top edge, it is keyboard-traversable, `Escape` closes it, and
   creating a project from it still moves the chat and closes the menu.
6. On `#/scheduled` the five filter pills have equal heights (spread ≤ 1px) and the
   difference in their height between 1024×768 and 1440×1200 is at most 2px, while a
   long task list still scrolls inside the page.
7. Every palette still renders the sidebar band and the portalled menu with an opaque
   surface; no new colour literal is introduced.
8. `npm --prefix web run check`, `npm --prefix web run test`, `npm --prefix web run
   build` and the full `web/e2e` suite pass, with no new axe violation on the four
   surfaces.

## 13. Stop conditions

Stop and re-plan, rather than working around, when:

- The portal breaks the create-project form's focus or submit and the fixed-position
  fallback also fails. That is a primitives problem, not a layout one.
- `New chat` cannot be made sticky without changing the shared `.sidebar-body` padding
  contract for the sections below it.
- Any page can only stop stretching by changing the shared sized-page rule in
  `app.css:5152-5164`; that rule protects every page and is out of scope.
- Removing the subtitle turns out to be load-bearing for a consumer outside the web
  client (a printed view, a plugin bridge or a test fixture). The research note's
  repository search found one markup host and two rules, but the first implementation
  pass must repeat it for the class, `messageCount`, `branchCount` and the
  `memoryMode*` bindings before deleting them.
- A palette fails to render the band opaquely without a new literal.

## 14. Closure evidence and handoff

Closure requires: implementation commits; the requirements-to-evidence matrix; the
measured boxes for acceptance 2, 4, 5 and 6 at the named viewports; the WP4 audit table
for the four other shell pages; before/after screenshots for the header, the sidebar at
maximum scroll, the last row's menu and the Scheduled page at 1024×768 and 1440×1200;
the axe result; and the recorded keyboard limitation of moving branch selection from a
native select to menu items. The closure record recommends
`closed | conditionally closed | corrective pass required`; a failed acceptance item
keeps the milestone active.

Handoff notes for the next milestone: the conversation menu becomes the home of
conversation-scoped controls, so a future per-conversation tool policy or model override
has a place to live. If the WP4 audit finds the stretch class on the other shell pages,
that is a separate corrective plan, not an extension of this one.
