# Space M015 - The phone reads like a page, and the page reads like the reference

Status: **closed** (2026-12-11). A corrective pass to [Space M014](014-page-as-a-document.md), opened under `plans/003-planning-process.md` §5 because the M014 gates did not catch the defects the owner then reported. No schema, no migration, no export change, no new route, no new tool entry and no new external dependency. Presentation and interaction only: the phone shows a small painted checkmark instead of a 44-pixel native tick, a block's controls stop reserving a row of their own, the phone's chrome steps aside so the page starts near the top of the screen, and the document's type scale is set against the reference images in `/Users/davidbowman/projects/references/eggui`. Evidence and deviations: the closure record `plans/closure/space/015-status.md`.

Repository baseline: `875192e` (the M014 closure), schema 71, portable format 13. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decision 6 (the Space surface is the owner's working surface), [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) (the bundle is embedded in the server).

Primary class: presentation and interaction (a corrective pass on a shipped surface).

## 1. Objective

The owner asked, on 2026-12-11, after the M014 refinement:

> work on further refinement using the reference images from /Users/davidbowman/projects/references/eggui - and clean up the mobile viewing. for examplke the checkmarks are massive on mobile view screenshot provided.

Two things are asked for, and they are different jobs.

**The look, against the reference.** `text_edit.png` and `spaces.png` set a scale: one wide document column, a title that is clearly the biggest thing on the page, a heading a step below it, body text a step below that, and chrome that stays out of the reading. M014 got the structure right and left the scale a notch small, so the page reads as a document but not yet as *the* document in the reference.

**The phone.** The owner's own screenshot named the defect: the checkmarks are massive. The reason is mechanical, not cosmetic. `space-page-checklist.spec.ts:71` requires the checklist target to be at least 44 CSS pixels, because a thumb has to find it. M014 satisfied that requirement with the browser's own checkbox control, which was sized to 44 by 44 and therefore *painted* a 44-pixel tick. The target and the ink were the same object, so satisfying the tap-target rule broke the look.

## 2. Readiness and dependencies

HARD: none. INTERFACE: the M008 checklist toggle keeps its line-addressed write and its `data-task-line`; the M014 block model keeps its byte-identical round trip; the M014 format bar and block menus keep their selectors; the M007 agent pane keeps its merge and its receipt. OPERATIONAL: the Chromium Space gate.

## 3. Inspected current-state evidence

Measured in the running build at 390 by 844 before this change:

- `input.page-task-item` was 44 by 44 CSS pixels with `appearance: auto`. The native control paints the tick at the control's size, so the owner met a 44-pixel box. That is the "massive checkmark" in the owner's screenshot.
- `.page-block-controls` was `position: static` on the phone, which reserved a 26-pixel empty row above **every** block.
- `.space-editor-head` was 77 pixels tall across two rows, and `.space-document` started at 321 pixels down a 844-pixel screen. The workspace eyebrow and the refresh summary line sat above it.
- `.space-document-title` was 1.9rem (30.4 pixels), a section heading 1.6rem and the body 1rem.

Diagnosis also found **six red gates** that M014 had left behind, in two clusters:

1. `space-phone-order.spec.ts:33`, `space-phone-pages.spec.ts:138`, `space-reading-order.spec.ts:28` (twice) and `space-agent-pane.spec.ts:257` expected the page's living panels and proposals on the page. M014 moved them into the closed-by-default details drawer, which is the reference's design, and did not update these four gates.
2. `space-agent-pane.spec.ts:196` measured the caret in the storage mirror. M014 made the mirror invisible storage, so the owner's caret now lives in the document and the gate was reading the wrong element.

## 4. Why the M014 gates missed the defects

This is the reason M015 exists as a numbered plan rather than a rewrite of M014.

- **The checklist gate measured the target, not the ink.** `space-page-checklist.spec.ts:71` asserts the target is at least 44 pixels. The native 44-pixel control satisfied it exactly, and the assertion passed while the owner saw a 44-pixel tick. A tap-target rule and a painted-mark rule are different rules; only the first one was written down.
- **No gate measured the phone's chrome or a block's reserved space.** M014 shipped a 390-pixel screenshot that showed the problem, but no assertion covered the document's top offset, the editor head's height, or the row a block's controls reserved. A screenshot is evidence; it is not a gate.
- **Two gates carried the old contract and one carried the old subject.** The panels moved to the drawer and the mirror became invisible storage; the gates that named those things were not part of M014's own suite, so M014's own green run did not see them.
- **No gate held the reference's type scale.** M014's gate asserted that a title existed and that a heading sat below it, not that the title was 36 pixels or that the column measured 42rem.

## 5. Invariants and non-goals

Invariants: no schema, no route, no tool and no server change; Markdown stays the stored, exported and wire format; a body the owner has not edited is byte-identical after a parse and re-serialize; the checklist target stays at least 44 CSS pixels and stays the click target, and the `aria-label` and `data-task-line` on it are unchanged; the M005 section actions, the M006 insert menu, the M008 checklist write, the M007 agent pane and its merge keep working; the details drawer holds the page details and the living panels; the phone keeps exactly one visible **Archived** control and one **Agent** control; the tree keeps its row menu and its keyboard tree.

Non-goals: a new rich-text dependency (the block editor is built in house over the existing renderer), a change to the stored body format, a change to the checklist's tap-target rule, replacing the native control with a custom widget control, and moving the page details out of the drawer.

## 6. Expected changes

### 6.1 The checkmark (WP A)

The tap target and the ink are separated. `web/src/app.css` grows a shared `.page-task` rule: the `input.page-task-item` stays the target (24 pixels on the desktop, **44 on the phone**) at `opacity: 0`, and a **18 by 18 painted mark** is drawn beside it with a CSS check on `:checked`, a `:focus-visible` outline and a disabled opacity. `web/src/lib/markdown-task-list.ts` and `PageBlockEditor.svelte` wrap the input in a `<span class="page-task">` with the mark next to it, and the mark sits on the **first text line** of the task, not in the middle of the target.

### 6.2 The phone's block controls (WP B)

The controls keep the desktop's `position: absolute` and move into a 43.2-pixel left gutter (`.space-document { padding: .2rem 1rem 3rem 2.7rem; }`), stacked in a column, so no block reserves a row. They appear on `focus-within`, so a tap brings them. The control itself is 32 by 32 on the phone and 26 on the desktop.

### 6.3 The phone's chrome (WP C)

The editor head is one row on a phone (`gap: .35rem`, `padding: .35rem .5rem .1rem`), and the Details control is a `PanelRight` glyph with an `aria-label` of "Details" or "Hide details" instead of the word. The workspace eyebrow, the refresh summary and the current-page label are hidden at the phone width, and the page column tightens to `gap: .4rem; padding: .6rem`. The format bar's buttons are 30 pixels.

### 6.4 The reference scale (WP D)

The document title goes from 1.9rem to **2.25rem** (1.7rem on the phone) with `letter-spacing: -.024em` and `line-height: 1.15`; a section heading goes from 1.6rem to **1.5rem**, h2 from 1.28rem to **1.25rem**, and h3 sits at 1.05rem.

### 6.5 The gates (WP E)

The new gate `web/e2e/space-m015.spec.ts` measures the painted mark's size and its place on the first line, the absence of a reserved control row, the phone's head height and document offset, the reference's type scale, and the accessibility of the surface. The four gates that expected the panels on the page open the details drawer first, and the M007 merge gate types into the document and asserts the document's caret.

## 7. Tests

Unit: the existing Space unit suite stays green. Browser: the Chromium Space suite must be green, including the M005, M006, M007, M008, M013 and M014 gates, with the deliberate contract changes recorded.

## 8. Acceptance

1. The phone's checkmark is painted at most 22 CSS pixels inside a target of at least 44, and it sits on the first line of its task.
2. A phone block reserves no row for its controls, and the controls are still reachable by a tap.
3. The phone's editor head is one row, the document starts within 260 pixels of the top, and the page fits the first viewport.
4. The document title is at least 34 pixels, a heading sits below the title and above the body, and the column measures between 30 and 42rem.
5. The six red gates the diagnosis found are green, with the drawer and the document-caret contracts written down.
6. The Chromium Space suite is green and the new gate is proven to fail without the correction.

## 9. Stop conditions

A stop if the change needs a schema, a route or a server change; if the stored body format changes; if the checklist's tap target has to fall below 44 pixels to make the mark look small; if the M007 merge behaviour can only be kept by weakening a gate; if a new external dependency is needed.
