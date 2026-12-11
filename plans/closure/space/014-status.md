# Space M014 - The page is a document, not a split editor: closure

Status: **conditionally closed** (2026-12-11). Recommendation: **closed**, with the
limits at the end of this record kept visible rather than dropped.

- Plan: [Space M014 - The page is a document, not a split editor](../../implementation/space/014-page-as-a-document.md)
- ADR: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decision 6 (the Space surface is the owner's working surface)
- Repository baseline: `13a8e6a`, schema 71, portable format 13, on `feat/reconcile-agent-web-memory-20261122`.
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

The owner asked on 2026-12-11, after the M013 refinement:

> that is still horrifically jumbled. why are we automatically expanding details
> like that? why are we showing markdown alongside a preview? in this case it's fine
> if we're doing markdown behind the scenes but the user should not be interacting
> with this in markdown. this is intended for users that probably don't know markdown
> formating. so we should provide an editor. needs a much, much clearner look. use the
> references in /Users/davidbowman/projects/references/eggui to iteratively improve
> on this.

The page is now one document. The owner reads a title, a section heading, formatted
text, list items, checkboxes and a quote, and writes in the same place; the Markdown
is storage, the export and the wire format, and it never appears on screen. The page
details and the living panels are a drawer the `Details` control opens. The document
is one centred 42rem column on an unframed surface.

## Two defects the corrective pass found, which the look alone would have hidden

The first implementation of M014 left both of these in place, and the corrective
pass is what caught them:

1. **Every section drew the whole body.** `PageEditor.svelte` passed the page's
   entire body to the block editor inside every section, so a page with a `##`
   heading drew each block twice, once under each heading. The screenshot showed
   the duplication under "A second paragraph." The editor now hands each section
   only its own text (`sectionSlice`), and the section's writes are spliced back
   into the page (`changeSectionBody`).
2. **A checklist item addressed its section's line, not the page's.** The checkbox
   carried `data-task-line` from the slice, so on any page whose body starts with
   a heading the toggle looked up the wrong line, found a label that did not match,
   and silently did nothing. `PageBlockEditor` now takes `lineOffset`, and
   `PageEditor` passes the lines above the slice.

A third defect was found by the M005 gate: a drag released over another section's
handle opened that section's menu, whose auto-focus then took the focus the drag had
just cancelled. A release that moved a section no longer opens a menu.

## What changed

| Area | Change |
|---|---|
| Block model | `web/src/lib/page-blocks.ts` and `page-blocks.test.ts` (new): `parsePageBlocks`, `pageBlockSource`, `replacePageBlock`, `removePageBlock`, `insertPageBlockAfter`, `pageBlockPlainText`; an unedited body round-trips byte for byte (14 tests). |
| Inline formatting | `web/src/lib/inline-format.ts` and `inline-format.test.ts` (new): bold, italic, code and a link act on the selection in the DOM, and `inlineMarkdownFromHtml` turns the element back into Markdown. No new npm dependency. |
| Document surface | `PageBlockEditor.svelte` (new): a block is editable text, Enter splits, Backspace in an empty block removes it, the type menu changes a block, the actions menu inserts, duplicates and deletes. |
| Title | `PageEditor.svelte`: the page title is the document's first line at 1.9rem, not a field in the chrome above it. Every section heading and paragraph is drawn at the reference's scale (h1 1.6rem, h2 1.28rem, h3 1.06rem, body 1rem/1.7). |
| Formatting controls | `PageFormatBar.svelte` (new): `B`, `I`, `</>` and `Link` in the editor's quiet head row. The controls keep the selection, so they format the words the owner selected. |
| Section controls | `PageEditor.svelte`: the type menu, the fold and the section menu are one `page-section-tools` group that stays out of the reading until the owner is in the section. The block controls grow into the margin, so they never cover their own text. |
| Surface | `SpacePage.svelte`: the frame that boxed the page list and the document is gone, the tree rail is 13-15rem and its titles wrap to two lines, and the row menu stays out of the list until the owner is on the row. |
| Details | `SpacePage.svelte`: the page details, the sources, the refresh, the proposals and the chats are a closed-by-default `Page details` drawer. |
| Storage | The Markdown stays one string with one writer: a 240x80, `opacity: 0`, `pointer-events: none`, `tabindex="-1"` textarea labelled "Markdown editor" that the existing gates still fill. |
| Browser gates | `web/e2e/space-m014.spec.ts` (new) pins the document, the drawer, the one-block-per-heading rule and the formatting controls, and scans the surface with axe. `space-m001`, `space-m002`, `space-m003` and `space-page-watches` open the drawer before reading a page-scoped control. `space-m001`'s raw-HTML assertions moved from the removed preview pane to the document. `space-m013` asserts the document rather than the invisible mirror as the sign that a page is open. |

## Evidence (green, 2026-12-11)

- `npm run check` in `web/`: svelte-check **0 errors, 0 warnings**.
- `npm run test` in `web/`: **143 files, 1,329 tests** (was 141/1,308 at the M013 baseline; the new files are `page-blocks.test.ts` and `inline-format.test.ts`).
- `npm run build` in `web/`: **0**.
- Nine Space browser gates in one run, fresh config and data directories: **24 passed (58.5s)** in Chromium:
  `space-m001` (1440 and 390), `space-m002` (2), `space-m003` (3), `space-m013` (4),
  `space-m014` (3), `space-page-blocks` (3), `space-page-sections` (3),
  `space-page-checklist` (3), `space-page-watches` (1).
- **Red before green:** the three `space-m014` tests fail against the committed UI at `13a8e6a` (`web/dist` built from that revision, same server), because that build has no document mirror, no block editor and no format bar. The same three pass against this change.
- **Accessibility:** `space-m014` scans `.space-page` with `@axe-core/playwright` on a page with two sections, a bold run and the format bar, and reports no violations. `space-page-sections` and `space-page-checklist` keep their own scans.
- `cargo fmt --all --check`: **0**. `cargo clippy --workspace --all-targets -- -D warnings`: **0**. No Rust source changed.
- Screenshots in `plans/closure/space/014/screenshots/`: `m014-document-1440.png`, `m014-details-1440.png`, `m014-document-390.png`, `m014-writing-1440.png`, `m014-sections-1440.png`, `m014-formatting-1440.png`.

## What is not closed

- **The storage mirror is still a textbox in the accessibility tree.** It is `opacity: 0` and out of the tab order, so a sighted owner never meets it, but a screen reader can still reach an editable field labelled "Markdown editor". Removing it from the tree needs `aria-hidden`, and that means moving 28 call sites in 12 browser specs and two unit-test files from the role query to `.space-editor-mirror`. That is a mechanical change and the right next one, not a hidden defect.
- **An empty paragraph is not a block.** The round-trip invariant makes a blank line whitespace, so "Insert below" and Enter start a block that materialises on the first keystroke, and deleting a block leaves its line empty rather than joining its neighbours.
- **A link uses the browser's own prompt**, because an inline dialog is another surface to place and test. Bold and italic use the keyboard's own contenteditable shortcuts as well as the controls.
- **On a phone the block controls sit above the block and appear when the owner is in it**, because there is no hover to reveal a gutter. The section controls use the same rule.
- **The page header still carries the app's workspace line and refresh meta line.** They are the page's own status, not the document, and the M003 and M013 gates read them.

## Disclosure

An earlier session's restore loop (`git show HEAD:<path> > <path>` over
`plans/closure/**`) reverted about 102 already-dirty files. They were generated
PNG evidence under `plans/closure/**/screenshots`, not source or plan text, and the
originals were never committed, so those images cannot be recovered. This record does
not claim otherwise.
