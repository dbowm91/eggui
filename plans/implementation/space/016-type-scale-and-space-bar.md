# Space M016 - A type scale that fits, and a Space bar that fits with it

Status: **closed** (2026-12-11). A corrective pass to [Space M015](015-phone-cleanup-and-reference-look.md), opened under `plans/003-planning-process.md` §5 because the M015 gates did not catch the defects the owner then reported. No schema, no migration, no export change, no new route, no new tool entry and no new external dependency. Presentation and interaction only: the whole web app gets one smaller type scale, the Space phone bar becomes one row instead of three, and every button keeps its label on one line. Evidence and deviations: the closure record `plans/closure/space/016-status.md`.

Repository baseline: `4ef6a46` (the M015 closure), schema 71, portable format 13. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decision 6 (the Space surface is the owner's working surface), [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) (the bundle is embedded in the server).

Primary class: presentation and interaction (a corrective pass on a shipped surface).

## 1. Objective

The owner asked, on 2026-12-11, after the M015 refinement:

> text is still way too large in general accross the webapp, but it's especially evident on the mobile viewing. work on improving the space efficiency of the nav bar for "space" on mobile as well. optimize for vertical space - single line for buttons, not 2.

Three things are asked for.

**The type, across the whole web app.** "Still way too large" is a judgement about the app's reading scale, not about one component. Measured in the running build, the document body is 16 CSS pixels on a 390-pixel phone and on a 1440-pixel desktop alike, the document title is 36 pixels, a section heading is 24, the settings page title is 34, and the chat body is 15. The app has no scale at all: 519 `font-size` declarations over 60 files carry 49 distinct values, 233 of them hard-coded pixels in `app.css` alone, and none of them can be moved together.

**The Space nav bar on the phone.** Three separate rows sit above the document: the Space heading with its view switch (37 pixels), the page actions (32), and the Pages control (44). Together with the editor's format row they push the document down to **229 pixels** on an 844-pixel screen. A quarter of the phone is chrome before a word is read.

**The buttons on one line.** The bar's buttons have to live on a single line, not two, and their labels have to survive it.

## 2. Readiness and dependencies

HARD: none. INTERFACE: the M015 block model, the M014 details drawer, the M007 agent pane, the M013 house scale and the M015 phone chrome keep their selectors and their contracts; the checklist target keeps its 44 pixels and its click target. OPERATIONAL: the Chromium Space gate, the phone styling gate and the settings phone gate.

## 3. Inspected current-state evidence

Measured in the running build with a page open (the M016 baseline audit):

At 390 by 844, down the screen:

| band | from | to | height |
| --- | --- | --- | --- |
| the app's top bar | 0 | 48 | 48 |
| the Space heading and its view switch | 58 | 95 | 37 |
| the page actions | 101 | 133 | 32 |
| the Pages control | 140 | 184 | 44 |
| the editor's format row | 190 | 229 | 39 |
| **the document** | **229** | | |

The document therefore starts at 229 of 844 pixels: 27 percent of the phone is chrome, and the four bands are four separate rows that could be one.

The type, as computed in the same build:

| surface | element | now |
| --- | --- | --- |
| the document | title | 36 (27.2 on the phone) |
| the document | section heading | 24 (22.4 on the phone) |
| the document | body | 16 |
| the Space chrome | the Space heading | 18.4 |
| settings | the page title | 34 (25 on the phone) |
| settings | the intro paragraph | 15 |
| the chat | a message | 15 |

And the scale itself: 519 declarations over 60 files, with 145 at 12 pixels, 65 at 13, 56 at 14 and 43 at 11. The app's own chrome already sits on a small scale (the M013 gate holds it at 11 to 14 pixels) while the content sits a step or two above it, so the owner sees small labels around large text.

Two more findings from the same audit:

- The Settings tabs overflow at 390 pixels: the third tab is cut off mid-word ("Tools & extensi").
- The Pages control's own label is one line, but the bar it belongs to cannot be one line: the page actions alone measure 251 pixels.

## 4. Why the M015 gates missed the defects

- **No gate held the reading scale.** M015's gate asserted that the title was at least 34 pixels and that a heading sat between the title and the body. Those are relations, not sizes, so a scale could be too large everywhere and still pass. M015 answered "is the title the biggest thing on the page?" and never "is any of this the right size?"
- **No gate held the phone's bar.** M015's gate asserted that the editor head was at most 48 pixels and that the document started within 260 pixels. The document started at 229, inside the bound, so three rows of chrome above the page passed a gate written about the rows below it.
- **The chrome scale and the content scale were never tied together.** 519 declarations in 60 files with no ramp behind them cannot be reduced as a scale, only one at a time.

## 5. Invariants and non-goals

Invariants: no schema, no route, no tool and no server change; Markdown stays the stored, exported and wire format; a body the owner has not edited is byte-identical after a parse and re-serialize; the checklist target stays at least 44 CSS pixels and stays the click target, and its `aria-label` and `data-task-line` are unchanged; the M013 house scale still holds the Space chrome; the M015 phone chrome still holds the editor head, the document's offset and the details drawer; the phone keeps exactly one visible **Archived** control and one **Agent** control; the reading order stays the order the page is drawn; every control the owner reaches keeps an accessible name.

Non-goals: a new rich-text or icon dependency (lucide is already in the bundle), a change to the stored body format, a change to the checklist's tap-target rule, a change to any server behaviour, and a redesign of the Space surface beyond the bar and the type.


## 6. Expected changes

### 6.1 One type ramp for the whole app (WP A)

`web/src/app.css` grows a ramp of custom properties, `--fs-2xs` through `--fs-5xl`, in pixels, so a change to it moves text without moving the layout around it: the root font size is not touched, because every rem in the app is a size and a measure at once. Every `font-size` in `app.css` and in the components is expressed against the ramp. The body goes from 15 to 14 pixels; the document body from 16 to 14; the document title from 36 to 28 and a section heading from 24 to 23.

The ramp is re-declared one step down on a phone (`max-width: 640px`), so a phone reads 13-pixel body copy, a 22-pixel document title and a 19-pixel section heading, and the chrome steps down with it.

### 6.2 One Space bar on the phone (WP B)

The Space heading, the view switch, the Pages control and the page actions become **one row** on a phone. The markup keeps its elements and their selectors - `.space-pages-bar`, `.space-toolbar` and the view switch stay where the gates look for them - and the phone lays them out in one flex row with the heading out of the way. The Pages control's count stays beside its name, and the phone's **Archived** control stays in the bar beside the other actions, because the M013 gate holds one **Archived** control and one **Agent** control at every width. Three of the bar's buttons become glyphs on a phone (new page, more actions and the page chat) and keep their accessible names, because the labelled controls do not fit a 390-pixel phone: the bar's content is 288 pixels of the 294 the phone gives it, with 6 pixels of room for a four-digit page count.

### 6.3 Buttons on one line (WP C)

`button { white-space: nowrap }` is now the app's rule, so a label is never broken over two lines to fit a bar that is too narrow. The Space bar's own buttons are tightened so that the row fits a 390-pixel phone.

### 6.4 The gates (WP D)

The new gate `web/e2e/space-m016.spec.ts` measures the reading scale of the app (the app body, the document body, the document title, a section heading and the ramp itself, on the desktop and on a phone), the Space phone bar (one row, the document's offset, the bar's width), the button rule across the whole app (chat, agents, settings, tasks, scheduled and Space at 390 pixels: no label outside its button, no button cut off by its own box, no control off the edge of the phone, no page scrolling sideways) the Space bar's own labels (no label broken over two lines) and the page chat (the word on the desktop, the glyph on the phone, the accessible name kept, and a four-digit page count still fitting the bar). `web/e2e/space-m015.spec.ts` no longer pins the title at 34 pixels, because that was the old scale and this gate owns the scale now; the relation it holds (the title above the heading above the body) stays.

## 7. Tests

Unit: the existing web unit suite stays green. Browser: the Chromium Space suite must be green, including the M013, M014 and M015 gates, and the phone styling and settings phone gates must be green.

## 8. Acceptance

1. The app has one type ramp: the body copy is at most 14 pixels, the document body at most 14, a section heading between the body and the title, and the phone's ramp one step below the desktop's.
2. The Space phone bar is one row: the document starts within 160 pixels of the top of a 390-pixel phone, and the bar's controls are all on one line.
3. No button in the app breaks its label over two lines, no label is cut off by its own button, and no page scrolls sideways on a phone.
4. The Chromium Space suite, the phone styling gate and the settings phone gate are green, and the new gate is proven to fail without the correction.

## 9. Stop conditions

A stop if the change needs a schema, a route or a server change; if the stored body format changes; if the checklist's tap target has to fall below 44 pixels; if the reading scale cannot be reduced without the Space chrome leaving its house scale; if a new external dependency is needed.

