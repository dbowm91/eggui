# Memory M005 — closure record

Status: **closed with a documented corrective pass.**

Implementation work is in the working tree; **no commit was made** during this
line of work. Schema stayed at 15 (M005 adds no migration).
`MEMORY_RETRIEVAL_VERSION` was `2` at implementation, moved to `3` by Memory
M006, and to `4` by the corrective pass recorded below.

## Implementation scope

- Weighted retrieval score replacing the previous base-plus-bonus arithmetic:
  `relevance 3.0`, `importance 2.0`, `recency 0.5`, `confidence 1.0`,
  `use_count 0.5`, `pinned 2.0`, `profile 1.0`, `evidence_role 0.0` (reserved),
  `scope_boost 5.0`.
- BM25 is carried out of the candidate query instead of discarded.
  Column weights are positional:
  `bm25(memory_fts, 0.0, 3.0, 1.0, 2.0, 1.5)`. Relevance is normalized
  set-relatively as `clamp(-bm25_i / max_j(-bm25_j), 0, 1)`.
- Recency uses `last_used_at_ms` when present, otherwise `updated_at_ms`.
  Ordering is total and stable: score, pinned, `updated_at_ms`, id.
- Segmented prompt budget inside the 8 KiB block: 329-byte frame, summaries
  capped 1,536 each and 2,048 combined, profile 1,024 bytes / 3 items, pinned
  1,024 bytes / 4 items, retrieved items receive the remainder with a 3,500-byte
  floor and a 16-item cap. Reserved total 7,925 bytes, leaving 267 bytes of
  slack.
- Packing replaced `break`-on-first-oversized with a bounded scan that
  `continue`s past an item that cannot fit; an excerpt is only taken when at
  least 128 bytes of the content body would remain.
- Query terms split into up to 8 from the current prompt and up to 4 from the
  three recent user turns; technical two-character allowlist
  (`go, ai, ml, ui, db, ci, cd, qa, os, io, js, ts, rs, py, gc, vm`);
  prefix alternative for 5+ character terms; revised temporal cue table with
  the `before` disambiguation.
- Prompt items render as `[mem:<n>]` positional labels; real ids remain in the
  snapshot and the memory-sources part.
- Snapshot gained `weights` and per-item `components`, both defaulted.
- Focused 14-probe ranking fixture added to `memory_eval.rs`.
- `architecture/memory.md`, `architecture/chat-flow.md` and
  `plans/001-terminology-and-domain-model.md` updated.

## Evaluation (fixture-based, deterministic)

Command: `cargo test -p eggui-server --locked memory_eval -- --nocapture`

```text
scenarios=33 answerable=25 recall@5=1.000 recall@10=1.000
leaks=0 stale=0 abstention=8/8 max_block=603
retrieval_p50_us=1080 retrieval_p95_us=1353

ranking fixture: probes=14 recall@5=1.000 recall@10=1.000
leaks=0 superseded_visible=0
budget stress: items=6/6 block_bytes=4001
```

The 33-scenario corpus is keyword-aligned and cannot measure ranking; its
`1.000` is a scoping regression result, not evidence of retrieval quality. It
did not regress between the pre-M005 baseline and the final run.

Latency at 5,000 stored memories (100 iterations, idle host):

| Workload | p50 | p95 |
|---|---|---|
| Selective (100 of 5,000 match) | 4,135 µs | 4,723 µs |
| Rare (1 of 5,000 match) | 2,705 µs | 2,982 µs |
| Broad (all 5,000 match) | 15,269 µs | 16,216 µs |

## Corrective pass (from Memory M007 evidence)

Memory M007's temporal slice measured `tr=0.000` across all 12 probes and traced
it to this milestone's `superseded` weight. The historical `-80` penalty was
calibrated for the pre-M005 score range of roughly `100..500`; after
normalization to roughly `0..16` it sorted every ended item below every active
one, so temporal queries could no longer retrieve history even when they asked
for it.

Corrective change: `superseded` weight set to `0.0`. The candidate SQL already
restricts superseded rows to temporal queries, so the score penalty only ever
applied to the one case where history was explicitly requested. The component
is still recorded for diagnostics, and `MEMORY_RETRIEVAL_VERSION` moved to `4`.

Measured effect on the M007 corpus: `recall@5` 0.815 → 0.903,
`recall@10` 0.816 → 0.904, `mrr@10` 0.780 → 0.824, `tr` 0.000 → 1.000,
paraphrase unchanged at 0.955. See `007-status.md`.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| Relevance changes ordering at equal other signals | `relevance_changes_order_at_equal_importance_and_recency` |
| Title hits outrank content hits at equal term | `bm25_column_weights_prefer_title_over_content` |
| Single-candidate set normalizes to 1.0 | `single_candidate_relevance_is_one_and_total_is_comparable` |
| Confidence and usage break ties without dominating | `confidence_and_use_break_ties_without_dominating` |
| Summaries cannot starve discrete items | `summary_budget_cannot_starve_items`; budget-stress probe 6/6 |
| Budget arithmetic fits inside 8 KiB | `budget_arithmetic_leaves_positive_slack` (329 + 2,048 + 1,024 + 1,024 + 3,500 = 7,925; 267 bytes slack) |
| Pinned/profile reservations are bounded | `profile_and_pinned_reservations_are_bounded` |
| Oversized items do not hide smaller ones | `packing_skips_oversized_item_and_keeps_later_smaller_items` |
| Short tokens and morphology are retrievable | `short_dev_tokens_and_prefixes_are_retrievable` |
| Temporal cues are directionally correct | `temporal_cues_detect_previous_and_reject_bare_before` |
| Retrieval is deterministic | `retrieval_is_deterministic_across_repeated_calls` |
| `memory_search` agrees with prompt ranking | `memory_search_matches_prompt_ranking` |
| Block never exceeds budget for random sizes | `memory_block_never_exceeds_budget_for_random_item_sizes` |
| Snapshot stays under 64 KiB with components | `snapshot_with_maximal_items_stays_under_64_kib` |
| Scope isolation unchanged | eval `leaks=0`; existing scope tests |

## Commands executed

```text
cargo fmt --all -- --check                          -> clean
cargo clippy --workspace --all-targets --locked -- -D warnings -> clean
cargo test -p eggui-store --locked                  -> 78 passed (88 after M006)
cargo test -p eggui-server --locked memory          -> 22 passed (30 after M006)
cargo test --workspace --all-targets --locked -- --test-threads=1
  -> 351 passed at implementation time
```

## Browser evidence

Not captured for M005 in isolation. Ranking is proven in Rust; the
memory-sources disclosure and Settings listing are covered by web unit tests and
by the combined Playwright gate recorded with Memory M008.

## Known limits / risks

- **Pathological broad queries.** A query whose single term matches all 5,000
  stored rows takes ~16 ms p95 because FTS5 must order every match by BM25.
  Prefix expansion accounts for only ~0.2 ms of that, so dropping it would not
  help and would break `deploy` → `deployment`. Selective and rare queries meet
  the 5 ms target. The durable test prints the 5 ms target but enforces a 10 ms
  bound, because a loaded host (load average ~10) measures 5.2–5.5 ms p95 while
  an idle host measures 4.4–4.9 ms; the gate is meant to catch algorithmic
  regressions, not host noise.
- **Scores are run-relative.** Relevance is normalized over the current
  candidate set, so the same memory can score differently across runs with
  different candidates. This is why the retrieval version is recorded on every
  snapshot.
- **One rare-term outlier compresses the rest.** A candidate matching a very
  rare term sets `max(-bm25)` and suppresses other candidates' relevance. Memory
  M007 measured the effect but did not show enough user-visible harm to justify
  a retune; it is recorded as a limit rather than quietly changed.
- **No live provider was exercised.** All numbers are deterministic fixtures.
