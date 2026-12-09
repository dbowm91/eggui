# Chat M024 — The Space page must not bury the page it opened

Status: **implemented and closed** (2026-12-09,
[closure record](../../closure/chat/024-status.md)). Corrective plan. The implementation is
committed at `c9a9ab6` on `feat/reconcile-agent-web-memory-20261122` (base `1a1bdfd`). No
schema, no API, no event, no export change.

**Superseded in part by [Chat M025](025-space-reading-order-and-scroll.md)** (2026-12-09): the
correction below used a CSS `order` rule, which moves a flex child on the screen and leaves the
document alone, so the panels came first in the document and last on the screen; and the Space page
had no scroll area of its own, so the panels this correction moved below the fold were
unreachable. M025 makes the document follow the screen at every width and gives the page its own
scroll area, so **acceptance item 3 — "the desktop layout above 640 pixels is unchanged" — no
longer holds**: the panels now follow the page at every width. The defect this plan corrected —
the opened page buried below the fold — stays fixed.
Baseline: `1a1bdfd` — the branch tip after the Chat M023 corrective line.

Predecessor: [Chat M023](023-mobile-styling-and-targets.md) (the phone-width styling
milestone, whose evidence capture surfaced this defect).
Process: [planning process](../../003-planning-process.md) §2, §5.

Primary class: layout order of the Space page on a phone.

## 1. Objective

On a phone, opening a Space page pushed the page **below the fold**. The Space page renders
its per-page panels — the refresh controls, the sources and the proposals — in a grid
**above** the tree and the editor. On a phone those three panels stack into one column that
is **713 pixels tall**, taller than the 844-pixel viewport itself. So the moment a page was
open, the tree sat at **970 pixels** and the editor at **1092 pixels**: the page the owner had
just opened was entirely off-screen, and so was the tree they needed to navigate with.

The fix moves the tree and the editor ahead of the per-page panels at 640 pixels and below,
so the page is the first thing the owner sees and the panels follow it.

## 2. Why the original tests missed it

Chat M023's gate measured the Space tree's **width** — that the tree was not squeezed into a
112-pixel rail and that a title was not clipped — and it measured the editor's position
**relative to the tree**. It never asked whether either was **reachable**: the assertions
compared the editor's `y` against the tree's `y`, and both sat far below the viewport, so the
relation between them was correct while the page itself was invisible.

The mobile audit reported **0** documents scrolling sideways and **0** clipped elements, which
is true: nothing overflowed and nothing was cut off. The defect is not overflow and not
clipping — it is **position**. A control can be perfectly rendered at 1092 pixels and still be
unusable, and neither the overflow check nor the clipping check looks at where the content
sits relative to the viewport.

## 3. The measured defect

Measured in a real Chromium at 390x844 against the live instance, with a page open:

| Element | Before | After |
|---|---|---|
| Tree panel | `y = 970`, `112` wide at the pre-M023 rail width | `y = 245`, `369` wide |
| Editor | `y = 1092` | `y = 367`, `260` tall |
| Per-page panels | `y = 244`, `713` tall | `y = 640`, `713` tall |
| Viewport | 844 | 844 |

The panels' height is unchanged; only their **order** changes. The defect predates Chat M023:
the pre-M023 build was measured at the same `y = 970` for the tree, with the tree's width at
112 pixels.

## 4. The correction

One scoped rule inside the existing `@media (max-width: 640px)` block of
`web/src/lib/components/space/SpacePage.svelte`:

```css
.space-content { order: 0; }
.page-living-grid { order: 1; }
```

`.space-page` is a flex column, so `order` places the tree and the editor before the panels.
The rule is inside the phone media query, so the desktop layout is untouched: at 1440 pixels
the panels still come first (`y = 148`), the tree is still 240 pixels wide and the editor 636.

## 5. Files

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/components/space/SpacePage.svelte` | At 640 pixels and below the tree and the editor come before the per-page panels. |
| 2 | `web/e2e/space-phone-order.spec.ts` | New browser gate: the editor must come before the panels and must start inside the first viewport. |

## 6. Work packages

1. Put the tree and the editor before the panels at 640 pixels and below. Independently
   verifiable: the editor's `y` is 367 instead of 1092, and the panels' `y` is 640.
2. Add the browser gate. Independently verifiable: it fails with the correction reverted, at
   `web/e2e/space-phone-order.spec.ts:44`.
3. Re-run the affected gates: `npm run check`, `npm run test`, `npm run build`, the Space
   suites, the M023 gate, and the matched-pair audit.

## 7. Layout semantics

- The panels keep their content, their order among themselves and their own layout. They move
  **after** the page, not anywhere else.
- The tree keeps its own vertical scroll inside the first grid row.
- Above 640 pixels nothing changes: the panels stay above the tree and the editor.

## 8. Migration and compatibility

The correction is presentation only. No schema, no migration, no API, no event and no export
change. Nothing is stored differently and nothing is sent differently.

## 9. Tests

Focused:

- `web/e2e/space-phone-order.spec.ts` — the editor's position relative to the panels, and the
  editor's position relative to the viewport, at 390 pixels with a page open.

Broad: `npm run check`, `npm run test`, `npm run build`, and the browser suites that cover the
surface the correction touches: `space-m001.spec.ts`, `space-m002.spec.ts`,
`space-m003.spec.ts`, `space-m004.spec.ts` and `mobile-styling.spec.ts`.

## 10. Acceptance criteria

1. On a phone with a page open, the editor comes **before** the per-page panels.
2. On a phone with a page open, the editor starts **inside the first viewport**.
3. The desktop layout above 640 pixels is unchanged: the panels come first, and the tree and
   editor keep their widths.
4. The new browser gate fails without the correction.
5. `npm run check`, `npm run test` and `npm run build` pass, and the Space suites and the M023
   gate pass.
6. The matched-pair audit is unchanged apart from the correction, and no route scrolls sideways
   and nothing is clipped.
