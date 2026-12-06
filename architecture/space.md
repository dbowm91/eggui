# Space pages

Space is the owner-facing home for Pages and Files. This document records the page design in [ADR-0040](../plans/adrs/ADR-0040-space-pages-and-the-library-home.md) and [M001](../plans/implementation/space/001-pages-core-and-the-space-surface.md), [M002](../plans/implementation/space/002-agent-authorship-and-page-chat.md), [M003](../plans/implementation/space/003-living-pages.md) and [M004](../plans/implementation/space/004-pages-reachable-from-chat.md); see the [Space roadmap](../plans/subsystems/space-roadmap.md).

## Page model

A page is a titled Markdown document with a parent link, a monotonically increasing revision number and timestamps. Pages form a tree with a maximum depth of five. Every head write checks the revision it read and appends a full revision snapshot; a stale write never overwrites a newer head. Retention keeps revision 1 and the newest 50 revisions, for at most 51 rows per page.

A page can reference Library assets through `page_assets`. These are attachment references, not copies: the attachment bytes remain in Library storage, and deleting a page does not delete an asset.

## Storage and portability

| Schema | Additions |
|---|---|
| 64 (`0064_pages.sql`) | `pages`, `page_revisions` and `page_assets`. |
| 65 (`0065_page_chats.sql`) | `conversations.page_id` for page chats and `page_revisions.source_run_id` for run attribution. |
| 66 (`0066_page_sources.sql`) | `page_sources`, `page_proposals`, `pages.auto_apply`, `pages.last_refresh_at_ms` and `scheduled_tasks.page_id`. |

Portable format 12 carries pages, retained revisions and page-asset references. Format 13 adds page-scoped conversations and remains the current format. Sources and proposals are not exported; an imported page has no sources and `auto_apply = 0`.

## Space surface

The Space route has Pages and Files views: `#/space/pages` (including `#/space/pages/<id>`) and `#/space/files` (including `?asset=<id>`). Pages has a tree, a Markdown editor with a rendered preview through the existing sanitized message renderer, and a details panel for revisions and attached assets. Files reuses the Library view.

The sidebar carries one row for the section, labelled **Pages** (owner direction, 2026-12-06, annotated on [ADR-0040](../plans/adrs/ADR-0040-space-pages-and-the-library-home.md) decision 1). It opens `#/space/pages`; the page heading, the route and the API keep the word Space.

The legacy `#/library?asset=<id>` URL opens Space Files with that asset focused. The client preserves the query and rewrites the hash once with `history.replaceState`, so the Back button does not bounce to the legacy URL.

## Agent tools and page chat (M002)

Seven catalog entries share one provider-facing `page` wire. In M002 six of them are available on `CHAT`, not `SCHEDULED`; M003 adds the seventh, `page_propose_revision`, which is `SCHEDULED`-only:

| Action | Per-call limit and behavior |
|---|---|
| `page_search` | At most 8 hits, with a 200-character excerpt per hit. |
| `page_read` | One page; body is bounded to 32 KiB and any cut is disclosed. |
| `page_create` | Body at most 8 KiB. |
| `page_append` | Appended Markdown at most 8 KiB; requires `expected_revision`. |
| `page_replace_section` | Replacement at most 8 KiB; requires exactly one matching heading and ignores headings inside fenced code blocks. |
| `page_attach` | One existing attachment; idempotent and does not bump the revision. |

Per run, the page family is limited to 12 calls, 96 KiB read, 32 KiB written and 6 attachments. `page_search` and `page_read` are also available on the `SCHEDULED` surface for M003 refresh; the four head-writing/reference actions remain `CHAT`-only. M003's `page_propose_revision` is a separate scheduled-surface tool.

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
