# Space M005 - A page as a document: sections, folds and reordering

Status: **closed** (2026-12-10) - no schema, no migration, no export change, no new route and no server change. Hard dependencies held: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) is accepted and Space M001-M004 are closed. This plan implements ADR-0040 decision 2 as it stands: Markdown stays the only content model, and the section is a derivation over it, not a new store. Evidence and deviations: [closure record](../../closure/space/005-status.md); the browser gate named in that record passed on 2026-12-10 (both section gates green on Chromium).

Repository baseline: `ade97d4` on `feat/reconcile-agent-web-memory-20261122`, schema 69 (the newest migration is `0069_global_provider_usage.sql`), portable format 13. Do not stage, rewrite or revert unrelated owner work; the tree carried 598 pre-existing dirty files at planning time.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md), [architecture/space.md](../../../architecture/space.md), the parity review [2026-12-09-space-parity-review.md](../../research/2026-12-09-space-parity-review.md) findings F9 and increment 1.

Primary class: capability (document editing).

## 1. Objective

The owner can fold a heading's section, move it up or down, duplicate it, delete it, and copy a link that lands on it. The section is the unit a later milestone edits with an agent. Every content change remains one revision-checked body write through the existing save path.

This milestone does not add a block model, per-section storage, comments or a WYSIWYG editor.

## 2. Readiness and dependencies

HARD: ADR-0040 accepted (Markdown canonical, revision-checked head); Space M001 closed (pages and revisions); Space M004 closed. INTERFACE: `spaceState.save()` and its conflict mapping (`web/src/lib/space-state.svelte.ts:286-317`); `updatePage` with `expected_revision` (`space-api.ts`); the draft-driven preview (`PageEditor.svelte:48`) and the single textarea (`PageEditor.svelte:94`); the server's section semantics `replace_page_section` (`crates/eggui-server/src/main.rs:4073-4140`) and its helpers `page_fence_marker`, `page_heading_from_line` and `normalized_page_heading`; `renderMarkdown` (`web/src/lib/markdown.ts:124-134`). OPERATIONAL: a Chromium browser gate at 1440, 900 and 390, and the existing Space specs.

## 3. Inspected current-state evidence

- A page is a title and a body, with no addressable unit below the page (`crates/eggui-store/migrations/0064_pages.sql`; `architecture/space.md`, Page model).
- The server already defines a section precisely: a heading found while no fence is open, ending at the next heading whose level is less than or equal to its own, with the heading line preserved byte for byte (`main.rs:4093-4130`). Heading text is compared after normalization (`normalized_page_heading`). A heading inside a fenced block is not a section (`main.rs:4090-4113` skips while a fence is open).
- Nothing in the web uses that unit. The editor is one title input, one textarea and one rendered preview (`PageEditor.svelte:94`, `:48`, 137 lines in total); the per-page actions are the toolbar buttons only (`SpacePage.svelte:283-300`).
- The preview renders the draft, not the saved page (`PageEditor.svelte:48`, `preview = $derived(renderMarkdown(body))`), so any fold or reorder UI must operate on the draft body or it will disagree with what the owner sees.
- A write is one revision-checked call. `save()` sends title and body with `expected_revision: page.revision`, replaces the head on success, reloads the tree, and maps a 409 to the conflict banner with the draft preserved (`space-state.svelte.ts:298-317`). A reorder routed through `save()` therefore inherits the revision check, retention and author attribution with no new server path.
- There is no fold, anchor, handle or reorder affordance anywhere in the Space components, and no client-side section splitter: the only implementation of the rule is the Rust one above.
- The preview host is a scroll container (`.space-editor-preview { overflow: auto }` in `PageEditor.svelte`), so an anchor scroll can be done client-side without a layout change.

## 4. Invariants and non-goals

Invariants: Markdown stays canonical and no second content store is added; every content change is one revision-checked write; a body-only operation never deletes or rewrites the heading line it names; a move preserves the moved bytes exactly, including trailing newlines, and never reflows text; a fold never writes to the server; a section link resolves to the same section after a reload, and degrades to the page top when the heading no longer exists; every pointer action has a keyboard equivalent; a move or delete while the page is dirty leaves the draft intact and reports a conflict as the existing banner does.

Non-goals: a block editor or block ids; per-section revisions or comments; a table of contents block; dragging a section into another page; a rich-text or contenteditable editor; any change to the sanitizer or the Markdown options; any change to the page API.

## 5. Expected changes

### 5.1 The section module (new, client-side)

`web/src/lib/page-sections.ts` holds pure functions over a body string:

- `splitPageSections(body)` returns an ordered list of sections with `level`, `headingText`, `headingKey`, `startLine`, `endLine`, `bodyStart`, `bodyEnd`. A leading preamble before any heading is section zero and has no heading.
- `moveSection(body, key, delta)`, `deleteSection(body, key)`, `duplicateSection(body, key)` and `sectionAnchor(key)`.
- `headingKey` is level plus normalized text plus the occurrence index of that normalized text, so two identical headings stay distinct and a fold survives an unrelated edit above them.

The splitter mirrors the Rust rules exactly: ATX headings only, a heading needs a space after the hashes, and a fenced block opened by three or more backticks or tildes closes only on the same marker with at least the same count. The Rust cases become the client fixtures, so the two implementations cannot drift silently.

### 5.2 The preview becomes per-section

`PageEditor` renders the preview section by section instead of one block of HTML. Each heading row gains a fold control (`aria-expanded`, `aria-controls`) and a handle button. Folded, the section body is hidden but the heading stays visible and focusable. Everything else about the preview, including `renderMarkdown` and the sanitizer, is unchanged.

### 5.3 Fold state

Folds persist per page in `localStorage` under `eggui.pageFolds.<pageId>` as a list of heading keys. Unknown keys are ignored on load and pruned on save. A fold is a view preference and never reaches the server.

### 5.4 The handle menu

One button per section opens a portalled menu with: Insert below, Move up, Move down, Duplicate, Copy link, Delete. Insert below opens a one-line input and inserts a heading of the same level after the section (then focuses the editor at the insertion point). Delete asks once with the existing confirm pattern and names the section. Copy link writes the absolute URL `#/space/pages/<id>#sec-<slug>-<n>`. The menu follows the sidebar-row precedent from Chat M015: portalled, focus moves in, Escape returns focus to the handle.

Every mutation produces a new draft body. Saving stays explicit: the existing Save button and Cmd+S. A move while the page is dirty therefore behaves like any other edit, and a stale save shows the existing conflict banner.

### 5.5 Drag and keyboard

Pointer drag on the handle reorders a section against its siblings. The keyboard path is Alt+ArrowUp and Alt+ArrowDown on the handle, which do the same move; both paths announce the new position through a polite status region. Focus returns to the moved section's handle after the DOM settles.

### 5.6 Anchors

On mount, a `#sec-...` fragment scrolls the matching section into view and applies a temporary highlight. The route parser already ignores fragments; the page reads `window.location.hash` itself, so no router change is needed. A missing anchor leaves the page at the top and writes one line into the existing action-message region.

### 5.7 CSS

The handle meets the house 44-pixel target below 640 px and at least 24 pixels on desktop (WCAG 2.5.8 AA); focus-visible outlines use the existing accent; the folded state does not shift the textarea or the preview's scroll position.

## 6. Ordered work packages

**A - The splitter and its fixtures.** Implement `page-sections.ts` and port the Rust cases: heading inside a fence, fence with tildes, mismatched fence counts, heading without a space, heading at end of body, CRLF input, nested levels and two identical headings. Acceptance: the fixtures and the Rust tests assert the same boundaries for the same input.

**B - Per-section preview and folds.** Render per section, add the fold control and persistence, and verify that editing above a folded section does not unfold it and that deleting a section prunes its key.

**C - The handle menu.** Insert below, move, duplicate, delete and copy link, each producing a draft change; Save integration; conflict preservation.

**D - Drag, keyboard and anchors.** Pointer drag, Alt+Arrow moves, focus restoration, the status announcement, and the fragment scroll with its missing-anchor message.

**E - Evidence and docs.** The browser gate at three widths, the accessibility scan, the architecture note and the roadmap update.

## 7. Crash, cancel, error and concurrency semantics

A section operation is a draft mutation, so a crash or a reload loses at most the unsaved draft, exactly as today. A save that loses the revision race shows the existing conflict banner and keeps the draft; no operation auto-merges. A section that disappears between the split and the click (because the draft changed) is located by key at click time and refused with the action message rather than acting on a stale offset. A drag cancelled with Escape restores the original order and focus.

## 8. Migration and compatibility

None. No schema, no export change, no route change. `#/space/pages/<id>#sec-...` is additive; a URL without a fragment behaves as today. An old client against a new server is unaffected because the server is unchanged.

## 9. Tests

Focused: unit tests for the splitter, move, delete, duplicate and anchors; component tests for folds, the menu and focus restoration. Broad: the existing Space unit tests, `npm run check`, `npm run test`, `npm run build`, and the Space browser specs. Browser gate: at 1440, 900 and 390 - fold and unfold a long section, move a section and confirm the text moved byte for byte, reload and confirm the fold persisted, open a copied link in a new tab and land on the section, use the keyboard path, and confirm the handle target size on the phone.

## 10. Verification commands

```sh
cd web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm run check && npm run test && npm run build
npx playwright test space-phone-list.spec.ts space-phone-pages.spec.ts space-reading-order.spec.ts space-page-sections.spec.ts --reporter=list
```

No cargo gate is required because no Rust changes; if the implementer touches Rust, the workspace gates in `plans/003-planning-process.md` apply.

## 11. Docs

`architecture/space.md` gains a Sections paragraph under Page model: the section is derived, the heading line is preserved, folds are client state, and a section anchor is a route fragment. The space roadmap records the milestone.

## 12. Acceptance

1. A section is defined exactly as the server defines it, and the client fixtures prove parity on the cases in WP A, including the three the Rust tests already cover (`main.rs:28855-28890`).
2. Folding hides a section body without hiding its heading, survives a reload for the same page, and never writes to the server.
3. Move up and move down exchange a whole section with its sibling, preserve the moved bytes exactly, and are reachable by pointer and by keyboard.
4. Delete and Duplicate act on the section the handle belongs to and name it in the confirmation.
5. A copied section link opens the page scrolled to that section; a stale link lands at the top with one visible message.
6. A reorder performed while the page is dirty behaves like any edit: Save persists it, a stale revision shows the conflict banner, and the draft is preserved.
7. The phone handle meets 44 pixels and the desktop handle at least 24; the accessibility scan passes on all three widths.

## 13. Stop conditions

Stop and report if the handle, menu or drag cannot be built over the existing textarea without converting the editor to contenteditable or introducing a block model; if the preview cannot be made per-section without changing `renderMarkdown` or the sanitizer options; or if the client splitter cannot match the Rust rule without server changes.

## 14. Closure evidence and handoff

A closure record at `plans/closure/space/005-status.md` in the house format: implementation commits, a requirements-to-evidence matrix over the seven acceptance items, exact commands and results, browser frames at three widths (folded, moved, anchored), migration impact (none), known risks, and a disposition. Update the roadmap and registry on closure. Handoff: Space M006 (insert menu and rich blocks) and Space M007 (the agent beside the page) both build on this section model; neither is startable before this closes.
