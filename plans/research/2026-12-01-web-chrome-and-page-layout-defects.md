# 2026-12-01 — Web chrome and page-layout defects

Status: read-only research, planning only; nothing here is implemented. Repository
baseline `41a74f3` (schema 60), branch `feat/reconcile-agent-web-memory-20261122`.
Companion plan: [Chat M011](../implementation/chat/011-workspace-chrome-and-page-layout.md).

## Scope and method

Four owner-reported visual defects: the chat subtitle, the `New chat` button's
stickiness, the per-chat `...` menu near the bottom of the sidebar, and the Scheduled
page's filter row on a large screen. Method: read the markup and the styles that
produce each surface and trace the layout chain from `.app-shell` down, so each
finding states a mechanism rather than a symptom. No browser was driven for this note;
every size claim is arithmetic over declared CSS values and is labelled as such.

## What already holds

- The shell is a sized flex column with pages that opt into their own scrolling:
  `.app-shell` (100dvh, `overflow: hidden`), `.app-main` (column, `overflow: hidden`),
  `.app-content` (column, `overflow: hidden`), and the shared sized-page rule
  `flex: 1; min-height: 0; overflow-y: auto` (app.css:435, 503, 539, 5119, 5152).
- The sidebar already separates a scrolling body from a fixed footer: `.sidebar-body`
  scrolls and `.sidebar-footer` does not (app.css:947, 1210). Only the top band is
  missing from that pattern.
- The app already portals a menu correctly: the chat header's conversation menu uses
  `DropdownMenu.Portal` + `DropdownMenu.Content` (ChatWorkspace.svelte:109-110).
- The profile menu opens upward on purpose (`.menu-content.profile-menu` with
  `bottom: calc(100% + 6px)`, app.css:1303-1309), so "a menu near the bottom opens
  upward" is an established pattern rather than a new idea.
- `.chat-subtitle` is already `display: none` below 720px (app.css:4995-4997), so the
  header is a proven no-op without it at that width.
- `position: sticky` is already used in this codebase with an opaque background
  (widget table headers, app.css:4167-4170), so the technique is not new either.

## Findings

| ID | Defect | Mechanism | Where |
|---|---|---|---|
| V1 | The chat subtitle repeats the composer and the project settings, and is the only host of the Version control | Header secondary line rendered for every saved chat | ChatWorkspace.svelte:145-172; app.css:1993-2001, 4995-4997 |
| V2 | `New chat` scrolls out of view | It is the first child of the element that scrolls | SidebarContent.svelte:362-367; app.css:947-964 |
| V3 | A per-chat `...` menu near the bottom is invisible | Un-portalled `ContentStatic` inside an `overflow-y: auto` ancestor, anchored `top: 100%` | SidebarContent.svelte:165-216; app.css:1089, 1588-1597 |
| V4 | The Scheduled filter pills stretch vertically as the window grows | A grid page with a definite height and default `align-content: stretch`, inside a flex pill row with default `align-items: stretch` | app.css:5152-5164; ScheduledTasksPage.svelte:335-342, 381-395 |

## Detail

### V1 — the header's second line duplicates three other surfaces

The subtitle renders message count, connection name, selected model id, the project
memory-mode badge and, when `branchCount > 1`, the `Version` select
(ChatWorkspace.svelte:145-172). Four of those five already have a better home:

- The model and the connection are the composer's model picker
  (Composer.svelte:412 `<ModelPicker />`, and the `:525` prompt when no model is
  selected), which is where the owner changes them.
- The project memory mode is editable in `ProjectSettingsDialog.svelte:54` and
  `MemoryManager.svelte:487-509`, and is displayed with its explanation in
  `ContextPanel.svelte:424-432`.
- The message count is what the message list is.
- The conversation-level memory state, which the badge does not show, is the
  Incognito control in `.chat-actions` (ChatWorkspace.svelte:174-188).

A repository-wide search finds exactly one markup host for the class —
`ChatWorkspace.svelte:145` — and two rules for it (`app.css:1993`, `:4995`), so no other
surface shares the line and removing it is a single-file deletion plus its rules. (The
matching paths under `.worktrees/` are stale checkouts, not live code.)

The `Version` select is the exception: it is the only branch-switching control in the
app, and `@media (max-width: 720px) { .chat-subtitle { display: none } }`
(app.css:4995-4997) hides it below 720px. On a phone, a conversation with multiple
branches therefore cannot switch version at all. That makes relocating the control
corrective work in its own right, independent of the space question.

On height, the arithmetic from the declared values (h1 `17px` × `1.25` = 21.25px;
subtitle `11px` × `1.4` + `1px` margin = 16.4px; header padding `6px` twice =
12px) is 49.65px against a `min-height: 50px` floor (app.css:1957-1961). So at a wide
window, **deleting the subtitle alone does not make the header shorter** — the floor
absorbs it, and the floor has to drop in the same pass. Where the vertical cost is
already visible is a medium window, where `.chat-subtitle` has
`flex-wrap: wrap` (app.css:1993-2001) and the line becomes two, taking the header to
roughly 66px.

### V2 — the primary action lives inside the scrollport

`.sidebar-content` is a `height: 100%` flex column; `.sidebar-body` is
`flex: 1; min-height: 0; overflow-y: auto; padding: 12px 10px 10px`
(app.css:942-952); and `.sidebar-primary`, which holds the `New chat` button
(SidebarContent.svelte:363-367), is its first child. Everything in that element scrolls
together, so the primary action leaves the viewport as soon as the chat list is taller
than the sidebar.

`.sidebar-footer` is a **sibling** of the body and `flex: 0 0 auto`
(app.css:1210-1217), so the shell already expresses "fixed band, scrolling list". The
one complication is the mobile drawer: `.drawer-content` is `z-index: 80` and its
close button is `position: absolute; top: 12px; right: 10px; z-index: 2`
(app.css:1759-1765), while `.drawer-content .sidebar-body` adds `padding-top: 52px`
to clear it (app.css:1767-1769). A band stuck at `top: 0` would slide under that close
button and collide with it, so the drawer needs its own offset or the close button has
to join the band.

### V3 — the menu is clipped, so "near the bottom" means "not visible"

`.conversation-row` is `position: relative` (app.css:1089-1095) and the row menu is
`DropdownMenu.ContentStatic` with `.menu-content--static`
(SidebarContent.svelte:175; app.css:1588-1597):

```css
position: absolute;
top: calc(100% + 4px);
right: 0;
z-index: 80;
width: 232px;
max-height: min(60vh, 420px);
overflow-y: auto;
```

Two consequences follow from that trio. It always opens **downward** — there is no
flip — and it is a descendant of `.sidebar-body`, whose `overflow-y: auto` clips it
(app.css:947-952). A row near the bottom of the scrollport therefore produces a menu
that is partly outside the clip box, and no `z-index` can lift it out: the browser
clips descendants of a scroll container regardless of their stacking. It never reaches
the footer band where the profile trigger sits, which is exactly the reported symptom.

The menu also hosts a live `<form>` for creating a project and moving the chat into it
(SidebarContent.svelte:202-213), so the fix has to keep focus, submit and the
close-on-create behavior. That last part is not optional: [A007's closure
record](../closure/autonomy/007-status.md) already records a browser gate catching a
menu whose DOM stayed inside the wrong row, which made the row match twice when a
project was created from it.

One layering trap: a portalled menu placed at the shared popup `z-index: 80`
(app.css:1548-1552) would tie with `.drawer-content`'s `z-index: 80` (app.css:1774)
inside the mobile drawer. The portal has to sit on a layer that is explicitly above the
drawer, not merely above the row.

### V4 — the page absorbs free height and hands it to the pills

The chain is short and each link is deliberate:

1. `.app-content` is `display: flex; flex-direction: column` (app.css:5117-5121).
2. `.scheduled-page` is in the shared sized-page rule —
   `flex: 1; min-height: 0; overflow-y: auto; overflow-x: hidden`
   (app.css:5152-5164) — so it has a **definite height** equal to the viewport
   remainder. The comment above that rule says the intent: the page fills the height and
   scrolls inside it.
3. The component then declares `.scheduled-page { max-width: 1080px; display: grid;
   gap: 18px; }` with no `align-content` (ScheduledTasksPage.svelte:335-342).
   `align-content: normal` behaves as `stretch` for a grid container with a definite
   height, so the leftover height is distributed across the three auto rows — header,
   filters and list alike.
4. `.scheduled-filters` is `display: flex; gap: 6px; flex-wrap: wrap`
   (ScheduledTasksPage.svelte:381-385) with the default `align-items: stretch`, so each
   pill grows to the height the grid row was given.

A taller window means taller pills. The filter values themselves are fine and the
`.scheduled-page` sizing is what keeps long lists scrollable, so the correction is an
alignment declaration, not a reversal of the sizing contract. The same grid-stretch
class applies to any other page in that shared rule whose root is
`display: grid` — that audit is part of the plan rather than an assumption made here.

## Proposed plan

One plan, [Chat M011](../implementation/chat/011-workspace-chrome-and-page-layout.md),
with four work packages: V1 (header), V2 (sticky band), V3 (menu layer), V4 (page grid
alignment plus the audit of the other shell pages). They are grouped because they are
one pass over the same two files and the same browser gate, and because V1 and V3 both
change what the header and the row menus do with the same primitives. No plan needs an
ADR: this is internal layout and control placement, with no transport, storage,
protocol, licensing or dependency decision.

Scheduled Tasks keeps its roadmap untouched. Its `M002` number is already reserved for
authorized parity work (event triggers, push, per-task plugins), so the filter row is
not renumbered into that slot; the page's root grid belongs to the shell contract Chat
UX owns, and the pill sizing belongs to the page.

## Deliberately not proposed

- **A mobile Playwright project.** The suite runs one chromium project at Desktop
  Chrome (playwright.config.ts:20). The two states this work needs — a phone-width
  drawer and a tall window — are two `page.setViewportSize` calls in the specs, not a
  second project and a doubled suite runtime.
- **Making the whole sidebar chrome sticky.** The nav rows, search, sections and footer
  stay where they are; only the primary band becomes fixed. Sticking the sections would
  hide the very list the owner scrolls to read.
- **A visual-regression snapshot baseline.** It would need a stable fixture provider and
  a per-theme matrix; the measured box assertions in the gate cover the four properties
  that actually regressed.
- **Removing the `Search chats` control, the sidebar nav rows, or the footer.** V2 is
  about one band, not about re-cutting the sidebar.
- **Any Scheduled Tasks API, roadmap or numbering change.**

## Documentation gaps recorded, not fixed

- The 720px rule that hides `.chat-subtitle` silently removes the only branch control.
  No plan, roadmap or closure record mentions that, and it is recorded here as V1
  evidence rather than corrected. (The chat roadmap's status line, which stopped at
  M009, was updated with M011 when this note was written; it is not listed as drift.)

## Limits

- No browser was run for this note. The 49.65px / 50px arithmetic and the ~66px wrapped
  case come from declared CSS values; the plan's acceptance criteria are written as
  measurements to take, not as results already obtained.
- Only the chat header, the sidebar and the Scheduled page were inspected. The other
  four pages in the shared sized-page rule were not measured for the V4 class of defect;
  the plan asks for that audit before claiming the class is closed.
- Whether the action row or the title row sets the header's height at each tested width
  is a question for the gate, not for this note.
