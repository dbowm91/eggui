# Chat M025 — The Space page must be read in the order it is drawn

Status: **closed**. Chat M024 moved the Space page's per-page panels below the page content
on a phone with a CSS `order` rule. `order` moves a flex child on the screen and leaves the
document alone, so the panels came **first in the document** and **last on the screen**: a
keyboard or screen-reader user reached the refresh controls, the sources and the proposals
**before** the page they had just opened. The Space page also had no scroll area of its own,
and its parent clips, so on a phone the panels ended at **1353 pixels** in an **844**-pixel
viewport — the bottom **509 pixels** of them were unreachable, not merely below the fold. The
correction makes the document follow the screen at every width and gives the page its own
scroll area. The visual order on a phone is unchanged: the tree still starts at **245** and
the editor at **367**. The matched-pair audit is byte-for-byte identical before and after,
and no control is left under WCAG 2.5.8's 24-pixel AA minimum.

Later milestones move parts of this page's subject: [Chat M027](027-status.md) takes the page tree out
of the phone's flow — it was a 122-pixel strip that held two or three of seventeen pages — and
replaces it with a **Pages** control and a full-screen list. The editor now starts at **262** pixels
on a phone rather than the 367 this record measured, and the tree rows are no longer beside it.
The document order, the desktop layout and the panels' own measurements are unchanged.

Owner instruction (2026-12-09): *'work on refining the frontend styling and verifying mobile
optimization. use web browser tool as you go for iteration and improvement. design needs to stay
clean and usable, don't add verbosity where it's not needed.'*

Plan: [the M025 plan](../../implementation/chat/025-space-reading-order-and-scroll.md).

Implementation commit: `c05a8c4` (`fix(web): read the Space page in the order it is drawn
(M025)`), on branch `feat/reconcile-agent-web-memory-20261122` (base `fd0d44e`). The evidence
frames are committed at `732bb09`. The branch has no upstream, so nothing was pushed.

This milestone supersedes Chat M024's acceptance item 3 — "the desktop layout above 640 pixels
is unchanged" — and its known risk "the correction is scoped to the phone". The panels now
follow the page at **every** width, so the desktop Space page shows the page content first and
the panels after it. M024's own defect — the opened page buried below the fold — stays fixed.

## What changed

Two source files. The server, the store, the schema, the API, the events and the export format
are untouched.

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/components/space/SpacePage.svelte` | The per-page panels follow the page content in the document at every width; the `order` rules are gone; the Space page owns its scroll area; the two proposal callbacks return the promise their prop declares. |
| 2 | `web/e2e/space-reading-order.spec.ts` | New browser gate: the document must follow the screen, and the panels below the fold must be reachable. |

## The defects

### 1. The document did not follow the screen

Chat M024's correction was a scoped CSS rule inside the `max-width: 640px` query:

```css
.space-content { order: 0; }
.page-living-grid { order: 1; }
```

`order` reorders flex children **visually** and leaves the document alone. The Space page's
direct children are, in document order, the header, the toolbar, the per-page panels
(`div.page-living-grid`) and the page content (`div.space-content`). So with the rule in place
the panels were drawn last and read first.

Measured on the live instance at 390 pixels with a page open: the panels' controls sat at
document index **14** — `Refresh now` at `y = 653`, `Schedule refresh` at 690,
`Remove schedule` at 727, `Source kind` at 1108, `Source URL` at 1107, `Source label` at
1149, `Refresh` at 1262 — while the page content sat at index **22**: the tree rows at
`y = 281`–497, `Page title` at 378 and the `Markdown editor` at 470. The probe reported the
mismatch plainly: *the panels are visually BELOW the page but come FIRST in the focus order*.
A keyboard user tabbing into the Space page reached seven management controls before the page
they had just opened.

### 2. The Space page could not be scrolled

The Space page is a flex column with no `overflow` of its own, and `.app-content` — its
parent — is `overflow: hidden`. So the Space page's overflow was clipped by the parent and
there was no scroll area anywhere in the chain. Measured: `.space-page` reported a
`scrollHeight` of **1305** against a `clientHeight` of **796**, and a wheel gesture over the
page left the parent's `scrollTop` at **0**. The panels' bottom sat at **1353** in an
**844**-pixel viewport.

That made Chat M024's correction half a fix: the panels moved below the fold, and below the
fold on the Space page meant **out of reach**. The other tab pages own their scrolling
(`app.css`: `.agents-page`, `.owner-queue-page`, `.library-page`, `.scheduled-page` and
`.group-board` carry `overflow-y: auto`); the Space page was the one that did not.

## Why the original tests missed it

Chat M024's gate compared the editor's `y` with the panels' `y`, and with the viewport: both
checks pass when the **visual** order is right. Nothing asked where the panels sit **in the
document** — `axe-core` does not read the focus order, and neither does a bounding box — and
nothing asked whether the lower half of the page could be reached.

The audit that Chat M023 and Chat M024 both cite reports overflow, clipping and target size.
A page whose overflow is clipped by an ancestor with `overflow: hidden` is none of the first
two: nothing scrolls sideways, nothing is cut off, and the lower half of the page is still
out of reach.

## Requirements and evidence

| Requirement | Evidence | Status |
|---|---|---|
| The page content precedes the panels in the document | The gate asserts it at `web/e2e/space-reading-order.spec.ts:57`; the document order is checked at 1440 and 390 pixels, and the probe confirms it at 1440, 1200, 1000, 900, 768, 700, 641, 412 and 390 pixels. | Implemented |
| The panels are focused after the page content | The gate asserts the first focusable inside the panels follows the last focusable inside the page content (`web/e2e/space-reading-order.spec.ts:61`). | Implemented |
| The drawn order agrees with the document | The gate asserts the editor is drawn above the panels (`web/e2e/space-reading-order.spec.ts:69`). | Implemented |
| The Space page owns a scroll area | The gate asserts `scrollHeight > clientHeight` (`web/e2e/space-reading-order.spec.ts:90`) and that a wheel gesture over the Space heading scrolls it (`:93`–`:97`). | Implemented |
| The keyboard order matches the drawn order | A real traversal — `Tab` pressed from the Space toolbar and the active element recorded at every press — reaches the last control of the page content at step **13** and the first control of the panels at step **14** at 1440 pixels, and at steps **11** and **12** at 390 pixels. The panels are reached after the page, not before it. | Proven |
| The page scrolls under a touch gesture | A real Chromium touch swipe — CDP `Input.dispatchTouchEvent` — moves the Space page from 0 to **235** pixels and from 0 to **218** pixels at 390 pixels, against a maximum of 518. | Proven |
| The panels below the fold are reachable | The gate scrolls the page to its bottom and asserts the panels are on screen (`web/e2e/space-reading-order.spec.ts:106`); measured 835 against an 844-pixel viewport. | Implemented |
| The opened page stays above the fold on a phone | Chat M024's gate still passes: the tree at 245, the editor at 367, both inside the first viewport. | Passed |
| The new gate fails without the correction | With the source reverted and the bundle rebuilt, both cases fail — `target/e2e-m025-nofix.log`: "the page content must precede the panels in the DOM at 1440px" (expected true, received false) at `:59`, and "the owner must be able to scroll the Space page" (expected > 0, received 0) at `:97`. | Proven |
| The web unit gates pass | `npm run check` reports 0 errors and 0 warnings; `npm run test` reports 131 files and 1205 tests passed; `npm run build` exits 0. | Passed |
| The browser suites pass | The Space suites with the M023, M024 and M025 gates: 7 files, **15 tests, 15 passed** (47.8s). The broad set — the M023, M024 and M025 gates, the Space suites, settings, tasks, sidebar, milestones, foundation, scheduled and library: **83 passed** (4.8m), 0 failed. | Passed |
| The matched-pair audit is unchanged | The audit was run back to back on the same instance, before and after the correction: **identical**, 217 findings over 30 route/viewport pairs, with no `CLIPPED` line and no `document-scrolls-sideways` line in either run — `target/audit-m025-before.txt` and `target/audit-m025-after.txt`. | Passed |
| No control is under the AA minimum | The audit's 217 findings are the same touch-target findings as before the correction, byte for byte; the fractional-height audit from Chat M024 still holds — 0 standalone targets under 24 pixels. | Passed |

## Exact commands and results

```sh
cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH

# The web unit gates.
npm run check
npm run test
npm run build

# The new gate, with the correction and without it.
EGGUI_E2E_PORT=4700 EGGUI_MOCK_PROVIDER_PORT=4701 EGGUI_WIDGET_PORT=4702 \
EGGUI_FIXTURE_PLUGIN_PORT=4703 EGGUI_E2E_DATA_DIR=target/e2e-data-m025 \
EGGUI_E2E_CONFIG_DIR=target/e2e-config-m025 \
npx playwright test space-reading-order.spec.ts space-phone-order.spec.ts mobile-styling.spec.ts \
  space-m001.spec.ts space-m002.spec.ts space-m003.spec.ts space-m004.spec.ts --reporter=list

# The matched-pair audit, before and after, on one instance.
node target/mobile-audit.mjs > target/audit-m025-before.txt
node target/mobile-audit.mjs > target/audit-m025-after.txt
diff target/audit-m025-before.txt target/audit-m025-after.txt

# A real keyboard traversal and a real touch gesture on the Space page.
node target/probe-space-tab.mjs
node target/probe-space-touch.mjs
```

| Command | Result | Log |
|---|---|---|
| `npm run check` | 0 errors, 0 warnings, exit 0 | — |
| `npm run test` | 131 files, **1205 passed**, exit 0 | — |
| `npm run build` | exit 0 | — |
| The M025 gate with the Space suites and the M023 and M024 gates | **15 passed** (47.8s), exit 0 | — |
| The M025 gate, **without** the correction | **2 failed**, exit 1 | `target/e2e-m025-nofix.log` |
| The broad browser set | **83 passed** (4.8m), 0 failed | `target/e2e-m025-broad.log` |
| Mobile audit, before the correction | 217 findings, no clipped element, no sideways scroll | `target/audit-m025-before.txt` |
| Mobile audit, after the correction | 217 findings, no clipped element, no sideways scroll | `target/audit-m025-after.txt` |
| The two audits compared | **identical**, no difference | — |
| A real Tab traversal of the Space page | 22 steps at 1440 pixels and 20 at 390; the panels are reached after the page content in both | `target/probe-space-tab.mjs` |
| A real touch swipe of the Space page | 0 to 235 pixels and 0 to 218 pixels at 390, against a maximum of 518 | `target/probe-space-touch.mjs` |

The 217 findings are the touch-target findings the Chat M023 audit recorded, plus the six
Space tree items the probes created on the live instance. The **before** and **after** runs in
this milestone were taken back to back on one instance, so that difference is not in the
pair — the pair is identical.

## Browser visual evidence

| Frame | What it shows |
|---|---|
| `plans/closure/chat/025/screenshots/space-page-390.png` | The Space page at 390 pixels with a page open: the `Pages` tree and the page's own title and markdown editor are both in the first viewport, and the per-page panels follow below. |
| `plans/closure/chat/025/screenshots/space-panels-390.png` | The same page scrolled to its bottom: the refresh controls, the sources and the proposals are all on screen. |
| `plans/closure/chat/025/screenshots/space-desktop-1440.png` | The Space page at 1440 pixels with a page open: the tree, the editor and the details come first, and the refresh controls, the sources and the proposals follow in a row below them. |
| `plans/closure/chat/024/screenshots/space-open-390.png` | Chat M024's frame, recaptured from this build: the same phone order — tree, editor, then the panels. |
| `plans/closure/chat/023/screenshots/space-tree-390.png` | Chat M023's frame, recaptured from this build: the tree still uses the phone width and the title is not cut off. |
| `plans/closure/chat/023/screenshots/tasks-link-390.png` | Chat M023's Work items frame, recaptured from this build; the header link is unchanged. |

At 1440 pixels the content row measures **651** tall — the tree 240 wide, the editor 636 — and the panels row **372**, so the whole page fits a 1200-pixel window without scrolling (`scrollHeight` equals `clientHeight`). On a 1000-pixel window the page scrolls 29 pixels.

## Migration impact

None. The correction is presentation only: no schema, no migration, no API, no event and no
export change. Nothing is stored differently and nothing is sent differently.

## Known risks

- **The desktop Space page now shows the panels after the page content.** Above 640 pixels the
  panels used to come first. The document can only have one order, and the screen has to
  agree with it, so the panels follow the page everywhere rather than only on a phone. On a
  1000-pixel-tall window the panels are visible at the bottom of the page; on a shorter one
  the owner scrolls to them, which the page now allows.
- **The page is taller than the window, by design.** The panels keep their 713-pixel height on
  a phone; they are reached later, not made shorter.
- **The Space page now scrolls, so a gesture over the editor scrolls the editor first.** The
  editor's own scroller still owns the editor; the page owns the rest.
- **The Files view inherits the page's scroll area.** `.library-page` keeps its own scroller,
  so the Library still scrolls inside the page rather than pushing it.
- **The type contract of the proposal callbacks changed.** `onApply` and `onReject` now return
  the promise their prop declares — `Promise<boolean>` — instead of `undefined`. The inbox
  awaited them before and still does.
- **The claims are Chromium measurements.** Every number here comes from a real Chromium at a
  stated viewport. No Safari or WebKit run was made, and the in-app browser was not connected
  in this session, so the desktop frame and every measurement come from the Chromium harness
  the repo's own gates use.

## Recommendation

**closed**. Both defects were measured before they were corrected, corrected at their only
source, and covered by a browser gate that fails without the correction. The matched-pair
audit is identical before and after, the Space suites and the M023 and M024 gates pass, the
broad browser set is green (83 passed), the web unit gates pass (0 errors, 131 files and 1205
tests), and the correction supersedes Chat M024's desktop-layout claim rather than quietly
contradicting it.
