# Memory M013 — Unified agent memory retrieval and context

Status: **closed** (evidence recorded 2026-12-17). M011 supplies the tool contract
and awareness snapshot; this plan makes episodes and summary nodes first-class
searchable objects and makes agent context query-conditioned. Closure record:
[013-status](../../closure/memory/013-status.md).

Repository baseline: commit `8fd8325` ("docs(plans): integrate local client contract"),
branch `feat/auto-20261217-5706c8ba`, schema 46, `MEMORY_RETRIEVAL_VERSION = 4`.
Migration 0049 is provisional if M011 takes 0047 and M012 takes 0048; take the
next free number at implementation.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md).
Applicable ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md),
[ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md),
[ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md).
Process: [planning process](../../003-planning-process.md) §2.

Primary class: retrieval and agent memory quality.

## 1. Objective

Make the memory that agents already write retrievable. Episodes and summary nodes
are produced on task, wake and chat settle and on compaction, but only
`agent_memory_bundle` reads them, and it returns the newest 100 rows per table
in a fixed order. The root bot's composed context never reads summary nodes or
the project summary. This plan:

- indexes `memories`, `memory_episodes` and `memory_summary_nodes` in one
  derived lexical search index with per-scope partitions;
- extends the M011 `memory_search` and `memory_open` contract with
  `fact`, `episode` and `summary` object types, stable prefixed ids,
  filters, totals and paging;
- replaces the fixed 100-row agent bundle with a bounded, deterministic context
  selected from the task goal, acceptance criteria and recent turns, with the
  M011 awareness map and ids;
- gives the root bot its own folder's summaries and a populated
  `project_summary_version` without exposing descendant memory;
- gives persistent children `memory_search` and `memory_open` automatically
  when their parent holds them, and keeps ephemeral agents stripped.

No ranking version change, no dense retrieval and no compaction change are in
this plan; Agents 004 owns durable per-span summaries.

## 2. Readiness and dependencies

HARD: Memory M011 closed (map, snapshot, `memory_search` filters/paging and
`memory_open`). M011 cannot be bypassed because this plan extends its exact
tool and snapshot contract.

INTERFACE: the M011 tool schema and handler in `crates/eggui-server/src/main.rs`;
the M011 awareness snapshot and derived tables in `crates/eggui-store/src/lib.rs`;
`agent_memory_bundle` and the episode/summary writers in
`crates/eggui-store/src/agent_memory.rs`; the agent block renderer and context
builder in `crates/eggui-server/src/agents.rs`; the bot memory block in
`crates/eggui-server/src/bots/context.rs`; the delegation tool set in
`agents.rs:2517-2536`; the ephemeral tool strip in `main.rs:14379-14381`;
the code-defined tool catalog; the ADR-0029 additive client contract.

SOFT: Memory M012's scope-token helper and v5 variant can be reused if it has
landed; this plan works on the v4 default and does not require M012's FTS table.
Memory M014 consumes the unified objects for the cold tier. Agents 004 needs
this plan's indexing and subject resolution to make per-span summaries visible.

OPERATIONAL: none. No dataset or provider is required; the query-conditioned
context is lexical and deterministic.

## 3. Inspected current-state evidence

- `agent_memory_bundle` loads active `memories`, then episodes, then summary
  nodes from the agent's folder with `LIMIT 100` per table
  (`crates/eggui-store/src/agent_memory.rs:108-131`). It is the only reader of
  `memory_episodes` and `memory_summary_nodes`; retrieval and
  `memory_search` read only `memories` (audit MEM-07).
- Episode writers exist for task, wake and chat settle
  (`agent_memory.rs:174-260`). Conversation and project summary nodes are
  upserted under fixed ids (`agent_memory.rs:285-395`), so the current
  "tree" holds at most one node per conversation and one project node per
  folder.
- `render_agent_memory_block` concatenates active memories, episodes and
  summary nodes in that fixed order until the 8 KiB block cap
  (`crates/eggui-server/src/agents.rs:2013-2074`); `build_agent_context`
  calls `agent_memory_bundle` (`agents.rs:2154-2162`). The task item goal and
  acceptance are already in the agent prompt (`agents.rs:2098-2115`), but they
  are not used as a retrieval query.
- The root bot memory block reads only `memories` from the bot's hidden folder
  and records `project_summary_version: None`
  (`crates/eggui-server/src/bots/context.rs:776-853`). Root bot compaction
  writes a project summary node but the block never reads it.
- Delegation auto-adds only the protocol tools (delegate, ask, report, request)
  and otherwise passes the parent's tool set through
  (`crates/eggui-server/src/agents.rs:2517-2536`). Ephemeral agents have
  `memory_search` and `memory_remember` stripped
  (`crates/eggui-server/src/main.rs:14379-14381`); persistent children do
  not receive memory read tools unless the parent explicitly lists them.
- The agent oversight route returns a read-only view of an agent's memory for
  the owner (Autonomy A005 closure, `plans/closure/autonomy/005-status.md`).
  It must not become a descendant search channel for the agent.
- `memory_episodes` and `memory_summary_nodes` have no FTS table
  (`crates/eggui-store/migrations/0043_agent_memory.sql`). The FTS tables for
  `memories` are `memory_fts` and, after M012, the optional
  `memory_fts_v5`.

## 4. Invariants and non-goals

Invariants:

- Scope isolation is unchanged. An agent searches and opens only its own folder
  and its own episodes and summary nodes. A bot searches its own hidden folder
  and its own agent's objects. A chat searches only its effective fact scopes
  and never an agent's episodes or summaries. Root oversight remains the
  separate read-only owner route and is never copied into the root bot's prompt.
- The M011 contract stays additive: `mem:<id>` ids, search filters, paging,
  byte caps and open budgets keep their meaning. `episode:<id>` and
  `summary:<id>` extend the id space; an unknown prefix is refused.
- Quarantined memory stays out of the unified index and out of agent context;
  summary nodes and episodes never include a quarantined item's content because
  they are written from events and conversation text, not from memory search.
- The unified index is derived, local and rebuildable. It is not exported; the
  existing episode and summary rows travel in export formats 9 and 10 as before,
  and import rebuilds the index.
- Agent context stays within the existing 8 KiB memory block, and the bot
  context within 12 KiB, with the M011 awareness slice included. The
  query-conditioned selection does not grow either block.
- The selection is deterministic, lexical and model-free. The same subject,
  database and query terms produce the same items. No embedding, provider call
  or model-based rewriting is used.
- The default fact retrieval path and `MEMORY_RETRIEVAL_VERSION = 4` are not
  changed for chat or bot messages. The new selection applies only to the
  agent context that currently uses the fixed bundle, and to the new object
  types inside the tool. Memory M004 remains unauthorized.
- The root bot context includes only its own folder's summary nodes and project
  summary; it never reads a child's memory, episode or summary.
- The awareness map for an agent counts the same subject as its retrieval;
  adding episodes and summaries to the map does not change the M011 byte
  budgets. A map in a chat still counts only facts.
- All context and tool results remain reference data, not instructions.
  Stored titles and summaries are quoted and byte-bounded, and cannot become
  an instruction or a tool call.

Non-goals:

- Rewriting compaction, introducing per-span immutable summary nodes, wake
  retries or non-blocking questions; Agents 004 owns those.
- Changing summary node upserts or the 4 KiB drift guard in this plan.
- Changing the default retrieval version, ranking weights or v4 chat/bot
  results; enabling dense retrieval or M004.
- A new HTTP route or web UI. The existing context preview renders the
  composed block, and the generated client stays valid.
- Cross-agent, group-scoped or shared memory; descendant memory in a parent's
  prompt; or a memory write path change.
- Cold tiering or consolidation changes; Memory M014 owns those.

## 5. Expected changes

### 5.1 Unified derived index (migration 0049)

Add a migration, provisional `0049_memory_unified_index.sql`, with a derived
FTS5 table `memory_unified_fts` plus a mapping table
`memory_unified_index(object_kind, object_id, rowid, subject_key, folder_id,
scope_key, PRIMARY KEY(object_kind, object_id))`. The FTS row stores the
kind-qualified title, body (fact content, episode summary or summary node
summary), retrieval keys and entities. `subject_key` is the owning agent id
for episodes and summary nodes, and the scope key for facts.

Triggers on `memories`, `memory_episodes`, `memory_summary_nodes` and
`memory_entities` keep the index current on insert, update and delete. The
backfill inserts every existing row in the migration. Quarantined memories are
excluded from the index by the trigger predicate. Existing `memory_fts` and
M012's optional v5 table are untouched; this index is used only by the
unified tool search and the query-conditioned agent context.

### 5.2 Unified search and open

Extend the M011 `memory_search` schema and handler without breaking its
fields: `type` accepts `fact`, `episode`, `summary` or `any` (default
`any` inside an agent or bot subject; chats accept `fact` only). Results use
the existing prefixed form: `[mem:<id>]` for facts, `[episode:<id>]` for
episodes and `[summary:<id>]` for summary nodes. The id after the first colon
is opaque and may itself contain colons; the first prefix selects the type. Each item reports type,
id, title, a byte-bounded snippet, status where applicable, timestamp and
provenance label. The header reports the exact total, the result range and the
next cursor. Paging, opaque cursors, the 8 KiB byte cap, the 4-call search
budget and the M011 filter fields remain unchanged; `status` applies to facts,
and `kind` applies to facts and summary levels where the field exists.

Extend `memory_open` to accept the three prefixes and return at most 4 KiB:
for a fact the M011 record and provenance; for an episode its source, time
range, group, through message and summary; for a summary node its level,
version, parent id, through message, updated time and summary. An item outside
the subject's folder or agent, an unknown id, a quarantined fact and an unknown
prefix all return `not_found` identically. The 8-call open budget is
unchanged.

### 5.3 Query-conditioned agent context

Add a store function `agent_memory_context(subject, query_terms, budget)` that
replaces the fixed `agent_memory_bundle` call in `build_agent_context`. The
query terms are derived deterministically from the task item's goal and
acceptance text already in the prompt and from a bounded slice of recent
messages; the builder does not call a model. It selects, in a fixed order:

- facts in the agent's folder using the v4 default retrieval (or the M012 v5
  path only when that setting is on) with the task terms;
- episodes and summary nodes belonging to the agent and folder, ranked by the
  same deterministic lexical transform with recency from `updated_at_ms`;
- awareness counts from M011 limited to the same subject.

Selection is bounded by the 8 KiB memory block, with the M011 1 KiB awareness
slice first and whole items dropped to fit. If no query terms exist, it falls
back to the newest and most important bounded rows. The renderer lists ids in
the stable prefixed form, labels stored text as reference data and never reads
another agent, a descendant or a sibling. `agent_memory_bundle` remains for
read-only tests and the owner oversight route; no other reader is added.

### 5.4 Root bot summaries and project summary version

Extend the bot memory block in `bots/context.rs` to include the root bot's own
hidden-folder summary nodes and the project summary node, limited to the bot's
own folder and agent, and to set `project_summary_version` from the project
summary node's version. The block keeps its 12 KiB cap and the M011 1.5 KiB
awareness slice; summary text is included only when the policy allows memory
and the bot's memory tools are available. Descendant memory is never read. The
bot context preview remains read-only and must show the same composed text
without writing a cursor.

### 5.5 Persistent children and tool attenuation

In delegation, when a child is persistent and its parent's effective tool set
contains `memory_search` and `memory_open`, add those two tools to the
child's tool set automatically; if the parent lacks one, the child lacks it.
The existing protocol tools remain additive. Ephemeral children are stripped
of `memory_search`, `memory_open` and `memory_remember` by the existing
strip path, which is extended to the new tool. The same memory policy,
incognito and pause gates apply. The tool catalog entry and the
catalog-completeness test include the new tool. No new HTTP route is added.

### 5.6 Protocol and snapshot

No path, method or JSON field is removed. The existing snapshot shape remains
valid; `project_summary_version` is an existing optional field that is now
populated for the root bot. If a generated client surface changes, regenerate
and run the web checks; no UI component is edited. Tool definitions remain
prefix-stable and model-facing only.

## 6. Ordered work packages

- **WP1 — Unified index and backfill.** Add migration 0049, the mapping and FTS
  tables, triggers and backfill; verify equality across facts, episodes and
  summaries, trap quarantine and cascades, and prove rebuild after import.
- **WP2 — Search/open object types.** Extend the M011 handler for `type`,
  prefixed ids, the three filters and unified totals/paging; extend
  `memory_open` and its refusals; keep the byte and call budgets.
- **WP3 — Subject-scoped awareness.** Limit the M011 awareness snapshot to the
  same subject for agents and bots; count episodes and summaries in the same
  slices; prove the byte caps are unchanged.
- **WP4 — Query-conditioned agent context.** Replace the fixed bundle call in
  `build_agent_context` with the bounded, deterministic selection; verify the
  goal terms select older relevant items and that the 100-row order is gone.
- **WP5 — Root bot summaries and children.** Populate the root bot summary
  context and `project_summary_version`; auto-add the two tools for
  persistent children and strip them for ephemeral children; test attenuation.
- **WP6 — Contract, docs and closure.** Regenerate any generated client types,
  update the architecture notes, the tool catalog descriptions, the roadmap and
  the registry; record the actual migration number and test evidence.

## 7. Crash, cancel, error and concurrency semantics

- Index triggers run in the source transaction; a crashed write rolls back the
  source and the index together. A failed migration or backfill leaves the old
  state intact and is retried in a transaction.
- An index rebuild is idempotent. A failed unified search returns the M011
  fail-open behavior: no unified results or an omitted memory block, never a
  failed chat or wake; the failure is logged.
- A memory, episode or summary that is deleted or moved between candidate
  collection and open is rejected at read time. A change of status or scope
  is re-checked before an item enters a result or the context.
- A cancelled tool call returns the ordinary cancelled result and writes
  nothing. Search and open are read-only; the context builder writes only the
  M011 cursor with the run snapshot, and only on a committed run or wake.
- The context preview and the owner oversight route are read-only and run
  outside the cursor-advancing path. Two concurrent agent runs may both see
  the same item; no item is hidden by a later cursor.
- A root bot run and a child run read different subjects; a concurrent move
  of an agent re-checks the subject at read time and the old parent cannot
  observe the moved agent's summaries.

## 8. Migration and compatibility

Migration 0049 adds only derived tables and triggers; it rewrites no memory,
episode or summary row and changes no export format. Export formats 9 and 10
already carry episodes and summary nodes; the unified index is omitted and
rebuilt on import. An older build ignores the new index and still reads
`memory_fts`; a build without migration 0049 never runs this plan's queries.
The M011 tool schema fields remain valid; the only change is new type values
and new id prefixes, additive to the text contract. `MEMORY_RETRIEVAL_VERSION`
stays 4 and the default chat and bot retrieval paths are unchanged.

## 9. Focused tests

- Index tests: facts, episodes and summary nodes appear once in the unified
  index after insert; edits and deletes update it; a quarantined fact never
  appears; a folder or agent cascade removes rows; a rebuild reproduces the
  exact index from source; export round-trip omits and rebuilds it.
- Unified search tests: each type filter returns only that type; `any`
  returns all allowed types in a deterministic order; prefixed ids round-trip
  through `memory_open`; an unknown prefix and a foreign subject return
  `not_found`; totals and paging are exact and byte-safe; search budget stays
  4 calls.
- Subject isolation tests: an agent never sees a sibling, a parent or a
  descendant; a child never sees the root's summaries; a global chat sees no
  episodes or summaries; the root bot sees its own folder summary and not a
  child's; the root oversight route stays read-only.
- Agent context tests: a goal term retrieves an older relevant episode or
  summary instead of the newest 100; a recent message term affects selection;
  with no terms the bounded fallback is deterministic; the newest-100 bundle
  is no longer called; the block stays at 8 KiB with the M011 awareness slice;
  a wake brief token is never returned as memory.
- Root bot tests: the own folder's summary nodes and `project_summary_version`
  are present; no descendant text appears; the block stays at 12 KiB; a
  preview does not advance a cursor.
- Child tool tests: a persistent child of a parent with both tools receives
  both automatically; a parent without them yields a child without them; an
  ephemeral child is stripped; memory off, incognito and paused gates deny
  search and open.
- Regression tests: default v4 fact retrieval and `MEMORY_RETRIEVAL_VERSION = 4`
  are unchanged for chat and bot messages; no embedding path is read; M004
  remains unauthorized.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`cargo test -p eggui-store --locked agent_memory -- --nocapture`;
`cargo test -p eggui-server --locked agent_memory -- --nocapture`;
`cargo test -p eggui-server --locked memory_search -- --nocapture`;
`cargo test -p eggui-server --locked bot_context -- --nocapture`;
`npm --prefix web run check`; `npm --prefix web run test`;
`npm --prefix web run build`. No browser gate is required; the existing
context preview is covered by the server tests and no owner UI changes.

## 11. Documentation

Update `architecture/memory.md` with the unified index, object ids, unified
search/open, subject resolution, query-conditioned agent context and root bot
summary awareness; update `architecture/agents.md` with the child tool
attenuation and context composition; update the tool catalog description, the
memory roadmap and the registry. The closure record states the actual migration
number and the test results.

## 12. Acceptance criteria

- Episodes and summary nodes are searchable and openable through the M011 tool
  contract with `episode:` and `summary:` ids; facts keep `mem:` ids;
  filters, totals, paging, byte caps and call budgets hold.
- Agent context is selected from task goal, acceptance and recent terms instead
  of the fixed newest 100 rows; it stays within 8 KiB, includes the awareness
  map and never reads another subject.
- The root bot sees its own folder's summary nodes and a populated
  `project_summary_version` within 12 KiB; no descendant memory appears.
- Persistent children receive both memory tools automatically only when the
  parent holds them; ephemeral children have none; all policy gates hold.
- Default v4 retrieval is unchanged and `MEMORY_RETRIEVAL_VERSION` remains 4;
  no dense retrieval, model call or export-format change is introduced.
- Focused and broad checks pass and are recorded in the closure record.

## 13. Stop conditions

Stop for: a unified result crossing scope, agent or subject boundaries; a
descendant's memory appearing in a parent or root bot context; a quarantined
fact appearing in the index, a search result or a summary; a block exceeding
8 KiB or 12 KiB; an automatic tool grant wider than the parent's; a change to
compaction, the default ranking or `MEMORY_RETRIEVAL_VERSION`; a model or
embedding call; or tests reported without execution.

## 14. Closure and handoff

Closure requires `plans/closure/memory/013-status.md` with the actual migration
number, the requirements-to-evidence matrix, exact test commands and results,
subject-isolation evidence, block byte measurements, known limits and the
handoff to M014 and Agents 004. Update `plans/subsystems/memory-roadmap.md`
and `plans/registry.md`. M014 may then build the cold tier and health surface
on the unified objects; Agents 004 may then add per-span durable summaries
that this index can see.
