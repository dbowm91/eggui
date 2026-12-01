# 2026-12-01 — Settings page audit

Status: read-only audit; no code change. The plan written from it is [Chat
M012](../implementation/chat/012-settings-as-tabbed-sections.md), ready and not implemented.
Repository baseline `3d5a87b` (schema 60), branch `feat/reconcile-agent-web-memory-20261122`.

Method: read the page and its six settings components (Tools, MCP servers, Memory, Bots,
Browser, Plugins), the route parser, the settings API and the fourteen browser specs that
touch `#/settings`; count what is there. No browser was
driven, so every number below is read from source and no height is measured.

## What the page is today

`#/settings` renders `SettingsPage.svelte`: **1,401 lines** — a 254-line script, 981
lines of markup, 163 lines of scoped style. It contains:

| Measure | Count |
|---|---|
| `<section class="card settings-section">` blocks in the page | **13** (12 unconditional, plus the Tool catalog only on `#/settings/tools`) — and a fourteenth contributed by `MemoryManager`'s own root, so the default page renders 13 and the tools variant 14 |
| `.settings-row` control rows | **21** in this page and **38** on the rendered page — 10 come from `MemoryManager`, 5 from `BrowserSettings` and 2 from `BotsSettings`; matching `.settings-row` loosely also counts each row's `.settings-row-label` child, which doubles every figure |
| `<input>` elements | **29** |
| `<select>` elements | **5** |
| `<button>` elements | **1** (the coding runtime setup action) |
| The `AppSettings` shape | **42** flat fields plus the nested `coding` object |
| Sections rendered by a child component | **5** (Tool catalog, Bots, Browser, Plugins, and Memory, which supplies its own card) |

The shell is `.page-scroll` (app.css:545, and `flex: 1` at :5147) → `.page-container`
(1060px max, :551) → `.settings-grid`, one column with a 12px gap (:4693) →
`.settings-section` cards (:4698) → `.settings-row` (:4714). That is a single vertical
column with no lateral structure at any width.

Section sizes are lopsided. Two sections are most of the page:

| Section | Markup span | Rows |
|---|---|---|
| Tools | 298–604 (**307 lines**) | 7 |
| Coding | 644–1031 (**388 lines**) | 5 |
| Local data | 1160–1211 | 3 |
| Scheduled tasks | 1066–1144 | 2 |
| Appearance, Attachments, Storage, About | ~10–40 each | 1 each |
| Browser, Bots, Plugins, Tool catalog | wrapper only — the rows live in `BrowserSettings` (5) and `BotsSettings` (2) | 0 here, 7 nested |

## Findings

| ID | Finding |
|---|---|
| S1 | One page, thirteen sections, nothing isolated |
| S2 | The one existing "section" makes the page **longer**, not shorter |
| S3 | Two of the largest surfaces are invisible in the page itself |
| S4 | Two different things are both called "Tools" |
| S5 | "Tools" and "Coding" are half the page and each mixes unrelated concerns |
| S6 | Read-only telemetry is interleaved with configuration |
| S7 | Nothing is addressable, and the docs already assume tabs |
| S8 | The browser gate is coupled to the single-page shape |

### S1 — one page, thirteen sections, no isolation

Every section renders at once. The only structural affordance is the section card
border. There is no collapse, no tab, no in-page anchor and no summary; the owner's only
navigation is scrolling. Thirty-eight rows with hints under each is a long read at any
window height, and it grows by design: recent milestones each added to it — Bots added
a whole block, Coding added fourteen `coding_*` fields, Tools M001 added the catalog,
and the search line added budgets, resolver domains and a subagent block.

### S2 — the one existing "section" makes the page longer

`#/settings/tools` is parsed deliberately (routes.ts:65-70, with a documented fallback
so an older link never strands) and the page then **adds** the Tool catalog section on
top of all the others (SettingsPage.svelte:274-283). The one URL that looks like a
section is the longest view of the page. Its nav (`settings-links`,
SettingsPage.svelte:264-270, styled at :1239-1249) has exactly one link, and on the
tools variant that link reads "All settings" — which is the only hint that a split was
ever intended.

### S3 — two of the largest surfaces are invisible in the page itself

`<MemoryManager />` is one line at SettingsPage.svelte:1151 — a bare child of
`.settings-grid` between the Bots and Plugins cards. It carries its own
`<section class="card settings-section" aria-labelledby="memory-title">` root
(MemoryManager.svelte:132), so it *looks* like every other card once rendered, and that
is exactly the trap: it hides **786 lines, one `<h2>` and thirteen `<h3>` blocks** (chat policy,
capture, sensitive capture, extraction status, maintenance, continuity summaries,
projects, memory library, clear, index) behind a single tag. Anyone reading
`SettingsPage.svelte` — or counting its sections — will miss it, and nothing in the
page's own structure says it exists.

`McpServersSection` (524 lines) is invisible for a different reason: it is nested inside
`ToolsSettings` (ToolsSettings.svelte:135), which is itself only mounted on the tools
variant, so the MCP server manager sits two levels deep behind the one URL that already
makes the page longer.

Together those two are **1,310 lines of component** — more than the rest of the settings
surface combined — and neither is visible as a destination from the settings page.

### S4 — two different things are both called "Tools"

The "Tools" section (298–604) holds web-search enablement, the tier cap, both deadlines,
resolver domains, the degraded-evidence fallback, the unlisted-fetch switch, attachment
file tools, research depth and subagent concurrency. The "Tool catalog" (275–282) is a
different section behind a different URL that lists the provider-facing tools and hosts
the MCP servers. The documentation already says "Settings > Tools" twice
(docs/local-operations.md:66, :96) and there is no way to tell from that phrase which of
the two is meant.

### S5 — "Tools" and "Coding" are half the page and each mixes concerns

Tools spans search behaviour, evidence policy, attachment capability and worker
concurrency — four subsystems in one card. Coding spans the VM runtime, seven workspace
limits, the delegation model and the network/proxy block. In both cases a reader looking
for one control passes five to seven unrelated rows, and the section title is the only
grouping.

### S6 — read-only telemetry sits between controls

Eggsearch health (a status table), "Last extraction status", storage bytes, memory index
and connection status are *reports*, not settings. They are interspersed with real
controls, so the page mixes "things you change" with "things you read", and the read-only
blocks are often the tallest part of their section.

### S7 — nothing is addressable, and the docs already assume tabs

There is no anchor per section and no per-section URL except `tools`. Three in-app links
point at the bare page and cannot say what they mean:
`ContextPanel.svelte:122` ("Model web search is turned off in Settings") and
`:403` ("Add one in Settings") and `ScheduledTasksPage.svelte:145` ("Turn them back on
in Settings") all drop the owner at the top of the page to hunt. Meanwhile
docs/local-operations.md:14 already writes "**Settings > Coding**" and :66 "**Settings >
Tools**" — the documentation's mental model is tabbed; the UI's is not.

Settings is entered from the profile menu at the sidebar footer
(SidebarContent.svelte:552), which is a fair place for a top-level destination and a poor
one for a thirteen-section document.

### S8 — the browser gate is coupled to the single-page shape

Fourteen specs reference `#/settings`: `bots.spec.ts` (13 references), `memory.spec.ts`
(3), `mcp.spec.ts` (3), `foundation.spec.ts` (3), and one to two each in
`tools-m001`, `bot-memory-line`, `attachments`, `attachments-m004`, `coding-workspaces`,
`coding-delegation`, `m018-context-bound`, `plugins`, `search-degraded`, `themes`. Each
one navigates to the bare page and then looks for a control by text. Tabbed panels mean
those lookups either fail or, worse, pass against a hidden panel.

## What already makes tabs cheap

This is the encouraging half. The expensive parts of a settings reorganisation — the API,
the state model, the routing and an accessible tab pattern — are already in place.

- **E1 — One settings object, per-control writes.** `GET /api/v1/settings` returns
  everything (api.ts:1095) and is applied once (`applyAppSettings`,
  app-state.svelte.ts:1186). Every control PATCHes its own field on change
  (api.ts:1181; SettingsPage.svelte:311–1182 call `app.set…`/app-state setters directly).
  There is **no page-level save, no dirty state and exactly one button**, so splitting the
  page cannot strand unsaved work. Tabs need no API, schema or state-machine change.
- **E2 — The route already carries a section.** The route type has a `section` field
  next to `name: 'settings'` (routes.ts:5), parsed at :65-70 with an unknown-section
  fallback and serialized back at :93. `#/settings/memory` already routes; it just
  renders everything today.
- **E3 — An accessible tablist already exists in this codebase.** `AgentsPage.svelte:154-160`
  is a real `role="tablist"` with roving `tabindex`, `aria-selected`, `aria-controls` and
  `ArrowLeft/Right/Home/End` handling (:102-115), with `role="tabpanel"` panels. The
  mechanics are proven in the browser suite; only URL binding is new.
- **E4 — The visual primitives exist.** `.settings-section` cards, `.settings-row`,
  `.page-container` and `.page-header` can host a tablist without a redesign, and the
  palette tokens already cover every theme the tab strip would need.
- **E5 — Most surfaces are already components.** Bots, Browser, Plugins, Tools, MCP
  servers and Memory are separate files, so moving one behind a tab is a mount change,
  not a refactor.

## Proposed structure

Recommended: **seven tabs, one per owning subsystem**. The mapping follows the code's own
division, so a future setting has an obvious home, and it keeps every existing URL
working.

| Tab | Takes | URL |
|---|---|---|
| General | Appearance, Keyboard shortcuts, About | `#/settings` |
| Search & research | web search on/off, tier cap, standard and thorough deadlines, resolver domains, degraded fallback, unlisted fetch, Eggsearch health, research depth, deep deadline, search subagent (enabled, model, concurrency) | `#/settings/search` |
| Tools & extensions | Tool catalog, MCP servers, Plugins, Browser, attachment file tools | `#/settings/tools` |
| Memory | MemoryManager in full (policy, capture, status, maintenance, summaries, projects, library) | `#/settings/memory` |
| Bots | BotsSettings | `#/settings/bots` |
| Coding | runtime, workspace limits, delegation model, network/proxy | `#/settings/coding` |
| Data & schedule | attachment capability table, Storage, Local data (export/import/index), Scheduled tasks (enable, timezone, notifications) | `#/settings/data` |

Rationale for the thirteen-to-seven compression: "Tools" splits along the line that already
exists in the code (Integration's search stack versus Tools/Integration's catalog, MCP,
browser and plugin surfaces); Memory stops being an unlabelled block under Bots, which is
where it is least discoverable and largest; and status panels stay inside the tab that
owns their subsystem instead of getting a tab of their own, because a Status tab would be
the one tab nobody visits while looking for a control.

The coarser alternative — General / Capabilities / Agents / Coding / Data — was rejected:
"Agents" would put a 786-line memory manager beside a bot roster with no relation
between them, and "Capabilities" would repeat today's two-meanings-of-Tools problem one
level up.

## Decisions the owner settled

The owner's direction to implement the proposal settled all four, and [Chat
M012](../implementation/chat/012-settings-as-tabbed-sections.md) §1 records the choice; each
was adopted as proposed.

1. **Where Browser and Plugins live.** Proposed: "Tools & extensions". The alternative is
   a separate "Integrations" tab, which adds an eighth tab for 496 lines of component.
2. **Whether read-only status stays inline.** Proposed: yes, inside the owning tab —
   Eggsearch health in Search, extraction status and memory index in Memory, storage bytes
   and connection status in Data.
3. **What `#/settings` itself shows.** Proposed: always General, so a link is
   deterministic and nothing depends on the last tab visited.
4. **How the tab bar behaves at 390px.** Proposed: a horizontally scrollable strip that
   keeps the tablist semantics, rather than a `<select>` that would change the keyboard
   contract.

## Risks a plan must handle

- **Cross-tab error visibility.** Validation hints are per-control in the owning panel
  (`workspaceErrors`, `codingErrors` as `.is-error` spans, SettingsPage.svelte:741-985). A
  PATCH that fails after the owner has switched tabs would be invisible. A tab needs to
  carry an error marker, or the failure needs one place to surface.
- **Deep links.** Fourteen specs plus the docs use `#/settings`; the registry and Tools
  M001's closure record cite `#/settings/tools` as *the tool catalog*. Both must resolve,
  and `#/settings/tools` narrows in meaning (it gains MCP servers, plugins, browser).
- **Render only the active panel.** `MemoryManager` alone is 786 lines and does its own
  loading; `AgentsPage` uses `hidden` panels (:160), which is acceptable for small panels
  and wrong here.
- **`MemoryManager`'s skip targets.** Its headings carry `tabindex="-1"` (:305, :383,
  :459) for in-panel focus moves; a tab panel must not break those.
- **The three in-app links** (ContextPanel.svelte:122, :403; ScheduledTasksPage.svelte:145)
  should each gain a specific section URL once sections exist, or the tabbing work leaves
  the "hunt through Settings" problem in place.
- **Ordering stability.** Tabs are a new public surface: once linked from docs and tests,
  renaming or reordering them becomes a compatibility decision.

## Deliberately not proposed

- **Separate top-level routes** outside `#/settings` (owner's constraint: the page stays).
- **An accordion or collapsible cards** instead of tabs — it keeps the single long page and
  only hides inconsistently across reloads.
- **A per-tab settings fetch or a new API surface.** One object already serves everything.
- **Reordering the areas by importance.** The grouping follows subsystem ownership, not a
  preference exercise; that is what keeps it from churning.
- **Touching the tools catalog, MCP or memory internals** — this is a navigation change over
  the same components.

## Documentation drift recorded, not fixed

- docs/local-operations.md:14, :66, :96 describe "Settings > Coding" and "Settings > Tools"
  as if tabs existed, and "Settings > Tools" is ambiguous today between the search settings
  and the tool catalog.
- The registry (three places) and Tools M001's closure record call `#/settings/tools` "the
  tool catalog page"; after tabbing it is a tab that also carries MCP servers, plugins and
  browser settings.

## Limits

- No browser was run: no measured page height, no measured scroll depth, no screenshots.
  The evidence is structural (counts, spans, component sizes), and a plan's gates must
  measure what this note can only count.
- Only the web client, the route parser and the generated `AppSettings` type were read. The
  server's `/api/v1/settings` handler was not audited for grouping hints.
- `MemoryManager`, `BotsSettings` and `McpServersSection` were read for size, headings and
  mount point, not for internal layout; a tab may reveal that one of them needs its own
  split.
- The audit assumes tabs are the right shape because the route, the tab pattern and the
  per-control save model already exist. If an owner decision lands on a different shape
  (for example a searchable single page with a filter box), the findings S1–S8 still hold,
  but the recommendation section would not.
