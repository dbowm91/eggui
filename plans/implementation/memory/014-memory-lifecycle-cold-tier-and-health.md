# Memory M014 — Memory lifecycle, cold tier, consolidation and health

Status: **closed** (evidence recorded 2026-12-17). The cold tier
needs the awareness counts (M011), citation and injection accounting (M012) and
the unified fact, episode and summary objects (M013). Closure record:
[014-status](../../closure/memory/014-status.md).

Repository baseline: commit `8fd8325` ("docs(plans): integrate local client contract"),
branch `feat/auto-20261217-5706c8ba`, schema 46, `MEMORY_RETRIEVAL_VERSION = 4`.
Migration 0050 is provisional if M011, M012 and M013 take 0047–0049; take the
next free number at implementation.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md).
Applicable ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md),
[ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md),
[ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md).
Process: [planning process](../../003-planning-process.md) §2.

Primary class: memory lifecycle, consolidation and owner transparency.

## 1. Objective

Give a months-old memory corpus a bounded, reversible lifecycle. Today active
rows accumulate without a cold tier or owner-facing health surface, superseded
rows have no restore path, and consolidation only compares the first rows it
scans. This plan adds:

- a reversible **cold tier** on facts, episodes and summary nodes, with automatic
  eligibility from citation accounting, explicit owner cold/warm actions and a
  small labelled exact-match injection path;
- an owner **superseded restore** with explicit conflict rules and no automatic
  deletion;
- **entity-blocked bounded consolidation** that preserves the existing 0.85
  similarity threshold, protected-row skips and ADD-only supersession;
- a **memory health** section in the existing status API and Memory settings
  page, plus cold counts in the M011 awareness map.

No row is deleted by lifecycle maintenance, no ranking version changes, and the
export format stays unchanged: cold state is local and is recomputed after
import.

## 2. Readiness and dependencies

HARD: Memory M011 closed (awareness map and cold-count extension point); Memory
M012 closed (citation/injection accounting and the opt-in v5 candidate); Memory
M013 closed (unified objects, subject resolution and the unified search/open
contract). Cold eligibility depends on M012 counters, and cold search depends on
M013's unified index.

INTERFACE: `memories`, `memory_episodes` and `memory_summary_nodes` and their
existing status/validity fields; M012's `last_cited_at_ms`, `citation_count`
and `injection_count`; M013's `memory_unified_index`, `memory_unified_fts`
and subject resolution; M011's `memory_awareness_scopes`, facets, snapshot and
renderer; the `/api/v1/memories` routes and `MemoryPatch`; the existing
`MemoryManager.svelte` settings panel and its browser tests.

SOFT: Agents 004's per-span durable summary nodes will become cold candidates
after they land; this plan does not require Agents 004 and treats any level-1
summary node generically. Memory M015 evaluates the lifecycle slice and the cold
tier.

OPERATIONAL: browser evidence for the Memory settings page changes.
No external dataset or provider is needed; the browser gate uses local fixtures.

## 3. Inspected current-state evidence

- Consolidation uses token-set Jaccard `>= 0.85`, scans at most 500 rows, makes
  at most 25 supersessions and stops within 60 seconds per pass
  (`crates/eggui-store/src/lib.rs:1760-1763`, `8968`). It retires duplicates
  by supersession only; Memory M008's closure leaves automated pruning and
  owner restore as future work.
- `memories` has `pinned`, `kind` (including `profile`), `user_edited`,
  `status` (`active`, `superseded`, `quarantined`), `valid_from_ms`,
  `valid_to_ms` and `superseded_by`, but no cold column
  (`crates/eggui-store/migrations/0009_scoped_memory.sql`,
  `0010_memory_extraction.sql`, `0044_agent_grants_and_quarantine.sql`).
  `memory_episodes` and `memory_summary_nodes` likewise have no cold column
  (`0043_agent_memory.sql`).
- `GET /api/v1/memories/status` returns memory enabled, auto-capture flags,
  global/project item totals, job counts and maintenance counts
  (`crates/eggui-server/src/main.rs:4186-4204`). It has no status breakdown,
  cold count, episode or summary count, protection count, oldest age or last
  maintenance result. `MemoryManager.svelte` shows the job badges, item totals
  and the memory library (lines 132–780); it has no health subsection and no
  cold/warm or restore control.
- `GET /api/v1/memories` accepts `q`, `scope`, `folder_id`, `status`,
  `pinned`, `limit` and `offset` (`MemoryQuery`,
  `crates/eggui-store/src/lib.rs:1880-1896`); `PATCH /api/v1/memories/{id}`
  takes `MemoryPatch` with content and metadata fields only
  (`lib.rs:1859-1878`). There is no owner restore operation for a superseded
  row.
- M012 adds `citation_count`, `injection_count` and `last_cited_at_ms` to
  `memories` and updates them in the injection and citation paths. M011's
  awareness scope table has `active`, `superseded` and `quarantined` status
  counts and a 1.5 KiB bot / 1 KiB chat/agent map slice.
- M013 adds `memory_unified_fts` with subject and scope keys for facts,
  episodes and summaries, and extends `memory_search` and `memory_open` to
  all three types with prefixed ids. Cold search and the awareness extension
  build on those contracts.
- The web client is generated from the Rust schema and checked by
  `npm --prefix web run check`; the Memory settings panel has local unit
  tests, and the repository requires browser visual/accessibility evidence for UI
  work.

## 4. Invariants and non-goals

Invariants:

- **No automatic deletion.** Cold marking, consolidation supersession and restore
  never delete a memory, episode or summary row. Only the owner's existing
  delete action removes a row; consolidation remains ADD-only supersession.
- **Reversible and owner-controlled.** Every cold row has an owner warm action;
  a citation warms a cold row in the same transaction. A superseded row can be
  restored under the stated conflict rule. Owner actions are not hidden.
- **Scope and policy.** Cold and health counts use the same scope resolution as
  retrieval; a global chat never sees project memory, an agent never sees
  another agent's rows, and the root oversight route stays read-only. Memory off
  or incognito shows no health counts from memory? The settings page is an owner
  surface, not a chat; its health is local owner data scoped to the selected
  project or global. No chat or agent may read another scope's health.
- **Protection.** Automatic cold marking excludes pinned, profile,
  user-edited, sensitive, active-successor-protected and project-summary rows;
  consolidation also skips those protected rows. Quarantined and superseded rows
  are not cold candidates.
- **Bounded.** Every maintenance pass is bounded in rows, pairs and wall time
  (60 seconds) and writes one audit run row with counts. Cold eligibility uses
  indexes and never scans the whole corpus in one transaction. The health
  aggregate is indexed and bounded; the awareness slice stays at 1 KiB / 1.5 KiB
  and the 8 KiB / 12 KiB block caps do not grow.
- **Citation-based retention.** Automatic cold eligibility uses
  `last_cited_at_ms` or `updated_at_ms`; injection exposure does not keep an
  item warm. A citation always warms a cold item.
- **Cold visibility.** Cold rows are searchable in unified search with a
  `cold` label and are excluded from ordinary automatic injection. The only
  automatic injection of a cold row is an exact title or entity match, at most
  one item and 1 KiB, in a labelled `[cold]` segment, and only when it fits
  the existing block without evicting warm items or the awareness slice.
- **Consolidation threshold.** The 0.85 token-set Jaccard threshold, protected
  skips and ADD-only supersession are preserved. Entity blocking only changes
  which bounded pairs are compared, not the threshold or the write shape.
- **Version and privacy.** `MEMORY_RETRIEVAL_VERSION = 4` on the default
  path; the M012 v5 candidate remains default-off. No embedding, model call or
  remote service. Memory M004 remains unauthorized. Export format 10 is unchanged
  and cold state is derived/recomputed, not exported.
- **Reference data.** Health labels, cold labels and awareness counts are
  harness text, not instructions. Stored titles and summaries remain reference
  data; no lifecycle path can turn them into instructions or tool calls.

Non-goals:

- Deleting or pruning memory automatically; changing the owner delete action.
- Changing the 0.85 similarity threshold, the 25-supersession cap or the 60s
  budget; adding model-based semantic consolidation.
- Changing default retrieval ranking, v4 scoring, M012's v5 default or
  `MEMORY_RETRIEVAL_VERSION`.
- Dense retrieval, M004, graph memory or cross-scope sharing.
- New wake scheduling, compaction changes or non-blocking questions (Agents 004).
- A new HTTP route for health; the existing status route is extended additively.

## 5. Expected changes

### 5.1 Schema and derived counts (migration 0050)

Add a migration, provisional `0050_memory_lifecycle.sql`, that adds:

- `cold_at_ms INTEGER` to `memories`, `memory_episodes` and
  `memory_summary_nodes`, with indexes for the cold scan by scope/agent and
  `cold_at_ms`;
- `cold_count INTEGER NOT NULL DEFAULT 0 CHECK(cold_count >= 0)` to
  `memory_awareness_scopes`;
- `memory_maintenance_runs(id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN
  ('consolidation','cold','rebuild')), scope_key TEXT, folder_id TEXT,
  started_at_ms INTEGER NOT NULL, finished_at_ms INTEGER, scanned INTEGER NOT
  NULL DEFAULT 0, changed INTEGER NOT NULL DEFAULT 0, cold_marked INTEGER NOT
  NULL DEFAULT 0, warmed INTEGER NOT NULL DEFAULT 0, error TEXT, created_at_ms
  INTEGER NOT NULL)`.

Update the awareness triggers to maintain `cold_count` when `cold_at_ms`
changes and when rows are inserted or deleted. Existing rows start warm. The
migration backfills counts; no source content is rewritten.

### 5.2 Cold eligibility, warming and restore

Add a deterministic store pass, `mark_cold_candidates(now, limit)`, run from
the existing dream/maintenance path. It selects active, non-protected rows whose
`COALESCE(last_cited_at_ms, updated_at_ms) < now - cold_after_days` (the
`memory_cold_after_days` setting, default 180), bounded per pass, and sets
`cold_at_ms = now`. Episodes and level-1 summary nodes are selected by the
same rule with `updated_at_ms`; level-2/project summary nodes, pinned,
profile, user_edited, sensitive and quarantined rows are excluded. Every pass
is bounded (rows, transaction size and 60 seconds) and writes a
`memory_maintenance_runs` row.

Warming happens in the citation transaction: when a citation selects a cold
item, clear `cold_at_ms` in the same transaction. Add owner actions through
the existing `PATCH /api/v1/memories/{id}` body:
`cold: true|false` sets or clears `cold_at_ms` without changing content or
marking `user_edited`; `restore: true` is valid only on a superseded row.
Restore re-activates the row when its active successor is absent, archived or
also superseded; when the active successor is unprotected, restore supersedes
that successor in the same transaction (`status='superseded'`, validity end
set, `superseded_by` pointing to the restored row); when the active successor
is pinned, profile or user_edited, restore is refused with `409
successor_protected`. A successful restore marks `user_edited=1`, so the restored
row is protected from automatic cold. No row is deleted and no protected row is rewritten.

Add `cold=true|false` as an additive `MemoryQuery` filter and `cold` to the
`MemoryRecord`/item DTO, and accept `status=cold` as an additive list value
for active cold rows. Existing `active`, `superseded` and `all` filters keep
their meaning.

### 5.3 Cold search and bounded injection

Extend the M013 unified search and open path so cold rows are searchable and
labelled `cold`; the result and open record include `cold_at_ms` or a cold
boolean. Ordinary retrieval excludes cold rows. A separate bounded exact-match
lookup may retrieve one cold row when the current prompt contains an exact
normalized title or entity phrase; it is added only after warm items and the
awareness slice, at most one item and 1 KiB, in a labelled `[cold]` segment,
and never evicts a warm item. A cold row never enters profile, pinned or summary
segments, and a citation of it warms it.

### 5.4 Entity-blocked bounded consolidation

Extend `consolidate_memories` to select candidate pairs blocked by shared
normalized entities (`memory_entities`) instead of only scanning the first 500
rows. Within each block, compare token sets with the existing 0.85 threshold,
skip pinned, profile, user_edited, sensitive, quarantined and superseded rows,
and apply at most 25 ADD-only supersessions in a 60-second pass. The pass is
deterministic, bounded per folder, writes a `memory_maintenance_runs` row and
never deletes. If no entity block exists, rows outside the scan are simply not
compared this pass; a later pass may see new entities.

### 5.5 Health API and settings UI

Extend `GET /api/v1/memories/status` additively with a `health` object:
counts by status (active, cold, superseded, quarantined), counts by artifact
(facts, episodes, summaries), protected counts (pinned, profile, user-edited),
oldest active timestamp, the number of dirty awareness scopes and the last
maintenance run (kind, finished time, counts, error). The existing fields are
unchanged. The response is owner-only, scope-filtered where a scope is supplied
and does not expose memory content.

Extend `MemoryManager.svelte` with a Memory health subsection (counts, labels,
refresh, empty/error state), a cold badge and a `Cold` filter in the library,
and `Move to cold`, `Warm` and `Restore` actions on the existing item rows.
Controls are keyboard reachable, labelled, disabled while busy and show the
server error for a protected-successor conflict. The health counts remain
bounded by the existing list limit; no new route is added. Update generated
client types if the schema changed and add browser evidence for the settings
page.

### 5.6 Awareness extension

Extend the M011 snapshot and renderer with the cold count from
`memory_awareness_scopes.cold_count`: the map shows active, cold, superseded
and quarantined counts within the existing slice. The cold count is a subset of
active and is not shown for quarantined rows. The map's tool sentence is
unchanged; the 1.5 KiB / 1 KiB budgets and block caps remain.

## 6. Ordered work packages

- **WP1 — Schema, indexes and audit runs.** Add migration 0050, the cold
  columns, cold count, maintenance run table, indexes and updated triggers;
  write audit rows from each maintenance pass. Verify backfill and exact counts.
- **WP2 — Eligibility and cold pass.** Implement `mark_cold_candidates`,
  protection rules, bounded batch/transaction/time handling and audit counts;
  verify idempotence and citation warming in the store.
- **WP3 — Owner cold/warm, restore and query.** Extend `MemoryPatch`,
  `MemoryQuery` and the item DTO; implement restore conflict rules; add store
  and HTTP tests for both actions and for the list filter.
- **WP4 — Cold search and injection.** Extend unified search/open labels, add
  the bounded exact-match cold injection segment and warming on citation;
  verify cold rows never enter ordinary retrieval or protected segments.
- **WP5 — Entity-blocked consolidation.** Replace the first-500 scan with
  bounded entity blocks while preserving the threshold, caps and protected
  skips; verify a duplicate beyond row 500 is found and a below-threshold pair
  is not.
- **WP6 — Health API and UI.** Add the status `health` object, the Memory
  health subsection, cold filter/badges and cold/warm/restore controls; update
  the generated client and run unit tests and the browser gate.
- **WP7 — Awareness, docs and closure.** Add cold counts to the M011 snapshot
  and renderer within the existing slice; update the architecture note, the
  roadmap and registry; record browser screenshots and all command results in
  the closure record.

## 7. Crash, cancel, error and concurrency semantics

- A cold pass runs in bounded transactions; a crash rolls back the current
  batch and its audit row, and the next pass continues from the unmarked rows.
  A failed pass records the error row and leaves rows unchanged.
- Owner cold/warm and restore run in one transaction with the source row; a
  failed request changes nothing. Restoring and superseding a successor is
  atomic, so a crash cannot leave both rows active or both superseded.
- A citation warms a cold row in the citation transaction; a cancelled or
  failed run does not warm it. Two concurrent citations are idempotent.
- A cold row that is promoted, edited or pinned while a maintenance pass is
  running is re-checked in the write transaction; the pass never overwrites a
  protection decision. A deleted row is skipped by the pass.
- Search and open are read-only and do not change cold state; only a citation
  warms. A cold row changing during a search is re-checked before it enters
  the result. The health aggregate may be one transaction stale during a pass
  and never blocks a chat.
- Consolidation writes only supersession and audit rows; a crash rolls back
  the current pass's supersessions. A rejected or timed-out pass records zero
  or partial counts truthfully and leaves uncommitted work for the next pass.

## 8. Migration and compatibility

Migration 0050 adds nullable cold timestamps, a derived cold count, a local
maintenance audit table and indexes; no memory, episode or summary content is
rewritten. Existing rows are warm. Export format 10 is unchanged and omits cold
state, cold counts and maintenance runs; import sets rows warm and rebuilds
counts, and the next maintenance pass can re-mark eligibility. The unified
index and awareness tables are derived and rebuilt. Existing `MemoryQuery`
filters and `PATCH` fields keep their meaning; the new fields and the health
object are additive under ADR-0029. No path, method or status code is changed
for existing requests; the restore conflict adds a new 409 code. The retrieval
version stays 4 and the v5 setting stays default-off.

## 9. Focused tests

- Cold eligibility: a stale unprotected row becomes cold; pinned, profile,
  user_edited, sensitive, quarantined, superseded and project summary rows do
  not; the 180-day threshold and the row cap are enforced; a second pass is
  idempotent and writes one audit row per pass.
- Warm: a citation clears `cold_at_ms` in the same transaction; owner
  `cold:false` clears it without changing content; a cold row is never warmed
  by mere injection without a citation; failed and cancelled runs do not warm.
- Cold search and injection: a cold row is returned by unified search with a
  cold label; it is excluded from ordinary context; an exact title or entity
  match injects at most one cold row and 1 KiB in a labelled `[cold]` segment;
  it never enters profile, pinned or summary segments and never evicts a warm
  item.
- Restore: a superseded row restores when no active successor exists; an
  unprotected active successor is superseded atomically; a protected active
  successor returns `409 successor_protected` and changes nothing; no delete
  occurs; the restored row is protected from automatic cold.
- Consolidation: an entity-blocked duplicate beyond the first 500 rows is
  superseded; a pair below 0.85 is not; a protected pair is skipped; the pass
  makes at most 25 supersessions within 60 seconds and writes audit counts; no
  row is deleted.
- Health and API: the `health` object equals direct SQL counts for status,
  artifact, protection, cold and the last maintenance run; the endpoint is
  owner-only and scope-filtered; existing fields and paths are unchanged;
  `status=cold`, `cold=true` and the patch fields behave additively.
- Awareness: the cold count equals the cold rows in the same subject; the map
  still fits 1.5 KiB (bot) and 1 KiB (chat/agent); the 12 KiB / 8 KiB block
  caps are unchanged; a dirty scope shows the updating marker.
- UI: the Memory health subsection renders counts and a last-run state, the
  Cold filter lists cold rows, the cold/warm/restore controls call the right
  endpoint, busy and error states are announced, and a protected-successor
  conflict shows an error without a local change. Keyboard access is verified.
- Regression: v4 default retrieval for warm rows is unchanged; no M004,
  embedding or provider call is used; export round-trip leaves rows warm and
  rebuilds counts.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`cargo test -p eggui-store --locked memory_lifecycle -- --nocapture`;
`cargo test -p eggui-server --locked memory_status -- --nocapture`;
`cargo test -p eggui-server --locked memory_search -- --nocapture`;
`npm --prefix web run check`; `npm --prefix web run test`;
`npm --prefix web run build`. Browser gate: open `#/settings` → Memory with
the local fixture store, capture the health subsection, filter to cold, run
warm and restore (including the protected-successor error), verify keyboard
focus and the accessibility tree, and record the screenshots in the closure
record. No provider call is made.

## 11. Documentation

Update `architecture/memory.md` with cold eligibility, protection rules,
owner cold/warm and restore, the conflict rule, bounded injection, entity-blocked
consolidation, health counts, audit runs and export behavior; update the Memory
settings description and tool labels; update `plans/subsystems/memory-roadmap.md`
and `plans/registry.md`. The closure record includes the browser evidence and
the exact commands and results.

## 12. Acceptance criteria

- A stale unprotected row can be moved to cold by a bounded maintenance pass or
  the owner; protected rows never move automatically; a citation or owner action
  warms a cold row; no lifecycle path deletes a row.
- Cold rows are searchable with a cold label; ordinary context excludes them;
  a strong exact title or entity match may add at most one cold row and 1 KiB
  in a labelled `[cold]` segment without displacing warm items or the map.
- Superseded restore is reversible under the documented conflict rule; a
  protected active successor is refused with no change; no delete is used.
- Entity-blocked consolidation preserves the 0.85 threshold, protected skips,
  caps, 60-second bound, ADD-only supersession and audit rows.
- The status API has an additive `health` object with exact counts and the
  last maintenance run; the Memory settings page shows the health counts,
  cold filter and cold/warm/restore controls with browser visual and keyboard
  evidence.
- Awareness includes cold counts within 1.5 KiB / 1 KiB; block caps stay at
  12 KiB / 8 KiB; `MEMORY_RETRIEVAL_VERSION` stays 4; no M004 or dense path.
- All focused, broad and browser checks pass and are recorded; migration
  number, export impact and known risks are recorded.

## 13. Stop conditions

Stop for: an automatic deletion or pruning path; a cold transformation that
rewrites protected rows; a restore that leaves conflicting active rows or
rewrites a protected successor; a cold row in ordinary context beyond the
1 KiB exact-match exception; a block or map over 12 KiB / 8 KiB; a consolidation
that changes the 0.85 threshold, exceeds its caps or deletes a row; a health
field exposing memory content or another scope; a retrieval-version or M004
change; a browser gate claimed without a capture; or tests claimed without being
run.

## 14. Closure and handoff

Closure requires `plans/closure/memory/014-status.md` with the actual migration
number, requirements-to-evidence matrix, exact store/server/web test commands
and results, browser screenshots and accessibility evidence, cold/warm and
restore conflict evidence, export round-trip, known limits (entity-blocked
consolidation does not compare rows without an entity block; cold is local) and
the handoff to M015. Update `plans/subsystems/memory-roadmap.md` and
`plans/registry.md`. M015 then evaluates awareness, lifecycle and scale.
