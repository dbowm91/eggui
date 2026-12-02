# Chat M014 — The Tools & extensions tab: a presentation that fits the panel ceiling

Status: **closed** (2026-12-04, [closure record](../../closure/chat/014-status.md)).
The owner chose the **filter-first presentation** (option C) on 2026-12-03, and that
choice is recorded in §5; it is implemented and committed at `242aaba`. At this
milestone's close the Tools & extensions tab measured 2,514 pixels against the 2,400
ceiling, and the residual was closed by the corrective
[Chat M016](016-tools-tab-extension-blocks.md), which deferred the Browser, Plugins and
MCP blocks behind one list: the tab now measures **644 pixels**. No schema, no API, no
event, no export change. Repository baseline `56e0bab` plus the Chat M011/M012
working tree (schema 61), which landed with this milestone at `242aaba`. Preserve all
of it.

Companion plans: [Chat M012](012-settings-as-tabbed-sections.md) (the split whose
Tools tab this re-plans), [Chat M013](013-settings-tab-correctness.md) (the height gate
that measures the result).
Companion research: [2026-12-01 settings page audit](../../research/2026-12-01-settings-page-audit.md).
Origin: the 2026-12-02 implementation review of the seven-milestone audit line (owner
session), which carried forward M012's own recommendation.

Primary class: polish and layout. The product decision about what the owner sees
by default was taken on 2026-12-03 and is recorded in §5.

Source roadmap: [chat-roadmap](../../subsystems/chat-roadmap.md).
Applicable ADRs: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)
(the tab strip, the disclosure and focus rules),
[ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog whose page this is).
Process: [planning process](../../003-planning-process.md) §5.

## 1. Objective

M012's closure record is honest about its one unmet acceptance item: the Tools &
extensions tab is **9,396 pixels tall — 11.7 viewports** — against a ceiling of three
(2,400 pixels at 1280×800). The tab renders the whole catalog inline: twelve
category groups, each listing every tool with its description, toggle and surface
chips, plus the MCP servers section, which is not a category group.

M012's own §12 stop condition says a tab that cannot fit means the mapping is wrong
and the grouping must be re-planned rather than a control shrunk or hidden. The
closure record names three candidate shapes and stops, because each of them changes a
control the plan required to be visible and the choice is the owner's:

1. **A collapsed catalog** — the catalog starts collapsed behind one control.
2. **A per-category disclosure** — each category group gets its own disclosure
   control and a count.
3. **A filter-first presentation** — the filter becomes the primary way to reach a
   tool.

The owner chose on 2026-12-03: **option C, a filter-first presentation** (§5). The
three shapes stay recorded here, because the choice was the owner's and the reasons
for the two that were not picked are part of the record. This plan carries out the
chosen shape, keeps every tool reachable, and makes the height gate in Chat M013
green by measurement rather than by weakening.

## 2. Readiness and dependencies

- **Hard:** none. Chat M012 is implemented and conditionally closed.
- **Interface:** [Chat M013](013-settings-tab-correctness.md) supplies the honest
  height gate. Until M013's WP1 lands, this plan's own measurement is the only
  instrument, and it must wait for the catalog the same way.
- **Blocking:** none. The owner's choice of shape was recorded on 2026-12-03: option
  C, a filter-first presentation (§5). WP0 is done, and no other dependency blocks
  this plan.

## 3. Inspected current-state evidence

- `plans/closure/chat/012-status.md` records acceptance 4 as **NOT MET**: the Tools &
  extensions panel measures 9,396 pixels, against 2,400 for every other tab, and the
  record explains that the tab renders the whole catalog inline.
- The same record's recommendation: a follow-up plan should decide between a
  collapsed catalog, a per-category disclosure or a filter-first presentation, and
  "each of those changes a control the plan requires visible, which is why this
  record does not make the choice."
- `web/src/lib/components/settings/ToolsSettings.svelte` renders the catalog as
  category groups (`:84-88`: an `<h3>` per group and a `<ul>` of
  `.tools-row` items), with each row showing the tool's name, id, description,
  capability badge and surface badges, and a toggle.
- The panel already has a filter: `query` (`:21`) drives
  `groups = $derived(groupTools(filterTools(store.tools, query)))` (`:23`), bound
  to a "Search tools" input (`:41-49`). With an empty query every group renders in
  full, which is the 9,396-pixel state.
- The filter helper is already exercised by the unit suite
  (`web/src/lib/tools-settings.test.ts:77-82`).
- M012's closure record notes the accessibility consequence of the current layout:
  each category group carries `aria-label="<group> tools"` so that the Browser and
  Plugins regions do not share a landmark name.
- `tools-m001.spec.ts` asserts the `Tool catalog` heading on
  `#/settings/tools`; that heading must survive whatever is chosen.

### Why the earlier work missed it

M012's height gate measured the panel before the catalog arrived
(Chat M013's finding 3), so the gate never saw the 9,396 pixels. The record's own
measurement was correct and was taken by hand, after the fact.

## 4. Invariants and non-goals

**Invariants.** No tool, toggle, description, badge, group heading or link is
removed. Every tool stays reachable within one interaction of the tab opening. The
`Tool catalog` heading and its route stay. The effective-set summary, the reset
action and the "changes apply to the next run" note stay. Each category group keeps
its landmark name, so the axe scan stays clean. The panel fits three viewports at
1280×800, measured after the catalog has loaded. A hidden-by-default control is
stated in the documentation and in the visible copy, so the owner is never misled
about what the page shows.

**Non-goals.** Removing a control to make the page fit. Changing what any tool does,
its default, its surface set or its budget class. Changing the catalog itself, the
`/api/v1/tools` route or the per-tool settings keys. Changing the other six tabs.
Changing the tab strip, the route mapping or the failed-write announcement.

## 5. Expected changes

The owner's choice was recorded on 2026-12-03: **option C, a filter-first
presentation**. Options A and B are kept below as the record of what was considered
and not chosen; they are not to be implemented. All three shapes satisfy §4; they
differ in what the owner sees when the tab opens.

### Chosen — Option C: a filter-first presentation

The existing "Search tools" filter becomes the primary interaction. The catalog is
shown for the current filter and by category selection, and the panel opens with the
categories available as a short list rather than with every row expanded. The
filter's behaviour, the empty state and the count of matching tools stay.

In concrete terms, for the chosen shape:

- On open, with an empty query and no group selected, the panel shows the
  `Tool catalog` heading, the effective-set summary and the reset action, the
  filter, and the twelve category groups as a compact list — one row per group,
  with its name and its tool count — rather than every tool row expanded. That
  expanded state is the 9,396-pixel state this plan exists to end.
- Selecting a group reveals that group's rows with their toggles, descriptions,
  capability badges and surface badges, unchanged.
- The category list is a real list of controls, keyboard operable, and each group
  keeps the landmark name the axe scan already relies on.
- The filter searches the whole catalog, exactly as it does today. A typed query
  matches on a tool's id, name, description or category label, and the groups with
  no surviving row are dropped; the count beside each group states how many tools
  it holds. A query therefore narrows the catalog while a group selection chooses
  one group — two ways in, not one. The existing `filterTools` and `groupTools`
  helpers (`web/src/lib/tools-settings.test.ts:77-82`) are the filter and the
  grouping, unchanged.
- Every tool is one interaction away — select its group, or type a query that
  matches it — so §4's reachability invariant holds without any control being
  removed.

### Not chosen — Option A: a collapsed catalog

One control above the catalog; the catalog is behind it. The panel opens at roughly
the height of the summary and the control. The control's label states how many tools
are hidden and that the catalog can be opened. The catalog's own group headings,
descriptions, badges and toggles are unchanged when it is opened. Not chosen: it
adds a second way in and leaves the filter secondary.

### Not chosen — Option B: a per-category disclosure

Each category group becomes a disclosure with its own expanded or collapsed state and
a count ("Browser tools (9)"). The panel opens at the height of the group headers.
The disclosure is a real button or disclosure widget with a focusable trigger, so it
is keyboard operable and announces its state. Not chosen: twelve disclosure
triggers would compete with the filter, which is already there and already works.

### Common to every option

- The Tools & extensions panel is measured after the catalog loads, and the
  measurement is recorded.
- M012's plan document gains an annotated acceptance item 4 that states the chosen
  shape, so the plan and the tree agree.
- `plans/closure/chat/012-status.md` gains the corrective reference to this plan,
  and this plan's own closure record carries the measurement.

## 6. Ordered work packages

**WP0 — The owner selects the shape.** **Done, 2026-12-03.**
Deliverable: a recorded decision in this plan's status line, naming option A, B or C.
Recorded: **option C, a filter-first presentation** (§5). WP0 is complete, so WP1
may start.

**WP1 — Implement the chosen shape.**
Deliverable: the panel renders the chosen shape, every tool stays reachable, the
landmark names survive, and the axe scan on the panel is clean.

**WP2 — Re-plan the acceptance wording.**
Deliverable: M012's acceptance item 4 states the chosen shape and the ceiling it
reaches; no sentence in M012's plan claims a control is visible when the chosen
shape defers it.

**WP3 — Measure and record.**
Deliverable: the panel height at 1280×800 after the catalog loads, the same
measurement Chat M013's gate takes, plus the per-tab screenshots and the axe report.

## 7. Crash, cancel, error and concurrency semantics

- A catalog that fails to load must not read as a short, complete panel. The loading,
  empty and error states keep their own copy, and the height measurement waits for a
  settled state.
- A deferred control must not change what a toggle does. Toggling a tool still
  writes its own per-tool setting, and the effective-set summary still updates.
- A deferred control must not change the route. `#/settings/tools` still opens the
  Tools & extensions tab with the `Tool catalog` heading.

## 8. Migration and compatibility

None. No schema, no API, no event, no export change. The page's layout and the
visibility of a control change; no setting, key or route changes.

## 9. Focused tests

- The panel height at 1280×800, measured after the catalog loads, is at most 2,400
  pixels for every tab including Tools & extensions.
- Every tool in the catalog is reachable: the test selects a group and asserts a
  tool's row and its toggle, and separately types a query that matches a tool in
  one group and asserts that row is shown while the groups with no match are gone.
  Both paths are one interaction from the tab opening.
- No tool, toggle, group heading or badge disappears from the DOM as a result of the
  change; a deferred control is deferred, not removed.
- The `Tool catalog` heading is present on `#/settings/tools`, and
  `tools-m001.spec.ts` still passes.
- The per-category landmark names survive, and the per-tab axe report on the panel
  has no violation.
- The row inventory and the failed-write announcement specs stay green
  (Chat M012's foundation specs).

**Why the earlier suite missed it.** The new height assertion must wait for the
catalog before it measures, and the reachability assertion must drive the filter-first
interaction — a category selection or a typed query — rather than assume the catalog
is expanded.

## 10. Broad tests and verification commands

```bash
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run check
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run test
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run build
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run test:e2e
```

The browser gate is required: this is a layout change with a visible result, and the
measurement is the deliverable.

## 11. Docs

- `plans/implementation/chat/012-settings-as-tabbed-sections.md`: the annotated
  acceptance item 4 from WP2.
- `plans/closure/chat/012-status.md`: the corrective reference and the measurement.
- `plans/closure/chat/014-status.md`: this plan's own closure record.
- `plans/subsystems/chat-roadmap.md` and `plans/registry.md`: M014's status when
  it closes.

## 12. Acceptance

1. The owner has recorded a choice of shape in this plan's status line. **Met:
   option C, a filter-first presentation, recorded 2026-12-03.** The implementation
   matches the recorded shape and no other.
2. The Tools & extensions panel measures at most 2,400 pixels at 1280×800, measured
   after the catalog has loaded. **NOT MET**: 2,514 pixels. The shape worked — the tab
   went from 9,396 to 2,514 — and the residual 114 pixels belong to the Browser card,
   the Plugins card and the MCP server manager, which this plan does not own. The §13
   stop condition fired; see the closure record.
3. Every tool in the catalog is reachable within one interaction of the tab opening,
   and no tool, toggle or badge is removed from the DOM.
4. The `Tool catalog` heading, the route `#/settings/tools`, the effective-set
   summary, the reset action and the per-category landmark names are intact.
5. The per-tab axe report on the panel has no violation, and the per-tab screenshots
   are captured at 1280×800 and 390×844.
6. M012's plan and closure record state the chosen shape and the measurement.
7. The web check, unit, build and browser gates pass, with Chat M013's height gate
   measuring the panel.

## 13. Stop conditions

- **Stop before implementation if the implementation drifts from the recorded
  shape.** The owner chose option C on 2026-12-03; if the panel turns out to need a
  collapsed catalog or a per-category disclosure, that is a new decision, and the
  owner is told before it is built.
- Stop if the chosen shape cannot reach three viewports without removing a control.
  The re-plan is then a different re-plan, and the owner is told.
- Stop if a deferred control would stop being announced to a screen reader, or if the
  per-category landmark names cannot be preserved.
- Stop if the measurement is taken before the catalog loads. That is the defect this
  plan exists to end.

## 14. Closure evidence and handoff

Record the implementation commits, the owner's chosen shape and when it was given, a
requirements-to-evidence matrix for §12, the exact commands and their results, the
panel heights at 1280×800 and 390×844, the per-tab axe report and the screenshots, in
`plans/closure/chat/014-status.md`. Update the chat roadmap and the registry, and
annotate M012's plan and closure record.

Handoff: M012 stays conditionally closed until this plan closes, because its
acceptance item 4 is the one this plan satisfies. No other milestone depends on this
one.
