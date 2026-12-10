# Space M008 - Living checklists

Status: **closed** (2026-12-10) - no schema, no migration, no export change, on top of [M006](006-page-blocks-insert-menu-and-charts.md) (the page preview host `PageBody`). This milestone makes a page a living document in the owner's sense: a todo item that a person or an ordinary chat agent can check off, where the check survives a reload and is attributed. Evidence and deviations: [closure record](../../closure/space/008-status.md); the browser gate named in that record passed on 2026-12-10 (both checklist gates green on Chromium).

Repository baseline: `ade97d4`, schema 69, portable format 13. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decisions 2, 3 and 6, the parity review finding F2 and increment 3. This plan's own decision - a checklist item is Markdown task-list syntax, a toggle is a line-addressed and revision-checked write guarded by the item text, and no `page_tasks` table is added - is written down in [ADR-0044](../../adrs/ADR-0044-bot-page-authorship-and-page-events.md) decision 6 as a record of this choice. ADR-0044 was **accepted** on 2026-12-09 by owner direction, authorizes Space M009 only, and nothing in this plan depends on its acceptance.

Primary class: capability (document interaction).

## 1. Objective

A checklist item in a page renders as a checkbox. The owner can toggle it, the toggle becomes one revision-checked write with the item text recorded as the revision note, and an agent in a page chat or an ordinary chat can toggle the same item through a tool that refuses an ambiguous match. The body stays Markdown task-list syntax; nothing duplicates the item into a table.

## 2. Readiness and dependencies

HARD: Space M006 closed (one page preview renderer). INTERFACE: the page preview host and the fold logic from M005 and M006 (`PageEditor.svelte`, `PageBody.svelte`); the Markdown renderer and its options (`web/src/lib/markdown.ts:29-45`, `:124-134`); the revision-checked write `update_page_with_attribution` (`crates/eggui-store/src/lib.rs:13048-13120`); the page routes (`crates/eggui-server/src/main.rs:1717-1761`); the page tool handlers and caps (`main.rs:3998`, `:4560-4830`); the catalog entry shape (`catalog.rs:819-830`). OPERATIONAL: Chromium at 1440 and 390, and a fixture page chat run.

## 3. Inspected current-state evidence

- Checklists do not render. The renderer is markdown-it with raw HTML disabled (`markdown.ts:38`) and no task-list rule in the dependency set, so the body text "- [ ] alpha" renders as the literal list item "[ ] alpha". This was verified against the app's markdown-it version during the 2026-12-09 review and is finding F2.
- The preview is display-only and the body is a textarea (`PageEditor.svelte:48`, `:94`), so a clickable checkbox must produce a server write; there is no local interactive state to toggle.
- A page write is one revision-checked call that records author kind, author id, a note of at most 500 characters, and a run id for agent revisions (`lib.rs:13048-13120`; the note bound is in `0064_pages.sql`). A toggle can therefore be attributed and explained with no new column.
- The page tool family already has a write cap of 8 KiB per call and 12 calls per run (`main.rs:3998`; `architecture/space.md`, Caps and limits), and `page_append` is the pattern for a bounded write that requires `expected_revision` (`catalog.rs:819-830`).
- The revision list renders the number, the date, an agent badge and the run id, but not the note (`PageDetails.svelte:157-168`), so the note text needs one new line there.
- Nothing in the tree records per-item identity; the item is a line in the body, and its text is the only stable handle across revisions.

## 4. Invariants and non-goals

Invariants: Markdown stays canonical; a toggle is exactly one revision-checked write and never a silent rewrite of other lines; the write is refused if the addressed line is not a task item or its text no longer matches what the client read; a tool toggle is refused unless exactly one task item matches the text; the checkbox is interactive only in the page view, so a chat message renders the same characters it renders today; a toggle never changes the item's text, indentation or list nesting; the revision note names the item and stays under 500 characters.

Non-goals: per-item ids, assignees, due dates, priorities, a board or calendar view, checking an item from a chat message rendering, and any change to the message renderer's behaviour.

## 5. Expected changes

### 5.1 Task-list rendering (page only)

An in-tree markdown-it plugin, registered on the shared instance but activated by a render option, turns a task item into a list item whose first inline content is a checkbox input carrying the source line number. `renderMarkdown` gains an options field `taskList?: boolean` (default false) so `renderMarkdown(body, [], { taskList: true })` is the only caller that gets checkboxes. The page preview passes it; chat messages do not.

The checkbox is a real input with an accessible name derived from the item text, `aria-checked` implied by `checked`, and a visible focus ring. It is not a link and it never submits a form.

### 5.2 The toggle route

`PATCH /api/v1/pages/{id}/checklist` with `{ expected_revision, line, checked, expect_text }`. The server:

- resolves the page and compares `expected_revision` (409 `page_revision_conflict` with the current revision and hash on mismatch, the existing shape);
- reads the addressed line in the current body, requires it to be a task item, and requires its text to equal `expect_text` (400 `checklist_line_moved` otherwise);
- rewrites only the checkbox marker on that line;
- writes one revision with author owner, the note `Checked: <item text>` or `Unchecked: <item text>`, and returns the new head.

The route is bounded: one line per call, item text at most 200 characters, and no title change.

### 5.3 The agent action

A catalog entry `page_check_item` (wire `page`, action `check_item`, capability Write, `SurfaceMask::CHAT`) with `{ page_id, expected_revision, item_text, checked }`. The server finds task items whose text equals `item_text` after trimming; zero matches is `checklist_item_not_found` and more than one is `checklist_item_ambiguous`, both returning the revision and the match count, never the body. On success it performs the same store write with author kind agent and the run id, under the existing per-call and per-run caps.

A later milestone (Space M009, blocked on ADR-0044) would widen this entry to the BOT surface and re-label its author; this milestone ships the `CHAT` half and owns no part of that widening.

### 5.4 The client

`PageBody` renders interactive checkboxes when it is showing the saved page, and read-only checkboxes (disabled) when the draft differs from the saved body, because toggling would race the draft. A toggle sends the route call, then reloads the head and shows a one-line notice naming the revision. A stale toggle shows the existing conflict shape with a Reload action. On a phone the checkbox row keeps a 44-pixel target.

### 5.5 Provenance

The revision note is the provenance. The details panel already lists revisions; the plan adds the note text to that list if it is not already rendered, and no new table is introduced.

## 6. Ordered work packages

**A - The renderer plugin.** Task items, nesting, mixed lists, `[x]`/`[ ]`, a line inside a code fence untouched, and the option default false so chat is unchanged.

**B - The store and the route.** The line-addressed rewrite with the text guard, the note, the 409 and the 400 shapes, and store tests.

**C - The client toggle.** Interactive versus read-only by draft state, the notice, the conflict path, and the phone target.

**D - The agent action.** The catalog entry, the unique-match rule, the refusals, the caps, and a fixture page chat that checks an item.

**E - Evidence and docs.** The architecture note, the roadmap, three-width browser evidence, and the accessibility scan.

## 7. Crash, cancel, error and concurrency semantics

A toggle that loses the revision race is refused and tells the owner what changed; it never rewrites a line blindly. A toggle while an agent is appending is refused the same way. A crash between the write and the client reload leaves the page correct on the next load. A tool call with a text that appears twice is refused rather than guessing. A line whose text matches but whose checkbox marker is already in the requested state writes no revision and returns the current head (idempotent).

## 8. Migration and compatibility

None. No schema, no export change. A page written by this milestone is plain Markdown and renders as a list in any older reader. The message renderer's default is unchanged, so no chat evidence changes.

## 9. Tests

Focused: renderer fixtures (task list, nested, mixed, code fence, no space after the bracket), the route's four outcomes (ok, stale, moved line, not a task item), the agent action's three (found, missing, ambiguous), and the client's read-only rule. Broad: the existing Space and Markdown suites. Browser gate at 1440 and 390: check an item, reload and see it checked, uncheck it, check it while the draft is dirty and confirm the control is read-only, and have the fixture page chat check an item and see the revision note.

## 10. Verification commands

```sh
cd web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm run check && npm run test && npm run build
cd .. && cargo test -p eggui-store page -- --test-threads=1 && cargo test -p eggui-server page -- --test-threads=1
cd web && npx playwright test space-checklists.spec.ts --reporter=list
```

## 11. Docs

`architecture/space.md`: checklists are Markdown task items; the toggle route and its guard; the tool action and its match rule; the note as provenance. `plans/001-terminology-and-domain-model.md` gains the checklist item term on acceptance.

## 12. Acceptance

1. A task item renders as an interactive checkbox in the page and as plain text in a chat message.
2. A toggle writes exactly one revision, changes only the marker, and is refused when the revision is stale or the line moved.
3. An agent in a page chat can check an item through `page_check_item`, and an ambiguous text is refused with a count.
4. The revision note names the item and the owner or agent, and the details panel shows it.
5. A toggle while the draft is dirty is not offered, and the draft is never rewritten by a toggle.
6. The checkbox meets the house target size on a phone and passes the accessibility scan.

## 13. Stop conditions

Stop and report if the task-list plugin cannot be gated per call without changing chat rendering; if the line-addressed write cannot be made safe against a concurrent append without a new store primitive; or if the item text cannot be a stable handle because the page grammar allows two identical task items (that case is a refusal by design; if it proves common in use, a per-item identity is a new decision, which this plan does not take and ADR-0044 decision 6 does not authorize).

## 14. Closure evidence and handoff

Closure record at `plans/closure/space/008-status.md`: commits, a matrix over the six items, commands, frames (checked and unchecked, a refusal, a phone view), migration impact (none), known risks (identical items, draft interplay) and a disposition. Handoff: Space M009 consumes the toggle as a page event and widens the agent action to the BOT surface.
