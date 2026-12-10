# Space parity review - pages, blocks, and what EggUI should adopt

Status: research note, 2026-12-09. No implementation and no plan is authorized by it.
Read with [ADR-0040](../adrs/ADR-0040-space-pages-and-the-library-home.md) and
[architecture/space.md](../../architecture/space.md), which are the current contract.

## 1. The question

The owner asked how EggUI's Pages compare with ChatGPT's Space (reference frame:
references/eggui/spaces.png) and named five behaviours to aim at: agents adding to a
page continuously; collapsing, moving and adding things; a small window for asking an
agent to add something; living documents such as todo lists checked off by owner or
agent; and a page interaction notifying an autonomous bot. This note answers those five
and the arrangement behind them: in Space the conversation opens beside the page.

## 2. Method and sources

Internal: the four Space plans and their closure records, ADR-0040,
architecture/space.md, the Space components, the page store and migrations, the tool
catalog, the bot wake path, the chat message renderer, and a live check of the Markdown
pipeline. Every internal claim below was read in this tree at ade97d4 and is cited by
file and line.

External: the official pages and agents guides (learn.chatgpt.com/docs/space/pages.md and
/agents.md, fetched 2026-12-09), the Space help article, and the owner's screenshot. One
third-party analysis (interfacelineage.com/chatgpt-space, 2026-09-29) is used only for
the to-do page and the freshness critique, and is labelled as such.

Two limits. The official guides describe what is offered, not every control in the
screenshot; the block menu (Insert below, Copy link, Width, Delete) is read from the
owner's screenshot, not from a document. And a third-party block catalogue that surfaced
in search (helpin.ai) describes some other editor - it lists a Toggle block that the
official Space guide does not - so it is not cited.

## 3. What Space is, in five mechanisms

1. A page is a block tree with handles. Content is blocks (headings, lists, tables,
   images), inserted from a slash menu, moved by the handle beside a block, and the
   handle opens the block's options. The handle can move a heading's whole section
   (pages.md, Rearrange blocks).
2. Four places to ask an agent, each with a different review moment (agents.md):
   Generate writes into the page and you accept, change or undo; Ask for change turns a
   selection into a proposed edit you review first; an @mention asks an agent inline and
   you review its reply and any change; the conversation beside the page takes requests
   about the whole document. A schedule is a fifth, reviewed after the fact.
3. The conversation opens beside the page, not instead of it (agents.md, screenshots in
   interfacelineage). The page stands on its own in the sidebar; chats open next to it.
4. References, not copies: files, pages and chats are mentioned in place, and a Visualize
   block is interactive content written into the page.
5. Schedules are attached to the page and reviewed in a panel. The to-do example - an
   hourly task refreshing a checklist from Slack, each new item carrying a link back to
   its thread - is the living document (interfacelineage, third party).

## 4. Where EggUI stands

| Capability | Space | EggUI today | Evidence |
|---|---|---|---|
| Durable document, bounded history | Yes | Yes - revision 1 plus the newest 50 | 0064_pages.sql; architecture/space.md |
| Revision-checked writes, agent attribution | Not documented | Yes | ADR-0040 decision 3; page_revisions.author_kind |
| Subpages | Yes | Yes, depth 5 | 0064_pages.sql |
| Block handles, insert-below, drag reorder | Yes | No - one textarea | PageEditor.svelte:94 |
| Collapse a section | Owner's ask | No - one textarea and one preview | PageEditor.svelte:94-101 |
| Slash insert menu | Yes | No | PageEditor.svelte |
| Checklists rendered and clickable | Yes | No - inert text | markdown.ts:38; verified render below |
| Charts and interactive blocks in a page | Visualize | Chart and widget fences exist in chat, not in the page preview | PageEditor.svelte:48; MessageBody.svelte:88 |
| Prompt block | Yes | No | - |
| Agent writes inline with accept/undo | Generate | Append and section replace through tools | catalog.rs page_append |
| Proposed edit before accepting | Ask for change | Proposals exist only for refresh runs | 0066_page_sources.sql |
| Page chat beside the page | Yes | No - navigates to the chat | SpacePage.svelte:218-226 |
| Mention agents, files, pages | Yes | Files by reference only | page_assets |
| Sources and scheduled refresh | Schedules panel | Yes, with proposals and bounds | M003; architecture/space.md |
| Show attribution | Yes | Author kind stored; the page does not show it | page_revisions |
| Sharing, roles, presence, co-editing | Yes | Out of scope | ADR-0040 decision 8 |

## 5. The five asks, assessed

### 5.1 Agents add continuously - the write path exists, the experience does not

An ordinary chat can append to a page (page_append with expected revision, 8 KiB per
call, 12 calls and 32 KiB per run) and replace one heading's section. A scheduled
refresh cannot write the head at all: it writes a proposal. That contract is sound and
should not be loosened.

What breaks the word continuously is everything around the write:

- The owner's open draft conflicts. A page is one textarea over one head revision, so an
  agent append while the owner types produces 409 and a banner. The draft is preserved,
  but the owner has to reconcile by hand (PageEditor.svelte conflict block).
- Nothing tells the owner a page moved while it is open. There is no stream and no poll
  in the Space state (no EventSource or interval in space-state.svelte.ts or the Space
  components); the head is re-read on mount and on navigation only.
- A bot wake does hold the page write tools - a wake's surface mask is CHAT union BOT
  (catalog.rs:270-291) - but its write is recorded as author kind agent with the run id
  (main.rs:4694, 4830), never as bot, because the store refuses a run id on any non-agent
  kind (lib.rs:13065-13072).

### 5.2 Collapse, move, add - absent at the document level

A page is title plus body_md. The only addressable unit an agent can edit is a section
found by heading text (page_replace_section, fence-aware, exactly one match). That is the
right primitive; nothing in the UI uses it. There is no fold, no reorder, no insert menu,
no block menu, no in-page reference. The tree does move pages between parents, and its
order is not the owner's: siblings sort by updated_at_ms descending on the server and the
client (lib.rs:12973; space-state.svelte.ts:55-59), so an agent appending to a page
silently moves it to the top of its branch.

### 5.3 A small window - absent, and the arrangement is inverted

Ask about this page creates a conversation with page_id and navigates to #/chat/<id>
(SpacePage.svelte:218-226). The page then appears as a card inside the chat
(ChatWorkspace.svelte currentPageDetail). Space does the opposite: the page stays and the
conversation sits beside it. A page-side composer is feasible without a second chat
engine - the page chat is already an ordinary conversation with a bounded page block -
but Composer.svelte is bound to global app state (messageDraft, isGenerating, model
picker, token counters), so it needs a compact variant or a conversation-scoped binding
rather than a drop-in.

### 5.4 Living checklists - absent, and the fix is smaller than it looks

Verified in this tree: the renderer is markdown-it with html disabled and no task-list
plugin, so "- [ ] alpha" renders as the literal list item "[ ] alpha" - no checkbox is
emitted at all. Even with one, the preview is display-only and the body is a textarea, so
a click would have to rewrite the addressed line. Two options: render checkboxes and
toggle by rewriting that line under a revision check with a guard on the line's text (no
schema change, Markdown stays canonical), or add a page_tasks table with stable ids. The
first covers the owner's ask; the second is only needed if an event must name a durable
item id rather than an item hash.

### 5.5 Interaction events - nothing exists, and the vocabulary is closed

There is no page event log and no subscription. The trigger vocabularies are closed sets:
bot_wakes.trigger allows seven values (0028_bot_wakes.sql:29-30), scheduled_task_runs.
trigger allows schedule, manual, catch_up, notifications kinds are task, failure, system.
Adding an eighth wake trigger is a SQLite table rebuild, not an ALTER. enqueue_bot_wake
already coalesces with an open wake and enforces an active bot and day bounds
(lib.rs:6788-6830), and the reason reaches the bot as a "Trigger: ... Reason: ..." line
in its brief (brief.rs:281), so a first version can reuse the existing notification
trigger and put the event summary in the bounded reason (2000 characters).

Two constraints decide the design. The rule - what to do when an item is checked - must
live in the bot's or the task's instructions, never in page text: page text is untrusted
data and must not become an instruction channel (ADR-0040 decision 6;
architecture/space.md, Page context boundary). And a bot has a daily token budget, so an
event must be rate-limited per page and coalesced, or a checkbox becomes a budget drain.

## 6. Findings that change the design

F1. The page preview cannot render charts or widgets. PageEditor calls renderMarkdown
directly; the chart and ui fences are split out only in MessageBody (markdown-segments).
A chart fence in a page shows as a code block, so the existing visual capability is
invisible in the one surface that should show it.

F2. Checklists are inert text (markdown.ts:38 disables raw HTML and no task-list plugin
is installed; verified render: "<li>[ ] alpha</li>"). There is nothing
to check off, by owner or agent.

F3. An open page never updates itself. No stream, no poll; a concurrent agent write is
discovered on the next navigation or on save.

F4. The conflict policy is right and the merge policy is missing. 409 plus a preserved
draft is the correct floor, but an append onto an unchanged draft is a merge the client
can do safely and does not.

F5. The tree's order is updated_at. Agent writes reorder the owner's tree; there is no
position column and no reorder control.

F6. The page chat leaves the page. The conversation is elsewhere and the page becomes a
card in it.

F7. Bot page writes are labelled agent, and the store rule (author kind bot forbids a run
id) makes relabelling a store change, not a string change.

F8. The page write tools are already reachable from a bot wake: the wake's mask is CHAT
union BOT, all seven page entries are Discoverable, and tool_search is on every surface
(catalog.rs:1692), so a bot can discover and call page_append today. ADR-0040 decision 8
and the roadmap call bot authorship outside refresh not authorized; the capability exists
ahead of its decision.

F9. There is one addressable unit - a heading's section - and no UI uses it. Collapse,
reorder and agent edits can all be built on it without a block model.

## 7. Recommended increments

Ordered by felt difference per unit of risk, not by size. Each is a candidate milestone,
none authorized.

1. **The document surface** (no schema). Derive sections from headings with the same
   fence-aware rule page_replace_section uses; add fold state per page, a handle menu
   (insert below, move up or down, duplicate, delete section, copy link), drag reorder of
   a section, a slash menu that inserts Markdown (heading, checklist, table, code, chart
   fence, prompt fence, Library image), and render chart and ui fences in the preview
   through the existing segment splitter and chart components. Add a prompt fence as a
   card that opens the page chat with the prompt filled in.
2. **The agent beside the page.** A page chat column inside SpacePage - last messages,
   a compact composer, and a receipt for each write (author, revision, undo) - that never
   navigates away; live head updates while the page is clean; append-aware draft merge
   with an explicit notice; Ask for change on a section, producing a proposal rather than
   a direct write.
3. **Living checklists.** Task-list rendering, a line-guarded toggle endpoint, an agent
   action for the same, per-item provenance, and a changed-since-you-last-read strip.
4. **Events and the bot.** A page_events append-only log plus a dispatcher: notification
   first, then a wake through the existing trigger; per-page and per-day caps; the rule
   authored on the bot or the task, never in the page. A trigger-vocabulary decision
   (new event value versus reuse) is its own ADR.
5. **Ordering.** A position column and an explicit reorder for tree siblings, so the tree
   stops moving under agent writes; recency becomes a view, not the tree's sort.

## 8. What not to copy

Real-time co-editing, presence, roles, sharing, public links, slides, sheets and dots are
outside this product: single owner, loopback, no accounts model for sharing (ADR-0040
decision 8, non-goals in the specification). The one thing Space does worse is worth
copying *around*: a refreshed line's freshness lives only in a panel, so a reader has to
remember what the page said before (interfacelineage, third party). EggUI already stores
the author and revision of every section change; the page should say so in the document -
a byline and a per-section last-change - rather than in a side panel.

## 9. Decisions for the owner

1. Is the heading-derived section the addressable unit, or is a stored block model
   wanted? A section keeps Markdown canonical and needs no migration.
2. May a bot wake write a page head, or must every bot write stay a proposal like
   refresh? Today the tools are reachable and the attribution is wrong (F7, F8).
3. Do checklists stay Markdown text with line-guarded toggles, or become rows with ids?
   The second is only needed for stable event references.
4. Is an event a new wake-trigger value (a table rebuild) or a reuse of the notification
   trigger for the first version?

## 10. Verification appendix

Read in this tree at ade97d4: ADR-0040; space 001-004 plans; space-roadmap;
architecture/space.md; migrations 0019, 0028, 0064, 0065, 0066; SpacePage, PageEditor,
PageTree, PageDetails, PageSources, PageRefreshControls, PageProposalInbox; space-api.ts;
space-state.svelte.ts; markdown.ts; MessageBody.svelte; markdown-segments.ts;
catalog.rs (page entries and surfaces()); main.rs (page tool handlers, resolve_run_surface);
lib.rs (enqueue_bot_wake, update_page_with_attribution, list ordering); bots/wakes.rs.

Checks run: "node -e" against the installed markdown-it rendered "- [ ] alpha" as
"<li>[ ] alpha</li>" (no checkbox); grep confirmed no EventSource, interval or poll in
the Space state and components; grep confirmed splitMessageSegments is used only by the
message path; the page list query's ORDER BY was read, not inferred.
