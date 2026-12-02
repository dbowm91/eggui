# Chat M015 — Sidebar row menus: keyboard focus, portal parity, and honest evidence

Status: **ready** (2026-12-03), planning only; nothing here is implemented. No schema,
no API, no event, no export change. Repository baseline `56e0bab` plus the uncommitted
Chat M011 working tree (schema 61). Preserve all of it.

Companion plan: [Chat M011](011-workspace-chrome-and-page-layout.md) (the milestone
whose row menu this corrects).
Companion research: [2026-12-01 chrome and layout defects](../../research/2026-12-01-web-chrome-and-page-layout-defects.md).
Origin: the 2026-12-02 implementation review of the seven-milestone audit line (owner
session), findings 6, 7, 8, 14 and 16.

Primary class: accessibility and correctness, plus closure-evidence truth.

Source roadmap: [chat-roadmap](../../subsystems/chat-roadmap.md).
Applicable ADRs: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)
(the accessible primitives and focus rules).
Process: [planning process](../../003-planning-process.md) §5.

## 1. Objective

M011 portalled the chat row's menu out of the scrolling sidebar so a menu on the last
row is not clipped. Four things are still wrong around it:

1. **Opening the row menu steals focus.** The menu's `$effect` focuses the new-project
   name input on every open, including a mouse click, and the input stops keyboard
   events from propagating, so a keyboard user cannot reach the items above it.
2. **Escape closes the menu without restoring focus.** The window-level handler
   clears the open-menu state directly, bypassing the trigger's own restore, and
   nothing asserts where focus went.
3. **The project row and the bot row menus are still clipped.** They are the same
   component pattern M011 fixed for the chat row, left unfixed because M011's plan
   named only the chat row.
4. **The evidence is softer than the plan.** The menu-position assertion was widened
   until it could not fail, and the after-state header screenshots the closure record
   claims are not on disk.

## 2. Readiness and dependencies

- **Hard:** none. Chat M011 is implemented and conditionally closed.
- **Interface:** the portalled chat-row menu pattern
  (`web/src/lib/components/layout/SidebarContent.svelte:200-259`) is the reference
  the project and bot rows adopt.
- **Operational:** the tree is committed. `plans/003-planning-process.md` §5 wants
  implementation commits in a closure record, so this milestone's implementer commits
  the tree and cites that commit in the record.

## 3. Inspected current-state evidence

- `web/src/lib/components/layout/SidebarContent.svelte:96-105`: an `$effect` waits a
  tick and a frame, then focuses `newProjectNameEl` whenever `conversationMenuId` is
  set. It does not know how the menu was opened.
- The trigger captures its element on click
  (`:59` and the chat row's trigger at `:190-191`), so the information needed to
  distinguish a keyboard open from a pointer open exists at the trigger.
- `:243`: the new-project input's `onkeydown` calls `event.stopPropagation()`, so
  a key pressed in the field never reaches the menu's own key handling.
- `:87-94` and `:154`: a window-level capture handler clears
  `conversationMenuId` on Escape. It does not restore focus to the trigger, and no
  test asserts `document.activeElement` after a close.
- The chat row's menu is portalled: `DropdownMenu.Content` at `:200-259`. The
  project row's menu is not: `DropdownMenu.ContentStatic` at `:310-334`, inside the
  `overflow-y: auto` sidebar body. The bot row's menu is the same:
  `web/src/lib/components/bots/BotSidebarRow.svelte:167`.
- The profile menu (`SidebarContent.svelte:577-605`) is a third
  `ContentStatic`, but it lives in the sidebar's fixed footer, outside the scrolling
  body, so it is not a clipping case.
- `web/e2e/sidebar.spec.ts:74-77`: `expectMenuEscaped` asserts
  `menuBottom > footerBox.y || menuBottom <= triggerBox.y + 2` — the menu's bottom may
  be below the footer's top edge **or** above the trigger's top edge. Either geometry
  passes, so the clause it replaced cannot fail.
- M011's acceptance item 5 (`plans/implementation/chat/011-workspace-chrome-and-page-layout.md:352-354`)
  requires the last row's menu to be fully inside the viewport, "its bottom edge is
  below the footer's top edge", keyboard-traversable, to close on Escape, and to
  create a project that moves the chat and closes the menu.
- `plans/closure/chat/011-status.md:126` says the screenshots directory "holds the
  after state at 1024×768 and 1280×800 for the header". The directory holds
  `before-header-1024x768.png` and `before-header-1280x800.png` and no after-state
  header capture, so the 44px-versus-61.39px header measurement has no visual
  artifact behind it. The after-state captures that do exist are the sidebar, the
  last row's menu and the Scheduled page.

### Why the original tests missed each defect

- **Focus.** No test opened the menu and asserted where focus was. The one menu test
  that touches the project form asserts the project is created, not that focus was
  where the owner left it.
- **Escape.** No test asserts `document.activeElement` after the menu closes, so a
  close that drops focus to `body` passes.
- **Clipping.** M011's plan and its test named the chat row's menu; the project and
  bot rows were never in scope, so nothing looked for them.
- **The softened assertion.** The helper was widened to accept the implemented
  geometry, so the plan's clause was replaced by the behaviour rather than the
  behaviour being brought to the plan.
- **The screenshots.** The record described a set that was only half captured.

## 4. Invariants and non-goals

**Invariants.** Opening a menu does not move the owner's focus unless the owner
opened it from the keyboard. Closing a menu returns focus to the element that opened
it. Every sidebar row menu is fully inside the viewport and does not overlap the
sidebar footer. The chat row's menu keeps the behaviour it has now. No menu item
changes what it does.

**Non-goals.** Changing which items a menu contains, their order or their labels.
Changing the sidebar's layout, the fixed band, the drawer or the header. Changing
the profile menu's placement. Adding a menu where there is none. Weakening an
assertion to accommodate an implementation; where the plan and the tree disagree,
one of them changes and the record says which.

## 5. Expected changes

### Focus

- `web/src/lib/components/layout/SidebarContent.svelte`: the trigger records how the
  menu was opened (pointer or keyboard). The focus `$effect` moves the focus into
  the new-project field only for a keyboard open, and only when the field is the
  first thing a keyboard user should reach.
- The field's `onkeydown` no longer swallows every key. It stops propagation only
  for the keys the field needs to keep to itself, so the menu's Arrow, Home, End and
  Escape handling still applies.
- The Escape path restores focus to the trigger that opened the menu, in both the
  desktop sidebar and the drawer.

### Portal parity

- The **project row** menu (`:310-334`) and the **bot row** menu
  (`web/src/lib/components/bots/BotSidebarRow.svelte:167`) move from
  `DropdownMenu.ContentStatic` to the portalled pattern the chat row uses, so all
  three behave the same way in the scrollport.
- The profile menu stays where it is: it is outside the scrolling body and is not a
  clipping case.

### Assertions and evidence

- `web/e2e/sidebar.spec.ts`: `expectMenuEscaped` asserts a definite property — the
  menu is fully inside the viewport and does not overlap the footer — instead of
  accepting either geometry. The helper keeps its "not inside the sidebar scrollport"
  check.
- A test asserts the focus contract: a pointer open leaves focus on the trigger, a
  keyboard open moves focus into the menu, and Escape returns focus to the trigger.
- The after-state header captures are taken at 1024×768 and 1280×800 and stored in
  `plans/closure/chat/011/screenshots/` beside the before-state captures.

### Plan and records

- `plans/implementation/chat/011-workspace-chrome-and-page-layout.md`: acceptance
  item 5's wording is amended to the property the implementation now guarantees —
  fully inside the viewport and not overlapping the footer — with the reason
  recorded: a menu for the last row flips upward rather than covering the footer.
  The amendment says plainly that the original clause is not what ships.
- `plans/closure/chat/011-status.md`: the screenshot inventory is corrected to the
  files that exist, the menu-geometry note points at this plan, and the focus
  contract is recorded.

## 6. Ordered work packages

**WP1 — Focus follows the way the menu was opened.**
Deliverable: a pointer open leaves focus on the trigger; a keyboard open moves focus
into the menu; the field no longer swallows the menu's keys.

**WP2 — Escape restores focus.**
Deliverable: after Escape, the trigger is the active element, in the desktop sidebar
and in the drawer.

**WP3 — The project and bot row menus are portalled.**
Deliverable: a menu on the last project row and on the last bot row is fully inside
the viewport and does not overlap the footer, with the same geometry contract as the
chat row's menu.

**WP4 — The position assertion is definite again.**
Deliverable: `expectMenuEscaped` fails if the menu overlaps the footer or leaves the
viewport, and it cannot pass on either geometry alone.

**WP5 — The evidence is what the record says.**
Deliverable: the after-state header captures exist, and M011's plan and closure
record describe the shipped menu geometry and the focus contract.

Each package is independently verifiable; WP1 and WP2 touch the same component and
land together, WP3 is independent of them, and WP4 and WP5 are evidence work.

## 7. Crash, cancel, error and concurrency semantics

- A menu that closes because its item was chosen, because the window lost focus, or
  because the owner clicked away restores focus the same way Escape does.
- A menu that closes because its row was deleted must not restore focus to a removed
  element; focus moves to the sidebar's next logical target instead.
- Portalling changes the menu's DOM parent, so the existing checks that a menu is not
  inside the sidebar scrollport (`web/e2e/sidebar.spec.ts:79-84`) must keep passing
  for all three row kinds.
- The drawer scope has its own layout; the portal target and the flip logic must be
  correct in both scopes.

## 8. Migration and compatibility

None. No schema, no API, no event, no export change. Only focus behaviour, menu
placement and assertions change.

## 9. Focused tests

- A pointer open of the chat row's menu leaves the trigger focused; a keyboard open
  moves focus into the menu's first focusable element.
- The new-project field's own key handling no longer prevents the menu's Arrow and
  Escape handling.
- Escape closes the menu and the trigger is the active element afterwards, in the
  desktop sidebar and in the drawer.
- The project row's menu and the bot row's menu are fully inside the viewport and do
  not overlap the footer, and are not inside the sidebar scrollport.
- The position helper fails when the menu overlaps the footer or leaves the viewport.
- The existing sidebar specs stay green:
  `the primary band stays visible and the last row menu escapes the scrollport`
  (`web/e2e/sidebar.spec.ts:352`),
  `the row menu creates a project, moves the chat, and closes` (`:418`),
  `row pin toggles without navigating and the menu item still works` (`:325`),
  `chrome and scheduled surfaces pass axe checks` (`:445`), and the drawer's
  row-actions spec (`:474`).

**Why the earlier suite missed these.** The new tests must assert an **element** —
the active element, the menu's box — rather than a geometry that either branch can
satisfy.

## 10. Broad tests and verification commands

```bash
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run check
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run test
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run build
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run test:e2e
```

The browser gate is required: this is a focus and placement change, and the
screenshots are part of the evidence.

## 11. Docs

- `plans/implementation/chat/011-workspace-chrome-and-page-layout.md`: the
  acceptance item 5 amendment.
- `plans/closure/chat/011-status.md`: the corrected screenshot inventory and the
  focus contract.
- `plans/closure/chat/015-status.md`: this plan's own closure record.
- `plans/subsystems/chat-roadmap.md` and `plans/registry.md`: M015's status when
  it closes.

## 12. Acceptance

1. Opening a row menu with a pointer does not move the focus; opening it from the
   keyboard does.
2. Escape closes the menu and returns the focus to the trigger, in the desktop
   sidebar and in the drawer.
3. The chat row's, the project row's and the bot row's menus are all fully inside
   the viewport, do not overlap the sidebar footer and are not inside the scrollport.
4. The position assertion is definite: a menu that overlaps the footer or leaves
   the viewport fails the test.
5. The after-state header captures exist at 1024×768 and 1280×800.
6. M011's plan states the shipped menu geometry and its reason, and M011's closure
   record lists the screenshot files that exist.
7. The web check, unit, build and browser gates pass, and the axe scan on the
   sidebar stays clean.

## 13. Stop conditions

- Stop if restoring focus on Escape would move focus into a removed element. The
  fallback target must be defined before the change.
- Stop if portalling the project or bot menu would change a menu item's behaviour or
  its order.
- Stop if the position assertion cannot be made definite without changing the
  shipped geometry. Then the plan's wording is amended again, in writing, and the
  owner is told.
- Stop if the focus contract conflicts with the accessible-primitives ADR. The ADR
  wins.

## 14. Closure evidence and handoff

Record the implementation commits, a requirements-to-evidence matrix for §12, the
exact commands and their results, the focus evidence, the after-state screenshots and
the axe report in `plans/closure/chat/015-status.md`, and correct
`plans/closure/chat/011-status.md`'s inventory and menu note. Update the chat
roadmap and the registry.

Handoff: none. This plan does not change what any menu item does, and it does not
touch the header, the band, the drawer or the profile menu.
