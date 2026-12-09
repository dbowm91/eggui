# Chat M024 — The Space page must not bury the page it opened

Status: **closed**. On a phone, opening a Space page pushed the page below the fold: the tree
sat at 970 pixels and the editor at 1092 pixels in an 844-pixel viewport. The correction moves
the tree and the editor ahead of the page's per-page panels at 640 pixels and below, so the
editor starts at 367 pixels. The layout above 640 pixels is unchanged, the matched-pair audit
is byte-for-byte identical before and after, and no control is left under WCAG 2.5.8's
24-pixel AA minimum.

**Correction (2026-12-09, [Chat M025](../../implementation/chat/025-space-reading-order-and-scroll.md)).**
Two claims in this record are superseded by Chat M025: the requirement "the desktop layout is
unchanged above 640 pixels" and the known risk "the correction is scoped to the phone". The
correction below used a CSS `order` rule, which moves a flex child on the screen and leaves the
document alone, so a keyboard or screen-reader user reached the panels before the page they had
just opened; and the Space page had no scroll area of its own and its parent clips, so the panels
this correction moved below the fold ended at 1353 pixels in an 844-pixel viewport — the bottom
509 pixels of them were unreachable. Chat M025 makes the document follow the screen at every width
and gives the page its own scroll area; the phone order is unchanged, with the tree still at 245 and
the editor at 367. The measurements and the gates recorded here were taken against the source as
it stood at `c9a9ab6` and remain true of it; the correction is `c05a8c4`.

**Correction (2026-12-09, [Chat M027](../../implementation/chat/027-space-phone-page-list.md)).**
The phone layout this record measured has changed again, because the page tree no longer sits in the
phone's flow. The 122-pixel strip above the editor could hold two or three of seventeen pages, so
Chat M027 took the tree out of the phone's layout and replaced it with a **Pages** control that
opens the list as a full-screen sheet. The editor now starts at **262** pixels rather than the 367
this record measured, and the tree rows are no longer beside it on a phone. The desktop layout, the
document order and the panels' own measurements are unchanged.

Owner instruction (2026-12-09): *'work on refining the frontend styling and verifying mobile
optimization. use web browser tool as you go for iteration and improvement. design needs to stay
clean and usable, don't add verbosity where it's not needed.'*

Plan: [the M024 plan](../../implementation/chat/024-space-phone-panel-order.md).

Implementation commit: `c9a9ab6` (`fix(web): keep the Space tree and editor above the fold on a
phone (M024)`), on branch `feat/reconcile-agent-web-memory-20261122` (base `1a1bdfd`). The
branch has no upstream, so nothing was pushed.

## What changed

Two files. The server, the store, the schema, the API, the events and the export format are
untouched.

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/components/space/SpacePage.svelte` | At 640 pixels and below the tree and the editor come before the per-page panels. |
| 2 | `web/e2e/space-phone-order.spec.ts` | New browser gate: the editor must come before the panels and must start inside the first viewport. |

## The defect

The Space page renders its per-page panels — the refresh controls, the sources and the
proposals — in a grid **above** the tree and the editor. On a phone those three panels stack
into one column that measures **713 pixels**, taller than the 844-pixel viewport itself. So the
moment a page was open, the tree sat at **970 pixels** and the editor at **1092 pixels**: the
page the owner had just opened was entirely off-screen, and so was the tree they needed to
navigate with.

Measured in a real Chromium at 390x844 against the live instance, with a page open:

| Element | Before | After |
|---|---|---|
| Tree panel | `y = 970`, 112 wide | `y = 245`, 369 wide |
| Editor | `y = 1092` | `y = 367`, 260 tall |
| Per-page panels | `y = 244`, 713 tall | `y = 640`, 713 tall |
| Viewport | 844 | 844 |

The panels' height is unchanged; only their **order** changes. The defect **predates Chat
M023**: the pre-M023 build was measured at the same `y = 970` for the tree, with the tree's
width at 112 pixels, so stacking the tree above the editor in M023 did not create it and did
not cure it.

## Why the original tests missed it

Chat M023's gate measured the Space tree's **width** — that the tree was not squeezed into a
112-pixel rail and that a title was not clipped — and it measured the editor's position
**relative to the tree**. It never asked whether either was **reachable**: the assertion
compared the editor's `y` against the tree's `y`, and both sat far below the viewport, so the
relation between them was correct while the page itself was invisible.

The mobile audit reported **0** documents scrolling sideways and **0** clipped elements, which
is true: nothing overflowed and nothing was cut off. The defect is neither overflow nor
clipping — it is **position**. A control can be rendered perfectly at 1092 pixels and still be
unusable, and neither the overflow check nor the clipping check looks at where the content
sits relative to the viewport.

## Requirements and evidence

| Requirement | Evidence | Status |
|---|---|---|
| The editor comes before the per-page panels on a phone | The gate asserts the editor's `y` is less than the panels' `y` (`web/e2e/space-phone-order.spec.ts:44`); measured 367 against 640. | Implemented |
| The editor starts inside the first viewport | The gate asserts `editor.y + editor.height <= 844` (`web/e2e/space-phone-order.spec.ts:50`); measured 367 + 260 = 627. | Implemented |
| The tree is reachable too | The tree measures `y = 245`, 369 wide, above the fold. | Implemented |
| The panels keep their content and their own layout | The panels measure the same 713 pixels tall before and after; only their `y` moves from 244 to 640. | Implemented |
| The desktop layout is unchanged above 640 pixels | Measured at 1440, 900 and 641 pixels: the panels come first at every width (`y = 148`, `196`, `235`), and the tree is 240 and 192 wide with the editor 636 and 674. | Passed |
| The new gate fails without the correction | With the source reverted and the bundle rebuilt, the gate fails at `space-phone-order.spec.ts:44` — the editor's `y` is 582.9 against the panels' -265 — `target/e2e-m024-nofix.log`, exit 1. | Proven |
| The Space suites and the M023 gate still pass | The targeted browser set is 6 files and 13 tests, all passed — `target/e2e-m024-targeted.log`. | Passed |
| The web unit gates pass | `npm run check` reports 0 errors and 0 warnings; `npm run test` reports 131 files and 1205 tests passed; `npm run build` exits 0. | Passed |
| The matched-pair audit is unchanged | The audit was run back to back on the same instance, before and after the correction: **identical**, 217 findings, 0 clipped, 0 sideways scroll — `target/audit-m024-before.txt` and `target/audit-m024-after.txt`. | Passed |
| No control is under the AA minimum | The audit re-run with **unrounded** heights reports **0** standalone targets under 24 pixels; the only two sub-24-pixel controls are inline links inside running text, which WCAG 2.5.8 exempts — `target/audit-fractional-m024.txt`. | Passed |

## Exact commands and results

```sh
cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH

# The web unit gates.
npm run check
npm run test
npm run build

# The new gate, with the correction and without it.
EGGUI_E2E_PORT=4690 EGGUI_MOCK_PROVIDER_PORT=4691 EGGUI_WIDGET_PORT=4692 \
EGGUI_FIXTURE_PLUGIN_PORT=4693 EGGUI_E2E_DATA_DIR=target/e2e-data-m024 \
EGGUI_E2E_CONFIG_DIR=target/e2e-config-m024 \
npx playwright test space-phone-order.spec.ts mobile-styling.spec.ts \
  space-m001.spec.ts space-m002.spec.ts space-m003.spec.ts space-m004.spec.ts --reporter=list

# The matched-pair audit, before and after, on one instance.
node target/mobile-audit.mjs > target/audit-m024-before.txt
node target/mobile-audit.mjs > target/audit-m024-after.txt
diff target/audit-m024-before.txt target/audit-m024-after.txt

# The audit with unrounded heights.
node target/audit-fractional.mjs > target/audit-fractional-m024.txt
```

| Command | Result | Log |
|---|---|---|
| `npm run check` | 0 errors, 0 warnings, exit 0 | `target/gate-webcheck-m024.log` |
| `npm run test` | 131 files, **1205 passed**, exit 0 | `target/gate-webtest-m024.log` |
| `npm run build` | exit 0 | — |
| New gate and the Space suites, with the correction | **13 passed** (39.9s), exit 0 | `target/e2e-m024-targeted.log` |
| New gate, **without** the correction | **1 failed**, exit 1 | `target/e2e-m024-nofix.log` |
| Mobile audit, before the correction | 217 findings, 0 clipped, 0 sideways scroll | `target/audit-m024-before.txt` |
| Mobile audit, after the correction | 217 findings, 0 clipped, 0 sideways scroll | `target/audit-m024-after.txt` |
| The two audits compared | **identical**, no difference | — |
| The audit with unrounded heights | **0** standalone targets under 24 pixels | `target/audit-fractional-m024.txt` |

The 217 findings are the same 211 the Chat M023 audit recorded, plus **six** Space tree items:
the audit's own instance had been given three more pages by the Space probes, which appear as
three extra tree rows at each of the two widths. The **before** and **after** runs in this
milestone were taken back to back on one instance, so that difference is not in the pair — the
pair is identical.

## Browser visual evidence

| Frame | What it shows |
|---|---|
| `plans/closure/chat/024/screenshots/space-open-390.png` | The Space page at 390 pixels with a page open: the `Pages` tree and the page's own title and markdown editor are both in the first viewport, and the per-page panels follow below. |

The desktop view was measured in a real Chromium at 1440, 900 and 641 pixels: the panels come
first at every width, the tree is 240 and 192 pixels wide and the editor 636 and 674. The
correction is inside the `max-width: 640px` query, so nothing above it moves.

## Migration impact

None. The correction is presentation only: no schema, no migration, no API, no event and no
export change. Nothing is stored differently and nothing is sent differently.

## Known risks

- **The panels are now below the page on a phone.** An owner who wants `Refresh now`, the
  sources or the proposals must scroll past the page they are looking at. That is the
  trade: the page is the content and the panels are its management, and before the correction
  the panels were what the owner saw first.
- **The panels still occupy 713 pixels** when reached. They are not made shorter; they are
  only reached later.
- **The tree keeps its own vertical scroll** inside the first grid row, so a long tree scrolls
  within it rather than growing the page.
- **The editor's title is a text input.** At 390 pixels it is 225 pixels wide against a
  272-pixel value, so a long title is cut inside the input's own horizontal scroll and the
  value is intact. This is the input's behaviour, not a clipping defect, and it is unchanged
  by this correction.
- **The correction is scoped to the phone.** Above 640 pixels the panels still come first, so
  the desktop reading order is untouched.

## Recommendation

**closed**. The defect was measured before it was corrected, corrected at its only source, and
covered by a browser gate that fails without the correction. The matched-pair audit is
identical before and after, the desktop layout above 640 pixels is unchanged, the Space
suites and the M023 gate pass, the web unit gates pass (0 errors, 131 files and 1205 tests),
and the audit with unrounded heights confirms that no standalone control is left under the
24-pixel AA minimum.
