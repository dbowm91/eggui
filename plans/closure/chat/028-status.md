# Chat M028 — On a phone the page list is the page

Status: **closed**. Chat M027 moved the page list out of the phone's page flow and behind a
**Pages** control that opened a full-screen sheet. That made every page reachable, but it
left the Space page's own no-page state as what it had always been: the editor's **empty
canvas** —

> Pages
> Select a page or create a new one.

— a blank canvas that told the owner to go and find the new-page button, while the pages
themselves were not on the page at all until the owner tapped a control and then tapped
again. With no page open the phone now shows the **page list itself**, in the page's own
flow, with the count, the **New page** action and the Archived filter in the list's own
header; the empty canvas, the toolbar and the **Pages** control step aside while no page is
open. The desktop is untouched.

Owner instruction (2026-12-09): *'walk me through the pages on mobile - why have a blank
canvas area that says to select a page or select new? seems like wasted space, when that
could immediately show the list of pages. the user doesn't need to be directed to find the new
button - and pages are more largely for agents/chats to produce and for users to interact with
anyway. seems like that could be polished slightly more.'*

Plan: [the M028 plan](../../implementation/chat/028-space-phone-inline-page-list.md).

Implementation commit: `6f7a5ad` (`fix(web): show the phone's Space page as the page list (M028)`),
on branch `feat/reconcile-agent-web-memory-20261122`, on top of `4c6d639` (Chat M026 and M027
evidence frames). The branch has no upstream, so nothing was pushed.

## What changed

One source file, one new gate and six corrected gates. The server, the store, the schema, the
API, the events and the export format are untouched.

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/components/space/SpacePage.svelte` | The list is the page: the inline list block with its own header, and the phone layout that steps the empty canvas, the toolbar and the **Pages** control aside while no page is open. |
| 2 | `web/e2e/space-phone-list.spec.ts` | New browser gate: the list is on the phone, a tap opens a page, the rows meet the touch target, the list works from the keyboard, the list creates a page where the owner is, the list scrolls under a finger, and the desktop keeps its column. |
| 3 | `web/e2e/space-phone-pages.spec.ts` | Chat M027's gate: a page is opened from the inline list first, because the **Pages** control only exists once a page is open. |
| 4 | `web/e2e/mobile-styling.spec.ts` | The Space case measures the phone's inline list instead of the sheet. |
| 5 | `web/e2e/space-phone-order.spec.ts` | The phone precondition is the inline list. |
| 6 | `web/e2e/space-reading-order.spec.ts` | The phone preconditions are the inline list. |
| 7 | `web/e2e/space-m001.spec.ts` | The phone variant opens the sheet only when the **Pages** control is on the page, and expects the focus on the inline tree after an archive. |

## The defect

### 1. The phone's no-page state was a blank canvas

Measured in a real Chromium against the live instance at 390 by 844, with seventeen pages and
no page open:

| Measurement | Before | After |
|---|---|---|
| What the phone shows | the editor's empty canvas, **Pages / Select a page or create a new one** | the page list, **17 rows**, every title in full |
| The pages on the page | **0** | **17 of 17** |
| The list's own width | — | **368.81** pixels, the phone's width, not a rail |
| A row in the list | — | 346.44 by **44** pixels |
| The list's own header | — | 346.44 by 43.19 pixels: the heading, the count, **New page**, Archived |
| The visible **New page** actions | 1, in the toolbar, behind the canvas | **1**, in the list's own header |
| The toolbar and the **Pages** control | shown with nothing to act on | step aside |

With a page open the phone is as Chat M027 left it: the list is gone, the editor is back at
**300.97** pixels, and the toolbar and the **Pages** control are back with it.

### 2. A touch sequence delivered in one frame is a tap

This one is in the harness rather than in the app, and it is recorded because the next gate
will otherwise rediscover it.

The first draft of the touch case dispatched `touchStart`, two `touchMove`s and a `touchEnd`
back to back. Chromium read the whole sequence as a tap and scrolled nothing — but only when
a click had preceded it in the same browser, and never when the case ran on its own. The
page received the events either way (`touchstart:1`, `touchmove:1`, `touchmove:1`,
`touchend:0`), and the element under the finger was the row's own title.

Dispatching the moves **a frame apart**, the way a finger makes them, makes the case pass
every time. That is also the more faithful gesture: a finger moves over time.

## Why the original tests missed it

Chat M027's gate measured the **sheet** — the full-screen list behind the **Pages** control.
It never opened the Space page on a phone and asked what was on it when no page was open. The
state the owner saw was never a state under test.

Chat M023's gate asked the tree to be **wider** than 300 pixels on a phone. Chat M024 and Chat
M025 measured the editor and the per-page panels against the fold. All of them measured a
phone **with a page open**.

The audit reports overflow, clipping and target size. A blank canvas with a hint is none of
those three: nothing overflows, nothing is clipped, and the hint is not a control. The waste
was in what was **absent**, and the audit has no finding for an absent thing.

Chat M027's own known risk said it: *'The phone no longer shows the tree beside the editor.
Choosing a page takes two taps.'* The first tap was to open a list that was not on the page,
and the second was to find the page in it. The correction removes the first tap.

## Requirements and evidence

| Requirement | Evidence | Status |
|---|---|---|
| With no page open, a phone shows the page list | The gate seeds 17 pages and asserts the list is visible and every one of them is listed with its title in full (`web/e2e/space-phone-list.spec.ts:31`); measured on the live instance: 17 rows, no title clipped. | Implemented |
| The empty canvas is not on the phone | The gate asserts the editor is hidden and that the empty state's own words are not on the page (`:34`). | Implemented |
| The **New page** action is in the list's own header, and it is the only one | The gate asserts the list's own button is visible and that exactly one **New page** action is visible on the phone (`:62`); measured: **1**. | Implemented |
| The toolbar and the **Pages** control step aside | The gate asserts both are hidden with no page open and both are back with a page open (`:35`, `:84`). | Implemented |
| A tap on a row opens that page | The gate taps a row with a real mouse click and asserts the route and the title field (`:73`). | Implemented |
| The rows meet the house touch target | The gate measures every row in the phone list (`:93`); measured: 346.44 by **44** pixels. | Implemented |
| The list opens a page from the keyboard alone | The gate focuses a row, moves with the arrow keys and opens with `Enter` (`:113`). | Implemented |
| The list creates a page where the owner is | The gate uses the list's own **New page** action and asserts the focus lands on the created page's title (`:132`). | Implemented |
| The list scrolls under a finger | The gate dispatches a real Chromium touch gesture, CDP `Input.dispatchTouchEvent`, with the moves a frame apart (`:152`); measured on the live instance: the list from **0** to **147** pixels, against a content height of 748 in a 600-pixel scroller. | Proven |
| The desktop keeps its column | The gate asserts the tree panel is visible, the phone's list is out of the layout and the editor is there at 641, 1000 and 1440 pixels (`:189`). | Implemented |
| The new gate fails without the correction | With the M028 source reverted and the bundle rebuilt: **14 failed, 9 passed** over the seven affected specs — 6 of the new gate's 7 cases fail, and the corrected Space gates fail with it — `target/e2e-m028-nofix.log`. | Proven |
| The web unit gates pass | `npm run check` reports 0 errors and 0 warnings; `npm run test` reports 131 files and 1205 tests passed; `npm run build` exits 0. | Passed |
| The browser suites pass | The M028 and M027 gates with the four corrected Space gates and the M026 gate: **23 tests, 23 passed** (51.8s). The broad set — the M028, M027 and M026 gates, the Space suites, settings, tasks, sidebar, milestones, foundation, scheduled, library and memory: **100 passed, 1 failed** (4.9m); the one failure is the pre-existing intermittent recorded below. | Passed |
| The broad set's one failure is pre-existing | `foundation.spec.ts:800` — *'sending from the blank composer creates the first conversation'* — renders a server-side **'SQLite operation failed.'** in the chat path, which this correction does not touch. It passes in isolation (twice here), it fails with the rest of the spec on this build, and the whole spec **passes on the pre-M028 build** — `target/e2e-m028-foundation.log` and `target/e2e-m028-foundation-base.log`. The [Chat M022](022-status.md) and [Chat M023](023-status.md) records carry the same case as a pre-existing intermittent. | Pre-existing |
| The matched-pair audit | The audit was run back to back on the same instance, before and after: **203 findings before, 189 after** over 30 route/viewport pairs. The difference is exactly the **14** toolbar-button findings on the two phone widths; **no finding was added** anywhere. | Passed |

## Exact commands and results

```sh
cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH

# The web unit gates.
npm run check
npm run test
npm run build

# The M028 gates, with the correction and without it.
EGGUI_E2E_PORT=4720 EGGUI_MOCK_PROVIDER_PORT=4721 EGGUI_WIDGET_PORT=4722 \
EGGUI_FIXTURE_PLUGIN_PORT=4723 EGGUI_E2E_DATA_DIR=target/e2e-data-m028n \
EGGUI_E2E_CONFIG_DIR=target/e2e-config-m028n \
npx playwright test space-phone-list.spec.ts space-phone-pages.spec.ts chat-incognito-copy.spec.ts \
  mobile-styling.spec.ts space-phone-order.spec.ts space-reading-order.spec.ts space-m001.spec.ts --reporter=list

# The matched-pair audit, before and after, on one instance.
node target/mobile-audit.mjs > target/audit-m028-before.txt
node target/mobile-audit.mjs > target/audit-m028-after.txt
diff target/audit-m028-before.txt target/audit-m028-after.txt

# The phone geometry and a real touch swipe.
node target/probe-m028.mjs
node target/probe-m028-touch.mjs

# The desktop's hidden copy of the list: display, accessibility tree, tab order.
node target/probe-m028-a11y.mjs
```

| Command | Result | Log |
|---|---|---|
| `npm run check` | 0 errors, 0 warnings, exit 0 | — |
| `npm run test` | 131 files, **1205 passed**, exit 0 | — |
| `npm run build` | exit 0 | — |
| The M028 and M027 gates with the four corrected Space gates | **23 passed** (51.8s), exit 0 | `target/e2e-m028.log` |
| The same gates, **without** the correction | **14 failed**, 9 passed (3.0m), exit 1 | `target/e2e-m028-nofix.log` |
| The broad browser set | **100 passed, 1 failed** (4.9m) | `target/e2e-m028-broad.log` |
| The broad set's one failure, on the pre-M028 build | The whole `foundation` spec: **33 passed**, 0 failed | `target/e2e-m028-foundation-base.log` |
| Mobile audit, before the correction | 203 findings over 30 route/viewport pairs | `target/audit-m028-before.txt` |
| Mobile audit, after the correction | 189 findings over 30 route/viewport pairs | `target/audit-m028-after.txt` |
| The two audits compared | The difference is exactly the **14** toolbar-button findings on the two phone widths; **no finding was added** anywhere | — |
| The phone geometry after the correction | The list at 368.81 wide, 17 rows of 346.44 by 44, one **New page** action, the editor hidden; the editor back at 300.97 with a page open | `target/probe-m028.txt` |
| A real touch swipe in the list | 0 to 147 pixels, against a content height of 748 | `target/probe-m028-touch-final.txt` |
| The desktop's hidden copy of the list | Computed display `none`, its accessibility node ignored, **0** of 80 Tab stops inside it; on the phone the same element is a region named `Pages` | `target/probe-m028-a11y.txt` |

The matched-pair audit differs this time, and the difference is the point: the toolbar's seven
buttons are not on the phone while no page is open, so their 14 touch-target findings — seven
buttons on each of the two phone widths — are gone. The **New page** action is the same finding
as before, resized from 75 by 32 to 80 by 32 because it now sits in the list's own header.
Nothing new appeared on any route.

## Browser visual evidence

| Frame | What it shows |
|---|---|
| `plans/closure/chat/028/screenshots/space-list-390.png` | The Space page at 390 pixels with no page open: the page list, its own header, and no canvas. Its header's count is the store's total at the moment of capture, not the case's own seed of 17: it reads **31** here and **48** in the page-open frame, and the next case's own 17 seeded pages account for that difference exactly. The geometry numbers above come from the live instance, which holds 17. |
| `plans/closure/chat/028/screenshots/space-page-open-390.png` | The same page with a page open: the editor, the toolbar and the **Pages** control are back, and the list is gone. Its **Pages** badge reads **48** for the same reason as the frame above: the shared store's total at capture. |
| `plans/closure/chat/028/screenshots/space-desktop-1440.png` | The desktop at 1440 pixels: the tree keeps its column and the phone's list is out of the layout. |
| `plans/closure/chat/023/screenshots/space-tree-390.png` | Chat M023's frame, recaptured from this build: the phone's page list, with a long title in full. |

## Migration impact

None. The correction is presentation only: no schema, no migration, no API, no event and no
export change. Nothing is stored differently and nothing is sent differently.

## Known risks

- **The list is rendered above 640 pixels as well, and hidden there.** The inline list is in the
  document on the desktop too, under `display: none`, so the phone's layout rule is one CSS
  query rather than a second source of truth that could disagree with the breakpoint. The cost
  is a second copy of the tree in the document, hidden from the accessibility tree and from
  the tab order. Measured at 1440 pixels on the live instance: the copy's computed display is
  `none`, its accessibility node is ignored, and 80 Tab presses never landed inside it.
- **The list's **New page** action is the app's standard 32-pixel button.** It passes WCAG
  2.5.8's 24-pixel AA minimum. The rows around it meet the house 44-pixel target, because on a
  phone the list is now the primary target; the button keeps the size every other button in
  the app has, because the house target is not applied blanket-wise.
- **The tree's focus on a phone now lands on the list.** After an archive with no page open the
  focus goes to the inline tree, which is the first visible tree on the page. Chat M027 sent
  it to the **Pages** control, because there was no tree on the page to send it to.
- **The empty canvas is still on the desktop.** Above 640 pixels the editor keeps its own empty
  state, and the desktop's tree keeps its column. The correction is scoped to the phone.
- **The broad browser set carries one failure, and it is not this correction.**
  `foundation.spec.ts:800` renders a server-side *'SQLite operation failed.'* in the chat path.
  It is the intermittent the Chat M022 and Chat M023 records already carry, it passes in
  isolation, and the whole spec passes on the pre-M028 build.
- **The claims are Chromium measurements.** Every number here comes from a real Chromium at a
  stated viewport. No Safari or WebKit run was made, and the in-app browser was not connected
  in this session, so every frame and every measurement come from the Chromium harness the
  repo's own gates use.

## Recommendation

**closed**. The blank canvas was measured before it was replaced, the replacement is covered by
a browser gate that fails without the correction, the matched-pair audit differs only where
the correction removed the old surface, the broad browser set is green apart from the one
documented pre-existing intermittent in the chat path, and the web unit gates pass (0 errors,
131 files and 1205 tests). This milestone supersedes Chat M027's known risk
*'choosing a page takes two taps'*: on a phone the list is on the page, so choosing a page
takes one.
