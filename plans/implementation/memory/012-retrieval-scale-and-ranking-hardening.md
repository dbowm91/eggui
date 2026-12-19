# Memory M012 — Retrieval scale and ranking hardening

Status: **closed with v5 opt-in only**, 2026-12-17. The v4 default path is unchanged; the v5 candidate
ships behind a default-off setting. Default flip or any `MEMORY_RETRIEVAL_VERSION`
change requires Memory M015 evidence and a new ADR. Closure record:
[012-status](../../closure/memory/012-status.md).

Repository baseline: commit `8fd8325` ("docs(plans): integrate local client contract"),
branch `feat/auto-20261217-5706c8ba`, schema 46, `MEMORY_RETRIEVAL_VERSION = 4`.
Migration 0048 is provisional if M011 takes 0047; take the next free number at
implementation.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md).
Applicable ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md),
[ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md),
[ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md).
Process: [planning process](../../003-planning-process.md) §2.

Primary class: retrieval quality and scale.

## 1. Objective

Make lexical candidate generation behave predictably at 50k+ items and under
months of accumulated history without changing the default v4 path. The audit
found four scale defects in v4: the FTS candidate cap is applied before weighted
scoring and per scope; relevance is divided by the best candidate in the set;
recency measures exposure via `last_used_at_ms`; and the second-pass setting is
stored but no second pass runs. This plan adds the accounting and indexes, then
a deterministic v5 candidate path behind `memory_retrieval_v5` (default off):

- scope-partitioned FTS candidate generation with an adaptive but hard cap;
- a fixed monotonic relevance transform, independent of the candidate set;
- citation-based recency from `last_cited_at_ms`, not injection exposure;
- bounded entity/term channels and one deterministic second pass that honours
  the existing `memory_second_pass_enabled` setting only when v5 is on;
- a recorded retrieval variant in the snapshot and an unchanged v4 default.

This plan does not authorize Memory M004, does not add embeddings or a dense
channel, and does not change the default version.

## 2. Readiness and dependencies

HARD: none open. Memory M001–M003 and M005–M010 are closed. M004 remains
unauthorized and is explicitly excluded.

INTERFACE: `retrieve_memories_with_policy` and its `_parts` entry point,
`collect_memory_candidates`, `score_memory_candidates`, `MemoryScore`,
`MemoryScoreComponent`, `MemorySnapshot.retrieval_version` and the memory FTS
triggers in `crates/eggui-store/src/lib.rs`; the citation and injection
accounting path at `lib.rs:13712-13725`; the existence of the unused
`memory_second_pass_enabled` setting in `crates/eggui-store/src/agent_memory.rs:406-411`;
the evaluation harness in `memory_eval`; the additive client contract in ADR-0029.

SOFT: Memory M011 benefits from v5 but is independent; its awareness map must
render with both v4 and v5. Memory M013 unifies search over episodes and summary
nodes and may reuse the scope-token helper, but this plan does not depend on it.
Memory M015 measures the v5 candidate against v4 and writes the gate dossier.

OPERATIONAL: none. No dataset, provider, embedding model or network access is
required. The v5 setting stays internal in `app_settings`; no owner UI toggle
ships in this plan.

## 3. Inspected current-state evidence

- `MEMORY_RETRIEVAL_VERSION = 4` at `crates/eggui-store/src/lib.rs:94`.
  `MEMORY_FTS_CANDIDATES = 24` and `MEMORY_PINNED_CANDIDATES = 8` at
  `lib.rs:14908-14909`.
- `collect_memory_candidates` runs one FTS query filtered by `m.scope` and
  `m.folder_id`, orders by `bm25(memory_fts, MEMORY_BM25_COLUMNS)` and limits
  to 24 before scoring (`lib.rs:14915-14960`). The pinned/profile query is
  separately limited to 8. The cap applies independently to each scope's query,
  but the overall scored pool is at most 32.
- `score_memory_candidates` normalises relevance as `(-bm25) / max_relevance`
  over the candidate set (`lib.rs:14982-15000`); recency uses
  `last_used_at_ms.unwrap_or(updated_at_ms)` (`lib.rs:15003`); weights are
  initialised at `lib.rs:1926-1941`.
- Prompt terms are capped at 8 and recent-turn terms at 4
  (`lib.rs:14002-14003,14051`); the FTS query OR-joins exact, prefix, `-y`
  root and `-ment` alternatives (`lib.rs:14066`). Entities are indexed in
  FTS and `memory_entities` but never expand a query (MEM-05 in the audit).
- The citation/use accounting is at `lib.rs:13712-13725`: `last_used_at_ms`
  is set for every injected item, while `use_count` increments for cited items
  and falls back to every injected item when no citation was parsed. There is no
  citation timestamp or injection counter.
- `memory_second_pass_enabled` exists, defaults to true and is read/written at
  `crates/eggui-store/src/agent_memory.rs:406-411`, but no second pass runs
  (closure `plans/closure/autonomy/005-status.md`).
- The M010 large corpus measures `paraphrase_recall@5 = 0.864` and
  `paraphrase_miss_rate = 0.091` at 4,436 items; the M004 gate requires
  `< 0.80` or `>= 0.15` and remains unmet. These historical numbers are
  quoted from M010 and were not re-measured here.
- `memory_episodes` and `memory_summary_nodes` have no FTS table; this plan
  indexes facts only and leaves unified objects to M013.

## 4. Invariants and non-goals

Invariants:

- With `memory_retrieval_v5` off (the default), v4 selection, weights, score
  components and `MEMORY_RETRIEVAL_VERSION = 4` are unchanged. A fixed-store
  golden test proves the default output is identical before and after this plan.
- Scope isolation is unchanged. v5 searches each effective scope with its own
  scope partition and never merges candidates across unauthorized scopes.
- Candidate generation is bounded for every query: the FTS cap is adaptive only
  inside a fixed range, each channel has a hard cap and the pre-score union is at
  most 128 items. Work does not grow with corpus size beyond the index lookup.
- Relevance is monotonic and independent of the candidate set: the transform is
  `x / (x + K)` with `x = max(0, -bm25)` and fixed `K = 12.0`; one very
  strong match cannot change another item's relevance. All final ordering is
  deterministic with `(updated_at_ms DESC, id ASC)` tie-breaks.
- v5 recency uses `last_cited_at_ms.unwrap_or(updated_at_ms)`. Injection or
  exposure never makes an item recent; only a parsed citation does.
- The second pass is one deterministic entity/term pass with no model call. It
  runs only when v5 is on and the existing `memory_second_pass_enabled` is
  true; it honours its setting and does not enable or default it.
- Citation accounting remains honest: `use_count` keeps its current v4 meaning,
  and the new `citation_count` and `injection_count` are separate counters.
  The fallback that increments every injected item when no citation is parsed
  is not reported as a citation in the new columns.
- Retrieved memory remains reference data, not instructions; fail-open behavior
  is unchanged and any v5 query, index or scoring error returns no memory rather
  than failing the chat.
- v5 is opt-in, internal, deterministic, local-only and model-free. It adds no
  embedding, vector store, provider call or remote service. M004 remains
  unauthorized.

Non-goals:

- Flipping the default, bumping `MEMORY_RETRIEVAL_VERSION` to 5, or replacing
  v4. Both require M015 evidence and a new ADR.
- Dense, hybrid, graph or cross-encoder retrieval; any model query rewrite.
- Search over episodes or summary nodes; unified tool types and context changes
  (M013 owns those).
- Cold tiering, consolidation changes, awareness map changes or UI changes.
- Auto-tuning `K`, channel caps or weights from data. All constants are fixed
  and reviewed.

## 5. Expected changes

### 5.1 Accounting and indexes (migration 0048)

Add to `memories` three local-usage columns with defaults:
`injection_count INTEGER NOT NULL DEFAULT 0 CHECK(injection_count >= 0)`,
`citation_count INTEGER NOT NULL DEFAULT 0 CHECK(citation_count >= 0)` and
`last_cited_at_ms INTEGER`. Add `memory_retrieval_v5` to `app_settings`
with value `0`. Export format 10 is unchanged and does not export these local
usage fields; import resets them.

Add a scope-partitioned FTS5 table `memory_fts_v5` for facts, with the memory
id, a deterministic single-token scope key (`global` or the project folder's
normalized key), title, content, retrieval keys and entities, kept in sync by
insert/update/delete triggers. A backfill populates it in the migration. The
existing `memory_fts` table and its triggers stay untouched so v4 does not
change. Add an index supporting the recent/important channel
(`memories(scope, folder_id, status, updated_at_ms DESC, id)`) and an entity
lookup index for the second pass (`memory_entities(entity, memory_id)` if it
does not already exist).

### 5.2 Accounting writes

In the injection path, increment `injection_count` for every item placed in
the context and keep the existing `last_used_at_ms` and `use_count` behavior
unchanged for v4. In the citation path, when a final text actually cites an
item, increment `citation_count` by one per item per response and set
`last_cited_at_ms` to the run's current time in the same transaction. Do not
increment `citation_count` from the no-citation fallback. Update the existing
the existing UI (if it reads `use_count`) is left unchanged; no
owner UI is added here.

### 5.3 v5 candidate generation

Add `retrieve_memories_with_policy_v5` and a dispatcher in
`retrieve_memories_with_policy` that reads `memory_retrieval_v5`; when false
the existing v4 code runs unchanged, and when true the v5 path runs. The v5
candidate union:

1. **Scope-partitioned FTS.** Query each effective scope with the scope token
   required in the FTS match. The cap is adaptive from `limit` and term count,
   clamped to 24–64; order by `bm25` with deterministic tie-break.
2. **Exact title/entity.** Match normalized whole terms in titles and in
   `memory_entities.display` through an indexed lookup; cap 16.
3. **Pinned/profile.** Keep the existing pinned/profile selection with cap 8.
4. **Recent/important.** Select active rows in scope ordered by importance,
   `updated_at_ms` and id; cap 16. This channel may include non-matching items;
   v5 scoring decides whether they rank.
5. **Second pass.** Only when v5 is on and `memory_second_pass_enabled` is
   true: take entities from the top five first-pass items, find other active
   items in the same effective scope that share an entity, deduplicate and cap
   24. This is the only second pass, it is deterministic and it makes no model
   call.

Deduplicate by memory id across channels before scoring. The union is at most
128 items, bounded independently of corpus size.

### 5.4 v5 scoring and snapshot

Score every v5 candidate with components in [0, 1]: fixed monotonic relevance
`x / (x + 12.0)` where `x = max(0.0, -bm25)` (0.0 for non-FTS candidates);
importance, confidence, pinned, profile and scope boost with the existing v4
weights; recency `0.5.powf(age_days / 30.0)` from
`last_cited_at_ms.unwrap_or(updated_at_ms)`; superseded weight 0.0. Keep the
existing weight table as the v5 starting point and do not change v4 weights.
Sort by total score descending, `updated_at_ms` descending, id ascending.
Record `retrieval_version: 5` in the snapshot only while the opt-in setting is
on; the default snapshot remains 4. The snapshot carries no v5 debug internals
in product payloads; test-only inspection may report channel counts.

### 5.5 Setting and compatibility

`memory_retrieval_v5` is a store setting with a getter and setter, default
false, read per retrieval, with no UI control in this plan. Changing it has no
effect on stored rows or on v4 results. A later default flip is a separate
decision after M015 and a new ADR; this plan must leave `MEMORY_RETRIEVAL_VERSION`
at 4.

## 6. Ordered work packages

- **WP1 — Schema, setting and accounting.** Add migration 0048, the columns,
  indexes, `memory_fts_v5` table and triggers, the backfill and the setting
  accessors; update injection and citation accounting; prove exact counters and
  v4-unchanged golden behavior.
- **WP2 — Scope-partitioned FTS and exact channels.** Build the scope token,
  the scoped FTS query with the adaptive cap, and the exact title/entity
  channel. Test scope isolation and the cap bounds.
- **WP3 — v5 scoring and recency.** Implement the fixed monotonic transform,
  citation recency, deterministic ordering and the recorded snapshot version;
  add the outlier and candidate-independence tests.
- **WP4 — Recent/important and second pass.** Add the recent channel and the
  bounded entity second pass under `memory_second_pass_enabled`; prove no model
  call and bounded work.
- **WP5 — Dispatcher and regression.** Wire the setting dispatcher, keep v4
  default, add the v4 equivalence suite and the v5 selection tests; add the
  channel counts to the evaluation output only if a test needs them.
- **WP6 — Documentation and closure.** Update `architecture/memory.md`,
  `plans/subsystems/memory-roadmap.md` and `plans/registry.md`; write the
  closure record with commands, counts, known limits and the M015 handoff.

## 7. Crash, cancel, error and concurrency semantics

- v5 index refresh triggers run in the same transaction as the memory write; a
  crashed write rolls both back. A rebuild is idempotent and runs in a
  transaction; a failed rebuild leaves the old index intact and the next attempt
  repeats it.
- A failed v5 query, missing index or setting read error logs and falls back to
  the v4 path or omits memory; it never fails a chat. The fallback result is
  recorded as v4, not v5.
- Retrieval reads a consistent snapshot of candidate rows; concurrent inserts
  may appear on the next call, not as duplicates in one result. A memory that
  changes scope or status between candidate collection and scoring is skipped or
  re-checked against the effective scope before it can enter the result.
- Accounting increments are atomic per run transaction; a retried or cancelled
  run does not double-count a citation. A citation parsed after a cancel is not
  applied.
- The setting is read at the start of retrieval and used for the whole call, so
  a concurrent toggle cannot mix v4 and v5 within one result. No cached score
  from another setting is reused.

## 8. Migration and compatibility

Migration 0048 adds derived or local-usage data only; no memory content is
rewritten. Existing rows get zero counters and a null citation timestamp; v5
treats null as `updated_at_ms`. Export remains format 10 and omits the new
local-usage columns and the derived FTS table; import resets them and rebuilds
the index. A build without migration 0048 continues on v4 and never reads the
v5 setting. `MemorySnapshot.retrieval_version` is 4 by default and only 5 for
an opt-in run; existing client types accept an integer. No HTTP route changes.

## 9. Focused tests

- Migration and trigger tests: the v5 FTS table equals the source rows after
  insert, edit, supersede, quarantine and delete; scope tokens never cross
  scopes; a folder cascade removes all rows; a rebuild is idempotent.
- v4 equivalence: with the setting false, fixed-store results, scores and
  `MEMORY_RETRIEVAL_VERSION = 4` are unchanged; the fingerprint of the v4
  candidate query is unchanged; the setting defaults false.
- Monotonic relevance: adding a much stronger outlier leaves every other item's
  relevance unchanged; non-FTS candidates have relevance 0; scores stay in
  [0, 1] and ties break by updated time and id.
- Recency: a cited old item becomes recent and an injected but never-cited item
  does not; the no-citation fallback increments `use_count` but not
  `citation_count` or `last_cited_at_ms`.
- Candidate bounds: the adaptive FTS cap stays within 24–64; the union stays at
  or below 128; a query matching all 50,000 fixture rows still returns at most
  the cap and completes within the test's deterministic work bound.
- Second pass: it runs only with v5 on and the existing setting true; one
  entity-bridged item outside the FTS top set can be recalled; the pass is
  idempotent and makes no provider call.
- Scope and status: project memory never returns global-only items unless the
  policy inherits; global chats never see project items; quarantined and
  superseded items follow the existing v4 rules.
- No dense channel: the test build asserts no embedding table is read and
  `memory_hybrid_enabled` is untouched by this plan.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`cargo test -p eggui-store --locked memory_retrieval -- --nocapture`;
`cargo test -p eggui-store --locked memory_fts -- --nocapture`;
`cargo test -p eggui-server --locked memory_eval -- --nocapture`;
`npm --prefix web run check`; `npm --prefix web run test`;
`npm --prefix web run build`. No browser gate is required; this plan changes
no web UI.

## 11. Documentation

Update `architecture/memory.md` with the v4 default, the opt-in v5 setting,
channel caps, monotonic relevance, citation recency, accounting columns and the
fact that M004 remains unauthorized. Update the memory roadmap and registry and
the closure record. The closure record states the measured corpus size, the
number of candidates per channel and that the default version is still 4.

## 12. Acceptance criteria

- Migration 0048 is additive, idempotent and leaves every v4 query result and
  score unchanged; `MEMORY_RETRIEVAL_VERSION` remains 4 on the default path.
- With `memory_retrieval_v5` off, no v5 code path runs; with it on, retrieval
  uses scope-partitioned FTS, exact, pinned, recent and optional second-pass
  channels, bounded at 128 candidates.
- Relevance uses the fixed `x/(x+12)` transform; no candidate-set maximum
  affects another item's score; recency uses citation timestamp and fallback
  updated time, never injection exposure.
- Citation and injection counters are accurate; the no-citation fallback does
  not count as a citation; export omits the counters and derived index.
- All scope, fail-open, status and no-dense invariants hold; no model or network
  call is made.
- Focused and broad checks pass and are recorded in the closure record.

## 13. Stop conditions

Stop for: a change to the v4 default output, weights or `MEMORY_RETRIEVAL_VERSION`
without M015 and a new ADR; a v5 result crossing scope; a candidate union above
128 or an unbounded query; a relevance formula that depends on the candidate
set; citation accounting that counts injection or the fallback as a citation;
a model, embedding or network call; an export that includes derived or local
usage columns; or tests claimed as passing without being run.

## 14. Closure and handoff

Closure requires `plans/closure/memory/012-status.md` with the actual migration
number, the v4 equivalence result, v5 channel results, candidate counts, test
commands and results, measured latency notes (no gate), known limits and the
handoff to M015. Update `plans/subsystems/memory-roadmap.md` and
`plans/registry.md`. M015 owns any default flip decision: this plan ends with
`MEMORY_RETRIEVAL_VERSION = 4` and M004 still unauthorized.
