# Memory M015 — closure record

Status: **closed** (initial evidence recorded 2026-12-17; corrected post-M016 evidence recorded 2026-12-18 by [Memory M017](017-status.md)).

Plan: [Memory M015](../../implementation/memory/015-long-horizon-evaluation-at-months-scale.md). Architecture: [Scoped memory](../../../architecture/memory.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: none. M015 extends the evaluation harness and report/closure documentation only.

## Gate decision

**M004 remains unauthorized.** The measured v4 paraphrase numbers stay inside the gate at Months scale:

| Metric | Measured | n | Gate condition | Outcome |
|---|---:|---:|---|---|
| `paraphrase_recall@5` | 0.909 | 22 | `< 0.80` | not met |
| `paraphrase_miss_rate` | 0.045 | 22 | `>= 0.15` | not met |

The gate decision is `M004 remains unauthorized`, `enabled = false`, and the default retrieval version remains 4. A gate pass would still require a new ADR and plan; this record does not authorize M004, a dense channel or a default flip.

The opt-in v4/v5 comparison is also not favorable to a default flip:

| Variant | `paraphrase_recall@5` | n | `paraphrase_miss_rate` | n | Decision |
|---|---:|---:|---:|---:|---|
| v4 default | 0.909 | 22 | 0.045 | 22 | M004 remains unauthorized |
| v5 opt-in | 0.000 | 22 | 1.000 | 22 | `default_flip = not_authorized` |

The retained opt-in v4/v5 comparison records v4 `paraphrase_recall@5 = 0.909` and `paraphrase_miss_rate = 0.045` (n=22) against v5 `0.000` and `1.000` (n=22), with `default_flip = not_authorized`. An earlier closure diagnostic's exact v5 FTS row counts, retrieval version and ten-result top lists were not retained as a test or artifact and are not claimed here. No v5 default change is made.

## Corpus and host

The Months corpus is deterministic, provider-free and seeded; no live model, provider, owner dataset or network call is used. It has 2,011 scenarios (1,987 answerable), 69,252 stored items, 7,000 distractors per focus scope, 180 simulated days, 25 repetitions of the generated ability slices, and eight extra project scopes holding 6,500 older facts each. The global store holds 9,309 items and the project store holds 59,943.

| Count | Value |
|---|---:|
| Scenarios | 2,011 |
| Answerable scenarios | 1,987 |
| Stored items | 69,252 |
| Global items | 9,309 |
| Project items | 59,943 |
| Distractors per focus scope | 7,000 |
| Simulated days | 180 |

Host: `os=macos arch=aarch64 cpu=Apple M4 Pro cpu_count=14 memory_bytes=25769803776`. Build profile: `test-debug`. Seed: `5561998553747177804`. The opt-in Months report was written to `/tmp/eggui-m017-report.json`; the standalone latency report was written to `/tmp/eggui-m017-latency.json`. Report paths are caller-supplied, absolute and outside `~/.minimax`.

## Months metrics

| Metric | Value | n |
|---|---:|---:|
| `recall@5` | 0.9830565 | 1,987 |
| `recall@10` | 0.9856568 | 1,987 |
| `mrr@10` | 0.9129508 | 1,987 |
| `paraphrase_recall@5` | 0.9090909 | 22 |
| `paraphrase_recall@10` | 0.9545455 | 22 |
| `paraphrase_miss_rate` | 0.0454545 | 22 |
| Information extraction `recall@5` | 1.000 | 500 |
| Multi-session `recall@5` | 0.9906667 | 375 |
| Knowledge-update `recall@5` | 1.000 | 375 |
| Temporal `recall@5` | 0.960 | 300 |
| Abstention accuracy | 1.000 | 15 |
| Adversarial `recall@5` | 0.000 | 12 |
| Bot `recall@5` | 1.000 | 4 |
| Scope leaks | 0 | 2,011 |
| Stale-current hits | 0 | 2,011 |
| Retrieval p50 | 24,795 us | 2,011 |
| Retrieval p95 | 49,006 us | 2,011 |
| Retrieval p99 | 59,570 us | 2,011 |

Consolidation after the fixture build scanned 0 rows and superseded 0 rows. The adversarial slice is a lexical-gap diagnostic, not a gate input.

## Awareness, agent and lifecycle slices

Awareness slice: hidden-only denominators over 6 hidden targets (`injected_n = 6`, `hidden_n = 6`); coverage `1.000` (6/6), map-then-search `awareness_then_search_recall@5 = 1.000` (6/6), no-map ablation `0.000` (0/6), hidden-answer rate `1.000` (6/6), with 6 successful searches. The map-only simulator sees only the composed context and awareness map; the no-map ablation is a structural lower bound over hidden targets and not independent evidence.

Agent slice: goal `agent_goal_recall@5 = 1.000` (3/3), summary `agent_summary_recall@5 = 1.000` (1/1), unified newest-100 baseline across facts, episodes and summary nodes (top-5 context cutoff) `newest_100_baseline_recall@5 = 0.667` (2/3), root bot summary visible `true` (1/1), and descendant text leaks `0` (2).

Lifecycle slice: cold search `1.000` (1/1), warm-on-citation `1.000` (1/1), restore success `1.000` (1/1), protected-not-cold `1.000` (4/4), duplicate supersession `1.000` (1/1), and ordinary-context cold rows `0` (1).

## Compaction/wake replay

The replay uses Agents 004's durable per-span summary nodes and reports the code baseline `8fd8325`. It ran 60 compactions, 500 wakes and retained 60 span nodes; spans are immutable and the rolling summary stays within 4 KiB (maximum 2,632 bytes).

| Checkpoint | Compactions | Wakes | Summary version | Summary bytes | Fact survived | Unextracted absent | Context ok |
|---|---:|---:|---:|---:|---|---|---|
| 30 days | 10 | 100 | 10 | 2,632 | true | true | true |
| 90 days | 30 | 300 | 30 | 2,632 | true | true | true |
| 180 days | 60 | 500 | 60 | 2,632 | true | true | true |

## Latency matrix

The final full latency run measured 1,000, 10,000, 50,000 and 100,000 items with 8 queries, 5 warm-ups and 40 samples per operation. All 40 samples per operation completed with `failed_n = 0`. The matrix ran on the schema-53 post-M016 tree with seed `5561998553747177804`, host `os=macos arch=aarch64 cpu=Apple M4 Pro cpu_count=14 memory_bytes=25769803776` and build profile `test-debug`; the final report is `/tmp/eggui-m017-report.json`.

| Items | Operation | p50 (ms) | p95 (ms) | p99 (ms) | n |
|---:|---|---:|---:|---:|---:|
| 1,000 | Fact v4 | 10.433 | 13.635 | 22.012 | 40 |
| 1,000 | Fact v5 opt-in | 17.361 | 22.354 | 24.362 | 40 |
| 1,000 | Awareness snapshot | 3.208 | 3.376 | 3.387 | 40 |
| 1,000 | Unified search | 4.326 | 9.131 | 9.302 | 40 |
| 1,000 | Agent context | 18.114 | 23.009 | 31.747 | 40 |
| 10,000 | Fact v4 | 15.902 | 43.655 | 46.034 | 40 |
| 10,000 | Fact v5 opt-in | 76.100 | 104.536 | 107.150 | 40 |
| 10,000 | Awareness snapshot | 3.097 | 3.203 | 3.309 | 40 |
| 10,000 | Unified search | 4.921 | 56.764 | 57.742 | 40 |
| 10,000 | Agent context | 24.926 | 34.179 | 36.780 | 40 |
| 50,000 | Fact v4 | 35.961 | 183.452 | 186.140 | 40 |
| 50,000 | Fact v5 opt-in | 368.122 | 573.016 | 620.437 | 40 |
| 50,000 | Awareness snapshot | 3.181 | 3.815 | 6.606 | 40 |
| 50,000 | Unified search | 11.097 | 302.100 | 307.058 | 40 |
| 50,000 | Agent context | 47.151 | 70.231 | 96.261 | 40 |
| 100,000 | Fact v4 | 64.985 | 374.704 | 378.661 | 40 |
| 100,000 | Fact v5 opt-in | 820.619 | 1,431.444 | 1,941.241 | 40 |
| 100,000 | Awareness snapshot | 3.933 | 4.875 | 6.362 | 40 |
| 100,000 | Unified search | 29.038 | 765.233 | 1,396.901 | 40 |
| 100,000 | Agent context | 92.219 | 178.729 | 229.954 | 40 |

The 50k reference targets were measured; the awareness snapshot met its target and the two retrieval/search targets missed:

| Operation | p95 (ms) | Target (ms) | Outcome |
|---|---:|---:|---|
| Fact v4 | 183.452 | 75 | missed |
| Awareness snapshot | 3.815 | 15 | met |
| Unified search | 302.100 | 100 | missed |

Awareness is complete and reconciled at 1k and 10k, and stale by design at 50k and 100k (`awareness_stale = true`, `awareness_items_n = 50,000 / 100,000`) because the bounded M011 reconciliation cap is 10,000 rows. The 50k awareness snapshot p95 3.815 ms meets the 15 ms reference target; the 50k fact v4 (183.452 ms vs 75 ms) and unified search (302.100 ms vs 100 ms) misses still block any default retrieval flip; they are recorded, not hidden. The matrix was measured in a `test-debug` build on the recorded host.

## Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| Standard remains deterministic and unchanged; provider-free; every metric carries `n`. | `cargo test -p eggui-server --locked memory_eval -- --nocapture`: 33 passed, 0 failed, 5 ignored, 88.64s on the final schema-53 tree. Standard reported 163 scenarios / 612 items, `paraphrase_recall@5 = 0.955` (n=22), `paraphrase_miss_rate = 0.045` (n=22). | Large remains the opt-in 317-scenario / 4,436-item corpus; no fresh Large run was made in this final pass. |
| Months reaches at least 2,000 scenarios and 60,000 items with a fixed seed and 180 simulated days. | `EGGUI_MEMORY_EVAL_MONTHS=1 ... memory_eval_months -- --ignored --nocapture`: 1 passed, 818.55s; report counts 2,011 scenarios and 69,252 items. | Deterministic fixture evidence, not live owner history. |
| Awareness coverage/search read the real M011 map and the simulator never reads target text. | Focused test `m015_awareness_evidence_reports_coverage_recall_and_no_map_ablation`; final Months hidden-only evidence: injected 6 / hidden 6, coverage 6/6, then-search 6/6, no-map 0/6. | The no-map result is a structural lower bound over hidden targets, not an independent reader. |
| Agent slice recalls goals and summaries over newest-100 and leaks no descendant text. | `m015_agent_evidence_recalls_goal_summary_and_isolates_descendants`; final Months goal 3/3, summary 1/1, unified newest-100 baseline 2/3, root summary visible, leaks 0/2. | The baseline is unified newest-100 across facts, episodes and summaries with a top-5 cutoff; no descendant text may appear. |
| Lifecycle slice covers cold, warm, restore, protection and duplicates. | `m015_lifecycle_evidence_covers_cold_warm_restore_protection_and_duplicates`; all Months lifecycle metrics 1.0 (or 4/4), ordinary cold rows 0. | Cold state is local; ordinary context excludes cold rows. |
| Replay keeps durable facts across 30/90/180 days with 4 KiB summaries and immutable spans. | `m015_replay_small_schedule_keeps_durable_fact_and_immutable_spans`; Months 60 compactions, 500 wakes, 60 spans, max 2,632 bytes, all checkpoints true. | Baseline `8fd8325`; unextracted facts are absent, not counted as survived. |
| Latency records p50/p95/p99 at 1k/10k/50k/100k with host, seed and sample count. | `EGGUI_MEMORY_EVAL_LATENCY=1 EGGUI_MEMORY_EVAL_LATENCY_FULL=1 ... memory_eval_latency -- --ignored --nocapture`: 1 passed, 116.59s; 40 samples per operation, 0 failures. | 50k awareness snapshot p95 3.815 ms met the 15 ms target; 50k fact v4 and unified search missed; awareness stale at 50k/100k; test-debug build. |
| Report contains baseline, schema, version, landed plans, counts, metrics with `n`, latency, replay, host and known limits. | Report merge test `m015_latency_report_merge_preserves_evaluation_fields_and_targets`; merged report `/tmp/eggui-m017-report.json`. | The final Months run wrote the report; the final latency run merged its matrix and refreshed the known limits. |
| Written M004 decision with exact numbers and `n`; M004 never enabled; v5 default remains off. | Gate dossier test `m015_gate_dossier_records_exact_decision_and_never_enables_m004`; Months gate `M004 remains unauthorized`; `default_flip = not_authorized`. | A gate pass would still need a new ADR and plan; no default change was made. |

## Executed validation

| Command | Observed result |
|---|---|
| `cargo test -p eggui-server --locked m015_ -- --nocapture` | Passed on the final schema-53 tree: 10 passed, 0 failed, 1 ignored (8.23s); hidden-only awareness `injected_n=6, hidden_n=6`, coverage 6/6, no-map 0/6. |
| `cargo test -p eggui-server --locked memory_eval -- --nocapture` | Passed on the final schema-53 tree: 33 passed, 0 failed, 5 ignored (88.64s). |
| `EGGUI_MEMORY_EVAL_MONTHS=1 EGGUI_MEMORY_EVAL_REPORT=/tmp/eggui-m017-report.json cargo test -p eggui-server --locked memory_eval_months -- --ignored --nocapture` | Passed: 1 passed, 0 failed (818.55s) on the M016-corrected schema-53 tree. The final latency run merged its matrix into the same report and refreshed the known limits. |
| `EGGUI_MEMORY_EVAL_LATENCY=1 EGGUI_MEMORY_EVAL_LATENCY_FULL=1 EGGUI_MEMORY_EVAL_LATENCY_REPORT=/tmp/eggui-m017-latency.json EGGUI_MEMORY_EVAL_REPORT=/tmp/eggui-m017-report.json cargo test -p eggui-server --locked memory_eval_latency -- --ignored --nocapture` | Passed: 1 passed, 0 failed (116.59s) on the M016-corrected schema-53 tree; 1k–100k size evidence, 40 samples per operation, 0 failures. |
| `cargo fmt --all -- --check` | Passed: clean. |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed: clean. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 7 test binaries, 1,256 passed, 0 failed, 7 ignored. |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` | Passed: 102 test files, 1,054 tests. |
| `npm exec --yes --package=node@22 -- npm --prefix web run build` | Passed: `✓ built in 5.87s` (existing >500 kB chunk warning). |
| `cd web && ./node_modules/.bin/playwright test e2e/memory-lifecycle.spec.ts e2e/memory.spec.ts e2e/agents-003-memory-proposals.spec.ts e2e/agents-004-durable-questions.spec.ts` | Passed: 10 tests (54.4s) on the final schema-53 tree after deleting the stale schema-52 test DB; the memory-only rerun passed 4 tests (35.0s). |

## Known limits and handoff

- The Months and latency evidence is deterministic fixture evidence; no live provider, model, owner dataset or network retrieval call is used.
- The retained v5 opt-in comparison measured `0.0` recall / `1.0` miss at n=22 against v4 `0.909` / `0.045`; an earlier closure diagnostic's exact FTS row counts and top-ten results were not retained. A default flip is not justified.
- The 50k awareness snapshot target is met (3.815 ms vs 15 ms), but the 50k fact v4 (183.452 ms vs 75 ms) and unified search (302.100 ms vs 100 ms) targets are missed in the test-debug build; awareness is stale above the 10,000-row reconciliation cap. The two misses block any default retrieval flip.
- M004 remains unauthorized. A future authorization requires a new ADR and plan; this record changes no default, no schema, no route, no UI and no export format.
- The opt-in owner-dataset LongMemEval local benchmark was not run because no owner dataset was supplied; the deterministic fixture evidence (Standard, Large, Months, slices, replay and latency) is complete.
- No commits were made in this work.
