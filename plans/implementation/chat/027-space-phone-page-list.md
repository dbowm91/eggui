# Chat M027 — A phone must be able to reach every page

Status: **implemented and closed** (2026-12-09,
[closure record](../../closure/chat/027-status.md)). Corrective plan, raised by the owner on
2026-12-09. The implementation is committed on `feat/reconcile-agent-web-memory-20261122`
at `d726938`.
No schema, no API, no event, no export change.

Owner instruction (2026-12-09): *'rework the mobile view for pages - it's very jumbled
together and you can only see 2 pages listed there out of 17 which is a large usability issue
to select a page for a user.'*

Process: [planning process](../../003-planning-process.md) §2, §5.

Primary class: the phone layout of the Space page's page list.

## 1. Objective

The Space page put the page tree in a strip above the editor. On a phone that strip was
**122 pixels** tall: it showed two or three rows out of seventeen, and the row below them was
cut in half. Choosing a page on a phone meant scrolling a thumbnail.

The correction takes the tree out of the phone's page flow. A **Pages** control takes the
strip's place, and it opens the page list as a **full-screen sheet** that holds every page,
with the tree's own hierarchy, its keyboard handling and its current-page marker.

## 2. The measured defect

Measured in a real Chromium against the live instance at 390 by 844:

| Measurement | Before | After |
|---|---|---|
| The tree panel's height on a phone | **122** pixels | the panel is not in the phone's flow |
| The pages a phone could show | 3 of 7 in the live instance; the owner saw 2 of 17 | **17 of 17**, all of them listed in the sheet |
| The page list's own height | — | 611 pixels for 17 rows, with no scrolling needed |
| The sheet's size | — | the whole phone: 390 by 844 |
| The editor on a phone | below a 122-pixel strip | in the strip's place, the page the owner opened starts where the strip was |

The desktop is untouched: the tree keeps its column, and the phone's control is not in the
layout above 640 pixels.

## 3. Why the original tests missed it

Chat M023's gate asked the tree to be **wider** than 300 pixels on a phone, and it was 369.
It never asked how **tall** the tree was, or how many pages it could show. A strip that is
full width and 122 pixels tall passes every width check and still shows two rows.

Chat M024 and Chat M025 measured the editor and the per-page panels against the fold. The
tree was never measured against the list it stands for.

The audit reports overflow, clipping and target size. A tree that is 122 pixels tall and
scrolls inside itself is none of the first two: nothing is cut off and nothing scrolls
sideways. The rows are simply not on the screen.

The list's deadness was missed as well. Nothing in the suite clicked a row inside a modal
dialog, so the body scroll lock's `pointer-events: none` went unnoticed. The first draft of
the new gate drove the tree from the keyboard, and the tap case surfaced as a Playwright
click timeout that read like a harness problem rather than a defect in the surface.

## 4. The correction

Four changes:

1. `web/src/lib/components/space/PageListDialog.svelte` — a new sheet, built on the app's
   own `bits-ui` dialog, that holds the page list. It fills the phone at 640 pixels and
   below, and it is a centred dialog above it.
2. `web/src/lib/components/space/SpacePage.svelte` — a **Pages** control, 44 pixels tall,
   that carries the page count, plus the sheet itself. At 640 pixels and below the inline tree
   panel is hidden and the editor takes the row the strip used to take.
3. `web/src/lib/components/space/PageTree.svelte` — the tree takes an optional label, so the
   sheet's tree is `All pages` and the column's tree stays `Page tree`: two landmarks, two
   names.
4. `web/src/lib/components/space/PageTree.svelte` — the tree's roving `tabindex` is fixed.
   It compared the first row with `roots[0]`, and `spaceState.tree` is a getter that builds a
   new array on every read, so the comparison never matched: with no page open, **no row in
   the tree was in the tab order at all**, on the phone and on the desktop — measured: 0 rows
   carried `tabindex="0"` before, 1 after. The rule now uses the row's index.
5. `web/src/lib/components/space/PageListDialog.svelte` — the sheet opts out of the body
   scroll lock with `preventScroll={false}`, the way every other dialog in the app does.
   Without it `bits-ui` sets `pointer-events: none` on `<body>` while a modal is open, and
   because the sheet renders in place rather than through a portal it inherited the value:
   **the rows were drawn and dead to the finger**.

## 5. Files

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/components/space/PageListDialog.svelte` | New: the phone's full-screen page list. |
| 2 | `web/src/lib/components/space/SpacePage.svelte` | The **Pages** control, the sheet, and the phone layout without the strip. |
| 3 | `web/src/lib/components/space/PageTree.svelte` | An optional label, and a roving `tabindex` that lands on a row. |
| 4 | `web/e2e/space-phone-pages.spec.ts` | New browser gate: every page is listed and reachable on a phone, the sheet works from the keyboard, and the desktop keeps its column. |
| 5 | `web/e2e/mobile-styling.spec.ts` | The Space case now measures the phone's page list. |
| 6 | `web/e2e/space-phone-order.spec.ts` | The phone precondition is the **Pages** control. |
| 7 | `web/e2e/space-reading-order.spec.ts` | The phone precondition is the **Pages** control. |

## 6. Work packages

1. Build the sheet and the control. Independently verifiable: the sheet lists every seeded
   page and the editor starts where the strip was.
2. Hide the inline tree on a phone and keep it in the column above 640 pixels.
   Independently verifiable: at 641, 1000 and 1440 pixels the tree panel is visible and the
   control is not in the layout.
3. Fix the roving `tabindex`. Independently verifiable: `Tab` reaches the tree, the arrow
   keys move inside it, `Enter` opens the page and `Escape` closes the sheet.
4. Add the browser gate and correct the three gates that assumed the strip. Independently
   verifiable: the new gate fails with the correction reverted.
5. Re-run the affected gates: `npm run check`, `npm run test`, `npm run build`, the Space
   suites, the M023, M024 and M025 gates, and the matched-pair audit.

## 7. Layout semantics

- The phone's page flow is: the header, the toolbar, the **Pages** control, the editor, the
  per-page panels. The strip is gone.
- The sheet holds the whole phone, so every page is one scroll away and the current page is
  marked.
- The desktop is unchanged: the tree keeps its column, the editor and the details keep
  theirs, and the panels still follow the page content in the document.
- The tree's keyboard handling is unchanged: the roving `tabindex`, the arrow keys, `Home`,
  `End`, `Enter` and `Space`.

## 8. Migration and compatibility

The correction is presentation only. No schema, no migration, no API, no event and no export
change. Nothing is stored differently and nothing is sent differently.

## 9. Tests

Focused: `web/e2e/space-phone-pages.spec.ts` — every seeded page is listed and reachable in
the sheet, **a tap on a row opens the page** and the page behind the list stays reachable,
the sheet works from the keyboard alone, the editor takes the room the strip used to take,
and the desktop keeps the tree in its column.

Broad: `npm run check`, `npm run test`, `npm run build`, and the browser suites that cover
the surface: `space-m001`–`space-m004`, `space-phone-order`, `space-reading-order`,
`mobile-styling`, `settings-mobile`, `tasks`, `sidebar`, `ui-milestones`, `foundation`,
`scheduled` and `library`.

## 10. Acceptance criteria

1. A phone lists every page, and every one of them can be reached.
2. The page list takes the whole phone.
3. The page the owner opened starts where the strip used to be.
4. The sheet works from the keyboard alone: `Tab` reaches it, the arrow keys move inside it,
   `Enter` opens the page, `Escape` closes it, and the focus comes back to the control.
5. The desktop keeps the tree in its column, and the phone's control stays out of the
   desktop layout.
6. The tree's rows are in the tab order when no page is open.
7. The new browser gate fails without the correction.
8. `npm run check`, `npm run test` and `npm run build` pass, and the Space suites and the
   M023, M024 and M025 gates pass.
9. A tap on a row in the list opens that page, and the page behind the list is not left with
   `pointer-events: none` while the list is open.
10. The list scrolls under a real touch gesture, not only under a wheel.
