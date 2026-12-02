# Memory M028 — Episode retrieval for bots and persistent agents

Status: **closed** (2026-12-02), implemented in the uncommitted working tree; commit pending; closure record at [plans/closure/memory/028-status.md](../../closure/memory/028-status.md). Migration
`0061_memory_episode_fts.sql` (schema 61), additive. Repository baseline `e11d6f7`,
schema 60. Companion research:
[2026-12-01 audit](../../research/2026-12-01-bot-memory-delegation-and-tool-use-audit.md) (F6).
Primary class: capability, memory.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md) and
[bot-memory-roadmap](../../subsystems/bot-memory-roadmap.md).
Applicable decisions: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md)
(scoped retrieval), [ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md) (the policy
gate), [ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md) (agent
memory retention), [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
(bot memory). Process: [planning process](../../003-planning-process.md) §2.

## 1. Objective

A bot or a persistent agent can recall its own past work after it falls out of the five-line
prompt tail. `memory_search` returns episodes as well as memory items, from the same scope,
under the same policy gate, with the same per-run and per-payload bounds.

The prompt block does not change: the episode tail stays bounded, and retrieval is what
reaches older history. Nothing is deleted, promoted or rewritten.

## 2. Readiness and dependencies

- **Hard:** none.
- **Interface:** `memory_episodes` and `memory_summary_nodes`
  (`crates/eggui-store/migrations/0043_agent_memory.sql`), retention classes
  (`0048_bot_wake_episodes_and_retention.sql`), `bot_recent_episodes`
  (`crates/eggui-store/src/agent_memory.rs:316`), `retrieve_memories_with_policy`
  (`crates/eggui-store/src/lib.rs:4167-4205`), the `memory_search` branch
  (`crates/eggui-server/src/main.rs:13578-13690`), `refresh_memory_tool_policy`, and the
  `memory_fts` rebuild path.
- **Soft:** [Tools M002](../tools/002-tool-result-integrity.md) supplies the payload marker the new
  result uses at its bound.
- **Operational:** a copy of the live database for the migration rehearsal; the migration is
  additive and the FTS table is derived, so no row is rewritten.

## 3. Inspected current-state evidence

- `memory_episodes` stores `agent_id`, scope, folder, conversation, group, title, summary,
  source, start/end, watermark and `retention_class` (`0043`, `0048`). It has indexes on
  `(agent_id, ended_at_ms)` and `(folder_id, ended_at_ms)` and no FTS table.
- Episodes are written by `insert_bot_wake_episode`, `insert_wake_episode` and
  `insert_chat_episode`, inside the run settlement transaction.
- `bot_recent_episodes` returns at most 20, filtered to `retention_class IN ('hot','warm')`
  and joined to the bot's main root agent (`agent_memory.rs:316-340`). The bot prompt passes
  `EPISODES_MAX_LINES = 5` and `EPISODES_MAX_BYTES = 2 KiB` (`bots/context.rs:46-49`).
- `memory_search` (`main.rs:13578`) calls `retrieve_memories_with_policy` with the run's
  folder and inheritance, an eight-item limit and a four-call per-run budget, then renders
  an 8 KiB payload. It never reads `memory_episodes`.
- `retrieve_memories_with_harness` builds an FTS query over `memories` only
  (`lib.rs:4186-4225`, candidate queries at `:4365`, `:4376`). `memory_fts` is the only
  memory FTS table.
- The policy gate is already per call: `refresh_memory_tool_policy` re-checks the global
  pause, the conversation memory flag and the folder mode before every search, and
  `bots/context.rs` gates its episode tail on the same `policy.own_enabled`.
- The quota is 20,000 episodes per bot by default (`bot_memory_policy.quota_episodes`), so a
  five-line tail is a very small window on a large store.
- Derived tables are excluded from the portable export and rebuilt on import; `memory_fts`
  has an explicit rebuild (`rebuild_memory_index`). The new table must join both paths.

## 4. Invariants and non-goals

Invariants:

- Scope isolation is unchanged. A bot reads only its own folder, and the rows are also
  filtered to its root agent. A persistent agent reads only its own folder and its own
  agent id. A sibling, a parent and a plain chat read nothing.
- The existing memory policy gate applies first: a paused global setting, an incognito
  conversation or a project mode of `off` returns no episodes, exactly as it returns no
  memories.
- Episodes are reference data, never instructions. The payload carries the same untrusted
  framing the tool already uses, plus a line that an episode is derived and may be stale.
- Retention is unchanged. The search reads `hot`, `warm` and `cold`; `archive` stays out of
  model retrieval, as it is out of the prompt. Nothing is promoted or demoted by a read.
- The per-run memory-search budget (4), the eight-result limit and the 8 KiB payload are
  unchanged. An episode result cannot displace the per-run cap.
- The prompt block and `MemorySnapshot` are unchanged: this plan adds a tool path, not a
  new injected section.
- The FTS table is derived. Deleting or rebuilding it loses no canonical row.

Non-goals:

- Summary-node search, playbook search, or a unified "everything" search.
- Cross-agent, team, sibling or global episode retrieval.
- Embeddings or a semantic channel; M014 stays blocked.
- Changing the episode tail, the quota, the retention thresholds or the maintenance pass.
- Episode editing, deletion or owner promotion from the tool.
- A new prompt section or a change to `MemorySnapshot`.

## 5. Expected changes

### 5.1 Migration 0061

```sql
CREATE VIRTUAL TABLE memory_episode_fts USING fts5(
  id UNINDEXED, title, summary,
  content='memory_episodes', content_rowid='rowid',
  tokenize='porter unicode61'
);
```

Insert, update and delete triggers keep it synchronized with `memory_episodes`, mirroring
`memory_fts`. The migration ends with a rebuild so existing episodes are indexed. The
external-content table stores no copy of the text.

### 5.2 Store

`search_episodes(scope: EpisodeScope, query: String, limit: usize) -> Vec<EpisodeScore>`,
where `EpisodeScope` carries `folder_id` and `agent_id`, plus a `retention` filter of
`hot|warm|cold`. It builds an FTS query with the same term rules the memory path uses
(`memory_terms_parts`, OR-oriented quoted terms, the same length floor) and ranks by FTS
BM25 with a retention boost (hot > warm > cold) and an `ended_at_ms` recency tie-break. The
score is returned to the caller but not stored in any snapshot.

A rebuild function extends `rebuild_memory_index` to rebuild both FTS tables.

### 5.3 Server

- `memory_search` resolves the actor's episode scope beside the existing memory scope:
  a bot → its folder and its main root agent; a persistent agent → its own folder and agent
  id; anything else → no episode scope.
- It queries both sources, renders at most five memories and three episodes by default,
  lets an empty source lend its share to the other, and keeps the payload at 8 KiB using
  the bounded-payload helper from Tools M002.
- Episode hits render as `[ep:ID] ended=<date> source=<task|wake|chat> retention=<class> |
  title` followed by a bounded summary excerpt. The header states the untrusted, derived,
  possibly-stale framing once.
- The tool description gains one clause: it also searches the bot's own episodes.
- The per-call policy re-check runs once, before either source, so a mid-run pause or
  incognito switch applies to both.

## 6. Ordered work packages

- **WP1 — Migration 0061.** Table, triggers and rebuild; a schema-60 fixture migrates and
  reports 61 with no row rewritten. *Verifiable when:* the migration test passes and a
  delete of an episode removes its FTS row.
- **WP2 — Store search and rebuild.** `EpisodeScope`, `search_episodes`, the rebuild
  extension and the scope/retention matrix tests. *Verifiable when:* a bot cannot read a
  sibling's episode and an incognito scope returns none.
- **WP3 — Tool integration.** Scope resolution in `memory_search`, the two-source split, the
  labels and the 8 KiB bound. *Verifiable when:* a query that only an episode matches
  returns that episode with the right label, and the payload stays inside its bound.
- **WP4 — Portable export.** Exclude the derived table and rebuild it on import, beside
  `memory_fts`. *Verifiable when:* an export/import round trip returns the same search
  results.
- **WP5 — Docs and registry.** `architecture/memory.md` (the episode source and its gate),
  `architecture/bots.md` (one line that episodes are searchable), the roadmaps and the
  registry.

## 7. Crash, cancel, error and concurrency semantics

- The FTS triggers run inside the episode's own settlement transaction, so a rolled-back
  wake writes neither the episode nor its index row.
- A search during a concurrent settlement sees either both rows or neither, never an
  unindexed episode.
- A corrupt or missing FTS row degrades that episode's recall, not the search: a query
  failure returns the memory results and a diagnostic, mirroring the existing fail-open
  memory path.
- Cancellation is checked before the search; an in-flight SQLite read completes or is
  dropped by the store's existing blocking-task boundary.
- A migration interrupted before `user_version` is set rolls back as one transaction.
- Rebuilding the index while a search runs returns either the old or the new rows; SQLite's
  transaction boundary makes the rebuild atomic.

## 8. Migration and compatibility

- Migration 0061 is additive: one virtual table and three triggers. No column, no row
  rewrite, no quota change.
- The table is derived, so a downgrade loses only the index; the previous binary ignores it
  and the episodes remain.
- The portable export format is unchanged in shape; the derived table is excluded and
  rebuilt on import, exactly as `memory_fts` is. An older import has no episode rows to
  index and rebuilds an empty table.
- A client that never calls `memory_search` sees no change. The tool result shape gains
  `[ep:...]` entries; the model-facing description says so.

## 9. Focused tests

- Migration: schema 60 fixture → 61; insert, update and delete keep the FTS row in sync; a
  rollback leaves neither row.
- Scope: a bot finds its own episode; the same query for another bot's folder finds
  nothing; a persistent agent finds its own and not a sibling's; an ephemeral agent and a
  plain chat have no episode scope.
- Policy: global pause, incognito and project mode `off` each return no episodes while
  returning the same memory result set as today.
- Retention: `hot`, `warm` and `cold` are searchable; `archive` is not; a read changes no
  retention class.
- Ranking: an episode matching the query outranks a cold, older one; the order is
  deterministic across runs.
- Payload: five memories and three episodes fit 8 KiB; a maximal episode is cut with the
  Tools M002 marker; the header framing appears once.
- Budget: four searches per run still bound the total across both sources.
- Export: a round trip preserves the search results and excludes the derived table.

## 10. Broad tests and verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Migration rehearsal on a copy of the live database, never the live file:

```sh
cp ~/.local/share/eggui/eggui.sqlite3 /tmp/m028-rehearsal.sqlite3
cargo run -p eggui-server -- doctor --db /tmp/m028-rehearsal.sqlite3
```

Live check: a bot whose episode tail holds five recent items answers a question about a
wake older than those five, with an `[ep:...]` citation. No browser change is required.

## 11. Docs

`architecture/memory.md`: the episode source, its scope rule, its retention filter and the
policy gate. `architecture/bots.md`: episodes are retained and searchable, and the tail is
not the retrieval boundary. `plans/subsystems/memory-roadmap.md`,
`plans/subsystems/bot-memory-roadmap.md` and `plans/registry.md`: M028.

## 12. Acceptance

1. `memory_search` returns episodes from the actor's own scope and never from a sibling, a
   parent or another project.
2. The pause, incognito and `off` modes return no episodes.
3. `archive` episodes are not returned and no read changes a retention class.
4. The payload stays within 8 KiB and a cut is disclosed.
5. The per-run search budget is unchanged.
6. Migration 0061 is additive, the rebuild works, and the portable round trip preserves
   search results.
7. The full gate set passes and the live check cites an older episode.

## 13. Stop conditions

- The external-content FTS table cannot be kept in sync with an existing episode write path.
- The scope query cannot distinguish two agents that share a folder.
- The migration would rewrite or delete a canonical row.
- The payload cannot stay within 8 KiB without dropping the untrusted framing.
- A result would expose a summary node, a playbook or a memory row outside the existing
  memory scope.

## 14. Closure evidence and handoff

Closure record at `plans/closure/memory/028-status.md` with a requirements-to-evidence
matrix for the seven acceptance items, the exact commands and results, the migration
rehearsal on a database copy, the scope matrix, and the live older-episode citation.
Handoff: summary-node search and a shared renderer for the two memory blocks remain
unplanned; the latter should follow this work, not lead it.
