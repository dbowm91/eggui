# Chat M012 — Settings as tabbed sections

> **Reconciliation note (2026-12-21):** the merged Space memory line adds Memory M014's **Memory health** row to the Memory tab, so the merged authored inventory is **2 / 6 / 6 / 11 / 2 / 5 / 7 = 39** (11 Memory rows). The 38-row figures below record this milestone at its own closure; the rendered-count formula and every ID-ownership rule are unchanged.

Status: **closed** (2026-12-02, [closure record](../../closure/chat/012-status.md)).
Implemented on `feat/reconcile-agent-web-memory-20261122` and committed at `242aaba`
(base `56e0bab`). No schema, no API, no
event, no export change. Repository baseline `3d5a87b`, schema 60. The 2026-12-02
implementation review of this milestone found four defects, one of them in the
local-operations doc; [Chat M013](013-settings-tab-correctness.md) plans the
corrective work and is **ready**, unstarted. [Chat M014](014-tools-extensions-tab-presentation.md)
re-planned the Tools & extensions tab, and its owner-approved shape — option C, a
filter-first presentation, chosen 2026-12-03 — took the tab from 9,396 to 2,514
pixels. The corrective [Chat M016](016-tools-tab-extension-blocks.md) closed the
114-pixel residual by deferring the Browser, Plugins and MCP blocks behind one list.
The Tools & extensions tab now measures **644 pixels** against the **2,400-pixel**
ceiling, so acceptance item 4 is **MET**.
Companion research: [2026-12-01 settings page audit](../../research/2026-12-01-settings-page-audit.md)
(S1–S8, and the seven-tab proposal this plan implements).

Repository baseline: `3d5a87b` on `feat/reconcile-agent-web-memory-20261122`, schema 60.
The page is 1,401 lines and its content is described in §3; preserve every control, its
handler and its stored field exactly.

Source roadmap: [Chat Experience Roadmap](../../subsystems/chat-roadmap.md).
Applicable decisions:
[ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)
(the accessible primitives the tablist must use),
[ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) (the local
compiled SPA and its hash router),
[ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the tool catalog surface that
`#/settings/tools` must keep serving).
Process: [planning process](../../003-planning-process.md) §2.

Primary class: polish, accessibility, maintainability.

## 1. Objective

The Settings page keeps its URL and its components, and stops being one long document.
It becomes seven routed tabs, one per owning subsystem, with exactly one panel rendered at
a time:

| Tab | Content | URL |
|---|---|---|
| **General** | Appearance, Keyboard shortcuts, About | `#/settings` |
| **Search & research** | web search on/off and the tier cap; standard and thorough deadlines, resolver domains, degraded fallback, unlisted fetch and Eggsearch health; research depth and the deep deadline; the search subagent | `#/settings/search` |
| **Tools & extensions** | Tool catalog, MCP servers, Plugins, Browser, attachment file tools | `#/settings/tools` |
| **Memory** | `MemoryManager` in full | `#/settings/memory` |
| **Bots** | `BotsSettings` | `#/settings/bots` |
| **Coding** | runtime, workspace limits, delegation model, network and proxy | `#/settings/coding` |
| **Data & schedule** | attachment capability table, Storage, Local data (export, import, search index), Scheduled tasks | `#/settings/data` |

Four questions the audit left open are settled here by the owner's direction to implement
the proposal:

1. **Browser and Plugins** live in **Tools & extensions**; no eighth "Integrations" tab.
2. **Read-only status stays inline** in the tab that owns its subsystem — Eggsearch health
   in Search & research, extraction status and memory index in Memory, storage bytes and
   connection status in Data & schedule. There is no Status tab.
3. **`#/settings` shows General**, always. No last-tab memory, so every link is
   deterministic.
4. **At 390px the tab strip scrolls horizontally** and keeps `role="tablist"` semantics;
   it does not become a `<select>`.

The page also stops being the place where two different things are called "Tools": the
search behaviour controls and the tool catalog are separated, and the documentation
phrases "Settings > Tools" and "Settings > Coding" finally mean what they say.

## 2. Readiness and dependencies

- **HARD:** none. No ADR, no schema, no migration, no dependency change.
- **INTERFACE:** the route type `{ name: 'settings'; section: string | null }`
  (routes.ts:5) and its parse at `:65-70`, serialized at `:93`; `GET/PATCH
  /api/v1/settings` (`api.ts:1095`, `:1181`) and `applyAppSettings`
  (`app-state.svelte.ts:1186`); every existing `app.set…` handler the page calls;
  `router.navigate`; the child components' own props (`ToolsSettings`, `MemoryManager`,
  `BotsSettings`, `BrowserSettings`, `PluginSettings`, `McpServersSection` — all
  prop-free today).
- **SOFT:** none. The tab shell (WP1) must land before the moves, but WPs 2–4 are
  independent of each other.
- **OPERATIONAL:** Chromium Playwright, and the 14 specs that navigate to `#/settings`
  (§9). `foundation.spec.ts:1232` holds the only accessibility helper, and
  `foundation.spec.ts:1387-1399` writes the settings screenshots for a **closed**
  milestone (see §8).

## 3. Inspected current-state evidence

| Fact | Evidence |
|---|---|
| The page is one component | `SettingsPage.svelte`: 1,401 lines — script 1–254, markup 256–1236, scoped style 1238–1401 |
| 13 `<section class="card settings-section">` blocks | 12 unconditional; the Tool catalog is `{#if section === 'tools'}` at `:274-283` |
| 21 `.settings-row` rows here, **38** on the rendered page, 29 inputs, 5 selects, 1 button | counted in the markup region with `class="settings-row"` matched exactly; `MemoryManager` adds 10, `BrowserSettings` 5 and `BotsSettings` 2. A looser match also counts each row's `settings-row-label` child and doubles every figure — the error this plan was corrected for |
| Only one "section" route exists, and it lengthens the page | `routes.ts:65-70`; `SettingsPage.svelte:274-283` mounts the catalog **in addition** to everything else |
| The nav is one link | `settings-links` at `:264-270`, styled at `:1239-1249`; on the tools variant it reads "All settings" |
| Two heavy surfaces are mounted indirectly | `<MemoryManager />` is a bare child at `:1151` (its own card is at `MemoryManager.svelte:132`); `McpServersSection` is nested at `ToolsSettings.svelte:135` |
| Section spans today | Tools 298–604 (307 lines, 7 rows); Coding 644–1031 (388 lines, 5 rows); Local data 1160–1211 (3); Scheduled 1066–1144 (2); Appearance 286–295 (1); Attachments 606–643 (1); Storage 1042–1064 (1); About 1223–1233 (1) |
| The writes are per control | `app.set…` calls throughout `:311-1182`; no page-level save, no dirty state, one button |
| Settings objects arrive once | `api.ts:1095` `GET /api/v1/settings`; `app-state.svelte.ts:1186` `applyAppSettings`; no per-tab fetch exists |
| An accessible tablist already ships | `AgentsPage.svelte:154-160` (roving tabindex, `aria-selected`, `aria-controls`) with `onTabKeydown` at `:102-115` |
| Tests navigate to the bare page | e.g. `foundation.spec.ts:1315` `page.goto('/#/settings')` then `getByRole('checkbox', { name: 'Web search in chats' })`; `tools-m001.spec.ts:95-96` goes to `#/settings/tools` and asserts the `Tool catalog` heading |
| 14 specs reference `#/settings` | bots 13, memory 3, mcp 3, foundation 3, then 1–2 each in tools-m001, bot-memory-line, attachments, attachments-m004, coding-workspaces, coding-delegation, m018-context-bound, plugins, search-degraded, themes |
| Docs already say "Settings > X" | `docs/local-operations.md:14` (Coding), `:66` and `:96` (Tools) |
| Three in-app links go to the bare page | `ContextPanel.svelte:122`, `:403`; `ScheduledTasksPage.svelte:145` |

## 4. Invariants and non-goals

Invariants:

- **No control is lost, duplicated or re-pointed.** The 21 `.settings-row` rows in
  `SettingsPage.svelte` and the 17 that live in `MemoryManager` (10), `BrowserSettings` (5)
  and `BotsSettings` (2) still exist, each exactly once, each calling the same handler and
  reading the same `AppSettings` field: **38** authored rows across the seven tabs,
  distributed 2 / 6 / 6 / 10 / 2 / 5 / 7. Two of those authored rows sit inside `{#each}`
  groups — the Eggsearch provider row (`:340`) and the attachment capability row (`:608`) —
  so a rendered tab shows `authored − 1 + items` for each group, and the row is absent when
  the group is empty; the 38 counts each template once. The gate therefore compares per-tab
  counts against `authored − 1 + items` on the fixed fixtures and separately asserts that
  every control id appears on exactly one tab, which is what actually catches a duplicate.
- **One panel at a time.** Exactly one `role="tabpanel"` is in the DOM; there is no
  `hidden` panel holding a second copy of a control. `MemoryManager` and
  `ToolsSettings` load only when their tab is opened.
- **The URL is the state.** The selected tab is derived from `router.route.section`, not
  from component state; back and forward move between tabs; `#/settings` is General and
  `#/settings/<unknown>` is General without an error.
- **`#/settings/tools` keeps working** and keeps rendering the `Tool catalog` heading
  `tools-m001.spec.ts:96` asserts.
- **The tablist is the accessible pattern already in this repo**: `role="tablist"`,
  roving `tabindex`, `aria-selected` on exactly one tab, `aria-controls`, panels with
  `role="tabpanel"` and `aria-labelledby`, `ArrowLeft/Right/Home/End`.
- **No new colour literals**: the tab strip and any active-tab treatment use existing
  tokens, so all six palettes keep working.
- **No API, schema, event, export or provider change.** A settings export from before this
  milestone imports unchanged.

Non-goals:

- No new top-level route outside `#/settings`; the page remains the entry point.
- No per-tab settings endpoint, no lazy `GET`, no client cache invalidation.
- No re-design of any child component's internals: `MemoryManager`'s internal layout,
  `ToolsSettings`' categories, `McpServersSection`'s table and `PluginSettings`'s list
  are moved, not rewritten. If one needs its own split, that is a new plan (§12).
- No change to what any setting means, its default, its range or its validation.
- No accordion, no collapsible cards, no search box inside Settings.
- No edit to `plans/closure/chat/005-status.md` or any other closed record, including the
  screenshots it names (§8).

## 5. Expected changes

| File | Change |
|---|---|
| `web/src/lib/components/settings/SettingsPage.svelte` | Loses the `settings-links` nav and the single-column stack; gains the tablist, the seven panels and the URL-derived selection. Target: under ~700 lines, with the Search panel's cards extracted |
| `web/src/lib/components/settings/SettingsTabs.svelte` (new) | The `role="tablist"` strip: props `tabs`, `active`, `onselect`; roving tabindex and the `Arrow/Home/End` handler ported from `AgentsPage.svelte:102-115` |
| `web/src/lib/components/settings/SearchSettings.svelte` (new) | The four search cards extracted from today's 7-row "Tools" section: Web search, Search behaviour, Research depth, Search subagent |
| `web/src/lib/settings-tabs.ts` (new) | `SettingsTabId`, the ordered tab list with labels, and `settingsTabFor(section: string \| null): SettingsTabId` — the single mapping used by both the router view and the tests |
| `web/src/lib/components/settings/MemoryManager.svelte` | Unchanged |
| `web/src/app.css` | Tab strip rules using existing tokens; a scrollable strip under 720px; the panel wrapper keeps `.settings-grid`/`.settings-section`; `.settings-links` rules removed |
| `web/src/lib/components/chat/ContextPanel.svelte` | Two links gain a section: `:122` → `#/settings/search`, `:403` → `#/settings/tools` |
| `web/src/lib/components/scheduled/ScheduledTasksPage.svelte` | `:145` → `#/settings/data` |
| `web/e2e/settings-nav.ts` (new) | `gotoSettings(page, tab)` and `countSettingsRows(page)` helpers; a plain module, not a spec |
| 14 spec files | Settings navigation goes through the helper and the tab that owns the control |
| `docs/local-operations.md` | `:66` and `:96` retarget to "Settings > Search & research"; `:14` stays correct |
| `web/src/lib/components/settings/settings-tabs.test.ts` (new) | Unit tests from §9 |
| `plans/subsystems/chat-roadmap.md`, `plans/registry.md`, `plans/closure/chat/012-status.md` | Status, entry and closure evidence |

No Rust file changes in any work package.

## 6. Work packages

### WP1 — The tab shell and the route mapping

1. Add `web/src/lib/settings-tabs.ts` with the seven ids in display order, their labels and
   `settingsTabFor`: `null` → `general`, a known section → that tab, anything else →
   `general`. This is the only place the mapping lives.
2. Add `SettingsTabs.svelte`, porting the roving-tabindex mechanics from
   `AgentsPage.svelte:102-115` and `:154-158`. It renders buttons only; it holds no state.
3. In `SettingsPage.svelte`, derive `const tab = settingsTabFor(router.route.section)` and
   render one panel with `{#if}`, switching through `router.navigate('#/settings/' +
   tab)`. Replace the `settings-links` nav with the tab strip. Keep `.page-header`.
4. `#/settings/tools` must still land on the Tools & extensions tab; do not special-case it,
   the mapping covers it.

Verify: seven tabs, one panel, URL follows the selection, unknown sections land on General.

### WP2 — General and Search & research

1. **General** takes Appearance (`:285-295`), Keyboard shortcuts (`:1213-1222`) and About
   (`:1223-1233`) in that order. Four `.settings-row` rows.
2. **Search & research** takes today's "Tools" section (`:297-604`) and splits it into four
   cards inside one panel: **Web search** (the enable switch and the tier cap), **Search
   behaviour** (standard and thorough deadlines, resolver domains, the degraded-evidence
   fallback, the unlisted-fetch switch, Eggsearch health), **Research depth** (research
   depth and the deep deadline) and **Search subagent** (enable, model, concurrency). The
   attachment file-tools row leaves this section for WP3.
3. Keep every existing `id` used by a `<label for>`, `aria-describedby` or
   `aria-labelledby`; the cards may add headings, but no id may be dropped or duplicated.

Verify: 6 rows on this tab (7 minus the file-tools row), every switch still writes its
field, the accessibility names are unchanged.

### WP3 — Tools & extensions, Memory and Bots

1. **Tools & extensions** takes the Tool catalog (`ToolsSettings` + `McpServersSection`),
   Plugins (`PluginSettings`), Browser (`BrowserSettings`) and the attachment file-tools
   row. Order: Tool catalog, MCP servers (inside `ToolsSettings`, unchanged), attachment
   file tools, Browser, Plugins.
2. **Memory** takes `<MemoryManager />` — one child, its own card and `aria-labelledby`
   intact (`MemoryManager.svelte:132`).
3. **Bots** takes `BotsSettings`.

Verify: `McpServersSection` is reachable without first finding a section on a long page;
`MemoryManager`'s skip targets still work; the catalog's heading is unchanged.

### WP4 — Coding and Data & schedule

1. **Coding** takes the whole `:644-1031` section unchanged (5 rows, runtime, workspaces,
   delegation model, network).
2. **Data & schedule** takes the attachment capability table (`:606-643`), Storage
   (`:1042-1064`), Local data (`:1160-1211`) and Scheduled tasks (`:1066-1144`), in that
   order: 7 rows.

Verify: export, import and the search-index action still work from the new tab; the timezone
and notification controls still write.

### WP5 — One error surface, three deep links, and the browser gate

1. **Cross-tab errors.** Validation is per control in the owning panel
   (`workspaceErrors`, `codingErrors` as `.is-error` hints). Add a derived
   `tabErrors: Partial<Record<SettingsTabId, string>>` fed by the existing validation
   state, rendered twice: a small marker on the tab (a dot plus an
   `aria-label` that names the tab as having an error) and one `role="alert"` line above
   the tab strip naming the tab and the first message. The inline hint stays the source of
   truth; the alert must not duplicate every message.
2. **Deep links.** `ContextPanel.svelte:122` → `#/settings/search`;
   `ContextPanel.svelte:403` → `#/settings/tools`; `ScheduledTasksPage.svelte:145` →
   `#/settings/data`.
3. **Test migration.** Add `web/e2e/settings-nav.ts` with `gotoSettings(page, tab)`
   (navigates to `#/settings/<tab>`, asserts exactly one `role="tabpanel"` and that the
   tab is `aria-selected`) and `countSettingsRows(page)`. Route the 14 specs' settings
   navigations through it, each to the tab that owns the control it uses. Never widen an
   assertion to "visible or hidden": a locator that can match a non-rendered panel is the
   failure mode S8 describes.
4. **Accessibility scans.** `foundation.spec.ts:1364` scans Settings once; scan all seven
   tabs instead, keeping the palette coverage the M005 closure claims.

Verify: a mocked 500 on `PATCH /api/v1/settings` (Playwright `page.route`) raised while the
owner is on another tab produces a visible, announced marker on the owning tab.

### WP6 — Docs and closure evidence

Update `docs/local-operations.md` (`:66`, `:96`), the chat roadmap and the registry; write
`plans/closure/chat/012-status.md` with the evidence in §11.

## 7. Crash, cancel, error and concurrency semantics

No background work, no persistence and no new network call. The cases that matter:

- **A failed write.** Every control PATCHes independently; a failure leaves the stored value
  unchanged and shows its inline hint on the owning tab. WP5's alert makes a failure raised
  while another tab is open visible; it clears when the field is saved or the tab is opened,
  and it never blocks navigation.
- **A tab switch mid-save.** Switching tabs does not cancel an in-flight `PATCH`; the
  component that issued it unmounts, and the shared settings object is updated by the
  app-state setter that owns the promise, not by the panel. A save that completes after its
  panel is gone must still update the store and must not throw on an unmounted component —
  the handlers already live in `app-state`, which is why this works; a handler added inside
  a panel must follow the same rule.
- **Reload and back/forward.** The URL is the only tab state, so a reload re-opens the same
  tab and back/forward moves between tabs. No storage, no `history.state` beyond the route.
- **Deep link to a removed tab.** `settingsTabFor` returns General for anything unknown, so
  an old link never strands (the same rule the router already documents at
  `routes.ts:66-69`).
- **Concurrency.** Two tabs cannot both be active, and no panel holds a lock. `MemoryManager`'s
  own maintenance actions are unchanged; leaving its tab unmounts it, so a long maintenance
  pass is not observable from another tab — that is a real limitation and it is recorded in
  the closure record rather than hidden.

## 8. Migration and compatibility

No migration, no schema, no export-format change, no new dependency. Compatibility lives in
five places:

- **URLs.** `#/settings` and `#/settings/tools` both keep working; `#/settings/tools` narrows
  from "the whole page plus the catalog" to "the Tools & extensions tab", which is the
  documented intent of `routes.ts:65-69`. `#/settings/<unknown>` renders General.
- **Referrers.** The registry, Tools M001's closure record and `docs/local-operations.md`
  all cite `#/settings/tools`; all three stay true, and the two doc lines that meant "web
  search" are retargeted.
- **A closed milestone's screenshots.** `foundation.spec.ts:1387-1399` writes
  `settings-desktop.png`, `settings-light.png` and `settings-dark.png` into
  `plans/closure/chat/005/screenshots/`, and those 26 files are **tracked**. After this
  milestone those three images show the General tab instead of the whole page. Do not edit
  `plans/closure/chat/005-status.md` and do not delete the files; state the change in
  M012's closure record so the evidence trail is honest. The milestone's own captures go to
  `plans/closure/chat/012/screenshots/`.
- **Palettes.** The tab strip must read in all six palettes and add no colour literal.
- **Widths.** The strip scrolls at 390px; the panels keep `.page-container`'s 1060px and
  `.settings-row`'s wrap behaviour.

## 9. Tests

Focused:

- `settings-tabs.test.ts` — `settingsTabFor`: `null` → general, all seven ids round-trip,
  `'unknown'` → general, and the ordered list matches the seven labels.
- `settings-tabs.test.ts` (component) — `SettingsTabs` renders `aria-selected="true"` on
  exactly one tab, moves with `ArrowRight`/`ArrowLeft`/`Home`/`End` and calls `onselect`
  once per activation, with the roving `tabindex`.
- `router.test.ts` — the existing `#/settings` and `#/settings/tools` cases still hold;
  add `#/settings/memory`, `#/settings/data` and that serialization round-trips.

Browser (extend the existing specs):

- `foundation.spec.ts` — at 1280×800: seven tabs, exactly one panel in the DOM, General
  selected at `#/settings`; each of the seven URLs renders its own panel and no other;
  `#/settings/unknown` renders General; back/forward move between two tabs; the six-palette
  check asserts the tab strip's computed background is not transparent.
- `foundation.spec.ts` (row inventory) — iterate the seven tabs and assert the authored
  rows: General 2, Search & research 6, Tools & extensions 6, Memory 10, Bots 2, Coding 5,
  Data & schedule 7, summing to **38**. Those figures include each of the two rows inside
  `{#each}` groups once, so the expected rendered count is `authored − 1 + items` on Search
  & research (Eggsearch providers) and on Data (attachment capabilities); then assert that
  every control id appears on exactly one tab, which is what catches a duplicate.
- `foundation.spec.ts` (measured panels) — record each panel's height at 1280×800. Acceptance
  requires every tab except Memory to be at most three viewport heights; Memory is measured
  and recorded as the next candidate for its own split.
- `foundation.spec.ts` (errors) — `page.route` a 500 on the settings `PATCH`, flip a control
  on Coding, switch to General, and assert the alert names Coding and that the Coding tab
  carries its error marker.
- 14 migrated specs — each navigates through `gotoSettings(page, tab)` and its assertions
  are unchanged in substance.
- `@axe-core/playwright` — one scan per tab, plus the 390px drawer-width pass.

Broad: `npm --prefix web run check`, `npm --prefix web run test`, `npm --prefix web run
build`, and the whole `web/e2e` suite. No Rust gate is required unless the implementation
touches Rust, which it should not.

## 10. Verification commands

```sh
cd /Users/davidbowman/projects/eggui
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
cd web && npx playwright test e2e/foundation.spec.ts e2e/tools-m001.spec.ts e2e/bots.spec.ts \
  e2e/memory.spec.ts e2e/mcp.spec.ts e2e/plugins.spec.ts e2e/themes.spec.ts
```

Browser-gate notes, both observed on this machine: the config's `webServer` entries allow
10s to start (`playwright.config.ts:27` and `:35`), and when they time out the three
servers must be started by hand with `nohup … & disown` and `reuseExistingServer`; and a
run that built with `--features test-fixtures` overwrites `target/debug/eggui`, so rebuild
with `touch crates/eggui-server/src/main.rs && cargo build -p eggui-server` afterwards.

## 11. Acceptance

1. At 1280×800, `#/settings` renders a `role="tablist"` with seven tabs and **exactly one**
   `role="tabpanel"`; General is selected and no other panel exists in the DOM.
2. Each of the seven URLs opens its own tab, and `#/settings/unknown` opens General with no
   error state.
3. The 38 authored `.settings-row` rows distribute 2 / 6 / 6 / 10 / 2 / 5 / 7 across
   General, Search & research, Tools & extensions, Memory, Bots, Coding and Data & schedule;
   the rendered count on each of the two `{#each}` tabs is `authored − 1 + items`; and every
   control id appears on exactly one tab.
4. Every tab except Memory is at most three viewport heights at 1280×800; Memory's height is
   measured and recorded. **NOT MET for Tools & extensions:** the owner chose option C, a
   filter-first presentation, on 2026-12-03, and M014 implemented it. The tab now measures
   **2,514 pixels** (was **9,396 pixels**) against the **2,400-pixel** ceiling, so it remains
   **114 pixels over**. Catalog rows are deferred behind the visible category list; the
   residual belongs to three blocks M012 placed on this tab: the Browser card (909 pixels),
   Plugins card (790 pixels) and MCP server manager (285 pixels), which M014's chosen
   shape does not touch. Compacting the
   category list further could save at most 20–40 pixels. See
   [M014's closure record](../../closure/chat/014-status.md).
5. Keyboard: `ArrowLeft`/`ArrowRight`/`Home`/`End` move the selection and the URL;
   `Tab` reaches the panel; exactly one tab has `aria-selected="true"` at every moment.
6. A settings `PATCH` that fails while another tab is open is announced by an alert naming
   that tab, and the owning tab carries a visible marker until the field saves.
7. `#/settings/tools` still shows the `Tool catalog` heading, so `tools-m001.spec.ts` passes
   without weakening its assertion.
8. The three in-app links open their specific tabs, and `docs/local-operations.md` no longer
   points a search control at a tools tab.
9. Every palette renders the tab strip with an opaque surface and no new colour literal.
10. `npm --prefix web run check`, `npm --prefix web run test`, `npm --prefix web run
    build` and the full `web/e2e` suite pass, with no new axe violation on any tab.

## 12. Stop conditions

- A tab cannot be made to fit without dropping a control, or the row inventory cannot sum to
  38 without rendering a row twice. That means the mapping is wrong: re-plan the grouping
  rather than shrinking or hiding a control.
- Any spec can only be migrated by accepting a locator that may match a non-rendered panel.
  That reintroduces exactly the failure this milestone removes.
- `MemoryManager` or `ToolsSettings` cannot mount inside a panel without breaking its own
  focus targets or loading, and the fix would require an API change.
- `#/settings/tools` cannot keep the catalog heading (for example because the tab also has
  to own another heading of that name); resolving that would mean changing a closed
  milestone's gate.
- Someone proposes remembering the last tab, a Status tab, or a per-tab settings fetch.

## 13. Closure evidence and handoff

Closure requires: implementation commits; the requirements-to-evidence matrix; the per-tab
row inventory; the measured panel heights at 1280×800; one screenshot per tab at 1280×800
and at 390×844 in `plans/closure/chat/012/screenshots/`; the failed-PATCH alert capture; the
per-tab axe results; the six-palette strip check; and the statement that the three
M005-named settings screenshots now show the General tab while M005's record and claims are
unchanged. The record recommends `closed | conditionally closed | corrective pass required`;
a failed acceptance item keeps the milestone active.

Handoff: **Memory** is the first tab expected to need its own split — 786 lines and fourteen
sub-blocks behind one tab is the same crowding one level down, and the audit's own limit
notes it. A follow-up plan can reuse the same tablist, so it should not need a new pattern.
If a future setting has no obvious tab, the rule is the owning subsystem, not proximity.
