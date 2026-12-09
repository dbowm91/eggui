# Chat M027 — A phone must be able to reach every page

Status: **closed**. The Space page put the page tree in a strip above the editor. On a phone
that strip was **122 pixels** tall: it showed two or three rows out of seventeen, and the row
below them was cut in half, so choosing a page meant scrolling a thumbnail. The tree now leaves
the phone's page flow entirely. A **Pages** control carries the page count and opens the list as
a **full-screen sheet** that holds every page, with the tree's hierarchy, its keyboard handling
and its current-page marker. Three further defects came with it and are corrected here: the
tree's roving `tabindex` never matched, so with no page open **no row in the tree was in the tab
order at all**; the sheet rendered in place while the body scroll lock set `pointer-events: none`
on `<body>`, so **the rows were drawn and dead to the finger**; and the sheet had to be reachable
by a tap, not only by a keyboard. The desktop is untouched.

Later milestones move parts of this page's subject: [Chat M028](028-status.md) makes the page list
the phone's Space page when no page is open. The **Pages** control and the full-screen sheet are
still there once a page is open, and the desktop is unchanged, but the no-page state is no longer
the editor's empty canvas: the list stands in the page's own flow, with its own count, its own
**New page** action and its own Archived filter. This record's known risk — *'choosing a page takes
two taps'* — is superseded: on a phone the list is on the page, so choosing a page takes one.

Owner instruction (2026-12-09): *'rework the mobile view for pages - it's very jumbled
together and you can only see 2 pages listed there out of 17 which is a large usability issue to
select a page for a user.'*

Plan: [the M027 plan](../../implementation/chat/027-space-phone-page-list.md).

Implementation commit: `d726938` (`fix(web): give the phone a full-screen page list (M027)`), on
branch `feat/reconcile-agent-web-memory-20261122`, on top of `3b68ff6` (Chat M026). The branch has
no upstream, so nothing was pushed.

## What changed

Three source files, one new gate and four corrected gates. The server, the store, the schema, the
API, the events and the export format are untouched.

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/components/space/PageListDialog.svelte` | New: the phone's full-screen page list, on the app's own `bits-ui` dialog. |
| 2 | `web/src/lib/components/space/SpacePage.svelte` | The **Pages** control and the sheet; at 640 pixels and below the inline tree leaves the flow and the editor takes the row the strip used to take. |
| 3 | `web/src/lib/components/space/PageTree.svelte` | An optional label, and a roving `tabindex` that lands on a row. |
| 4 | `web/e2e/space-phone-pages.spec.ts` | New browser gate: every page is listed and reachable, a tap opens a page, the sheet works from the keyboard, the editor takes the strip's room, and the desktop keeps its column. |
| 5 | `web/e2e/mobile-styling.spec.ts` | The Space case now measures the phone's page list. |
| 6 | `web/e2e/space-phone-order.spec.ts` | The phone precondition is the **Pages** control. |
| 7 | `web/e2e/space-reading-order.spec.ts` | The phone precondition is the **Pages** control. |
| 8 | `web/e2e/space-m001.spec.ts` | The phone variant drives the sheet and expects the focus on the title field or the control. |

## The defects

### 1. The tree was a 122-pixel strip

Measured in a real Chromium against the live instance at 390 by 844: `.space-tree-panel` was
**122 pixels** tall, and the rows below the third were cut in half. The owner saw 2 of 17.

A strip of seventeen rows needs about **680 pixels**. No phone layout gives that above the editor,
so the strip could not be made taller — it had to become a different surface.

### 2. The tree had no tab stop

`PageTree.svelte` computed its roving `tabindex` from `node === roots[0]`. `roots` is
`spaceState.tree`, a getter that builds a new array on every read, so the node and the
comparison value were never the same object: **with no page open no row in the tree carried a
tab stop**, on the phone and on the desktop alike. Measured on the live instance with seventeen
pages and no page open:

| Build | Rows in the tree | Rows carrying `tabindex="0"` |
|---|---|---|
| Before (`c4aa0c0`) | 17 | **0** |
| After (`d726938`) | 17 | **1** — the first row |

### 3. The list was dead to the finger

The sheet is built on the app's `bits-ui` dialog, and `bits-ui` locks the body while a modal is
open: it sets `pointer-events: none` on `<body>`. The sheet renders **in place**, inside the
Space page, so it inherited that value and every row in it was unreachable by a pointer.

The probe found it exactly: `document.elementsFromPoint` at the centre of a row returned
**`HTML`** and nothing else, and Playwright reported *`<html>` intercepts pointer events* while
the row sat at `y = 219` inside the viewport.

Every other dialog in this app opts out of the lock with `preventScroll={false}` —
`ConfirmDialog`, `SearchDialog`, `CommandPalette`, `ConnectionEditor`, `DocumentViewer` and the
rest. The sheet now does the same.

## Why the original tests missed it

Chat M023's gate asked the tree to be **wider** than 300 pixels on a phone, and it was 369. It
never asked how **tall** the tree was, or how many pages it could show. A strip that is full
width and 122 pixels tall passes every width check and still shows two rows.

Chat M024 and Chat M025 measured the editor and the per-page panels against the fold. The tree
was never measured against the list it stands for.

The audit reports overflow, clipping and target size. A tree that is 122 pixels tall and scrolls
inside itself is none of the first two: nothing is cut off and nothing scrolls sideways. The
rows are simply not on the screen.

The deadness was missed as well. Nothing in the suite clicked a row inside a modal dialog, so the
body scroll lock's `pointer-events: none` went unnoticed. The first draft of the new gate drove
the tree from the keyboard, and the tap case surfaced as a Playwright click timeout that read
like a harness problem rather than a defect in the surface.

## Requirements and evidence

| Requirement | Evidence | Status |
|---|---|---|
| A phone lists every page | The gate seeds 17 pages and asserts that every one of them is listed in the sheet (`web/e2e/space-phone-pages.spec.ts:27`); measured on the live instance: 17 rows, no title clipped. | Implemented |
| The list takes the whole phone | The gate asserts the sheet measures at least 389 by 843 pixels (`:44`). Measured: **390 by 844**. | Implemented |
| A tap opens the page | The gate taps a row with a real mouse click and asserts the route and the title field (`:64`). With the correction reverted, the case fails in **435 ms** on the `pointer-events` assertion. | Implemented |
| The page behind the list stays reachable | The gate reads the body's computed `pointer-events` while the list is open and asserts it is not `none` (`:71`). | Implemented |
| The sheet works from the keyboard alone | The gate moves the tree with the arrow keys, opens a page with `Enter`, checks that the focus returns to the control, and closes the list with `Escape` (`:85`). | Implemented |
| The editor takes the strip's room | The gate asserts the editor is drawn above the per-page panels and starts inside the first viewport (`:115`). Measured on the live instance: the editor at **262**, where it used to start at 367. | Implemented |
| The list scrolls under a finger | A real Chromium touch swipe — CDP `Input.dispatchTouchEvent` — on a list of 40 pages moved the list from **0** to **687** pixels in a 775-pixel viewport, against a content height of 1462. | Proven |
| The tree has a tab stop | The gate reaches the tree with `Tab` and moves inside it (`:85`); measured: 1 row carrying `tabindex="0"` with no page open, against 0 before. | Implemented |
| The desktop keeps its column | The gate asserts the tree panel is visible and the phone's control is out of the layout at 641, 1000 and 1440 pixels (`:132`). | Implemented |
| The new gate fails without the correction | With the M027 sources reverted and the bundle rebuilt: **6 failed, 4 passed** — the phone page list, the tap, the keyboard case and the desktop case all fail, and the 390-pixel variant of the M001 gate fails with it — `target/e2e-m027-nofix.log`. | Proven |
| The web unit gates pass | `npm run check` reports 0 errors and 0 warnings; `npm run test` reports 131 files and 1205 tests passed; `npm run build` exits 0. | Passed |
| The browser suites pass | The M026 and M027 gates with the three corrected Space gates: **16 tests, 16 passed** (38.0s). The broad set — the M026 and M027 gates, the Space suites, settings, tasks, sidebar, milestones, foundation, scheduled, library and memory: **94 passed** (4.7m), 0 failed. | Passed |

## Exact commands and results

```sh
cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH

# The web unit gates.
npm run check
npm run test
npm run build

# The M027 gates, with the correction and without it.
EGGUI_E2E_PORT=4720 EGGUI_MOCK_PROVIDER_PORT=4721 EGGUI_WIDGET_PORT=4722 \
EGGUI_FIXTURE_PLUGIN_PORT=4723 EGGUI_E2E_DATA_DIR=target/e2e-data-m027b \
EGGUI_E2E_CONFIG_DIR=target/e2e-config-m027b \
npx playwright test space-phone-pages.spec.ts chat-incognito-copy.spec.ts mobile-styling.spec.ts \
  space-phone-order.spec.ts space-reading-order.spec.ts space-m001.spec.ts --reporter=list

# The matched-pair audit, before and after, on one instance.
node target/mobile-audit.mjs > target/audit-m027-before.txt
node target/mobile-audit.mjs > target/audit-m027-after.txt
diff target/audit-m027-before.txt target/audit-m027-after.txt

# The phone geometry, the tab stop and a real touch swipe.
node target/probe-m027-final.mjs
node target/probe-tabstop.mjs
node target/probe-sheet-touch.mjs
```

| Command | Result | Log |
|---|---|---|
| `npm run check` | 0 errors, 0 warnings, exit 0 | `target/webcheck-m027.log` |
| `npm run test` | 131 files, **1205 passed**, exit 0 | `target/webtest-m027.log` |
| `npm run build` | exit 0 | — |
| The M026 and M027 gates with the three corrected Space gates | **16 passed** (38.0s), exit 0 | — |
| The M027 gates, **without** the correction | **6 failed**, 4 passed, exit 1 | `target/e2e-m027-nofix.log` |
| The M027 gate, with only the `preventScroll={false}` correction reverted | **1 failed** (the tap case, 435 ms), 4 passed, exit 1 | `target/e2e-m027-pointerevents-nofix.log` |
| The broad browser set | **94 passed** (4.7m), 0 failed, exit 0 | `target/e2e-m027-broad.log` |
| Mobile audit, before the correction | 232 findings over 30 route/viewport pairs | `target/audit-m027-before.txt` |
| Mobile audit, after the correction | 203 findings over 30 route/viewport pairs | `target/audit-m027-after.txt` |
| The two audits compared | The difference is exactly the **29** tree-row findings on the two phone widths; **no finding was added** anywhere | — |
| The phone geometry after the correction | The tree panel is out of the layout, the control is 117 by 44 at `y = 205`, the editor at `y = 262` | `target/probe-m027-final.txt` |
| The tree's tab stop, before and after | 0 rows in the tab order, then 1 | `target/probe-tabindex-before.txt`, `target/probe-tabindex-after.txt` |
| A real touch swipe in the list | 0 to 687 pixels, against a content height of 1462 | `target/probe-sheet-touch.mjs` |

The matched-pair audit is **not** identical this time, and the difference is the point: the
tree rows that used to sit in a 122-pixel strip on a phone are no longer on the page, so their 29
touch-target findings are gone. Nothing new appeared on any route — the pair differs only in the
Space page on the two phone widths.

## Browser visual evidence

| Frame | What it shows |
|---|---|
| `plans/closure/chat/027/screenshots/space-phone-390.png` | The Space page at 390 pixels: the toolbar, the **Pages 17** control, and the editor where the strip used to be. |
| `plans/closure/chat/027/screenshots/space-pages-sheet-390.png` | The list open: it fills the phone, and every page is in it. |
| `plans/closure/chat/023/screenshots/space-tree-390.png` | Chat M023's frame, recaptured from this build: the page list, with a long title in full. |
| `plans/closure/chat/025/screenshots/space-page-390.png` | Chat M025's frame, recaptured from this build: the control and the editor, with the per-page panels below. |
| `plans/closure/chat/025/screenshots/space-panels-390.png` | Chat M025's other frame, recaptured from this build: the panels are still reachable. |
| `plans/closure/chat/024/screenshots/space-open-390.png` | Chat M024's frame, recaptured from this build. |

## Migration impact

None. The correction is presentation only: no schema, no migration, no API, no event and no
export change. Nothing is stored differently and nothing is sent differently.

## Known risks

- **The phone no longer shows the tree beside the editor.** Choosing a page takes two taps: the
  control, then the page. That is the price of a list that holds every page, and the control
  carries the count so the owner knows there is something to open.
- **The rows in the list are 36 pixels tall.** They pass WCAG 2.5.8's 24-pixel AA minimum and are
  the same rows the desktop column uses; the house 44-pixel target is not applied blanket-wise,
  because the owner asked for the chrome to stay clean.
- **The list is a modal.** While it is open the page behind it is inert, which is the app's
  pattern for every dialog; the focus returns to the control when the list closes.
- **The tree's focus on a phone follows the page, not a row.** After a create or a move the focus
  goes to the page's title field, and after an archive with no page open it goes to the **Pages**
  control: the tree is not on the page, so there is no row to focus.
- **The claims are Chromium measurements.** Every number here comes from a real Chromium at a
  stated viewport. No Safari or WebKit run was made, and the in-app browser was not connected
  in this session, so every frame and every measurement come from the Chromium harness the
  repo's own gates use.

## Recommendation

**closed**. The strip was measured before it was replaced, the replacement is covered by a
browser gate that fails without the correction — including the tap case that proves the list is
alive to a finger — the two further defects the correction surfaced are corrected and measured
in their own right, the matched-pair audit differs only where the correction removed the old
surface, the broad browser set is green (94 passed), and the web unit gates pass (0 errors, 131
files and 1205 tests).
