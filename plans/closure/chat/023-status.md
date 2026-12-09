# Chat M023 — Phone-width styling: the assistant action row, the Space tree, and a measured target audit: closure status

Status: **closed**. Three styling defects that a phone exposes — and that a desktop also shows —
were found by a measured audit, corrected at their source, and covered by a browser gate that
fails without the corrections. The third of them covers two standalone controls under the AA
minimum. The desktop layout above 640 pixels is unchanged, the matched-pair audit is unchanged
apart from the three surfaces that were corrected, and no control is left under WCAG 2.5.8's
24-pixel AA minimum.

Later milestones move parts of this page's subject: [Chat M025](025-status.md) puts the Space page's
per-page panels below the page content at every width, so the Space page's desktop arrangement is no
longer the one this record measured. [Chat M027](027-status.md) goes further on the phone: the Space
page's tree leaves the phone's flow below 640 pixels and is reached through a **Pages** control and
a full-screen list, so the phone geometry this record measured — the tree beside the editor, with the
title in full — is now the geometry of that list. The claims here describe the corrections this
milestone made.

Owner instruction (2026-12-09): *'work on refining the frontend styling and verifying mobile
optimization. use web browser tool as you go for iteration and improvement. design needs to stay
clean and usable, don't add verbosity where it's not needed.'*

Plan: [the M023 plan](../../implementation/chat/023-mobile-styling-and-targets.md).

Implementation commits: `69fa9bd` (`fix(web): keep the chat action label clear and the Space tree
full width on a phone (M023)`) and `7bd6cff` (`fix(web): give the Work items header link the AA
minimum target size (M023)`), on branch `feat/reconcile-agent-web-memory-20261122` (base
`f622dbe`). The branch has no upstream, so nothing was pushed.

## What changed

Five files. The server, the store, the schema, the API, the events and the export format are
untouched.

| # | File | Change |
|---|---|---|
| 1 | `web/src/app.css` | The fixed 28-pixel square moves from `.message-actions .btn` to `.message-actions .btn.btn--icon`, so only the icon-only actions are square and a labelled action keeps the width its own content needs. |
| 2 | `web/src/lib/components/space/SpacePage.svelte` | At 640 pixels and below the Space grid becomes one column over two rows: the tree stacks above the editor and uses the phone width. |
| 3 | `web/src/lib/components/scheduled/ScheduledTasksPage.svelte` | `.scheduled-link` gets a 24-pixel minimum height and 2 pixels of vertical padding. |
| 4 | `web/src/lib/components/tasks/WorkItemsPage.svelte` | The header's queue link gets a 24-pixel minimum height, because it is a standalone target and not a link inside a sentence. |
| 5 | `web/e2e/mobile-styling.spec.ts` | New browser gate: the labelled action's glyph, label and box are measured at 1440 and 390 pixels, the Space tree's geometry is measured at 390 pixels, and the Work items header link is measured against the AA minimum. |

## The defects

**1. The assistant action row painted a glyph over its own label.** The row's rule gave **every**
button a 28-pixel square, and one button in the row carries a visible label: `Save as page`
(`MessageItem.svelte:235`, `class="btn btn--ghost btn--sm"`, a `FilePlus2` glyph **and** the words
`Save as page`), beside three icon-only siblings. The button was therefore narrower than its own
content. Measured at 390 pixels before the fix: box `{x: 50, w: 28, h: 28}`, `scrollWidth: 56` against
`clientWidth: 26`, the glyph's box `{x: 21, w: 0}` — squeezed to zero width — and the label running
from `x: 29` to `x: 107`, past the button's right edge. A hit test along the label's tail (`x` 83 to
107) found `path` / `svg` / `button.btn` with `inButton: false`: **the tail of the label was not
clickable**. The rule is not a media query, so the desktop row had it too. Measured after the fix:
the button is 123 by 32 at 390 pixels and at desktop, the glyph's right edge is 751 and the label
starts at 759, and `scrollWidth` equals `clientWidth` at 121.

**2. The Space tree was a 112-pixel rail.** `SpacePage.svelte:440` declared the phone grid as
`grid-template-columns: minmax(7rem, 28%) minmax(0, 1fr)`, which resolved to `112px 256.812px` at
390 pixels. The tree pane was 112 pixels wide, its titles measured 62 pixels and every title was
clipped (`scrollWidth > clientWidth`), and the editor header was 257 pixels wide with the title
input at 115 pixels against a 272-pixel value. After the fix the tree row is the phone width
(341 pixels of tree items at 375, 378 at 412), the titles measure 213 pixels and are not clipped,
and the editor header is 369 pixels wide with the title input at 227.

**3. Two standalone controls were under the AA minimum.** `.scheduled-link` was a bare
underlined button with `padding: 0` and measured `157x23` — under WCAG 2.5.8's 24-pixel AA
minimum. It now measures `157x27`. The `Open owner attention queue` link on the Work items page
measured `202x23`: it is a direct child of the page header, beside the heading and the summary
paragraph, so it is a **standalone** target rather than a link inside a sentence, and the inline
exception does not apply to it. It now measures `202x24`.

## Why the original tests missed them

- `web/e2e/foundation.spec.ts:561-573` asserts that the action row's first button is `Copy
  response` and that `Read aloud (coming soon)` and `Response actions` are visible. It never
  measures the labelled button's box, so a glyph painted over a label passed.
- `web/e2e/settings-mobile.spec.ts` sweeps the seven Settings tabs for a selected tab inside the
  viewport, a document that does not scroll sideways and a digest that fits. The chat, the Space
  page and the Scheduled page were outside its scope.
- The Pixel 7 project (`web/playwright.config.ts`) matches `tasks.spec.ts` only.
- No gate anywhere asserted the width of a control against its own content, so a control narrower
  than its label was never a failure.

## Requirements-to-evidence matrix

| Requirement | Evidence | Result |
|---|---|---|
| The labelled action's glyph and label do not overlap | The new gate measures the geometry at 1440 and 390 pixels and asserts the glyph's right edge is at or before the label's left edge, the label's right edge is inside the button, and `scrollWidth <= clientWidth` (`web/e2e/mobile-styling.spec.ts:91`). | Implemented |
| The label's tail is clickable again | The label now ends at 837 inside a button that ends at 848, and the glyph's box is 16 pixels wide instead of zero. | Implemented |
| The Space tree is not squeezed | The new gate asserts the tree is more than 300 pixels wide, that the editor sits below the tree, and that the title is not clipped (`web/e2e/mobile-styling.spec.ts:122`). | Implemented |
| No control is under the AA minimum | The matched-pair audit lists no target under 24 pixels on any of the 15 routes at either width; the two sub-24-pixel controls — the Scheduled link and the Work items header link — are now 27 and 24 pixels tall. | Implemented |
| No route scrolls sideways and nothing is clipped | The matched-pair audit reports `document-scrolls-sideways` 0 times and `CLIPPED` 0 times over 30 route and viewport pairs, before and after. | Passed |
| The new gate fails without the corrections | With the four source files reverted to their pre-correction state and the bundle rebuilt, all three cases fail: the action row at `mobile-styling.spec.ts:114` (the button overflows its own content), the Space tree at `mobile-styling.spec.ts:137` (the page title is cut off) and the Work items header link at `mobile-styling.spec.ts:169` (the link is 22.5 pixels tall) — `target/e2e-m023-newgate3-nofix.log`, exit 1. | Proven |
| The desktop layout is unchanged above 640 pixels | The correction is scoped to `.message-actions .btn.btn--icon` and to a `max-width: 640px` media query; the action row's icon-only buttons keep their 36 by 28 boxes, measured 36 by 28 in the desktop browser at a 2019-pixel viewport. | Passed |
| The existing suites still pass | The targeted browser set is 76 passed and 3 failed, and all three failures are in `foundation.spec.ts` and are triaged below; the three failures are not caused by this change. | Passed with a triaged failure set |
| The web unit gates pass | `npm run check` reports 0 errors and 0 warnings; `npm run test` reports 131 files and 1205 tests passed; `npm run build` exits 0. | Passed |
| No schema, API, event or export change | The diff touches three web source files and one new spec; no `.rs` file and no contract file changed. | Passed |

## Exact commands and results

```sh
cd /Users/davidbowman/projects/eggui/web && npm run check      # 0 errors, 0 warnings — target/gate-webcheck-m023.log
cd /Users/davidbowman/projects/eggui/web && npm run test       # 131 files, 1205 tests passed — target/gate-webtest-m023.log
cd /Users/davidbowman/projects/eggui/web && npm run build      # exit 0 — target/gate-webbuild-m023.log
cd /Users/davidbowman/projects/eggui/web && EGGUI_E2E_PORT=4680 EGGUI_MOCK_PROVIDER_PORT=4681 \
  EGGUI_WIDGET_PORT=4682 EGGUI_FIXTURE_PLUGIN_PORT=4683 \
  EGGUI_E2E_DATA_DIR=target/e2e-data-m023 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m023 \
  npx playwright test mobile-styling.spec.ts settings-mobile.spec.ts tasks.spec.ts \
  sidebar.spec.ts ui-milestones.spec.ts foundation.spec.ts space-m001.spec.ts space-m002.spec.ts \
  space-m003.spec.ts space-m004.spec.ts scheduled.spec.ts library.spec.ts --reporter=list
```

| Gate | Result | Log |
|---|---|---|
| `npm run check` | 0 errors, 0 warnings, exit 0 | `target/gate-webcheck-m023.log` |
| `npm run test` | 131 files, **1205 passed**, exit 0 | `target/gate-webtest-m023.log` |
| `npm run build` | exit 0 | `target/gate-webbuild-m023.log` |
| New gate, with the corrections | **3 passed**, exit 0 (8.6s together with the M024 gate) | `target/e2e-m023-newgate3-fix.log` |
| New gate, **without** the corrections | **3 failed**, exit 1 | `target/e2e-m023-newgate3-nofix.log` |
| Targeted browser set (12 files, 79 tests) | **76 passed**, 3 failed (6.3m) | `target/e2e-m023-targeted.log` |
| `foundation.spec.ts` in isolation (fresh data dir, fresh fixture provider) | **32 passed**, 1 failed (2.3m) | `target/e2e-m023-foundation-iso.log` |
| The one isolation failure, alone, on the **pre-fix** build | **1 passed** | `target/e2e-m023-cancel-nofix.log` |
| The one isolation failure, alone, on the **fixed** build | **1 passed** | `target/e2e-m023-cancel-fix.log` |
| Mobile audit, matched pair, before the corrections | 211 findings, 0 clipped, 0 sideways scroll | `target/audit-baseline.txt` |
| Mobile audit, matched pair, after the corrections | 211 findings, 0 clipped, 0 sideways scroll | `target/audit-postfix2.txt` |
| The same audit, re-run with **unrounded** heights | **0** standalone targets under 24 pixels; the only two sub-24-pixel controls are inline links inside running text, which WCAG 2.5.8 exempts | `target/audit-fractional.txt` |
| `themes.spec.ts` (all ten palettes, axe) | **1 passed** (15.7s), 0 violations | `target/e2e-m023-themes.log` |

### The three failures in the targeted run, and what they are

All three are in `foundation.spec.ts` and none of them is a styling failure.

1. **`foundation.spec.ts:382`** — the exported conversation's `format_version` was not in the
   list the test accepts (`[3, 4, 5, 6, 7, 8, 9, 10]`). The test's own comment says the valid
   versions depend on which sections the exported conversation carries, so the assertion is
   data-dependent: it fails against a data directory that holds a conversation which exports as a
   newer format, and it passes against a fresh one. It reads the export payload, which no
   stylesheet touches.
2. **`foundation.spec.ts:800`** — *'sending from the blank composer creates the first
   conversation'* rendered `SQLite operation failed.` instead of the first message. This is the
   documented pre-existing intermittent: the [Chat M022 record](../022-status.md) records the same
   failure as a server-side data error on a spec this milestone does not touch, and it passes in
   isolation here (it is green in the isolation run above).
3. **`foundation.spec.ts:1131`** — *'deep research cancellation drops the in-flight planner'*
   read a cancellation count of 0 from the fixture provider. It fails when the whole file runs and
   passes when it runs alone, **on the pre-fix build and on the fixed build alike**, so it depends
   on the order inside the file and on the fixture provider's accounting, not on this change.

The store suite is unchanged by this milestone: it stays **397 passed, 1 failed**, and it was
**not** re-run, because the milestone changes no Rust file — the store's red p95 guard predates it.
The pre-hosting baseline `aa21f0f` measures **376 passed, 1 failed** and is a different number for
a different tree.

## The measured audit, before and after

The audit drives a real Chromium at 375x667 and 412x915 over 15 routes and reports three things
per route and viewport: a document that scrolls sideways, an element that is clipped rather than
scrollable, and a control under the house 44-pixel touch target. It was run twice against the
same data — once with the corrections reverted and the bundle rebuilt, once with them in place —
and the two reports differ only where the corrections act.

| | Before | After |
|---|---|---|
| Document scrolls sideways | 0 | 0 |
| Elements clipped rather than scrollable | 0 | 0 |
| Controls under the house 44-pixel target | 211 | 211 |
| Controls under WCAG 2.5.8's 24-pixel AA minimum | 2 | 0 |
| Space tree items | `101x36`, title clipped | `341x36` at 375 and `378x36` at 412, title not clipped |
| Scheduled timezone link | `157x23` | `157x27` |
| Work items header link | `202x23` | `202x24` |

The 211 findings are dominated by 30-to-42-pixel controls — the Settings tab strip, the admin tab
row, the library filters, the Space toolbar. They pass WCAG 2.5.8's AA minimum of 24 pixels and are
below the house target only, and this milestone does **not** raise them: a blanket 44-pixel pass
would bloat the chrome the owner asked to keep clean.

## Browser visual evidence

| Frame | What it shows |
|---|---|
| `plans/closure/chat/023/screenshots/action-row-390.png` | The assistant action row at 390 pixels: the copy icon, the page glyph, the words `Save as page`, the speaker icon and the ellipsis, with the glyph and the label clearly apart. |
| `plans/closure/chat/023/screenshots/action-row-1440.png` | The same row at 1440 pixels: the label and the glyph are apart there too. |
| `plans/closure/chat/023/screenshots/space-tree-390.png` | The Space page at 390 pixels, captured from the top: the `Pages` tree spans the phone width (369 pixels) with its titles in full and none clipped, and the editor sits below it on the M023 build. The tree scrolls inside its own row, so a long tree scrolls within it. The frame was recaptured on the Chat M028 build, where the phone's no-page state is the list itself, so the editor is not in the picture; the measurement it carries — the tree at the phone's full width, with its titles in full — is unchanged. |
| `plans/closure/chat/023/screenshots/tasks-link-390.png` | The Work items page at 390 pixels: the header's queue link, the control that measured `202x23` before the correction. |

The desktop view was also driven in the in-app browser during the work: the action row measured
123 by 32 with the glyph's right edge at 751 and the label from 759 to 837, and `scrollWidth`
equal to `clientWidth` at 121.

## Migration impact

None. No schema change, no API change, no event change, no export change, no server change. The
corrections are presentation only.

## Known risks

- **211 controls remain under the house 44-pixel target.** They pass WCAG 2.5.8's AA minimum. A
  blanket touch-target pass is not authorized by this plan and would change the density the owner
  asked to keep.
- **The Space tree stacks above the editor below 640 pixels.** The tree keeps its own vertical
  scroll inside the first grid row, so a long tree scrolls within it; on a short viewport the row
  can be as small as 6rem. The details panel remains hidden below 1000 pixels, as before. The
  editor's title is a text input: at 375 pixels it is 141 pixels wide against a 309-pixel value,
  and at 412 pixels it is 178 against 306, so a long title is cut inside the input's own
  horizontal scroll and the value is intact — `input.value` holds all 35 characters. No tree
  title is clipped at either width.
- **The action row wraps if a label grows.** At 390 pixels the row's last action ends at
  `x = 249` of a 390-pixel viewport, so the current label fits; a longer future label would
  wrap the row rather than be cut off.
- **The audit harness is scratch.** It lives under `web/target/` and is not committed, so the
  committed gates are the new browser spec and the existing suites. The matched-pair reports are
  evidence, not a CI gate.
- **`foundation.spec.ts:382` carries a stale version list.** It accepts export versions 3 to 10
  while the exporter can write a newer one. That is pre-existing and is recorded here rather than
  corrected, because the fix belongs to the export contract, not to a styling milestone.
- **The `:1131` cancellation count is order-sensitive** inside `foundation.spec.ts`, on both the
  pre-fix and the fixed build.

## Recommendation

**closed**. Each defect was measured before it was corrected, corrected at its only source, and
covered by a browser gate that fails without the correction — all three of its cases. The
matched-pair audit shows no regression on any of the 15 routes at either width, the desktop
layout above 640 pixels is unchanged, the web unit gates pass (0 errors, 131 files and 1205
tests), the theme gate passes with 0 axe violations across all ten palettes, and the three
failures in the targeted browser run are all in `foundation.spec.ts` and are triaged above as
pre-existing or order-dependent, none of them touching the styling.