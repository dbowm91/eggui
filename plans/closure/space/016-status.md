# Space M016 - A type scale that fits, and a Space bar that fits with it: closure

Status: **closed** (2026-12-11). Recommendation: **closed**, with the limits at the end of this
record kept visible rather than dropped.

**Owner acceptance.** After the delivery, on 2026-12-11, the owner reviewed the reading
scale and answered:

> Scale is right

The scale is therefore accepted as it stands: the eleven ramp steps in `app.css` are the
scale, and if the owner asks for it to move again it moves from there - one place, not
519. The owner gave no further direction on the other two asks in this pass (the one-row
Space phone bar and the one-line button rule); they stand as delivered.

- Plan: [Space M016 - A type scale that fits, and a Space bar that fits with it](../../implementation/space/016-type-scale-and-space-bar.md)
- Corrective to: [Space M015 - The phone reads like a page, and the page reads like the reference](../../implementation/space/015-phone-cleanup-and-reference-look.md), which stays **closed** with its own limits.
- ADR: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decision 6 (the Space surface is the owner's working surface)
- Repository baseline: `4ef6a46` (the M015 closure), schema 71, portable format 13, on `feat/reconcile-agent-web-memory-20261122`.
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

The owner asked on 2026-12-11, after the M015 refinement:

> text is still way too large in general accross the webapp, but it's especially
> evident on the mobile viewing. work on improving the space efficiency of the
> nav bar for "space" on mobile as well. optimize for vertical space - single
> line for buttons, not 2.

Three things were asked for, and all three are done.

**The app reads at one smaller scale.** The web app had no type scale at all:
519 `font-size` declarations over 60 files carrying 49 distinct values, 233 of
them hard-coded pixels in `app.css` alone. They are expressed against one
ramp now (`--fs-2xs` through `--fs-5xl`), and the ramp is re-declared
one step down on a phone. The body copy went from 15 to 14 pixels, the
document body from 16 to 14, the document title from 36 to 28, a section
heading from 24 to 23, and the settings page title from 34 to 28. On a phone
the body copy reads 13, the document title 22 and a section heading 19.

**The Space phone bar is one row.** The Space heading with its view switch,
the page actions and the Pages control were three separate bands above the
document, and with the editor's format row they pushed the document down to
**229 pixels** of an 844-pixel screen. They are one bar now, and the document
starts at **136**.

**The buttons are on one line.** A button's label is never broken over two
lines: `button { white-space: nowrap }` is now the app's rule, and the
Space bar's own controls are tightened so the row fits a 390-pixel phone with
room to spare.

## The defects this pass corrected

1. **No type scale.** The app's text was 519 separate decisions, so "the text
   is too large" could only be answered one declaration at a time. It is now
   one ramp, and the phone is one step below the desktop.
2. **The document body was 16 pixels on a 390-pixel phone.** `.page-blocks`
   was `1rem`, which is 16 pixels on every screen. It is 14 on the desktop
   and 13 on the phone.
3. **The document title was 36 pixels on the desktop and 27.2 on the phone.**
   M015 had raised it to the reference's scale; the owner then found the
   whole scale too large. It is 28 and 22.
4. **The phone's nav bar was three rows.** The Space heading and its view
   switch (37 pixels), the page actions (32) and the Pages control (44) were
   three bands; the document started 229 pixels down the screen.
5. **The page count could push the bar off the phone.** The count badge is
   the one element in the bar whose width is not bounded, so the bar was
   given room for a four-digit count and the trigger's own padding was
   tightened to pay for it. The first tightening was 4 pixels short of that:
   the bar overflowed by 4 pixels with the count set to 1234, so the paddings
   and the gaps were tightened again until the bar had 6 pixels of room.
6. **The settings tabs were cut off at 390 pixels.** "Tools & extensi" ran
   off the edge of the phone. The smaller ramp fits them.

## Why the M015 gates missed the defects

- **No gate held the reading scale.** M015's gate asserted that the title
  was at least 34 pixels and that a heading sat between the title and the
  body. Those are relations, not sizes, so a scale that was too large
  everywhere still passed.
- **No gate held the phone's bar.** M015's gate asserted that the editor head
  was at most 48 pixels and that the document started within 260 pixels. The
  document started at 229 - inside the bound - so three rows of chrome above
  the page passed a gate written about the rows below it.

## What changed

| Area | Change |
|---|---|
| Type ramp | `web/src/app.css` grows `--fs-2xs` (9) through `--fs-5xl` (34) in the root, and the same eleven steps one step down in a `max-width: 640px` query (9, 10, 10, 11, 12, 13, 15, 16, 19, 22, 26). The ramp is in pixels on purpose: a rem is a size and a measure at once, and the root font size is left alone so the layout does not move when the text does. |
| Every font size | 518 `font-size` declarations remain in `web/src` (one fewer than before, because the phone's own title rule is gone and the ramp steps down for it), and 516 of them are expressed against the ramp. The two that are not are `inherit` and one `.85em`. The 71 `font:` shorthands carry the ramp too, 38 of them; the 33 that do not are 30 `inherit`, two `0.9em/1.5 var(--font-mono)` and one `11px/1.45 ui-monospace, monospace`. `app.css` holds 233 of the declarations and every one of them is on the ramp. |
| The document | `PageBlockEditor.svelte`: the body is `var(--fs-lg)` (14, and 13 on a phone) instead of `1rem` (16). `PageEditor.svelte`: the title is `--fs-4xl` (28, and 22 on a phone), a section heading `--fs-3xl` (23, and 19), h2 `--fs-2xl` (18, and 16) and h3 `--fs-xl` (16, and 15). The phone's own font-size rules are gone: the ramp steps down for them. |
| The Space bar | `SpacePage.svelte`: the heading, the view switch, the Pages control and the page actions are one bar. The markup keeps its elements and their selectors - `.space-pages-bar`, `.space-toolbar` and the switch are where the gates look for them - and a `.space-bar` wrapper with `display: contents` keeps the desktop layout exactly as it was, with the actions on the row under the heading. |
| The phone bar | One row at 390 pixels: `[Pages | Files] [🗎 Pages 3] [+] [Agent] [⋯] [☐ Archived]`. The new page button is a glyph on a phone and the word on the desktop, the More button is a glyph on a phone and the word on the desktop, and the page chat is a glyph on a phone and the word on the desktop. All three keep their accessible names. The view switch, the trigger and the actions are tightened so the bar's content is 288 pixels of the 294 the phone gives it, with 6 pixels of room for a four-digit page count. |
| Buttons on one line | `web/src/app.css`: `button { white-space: nowrap }`. A label is never broken over two lines to fit a bar that is too narrow. |
| Browser gates | `web/e2e/space-m016.spec.ts` (new, 5 tests) measures the reading scale (the document body, the title, the heading and the ramp itself), the phone bar (one row, no overflow, the document's offset), the button rule across the whole app (no label outside its button, no button cut off by its own box, no control off the edge of the phone, no page scrolling sideways, on chat, agents, settings, tasks, scheduled and Space), the Space bar's own labels (no label on two lines), and the page chat (the word on the desktop, the glyph on the phone, the accessible name kept, and a four-digit page count still fitting the bar). `space-m015.spec.ts` no longer pins the title at 34 pixels: that was the old scale, and the M016 gate owns the scale now. |

## Evidence

- `npm run check` in `web/`: svelte-check **0 errors, 0 warnings**.
- `npm run test` in `web/`: **143 files, 1,329 tests** passed.
- `npm run build` in `web/`: **0**.
- `cargo fmt --all --check`: **0**. `cargo clippy --workspace --all-targets -- -D warnings`: **0**. No Rust source changed in this pass, so no schema, no migration and no server behaviour moved.
- The Chromium Space suite with the phone styling and settings phone gates, one run on the final build with fresh config and data directories: **64 passed** across 20 spec files in 2.5 minutes.
- The new `space-m016` gate is five tests, all green: the reading scale, the phone bar in one row, the one-line button rule across the whole app, the page chat and a four-digit page count in the phone bar, and the Space bar's own labels.
- **The page chat in the phone bar, measured:** the link is 114 pixels wide on the desktop with the word showing and the glyph hidden, and 28 pixels wide on the phone with the glyph showing, the word hidden and the accessible name still "Open page chat". The phone bar holds the chat control and still has 6 pixels of room with the page count set to 1234.
- **Red before green:** against the M015 build at `4ef6a46` (the same server, `web/dist` built from that revision) the new gate is **red twice**: "the document body" is 16 pixels and not at most 14, and "the pages band shares the header row" is 140 pixels against a header that ends at 95. Both red assertions sit in the scale test and the bar test. The Space bar's own labels test passes against M015 and is a regression guard rather than a proof: the old defect was three rows of chrome, not a wrapped label.
- **The one-line button rule, measured on every surface a phone reaches** (chat, agents, settings, tasks, scheduled and Space, at 390 by 844): **no button overflows its own label, its own box or the phone, and no page scrolls sideways** - 0 offenders and 0 pixels of sideways scroll. The M015 build measures the same, so the app-wide rule cost nothing.
- **The full web suite**, one run on the final build, fresh config and data directories: **302 passed, 1 failed, 1 skipped** in 18.6 minutes. The one failure is `foundation.spec.ts` "chat streams durable events, reports provider errors, and explicitly stops upstream work", where the composer's draft reads "" after a response completes. **It is not this pass's:** the same test fails identically against the M015 build at `4ef6a46`, at the same line (`foundation.spec.ts:747`), and the draft state machine in `app-state.svelte.ts` is untouched here. It is the chat draft race the M015 closure already recorded as a known limit.
- An earlier full-suite run on the same web code also failed "sending from the blank composer creates the first conversation" with the store's opaque "SQLite operation failed.". Every database in that run's data directory passes `PRAGMA integrity_check` and holds 259 pages against the 1,000-page limit, the test passes in isolation in 0.99 seconds, and it passes in the final run, so it is a transient under a sustained run and not a defect of this pass. No Rust source changed here and the error is server-side.
- **Measured, before and after:** the document's top **229 to 136** pixels on a 390 by 844 phone; the Space chrome **four bands (37 + 32 + 44 + 39) to two (a 34-pixel bar and a 39-pixel editor head)**; the document body **16 to 14** pixels, 13 on a phone; the document title **36 to 28**, 22 on a phone; a section heading **24 to 23**, 19 on a phone; the app body **15 to 14**; the settings page title **34 to 28**, 22 on a phone; the phone bar **288 pixels** of content in the **294 pixels** the phone gives it, with 6 pixels of room for a four-digit page count.
- Screenshots in `plans/closure/space/016/screenshots/`: `m016-scale-1440.png`, `m016-scale-390.png`, `m016-bar-390.png`, `m016-chat-1440.png` and `m016-chat-390.png` from the gate, and `overflow-chat-390.png`, `overflow-agents-390.png`, `overflow-settings-390.png`, `overflow-tasks-390.png`, `overflow-scheduled-390.png` and `overflow-space-390.png` from the app-wide button audit.

## What is not closed

- **The chat's work panel closes itself when the conversation reloads after a
  run.** M015's limit, unchanged: it is the chat surface, not the Space page.
- **The storage mirror is still a textbox in the accessibility tree**, and
  **an empty paragraph is not a block**. M014's limits, unchanged.
- **The draft can be lost in a narrow window.** A page reload sets the draft
  from the head, so an edit made while that reload is in flight is wiped. The
  full suite also shows the composer losing the draft when a response completes
  (`foundation.spec.ts:747`); it fails identically on the M015 build, so it is
  the same race and it is still open.
- **The reading scale is a judgement, not a measurement.** The owner said the
  text was "way too large"; the ramp is now one step smaller on the phone and
  one step smaller on the desktop, and the owner accepted the result on
  2026-12-11 ("Scale is right"). It is closed as a judgement, not as a
  measurement: if the owner asks for it to move again, the ramp moves again -
  one place, not 519.
- **The phone's bar is tight by design.** Seven controls fit 288 pixels of
  the 294 the phone gives the bar, with 6 pixels of room for a four-digit page
  count. An eighth control does not fit and would have to go into the More menu
  or the page list sheet.
- **The workspace chrome above the page is unchanged.** The eyebrow and the
  refresh summary are the workspace's own status, and the M003 and M013 gates
  read them.
- **A sustained e2e run can fail a store write.** An earlier full-suite run
  failed the blank composer path with the store's opaque "SQLite operation
  failed."; the databases were intact and the test passes in isolation and in
  the final run, so it is a transient under load and not a data loss, but it is
  not diagnosed further here.
- **The e2e gate needs a fresh data directory at the repository root.** The
  product refuses to create more than 1,000 active pages, so a gate that
  reuses one data directory across runs eventually fails mid-suite.

## Disclosure

The M016 gate writes its evidence into `plans/closure/space/016/screenshots/`.
The owner's other screenshots under `plans/closure/**` are already dirty in the
working tree and were not staged, rewritten or reverted by this pass. The four
`plans/closure/chat/01*` measurement files that are dirty in the working tree
are not this pass's and were left alone.

