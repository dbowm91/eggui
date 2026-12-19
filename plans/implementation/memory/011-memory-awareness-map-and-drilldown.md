# Memory M011 — Memory awareness map and drill-down

Status: **closed** (evidence recorded 2026-12-17). Context-awareness and tooling plan from the
2026-12-17 [memory and autonomy audit](../../research/2026-12-17-memory-and-autonomy-audit.md).
Closure record: [011-status](../../closure/memory/011-status.md).

Repository baseline: commit `8fd8325` ("docs(plans): integrate local client contract"),
branch `feat/auto-20261217-5706c8ba`, schema 46, `MEMORY_RETRIEVAL_VERSION = 4`.
Migration 0047 is the next free number at this baseline; if another migration lands
first, take the next free number at implementation and update this plan, the roadmap
and the registry.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md).
Applicable ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md)
(owner-controlled scope), [ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md)
(memory off), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md)
(root bot memory and budgets), [ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md)
(agent memory, quarantine and evidence), [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md)
(additive local client contract).
Process: [planning process](../../003-planning-process.md) §2.

Primary class: context awareness and memory tooling.

## 1. Objective

Make the contents of the effective memory scope visible to a model without putting
the items themselves in the context. Today the memory context blocks show only
query-selected items, so after repeated compaction the model cannot tell that a
topic was ever stored and does not search for it. This plan adds a derived,
bounded **awareness map** to every memory-bearing context and adds paginated
search and a full-record open tool so the model can drill down on demand.

The map is an index, not memory content. It reports counts, facets, status
breakdown and how many items changed since the previous context, all inside the
existing memory-block budget. It does not change retrieval ranking, selection or
`MEMORY_RETRIEVAL_VERSION`, which remains 4.

## 2. Readiness and dependencies

HARD: none open. Memory M001–M003 and M005–M010 are closed. Memory M004 remains
unauthorized and is not a dependency.

INTERFACE: the store retrieval entry points and `MemorySnapshot` in
`crates/eggui-store/src/lib.rs`; the bot memory block and snapshot in
`crates/eggui-server/src/bots/context.rs`; the chat memory block in
`crates/eggui-server/src/memory.rs`; the agent memory block in
`crates/eggui-server/src/agents.rs`; the tool definition and handler in
`crates/eggui-server/src/main.rs`; the code-defined tool catalog from Tools M001;
the additive `/api/v1` contract in ADR-0029.

SOFT: Memory M012 may later add ranking channels behind its default-off setting;
this plan must render correctly with the v4 default and must not depend on M012.
Memory M013 will extend the map and tools to episodes and summary nodes; the
artifact and `type` vocabulary here is chosen to allow that extension without a
breaking change. Agents 003 (root write path) needs the same folder-resolution
helper; it can land before or after this plan.

OPERATIONAL: none. No external dataset, provider call or browser fixture is
needed. The generated web client and its checks run if `MemorySnapshot` gains the
additive field.

## 3. Inspected current-state evidence

Line numbers are against the repository baseline above.

- The bot memory block retrieves only `memories` and renders a fixed order until
  the block cap (`crates/eggui-server/src/bots/context.rs:776-853`); it records
  `project_summary_version: None` at line 853. The chat memory block is built in
  `crates/eggui-server/src/memory.rs:12` with the same query-selected shape.
  The agent block renders only the fixed newest bundle
  (`crates/eggui-server/src/agents.rs:2013-2074`, `2154-2162`). No count, facet
  or change summary exists outside the injected items.
- Candidate collection caps the FTS result at `MEMORY_FTS_CANDIDATES = 24`
  before scoring and adds at most `MEMORY_PINNED_CANDIDATES = 8` pinned/profile
  rows (`crates/eggui-store/src/lib.rs:14908-14909`, `14915-14960`). Scoring
  weights are at `lib.rs:1926-1941`; relevance is normalised by the best
  candidate at `lib.rs:14982-15003`. This plan must not alter any of it.
- `memory_search` is defined at `crates/eggui-server/src/main.rs:6514-6529`
  with only `query` required. The handler allows 4 searches per run
  (`main.rs:12486`), passes `limit = 8` (`main.rs:12534`), builds a text
  payload with `[mem:<id>]` labels (`main.rs:12542-12567`) and truncates with
  `.chars().take(8 * 1024)` after the loop (`main.rs:12570`). The loop's
  `payload.len() >= 8 * 1024` check runs only after a full item is appended.
- The memory schema has `memories`, `memory_entities`,
  `memory_episodes` and `memory_summary_nodes` with triggers that keep the FTS
  tables current (`crates/eggui-store/migrations/0009_scoped_memory.sql`,
  `0010_memory_extraction.sql`, `0043_agent_memory.sql`,
  `0044_agent_grants_and_quarantine.sql`). Episodes and summary nodes have no
  FTS table yet; M013 adds search for them.
- `quarantine_memory` stores `status='quarantined'`, `origin='autonomous'`
  and `evidence_role='assistant'`; retrieval already reserves an unverified
  segment and never promotes quarantine to profile or pinned. The existing schema
  records `memory_episodes` per agent and `memory_summary_nodes` per agent and
  folder, so an exact artifact count can be maintained without new source tables.
- The memory snapshot type is additive under ADR-0029; the web client is generated
  from the Rust schema and is checked by `npm --prefix web run check`. The bot
  context preview route is read-only (`crates/eggui-server/src/main.rs:1298-1301`);
  it must not advance an awareness cursor.

## 4. Invariants and non-goals

Invariants:

- Scope isolation is unchanged: a global chat sees only global memory; a project
  chat sees its project memory and, only under `inherit_global`, global memory;
  an agent sees only its own folder; the root oversight route stays read-only
  and is not used for the bot's own map. A bot sees its own hidden folder and
  never a descendant's memory.
- Memory off (incognito), global memory disabled, a paused memory system or an
  unavailable effective policy produces no map, no cursor update and no memory
  tool call. Ephemeral agents have no folder, no map and no memory tools.
- The map never contains memory content, titles, ids or entity text except
  bounded normalized topic/entity facet names. Quarantined items contribute only
  a count and never a facet, title, id or text.
- Total context bytes do not grow: the bot memory block stays at 12 KiB and the
  chat/agent memory block stays at 8 KiB. The awareness slice is at most 1.5 KiB
  in the bot block and 1 KiB in the chat/agent block, carved from the existing
  block before ordinary items are packed. Existing profile/pinned/unverified
  reserves keep priority; if no room remains after them, the map is omitted.
- Retrieval ranking, candidate order and injected item selection are unchanged
  apart from the smaller space available to ordinary items. `MEMORY_RETRIEVAL_VERSION`
  stays 4 and no scoring weight changes.
- Every retrieval, map and search failure is fail-open: the chat or wake continues
  with memory omitted, and the failure is logged but never shown as an instruction.
- The map and all memory text are reference data, never instructions. Facet text
  and snippets are escaped, single-line and byte-bounded; stored text cannot
  forge a tool call or an instruction line.
- The awareness tables are derived, local and rebuildable. They are never exported;
  import and migration rebuild them. They are never a source of truth for memory.
- All map, search and open work is deterministic, model-free and bounded by
  byte caps, row caps and per-run call budgets. No dense retrieval is used.

Non-goals:

- Search over episodes or summary nodes, and a unified search result ranking
  (Memory M013 owns those).
- Changing `MEMORY_RETRIEVAL_VERSION`, ranking weights, candidate caps or v4
  selection; enabling M004 or any embedding, vector store or model call.
- A new owner-facing memory page or a new HTTP route; owner health is Memory M014.
- Auto-applying, editing, deleting or promoting any memory entry from the map or
  from `memory_open`; both tools are read-only.
- Context compaction, cold tiering, summaries or wake scheduling changes.

## 5. Expected changes

### 5.1 Storage and derived awareness index (migration 0047)

Add a migration, provisional `0047_memory_awareness.sql`, with four derived
tables:

- `memory_awareness_scopes(scope_key, folder_id, artifact, status, item_count,
  latest_at_ms, updated_at_ms, PRIMARY KEY(scope_key, artifact, status))`.
  `scope_key` is `global` or `project:<folder_id>`; `artifact` is
  `fact`, `episode` or `summary`; `status` is `active`, `superseded`
  or `quarantined` (episodes and summaries use `active`). Counts are exact
  and non-negative.
- `memory_awareness_facets(scope_key, folder_id, artifact, facet_kind, facet,
  item_count, latest_at_ms, PRIMARY KEY(scope_key, artifact, facet_kind, facet))`.
  `facet_kind` is `topic` or `entity`; `facet` is a normalized,
  single-line value of at most 64 UTF-8 bytes. Quarantined rows are excluded.
- `memory_awareness_cursors(owner_kind, owner_id, scope_key, last_seen_at_ms,
  last_seen_id, updated_at_ms, PRIMARY KEY(owner_kind, owner_id, scope_key))`.
  `owner_kind` is `bot`, `agent` or `conversation`; `last_seen_id` breaks
  same-millisecond ties.
- `memory_awareness_state(scope_key, folder_id, facets_dirty, rebuilt_at_ms,
  updated_at_ms, PRIMARY KEY(scope_key))`. `facets_dirty` is 0 or 1.

Triggers on `memories`, `memory_episodes` and `memory_summary_nodes` keep
the scope count rows exact on insert, delete and status change. Facets are derived
by the store after a write and by a bounded reconciliation pass; a write that
cannot refresh facets marks the scope `facets_dirty = 1`, and the map reports the
index as updating until the reconciliation clears it. Folder deletion, import and
direct SQL paths must mark or reconcile the affected scope; an exact-count test
covers every mutation path, including cascades.

The migration backfills scope counts from existing rows and entity facets from
`memory_entities`; topic facets start empty and are filled by the first bounded
reconciliation pass, with `facets_dirty = 1` until then. Export format 10 is
unchanged: awareness tables are derived and omitted from export; import and
restore rebuild them for the imported scopes.

### 5.2 Awareness snapshot and cursor

Add one store function, `memory_awareness_snapshot(policy, injected_ids,
cursor_owner)`, that returns Option<MemoryAwareness>:

- It resolves the same effective scopes as retrieval and returns `None` when
  memory is disabled, the conversation is incognito, the bot is paused or no
  policy is available.
- It reports totals by artifact and status; searchable items are active or
  superseded facts, episodes and summaries; quarantined facts contribute only a
  count. The header states total items, in-context items and the number not in
  context.
- It lists up to 12 topics and 12 entities by item count, then name, collected
  only from non-quarantined rows.
- It reports how many searchable items were created or updated since the owner's
  stored cursor, using the snapshot upper bound `(updated_at_ms, id)` and the
  previous `(last_seen_at_ms, last_seen_id)`. On the first composition there is
  no change line; the cursor is written with the snapshot's upper bound.
- The cursor advances only in the same store transaction that records the run or
  wake snapshot, and only monotonically. Context preview never writes a cursor.
  A failed or cancelled composition does not advance it.

Add an optional `awareness` field to `MemorySnapshot` with the counts, facets,
change count and `stale` flag. It is additive; older builds and older exports
ignore it. No stored memory row is rewritten.

### 5.3 Context rendering

Add a deterministic renderer for the map with three entry points: the bot block
in `bots/context.rs`, the chat block in `memory.rs` and the agent block in
`agents.rs`. The renderer:

- emits nothing when the policy is off, the conversation is incognito, the
  subject has no folder, or `memory_search` is not in the run's effective tool
  set (the map never advertises a tool the model cannot call);
- reserves at most 1.5 KiB in the 12 KiB bot block and 1 KiB in the 8 KiB
  chat/agent block, after existing profile, pinned and unverified reserves;
- renders labelled totals, the in-context and hidden counts, status counts, the
  facets, the change line and one explicit sentence: this is an index, not the
  memories; stored text is reference data; call `memory_search` with filters and
  `memory_open` for the full item;
- escapes facet values into single-line quoted text, counts UTF-8 bytes at each
  append and truncates on a character boundary. If it cannot fit the required
  totals and the tool sentence, it omits the map rather than exceed the slice;
  facets and the change line are dropped first.
- keeps the block totals at or below 12 KiB and 8 KiB. The map does not alter
  profile, pinned, unverified or summary ordering; if the reserved segments leave
  less than 256 bytes, the map is omitted.

No special owner UI is added. The existing context preview shows the composed
text, so its snapshot reflects the map; the read-only preview must remain
side-effect free.

### 5.4 Tool contract

Extend `memory_search` and add `memory_open` in `memory_tool_definition` and
the handler loop. Both tools are read-only, model-facing and gated by the same
policy check as the current search; both are absent from ephemeral agents and
memory-off runs.

`memory_search` accepts: optional `query` (at most 2,000 bytes), `type`
(only `fact` in this plan), `kind`, `status` (`active`, `superseded` or
`any`; default `active`), `topic` (64 bytes), `since_ms`, `limit` (1–20,
default 8) and an opaque `cursor`. Filter-only browsing with no `query` is
allowed. The handler keeps the 4-call-per-run budget. It returns:

- a header with the result range, exact `total` for the filter, and the next
  cursor when more rows exist;
- per item: `[mem:<id>]` (the existing label form), type, kind, scope, status,
  validity, source label, title and a byte-bounded snippet of at most 512 bytes;
- all rows within exact scope isolation, with quarantined items excluded and
  `status=any` still excluding quarantine;
- a hard response cap of 8 KiB measured in UTF-8 bytes before appending, with
  whole items dropped to fit and the header stating the last result index; if
  even one item does not fit, the header alone is returned with a clear message.

The cursor is an opaque base64url value of at most 512 bytes containing the
filter hash, the effective scope signature, the snapshot upper bound and the last
`(updated_at_ms, id)`. A cursor from another filter, scope or owner is rejected
without revealing whether an item exists. Paging is deterministic and stable for
the snapshot upper bound; a concurrent update is included on the next fresh
search, not as a duplicate or gap inside one cursor walk.

`memory_open` accepts `id` in the `mem:<id>` form returned by search and
returns the full record, validity, source conversation/message/run, source label
and the stored source excerpt, bounded to 4 KiB. It allows 8 calls per run. It
resolves the item inside the effective scope only; an unknown id, a foreign
scope id and a quarantined id all return `not_found`, never a distinguishing
error and never content. It is registered in the code-defined tool catalog with
the memory category and is included in the catalog completeness test.

### 5.5 Protocol and security

No new HTTP route and no path or method change. `MemorySnapshot` gains the
optional `awareness` object, which is additive under ADR-0029; the generated web
client types are regenerated if the snapshot is part of the frozen schema. The
tool results remain text as today. Memory content remains reference data in the
prompt. The map adds no instruction channel: all stored-derived facet names are
quoted, normalized and bounded, and the only imperative sentence is the fixed
harness-written tool sentence. No stored memory can cause a write, a tool call
or a promotion through this plan.

## 6. Ordered work packages

- **WP1 — Schema and derived counts.** Add migration 0047, the four tables, the
  scope triggers and the backfill; add store functions to read a scope snapshot,
  mark facets dirty and reconcile a scope. Verify exact counts after insert,
  update, supersede, delete, folder cascade, import and rebuild before building
  the renderer.
- **WP2 — Snapshot and cursor.** Implement `memory_awareness_snapshot`,
  injected-id exclusion, facet selection, change counting and the monotonic
  cursor update in the run/wake snapshot transaction; keep preview read-only.
- **WP3 — Context renderer.** Add the shared byte-safe renderer and wire bot,
  chat and agent blocks with the existing reserves, policy gates and 1.5 KiB /
  1 KiB slices. Verify total block bytes never exceed 12 KiB / 8 KiB.
- **WP4 — Search filters, paging and byte safety.** Extend the tool schema and
  handler with the filters, exact totals, opaque cursors, snippet bounds and
  8 KiB byte-safe response. Keep the 4-call budget and the existing payload
  label form.
- **WP5 — `memory_open` and tool catalog.** Add the tool definition, handler,
  4 KiB response, 8-call budget, scope and quarantine refusals and catalog entry;
  add ephemeral and memory-off stripping checks.
- **WP6 — Snapshot contract and web checks.** Add the optional awareness field
  to the snapshot DTO, update any generated client surface and schema tests; no
  UI change is expected.
- **WP7 — Documentation and closure evidence.** Update the architecture note,
  the tool catalog description and the roadmap/registry; record tests, command
  results, the migration number actually used and the closure handoff.

## 7. Crash, cancel, error and concurrency semantics

- A map build failure, missing table, stale index or read error logs and omits
  the map; it never fails the chat or wake. A stale or dirty index still reports
  searchable totals only when they are exact; otherwise it shows the updating
  marker and omits counts that could mislead.
- A process crash before the snapshot transaction leaves the cursor unchanged;
  after commit both snapshot and cursor are durable. Replaying the same wake
  never advances the cursor twice or skips an unseen item.
- Concurrent compositions for the same owner use the monotonic max of
  `(last_seen_at_ms, last_seen_id)`; a slower composition cannot move the
  cursor backwards. Two concurrent runs can both report the same new items; no
  item is hidden by a later cursor.
- A run cancelled while a tool call is in flight returns the ordinary cancelled
  result and makes no write. Search and open are read-only, so cancellation
  needs no rollback.
- Migration and reconciliation run in a transaction; a failed backfill rolls
  back and leaves the index marked dirty. Reconciliation is idempotent and
  bounded per pass; repeated runs converge to the exact counts.
- A memory purge, folder deletion or import that races with a composition is
  observed as one of the two valid snapshots; every result is re-checked
  against current scope at read time, so a deleted or moved item is never
  returned by open.

## 8. Migration and compatibility

Migration 0047 is additive and derived; it stores no source memory. Source
triggers cover the new tables. Existing rows keep their data unchanged. Export
format 10 is unchanged and excludes awareness tables; import rebuilds them. An
older build that imports an export without awareness opens normally and marks
the imported scopes dirty for reconciliation. The retrieval version, scoring
and v4 selection stay unchanged. The generated client change is additive and
optional; an older web build that ignores the field stays valid.

## 9. Focused tests

- Exact-count tests on the store after insert, edit, supersede, quarantine,
  owner promote, delete, folder cascade, export/import and reconciliation; each
  scope count equals the direct SQL count and no count is negative.
- Facet tests: bounded 64-byte values, deterministic top-12 order, no facet from
  a quarantined row, and a prompt-injection payload in a facet or entity name
  appearing only as quoted single-line data and never as a second instruction.
- Snapshot tests: hidden count excludes injected ids; status and artifact
  totals are exact; first composition has no change line; a second composition
  reports only new or updated items; the cursor never moves backwards under two
  concurrent owners; preview does not write a cursor.
- Gate tests: memory off, incognito, disabled memory, missing policy, an agent
  without a folder and a run without `memory_search` all render no map and
  perform no cursor write; project/global scope isolation holds for every map.
- Renderer budget tests at multibyte boundaries: block totals stay at or below
  12 KiB for a bot and 8 KiB for chat/agent at every truncation point; the
  profile/pinned/unverified reserves are unchanged; the tool sentence is never
  cut; facets are dropped before totals; omitted map leaves full existing
  packing when the map is gated off.
- Search tests: query and filter-only browsing, every filter combination,
  exact total, stable paging with no gap or duplicate, cursor bound to filter
  and scope, invalid or foreign cursor refusal, status=any excludes quarantine,
  snippet limit, and the 8 KiB cap with multibyte content measured in bytes.
- Open tests: `mem:` id resolves in the same scope, returns the full record and
  provenance within 4 KiB, refuses unknown, foreign-scope and quarantined ids
  identically with `not_found`, and enforces 8 calls per run.
- Budget tests: `memory_search` remains at 4 calls per run; `memory_open` is
  absent from ephemeral agents and memory-off runs and present only when the
  parent's policy allows it.
- Equivalence tests: `MEMORY_RETRIEVAL_VERSION` remains 4, retrieval weights
  and candidate caps are unchanged, and v4 golden results for a fixed store are
  unchanged when the awareness slice starts below the packed memory reserve.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`cargo test -p eggui-store --locked memory_awareness -- --nocapture`;
`cargo test -p eggui-server --locked memory_search -- --nocapture`;
`cargo test -p eggui-server --locked bot_context -- --nocapture`;
`cargo test -p eggui-server --locked agent_memory -- --nocapture`;
`npm --prefix web run check`; `npm --prefix web run test`;
`npm --prefix web run build`. No browser gate is required for this plan
because no owner UI changes; the existing preview routes are covered by the
server tests and the generated-client checks.

## 11. Documentation

Update `architecture/memory.md` with the map's derived tables, budgets, cursor
semantics, tool contract and fail-open behavior; update the memory tool
description in the catalog; update `plans/subsystems/memory-roadmap.md` and
`plans/registry.md` with the delivered plan and closure state; record the
migration number actually used in the closure record.

## 12. Acceptance criteria

- A bot, chat or agent with hidden memory sees a bounded map with exact totals,
  in-context and hidden counts, status counts, bounded topics/entities and the
  change count; the map never exceeds 1.5 KiB (bot) or 1 KiB (chat/agent) and
  never grows the 12 KiB / 8 KiB block caps.
- `memory_search` supports optional query, filters, exact totals, stable opaque
  paging, byte-safe 8 KiB results and the existing 4-call budget; `memory_open`
  returns the full item and provenance within 4 KiB and 8 calls, refusing
  unknown, foreign and quarantined ids identically.
- Quarantined content never contributes a facet, title, id or text to a map,
  search or open result; the only quarantine exposure is a count.
- Every gate (memory off, incognito, policy unavailable, no folder, tool
  disabled) produces no map and no cursor advance; preview is read-only.
- Scope isolation and v4 retrieval behavior are unchanged; `MEMORY_RETRIEVAL_VERSION`
  remains 4 and M004 remains unauthorized.
- Focused and broad checks pass; tests, commands and migration impact are
  recorded in the closure record; no product code is claimed without execution.

## 13. Stop conditions

Stop for: a map or tool result that exposes another scope, descendant memory or
quarantined content; a map or block exceeding 12 KiB / 8 KiB; a change to
`MEMORY_RETRIEVAL_VERSION`, ranking or candidate caps on the default path; a
provider or model call in the map or tool path; a cursor advance on preview or
failed composition; a missing exact-count reconciliation for a write path; a
byte-unsafe truncation; a migration number collision without renumbering; or a
test claimed as passing without being run.

## 14. Closure and handoff

Closure requires `plans/closure/memory/011-status.md` with the actual migration
number, the requirements-to-evidence matrix, exact focused and broad command
results, the focused test names, the measured block bytes at the test fixtures,
the scope/gate matrix, known limits and the next-plan handoff. Update
`plans/subsystems/memory-roadmap.md`, `plans/registry.md` and the memory
architecture note in the same change. Memory M013 may then start against the
frozen map, snapshot field and tool contract; M012 and Agents 004 remain
independent of the closure except for shared fixtures.
