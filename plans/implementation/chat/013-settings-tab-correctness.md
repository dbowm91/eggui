# Chat M013 — Settings tab correctness: a measured height gate, surviving drafts, and owned deep links

Status: **ready** (2026-12-03), planning only; nothing here is implemented. No schema,
no API, no event, no export change. Repository baseline `56e0bab` plus the uncommitted
Chat M011/M012 working tree (schema 61). Preserve all of it.

Companion plans: [Chat M012](012-settings-as-tabbed-sections.md) (the tab split this
corrects), [Chat M014](014-tools-extensions-tab-presentation.md) (the Tools tab's
presentation, which this plan's height gate will make visible).
Companion research: [2026-12-01 settings page audit](../../research/2026-12-01-settings-page-audit.md).
Origin: the 2026-12-02 implementation review of the seven-milestone audit line (owner
session), findings 3, 9, 10 and 15.

Primary class: correctness of a verification gate, plus two state and navigation
defects on the same page.

Source roadmap: [chat-roadmap](../../subsystems/chat-roadmap.md).
Applicable ADRs: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)
(the tab strip and the one-panel-at-a-time rule),
[ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md) (the settings payload
contract, unchanged).
Process: [planning process](../../003-planning-process.md) §5.

## 1. Objective

M012 split the Settings page into seven routed tabs. Four things are wrong with the
result, and all four are in the same surface:

1. **The panel-height gate measures before the catalog arrives**, so it passes without
   ever observing the panel it claims to check. The gate reports green; the panel is
   9,396 pixels tall.
2. **Unsaved Search-tab edits are discarded on a tab switch.** The Search panel's
   drafts live in the child component, and the page renders one panel at a time, so
   switching tabs unmounts the drafts.
3. **A "managed elsewhere" link family still lands on General.** The Tool catalog
   points at the controls that own a tool, and every one of those links goes to the
   General tab.
4. **The operations guide still names the old tab** for two controls that moved.

## 2. Readiness and dependencies

- **Hard:** none. Chat M012 is implemented and conditionally closed.
- **Interface:** the tab registry and route mapping
  (`web/src/lib/settings-tabs.ts`); the one-panel-at-a-time rule in
  `web/src/lib/components/settings/SettingsPage.svelte`; the existing
  `gotoSettings` helper used by the web specs.
- **Soft:** [Chat M014](014-tools-extensions-tab-presentation.md). WP1 below makes the
  height gate honest, and an honest gate is **red** on the Tools tab until the
  presentation changes. The two plans must land together for a green suite. This is
  a deliberate ordering, not a regression: the gate was green because it did not
  measure.

## 3. Inspected current-state evidence

- The height gate lives in `web/e2e/foundation.spec.ts:1359-1361`, inside
  `settings rows match the seven-tab authored inventory and IDs are unique per owner`
  (`:1335`): it reads `#settings-panel`'s `scrollHeight` and asserts it is at most
  2,400 pixels for every tab except Memory. The measurement happens as soon as the
  panel is in the DOM. Measured in a real browser at 1280×800, the panel is 2,131
  pixels tall with **zero** `.tools-row` elements at the instant the test measures,
  and 9,396 pixels with 53 tool rows 400 ms later, once `/api/v1/tools` returns.
  The test passes and never sees the state it claims to check.
- The Tool catalog is fetched asynchronously and rendered as `.tools-row` elements
  inside the Tools & extensions panel.
- The Search panel's drafts are local component state:
  `web/src/lib/components/settings/SearchSettings.svelte:13-19` declares
  `standardDeadline`, `thoroughDeadline`, `deepResearchDeadlineMinutes`,
  `resolverDomains`, `subagentModel`, `subagentMaxGlobal` and
  `subagentMaxPerRun` as `$state`. The page renders the panel conditionally
  (`web/src/lib/components/settings/SettingsPage.svelte:325-326`:
  `{#if tab === 'search'} <SearchSettings /> {/if}`), so a tab switch unmounts the
  component and its drafts with it. The Coding panel's drafts live in the parent
  (`:78-108`) and therefore survive.
- `web/src/lib/tools-settings.ts:108-111`:
  `export function managedByLink(_key: string): string { return '#/settings'; }`.
  The managed keys are `web_search_enabled`, `memory_enabled`, `coding_enabled`
  and `attachment_tools_enabled` (`:52-57`), whose owning tabs are Search &
  research, Memory, Coding and Tools & extensions respectively.
- `web/src/lib/tools-settings.test.ts:102` asserts
  `managedByLink('web_search_enabled')` is `'#/settings'` — the test pins the wrong
  target.
- `docs/local-operations.md:66` tells the owner to "disable it in **Settings > Tools**"
  for the web-search opt-out, and `:96` points at the `provider_status` tool "in
  **Settings > Tools**". Both controls are on the Search & research tab.

### Why the original tests missed each defect

- **Height gate.** The test asserted a bound on a number it read before the data that
  fills the panel had arrived. Nothing failed because the assertion was true of the
  empty shell; the closure record's own 9,396-pixel measurement was taken later, by
  hand, and is correct.
- **Drafts.** No test typed into a Search field, switched tabs and came back. The
  panel's unit coverage checks the rendered rows; the coding panel's survival is
  inherited from where its state lives, not from a test.
- **Managed links.** The unit test asserted the defect, so changing the behaviour
  requires changing the test.
- **Operations guide.** The closure record's requirement 8 says the operations
  document "now contains no settings deep link", which is literally true — the prose
  names a tab rather than a route — and therefore reads as the WP6 retarget having
  been done.

## 4. Invariants and non-goals

**Invariants.** Every gate measures the state it claims to measure. A settings edit
the owner has not saved survives a tab switch and a page re-render. A link that says
"managed elsewhere" lands on the tab that owns the control. The visible copy of a
control is unchanged by this plan; only where it lives and where it points changes.
The seven tabs, the row arithmetic and the one-panel-at-a-time rule are unchanged.

**Non-goals.** The Tools & extensions panel's **height** — that is Chat M014, and this
plan does not choose its presentation. Any change to what a setting means, its
default, its validation or its server route. Adding, removing or moving a control.
The tab strip's layout, the roving tabindex, the failed-write announcement or the
per-tab axe results. Persisting drafts across a reload — the drafts survive
navigation within a session, not a restart.

## 5. Expected changes

### Web — the height gate

- `web/e2e/foundation.spec.ts`: before measuring, wait for the Tools panel's catalog
  to be present (the `.tools-row` elements, or the `/api/v1/tools` response). The
  gate then measures the rendered panel. A tab whose panel is still loading must not
  be measured against the ceiling; it must fail loudly rather than pass quietly.

### Web — the Search drafts

- `web/src/lib/components/settings/SettingsPage.svelte` holds the Search panel's
  draft state, the way it already holds the Coding panel's (`:78-108`), and passes
  it to the child; the child writes through a binding rather than owning a copy.
  Switching tabs and back shows the unsaved values again.

### Web — the managed links

- `web/src/lib/tools-settings.ts`: `managedByLink` maps each managed key to the
  route of the tab that owns it. The four keys and their owners are fixed by
  `MANAGED_BY_LABELS` (`:52-57`) and the tab registry
  (`web/src/lib/settings-tabs.ts`); an unknown key still falls back to the General
  tab rather than to a route that does not exist.
- `web/src/lib/tools-settings.test.ts:102` is updated to the owning route and gains
  the other three keys.

### Docs

- `docs/local-operations.md:66` and `:96` name **Settings > Search & research**.
  The wording stays otherwise identical; only the tab changes.

### Records

- `plans/closure/chat/012-status.md`: requirement 10's evidence note is updated so
  that the height gate is described by what it now measures, and requirement 8's
  wording is checked against the retargeted operations guide.

## 6. Ordered work packages

**WP1 — The height gate waits for the catalog.**
Deliverable: the gate measures the rendered panel, and the Tools tab's real height
is what the gate reports. On the current tree this gate is **red**; that is the
honest state until Chat M014 changes the presentation.

**WP2 — Search drafts survive a tab switch.**
Deliverable: a value typed into a Search field is still there after the owner visits
another tab and returns, and is still there after a re-render.

**WP3 — Managed links land on the owning tab.**
Deliverable: each of the four managed keys links to its owning tab; an unknown key
still lands on General.

**WP4 — The operations guide names the current tab.**
Deliverable: both prose references name Search & research.

**WP5 — The M012 record describes the gate it now runs.**
Deliverable: requirement 10's evidence and requirement 8's wording match the tree.

Each package is independently verifiable and lands in order; WP1 through WP4 do not
depend on each other.

## 7. Crash, cancel, error and concurrency semantics

- A tab whose catalog request fails or is slow must not be measured as an empty
  panel. The gate waits for a definite state and fails on a missing catalog, so a
  broken catalog cannot be reported as a short panel.
- The drafts are client-side state; a failed PATCH keeps the current behaviour, where
  the owning tab carries the error marker and the alert names the tab
  (`a failed settings write is announced on its owning tab`,
  `web/e2e/foundation.spec.ts:1372`).
- The managed links are plain in-app routes; a route that does not exist must still
  resolve to General, as `settingsTabFor` already does.

## 8. Migration and compatibility

None. No schema, no API, no event, no export change. The Settings payload, its
fields and its defaults are untouched.

## 9. Focused tests

- The height gate observes the rendered Tools panel: the gate waits for the catalog
  and then measures, and on the current tree it fails with the Tools tab's real
  height rather than passing on the empty shell.
- A value typed into a Search field survives a tab switch and a return.
- `managedByLink` returns the owning route for each of the four managed keys and
  the General route for an unknown key.
- The four in-app links that were already retargeted still land on their tabs.
- The existing settings specs stay green:
  `settings tabs are routed panels with browser history and keyboard selection`
  (`web/e2e/foundation.spec.ts:1306`),
  `settings rows match the seven-tab authored inventory and IDs are unique per owner`
  (`:1335`),
  `a failed settings write is announced on its owning tab` (`:1372`),
  `web search is on for new chats and can be disabled globally in Settings`
  (`:1396`), and the web unit suite.

**Why the earlier suite missed these.** Each new assertion must wait for the
catalog, switch tabs rather than re-render in place, and assert a **route** rather
than the current target.

## 10. Broad tests and verification commands

```bash
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run check
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run test
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run build
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run test:e2e
```

The browser gate must show the Tools tab's real height until Chat M014 lands. A
green suite after WP1 means the gate was weakened again.

## 11. Docs

- `docs/local-operations.md`: the two tab references in WP4.
- `plans/closure/chat/012-status.md`: the record update in WP5.
- `plans/subsystems/chat-roadmap.md` and `plans/registry.md`: M013's status when
  it closes.

## 12. Acceptance

1. The panel-height gate measures the rendered panel and observes the Tools tab's
   real height; it cannot pass on an unfilled panel.
2. An unsaved Search-tab edit is still present after the owner visits another tab
   and returns.
3. Each managed link lands on the tab that owns the control, and an unknown key still
   lands on General.
4. `docs/local-operations.md` names the tab that owns the web-search opt-out and the
   `provider_status` tool.
5. The seven tabs, the row arithmetic, the one-panel-at-a-time rule and the
   failed-write announcement are unchanged.
6. The M012 closure record describes the gate the tree actually runs.
7. The web check, unit, build and browser gates pass — **with** Chat M014's
   presentation change in place, or with the height gate red and recorded as such.

## 13. Stop conditions

- Stop if making the gate wait for the catalog requires changing the catalog's
  loading contract or the settings payload.
- Stop if lifting the Search drafts would require persisting them across a restart.
  This plan does not do that.
- Stop if a managed key has no owning tab. Every key in `MANAGED_BY_LABELS` must
  map to one; an unmapped key falls back to General.
- Stop if the gate would have to be weakened to stay green. A red gate with an
  accurate number is the correct outcome until Chat M014 lands.

## 14. Closure evidence and handoff

Record the implementation commits, a requirements-to-evidence matrix for §12, the
exact commands and their results, and the browser evidence for the tab heights in
`plans/closure/chat/013-status.md`. Update the chat roadmap and the registry.

Handoff: Chat M014 owns the Tools & extensions presentation. This plan's gate is the
instrument that measures it, so M014's closure evidence is the height measurement
taken through a gate that actually waited for the catalog.
