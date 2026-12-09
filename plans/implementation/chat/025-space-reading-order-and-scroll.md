# Chat M025 — The Space page must be read in the order it is drawn

Status: **implemented and closed** (2026-12-09,
[closure record](../../closure/chat/025-status.md)). Corrective plan. The implementation is
committed at `c05a8c4` on `feat/reconcile-agent-web-memory-20261122` (base `fd0d44e`). No
schema, no API, no event, no export change.
Baseline: `fd0d44e` — the branch tip after the Chat M024 corrective line.

Predecessor: [Chat M024](024-space-phone-panel-order.md) (the phone panel-order milestone,
whose correction introduced this defect).
Process: [planning process](../../003-planning-process.md) §2, §5.

Primary class: the reading order and the reachability of the Space page.

## 1. Objective

Chat M024 put the tree and the editor ahead of the page's per-page panels on a phone with a
CSS `order` rule. `order` moves a flex child on the screen and leaves the document alone, so
the panels came **first in the document** and **last on the screen**: a keyboard or
screen-reader user reached the refresh controls, the sources and the proposals **before** the
page they had just opened.

The same correction left the panels below a fold that could not be crossed. The Space page had
no scroll area of its own and its parent clips, so on a phone the panels ended at **1353
pixels** in an **844**-pixel viewport: the bottom **509 pixels** of them were not merely below
the fold, they were **unreachable**.

The fix makes the document follow the screen at every width — the page content, then the
panels — and gives the Space page its own scroll area, the way the other tab pages own
theirs.

## 2. Why the original tests missed it

Chat M024's gate compared the editor's `y` with the panels' `y`, and with the viewport. Both
checks pass when the **visual** order is right. Nothing asked where the panels sit **in the
document**, and nothing asked whether they could be reached at all.

The audit that Chat M023 and Chat M024 both cite reports overflow, clipping and target size.
A page whose overflow is clipped by an ancestor with `overflow: hidden` is none of the first
two: the elements are rendered, nothing scrolls sideways, and nothing is cut off — and the
lower half of the page is still out of reach.

## 3. The measured defect

Measured in a real Chromium against the live instance, with a page open:

| Measurement | Before | After |
|---|---|---|
| Panels' place in the document | before the page content (DOM index 14 against 22) | after it |
| Focus order | the panels first, the page last | the page first, the panels last |
| The Space page's scroll area | none: a wheel gesture over the heading leaves `scrollTop` at 0 | 300 pixels at 390, 171 at 768, 29 at 1440 |
| Panels' bottom at 390x844 | 1353 — 509 pixels unreachable | 835 — on screen at the bottom of the page |

The visual order on a phone is unchanged by this correction: the tree still starts at **245**,
the editor at **367** and the panels at **640**.

## 4. The correction

Three changes in `web/src/lib/components/space/SpacePage.svelte`:

1. The per-page panels block moves **after** the `.space-content` block in the document, and
   the `order` rules come out of the `max-width: 640px` query. The document now follows the
   screen at every width.
2. `.space-page` gains `flex: 1; overflow-y: auto; overflow-x: hidden`, so the page owns its
   scrolling the way `.agents-page`, `.library-page`, `.scheduled-page` and `.group-board` do.
3. The two proposal callbacks return the promise their prop declares: `onApply` and
   `onReject` are typed `=> Promise<boolean>`, and the `void` operator made them
   `undefined`.

## 5. Files

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/components/space/SpacePage.svelte` | The panels follow the page in the document at every width; the page owns its scroll area; the two proposal callbacks return their promise. |
| 2 | `web/e2e/space-reading-order.spec.ts` | New browser gate: the document must follow the screen, and the panels below the fold must be reachable. |

## 6. Work packages

1. Put the panels after the page content in the document and drop the `order` rules.
   Independently verifiable: the page content precedes the panels in the document at 1440,
   1200, 1000, 900, 768, 700, 641, 412 and 390 pixels.
2. Give the Space page its own scroll area. Independently verifiable: a wheel gesture over
   the Space heading scrolls the page, and at the bottom of the page the panels are on
   screen.
3. Add the browser gate. Independently verifiable: it fails with the correction reverted, at
   `web/e2e/space-reading-order.spec.ts:59` and `:97`.
4. Re-run the affected gates: `npm run check`, `npm run test`, `npm run build`, the Space
   suites, the M023 and M024 gates, and the matched-pair audit.

## 7. Layout semantics

- The panels keep their content, their order among themselves and their own layout. They move
  **after** the page, not anywhere else.
- The panels now follow the page at **every** width, not only on a phone. Above 640 pixels they
  used to come first, so Chat M024's acceptance item 3 — "the desktop layout above 640 pixels
  is unchanged" — is **superseded** by this milestone.
- The tree keeps its own vertical scroll inside the first grid row.
- The Space page scrolls as a whole. The editor's own scroller still owns the editor.
- On a phone the page the owner opened still comes first: the tree at **245** and the editor
  at **367**, both above the fold.

## 8. Migration and compatibility

The correction is presentation only. No schema, no migration, no API, no event and no export
change. Nothing is stored differently and nothing is sent differently.

## 9. Tests

Focused:

- `web/e2e/space-reading-order.spec.ts` — the document order against the drawn order at 1440
  and 390 pixels, and the page's own scroll area and the panels' reachability at 390 pixels.

Broad: `npm run check`, `npm run test`, `npm run build`, and the browser suites that cover the
surface the correction touches: `space-m001.spec.ts`, `space-m002.spec.ts`,
`space-m003.spec.ts`, `space-m004.spec.ts`, `space-phone-order.spec.ts` and
`mobile-styling.spec.ts`.

## 10. Acceptance criteria

1. The page content precedes the panels in the document at every width.
2. The panels are focused after the page content, not before it.
3. The Space page owns a scroll area, and a wheel gesture over its heading scrolls it.
4. The panels are reachable: at the bottom of the page they are on screen.
5. On a phone the tree and the editor stay above the fold.
6. The new browser gate fails without the correction.
7. `npm run check`, `npm run test` and `npm run build` pass, and the Space suites and the M023
   and M024 gates pass.
8. The matched-pair audit is unchanged.
