# Memory M007 — Evaluation corpus and lexical-gap evidence

Status: **closed** — see `plans/closure/memory/007-status.md`. Measured: 159 scenarios, 606 stored items, `paraphrase_recall@5 = 0.955`, so the M004 gate is not met.
Primary class: measurement and decision evidence.
Refs: ADR-0008, `plans/subsystems/memory-roadmap.md`, `plans/implementation/memory/002-automatic-memory-and-project-policy.md`, `plans/implementation/memory/005-retrieval-ranking-and-budget.md`, `plans/implementation/memory/006-evidence-grounded-writes.md`, `plans/closure/memory/002-status.md`.

## 1. Repository baseline

This plan starts from the closed Memory M005 result, with Memory M006 potentially still open. At plan time the expected baseline is:

- `crates/eggui-server/src/memory_eval.rs` with a 33-scenario deterministic corpus;
- recorded M002 results of `recall@5 = 1.000`, `recall@10 = 1.000`, zero scope leaks and `8/8` abstention;
- `MEMORY_RETRIEVAL_VERSION = 2` or `3` depending on M006;
- a `memory_eval` test target invoked with `--nocapture`.

Record the exact commit and retrieval version when work begins. This plan adds **no migration** and no runtime behaviour outside the evaluation target.

## 2. Objective

Build an evaluation that can actually fail.

The current corpus asks `"deployment window Tuesday"` about a memory containing "Deployments happen on Tuesday", so lexical retrieval is guaranteed to succeed and recall is 1.000 by construction. That measures scoping, labelling and abstention well, and it measures retrieval quality not at all. Because `plans/subsystems/memory-roadmap.md` gates Memory M004 on "evaluation demonstrates a lexical recall gap", the current corpus makes the gate unfalsifiable: the evidence required to authorise semantic retrieval cannot be produced by the test that is supposed to produce it.

This milestone adds a corpus in two slices: realistic paraphrase probes that cannot be answered by copying the target's keywords but remain lexically reachable, and a separate zero-overlap adversarial slice that documents the lexical ceiling without being allowed to drive the gate. It expands the distractor population so ranking has to work, reports per-ability numbers shaped like the published long-term-memory benchmarks, and restates the M004 gate in numeric terms that M005's ranking and M006's evidence rules can be judged against.

## 3. Readiness and typed dependencies

- **Hard:** Memory M005 closed. A ranking change cannot be measured against a corpus that ignores ranking.
- **Interface:** `memory::prepare`, `Store::retrieve_memories_with_policy`, `MemorySnapshot`, the fixture helpers already present in `memory_eval.rs`, and M006's `evidence_role` if it has landed.
- **Soft:** Memory M006, which changes extraction precision fixtures but not retrieval scoring.
- **Operational:** the evaluation must run offline with no provider access.

## 4. Inspected current-state evidence

- The corpus lives in `crates/eggui-server/src/memory_eval.rs` and is driven by `Scenario { name, category, focus, seeds, query, expected }`.
- Every answerable query contains at least one distinctive content word from its seed. Examples: `"release notes style"`, `"postgresql decision portal"`, `"billing migration blocked finance"`, `"deployment window Tuesday"`, `"who owns the portal project Sam"`.
- The corpus has 25 answerable and 8 abstention scenarios, with small seed sets — typically one to three memories per scenario.
- `recall@5` and `recall@10` are computed over that answerable set, and the M002 closure record reports both as `1.000`.
- Abstention is measured as eight queries with no expected item.
- There is no paraphrase slice, no distractor population, no equal-signal ranking probe, no budget-stress probe and no per-ability breakdown.
- The module docstring already says the corpus measures "lexical retrieval, scope isolation, temporal labeling, abstention and prompt-block size". Only the first two are actually stressed.

## 5. Invariants

- The evaluation is deterministic: a fixed seed produces identical fixtures, ordering and reported numbers on every machine and every run.
- It never calls a provider, reads the network or depends on wall-clock time; timestamps are derived from a fixed epoch.
- Existing 33 scenarios remain in the corpus as a regression slice. Their numbers must not silently disappear from the report.
- Reported numbers are measured, never asserted into the closure record from expectation.
- The corpus cannot be weakened to make a threshold pass; adding scenarios is always allowed, removing answerable ones requires a stated reason in the closure record.
- Scope isolation probes remain absolute: any leak fails the milestone regardless of recall.

## 6. Non-goals

- Live-provider quality, latency or cost measurement. That needs a live smoke and is recorded as a limit, not simulated.
- Embeddings or a semantic baseline implementation. M007 measures the lexical system; M004 would add the comparison.
- Changing retrieval weights. If the corpus exposes a ranking defect, that is a corrective pass against M005, not a quiet retune here.
- Consolidation, pruning or summary policy. That is Memory M008.
- Owner feedback capture.
- Browser work. This milestone is a Rust test target plus documentation.

## 7. Evaluation design

### 7.1 Corpus shape

Target at least **120 scenarios** across six slices, with at least **200 stored memories** in the focus scope for the ranking and distractor slices.

| Slice | Count | What it proves |
|---|---|---|
| Regression (existing 33) | 33 | Nothing regressed; scoping and labelling still hold |
| Information extraction (IE) | 20 | A specific fact is found among many unrelated ones |
| Multi-session reasoning (MR) | 15 | Two or more memories must both be returned |
| Knowledge update (KU) | 15 | Only the current fact is presented as current |
| Temporal reasoning (TR) | 12 | Historical items appear with validity only when asked |
| Abstention (ABS) | 15 | No memory is returned when none applies |
| Ranking stress | 15 | Relevance decides when importance and recency are equal |

The five ability names follow LongMemEval's decomposition, which is the closest published match to this product's shape ([LongMemEval](https://arxiv.org/html/2410.10813v1)). Per-ability reporting is the point: an overall number hides the fact that knowledge updates and multi-session reasoning are consistently the weakest abilities across published systems.

### 7.2 Paraphrase slice

The distinguishing requirement, and the reason this plan exists. It has two parts with different purposes, and only the first may drive the gate.

**Paraphrase slice — the gate population.** A `(query, target)` pair where:

- the query contains none of the target's title tokens;
- the query shares at most **two** content tokens of four or more characters with the target's content;
- every shared token also appears in at least five distractor memories, so no single token isolates the target and ranking has to do the work;
- at least one shared token is a stem or alias of a target word (`deploy` / `deployments`, `Postgres` / `PostgreSQL`) or a common content word the ranker must weigh against distractors;
- the query is phrased as a user would ask it, not as a bag of keywords.

Example shapes:

- Target "Deployments happen on Tuesday"; query "when do we deploy?" shares the stem `deploy`, which also appears in many distractor memories.
- Target "The billing team chose PostgreSQL for the portal because of JSON support"; query "what database did billing pick for the portal?" shares `billing` and `portal`, both common in distractors. The distinguishing `PostgreSQL` is absent, so the surround terms and the entity graph have to carry the match.

The builder asserts the constraints at construction time. The "at most two shared content tokens, each common in distractors" rule is what prevents the current corpus's failure mode, where every distinctive word is stuffed into the query — while still leaving the target genuinely retrievable, so the gate can pass as well as fail.

**Adversarial slice — diagnostic only.** At least 10 probes with zero shared content tokens of five or more characters, used to document the lexical ceiling. They are reported separately and are **explicitly excluded from the M004 gate**, because a lexical system failing them is guaranteed and a gate they could drive would be circular in the opposite direction from today's corpus.

At least 20 paraphrase probes and 10 adversarial probes are required.

### 7.3 Distractors

- Fill each focus scope to at least 200 items with generated distractors: same kind different topic, near-miss entities (`Postgres` vs `Postgres Pro`), superseded chains, pinned items that are irrelevant, and sensitive items that must still respect scope.
- Distractors use a fixed vocabulary set disjoint from probe targets, generated from a seeded list.
- The distractor population exists so that recall@5 is a ranking result rather than a "there were only three memories" result.

### 7.4 Ranking and budget probes

- **Equal-signal:** three items with identical importance, confidence, use count and age; exactly one is relevant. Assert it ranks first. This is the direct regression test for the M005 defect.
- **Budget stress:** maximal conversation and project summaries, 3 profile items, 4 pinned items and 6 relevant items. Assert all 6 relevant items are injected and the block stays within 8192 bytes.
- **Contradiction:** an active item and its superseded predecessor plus a current replacement. Assert the current fact is first and the superseded one appears only for a temporal query.

### 7.5 Metrics

Report one stable text block suitable for the closure record:

```text
scenarios=<n> answerable=<n> paraphrase=<n> adversarial=<n> stored_items=<n>
recall@5=<x> recall@10=<x> mrr@10=<x>
paraphrase_recall@5=<x> paraphrase_recall@10=<x> paraphrase_miss_rate=<x>
adversarial_recall@5=<x>
ie=<x> mr=<x> ku=<x> tr=<x> abs=<x>
scope_leaks=<n> stale_current_hits=<n> max_block_bytes=<n>
retrieval_p50_us=<n> retrieval_p95_us=<n>
```

`paraphrase_miss_rate` is the fraction of paraphrase-slice probes whose target is absent from the top 10. `adversarial_recall@5` is reported for context only and never feeds the gate.

## 8. Ordered work packages

### WP1 — Corpus scaffolding

- Replace the single `Scenario` struct with a builder that separates seed data, distractor generation, probe definition and expected ids.
- Seed all generation from a fixed constant; assert byte-identical output across two builds in a test.
- Keep the existing 33 scenarios verbatim as the regression slice.
- Add the paraphrase-constraint helper (no title tokens, at most two shared content tokens) and the zero-overlap helper used by the adversarial slice.

### WP2 — Ability slices

- Add IE, MR, KU, TR and ABS scenarios with the counts above.
- KU scenarios must pair an active item with a superseded predecessor and a distinct current fact.
- MR scenarios require two targets and assert both are retrieved.
- ABS scenarios must be genuinely unanswerable and must not accidentally share tokens with the distractor vocabulary.

### WP3 — Distractors and ranking probes

- Generate the 200-item focus population deterministically.
- Add the equal-signal, budget-stress and contradiction probes.
- Assert that the equal-signal probe fails against a hypothetical relevance-free ranking, so the test is known to be discriminating rather than vacuous.

### WP4 — Reporting and gate

- Emit the metric block above; keep `--nocapture` output as the evidence format.
- Update the module docstring to describe what is and is not measured.
- Rewrite the Memory M004 row in `plans/subsystems/memory-roadmap.md` so the gate reads: M007's **paraphrase slice** must show `paraphrase_recall@5 < 0.80` or `paraphrase_miss_rate >= 0.15` after M005 and M006, and the gap must not be attributable to scope, budget or abstention failures. The adversarial slice is context, not evidence.
- Record the pre-change and post-change numbers in the closure record so the delta is visible.

### WP5 — Verification and docs

- Run the focused evaluation, the full workspace gates and a clean rebuild.
- Update `architecture/memory.md` "Evaluation" with the new corpus and metrics.
- Update the M002 closure record with an additive note pointing at the superseding corpus, without rewriting the historical result.

## 9. Failure and determinism semantics

- A scenario whose target is missing from the seeded store is a corpus bug: fail the test rather than scoring zero silently.
- A probe that violates its slice's construction rule fails at construction: the paraphrase rule for the gate slice, the zero-overlap rule for the adversarial slice.
- A run that produces different numbers twice in a row is a determinism failure; timestamps must come from a fixed epoch and iteration order must be stable.
- An abstention probe that returns any item counts as a failure, not a partial score.
- A scope leak fails the milestone regardless of every other metric.
- The corpus has no concurrency: it builds an isolated temp store per run.

## 10. Migration and compatibility

- No migration, no schema change, no export change.
- The evaluation target is test-only code; it does not ship in the binary.
- Removing or renaming a scenario requires a stated reason in the closure record; adding is unrestricted.
- Existing M002 numbers remain quoted as historical; the closure record must note they were produced by a keyword-aligned corpus and are not comparable to the new ones.

## 11. Focused tests

- `corpus_builds_identically_twice`.
- `paraphrase_probes_respect_title_token_and_distractor_constraints`.
- `adversarial_probes_share_no_long_tokens_with_targets`.
- `every_expected_target_exists_in_the_seeded_store`.
- `distractor_population_reaches_two_hundred_items`.
- `equal_signal_probe_requires_relevance`.
- `multi_session_probes_retrieve_both_targets`.
- `knowledge_update_probe_prefers_current_over_superseded`.
- `temporal_probe_returns_history_with_validity_only_when_asked`.
- `abstention_probes_return_nothing`.
- `budget_stress_probe_injects_all_six_relevant_items`.
- `scope_isolation_probes_report_zero_leaks`.
- `metrics_block_is_stable_across_runs`.

## 12. Verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p eggui-server --locked memory_eval -- --nocapture
cargo test --workspace --all-targets --locked -- --test-threads=1
```

Browser and web gates are not required for this milestone; state that explicitly in the closure record rather than leaving it implied.

## 13. Documentation

- `architecture/memory.md`: replace the "33-scenario corpus" paragraph with the new counts, slices, metrics and the explicit statement that retrieval quality is measured on paraphrase probes while scoping is measured on the regression slice.
- `plans/subsystems/memory-roadmap.md`: rewrite the M004 gate as a numeric decision rule referencing M007.
- `plans/closure/memory/002-status.md`: additive note that the 33-scenario numbers are historical and superseded for retrieval-quality purposes, without editing the recorded values.
- `architecture/supported-features.md`: one line if it mentions evaluation coverage.

## 14. Acceptance

- At least 120 scenarios and at least 200 stored focus-scope items, all deterministic.
- The paraphrase gate slice contains at least 20 probes with a machine-checked constraint, and the adversarial slice at least 10 with zero long-token overlap.
- Per-ability numbers are reported separately.
- The metric block is reproducible byte-for-byte across two runs.
- The M004 gate is expressed as a numeric rule that this corpus can satisfy or violate.
- Existing 33 scenarios are retained and their numbers still reported.
- No scope leak, no determinism failure, no corpus bug.

## 15. Stop conditions

Stop and re-plan if:

- a paraphrase slice cannot be built without embedding or synonym resources that the repository does not have — do not fake it by loosening the overlap rule;
- the deterministic builder cannot produce a stable distractor set;
- the corpus runtime exceeds roughly 30 seconds without a clear reason;
- measuring the gate requires live provider calls;
- the numbers suggest the M005 ranking change is wrong rather than the corpus being weak — in that case open a corrective pass against M005 instead of tuning the corpus.

## 16. Closure evidence and handoff

Closure record at `plans/closure/memory/007-status.md` must include: implementation commit; corpus counts by slice; the full metric block before and after the M005/M006 changes; the per-ability table; the exact M004 gate wording adopted; runtime; determinism evidence; and known limits, including that no live provider was exercised.

On closure, Memory M004 can be decided on evidence. If the paraphrase gate is met, M004 requires a new ADR authorising an embedding or local-model path before any plan is written. If the gate is not met, record that lexical retrieval is adequate for the current corpus and do not authorise M004.

Memory M008 is independent of the gate and depends on M006.
