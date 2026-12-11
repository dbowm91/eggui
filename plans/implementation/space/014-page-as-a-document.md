# Space M014 - The page is a document, not a split editor

Status: **conditionally closed** (2026-12-11). No schema, no migration, no export change, no new route and no new tool entry. Presentation and interaction only: the Space page stops showing the owner a Markdown source beside a rendered preview, the owner edits the page as formatted blocks, the page details and the living panels stop being expanded on their own, and the document gets the single comfortable column the owner asked for. The Markdown stays canonical behind the scenes: it is the stored body, the export format and the wire format. The corrective pass is part of this plan: each section draws only its own text, a checklist item addresses its line in the page, a drag release no longer opens a section menu, the title is the document's first line, the block and section controls stay out of the reading until the owner is in them, and bold, italic, code and links are controls on the page, so the Markdown is only ever storage. Evidence and deviations: the closure record `plans/closure/space/014-status.md`; `web` 143 files / 1,329 tests, svelte-check 0/0, build 0, and the nine Space browser gates 24/24, with the three M014 tests proven red against `13a8e6a`.

Repository baseline: `13a8e6a`, schema 71, portable format 13. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decision 6 (the Space surface is the owner's working surface), [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) (the bundle is embedded in the server).

Primary class: presentation and interaction (a usability correction on a shipped surface).

## 1. Objective

The owner asked, on 2026-12-11, after the M013 refinement: the Pages view is "still horrifically jumbled"; "why are we automatically expanding details like that?"; "why are we showing markdown alongside a preview?"; "it is fine if we are doing markdown behind the scenes but the user should not be interacting with this in markdown"; "this is intended for users that probably don't know markdown formatting, so we should provide an editor"; "needs a much, much cleaner look"; and to use the two reference screenshots in `/Users/davidbowman/projects/references/eggui` to improve it iteratively.

The reference images say what the page should be. `spaces.png` is a slim left navigation beside **one wide document column**: a title, a one-line "In [space]" meta line, a rich body, a per-block action menu, and **nothing else on the page** - no details column, no panels below the fold. `text_edit.png` is a formatted document with a per-block type menu (Heading 1, Heading 2, Heading 3, Bulleted list, Numbered list, Checklist) and **no source view at all**.

So the page becomes:

- **One editing surface.** The Markdown source pane and the "Preview" pane are gone. The owner edits the page where they read it: each block is formatted content that becomes editable in place, and the Markdown is produced behind the scenes.
- **A block model.** The body is parsed into blocks (heading, paragraph, bulleted list, numbered list, checklist, quote, code, chart, prompt, widget, table, divider). Every block keeps the exact source slice it came from, so a body the owner has not edited is byte-identical after a round trip.
- **A block type menu.** A per-block "T" control offers the same types as the reference: text, Heading 1, Heading 2, Heading 3, bulleted list, numbered list, checklist, quote and code.
- **A block action menu.** A per-block "..." menu offers the reference's actions: insert below, duplicate, copy link (headings) and delete.
- **Nothing expanded on its own.** The page details (revision, chats, files, bot watches, revisions) and the living panels (refresh, sources, proposals) move into a **Page details** drawer that is closed until the owner opens it. The document is the page.
- **One comfortable column.** The editor holds a single centred column with a readable measure; the tree stays a slim rail beside it.

## 2. Readiness and dependencies

HARD: none. INTERFACE: the M005 section machinery (folds, handles, move, duplicate, copy link, delete) keeps operating on the body string; the M006 insert menu and the chart, prompt and widget renderers keep their render paths; the M008 checklist toggle keeps its line-addressed write; the M007 agent pane and its poll and merge keep their shape. OPERATIONAL: the Chromium Space gate.

## 3. Inspected current-state evidence

- `web/src/lib/components/space/PageEditor.svelte:637-673` rendered a `<textarea aria-label="Markdown editor">` labelled "Markdown" beside a `<section aria-label="Rendered preview">` labelled "Preview", each in half of a two-column grid. The owner read the same content twice, once as syntax.
- `SpacePage.svelte:520-560` rendered `PageDetails` as a permanent third column and `PagePageLivingGrid` as a permanent three-panel row under the document, so the page carried five regions before the owner read a word.
- The reference `spaces.png` has no details column and nothing below the fold; `text_edit.png` has no source view.
- The M005, M006, M008, M001-M004 and M013 browser gates and `PageEditor.test.ts`, `space-state.test.ts` all address the editor through `getByRole('textbox', { name: 'Markdown editor' })`. A Playwright probe on 2026-12-11 confirmed a textarea that is present, 1 by 1 CSS pixels and `opacity: 0` is still `fill()`-able and still readable with `toHaveValue()`, so the storage mirror can stay in the document without the owner seeing it.

## 4. Invariants and non-goals

Invariants: no schema, no route, no tool and no server change; Markdown stays the stored, exported and wire format; a body the owner has not edited is byte-identical after a parse and re-serialize; the M005 section actions, the M006 insert menu, the M008 checklist write, the M007 agent pane and its merge keep working; the checklists stay line-addressed against the body; the chart, prompt and widget blocks keep their existing renderers and their existing selectors; the phone keeps exactly one visible **Archived** control and one **Agent** control; the tree keeps its row menu and its keyboard tree.

Non-goals: a new rich-text dependency (the block editor is built in house over the existing renderer), inline formatting commands beyond what the model already carries, real-time collaboration, comments, page sharing, a slide or sheet editor, and any change to the stored body format.

## 5. Expected changes

### 5.1 The block model (WP A)

`web/src/lib/page-blocks.ts` parses a body into blocks with their exact source slices, their absolute lines and their plain text, and serializes an edited block back to Markdown. `web/src/lib/markdown.ts` gains `renderInlineMarkdown()`, the inline-only render the editable blocks use.

### 5.2 The block editor (WP B)

`web/src/lib/components/space/PageBlockEditor.svelte` renders the blocks as formatted content, makes a block editable in place, carries the type menu and the action menu, and writes an edited block back into the body.

### 5.3 The editor shell (WP C)

`PageEditor.svelte` loses the source pane and the preview pane. The Markdown mirror stays as a 1 by 1 pixel, transparent textarea behind the scenes, so the body stays one string with one writer and the existing gates keep addressing it.

### 5.4 The page layout (WP D)

`SpacePage.svelte` replaces the details column and the living-panels row with a **Page details** drawer that is closed by default, and gives the editor a single centred column.

### 5.5 The gates (WP E)

The gates that addressed the editor through the visible source pane are pointed at the new surfaces: the document surface, the block type menu, the block action menu and the storage mirror. The new gate `web/e2e/space-m014.spec.ts` asserts the new contract and captures the evidence.

## 6. Tests

Unit: the block model round trips byte-identically and the existing Space unit suite stays green. Browser: the Chromium Space suite must be green, including the M005, M006, M007, M008, M013 and the reading-order gates, with the deliberate contract changes recorded.

## 7. Acceptance

1. The owner never sees a Markdown source or a separate preview; the document is one editable surface.
2. A block offers a type menu with the reference's types and an action menu with insert below, duplicate, copy link and delete.
3. An untouched body round trips byte-identically.
4. The page details and the living panels are closed until the owner opens them.
5. The document is one centred column with a readable measure.
6. The M005, M006, M007, M008 and M013 gates are green against the new contract.
7. The Chromium Space suite is green and the new gate is proven to fail without the correction.

## 8. Stop conditions

A stop if the change needs a schema, a route or a server change; if the stored body format changes; if an untouched body cannot round trip byte-identically; if the M005, M006, M007 or M008 behaviour can only be kept by weakening a gate; if a new external dependency is needed.
