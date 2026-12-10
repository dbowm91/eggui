# Space pages

Space is the owner-facing home for Pages and Files. This document records the page design in [ADR-0040](../plans/adrs/ADR-0040-space-pages-and-the-library-home.md) and [M001](../plans/implementation/space/001-pages-core-and-the-space-surface.md), [M002](../plans/implementation/space/002-agent-authorship-and-page-chat.md), [M003](../plans/implementation/space/003-living-pages.md), [M004](../plans/implementation/space/004-pages-reachable-from-chat.md), [M005](../plans/implementation/space/005-page-sections-folds-and-reordering.md), [M006](../plans/implementation/space/006-page-blocks-insert-menu-and-charts.md), [M007](../plans/implementation/space/007-agent-beside-the-page.md), [M008](../plans/implementation/space/008-living-checklists.md), [M009](../plans/implementation/space/009-page-events-and-bot-participation.md) and [M010](../plans/implementation/space/010-page-tree-order-and-recency.md); see the [Space roadmap](../plans/subsystems/space-roadmap.md).

## Page model

A page is a titled Markdown document with a parent link, a monotonically increasing revision number and timestamps. Pages form a tree with a maximum depth of five. Every head write checks the revision it read and appends a full revision snapshot; a stale write never overwrites a newer head. Retention keeps revision 1 and the newest 50 revisions, for at most 51 rows per page.

A page can reference Library assets through `page_assets`. These are attachment references, not copies: the attachment bytes remain in Library storage, and deleting a page does not delete an asset.

## Storage and portability

| Schema | Additions |
|---|---|
| 64 (`0064_pages.sql`) | `pages`, `page_revisions` and `page_assets`. |
| 65 (`0065_page_chats.sql`) | `conversations.page_id` for page chats and `page_revisions.source_run_id` for run attribution. |
| 66 (`0066_page_sources.sql`) | `page_sources`, `page_proposals`, `pages.auto_apply`, `pages.last_refresh_at_ms` and `scheduled_tasks.page_id`. |
| 70 (`0070_pages_position.sql`) | `pages.position`, the owner-facing order of the page tree. |
| 71 (`0071_page_events.sql`) | `page_events` and `page_watches`, the append-only page event log and the bot watches. |

Portable format 12 carries pages, retained revisions and page-asset references. Format 13 adds page-scoped conversations and remains the current format. Sources and proposals are not exported; an imported page has no sources and `auto_apply = 0`. Page events, bot watches and the tree position are instance-local: an imported page arrives with no events, no watches and its own order.

## Space surface

The Space route has Pages and Files views: `#/space/pages` (including `#/space/pages/<id>`) and `#/space/files` (including `?asset=<id>`). Pages has a tree, a Markdown editor with a rendered preview through the existing sanitized message renderer, and a details panel for revisions and attached assets. Files reuses the Library view.

The sidebar carries one row for the section, labelled **Pages** (owner direction, 2026-12-06, annotated on [ADR-0040](../plans/adrs/ADR-0040-space-pages-and-the-library-home.md) decision 1). It opens `#/space/pages`; the page heading, the route and the API keep the word Space.

The legacy `#/library?asset=<id>` URL opens Space Files with that asset focused. The client preserves the query and rewrites the hash once with `history.replaceState`, so the Back button does not bounce to the legacy URL.

## Agent tools and page chat (M002)

Seven catalog entries share one provider-facing `page` wire. In M002 six of them are available on `CHAT`, not `SCHEDULED`; M003 adds the seventh, `page_propose_revision`, which is `SCHEDULED`-only; M007 widens it to a page-scoped chat:

| Action | Per-call limit and behavior |
|---|---|
| `page_search` | At most 8 hits, with a 200-character excerpt per hit. |
| `page_read` | One page; body is bounded to 32 KiB and any cut is disclosed. |
| `page_create` | Body at most 8 KiB. |
| `page_append` | Appended Markdown at most 8 KiB; requires `expected_revision`. |
| `page_replace_section` | Replacement at most 8 KiB; requires exactly one matching heading and ignores headings inside fenced code blocks. |
| `page_attach` | One existing attachment; idempotent and does not bump the revision. |

Per run, the page family is limited to 12 calls, 96 KiB read, 32 KiB written and 6 attachments. `page_search` and `page_read` are also available on the `SCHEDULED` surface for M003 refresh; the four head-writing/reference actions remain `CHAT`-only. M003's `page_propose_revision` is a separate scheduled-surface tool; M007 adds the page-chat path for it and changes nothing else.

A stale tool write returns a JSON error with `error`, `current_revision`, `current_body_sha256` and an instruction to re-read; it never includes the current body. The web editor keeps the user's draft and shows a conflict banner.

A page chat is an ordinary page-scoped conversation (`conversations.page_id`), not a second conversation store. Its summary carries `{ id, title, created_at_ms, updated_at_ms }`.

## Reaching Pages from a chat (M004)

All seven page entries are `ToolTier::Discoverable`, so a run never starts with the `page` wire. M004 makes the category nameable without changing any tier: when the resolved tool set holds `page_create`, the owner-chat context carries one bounded system fragment (187 bytes) that says Pages are Markdown documents owned by the workspace and names the exact discovery call, `tool_search` with `{"ids":["page"]}`. The fragment is gated on the resolved set and never on the `model_ui` setting, so a run with widgets off still carries it and a run without the page wire carries nothing. It is a capability sentence: no page body, no conversation text and no owner content enters a system prompt.

The owner also has a deterministic path that needs no model at all. An assistant message gains a **Save as page** action that builds the body with the same text Copy uses (a chart or `ui` fence becomes its summary, never raw JSON), truncates the title to 160 characters, and posts `CreatePageInput { title, body_md }` to `POST /api/v1/pages`. The server builds the page id and path; the client never sends one. The action is disabled while a create is in flight and while the page tree is loading, refuses an empty body, and reports a typed failure without replacing the message. On success the message shows the created title, its revision and a `#/space/pages/<id>` link.

`page_create` itself returns the created page's `path` (its ancestor chain) and `url` (`#/space/pages/<id>`, percent-encoded), so a model that creates a page can point the owner at it. The URL is a route, never an absolute origin: the app is local-first and its port is not fixed.

## Page context boundary

A page chat receives a bounded `<page>` block assembled from the page: its id, title, path and revision, a body excerpt capped at 24 KiB with cuts disclosed, and its asset list. The block is framed as untrusted data in a user-role position alongside the other context blocks. It never enters the system prompt.

The authoritative persisted copy is `runs.page_context_snapshot`. It is not stored in `instructions_snapshot`: that column holds owner instructions that reach the system prompt. Page text is data, not an instruction channel.

## Living pages and refresh (M003)

A refresh reads a page and its declared sources, then writes a proposal, never the page head. `page_propose_revision` is available on `SCHEDULED`, accepts a body up to 16 KiB and is limited to 4 calls per run. There is at most one pending proposal per page; a newer proposal supersedes the older one. Applying requires both a `pending` status and a base revision equal to the current page head. Otherwise it returns HTTP 409 with code `page_proposal_stale`.

Auto-apply occurs only when the page opted in, the base revision still matches, changed text is at most 8 KiB, changed lines are at most `max(20% of the base line count, 5)`, and no heading is removed. Every other proposal remains pending.

A source bundle contains at most 3 files, at most 8 KiB per file and at most 24 KiB total; every cut is disclosed. URL sources use the existing `fetch` tool, and MCP sources use approved tools with their existing consent. No new network path is introduced.

The global `app_settings.space_refresh_enabled` switch defaults to 0 and gates scheduled refresh only. Manual refresh is not gated by it. A page refresh is a scheduled-task run, not a second scheduler; refreshes appear in task history and consume the normal token budget. Archiving a page pauses its refresh task, and a run on an archived page fails closed. A failed refresh notifies once.

## Page sections, blocks and previews (M005, M006)

A page body is split into sections by its Markdown headings: a heading with up to three leading spaces and one to six `#` characters starts a section, a heading inside an open fence is not one, and a fence closes only on the same marker with an equal-or-greater run length. The editor renders one frame per section, each with a heading, a fold control and a handle menu that moves, duplicates, deletes or links to the section. Folds are a local browser preference, and a section link is `#/space/pages/<id>#sec-<key>`.

`PageBody.svelte` is the single preview renderer for page content. It uses the same segment splitter as the chat, so a `chart` fence in a page renders through the same `ChartView` as a chart in a message, with `allowSnapshot = false` because a page is not a conversation. A `ui` fence renders as a labelled code block with one line saying that a widget needs a chat: the widget renderer is coupled to a conversation, and a page is not one. A `prompt` fence is page-only syntax and renders as a card whose **Chat about this** button creates or reuses the page chat and opens it with the prompt text in the composer draft.

An invalid chart spec renders a card that names the parse error, caps the error text at 1 KiB and offers the raw fence behind a disclosure, mirroring the in-chat widget failure card. An unclosed chart fence renders the "still being generated" card only while an agent is writing the page.

The insert menu adds Markdown at the caret and never saves: headings, a three-item checklist, a 2x2 table, a code block, a chart fence carrying the version-1 template, a prompt fence, a Library image and a link to another page. The chart template is inserted as text that parses, because nobody hand-writes a chart spec. An image insert reuses the Library path, so the `page_assets` reference is created first and the Markdown line is written only after the reference succeeds. A page link is a route, `[title](#/space/pages/<id>)`, never an absolute origin.

The message renderer is untouched by all of this: a chart in a chat message renders exactly as it did before.

## Living checklists (M008)

A checklist item is Markdown task-list syntax, and no `page_tasks` table exists. The grammar is one line: optional spaces or tabs, then `-` or `*`, then at least one space or tab, then `[ ]`, `[x]` or `[X]`. The item text is the rest of that line, trimmed, and a line inside a fenced code block is never an item.

The renderer is an in-tree markdown-it plugin registered on the shared renderer but activated by the `taskList` render option, so a chat message keeps rendering the same characters it renders today. Each item renders as a real checkbox input carrying the line number of the item in the page body.

`PATCH /api/v1/pages/{id}/checklist` takes `{ expected_revision, line, checked, expect_text }`. The server checks the revision, requires the addressed line to be a task item whose text still equals `expect_text`, rewrites only the marker and writes one revision whose note is `Checked: <item text>` or `Unchecked: <item text>`. A stale revision is a 409 with the current revision and body hash; a moved line is a 400 `checklist_line_moved`. The note is the provenance, and the details panel shows it beside the author.

The `page_check_item` tool action takes `{ page_id, expected_revision, item_text, checked }` and refuses an ambiguous text: zero matches is `checklist_item_not_found` and more than one is `checklist_item_ambiguous`, and both return the revision and the match count, never the body.

## Page events and bot participation (M009)

Every page interaction a bot can care about appends a bounded `page_events` row in the same transaction as the change: a checked or unchecked item, a page write, and a proposal decision. The excerpt is a structural fact - the item text for a toggle, the revision note or the page title for a write, the proposal title for a decision - and no body text enters an event. A failed write leaves no event.

`page_watches` records which bots watch which page. After the transaction commits, the server enqueues one wake per enabled watch with the trigger `page_event` and a reason of the form "Page <title> revision <n>: <actor> <verb> <excerpt>". A second event for the same bot and page updates the open wake's reason instead of stacking a row. A reason that reaches the 2,000-character cap reserves room for the newest event's marker, so a coalesced wake always names the event it is about. Dispatch is capped at 24 wakes per bot per local day and at one wake per bot and page per five minutes.

A watched bot that cannot run - inactive, paused, out of budget or without a model binding - produces one notification naming the page and the event, and no wake. The one-per-event guarantee comes from the notification lookup on `dedupe_key` with a NULL task id, not from the unique index, which is NULL-distinct.

A bot writes a page through the same page tools as an agent, and the revision records `author_kind = bot`, the bot id and the run id. The page entries widen from `CHAT` to include `BOT`; `Requirement::OwnerChat` still excludes a bot run, so the widening is what gives a bot the page tools. Page text is never an instruction: the rule that decides what a bot does lives in the bot's own instructions.

## Page tree order (M010)

The server owns the page order. `pages.position` is an integer per parent: a new page takes the highest position among its siblings, and the list is ordered by `position DESC, updated_at_ms DESC, id`. `POST /api/v1/pages/{id}/order` takes `{ direction }`, swaps the page with the adjacent sibling in one transaction and returns the new sibling order.

The client never re-sorts by time, so a write - including an agent append - leaves a page where the owner put it, and a new page appears above its older siblings.

## The agent beside the page (M007)

The page is the primary surface and the agent sits beside it. The pane is a fourth column of the Space content grid at 1200 pixels and wider, shares the row with the editor between 1000 and 1200 pixels, and is a full-height sheet from the Pages bar at 640 pixels and below. The pane never navigates the route: the owner stays on `#/space/pages/<id>` while the agent works, and the page's own **Open page chat** link still opens the full chat.

A pane owns the app-state conversation selection for as long as it is open. It creates the page chat on first use, selects it, and gives the selection back when it closes: the conversation that was selected before, or none. The Space route names no conversation, so the route sync would take the selection away; a lease in the app state holds it. The lease also holds the chat composer's draft aside while the leased conversation is selected, so a load cannot re-attribute the owner's words to the page chat. A route that names a conversation owns the selection, and an app that is unloading releases the lease without touching it.

The pane composer keeps its own text and sends through `sendText`, a shared send path that `sendMessage` also uses. A pane send never reads, writes or clears the chat composer's draft, so a message typed beside the page is never lost and never leaks into the chat.

Every run that settles is a review moment. The pane reads the page head after the run and shows a receipt: the author kind and name, the new revision, a bounded line diff against the head the run started from, and an undo that restores the previous revision through `POST /api/v1/pages/{id}/revisions/{n}/restore`. A run that answered without writing says so. The diff is the same 2,000-changed-line diff the proposal inbox uses, so a receipt and a proposal read alike.

While the page is visible, the client polls `GET /api/v1/pages/{id}` every four seconds and on `visibilitychange`. A clean draft reloads the page and shows a one-line notice naming the author and the revision. A dirty draft whose base the new head extends takes the remainder as an append: the draft keeps the owner's text, the caret and the scroll position, and the notice says the write was appended to the draft. The merge is the pure function `mergeAppendedDraft(base, head, draft)` and is refused when the head is not an append of the base, when the head adds nothing, or when the draft is already the head. Any other shape leaves the draft exactly as it is and fills the existing conflict notice with Reload and Copy draft. A poll that fails clears nothing and records nothing.

A section's handle menu gains **Ask for change**. It prefills the composer with an instruction that names the section, and the page chat's own instructions say that a change request produces a proposal, not a write. To make that possible the catalog gains a `page_chat` availability fact: the run's conversation carries a `page_id`. `page_propose_revision` resolves on `CHAT` for a page-scoped chat and keeps its scheduled path for refresh. The proposal lands in the existing inbox and applies through the existing flow, with no new UI. A model that writes the page directly instead of proposing is a direct write, and the receipt and the undo are the recorded review moment.

## Caps and limits

| Area | Limit |
|---|---|
| Title | 1–160 characters. |
| Page body | 131,072 characters. |
| Tree depth | 5 levels maximum. |
| Revision retention | Revision 1 plus the newest 50 (51 rows per page). |
| M002 per-call | Search: 8 hits × 200-character excerpts; read: 32 KiB; create, append and section replacement: 8 KiB each; attach: 1 file. |
| M002 per run | 12 page calls, 96 KiB read, 32 KiB written, 6 attachments. |
| M003 source bundle | 3 files maximum; 8 KiB each; 24 KiB total; all cuts disclosed. |
| M003 proposal tool | 16 KiB body and 4 calls per run; one pending proposal per page. |
| M003 auto-apply | Changed text ≤8 KiB; changed lines ≤max(20% of base lines, 5); no heading removal. |
| M008 checklist route | One line per call; item text at most 200 characters; no title change. |
| M009 dispatch | 24 wakes per bot per local day; one wake per bot and page per five minutes; one notification per event. |
| M010 order route | One adjacent swap per call; the route returns the new sibling order. |
| M007 head poll | One read every 4 seconds while the page is visible, plus one on `visibilitychange`. |
| M007 merge | Only an append of the base the draft was built from; the remainder is the only text added. |
| M007 receipt diff | 2,000 changed lines, as in the proposal inbox. |
