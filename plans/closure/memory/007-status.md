# Memory M007 — closure record

Status: **closed.** The measured result is that the M004 gate is **not met**.

Implementation work is in the working tree; **no commit was made** during this
line of work. Schema stayed at 16; this milestone adds no migration and no
runtime behaviour. Measured at `MEMORY_RETRIEVAL_VERSION = 4`.

## Implementation scope

`crates/eggui-server/src/memory_eval.rs` was rebuilt around a deterministic
builder that separates seed data, generated distractors, probe definition and
expected ids. Everything is generated from `EVAL_SEED = 0x4D3030374556414C`
(SplitMix64); no provider, network or wall-clock input is used.

- The 33 M002 scenarios are retained verbatim as the regression slice, and the
  M005 14-probe ranking fixture still passes unchanged.
- 222 distractor memories per focus scope, generated from a vocabulary disjoint
  from probe targets: same-kind different-topic items, near-miss entities,
  superseded chains, irrelevant pinned items and sensitive items.
- Two-part paraphrase design, exactly as the plan requires: a gate slice of 22
  realistic probes whose constraints are asserted at construction, and a
  separate 12-probe adversarial slice with zero shared content tokens of five or
  more characters that is reported but excluded from the gate.
- Metric block shaped like the published long-term-memory benchmarks, with
  per-ability reporting.
- 13 focused tests named in the plan, plus the two retained corpus tests.

## Corpus shape

| Slice | Probes | Answerable |
|---|---|---|
| Regression (M002, verbatim) | 33 | 25 |
| Information extraction (IE) | 20 | 20 |
| Multi-session (MR) | 15 | 15 |
| Knowledge update (KU) | 15 | 15 |
| Temporal (TR) | 12 | 12 |
| Abstention (ABS) | 15 | — |
| Ranking stress | 15 | 15 |
| Paraphrase (gate) | 22 | 22 |
| Adversarial (diagnostic) | 12 | 12 |
| **Total** | **159** | **136** |

Stored population: 341 global + 265 project = 606 items; both scopes exceed the
200-item requirement, asserted by `distractor_population_reaches_two_hundred_items`.

## Metric block

Two separate processes, `cargo test -p eggui-server --locked memory_eval --
--nocapture`. Every field is byte-identical across runs except the two measured
latency fields, which cannot be; `metrics_block_is_stable_across_runs` asserts
byte-identity with the latency line normalised.

```text
scenarios=159 answerable=136 paraphrase=22 adversarial=12 stored_items=606
recall@5=0.903 recall@10=0.904 mrr@10=0.824
paraphrase_recall@5=0.955 paraphrase_recall@10=0.955 paraphrase_miss_rate=0.045
adversarial_recall@5=0.000
ie=1.000 mr=1.000 ku=1.000 tr=1.000 abs=1.000
scope_leaks=0 stale_current_hits=0 max_block_bytes=4042
retrieval_p50_us=2718 retrieval_p95_us=3429
```

Per-ability:

| Slice | recall@5 | recall@10 |
|---|---|---|
| regression | 1.000 | 1.000 |
| information extraction | 1.000 | 1.000 |
| multi-session | 1.000 | 1.000 |
| knowledge update | 1.000 | 1.000 |
| temporal | 1.000 | 1.000 |
| ranking stress | 0.989 | 1.000 |
| paraphrase (gate) | 0.955 | 0.955 |
| adversarial (diagnostic) | 0.000 | 0.000 |
| abstention (retrieval contract; strict diagnostic 0.000) | 1.000 | — |

`recall@5 = 0.903` is dragged down entirely by the 12 adversarial probes, which
are zero by construction. Excluding that diagnostic slice, the remaining 124
answerable probes score ~0.992 (arithmetic from the per-slice figures, not a
printed number).

## The M004 gate

Adopted wording for `plans/subsystems/memory-roadmap.md`:

> M004 is authorized only if Memory M007's paraphrase slice, measured at
> `MEMORY_RETRIEVAL_VERSION = 4`, reports `paraphrase_recall@5 < 0.80` or
> `paraphrase_miss_rate >= 0.15`, and the shortfall is not attributable to
> scope, budget or abstention failures. The adversarial slice is context, not
> evidence.

Measured: `paraphrase_recall@5 = 0.955`, `paraphrase_miss_rate = 0.045`.
**The gate is not met.** On this corpus lexical retrieval is adequate, and
Memory M004 (semantic retrieval) is **not authorized**.

The gate is falsifiable in both directions, which was the point of the
milestone. Two checks:

- The slice excludes any query that copies the target's title tokens and permits
  at most two shared content tokens, each also present in at least five
  distractors. All 22 probes share exactly two tokens (`probes=22 two_shared=22
  one_shared=0`), so the slice tests the two-token combination and not the
  single-token case.
- The relevance-free diagnostic re-ranks the same candidates without the
  relevance term: paraphrase `recall@5` falls from 0.955 to 0.273, and a
  different item wins first place in 11 of 11 equal-signal probes. The corpus is
  therefore discriminating rather than vacuous.

## Findings handed back to Memory M005

The corpus exposed four defects. One was a regression and was fixed; three are
recorded as limits.

1. **Fixed — the superseded penalty was absolute.** M005 kept `-80` after
   renormalising the score to roughly `0..16`, which sorted every ended item
   below every active one. All 12 temporal probes missed, including two-item
   chains. Setting the weight to `0.0` (the SQL already gates history to
   temporal queries) moved `tr` from 0.000 to 1.000, `recall@5` from 0.815 to
   0.903 and `mrr@10` from 0.780 to 0.824. See `005-status.md`.
2. **Recorded — relevance max-normalisation is outlier-sensitive.** One
   candidate matching a rare term sets `max(-bm25)` and compresses every other
   candidate's relevance. It is why a fully relevant target could fall below the
   pinned floor in the shared population. Not retuned here: no user-visible harm
   was measured large enough to justify changing the formula without its own
   measurement.
3. **Recorded — pinned/profile items are unconditional candidates.** Seven
   always-on items occupy the top of every mixed result list, including all 15
   abstention probes. This is the intended M002 "always include" guarantee, but
   it means strict abstention is unsatisfiable by construction.
4. **Recorded — BM25 down-weights stem-only matches.** The single paraphrase
   miss (`para-delivery-timetable`, rank 17 of 31 candidates) is reached only
   through the `deplo*` prefix, whose IDF is lower than a literal `deploy` token
   in a distractor. This matches the plan's own `deploy`/`deployments` example.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| Deterministic corpus | `corpus_builds_identically_twice`; two-process byte identity |
| Paraphrase constraints machine-checked | `paraphrase_probes_respect_title_token_and_distractor_constraints` |
| Adversarial slice zero-overlap | `adversarial_probes_share_no_long_tokens_with_targets` |
| Every expected target exists | `every_expected_target_exists_in_the_seeded_store` |
| 200-item distractor population | `distractor_population_reaches_two_hundred_items` |
| Equal-signal probe is discriminating | `equal_signal_probe_requires_relevance` |
| Multi-session needs both targets | `multi_session_probes_retrieve_both_targets` |
| Knowledge updates prefer the current fact | `knowledge_update_probe_prefers_current_over_superseded` |
| Temporal history only when asked | `temporal_probe_returns_history_with_validity_only_when_asked` (12/12) |
| Abstention returns no retrieved item | `abstention_probes_return_nothing` |
| Budget stress injects all six | `budget_stress_probe_injects_all_six_relevant_items` (6/6, 4,042 bytes) |
| Zero scope leaks | `scope_isolation_probes_report_zero_leaks`; `scope_leaks=0` |
| Metric block stable | `metrics_block_is_stable_across_runs` |

## Commands executed

```text
cargo fmt --all -- --check                                      -> clean
cargo clippy --workspace --all-targets --locked -- -D warnings  -> clean
cargo test -p eggui-server --locked memory_eval -- --nocapture  -> 16 passed, 10.07s
cargo test --workspace --all-targets --locked -- --test-threads=1 -> 382 passed
```

## Browser evidence

Not required by this milestone and not captured. The closure states this
explicitly rather than implying coverage.

## Known limits / risks

- **No pre-M005 baseline exists for the new slices.** The corpus postdates
  M005, so the only historical comparison is the old 33-scenario corpus, which
  reported `1.000` because it was keyword-aligned. Its numbers are not
  comparable and remain quoted only as history.
- **The adversarial slice is zero by construction.** It documents the lexical
  ceiling and must never drive the gate.
- **Strict abstention is unsatisfiable by construction.** Seven always-on
  pinned/profile items are returned for every query. The reported `abs` is the
  retrieval contract — no retrieved item when nothing applies, measured at
  `1.000` — and the diagnostics print `abs_strict=0.000` and
  `abs_retrieved_only=1.000` alongside it. The strict form must not be read as
  passing; the definition is stated in the block. Memory M008 later did the same
  measurement with the same result.
- **The paraphrase slice uses exactly two shared tokens per probe.** A
  single-shared-token slice was not built; it would be closer to the adversarial
  case and was excluded deliberately.
- **Latency is measured on a loaded host.** `retrieval_p95_us=3429` is wall
  clock and varies with host load; the corpus runtime target of ~30 s is met at
  ~10 s of test time.
- **No live provider was exercised**, so live extraction quality and cost remain
  unmeasured.
