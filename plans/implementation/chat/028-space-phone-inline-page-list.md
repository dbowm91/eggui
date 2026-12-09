# Chat M028 — On a phone the page list is the page

Status: **implemented and closed** (2026-12-09,
[closure record](../../closure/chat/028-status.md)). Corrective plan, raised by the owner on
2026-12-09, following [Chat M027](027-space-phone-page-list.md).
No schema, no API, no event, no export change.

Owner instruction (2026-12-09): *'walk me through the pages on mobile - why have a blank
canvas area that says to select a page or select new? seems like wasted space, when that
could immediately show the list of pages. the user doesn't need to be directed to find the new
button - and pages are more largely for agents/chats to produce and for users to interact with
anyway. seems like that could be polished slightly more.'*

Process: [planning process](../../003-planning-process.md) §2, §5.

Primary class: the phone layout of the Space page with no page open.

## 1. Objective

Chat M027 moved the page list out of the phone's page flow and behind a **Pages** control that
opened a full-screen sheet. That made every page reachable, but it left the Space page's own
no-page state as what it always was: the editor's **empty canvas**,

> Pages
> Select a page or create a new one.

A blank canvas that tells the owner to find a button. The pages themselves — the thing the
Space page exists for — were not on the page at all until the owner tapped a control and
tapped again.

The correction makes the list the page. With no page open on a phone the Space page shows the
**page list itself**, in the page's own flow, with the count, the **New page** action and the
Archived filter in the list's own header. The empty canvas, the toolbar and the **Pages**
control step aside while no page is open; the toolbar's actions all need a page to act on, and
the list carries the one action that does not.

The desktop is untouched: the tree keeps its column, the empty canvas keeps its place in the
editor, and the toolbar and the per-page panels keep theirs.

## 2. The measured defect

Measured in a real Chromium against the live instance at 390 by 844:

| Measurement | Before | After |
|---|---|---|
| What a phone shows with no page open | the editor's empty canvas, **Pages / Select a page or create a new one** | the page list, **17 rows**, every title in full |
| The pages on the page | **0** | **17 of 17** |
| The list's own width | — | the phone's width, not a rail |
| A row in the list | — | 346 by **44** pixels |
| The visible **New page** actions | 1, in the toolbar, behind the canvas | **1**, in the list's own header |
| The toolbar and the **Pages** control with no page open | shown | step aside |

The editor is where the list used to be: with a page open the phone shows the editor again,
with the toolbar and the **Pages** control back.

## 3. Why the original tests missed it

Chat M027's gate measured the **sheet** — the full-screen list behind the **Pages** control.
It never opened the Space page on a phone and asked what was on it when no page was open. The
state the owner saw was never a state under test.

Chat M023's gate asked the tree to be **wider** than 300 pixels on a phone. Chat M024 and Chat
M025 measured the editor and the per-page panels against the fold. All of them measured a
phone **with a page open**.

The audit reports overflow, clipping and target size. A blank canvas with a hint is none of
those three: nothing overflows, nothing is clipped, and the hint is not a control. The waste
was in what was **absent**, and the audit has no finding for an absent thing.

Chat M027's own known risk said it: *'the phone no longer shows the tree beside the editor.
Choosing a page takes two taps.'* The first tap was to open a list that was not on the page,
and the second was to find the page in it. The correction removes the first tap.

## 4. The correction

Two changes, both in `web/src/lib/components/space/SpacePage.svelte`:

1. **The list is the page.** With no page open the Space page renders the list in the page's
   own content: a `Pages` heading with the count, the **New page** action, the Archived filter,
   and the tree itself with its hierarchy, its keyboard handling and its restore action.
2. **The canvas and the chrome step aside.** At 640 pixels and below, while no page is open,
   the editor's empty canvas, the toolbar and the **Pages** control are hidden. The list's rows
   meet the app's own 44-pixel touch target, because on a phone the list is now the primary
   target; the desktop column keeps its 36-pixel rows.

The list's header is the list's own: the count beside the heading, the **New page** action on
the right, the Archived filter after it. The owner does not have to be directed to a button
that is somewhere else on the page.

## 5. Files

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/components/space/SpacePage.svelte` | The list is the page: the inline list block, and the phone layout that steps the canvas, the toolbar and the **Pages** control aside while no page is open. |
| 2 | `web/e2e/space-phone-list.spec.ts` | New browser gate: the list is on the phone, a tap opens a page, the rows meet the touch target, the list works from the keyboard and scrolls under a finger, and the desktop keeps its column. |
| 3 | `web/e2e/space-phone-pages.spec.ts` | Chat M027's gate: a page is opened from the inline list first, because the **Pages** control only exists once a page is open. |
| 4 | `web/e2e/mobile-styling.spec.ts` | The Space case measures the phone's inline list instead of the sheet. |
| 5 | `web/e2e/space-phone-order.spec.ts` | The phone precondition is the inline list. |
| 6 | `web/e2e/space-reading-order.spec.ts` | The phone preconditions are the inline list. |
| 7 | `web/e2e/space-m001.spec.ts` | The phone variant opens the sheet only when the **Pages** control is on the page, and expects the focus on the inline tree after an archive. |

## 6. Work packages

1. Put the list in the phone's page flow. Independently verifiable: with no page open the
   list is on the page and every seeded page is listed.
2. Step the canvas, the toolbar and the **Pages** control aside while no page is open.
   Independently verifiable: none of the three is in the layout, and exactly one **New page**
   action is visible.
3. Give the list's rows the 44-pixel touch target. Independently verifiable: every row in the
   phone list measures at least 44 pixels tall.
4. Add the browser gate and correct the gates that assumed the control was always there.
   Independently verifiable: the new gate fails with the correction reverted.
5. Re-run the affected gates: `npm run check`, `npm run test`, `npm run build`, the Space
   suites, the M027 and M026 gates, and the matched-pair audit.

## 7. Layout semantics

- The phone's page flow with no page open is: the header, the list, the list's own header
  (count, **New page**, Archived). Nothing else is in the flow.
- With a page open the phone's flow is the one Chat M027 left it in: the header, the toolbar,
  the **Pages** control, the editor, the per-page panels.
- The desktop is unchanged: the tree keeps its column, the editor and its empty canvas keep
  theirs, and the panels still follow the page content in the document.
- The tree's keyboard handling is unchanged: the roving `tabindex`, the arrow keys, `Home`,
  `End`, `Enter` and `Space`. The inline list carries it with it.
- The focus after an archive with no page open goes to the inline tree, which is the first
  visible tree on the page.

## 8. Migration and compatibility

The correction is presentation only. No schema, no migration, no API, no event and no export
change. Nothing is stored differently and nothing is sent differently.

## 9. Tests

Focused: `web/e2e/space-phone-list.spec.ts` — the phone shows the list instead of the empty
canvas, a tap opens the page, the rows meet the touch target, the list opens a page from the
keyboard alone, the list creates a page where the owner is, the list scrolls under a finger, and
the desktop keeps its column.

Broad: `npm run check`, `npm run test`, `npm run build`, and the browser suites that cover the
surface: `space-m001`–`space-m004`, `space-phone-pages`, `space-phone-order`,
`space-reading-order`, `mobile-styling`, `settings-mobile`, `tasks`, `sidebar`,
`ui-milestones`, `foundation`, `scheduled` and `library`.

## 10. Acceptance criteria

1. With no page open, a phone shows the page list, and every page is listed in full.
2. The empty canvas is not on the phone while no page is open.
3. The **New page** action is in the list's own header, and it is the only one on the phone.
4. The toolbar and the **Pages** control step aside while no page is open, and they come back
   with the page.
5. A tap on a row opens that page.
6. The list's rows meet the 44-pixel touch target.
7. The list opens a page from the keyboard alone.
8. The list scrolls under a real touch gesture, not only under a wheel.
9. The desktop keeps its column and shows no phone list.
10. The new browser gate fails without the correction.
11. `npm run check`, `npm run test` and `npm run build` pass, and the Space suites and the
    M026 and M027 gates pass.
