# Chat M023 — Phone-width styling: the assistant action row, the Space tree, and a measured target audit

Status: **implemented and closed** (2026-12-09,
[closure record](../../closure/chat/023-status.md)). Corrective plan. The implementation is
committed at `69fa9bd` and `7bd6cff` on `feat/reconcile-agent-web-memory-20261122` (base
`f622dbe`). No schema, no API, no event, no export change.
Baseline: `f622dbe` — the branch tip after the Chat M022 corrective line.

Predecessors: [Chat M019](019-settings-mobile-viewing.md) (the owner-requested Settings mobile
viewing pass, whose audit swept the Settings tabs only) and [Chat M022](022-pending-question-after-reload.md).
Process: [planning process](../../003-planning-process.md) §2, §5.

Primary class: layout correctness of the web chrome at phone widths.

## 1. Objective

The owner's instruction (2026-12-09) was to *'work on refining the frontend styling and verifying
mobile optimization. use web browser tool as you go for iteration and improvement. design needs to
stay clean and usable, don't add verbosity where it's not needed.'*

This plan turns that instruction into three measured corrections and one measurement that is
reported rather than papered over:

1. The assistant action row painted a glyph over its own label. The row's rule gave **every**
   button a 28-pixel square, including the one button in the row that carries a visible label
   (`Save as page`), so the button was narrower than its own content: the icon was squeezed to
   zero width, the glyph painted over the label, and the tail of the label was not clickable.
2. The Space page squeezed its tree into a 112-pixel rail beside the editor on a phone, so every
   page title was cut off mid-word.
3. Two standalone controls were under WCAG 2.5.8's 24-pixel AA minimum for a target size: the
   Scheduled page's timezone link at 157x23 and the Work items page's header link at 202x23.

The measured audit that found them swept **15 routes at 375 and 412 pixels** and is kept as the
regression instrument: it reports, per route and viewport, the elements that overflow the
document, the elements that are clipped rather than scrollable, and the controls under the house
44-pixel touch target.

## 2. Readiness and dependencies

- Hard dependencies: none. The corrections are CSS in two components and one global stylesheet.
- Soft: none. No server, store, schema, API, event or export change.
- The owner authorised this work on 2026-12-09.

## 3. Inspected current-state evidence

Every line reference and every number in this section is at branch baseline `f622dbe`, before this
plan's changes.

**The action-row rule is one blanket selector.** `web/src/app.css:3167-3172` reads:

```css
.message-actions .btn {
  width: 28px;
  min-height: 28px;
  padding: 0;
  color: var(--muted);
}
```

**Only one button in the row carries a label.** `web/src/lib/components/chat/MessageItem.svelte:224-245`
renders four actions: `Copy response` (`btn--icon`), `Save as page`
(`btn btn--ghost btn--sm`, a `FilePlus2` glyph **and** the words `Save as page`),
`Read aloud (coming soon)` (`btn--icon`) and `Response actions` (`btn--icon`). The user row
(`:272-290`) carries two icon-only buttons. So the fixed 28-pixel width lands on exactly one
labelled button, and `.btn--icon.btn--sm` gives the other three a 36-pixel minimum width.

**The measured defect at 390 pixels.** The labelled button's box was `{x: 50, w: 28, h: 28}` while
its content needed 56 pixels (`scrollWidth: 56` against `clientWidth: 26`); the glyph's box was
`{x: 21, w: 0}` — squeezed to zero width — and the label ran from `x: 29` to `x: 107`, past the
button's right edge. A hit test along the label's tail (`x` 83 to 107) found `path` / `svg` /
`button.btn` with `inButton: false`: the tail of the label was **not** clickable.

**The same defect at desktop width.** The rule is not a media query, so the desktop row had it too:
at 1440 pixels the label again overflowed the 28-pixel button (`scrollWidth: 56` against
`clientWidth: 26`). The fix therefore had to be a scoping fix, not a phone-only one.

**The Space rail.** `web/src/lib/components/space/SpacePage.svelte:440` declares the phone grid as
`grid-template-columns: minmax(7rem, 28%) minmax(0, 1fr)`. At 390 pixels that resolved to
`112px 256.812px`: the tree pane was 112 pixels wide and its titles measured 62 pixels, so every
title was clipped (`scrollWidth > clientWidth`), and the editor header was 257 pixels wide with the
title input at 115 pixels against a 272-pixel value.

**Two standalone controls were under the AA minimum.**
`web/src/lib/components/scheduled/ScheduledTasksPage.svelte:576-584` styles `.scheduled-link` as a
bare underlined button with `padding: 0`, and the measured box was `157x23` — under the 24-pixel AA
minimum of WCAG 2.5.8. The `Open owner attention queue` link on the Work items page
(`WorkItemsPage.svelte:187`) measured `202x23`: it is a direct child of the page header, beside the
heading and the summary paragraph, so it is a **standalone** target and not a link inside a
sentence — the inline exception does not apply to it, and the audit measured it as a
sub-24-pixel control.

**The audit that found all three.** `web/target/mobile-audit.mjs` (scratch, untracked) drove a real
Chromium at 375x667 and 412x915 over 15 routes and reported: **0** documents scrolling sideways,
**0** elements clipped rather than scrollable, and **211** controls under the house 44-pixel
target. Of those 211, only **two** were under 24 pixels — the Scheduled link and the Work items
header link. The rest are 30-to-42-pixel controls, which pass WCAG 2.5.8's AA minimum and are
below the house target only.

**Why the original tests missed the defects.**

- `web/e2e/foundation.spec.ts:561-573` asserts that the action row's first button is `Copy
  response` and that `Read aloud (coming soon)` and `Response actions` are visible. It never
  measures the labelled button's box, so an icon painted over a label passed.
- The phone gate `web/e2e/settings-mobile.spec.ts` sweeps the seven Settings tabs for a selected
  tab inside the viewport, a document that does not scroll sideways and a digest that fits. The
  chat, the Space page and the Scheduled page were outside its scope.
- The Pixel 7 project (`web/playwright.config.ts`) matches `tasks.spec.ts` only.
- No gate asserted the width of a control against its own content, so a control narrower than its
  label was never a failure anywhere.

## 4. Invariants and non-goals

Invariants:

- The chat action row keeps all four actions, in the same order, with the same accessible names
  and the same behaviour. `Save as page` keeps its `aria-label`, its title and its click handler.
- The Space page keeps its tree, its editor and its details panel, and the details panel keeps
  its own 1000-pixel breakpoint. Only the phone layout changes.
- The layout above 640 pixels is byte-for-byte the layout before this plan.
- No control is enlarged for its own sake: this plan does not raise a target to 44 pixels where
  the design does not need it.

Non-goals:

- No blanket touch-target rewrite. The house target is 44 pixels; 211 controls are below it and
  stay below it, because raising every one of them would bloat the chrome the owner asked to keep
  clean. The one control that was **under the AA minimum** is corrected.
- No claim that a 30-to-42-pixel control fails WCAG. It does not: WCAG 2.5.8's AA minimum is
  24 pixels.
- No change to the server, the store, the schema, the API contract, the events or the export format.
- No redesign of the chat action row, the Space page or the Scheduled banner.

## 5. Expected changes

| # | File | Change |
|---|---|---|
| 1 | `web/src/app.css` | The fixed 28-pixel square moves from `.message-actions .btn` to `.message-actions .btn.btn--icon`, so only the icon-only actions are square and a labelled action keeps its own width. |
| 2 | `web/src/lib/components/space/SpacePage.svelte` | At 640 pixels and below the Space grid becomes one column: the tree stacks above the editor and uses the phone width. |
| 3 | `web/src/lib/components/scheduled/ScheduledTasksPage.svelte` | `.scheduled-link` gets a 24-pixel minimum height and 2 pixels of vertical padding. |
| 4 | `web/src/lib/components/tasks/WorkItemsPage.svelte` | The header's queue link gets a 24-pixel minimum height, because it is a standalone target and not a link inside a sentence. |
| 5 | `web/e2e/mobile-styling.spec.ts` | New browser gate: the labelled action's glyph, label and box are measured at 1440 and 390 pixels, the Space tree is measured at 390 pixels, and the Work items header link is measured against the AA minimum. |

## 6. Work packages

1. Scope the action-row square to the icon-only actions. Independently verifiable: the new gate
   fails without it.
2. Stack the Space tree above the editor on a phone. Independently verifiable: the new gate fails
   without it.
3. Give the Scheduled link an AA-minimum target. Independently verifiable: the audit reports
   `157x27` instead of `157x23`, and no control is left under 24 pixels.
4. Give the Work items header link the same AA-minimum height. Independently verifiable: the
   audit reports `202x24` instead of `202x23`.
5. Add the browser gate. Independently verifiable: it fails with the corrections reverted.
6. Re-run the broad gates: `npm run check`, `npm run test`, `npm run build`, the targeted browser
   suites and the matched-pair audit.

## 7. Layout semantics

- The action row is a flex row with a 2-pixel gap and wraps. A labelled action now takes the
  width its own content needs, so the row is one line longer on a phone only if the label no
  longer fits — and at 390 pixels the row's last action ends at `x = 249` of a 390-pixel
  viewport, so it does not wrap.
- The Space grid at 640 pixels and below is `minmax(0, 1fr)` over two rows: the tree takes the
  first row, the editor the second. The tree keeps its own vertical scroll, so a long tree still
  scrolls inside its row instead of growing the page.
- The Scheduled link keeps its underline, its colour and its place in the sentence; only its
  target grows. The Work items header link keeps its place in the header; only its box grows to
  the AA minimum.

## 8. Migration and compatibility

No migration, no schema change, no API change, no event change, no export change, no server change.
The corrections are presentation only.

## 9. Tests

Focused:

- `web/e2e/mobile-styling.spec.ts` — the labelled action's geometry at 1440 and 390 pixels, the
  Space tree's geometry at 390 pixels, and the Work items header link's height at 390 pixels.

Broad: `npm run check`, `npm run test`, `npm run build`, and the browser suites that cover the
surfaces the corrections touch: `foundation.spec.ts`, `settings-mobile.spec.ts`, `tasks.spec.ts`,
`sidebar.spec.ts`, `ui-milestones.spec.ts`, the four Space specs, `scheduled.spec.ts` and
`library.spec.ts`.

## 10. Verification commands

```sh
cd /Users/davidbowman/projects/eggui/web && npm run check
cd /Users/davidbowman/projects/eggui/web && npm run test
cd /Users/davidbowman/projects/eggui/web && npm run build
cd /Users/davidbowman/projects/eggui/web && EGGUI_E2E_PORT=4680 EGGUI_MOCK_PROVIDER_PORT=4681 \
  EGGUI_WIDGET_PORT=4682 EGGUI_FIXTURE_PLUGIN_PORT=4683 \
  EGGUI_E2E_DATA_DIR=target/e2e-data-m023 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m023 \
  npx playwright test mobile-styling.spec.ts settings-mobile.spec.ts tasks.spec.ts \
  sidebar.spec.ts ui-milestones.spec.ts foundation.spec.ts space-m001.spec.ts space-m002.spec.ts \
  space-m003.spec.ts space-m004.spec.ts scheduled.spec.ts library.spec.ts --reporter=list
```

## 11. Docs

- This plan, the [closure record](../../closure/chat/023-status.md), the registry entry and the chat
  roadmap entry.

## 12. Acceptance

1. The labelled action's glyph and its label do not overlap, at 1440 and 390 pixels, and the
   label is inside the button's own box.
2. The Space tree is not a narrow rail on a phone: it uses the phone width, it stacks above the
   editor, and a page title is not cut off.
3. No control on any audited route is under the 24-pixel WCAG 2.5.8 AA minimum, including the
   two standalone links that were under it.
4. No route scrolls sideways and no element is clipped, at 375 and 412 pixels.
5. The new browser gate fails without the corrections.
6. `npm run check`, `npm run test` and `npm run build` pass, and the browser suites that cover the
   touched surfaces pass.

## 13. Stop conditions

Stop and re-scope if a correction needs a server or contract change, if the chat action row's
accessible names or behaviour would change, if the Space tree would lose a capability, or if the
matched-pair audit shows a route that regressed.

## 14. Closure evidence and handoff

See the [closure record](../../closure/chat/023-status.md). The browser evidence is under
`plans/closure/chat/023/screenshots/`.
