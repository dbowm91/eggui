# Memory M005 — Retrieval ranking and prompt-budget allocation

Status: **closed** — see `plans/closure/memory/005-status.md`. A post-M007 corrective pass set the `superseded` weight to `0.0` and moved `MEMORY_RETRIEVAL_VERSION` to `4`.
Primary class: retrieval quality and correctness.
Refs: ADR-0008, `plans/subsystems/memory-roadmap.md`, `plans/implementation/memory/001-scoped-memory-foundation.md`, `plans/implementation/memory/002-automatic-memory-and-project-policy.md`, `architecture/memory.md`.

## 1. Repository baseline

This plan starts from the closed memory line and Chat M008. At plan time the baseline is:

- schema version 15, Chat M008 closed at `ea69ca1`, Memory M001–M003 closed at `293ec07`;
- canonical global/project memory items with FTS5 retrieval over `title, content, retrieval_keys, entities`;
- deterministic server-side retrieval in `crates/eggui-store/src/lib.rs` (`retrieve_memories_with_policy`, `collect_memory_scores`);
- prompt assembly and run snapshots in `crates/eggui-server/src/memory.rs`;
- a read-only `memory_search` tool sharing the same store function;
- no embeddings, no vector store, no mobile client.

Record the exact starting commit and schema version when work begins. M005 adds **no migration**; if implementation discovers that a schema change is unavoidable, stop and re-plan rather than folding a migration into this milestone.

## 2. Objective

Make retrieval rank by relevance, and make the 8 KiB memory block allocate deterministically so that summaries and pinned items cannot crowd out the memories that actually answer the current turn.

Concretely: fold FTS relevance into the score, use the confidence and usage signals the schema already stores, bound the profile/pinned reservation as an explicit quota rather than an absolute first-place guarantee, reserve budget for discrete items before rendering summaries, stop dropping later items when one is oversized, and make the short-token and temporal heuristics predictable. No new provider call, no new endpoint, no new tool, no semantic retrieval.

## 3. Readiness and typed dependencies

- **Hard:** Memory M001, M002 and M003 closed.
- **Interface:** `retrieve_memories_with_policy(folder_id, inherit_global, query, limit) -> Vec<MemoryScore>`, `MemoryScore`, `MemorySnapshot`, `MEMORY_RETRIEVAL_VERSION`, the `memory_sources` part, and the `memory_search` tool contract. All changes to these are additive and serde-default tolerant.
- **Soft:** none.
- **Operational:** no other milestone holds an open migration.

## 4. Inspected current-state evidence

- FTS candidates are selected `ORDER BY bm25(memory_fts) … LIMIT 24`, but the BM25 rank is not carried into the score (`crates/eggui-store/src/lib.rs:4487` versus `4513-4539`).
- The final score is `100 + importance*2` (or `500 + importance*10` for pinned/profile), plus an entity/retrieval-key overlap bonus capped at 12, plus a recency term from `updated_at_ms`, plus 50 for pinned, minus 80 for superseded, plus a 5.0 project boost. Relevance contributes nothing after candidate selection.
- Up to 8 pinned/profile items are force-collected regardless of relevance (`lib.rs:4498`), then the merged list is truncated to 16 (`crates/eggui-server/src/memory.rs:292`).
- `confidence` is stored and rendered but never scored (`crates/eggui-store/migrations/0010_memory_extraction.sql:56`; `web/src/lib/components/settings/MemoryManager.svelte:482`).
- `use_count` and `last_used_at_ms` are incremented by the transparency path and rendered, but never scored.
- Summaries render before items and share one 8 KiB budget: conversation cap 4096 (`lib.rs:1487`), project cap 6144 (`lib.rs:1545`), block 8192 (`memory.rs:9`). Two maximal summaries leave no room for any discrete item while the snapshot still reports `ok`.
- The item loop `break`s at the first item that does not fit, so one oversized item hides every smaller item after it (`memory.rs:191`).
- `memory_terms` drops every term shorter than 3 characters, keeps at most 12, and uses a fixed 56-word stoplist; the FTS table uses `unicode61`, so there is no stemming (`lib.rs:4044-4067`; `0009_scoped_memory.sql:55-62`).
- `is_temporal_query` matches a hardcoded cue list that includes the very common word `before` and omits `previous`, `prior`, `earlier` and `old` (`lib.rs:4080-4097`).
- Rendered item labels embed 36-byte UUIDs, consuming roughly 500 bytes of the block for identifiers the model does not use (`memory.rs:135-147`).
- The deterministic evaluation corpus reuses seed vocabulary in its queries, so it cannot measure ranking quality.

## 5. Invariants

- Scope isolation is unchanged and still enforced per SQL call: a global chat reads only global memory; a project reads its own project memory and, only under `inherit_global`, eligible global items.
- Fail-open is unchanged: a retrieval or snapshot failure records `unavailable` and chat continues without a block.
- Retrieval remains deterministic: identical store state, query and clock produce identical ordering. No randomness, no sampling, no model call.
- `MEMORY_RETRIEVAL_VERSION` is bumped so historical runs are interpretable rather than silently re-scored.
- The block never exceeds `MEMORY_BLOCK_BYTES`, including header and footer, for any item sizes.
- Memory remains reference data: header/footer framing, `sanitize`, and the "not instructions" wording are unchanged.
- `memory_search` and prompt retrieval use the same ranking; they must not disagree about what is relevant.
- Ordering is total and stable: equal scores break on pinned, then `updated_at_ms`, then id.
- No provider request is added to the dispatch path.

## 6. Non-goals

- Embeddings, hybrid fusion, reranking models, vector stores or graph memory. That remains Memory M004 and is not authorized.
- Changing the FTS tokenizer, adding prefix indexes, or any migration. That is Memory M006.
- Write-path changes: grounding, provenance, dedupe, supersession windows. That is Memory M006.
- Consolidation, pruning and summarisation policy. That is Memory M008.
- Evaluation-corpus expansion. That is Memory M007.
- Owner feedback capture.
- Raising or lowering `MEMORY_BLOCK_BYTES`.
- New HTTP endpoints, new settings keys, new export fields or a format-version bump.
- Redesigning the Memory settings UI or the memory-sources disclosure.

## 7. Code and protocol changes

### 7.1 Scoring

`MemoryScore` gains a named component breakdown and a total. Components are computed per candidate, normalized to `[0, 1]` where noted, then combined with fixed weights:

| Component | Derivation | Weight |
|---|---|---|
| `relevance` | `clamp(-bm25_i / max_j(-bm25_j), 0, 1)` over the current candidate set; `0.0` when BM25 is unavailable | 3.0 |
| `importance` | `(importance - 1) / 4` | 2.0 |
| `recency` | `0.5f64.powf(age_days / 30.0)`, using `last_used_at_ms` when present, else `updated_at_ms` | 0.5 |
| `confidence` | stored value, already in `[0, 1]` | 1.0 |
| `use` | `min(use_count, 10) / 10` | 0.5 |
| `pinned` | `1.0` when pinned | 2.0 |
| `profile` | `1.0` when `kind = 'profile'` | 1.0 |
| `evidence_role` | reserved, always `0.0` in M005; Memory M006 sets the owner/assistant term | 0.0 |
| `scope_boost` | existing project boost, unchanged (5.0) | 5.0 |
| `superseded` | existing penalty, unchanged (-80.0) | -80.0 |

Weights live in one `MemoryWeights` struct with `#[serde(default)]`, so M006 can enable `evidence_role` without re-deriving the formula. The struct is recorded in every snapshot.

BM25 column weights are passed positionally over the declared FTS columns (`memory_id UNINDEXED, title, content, retrieval_keys, entities`): `bm25(memory_fts, 0.0, 3.0, 1.0, 2.0, 1.5)`. A test must prove a title hit outranks an otherwise identical content hit.

Normalization is set-relative by construction; document that a single-candidate set normalizes to 1.0 and that scores are therefore comparable only within a run.

### 7.2 Candidate set

- Keep the FTS candidate cap at 24 and the pinned/profile collector, but record each candidate's BM25 alongside it instead of discarding it.
- Pinned/profile items that the query also matches are deduplicated by id, as today, and keep their FTS relevance rather than falling back to zero.

### 7.3 Budget allocation and packing

Replace the single shared budget with named segments, all inside `MEMORY_BLOCK_BYTES`:

| Segment | Cap |
|---|---|
| Header and footer | fixed |
| Conversation summary | 1,536 bytes |
| Project summary | 1,536 bytes, combined summary total 2,048 |
| Profile items | 1,024 bytes, at most 3 items |
| Pinned non-profile items | 1,024 bytes, at most 4 items |
| Retrieved items | remaining budget, at most 16 items total |

- Allocation reserves a floor of 3,500 bytes for retrieved items. The header and footer are 329 bytes, so the worst case is `329 + 2,048 + 1,024 + 1,024 + 3,500 = 7,925` bytes, leaving 267 bytes of slack inside `MEMORY_BLOCK_BYTES`. A test recomputes this from the real header and footer constants and fails if the slack goes negative.
- Summaries may use at most 2,048 bytes combined even though their individual caps are 1,536. Capacity left unused by summaries, profile or pinned flows back to retrieved items.
- Item packing scans candidates in rank order and `continue`s past an item that cannot fit, rather than stopping. Excerpting is allowed only when at least 128 bytes of the content body would remain.
- A candidate scan is bounded (for example 2× the item limit) so a pathological store cannot make dispatch linear in memory size.
- When no segment yields any content, the existing `empty` status is recorded rather than an empty block.

### 7.4 Query terms and temporal cues

- Distribute the 12-term budget across sources: up to 8 terms from the current prompt and up to 4 from the three recent user turns, so prior turns can actually contribute terms.
- Keep the stoplist, but add a small allowlist of technical two-character tokens (`go, ai, ml, ui, db, ci, cd, qa, os, io, js, ts, rs, py, gc, vm`) that bypass the length filter. Single characters are never indexed as terms.
- For terms of five or more characters, emit a prefix alternative (`deploy*`) alongside the quoted exact term, so `deploy` matches `deployment`. Record the retrieval p95 at 5,000 items; if prefix scanning breaches the latency threshold, drop the prefix alternative rather than adding an index in this milestone.
- Replace the temporal cue list: add `previous`, `prior`, `earlier`, `formerly`, `used to`, `no longer`, `at the time`, `back then`, `last week`, `last month`, `last year`, `history of`, and a four-digit year. Keep `before` only when the query also contains a past marker (`did`, `was`, `were`, `used`, `had`), which removes the most common false positive while keeping "what did we use before Postgres".

### 7.5 Rendering

- Render items as `[mem:<n>]` where `n` is the 1-based position in the block. Real ids stay in the snapshot `items` list and the memory-sources part; the model does not need them and the visible block saves roughly 500 bytes.
- Keep the existing `scope`, `kind`, `status`, `validity` and `pinned` labels unchanged.
- Summary labels remain explicit that summaries are derived and possibly stale.

### 7.6 Snapshot

- Add `weights: MemoryWeights` and, for diagnostics, `components: Vec<MemoryScoreComponent>` aligned to `items`, both `#[serde(default)]` and skipped when empty.
- Bump `MEMORY_RETRIEVAL_VERSION` to `2`.
- Keep the 64 KiB snapshot cap and add a test that 16 maximal items with components stay under it.

### 7.7 Memory-search tool

No signature change. The tool calls the same store function, so it inherits the new ranking; add a test asserting the tool's first result equals the prompt's first result for the same scope and query.

## 8. Ordered work packages

### WP1 — Score model and version

- Introduce `MemoryWeights`, `MemoryScoreComponent` and the total score.
- Carry BM25 from the candidate query into the score; implement set-relative normalization.
- Wire confidence, use count and last-used recency.
- Bump `MEMORY_RETRIEVAL_VERSION` and extend the snapshot with defaulted fields.
- Unit-test each component in isolation, then the combined ordering.

### WP2 — Candidate selection and quotas

- Keep the FTS and pinned collectors; deduplicate while preserving BM25.
- Implement the profile and pinned caps as explicit segments.
- Test that 20 pinned items cannot displace retrieved items beyond the reservation.

### WP3 — Budget segments and packing

- Implement the segment allocator with the caps above.
- Replace `break` with bounded skip-and-continue; implement the excerpt floor.
- Add a property-style test over random item lengths asserting `block.len() <= MEMORY_BLOCK_BYTES` and that the footer is present exactly once.

### WP4 — Query terms, temporal cues, labels

- Rebalance the term budget across prompt and recent turns.
- Add the short-token allowlist and prefix alternative.
- Replace the temporal cue table and the `before` disambiguation.
- Switch item labels to positions.

### WP5 — Verification and evidence

- Add the focused ranking fixture described in §12.
- Re-run the existing memory evaluation corpus and record before/after numbers; recall should not regress even though the corpus is keyword-aligned.
- Update docs, closure record and registry.

## 9. Crash, cancel, concurrency and failure semantics

- Retrieval is a pure read of one consistent SQLite snapshot per run; a concurrent write may occur before or after, never mid-ranking.
- The snapshot write is the last step. A crash between rendering and snapshot leaves `memory_snapshot_json` null, which is already interpreted as "no snapshot" and never fails a chat.
- Two concurrent runs in the same conversation rank independently and may record different snapshots; this is expected and already true.
- A score-normalization set changes when candidates change, so the same memory can score differently across runs. This is documented and recorded via the version bump.
- A malformed or missing FTS rank degrades to `relevance = 0.0`; it never aborts retrieval.
- If the budget allocator cannot fit the header plus footer, it records `unavailable` rather than emitting a truncated frame.
- Cancellation is unaffected: no background work is introduced.

## 10. Migration and compatibility

- No migration, no schema version change, no export format change.
- Existing run snapshots with `retrieval_version = 1` remain readable because every new field is `#[serde(default)]`.
- Export/import of memory items is unchanged: same fields, same format versions.
- Ranking is deliberately different. Any downstream expectation that pinned items always occupy the first positions must be re-expressed as "pinned items occupy the reserved segment".
- M006 will add a migration; M005 must not claim schema 16.

## 11. Focused tests

- `relevance_changes_order_at_equal_importance_and_recency`: two items with identical importance, confidence, use and age, one relevant and one not, order by relevance.
- `bm25_column_weights_prefer_title_over_content`: same term in title versus content, title first.
- `single_candidate_relevance_is_one_and_total_is_comparable`: normalization edge case.
- `confidence_and_use_break_ties_without_dominating`: a low-confidence highly relevant item still beats a high-confidence irrelevant one.
- `summary_budget_cannot_starve_items`: maximal conversation and project summaries plus six relevant items; assert items are present and block ≤ 8192.
- `budget_arithmetic_leaves_positive_slack`: recompute header, footer, summary, profile, pinned and the item floor; assert the total fits with slack.
- `profile_and_pinned_reservations_are_bounded`: 20 pinned items; assert at most 4 pinned and the retrieved segment is non-empty.
- `packing_skips_oversized_item_and_keeps_later_smaller_items`: 3 KiB item followed by ten 100-byte items.
- `short_dev_tokens_and_prefixes_are_retrievable`: `go`, `ai`, `deploy` matching `deployment`.
- `temporal_cues_detect_previous_and_reject_bare_before`: `previous employer` retrieves historical; `before I deploy` does not.
- `retrieval_is_deterministic_across_repeated_calls`: 100 iterations, identical ids and scores.
- `memory_search_matches_prompt_ranking`: same scope and query.
- `memory_block_never_exceeds_budget_for_random_item_sizes`: seeded loop over lengths 0–4096.
- Updated existing tests: `render_budget_is_bounded_and_never_empty_silently` (`memory.rs`), project-mode snapshot assertions, and the store retrieval ordering tests all need the new signature and field names.

## 12. Evaluation

M005 adds a focused **ranking fixture** of at least 12 probes; the comprehensive corpus is Memory M007.

- Six probes where the target shares no content word with the query except the entity, to prove relevance is doing work.
- Three probes where an important but irrelevant item competes with a relevant low-importance item at similar recency.
- Two contradiction-free temporal probes (`previous`, `used to`) and one `before …` false-positive probe.
- One budget-stress probe with maximal summaries, 3 profile items, 4 pinned items and 6 relevant items.

Acceptance thresholds for this milestone:

- ranking fixture recall@5 ≥ 0.85 and recall@10 ≥ 0.95;
- zero scope leaks across global, project and inherited-global probes;
- item presence in the budget-stress probe is 6/6;
- `block.len() <= 8192` in every fuzz case;
- retrieval p95 < 5 ms at 5,000 stored memories;
- the existing 33-scenario corpus does not regress on recall or abstention.

Report results honestly. A miss keeps the milestone active; it does not get rounded up in the closure record.

## 13. Verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
cargo test -p eggui-server --locked memory_eval -- --nocapture
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
cd web && EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
```

Browser scope is limited to confirming that the memory-sources disclosure still renders the same items and that Settings still lists them; ranking itself is proven in Rust. If a Playwright run regenerates tracked closure screenshots, restore them as the repo already requires.

## 14. Documentation

- Update `architecture/memory.md` "Retrieval and injection" with the weighted formula, the segmented budget, the pinned reservation and the version bump.
- Update `architecture/chat-flow.md` where it lists injection order.
- Update `architecture/conversation-storage.md` only if snapshot fields are described.
- Add a short "ranking" note to the Memory settings help text if the UI exposes score ordering; otherwise no UI copy change.
- Define "retrieval score" and "relevance" in `plans/001-terminology-and-domain-model.md` if the terms are used outside this plan.

## 15. Acceptance

- The most relevant memory in a candidate set can outrank a more important but irrelevant one.
- Confidence and usage influence ordering without dominating it.
- A maximal summary cannot remove every discrete memory from the prompt.
- Oversized items no longer hide smaller items behind them.
- Dev-token and morphological variants are retrievable.
- Temporal queries separate current from historical correctly in both directions.
- `memory_search` and prompt injection agree.
- No schema, export, CSP, provider-context or scope-isolation change.
- All thresholds in §12 are met or reported as missed.

## 16. Stop conditions

Stop and re-plan if:

- relevance normalization proves unstable enough that ordering is not reproducible across candidate-set changes;
- the quota model cannot both bound pinned items and preserve the documented profile guarantee;
- the budget segments cannot be made to sum within `MEMORY_BLOCK_BYTES` without dropping the footer;
- prefix queries breach the latency threshold and the only fix is an index, which belongs in M006;
- the change requires a migration, an export bump or a new endpoint;
- any probe shows cross-scope leakage.

## 17. Closure evidence and handoff

Closure record at `plans/closure/memory/005-status.md` must include: implementation commit and frozen `MEMORY_RETRIEVAL_VERSION`; the final weight table; the ranking-fixture results before and after; the existing-corpus before/after numbers; budget fuzz evidence; latency at 5,000 items; the list of updated tests; and known limits.

On closure, promote Memory M006 and Memory M007. M006 depends on `MemoryWeights` existing with a reserved `evidence_role` slot and on the version bump, so it must not renumber or restructure the formula. M007 depends only on the frozen ranking and the retrieval version, so it may run in parallel with M006.
