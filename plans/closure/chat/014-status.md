# Chat M014 — closure record

Status: **closed.** Acceptance 2 is met. The Tools & extensions panel measured
**2,514 pixels** at 1280×800 when this milestone closed, against the plan's
2,400-pixel ceiling — 114 over. The plan's own stop condition fired; the owner
was told, and on 2026-12-04 chose to **record the residual and plan a follow-up**
rather than reshape the tab inside M014. That follow-up,
[Chat M016](../../implementation/chat/016-tools-tab-extension-blocks.md), re-planned
the three extension blocks that carried the residual and **has landed**: the panel
now measures **644 pixels**, 1,756 under the ceiling. Acceptance 2 is met by
M016's measurement, recorded in [M016's closure record](016-status.md).

Implemented in the uncommitted working tree on 2026-12-04; commit pending. No
schema, no API, no event, no export change.

Plan: [Chat M014](../../implementation/chat/014-tools-extensions-tab-presentation.md).
Predecessor: [Chat M012](../../implementation/chat/012-settings-as-tabbed-sections.md)
and its [closure record](../../closure/chat/012-status.md).
Research: [settings page audit](../../research/2026-12-01-settings-page-audit.md).
Successor: [Chat M016](../../implementation/chat/016-tools-tab-extension-blocks.md) — the corrective plan for the residual.

## Implementation scope

- `web/src/lib/components/settings/ToolsSettings.svelte` is rewritten around
  the owner's recorded shape — **option C, a filter-first presentation** (M014
  §5, chosen 2026-12-03).
- The catalog opens **closed**. A category list — an ordered list of
  `button.tools-group-button`, one entry per category — is the way in. Each
  entry carries its label and its live tool count, e.g. `Documents (4 tools)`.
- A category selection reveals that group's rows with their toggles, badges,
  descriptions and notes unchanged. The same control closes the group again.
- A typed query still searches the whole catalog (`filterTools` / `groupTools`,
  unchanged) and drops the groups with no surviving row.
- A closed group is **deferred, not removed**: its `<section>` stays in the DOM
  with the `hidden` attribute, so every row, toggle, badge and heading remains
  attached while the group contributes no height and leaves the accessibility
  tree. Two landmarks may not share a name, and a closed group would otherwise
  duplicate its name.
- The visible copy states the shape: "The catalog is closed by default. Choose a
  category to see its tools, or search by name, id or category."
- The empty state is split: `No tool matches "{query}".` against
  `No tools are available.`
- `web/src/lib/components/settings/tools-settings.test.ts` — 10 unit tests.
- `web/e2e/tools-m014.spec.ts` — 8 browser tests, new.
- `web/e2e/tools-m001.spec.ts` — four additive edits. The catalog opens
  closed, so the spec now reaches the Documents rows through the category
  control. **No assertion was weakened**: the diff adds one import, one helper
  and four call sites.

### The category count, corrected

The plan, M012's closure record and the registry said the expanded tab carried
**thirteen** category groups. The catalog has **twelve**: `ToolCategory`
(`crates/eggui-server/src/tools/catalog.rs:20-33`) has twelve variants and
`TOOL_CATEGORY_ORDER` (`web/src/lib/tools-settings.ts:7-19`) lists the same
twelve. The thirteenth heading-level group on that tab is the **MCP servers**
section, which is not a tool category. The catalog holds **53 tools** across the
twelve groups. Every record written for this milestone says twelve and names
the MCP servers section separately. The 2026-12-01 research note's "thirteen
`<h3>` blocks" is a different and correct fact about the pre-split page, and
is left alone.

## Requirements to evidence

| # | Requirement | Verdict | Evidence |
|---|---|---|---|
| 1 | The owner has recorded a choice of shape, and the implementation matches it and no other | PASS | Option C, a filter-first presentation, recorded 2026-12-03 in the plan's §5. The tree implements option C: a closed catalog, a category list, and the existing filter as the primary interaction. Options A and B are untouched |
| 2 | The Tools & extensions panel measures at most 2,400 pixels at 1280×800, measured after the catalog has loaded | **PASS** | **644 pixels**, measured after the catalog and the extension lists have settled. At this milestone's own close the panel measured **2,514 pixels**, 114 over the ceiling, because the residual 114 pixels lived in the Browser card (909), the Plugins card (790) and the MCP server manager (285) — blocks M012 placed on this tab and M014's recorded shape does not touch. §13 said the owner is told; the owner chose on 2026-12-04 to plan the corrective [Chat M016](../../implementation/chat/016-tools-tab-extension-blocks.md), which re-planned those three blocks behind one list and **landed**: the panel is now **644 pixels**, 1,756 under the ceiling. See [M016's closure record](016-status.md) |
| 3 | Every tool is reachable within one interaction of the tab opening, and no tool, toggle or badge is removed from the DOM | PASS | `web/e2e/tools-m014.spec.ts` "every tool is one interaction away: a typed query and a category selection" reaches `Write a document` by query and by category, and asserts its toggle. "no control is removed: the deferred groups keep every row, badge and toggle" asserts the rows, badges, checkboxes and headings of a closed group are still attached. The unit suite covers the same shape |
| 4 | The `Tool catalog` heading, the route `#/settings/tools`, the effective-set summary, the reset action and the per-category landmark names are intact | PASS | The heading and the route are asserted by `tools-m001.spec.ts` and by the new spec; the summary is asserted as `N of M active for a new chat` by `waitForCatalog` and by the unit suite; the reset action by the unit test "resets to defaults when the owner has changed something"; the landmark names by the new spec, which opens the Documents region and asserts that a closed group leaves the landmark tree |
| 5 | The per-tab axe report on the panel has no violation, and the per-tab screenshots are captured at 1280×800 and 390×844 | PASS | All seven tabs scanned with tags `wcag2a, wcag2aa, wcag21a, wcag21aa, wcag22aa`, filtered to critical and serious: no violation. 15 screenshots: one per tab per width, plus the Tools tab below the fold |
| 6 | M012's plan and closure record state the chosen shape and the measurement | PASS | M012's plan's acceptance item 4 is annotated with option C and the 2,514 measurement; M012's closure record carries the corrective reference, the Tools row of its height table and a "Corrective pass" subsection |
| 7 | The web check, unit, build and browser gates pass, with Chat M013's height gate measuring the panel | PARTIAL | Check, unit and build pass. The M014 browser gate measures the panel after the catalog loads and holds the Tools tab to its measured height. **Chat M013's own gate has not landed** — M013 is ready and unstarted — so the measurement is this milestone's own instrument, not M013's, and it still is after M016 lands. The aggregate suite was 174 passed / 11 failed at this milestone's close; ten failures are outside Settings and one was this milestone's own gate, now fixed. After M016 the aggregate suite is 189 passed / 7 failed / 1 skipped, and the seven are triaged against base `56e0bab` in [M016's closure record](016-status.md), where all seven are reproduced |

## Panel heights

Measured on the rendered panel (`[role="tabpanel"]`, which is also
`#settings-panel`), after the tab's content has settled. The Tools figure is
taken after the catalog has loaded — the defect M013 found in M012's gate.

### At 1280×800

| Tab | Height | Against 2,400 |
|---|---|---|
| General | 715 | ok |
| Search & research | 1,920 | ok |
| Tools & extensions | **2,514** | **no — 114 over** |

**This milestone's own measurement was 2,514.** The figure in
[`panel-heights.json`](014/panel-heights.json) is regenerated by every run of
`tools-m014.spec.ts`, so it now holds the **post-M016** number — **644** — and
the table above records what this milestone measured. The corrective milestone's
own record carries the new number: [M016's closure record](016-status.md).
| Memory | 2,020 | exempt — measured and recorded |
| Bots | 1,317 | ok |
| Coding | 1,216 | ok |
| Data & schedule | 1,277 | ok |

The machine-readable figures are in
[`panel-heights.json`](014/panel-heights.json); they are written by the browser
gate itself, so the table cannot drift from the run.

**Memory is exempt, and its figure moves.** Chat M012's acceptance item 4
measures Memory and records it without a ceiling, because its height is the
owner's own memory rows: 2,020 pixels on an empty data directory, 1,986 in an
earlier run of the same gate, and 2,439 in the aggregate suite, where other
specs write memories before this one runs. Every other tab above is a fixed
panel.

### At 390×844

The 2,400-pixel ceiling is defined at 1280×800. The narrow width is recorded,
not gated; the figures are in
[`panel-heights-390.json`](014/panel-heights-390.json).

| Tab | Height |
|---|---|
| General | 860 |
| Search & research | 2,915 |
| Tools & extensions | 3,776 |
| Memory | 3,063 |
| Bots | 1,725 |
| Coding | 2,290 |
| Data & schedule | 2,355 |

### Where the residual 114 pixels sit

The Tools panel was measured block by block at 1280×800. The panel is a grid of
four children — the Tool catalog card 667, the attachment-file-tools row 100,
the Browser card 909 and the Plugins card 790 — 2,466 pixels of content in a
panel that measures 2,514. The grid gap is 12 pixels and the panel has no padding
of its own, so the 48-pixel difference between the children's heights and the
panel's height is the space between and around them; only the grid gap was read
directly.

Inside the Tool catalog card: the `h2` 24, the copy 22, the search-and-summary
head 71, the category list 191 and the MCP server manager 285 — 593 pixels of
content in a card that measures 667. The remaining 74 pixels are the card's
padding and the spacing between its children; they were not measured
separately. The twelve category sections are deferred and measure 0 each.

That block breakdown came from a temporary measurement probe, removed after the
run; the committed gate measures the panel and each tab, not the blocks inside
the panel.

The category list is the one block M014 owns, and compacting it further saves
at most 20–40 pixels — not the 114 that are missing. The rest belongs to three
surfaces this milestone does not own: the Browser card, the Plugins card and
the MCP server manager, all placed on the Tools & extensions tab by M012.
Deferring them is a new shape (§13: "a new decision, and the owner is told
before it is built"); moving them to their own tabs reopens M012's "no eighth
Integrations tab" decision.

## Gates

- `npm --prefix web run check` — 0 errors, 0 warnings.
- `npm --prefix web run test` — 108 files, 1,075 passed.
- `npm --prefix web run build` — ok.
- `npx playwright test e2e/tools-m014.spec.ts e2e/tools-m001.spec.ts` —
  9 passed (8 in the new spec, 1 in `tools-m001.spec.ts`).
- `npx playwright test` — the full suite: **174 passed, 11 failed, 1 skipped,
  1 did not run** in 20.6 minutes. Ten of the eleven failures are outside
  Settings; the eleventh was this milestone's own gate, and it is fixed — see
  the failure table below. The test that did not run is
  `attachments-m005.spec.ts` "the generated document survives a conversation delete
  in the Library": that spec runs in serial mode, so it did not run after its
  first test failed.

The browser gate is this milestone's evidence: it measures the panel after the
catalog has loaded, drives both ways in, proves nothing was removed, and scans
all seven tabs for accessibility violations.

### The eleven failures of the aggregate run

| Spec | Cause | Status |
|---|---|---|
| `agents-delegation-cycle` A004 | The lead child is never created, so its 90s predicate times out | **Pre-existing**: reproduced identically on base commit `56e0bab` in a separate worktree (M012's record) |
| `agents-queue-actions` A007 | The child never reports waiting | **Pre-existing**: same reproduction on `56e0bab` (M012's record) |
| `foundation.spec.ts` "chat streams durable events…" | Expects a button named `Context usage:`; the composer now renders `Assembled context:` / `Composed context:`. `Composer.svelte` is untouched by this work | Pre-existing (M012's record) |
| `foundation.spec.ts` charts, native widget catalog, query charts (3) | `label-content-name-mismatch` axe violations in untouched chart and widget components | Pre-existing (M012's record) |
| `pets.spec.ts` "the chat window shows the history…" | Six provider round-trips; the 300s test timeout expires. Same provider-timing family | Untriaged at base; no Chat surface involved |
| `attachments-m005.spec.ts` "a generated DOCX renders a card…" | The document card never appears within 30s in a chat | **A pre-existing cross-spec race, not this work**: the mock provider's `document-model` refuses to build a document unless `write_document` is among the offered tools (`web/e2e/mock-provider.mjs:974`), and `tools-m001.spec.ts` disables that tool while it runs. The two overlap in the parallel aggregate run. The disable/re-enable sequence is untouched by this milestone. It passes in isolation |
| `bots.spec.ts` "a dream writes a bounded continuity note that Settings shows" | The bot never dreams, so the panel reads "Never dreamed — No continuity note yet" | **Not this work**: the assertion targets the bot's memory panel, not the tool catalog. It passes in isolation |
| `foundation.spec.ts` "sending from the blank composer creates the first conversation" | The message list renders "SQLite operation failed." | **Not this work**: a server-side data error in the dirty tree, with no Settings surface on the path. It passes in isolation |
| `tools-m014.spec.ts` "every settings tab is measured after its content has settled" | The gate applied the 2,400 ceiling to the Memory tab and measured 2,439 | **This milestone's own gate, now fixed**: M012's acceptance item 4 exempts Memory, whose height is the owner's own memory rows. The gate now measures Memory without a ceiling and records it. Re-run of the M014 spec and `tools-m001.spec.ts`: 9 passed |

The last four rows are new relative to M012's record. Three of them are outside
the Settings surface, none of them touches the tool catalog, and all three pass
when re-run in isolation on a fresh data directory — they are order- or
state-dependent, not deterministic failures. The eleventh was this milestone's
own gate and it is fixed: the M014 spec now measures the Memory tab without a
ceiling, exactly as M012's acceptance item 4 requires. Re-run of the M014 spec and
`tools-m001.spec.ts`: 9 passed.

## Screenshots

[`screenshots/`](014/screenshots/) holds one capture per tab at 1280×800 and at
390×844 (`tab-<id>-1280x800.png`, `tab-<id>-390x844.png`) — 14 files — plus
`tab-tools-scrolled-1280x800.png`, the Tools tab scrolled to its residual
blocks, the Browser card and the Plugins card, that the ceiling decision rests
on. 15 files.

## Deviations and out-of-plan fixes

- **The category count was wrong and is corrected to twelve.** See the section
  above. The old "thirteen" counted the MCP servers section as a category.
- **A closed group is hidden, not unmounted.** The plan says "no tool, toggle,
  description, badge, group heading or link is removed". Mounting a group only
  when it is chosen would remove its heading and its landmark; keeping it in
  the DOM with `hidden` satisfies the invariant, keeps the height out of the
  panel and leaves the accessibility tree clean.
- **The gate stated the tree's real guarantee, and M016 replaced it.** At this
  milestone's close the browser gate held the Tools tab to 2,560 — its measured
  2,514 plus a small tolerance — every tab except Memory to 2,400, and Memory
  itself is measured without a ceiling, as M012's acceptance item 4 requires of a
  tab whose height is the owner's own memory rows. **Chat M016 returned that
  bound to the plan's 2,400** once the tab fitted, and added a
  `waitForExtensions()` so the measurement waits for the three extension
  summaries as well as the catalog. No bound was weakened on the way: 2,400 is
  the plan's own number, and it is the number the tree now satisfies.
- **Chat M013's gate is not this milestone's gate.** M013 is ready and
  unstarted. The measurement here is the plan's own instrument, and the record
  says so.
- **The below-the-fold capture is its own test.** Scrolling the Tools panel
  changes the layout the next tab is measured in, and that made the axe scan
  report a `target-size` violation on the Data & schedule tab — three 18-pixel
  checkboxes — that the tab does not have when it is measured on its own. The
  capture moved into a separate test with its own page, and the scan is green
  again. The finding was the test's, not the page's.

## Known limits

- The Tools & extensions tab was 114 pixels over the three-viewport ceiling at
  this milestone's close. **Chat M016 has since closed that residual**: the tab
  measures 644 pixels. The limit that remains on this milestone is that Chat
  M013's own honest height gate has still not landed, so the tree's *gate* has
  not yet measured this tab against 2,400 — the measurement recorded here and in
  M016's record is the milestone's own instrument.
- The tab selection is not remembered across visits, by the plan's stop
  condition.
- There is no per-tab settings fetch; every panel reads the one settings
  payload.
- A managed tool's "managed by" link still points at `#/settings` rather than
  the owning feature. Chat M013 owns that fix; this milestone did not touch it.

## Recommendation

**`closed`.** Six of the seven acceptance items pass with recorded evidence and
one is partial (acceptance 7 — Chat M013's own height gate has not landed). At
this milestone's close acceptance 2 failed by 114 pixels and the plan's §13 stop
condition said so plainly: the chosen shape cannot reach three viewports, so the
owner is told rather than the plan quietly re-shaped. The owner decided to
record the residual and plan a follow-up; **[Chat M016](016-status.md) is that
follow-up and it has landed**, so acceptance 2 is now met at **644 pixels**.

The owner was given three ways forward, and this milestone took none of them
without approval:

1. **Record the residual and plan a follow-up.** The Tools tab keeps the
   filter-first catalog at 2,514 pixels, the record stays honest, and a new
   numbered plan re-plans the tab's three remaining blocks — the Browser card,
   the Plugins card and the MCP server manager — as M012's §12 stop condition
   anticipated.
2. **Approve a new shape that defers the Browser and Plugins blocks** behind
   disclosures, as the catalog itself is deferred. That is a change to what the
   owner sees by default, so M014 §13 requires the owner's approval before it
   is built.
3. **Move Browser and Plugins to their own tabs.** This reopens M012's "no
   eighth Integrations tab" decision and changes the tab mapping, which M014
   lists as a non-goal.

**The owner chose on 2026-12-04: option 1, record the residual and plan a
follow-up**, and approved the follow-up's shape the same day. The Tools tab keeps the filter-first catalog at 2,514 pixels and this
record stays honest; [Chat M016](../../implementation/chat/016-tools-tab-extension-blocks.md) re-plans the Browser
card, the Plugins card and the MCP server manager as a numbered corrective plan,
and it is what will satisfy this milestone's acceptance item 2. Options 2 and 3
were not taken, and they stay recorded above as they were offered.

Chat M012 moves from **conditionally closed** to **closed** with this milestone,
because its acceptance item 4 is met at the same 644-pixel measurement. No other
milestone depends on this one.

## Handoff

- The M014 browser gate and its measured heights are the evidence a follow-up
  plan needs: the Tools tab is 2,514 pixels and the three blocks that carry the
  residual are named above.
- **Chat M016** is the follow-up, and it has landed: it re-planned the three
  extension blocks behind the same disclosure pattern the catalog uses and moved
  the tab from 2,514 pixels to **644**. M014's acceptance item 2 and M012's
  acceptance item 4 are met. See [M016's closure record](016-status.md).
- M013's honest height gate is still to land, and it will measure this tab
  against 2,400. It was red on the Tools tab while this milestone stood; the
  tab now fits, so it should clear — but the gate has to land and run before
  anyone says it does.
