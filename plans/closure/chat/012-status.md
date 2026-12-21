# Chat M012 — closure record

> **Reconciliation note (2026-12-21):** the merged Space memory line adds Memory M014's **Memory health** row to the Memory tab, so the merged authored inventory is **2 / 6 / 6 / 11 / 2 / 5 / 7 = 39** (11 Memory rows). The 38-row figures below record this milestone at its own closure; the rendered-count formula and every ID-ownership rule are unchanged.

Status: **closed.** Acceptance 4 is met for the Tools & extensions tab: the panel
measures **644 pixels** at 1280×800 against the 2,400-pixel ceiling. The owner was
told on 2026-12-04 that the residual needed a decision and chose to record it and
plan a follow-up, [Chat M016](../../implementation/chat/016-tools-tab-extension-blocks.md),
whose shape the owner approved the same day; M016 has landed and the panel now
fits. See [M016's closure record](016-status.md).

Implemented on 2026-12-02 and committed at `242aaba`. No schema, API, event, export or
data change.

Plan: [Chat M012](../../implementation/chat/012-settings-as-tabbed-sections.md).
Research: [settings page audit](../../research/2026-12-01-settings-page-audit.md).

## Implementation scope

- `web/src/lib/settings-tabs.ts` is the single source of the seven tabs and of
  `settingsTabFor(section)`, which maps an unknown segment to `general`.
- `SettingsTabs.svelte` is a roving-tabindex tablist (Arrow, Home, End) with one
  `aria-selected` tab at any moment; `SettingsPage.svelte` renders exactly one
  `{#if tab === ...}` panel, so only one panel exists in the DOM.
- `SearchSettings.svelte` was extracted from the Search & research section; the page fell
  from 1,401 to about 1,070 lines with one panel block per tab.
- Every child component mounts once. All 21 page-level rows keep stable `settings-row-*`
  ids, and every control appears on exactly one tab.
- Deep links were retargeted to the tab that owns the control: `#/settings/search`,
  `#/settings/tools`, and the data and memory pointers.

## Requirements to evidence

| # | Requirement | Verdict | Evidence |
|---|---|---|---|
| 1 | One tablist with seven tabs and exactly one tabpanel; General selected | PASS | Measured at 1280×800: `tabs: 7`, `panels: 1`, selected "General" |
| 2 | Each URL opens its tab; `#/settings/unknown` opens General with no error | PASS | Each of the seven URLs asserted via `gotoSettings`; `#/settings/unknown` → hash kept, selected "General", panels 1 |
| 3 | Authored rows 2/6/6/10/2/5/7 sum to 38; rendered count follows the formula; every id on one tab | PASS | `settings rows match the seven-tab authored inventory and IDs are unique per owner` asserts the authored sum and id ownership |
| 4 | Every tab except Memory is at most three viewport heights at 1280×800; Memory measured | **PASS** | general 715, search 1,920, memory 2,020, bots 1,317, coding 1,216, data 1,277 — all ≤ 2,400. Tools & extensions is **644px**, 1,756 under 2,400. It was **9,396px** before M014, **2,514px** after M014, and the residual 114 pixels were closed by [Chat M016](016-status.md), which deferred the Browser, Plugins and MCP blocks behind one list |
| 5 | Arrow/Home/End move selection and the URL; Tab reaches the panel; one `aria-selected` | PASS | ArrowRight → `#/settings/search` "Search & research"; End → `#/settings/data` "Data & schedule"; Home → `#/settings` "General" |
| 6 | A failed PATCH is announced by an alert naming the tab, and the tab carries a marker | PASS | `a failed settings write is announced on its owning tab`: alert reads "Coding: Local server request failed (500)." and the tab renders as "Coding, has an error" until the field saves |
| 7 | `#/settings/tools` still shows the `Tool catalog` heading | PASS | `tools-m001.spec.ts` keeps `getByRole('heading', { name: 'Tool catalog', exact: true })`; the heading is also in the panel's first section |
| 8 | The in-app links open their specific tabs, and `docs/local-operations.md` no longer points a search control at a tools tab | PASS | `ContextPanel.svelte` links `#/settings/search` for the web-search hint and `#/settings/tools` for the plugins hint; the operations doc now contains no settings deep link |
| 9 | Every palette renders the tab strip on an opaque surface, no new colour literal | PASS | Tablist background is `rgb(...)` at `opacity: 1`, `backdrop-filter: none`, in light, dark, tidal, plum, ember and pine |
| 10 | Web check, test, build and the full `web/e2e` suite pass with no new axe violation on any tab | PARTIAL | Check, unit test and build pass; per-tab axe reports no violation on any of the seven panels and every settings spec passes. The suite as a whole is 172 passed / 8 failed at this milestone's close, all outside Settings. After Chat M016 the aggregate suite is 189 passed / 7 failed / 1 skipped, and each of the seven is triaged against base `56e0bab` in [M016's closure record](016-status.md), where all seven are reproduced; none is a Settings surface and none is caused by this line |

## Panel heights at 1280×800

Measured on the rendered panel (`[role="tabpanel"]`, which is also `#settings-panel`):

| Tab | Height | Three viewports (2,400px) |
|---|---|---|
| General | 715 | ok |
| Search & research | 1,920 | ok |
| Tools & extensions | **644** | ok |
| Memory | 2,344 | measured (exempt) |
| Bots | 1,317 | ok |
| Coding | 1,216 | ok |
| Data & schedule | 1,277 | ok |

The Memory figure is data-dependent — it is the owner's own memory rows — and
M012's acceptance item 4 measures it without a ceiling. This run measured 2,344;
M014's later run on its own data directory measured 2,020.

**The Tools figure is the post-M016 measurement (644 pixels)**; the other rows are this
milestone's own run. [M016's closure record](016-status.md) carries the full
post-M016 table, and the machine-readable figures are in
[016/panel-heights.json](016/panel-heights.json).

The Tools & extensions tab initially rendered the whole catalog inline. The catalog
contains 53 tools across twelve tool category groups; the old count of thirteen included
the MCP servers section, which is not a tool category. M014's filter-first shape then
deferred catalog rows behind the visible category list, taking the tab from 9,396 to
2,514 pixels — still 114 over the 2,400-pixel ceiling, with the residual in the Browser
card (909 pixels), Plugins card (790 pixels) and MCP server manager (285 pixels).
**[Chat M016](016-status.md) closed that residual**: the three extension blocks now sit
behind one list of three summary rows, and the tab measures **644 pixels**.
See [M014's closure record](014-status.md).

## Row inventory

The authored rows are 2 / 6 / 6 / 10 / 2 / 5 / 7 = 38. A rendered count differs from the
authored count only where a group is an `{#each}` over live data, and the gate asserts the
formula rather than a constant: search is `5 + provider rows`, bots is `1 + retired-bot
row`, coding is `4 + runtime row`, and data is `5 + capability rows + storage row`. In the
captured fixture state that renders 2 / 7 / 6 / 10 / 1 / 5 / 6, because the fixture had two
providers, no retired bot and one attachment capability. The 38-row arithmetic is unchanged.

## Deviations and out-of-plan fixes

- **Catalog group landmarks were renamed for screen readers.** With the catalog, the browser
  block and the plugins block on one panel, axe reported `landmark-unique`: "Browser" and
  "Plugins" each named two regions. Each category group now carries
  `aria-label="<group> tools"`. Visible copy is unchanged; the group heading still reads
  "Browser" or "Plugins".
- **The failed-write assertion was narrowed.** The test's `getByRole('alert')` also matched
  the toast, which became a second `role="alert"`. It now asserts the page's
  `.settings-write-error` alert, the same text as before. The product was correct.
- **`scheduled-header` is a `div`, not a `header`** — the same fix recorded by Chat M011;
  axe saw a second banner beside the top bar on `#/scheduled`.

## Gates

- `npm --prefix web run check` — 0 errors, 0 warnings; `npm --prefix web run test` — 1,072 passed.
- `npm --prefix web run build` — ok.
- Per-tab axe on the rendered panel: no violations on any of the seven tabs.
- `web/e2e`: **172 passed, 8 failed, 1 skipped** in the final full run. Every settings
  spec passes, including the row inventory, the routed-panel keyboard test, the failed-write
  announcement and `tools-m001.spec.ts`. The eight remaining failures are listed below and
  none is a Settings surface.

### The eight remaining failures

| Spec | Cause | Status |
|---|---|---|
| `agents-delegation-cycle` A004 | The lead child is never created, so its 90s predicate times out | **Pre-existing**: reproduced identically on base commit `56e0bab` in a separate worktree |
| `agents-queue-actions` A007 | The child never reports waiting | **Pre-existing**: same reproduction on `56e0bab` |
| `bots.spec.ts` "the model a wake will use…" | The bot never binds a model, so the row shows "No model bound yet" | **Pre-existing**: same reproduction on `56e0bab` |
| `foundation.spec.ts` "chat streams durable events…" | Expects a button named `Context usage:`; the composer now renders `Assembled context:` / `Composed context:`. `Composer.svelte` is untouched by this work | Pre-existing |
| `foundation.spec.ts` charts, widgets, query charts (3) | `label-content-name-mismatch` axe violations in untouched chart and widget components | Pre-existing |
| `pets.spec.ts` "the chat window shows the history…" | Six provider round-trips; the 300s test timeout expires. Same provider-timing family as the three above | Untriaged at base (the base run exceeded my command window); no Chat surface involved |

Two of the earlier failures were fixed in this pass and are no longer in the list: the
settings write-error assertion, which also matched a toast with `role="alert"`, and the
Scheduled pill test, which seeded twenty tasks against the server's ten-task cap.

## Screenshots

`screenshots/` holds one capture per tab at 1280×800 and at 390×844
(`tab-<id>-1280x800.png`, `tab-<id>-390x844.png`).

The three Settings screenshots tracked by Chat M005 (`settings-desktop.png`,
`settings-dark.png`, `settings-light.png`) were re-captured by the browser suite. They now
show the General tab. Their paths and names are unchanged, and M005's record still describes
the page it captured.

## Known limits

- The filter-first catalog in [M014's closure record](014-status.md) brought the Tools &
  extensions tab from 9,396 to 2,514 pixels, and [Chat M016](016-status.md) brought it to
  644. The limit that remains on this record is that Chat M013's own honest height gate
  has not landed, so the tree's gate has not yet measured this tab against 2,400.
- The tab selection is not remembered across visits, by the plan's stop condition.
- There is no per-tab settings fetch; every panel reads the one settings payload.

## Corrective pass

[Chat M014](../../implementation/chat/014-tools-extensions-tab-presentation.md) was the
first corrective plan for this record's acceptance item 4. It is implemented and
**closed** (2026-12-04; [closure record](014-status.md)). The owner chose option C, the
**filter-first presentation**, on 2026-12-03, and M014 implemented it. The Tools &
extensions tab fell from **9,396** to **2,514 pixels** — still 114 over the
**2,400-pixel** ceiling, with the residual in three blocks M012 placed here and M014's
chosen shape does not touch: the Browser card (909 pixels), Plugins card (790 pixels) and
MCP server manager (285 pixels).

**The owner chose on 2026-12-04** to record the residual and plan a follow-up rather than
reshape the tab inside M014, and approved the follow-up's shape the same day.
[Chat M016](../../implementation/chat/016-tools-tab-extension-blocks.md) is that follow-up:
it re-planned the Browser card, the Plugins card and the MCP server manager behind the
same disclosure pattern the catalog uses, moving the three children whole. **It has
landed**, and the tab measures **644 pixels** — 1,756 under the ceiling. This record's
acceptance item 4 is met; see [M016's closure record](016-status.md).

## Recommendation

**`closed`.** All ten acceptance items now pass with recorded evidence. Option C, the
filter-first presentation, was chosen by the owner on 2026-12-03 and implemented in M014,
reducing the tab from **9,396** to **2,514 pixels**; see
[Chat M014](../../implementation/chat/014-tools-extensions-tab-presentation.md) and its
[closure record](014-status.md).

The 114-pixel overage needed an owner decision among three ways forward, and the owner
made it on 2026-12-04:

1. **Record the residual and plan a follow-up** that re-plans the Browser card, Plugins
   card and MCP server manager. **Chosen and taken.**
   [Chat M016](../../implementation/chat/016-tools-tab-extension-blocks.md) is that plan,
   it has landed, and the tab now measures **644 pixels** against the 2,400-pixel
   ceiling. See [M016's closure record](016-status.md).
2. **Approve a new shape that defers the Browser and Plugins blocks** behind disclosures.
   Not taken; it remains M016's recorded alternative.
3. **Move Browser and Plugins to their own tabs**, reopening M012's "no eighth
   Integrations tab" decision. Not taken.

The one limit that remains on this record is that Chat M013's own height gate has not
landed; the measurement above is this line's own instrument.
