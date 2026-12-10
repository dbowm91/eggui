# Space M006 - Blocks in a page: the insert menu, charts and prompt cards

Status: **closed** (2026-12-10) - no schema, no migration, no export change and no server change, on top of [M005](005-page-sections-folds-and-reordering.md) (the section model and the per-section preview host). This milestone makes the page able to *hold* what the owner and an agent already produce: charts, references and reusable prompts. Evidence and deviations: [closure record](../../closure/space/006-status.md); the browser gate named in that record passed on 2026-12-10 (all three block gates green on Chromium).

Repository baseline: `ade97d4`, schema 69, portable format 13. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md) (charts and widgets), [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decisions 2 and 5, [ADR-0016](../../adrs/ADR-0016-local-asset-library.md) (Library references), the parity review findings F1 and increment 1.

Primary class: capability (document authoring).

## 1. Objective

A page stops being plain prose. From the editor the owner can insert a heading, a checklist, a table, a code block, a chart, a prompt card, a Library image or a link to another page, and the preview renders what those become. A chart fence written by an agent into a page renders as a chart instead of a code block. A prompt card starts a page chat with its text.

This milestone does not render native widgets or plugin widgets inside a page, does not add a WYSIWYG surface, and does not change the message renderer.

## 2. Readiness and dependencies

HARD: Space M005 closed (per-section preview, draft-driven). INTERFACE: `splitMessageSegments` (`web/src/lib/markdown-segments.ts:54-131`); `ChartView` props `{ raw, locale, messageId, attachments, fenceIndex, identity, allowSnapshot }` (`web/src/lib/components/chat/ChartView.svelte:29-46`); the page image URL `pageAttachmentUrl` returning `/api/v1/attachments/<id>` (`space-state.svelte.ts:67-73`); the Markdown image rule (`markdown.ts:98-110`); the existing Insert file flow and `page_assets` (`SpacePage.svelte:170-190`); `createPageChat` and the `#/chat/<id>` route (`SpacePage.svelte:218-226`). OPERATIONAL: Chromium at 1440, 900 and 390.

## 3. Inspected current-state evidence

- The page preview calls `renderMarkdown(body)` directly (`PageEditor.svelte:48`). Chart and ui fences are split out only in the message path (`MessageBody.svelte:6`, `:88` calls `splitMessageSegments`), so a chart fence in a page renders as a fenced code block today. This is finding F1 of the review.
- `splitMessageSegments` is a pure function over a string and returns text, chart and ui segments with their raw source; it does not need a message to run (`markdown-segments.ts:54`). `ChartView` takes its source and identity from props, and only the locale and the snapshot helpers come from app state (`ChartView.svelte:29-46`). A page can therefore mount the same component with a page-scoped identity.
- `PluginWidget` is not reusable the same way: it is coupled to app state and to a conversation (it resolves the plugin at `web/src/lib/components/chat/PluginWidget.svelte:46`, reads its tools at `:104`, sends widget text at `:249` and passes `app.selectedConversationId` at `:266`). A page is not a conversation, so widget fences are out of scope here.
- The Markdown image rule rewrites only absolute http(s) sources and leaves a same-origin path alone unless the `document` env is passed (`markdown.ts:98-110`); pages call `renderMarkdown` without `document`, so an image at `/api/v1/attachments/<id>` renders, and `pageAttachmentUrl` builds exactly that path and rejects anything that does not stay on the origin (`space-state.svelte.ts:67-73`).
- A Library insertion already creates a `page_assets` reference and is refused when the attachment id is invalid (`SpacePage.svelte:170-190`; ADR-0040 decision 5). An inline image must use the same reference, or a purge would delete bytes the page still shows.
- The page body is a plain textarea (`PageEditor.svelte:94`). A textarea cannot host a caret-anchored popover without a mirrored element, and the house has no mirrored-editor primitive. The insert menu therefore anchors to the editor, not to the caret.
- `chart` fences are specified as one JSON object with `version: 1` (`crates/eggui-server/src/main.rs:123`), which a person will not hand-write. The realistic sources are an agent write, a paste, and a template the menu inserts.

## 4. Invariants and non-goals

Invariants: Markdown stays canonical; an insert is a draft edit at the caret behind the same revision-checked save; a chart renders through the existing parser and sanitizer and never executes model-authored JavaScript; an invalid chart names its parse error and never renders a blank box; an image insert creates the `page_assets` reference in the same action that writes the Markdown; a page link stays a route, never an absolute origin; the message renderer is untouched, so a chart in a chat message looks exactly as it does today.

Non-goals: native widget and plugin widget rendering in a page (they need a conversation); a slash menu anchored to the caret; generating a chart from prose in this milestone (an agent already can); tables of contents; embeds of chats or files as anything other than a link and an attachment; image generation.

## 5. Expected changes

### 5.1 The insert menu

A single `PageInsertMenu.svelte` opened by an Insert button in the editor header and by typing `/` at the start of an empty line (detected from `selectionStart`, never consuming the character until an item is chosen). Items and what they insert:

| Item | Inserted at the caret |
|---|---|
| Heading 2 / Heading 3 | the hashes and a placeholder title, caret after it |
| Checklist | three unchecked task items |
| Table | a 2x2 table with a header row |
| Code block | a fenced block with a language hint |
| Chart | a chart fence containing the version-1 template and a comment naming the fields |
| Prompt | a prompt fence with placeholder text |
| Image from Library | opens the existing picker, then inserts the image line and the page_assets reference together |
| Link to page | a picker over the page tree that inserts `[title](#/space/pages/<id>)` |

The menu is portalled, closes on Escape, returns focus to the textarea at the insertion point, and is keyboard-navigable. It inserts text only; it never saves.

### 5.2 A page fence renderer

`PageBody.svelte` becomes the single preview renderer: it calls `splitMessageSegments` on the section body, renders text segments with `renderMarkdown`, and mounts `ChartView` for a chart segment with `messageId = 'page:' + pageId + ':' + sectionKey` and `allowSnapshot = false`. A `ui` segment renders as a labelled code block with the note that widgets need a chat. An unclosed chart fence renders the existing "still being generated" style card only when the page is being written by an agent; otherwise it renders the error card.

### 5.3 Prompt cards

A `prompt` fence renders as a card: the prompt text, and a **Chat about this** button that creates or reuses the page chat and opens it with the prompt pre-filled in the message draft. Until Space M007 lands, the button uses today's path: `createPageChat` then `router.navigate('/chat/<id>')`. M007 later points the same button at its pane.

### 5.4 Chart failure legibility

An invalid chart spec renders a card that names the parse error, caps it at 1 KiB, and offers the raw fence behind a disclosure. This mirrors In-chat UI M008's widget failure card rather than inventing a second error style.

### 5.5 Image and link insertion

Image insert reuses the existing `insertFile` handler so the page_assets reference lands first; the Markdown line is inserted only after the reference succeeds. Link-to-page insertion uses the tree's title and id and never an absolute URL.

## 6. Ordered work packages

**A - The page fence renderer.** Move the preview to `PageBody`, add the chart segment, keep text segments on `renderMarkdown`, and prove a chart written into a page renders at all three widths.

**B - Chart error legibility.** The invalid-spec card, the raw toggle and the cap; a fixture per error class already produced by the chart parser.

**C - The insert menu.** The menu, the `/` trigger, every item, focus handling and the keyboard path.

**D - Prompt cards and page links.** The prompt fence, the button, the prefill path, and the link-to-page picker.

**E - Image insertion.** The two-step insert through `insertFile`, the reference-first order and the purge-refusal check.

**F - Evidence and docs.** Browser captures, the architecture note, the roadmap update.

## 7. Crash, cancel, error and concurrency semantics

Every insert is a draft edit; a crash loses the unsaved draft, as today. Choosing an item and then cancelling the Library or page picker leaves the body unchanged. A chart whose spec references an attachment that no longer exists renders the existing chart error, not a crash. A page-bound chart queries nothing (`allowSnapshot = false`) and the data worker is the same one the chat uses; a worker failure renders the chart error card.

## 8. Migration and compatibility

None. The `prompt` fence is new syntax that only the page renderer interprets; in a chat message it stays a code block, which is the current behaviour. Existing pages render unchanged because their text segments take the same path.

## 9. Tests

Focused: unit tests for the insert functions (insert at caret, insert at line start, insert with selection replaced), for the chart error card, and for the image two-step order. Component tests for menu focus and the prompt button. Broad: the existing Space and chart suites. Browser gate: insert each item at 1440, insert a chart and see it render, paste an invalid chart and see the error, click a prompt card and land in the page chat with the text prefilled, insert a Library image and confirm it renders and that purging the asset is refused, open a page link and land on the page, and repeat the menu and one insert on the phone.

## 10. Verification commands

```sh
cd web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm run check && npm run test && npm run build
npx playwright test space-page-blocks.spec.ts space-m001.spec.ts --reporter=list
```

## 11. Docs

`architecture/space.md`: the page renderer reuses the segment splitter, charts render, widgets do not (and why), prompt fences start a page chat, and images are attachment references. `plans/001-terminology-and-domain-model.md` gains the prompt block and page section terms on acceptance.

## 12. Acceptance

1. Every insert item adds exactly the promised Markdown at the caret and leaves the draft dirty, never saved.
2. A chart fence in a page renders through `ChartView` at 1440 and 390; an invalid spec names its error and offers the raw text.
3. A `ui` fence renders as a labelled code block with a one-line explanation, not as a broken widget.
4. A prompt card opens a page chat with its text prefilled.
5. A Library image renders in the page and creates a `page_assets` reference; purging that asset is refused while the page holds it.
6. A page link navigates to the target page inside the app.
7. The chat message renderer is unchanged: the existing chart and widget specs pass without edits.

## 13. Stop conditions

Stop and report if rendering a chart in the preview requires changing `renderMarkdown` or the sanitizer; if `ChartView` cannot mount outside a message without new global state; or if the two-step image insert cannot be made atomic enough that a failed reference never leaves an image line pointing at nothing.

## 14. Closure evidence and handoff

Closure record at `plans/closure/space/006-status.md` with commits, a matrix over the seven items, commands, frames (a rendered chart, an invalid chart, a prompt card, a phone insert menu), migration impact (none), risks and a disposition. Handoff: Space M007 reuses the prompt card's chat entry point for its pane; Space M008 (checklists) renders task lists in the same `PageBody` host.
