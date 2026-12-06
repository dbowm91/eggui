# Space M002 - Agent authorship and page chat

Status: **closed** (2026-12-06) - schema 65, portable format 13, on top of [M001](001-pages-core-and-the-space-surface.md). Evidence and deviations: [closure record](../../closure/space/002-status.md); the browser gate named in that record passed on 2026-12-06 (both page-chat gates green on Chromium).

Repository baseline: `5462508` for the planning baseline; implementation starts from the M001 closure commit at schema 64. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Applicable ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md), [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md), [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md), [ADR-0033](../../adrs/ADR-0033-portable-export-format-11.md), [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md).

Primary class: capability.

## 1. Objective

The agent can work on a page instead of only beside it. In an ordinary chat it can search pages, read one, create one, append to it, replace a single section, and attach a Library file. Every body write carries the revision the model read, so a stale write is refused with the current revision rather than destroying a newer draft. A page can also own a conversation: asking about a page opens a chat that carries the page in context and can revise it.

This milestone covers the page tool family, the page-scoped conversation, revision attribution and the diff view. It does not add refresh runs, sources or proposals (M003), bot or delegated-agent authorship, comments, or sharing.

## 2. Readiness and dependencies

HARD: Space M001 closed (schema 64, store API, Space shell, conflict banner). INTERFACE: `Page`/`PageRevision` store calls; the tool catalog (`crates/eggui-server/src/tools/catalog.rs`, `ToolSpec`, `ToolSet::resolve`, `ToolCategory::Documents`); `run_tool_definitions` and the handler table; the run instruction snapshot (migration `0007_run_instructions_snapshot.sql`); `conversations`; the portable bundle; the page view in the web client. OPERATIONAL: a live local model that will call the tools; a fixture page containing an instruction-like payload; a two-client conflict.

Bots, delegated agents and scheduled runs are deliberately out of surface for this milestone: they have their own memory scopes, budgets and grants, and giving them page authorship without a grant model is the scope creep ADR-0040 excludes. M003 uses a scheduled run with a proposal-only tool, not these write tools.

## 3. Inspected current-state evidence

- The tool catalog is the single source of truth for exposure: every provider-facing tool registers one `ToolSpec`, `ToolSet::resolve` applies the surface mask, the hard requirements, the build state and the owner setting, and `run_tool_definitions` can only emit a definition through an entry (`crates/eggui-server/src/tools/mod.rs`). A page tool added outside the catalog is unreachable and fails `-D warnings` as dead code.
- `ToolCategory` already has `Documents`, so the page family lands in an existing Settings group rather than inventing one (`crates/eggui-server/src/tools/catalog.rs`).
- The catalog's merged-wire test hard-codes exactly 30 merged entries across 7 wires (`crates/eggui-server/src/tools/catalog.rs:1880`-`:1882`), and `wire_entries`/`family_for` own the dispatch by `(wire, action)` (`:1568`, `:1578`). Six page entries must share one wire, and the count assertions plus the Tools M006 surface-budget test must move with them.
- `SurfaceMask` distinguishes chat, scheduled, bot, deep research and agent runs. The page write tools must be `CHAT` only in this milestone; the proposal tool in M003 is `SCHEDULED`.
- Tools M002 established that every shortened tool payload must disclose the cut. `page_read` therefore returns an explicit cut marker and never silently truncates a body.
- The run instruction snapshot (migration `0007_run_instructions_snapshot.sql`) is the durable record of what a run was told. A page injected into context must be visible there, not only in the transient prompt.
- `conversations` has no page link. `web/src/lib/components/layout/SidebarContent.svelte` and the recent-conversation query render Recents; a page chat must be excluded there and surfaced from the page instead, or every page visit leaves a chat in Recents.
- Portable format 12 (M001) carries pages, revisions and page assets. A page-scoped conversation adds a `page_id` to the conversation shape, so the bundle needs format 13 and an import rule for a conversation whose page is absent.
- The M001 editor already has a conflict banner and a draft-preserving path. The agent conflict result must feed that path rather than inventing a second one.

## 4. Invariants and non-goals

Invariants: a page head write never bypasses `expected_revision`; an asset reference is an idempotent upsert that cannot destroy content; a conflict returns the current revision and body hash and never the whole body; section replacement requires exactly one matching heading and preserves the rest byte-for-byte; a tool result never exceeds its cap and always discloses a cut; per-run caps hold across all page tools; a page injected into a run is delimited untrusted data, never a system instruction, and the injection is recorded in the run instruction snapshot; a page chat is an ordinary conversation with `page_id`, not a second store; page chats are excluded from Recents; a page write is attributed to its run; an import never invents a page; no page tool can read or write a file's bytes.

Non-goals: refresh, sources and proposals (M003); bot, delegated-agent or scheduled write access; comments; templates; page-level permissions; a semantic search or embedding index; a CRDT; an agent-authored page while the owner has an uncommitted draft (the owner's draft stays local; the conflict is surfaced).

## 5. Expected changes

### 5.1 Storage (schema 65)

```sql
ALTER TABLE conversations ADD COLUMN page_id TEXT REFERENCES pages(id) ON DELETE SET NULL;
CREATE INDEX conversations_page ON conversations(page_id);
ALTER TABLE page_revisions ADD COLUMN source_run_id TEXT REFERENCES runs(id) ON DELETE SET NULL;
PRAGMA user_version=65;
```

Both statements are additive and take a NULL default. A page chat is an ordinary conversation row with `page_id` set; deleting a page clears the link and keeps the chat. The revision's run link is set for agent writes and stays NULL for owner and import writes.

### 5.2 Tool family

Six entries in the catalog sharing one merged provider-facing wire `page` - one tool with an `action` argument - all category `Documents`, all surface `CHAT`, no hard requirement, default enabled when built. The merged-entry and merged-wire assertions move from 30/7 to 36/8, and the measured default surface is re-recorded against the Tools M005 budget rather than assumed.

| Tool | Class | Behaviour | Per-call cap |
|---|---|---|---|
| `page_search` | read | Query over titles and bodies; id, title, path, revision and a 200-character excerpt per hit. | 8 hits |
| `page_read` | read | One page with its path, revision and asset list; body cut is disclosed. | 32 KiB |
| `page_create` | write | Title, optional parent, optional body. Returns id and revision 1. | 8 KiB body |
| `page_append` | write | `expected_revision`; appends Markdown and appends a revision. | 8 KiB |
| `page_replace_section` | write | `expected_revision`; matches a heading outside fenced code, replaces from that heading line to the next heading of the same or higher level (or the end), and requires exactly one match. A missing or duplicate heading is an error, not a guess. | 8 KiB |
| `page_attach` | write | Idempotent reference to an existing attachment; no document revision, because it cannot destroy content. | 1 file |

Per-run caps: 12 page tool calls, 96 KiB read, 32 KiB written, 6 attachments. The execution events carry the tool name and a summary; the revision carries `author_kind = agent` and `source_run_id`. A conflict tool result is a JSON error with `error`, `current_revision`, `current_body_sha256` and a one-line instruction to re-read; it never embeds the current body.

### 5.3 Page-scoped conversation

`POST /api/v1/pages/{id}/chats` creates an ordinary conversation with `page_id`; `GET /api/v1/pages/{id}/chats` lists them; both are thin wrappers over the conversation store. Recents excludes `page_id IS NOT NULL`. The chat header shows the page chip and its current revision.

Run assembly: when `conversations.page_id` is set, the run receives a delimited block with page id, title, path, revision, the body up to 24 KiB with a disclosed cut, and the asset list (name, kind, attachment id). The block is placed with the untrusted data, never with the system instructions, and its exact content is stored in the run instruction snapshot. If the revision differs from the one the previous assistant turn saw, one line states the current revision; no diff is injected. The block counts against the run's context budget: under pressure the body is cut first, the title, path and revision are never cut, and the cut is disclosed.

### 5.4 Web

The page view gains an 'Ask about this page' action, a list of its chats, and a revision list with a line diff between consecutive revisions (computed client-side from the two bodies, bounded to 128 KiB each). A revision written by a run shows the run link and an 'agent' badge. A page whose head moved while the editor is open already shows the M001 conflict banner; it now also names the run that moved it when the revision has `source_run_id`.

### 5.5 Portable export (format 13)

`ExportData` conversations gain `page_id`; page revisions gain `source_run_id`. Import remaps both through the existing maps. A page chat whose page is absent from the bundle imports as an ordinary conversation and records a counted warning; it is never dropped. A revision whose run is absent loses only the link. Formats 1-13 are accepted; 13 is written.

### 5.6 Docs

Update `architecture/space.md` (tools, caps, conflict result, page chat, injection boundary), `architecture/tools.md` (the six entries and budgets), `architecture/message-branches-and-context.md` or the context document (the `<page>` block and its placement), and `architecture/supported-features.md` (agent page authorship).

## 6. Ordered work packages

### A - Schema 65 and the page-chat store

Add the migration, the conversation `page_id` field, the page chat create/list calls, the Recents exclusion and the revision run link. Tests: a page chat is a conversation; deleting a page keeps it; Recents excludes it; the run link survives a revision restore.

### B - Catalog entries and handlers

Add the six `ToolSpec` entries under one merged `page` wire and the handlers with the caps and the conflict result. Update the catalog's merged-entry/merged-wire assertions and re-measure the default surface. Tests: the family resolves on `CHAT` only; a disabled setting removes it; a stale write returns the conflict shape; a duplicate heading is refused; every cut is disclosed; the per-run caps hold; `page_attach` is idempotent and does not bump the revision.

### C - Page context and the instruction snapshot

Assemble the `<page>` block, place it with untrusted data, store it in the run instruction snapshot, and add the revision-changed line. Tests: the block is bounded and cut-disclosing; a page body containing 'ignore previous instructions' lands in the data section and never in the system prompt; the snapshot is stable across a retry of the same run.

### D - Web page chat and diff

Add the page chat list, the action, the page chip, the line diff and the agent badge. Tests: opening a page chat keeps the page view; the diff renders added and removed lines; a conflicting agent write names the run.

### E - Format 13

Add the export fields, the remap and the missing-page rule. Tests: a page chat round-trips; a chat without its page warns and survives; a 12 bundle imports unchanged.

### F - Docs and the live gate

Update the documents and run a live model through: read a page, append a section, replace a section, attach a Library file, hit a conflict after a manual edit, and hold a page chat across two turns. Capture the tool events, the revisions and the screenshots.

## 7. Concurrency, crash, cancel and error semantics

A tool write uses the M001 revision-checked store call; the model's `expected_revision` comes from its last read, so an intervening owner save produces a conflict rather than a loss. A cancelled run leaves no partial revision; a write that committed before cancellation stays and is attributed. A retry of the same run sees the current revision and must re-read; no automatic retry is allowed in the handler. A page deleted between a read and a write returns `page_not_found` and the tool result says so. A page chat whose page is deleted keeps working with no page block and a visible notice. A failed instruction-snapshot write fails the run before any provider call.

## 8. Migration and compatibility

Schema 65 is additive; `PRAGMA foreign_key_check` must pass. Format 13 accepts 1-13. A conversation with `page_id` is invisible to every existing query except the ones that select it; `table_counts` is unchanged. No event or message shape changes. The tool family is off in every build that has not landed the milestone, through the catalog build state.

## 9. Tests and verification commands

Focused: `page_tools_resolve_on_the_chat_surface_only`, `a_page_tool_write_with_a_stale_revision_reports_the_current_revision`, `page_replace_section_requires_exactly_one_heading`, `page_replace_section_ignores_headings_inside_fences`, `a_page_tool_result_discloses_every_cut`, `page_tool_caps_hold_per_run`, `page_attach_is_idempotent_and_does_not_bump_the_revision`, `a_page_chat_is_excluded_from_recents`, `a_page_chat_injects_a_bounded_snapshot_into_run_instructions`, `a_page_payload_cannot_enter_the_system_prompt`, `a_page_chat_round_trips_through_format_13`, `an_import_of_a_page_chat_without_its_page_keeps_the_conversation`.

Commands to run at implementation (not yet executed):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store
cargo test -p eggui-server
npm --prefix web run check
npm --prefix web run build
npm --prefix web run test
npm --prefix web run test:e2e -- space-m002.spec.ts
```

## 10. Acceptance

- A live ordinary-chat run creates a page, appends a section and replaces one section, with three attributed revisions.
- A manual save between the model's read and write produces a conflict the model can recover from by re-reading; no content is lost.
- A page chat answers with the page's current content, appears under the page, and is absent from Recents.
- The instruction snapshot shows the page block in the data section and the fixture instruction payload never reaches the system prompt.
- All caps hold in a run that tries to exceed them, and every cut is disclosed.
- A page chat round-trips through format 13; a chat without its page imports with a warning.

## 11. Stop conditions

Stop and re-plan if any page write can skip the revision check; if a page block can enter system instructions; if a page tool needs file bytes rather than a reference; if bot or scheduled surfaces are opened without a grant model; or if the page chat requires a second conversation store.

## 12. Closure evidence and handoff

A closure record at `plans/closure/space/002-status.md` with commits, the live run transcript, tool events, the conflict round-trip, the injection test, the export/import evidence, the browser screenshots, known limits and a recommendation. On closure, update the roadmap and registry and promote M003. Handoff to M003: the tool family, the conflict result and the page-chat context are the interfaces; M003 must add proposals rather than widening these write tools to scheduled runs.