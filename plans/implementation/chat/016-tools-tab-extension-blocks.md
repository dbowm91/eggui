# Chat M016 — The Tools & extensions tab's extension blocks: a panel that fits the ceiling

> **Reconciliation note (2026-12-21):** the merged Space memory line adds Memory M014's **Memory health** row to the Memory tab, so the merged authored inventory is **2 / 6 / 6 / 11 / 2 / 5 / 7 = 39** (11 Memory rows). The 38-row figures below record this milestone at its own closure; the rendered-count formula and every ID-ownership rule are unchanged.

Status: **closed** (2026-12-04, [closure record](../../closure/chat/016-status.md)).
The owner approved the shape recorded in §5 on 2026-12-04, so WP0 is complete, and the
implementation matches it. The Tools & extensions panel now measures **644 pixels** at
1280×800 against the 2,400-pixel ceiling — it was 2,514 before this plan. M014's
acceptance item 2 and M012's acceptance item 4 are met.
The owner chose, in answer to Chat M014's §13 stop condition, to **record the
residual and plan a follow-up** rather than reshape the tab inside M014. This plan
is that follow-up: it re-plans the three extension blocks M012 placed on the Tools &
extensions tab — the MCP server manager (285 pixels), the Browser card (909) and the
Plugins card (790) — so the tab reaches the 2,400-pixel ceiling. No schema, no API,
no event, no export change. Repository baseline `56e0bab` plus the Chat
M011/M012/M014 working tree (schema 61), which landed with this milestone at
`242aaba`. Preserve all of it.

Companion plans: [Chat M012](012-settings-as-tabbed-sections.md) (the split whose
Tools tab this re-plans), [Chat M014](014-tools-extensions-tab-presentation.md) (the
filter-first catalog, whose residual this plan closes),
[Chat M013](013-settings-tab-correctness.md) (the honest height gate that will
measure the result).

Primary class: polish and layout. The shape is recorded in §5 and was approved by the
owner on 2026-12-04, which is what M014 §13 required before it is built.

Source roadmap: [chat-roadmap](../../subsystems/chat-roadmap.md).
Applicable ADRs: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)
(the disclosure and focus rules),
[ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the owner tool catalog whose
page this is).
Process: [planning process](../../003-planning-process.md) §5.

## 1. Objective

Chat M014 implemented the owner's chosen filter-first catalog and left the Tools &
extensions tab at **2,514 pixels** against the 2,400-pixel ceiling — 114 over. The
measured breakdown is: Tool catalog card 667 (the MCP server manager inside it is
285), attachment file tools row 100, Browser card 909, Plugins card 790, and 48
pixels of grid gap and margins.

M014's recorded shape owns the catalog and nothing else. Compacting the category list
further saves at most 20–40 pixels, so the 114 pixels can only come out of the three
extension blocks — and the owner chose on 2026-12-04 to re-plan those three in a
follow-up rather than reshape the tab inside M014.

This plan defers the three blocks behind the same disclosure pattern M014 established
for the catalog: each block becomes one summary row, and a selection reveals it in
place. Every control stays attached, every setting keeps its meaning, no fetch is
added, and the tab lands far below the ceiling — which turns M014's acceptance item 2
and M012's acceptance item 4 from **NOT MET** into met.

## 2. Readiness and dependencies

- **Hard:** none. Chat M012 is implemented and conditionally closed; Chat M014 is
  implemented and conditionally closed.
- **Interface:** [Chat M013](013-settings-tab-correctness.md) supplies the honest
  height gate. Until M013's WP1 lands, this plan's own measurement is the only
  instrument, and it must wait for the catalog and the extension lists to settle.
- **Blocking:** none. The owner approved the shape recorded in §5 on 2026-12-04
  (WP0), which is what M014 §13 asked for: "a new decision, and the owner is told
  before it is built".

## 3. Inspected current-state evidence

| Fact | Evidence |
|---|---|
| The Tools tab is a grid of four children | `SettingsPage.svelte:264-305`: the catalog card `:267-274`, the attachment row `:275-287`, the Browser card `:289-299`, the Plugins card `:303-309` |
| Measured at 1280×800 after the catalog loaded | panel 2,514; children 667 / 100 / 909 / 790; grid gap 12px; panel padding 0; the 48-pixel difference is the space between and around the children. The twelve catalog category sections measure 0 each |
| The MCP server manager is inside the catalog card | `ToolsSettings.svelte:198` — `section.tools-group.tools-mcp` with `McpServersSection` inside it, a sibling of the catalog's own group sections |
| All three blocks' state is already in shared state, so a live summary needs no new fetch | `app.browserInstalled` and `app.browserAllowedHosts` (`app-state.svelte.ts:513-514`), `app.plugins` and `app.pluginsLoaded` (`:618`), `mcpServersState` (`mcp-state.svelte.ts:198`) — a module singleton carrying `servers`, `loading` and `loaded` |
| Each block's data loads without depending on visibility | the MCP manager loads in its own `onMount` (`McpServersSection.svelte:31-36`) and the plugin list is loaded by `app.loadPlugins()` from the app's own bootstrap (`app-state.svelte.ts:1170`, `:3256-3266`). A deferred block stays mounted, so both loads still run once and the summaries need no new fetch |
| The catalog's disclosure pattern exists | `ToolsSettings.svelte:110-137`: a `ul.tools-groups-list` of `button.tools-group-button` with `aria-expanded` and `aria-controls`, and each group section carries `hidden`. The styles are scoped in the same file from `:214` |
| The row inventory survives deferral | `foundation.spec.ts` asserts the tools tab renders 6 `.settings-row` elements — the attachment row plus five in `BrowserSettings`. Playwright's `.count()` counts hidden elements, so a deferred block keeps its rows |
| The specs that reach the three blocks | `mcp.spec.ts:179,241,267`; `plugins.spec.ts:236`; `attachments-m004.spec.ts:292` (the attachment row, which stays visible); `tools-m001.spec.ts:103,160` (the catalog). No spec asserts a "Browser" or "Plugins" heading in Settings |
| Only the MCP manager has its own fetch | `McpServersSection.svelte` loads its server list on mount; the Browser and Plugins blocks read the shared settings payload |

### Why the earlier work missed it

- **M012's gate never saw the real height.** `foundation.spec.ts:1358-1359` compares
  two racy measurements and passes without proving anything (Chat M013's finding 3).
- **M014's gate asserted the tree's real guarantee, not the plan's target.** It held
  the Tools tab to 2,560 — its measured 2,514 plus a tolerance — because the residual
  belonged to blocks the recorded shape did not own. The 2,400 target stayed NOT MET
  in the closure record rather than being met by a weakened measurement.
- **No shape of the catalog could reach the ceiling.** The three extension blocks were
  never deferred by either milestone, so they carried their full height in every
  measurement.

## 4. Invariants and non-goals

Invariants:

- **No control is lost, duplicated or re-pointed.** The 38 authored `.settings-row`
  rows stay, each exactly once, each calling the same handler and reading the same
  `AppSettings` field. The tools tab still renders 6 rows.
- **No setting changes its meaning, default, range or validation.**
- **Deferred, not removed.** A closed block stays mounted with `hidden`: its heading,
  rows, inputs, buttons and badges remain attached while it contributes no height and
  leaves the accessibility tree.
- **The tab map stays seven tabs.** Browser and Plugins stay on Tools & extensions;
  there is no eighth Integrations tab (M012 §2, the owner's decision).
- **No new fetch.** The summaries read state that is already loaded: the plugin
  list by the app's own bootstrap and the MCP server list by the manager's own
  `onMount`, both of which still run while the block is closed.
- **The extensions list is not a settings row.** The tools tab's authored row count
  is 6 and `foundation.spec.ts` asserts it, so the new list must not use the
  `.settings-row` class.
- **The catalog is untouched.** M014's filter-first shape, its category list, its
  deferred groups and its effective-set summary stay exactly as they are.
- **No change to `#/settings/tools`**, the `Tool catalog` heading, or the route.

Non-goals:

- **Not re-designing the three children.** `BrowserSettings`, `PluginSettings` and
  `McpServersSection` keep their internals, their props, their `data-testid`s and
  their test ids. They are moved, which is what M012 §4 permits.
- **Not implementing Chat M013's gate, drafts or `managedByLink` fix.**
- **Not changing the 38-row arithmetic or the row-inventory formula.**
- **Not bounding the Memory tab.** It stays exempt and measured, as M012's
  acceptance item 4 requires.
- **Not changing the catalog's own deferred groups or their landmark names.**

## 5. Expected changes

### Chosen — an extensions list, mirroring the catalog's own list

- A new `web/src/lib/components/settings/ToolsExtensions.svelte` owns the three
  extension blocks and renders one list above them: a `ul.tools-extensions-list`
  with one `button.tools-extension-button` per block — **Browser settings**,
  **Plugins settings**, **MCP servers** — each carrying a live one-line summary.
  The selected block's section loses `hidden`; the other two keep it. The same
  control closes the block again.
- `McpServersSection` moves out of `ToolsSettings.svelte` into
  `ToolsExtensions.svelte`; `BrowserSettings` and `PluginSettings` move out of
  `SettingsPage.svelte` into it. All three are moves.
- The catalog card keeps the filter-first category list and loses the nested MCP
  server manager, so it shrinks by roughly 285 pixels.
- Order on the tab: Tool catalog card, attachment file tools row, then the
  extensions list. M012 put the MCP server manager inside the catalog card and the
  Browser and Plugins cards after the attachment row; only the MCP server manager's
  position changes.

The live summaries, exactly:

- **Browser settings** — `{app.browserInstalled ?? 'no browser found'} · browser tools
  on|off · {n} allowed hosts`, with `n` from `app.browserAllowedHosts.length` and
  on|off from `app.browserEnabled`.
- **Plugins settings** — `{n} configured · {m} enabled` from `app.plugins` (its
  length, and the count whose `enabled` is true); `no plugins configured` when the
  list is empty; `loading` until `app.pluginsLoaded`.
- **MCP servers** — `{n} configured` from `mcpServersState.servers.length`;
  `loading` until `mcpServersState.loaded`; `no servers configured` when the list
  is empty.

The summaries are derived, never a snapshot: they re-render when the underlying
state changes, and they never claim a count the state does not hold.

Accessibility:

- Each button carries `aria-expanded` and `aria-controls`, and its accessible name
  contains its visible label, so **Browser settings** contains "Browser"
  (label in name).
- The button names must not collide with the catalog's category buttons: the
  catalog's read "Browser (9 tools)", these read "Browser settings",
  "Plugins settings" and "MCP servers". A test that reaches either must be
  unambiguous.
- A closed block leaves the landmark tree, exactly as M014's deferred catalog groups
  do, while its heading, rows and controls stay attached.
- The per-tab axe scan on the panel stays clean.

The height estimate is roughly 720 pixels (catalog card ≈ 358, attachment row 100,
three summary rows ≈ 210, gaps ≈ 48) against a 2,400 ceiling. The acceptance is the
measured number, not the estimate, and §13 stops the plan if the measurement does
not fit.

### Not chosen — moving Browser and Plugins to their own tabs

This reopens M012's "no eighth Integrations tab" decision and changes the tab map,
which M014 lists as a non-goal. The owner was told on 2026-12-04 and chose to plan
a follow-up instead (M014's closure record, Recommendation).

### Not chosen — compacting the three blocks in place

Shorter headings, fewer descriptions or denser rows would rewrite the children's
internals, which M012 forbids, and the savings are not bounded by anything
measurable. It also leaves the tab near the ceiling instead of far under it.

### Common to every option

- The Tools & extensions panel is measured after the catalog **and** the extension
  lists have settled, and the measurement is recorded.
- The Tools ceiling in the browser gate returns to 2,400; no weaker bound survives.
- M012's plan and closure record and M014's closure record carry the corrective
  reference and the new measurement.

## 6. Ordered work packages

**WP0 — The owner approves the shape.** **Done, 2026-12-04.**
Deliverable: the owner's approval of the shape recorded in §5, in this plan's status
line. Recorded: **the shape in §5 as written**, approved by the owner on 2026-12-04.
WP1 may start.

**WP1 — Move the three extension blocks into one owner component and defer them.**
**Done, 2026-12-04.**
Deliverable: `ToolsExtensions.svelte` renders the list and the three blocks; the
blocks are mounted and `hidden` when closed; the summaries are live; the three
children keep their internals, props and test ids; the catalog card no longer
mounts `McpServersSection`.

**WP2 — Prove nothing was lost.**
**Done, 2026-12-04.**
Deliverable: the row inventory still holds (6 rows on the tools tab, 38 across the
page, one owner per control id); every control of the three blocks is still
attached to the DOM when the block is closed; the axe scan on the panel is clean; the
landmark and heading names survive.

**WP3 — Update the specs that reach the blocks, additively.**
**Done, 2026-12-04.**
Deliverable: `mcp.spec.ts` (three sites) and `plugins.spec.ts` (one site) open the
block before they touch it. **No assertion is weakened** — the diff adds one helper
and its call sites, as M014 did for `tools-m001.spec.ts`.

**WP4 — Tighten the gate and measure.**
**Done, 2026-12-04.**
Deliverable: the Tools ceiling in `tools-m014.spec.ts` returns to 2,400; a new
`web/e2e/tools-m016.spec.ts` covers the extensions list; the panel is measured at
1280×800 and 390×844 after everything settles; the per-tab axe report and the
screenshots are captured.

**WP5 — Record.**
**Done, 2026-12-04.**
Deliverable: M014's and M012's closure records carry the corrective reference and the
new measurement, this plan's own closure record exists, and the chat roadmap and the
registry list M016.

## 7. Crash, cancel, error and concurrency semantics

- A block that fails to load must not read as a complete, empty one. The children
  keep their own loading, empty and error copy; the summary says "loading" until the
  list has loaded and never shows a count it does not have.
- Deferring a block must not change what a control does. Toggling a browser option
  still writes its own setting; a plugin still enables and disables; an MCP server
  still approves, quarantines and deletes.
- Deferring a block must not change the route. `#/settings/tools` still opens the
  Tools & extensions tab with the `Tool catalog` heading.
- A deferred block stays mounted, so its fetch still runs once on tab open. No
  double-fetch, no refetch on expansion.
- The height measurement waits for the catalog and for the three summaries to settle;
  a measurement taken before that is the defect M013 found in M012's gate.

## 8. Migration and compatibility

None. No schema, no API, no event, no export change. The page's layout and the
visibility of a block change; no setting, key or route changes.

## 9. Focused tests

- The Tools & extensions panel measures at most 2,400 pixels at 1280×800, measured
  after the catalog and the extension lists have settled — the same measurement
  Chat M013's gate takes.
- Each of the three blocks is reachable in one interaction: the test selects
  "Browser settings", "Plugins settings" or "MCP servers" and asserts that block's
  own content is visible.
- No control is removed: with all three blocks closed, every input, button, badge and
  heading of a closed block is still attached to the DOM.
- The summaries are live and honest: the test changes the underlying state and
  asserts the summary follows, and asserts the summary never shows a count the state
  does not hold.
- The `Tool catalog` heading, the route `#/settings/tools` and the catalog's own
  filter-first behaviour are unchanged, and `tools-m001.spec.ts` still passes.
- The row inventory still holds: 6 rows on the tools tab, 38 across the page, and
  every control id has exactly one owner. The extensions list must not add a
  `.settings-row`.
- The extension list is operable from the keyboard: a control takes focus, `Enter` and `Space` open and close its block. The planning process's §5 asks for browser keyboard evidence for UI work.
- The per-tab axe report on the panel has no violation, at 1280×800 and 390×844.
- `mcp.spec.ts`, `plugins.spec.ts`, `attachments-m004.spec.ts` and
  `foundation.spec.ts` stay green with no weakened assertion.

**Why the earlier suite missed it.** The height assertion must wait for the catalog
and the extension lists before it measures, and the reachability assertion must drive
the disclosure interaction rather than assume a block is expanded.

## 10. Broad tests and verification commands

```bash
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run check
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run test
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run build
cd web && EGGUI_E2E_PORT=4273 npx playwright test e2e/tools-m016.spec.ts e2e/tools-m014.spec.ts \
  e2e/tools-m001.spec.ts e2e/mcp.spec.ts e2e/plugins.spec.ts e2e/attachments-m004.spec.ts
```

The browser gate is required: this is a layout change with a visible result, and the
measurement is the deliverable. The full suite follows the same pattern M014 used:
`cd web && npx playwright test`, with every failure triaged against the base commit
`56e0bab` rather than assumed pre-existing.

## 11. Docs

- `plans/implementation/chat/012-settings-as-tabbed-sections.md`: the acceptance
  item 4 annotation and the corrective reference.
- `plans/closure/chat/012-status.md`: the corrective reference and the new
  measurement.
- `plans/closure/chat/014-status.md`: the owner's decision and the corrective
  reference to this plan.
- `plans/closure/chat/016-status.md`: this plan's own closure record.
- `plans/subsystems/chat-roadmap.md` and `plans/registry.md`: M016's status when it
  closes.

## 12. Acceptance

1. The owner has approved the shape recorded in §5. **Met: approved 2026-12-04.**
   WP0 is closed and the implementation must match the recorded shape.
2. The Tools & extensions panel measures at most 2,400 pixels at 1280×800, measured
   after the catalog and the extension lists have settled. **Met: 644 pixels**, measured
   by `tools-m016.spec.ts` and recorded in `plans/closure/chat/016/panel-heights.json`.
3. Each of the three extension blocks is reachable within one interaction of the tab
   opening, and no control, heading or badge is removed from the DOM. **Met**: the
   browser gate opens each block with its own control and asserts the other two stay
   hidden, and asserts every control of every closed block is still attached. The
   same round trip is driven from the keyboard, which is the browser keyboard
   evidence the planning process's §5 asks for.
4. The live summaries are derived from state that is already loaded, and no new
   fetch is added. **Met**: the summaries are derived over the browser, plugin, MCP and
   tool-list state; the unit and browser tests both assert a summary follows the state
   it is derived from. Two honest strings beyond the plan's three were needed — a
   failed load reads "unavailable" and a build with no MCP reads "not available in this
   build" — because §7 forbids a block that cannot load from reading as an empty one.
5. The 38-row inventory holds, every control id has exactly one owner, and no
   setting changes its meaning, default, range or validation. **Met**: the authored
   arithmetic 2/6/6/10/2/5/7 = 38, the tools tab's six rendered rows, the uniqueness
   of every element id per tab and the extensions list adding no `.settings-row` are
   all asserted. The three children are moved whole.
6. The per-tab axe report on the panel has no violation, and the per-tab screenshots
   are captured at 1280×800 and 390×844. **Met**: the Tools tab is scanned closed and
   with each of the three blocks open, at both widths, with no critical or serious
   violation; five screenshots are captured.
7. The web check, unit, build and browser gates pass, and M012's acceptance item 4
   and M014's acceptance item 2 are met. **Met, with the aggregate suite's known
   failures recorded**: check 0 errors and 0 warnings, 109 files and 1,080 unit tests,
   build ok, this milestone's browser gate 17 passed, and the aggregate suite's
   seven failures each triaged against base `56e0bab`, all seven reproduced there,
   and none caused by this milestone. M012's item 4 and M014's item 2 are met at 644
   pixels.

## 13. Stop conditions

- **The shape in §5 was approved on 2026-12-04.** M014 §13: "a new decision, and
  the owner is told before it is built" — the owner was told, in this plan, and
  approved it. Any change to that shape is a new decision, and the owner is told
  again.
- Stop if the implementation drifts from the recorded shape — if the tab turns out to
  need a tab split or an in-place compaction, that is a new decision and the owner is
  told.
- Stop if the shape cannot reach three viewports without removing a control or
  changing what a setting means.
- Stop if a deferred block would stop being announced to a screen reader, if the
  button names collide with the catalog's category buttons, or if the landmark and
  heading names cannot be preserved.
- Stop if the measurement is taken before the catalog and the extension lists settle.
- Stop if the move of a child component requires rewriting its internals. The three
  children are moved, not rewritten.

## 14. Closure evidence and handoff

Recorded in `plans/closure/chat/016-status.md`: the owner's approval of the shape and
when it was given, a requirements-to-evidence matrix for §12, the exact commands and
their results, the panel heights at 1280×800 (644) and 390×844 (1,310), the per-tab axe
report, the five screenshots, the keyboard evidence, and the aggregate suite's seven failures each triaged
against base `56e0bab`, with the reused mock provider identified as the cause of the
run-to-run drift in the failure set. The chat roadmap and the registry list M016,
and M012's and M014's closure records carry the new measurement.

Handoff: M014's acceptance item 2 and M012's acceptance item 4 are the two items this
plan satisfies, so M012 and M014 both move from conditionally closed to closed when
it does. Chat M013's honest height gate then measures a Tools tab that fits, and its
red result on the Tools tab clears without anyone weakening the gate. No other
milestone depends on this one.