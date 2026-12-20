# Memory M017 — closure record

> **Reconciliation note (2026-12-20).** Two memory milestone series used the same numbers. Both closure records are kept below: the Space/bot-memory line first, then the parallel memory-audit line. The audit line's migrations were merged after Space migration 0071 and renumbered: `0047`→`0072`, `0048`→`0073`, `0049`→`0074`, `0050`→`0075`, `0051`→`0076`, `0052`→`0077`, `0053`→`0078`; the merged schema is 78. Schema and migration numbers inside each historical record refer to the tree it was written on unless marked merged.

## Space line — Long-horizon bot memory evaluation

Status: **closed with exceptions.**

Implementation commit: `5bc3de8` (`feat(memory): add long-running bot memory and bounded harness self-improvement`).

Plan: [Memory M017](../../implementation/memory/017-long-horizon-bot-memory-evaluation.md).

### What changed

- A fixed-seed, fake-clock Standard scenario simulates 90 days, 1,000 bot wakes and 200 owner turns in a temporary SQLite store.
- The runner drives the production wake lifecycle, bot context composition/retrieval, consolidation, dream and retention paths. Provider-dependent extraction quality is marked unmeasured.
- The report emits per-slice metrics and run metadata. The 365-day/10,000-wake Long profile is an ignored test.

### Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. Deterministic 90-day, 1,000-wake run uses production composition/retrieval | `long_horizon_scenario_generation_is_fixed` asserts identical scenarios, 90 days, 1,000 wakes and 200 owner turns (`crates/eggui-server/src/memory_eval/long_horizon.rs:2160-2195`). `long_horizon_standard` executes the runner (`:2197-2200`); the runner uses a temporary store (`:433-437`) and production `build_bot_context` (`:1685-1689`). |
| 2. Metrics are reported per slice with n, seed, commit, profile and retrieval version | `print_artifact` emits a metadata header, per-slice n/metrics table and JSON (`memory_eval/long_horizon.rs:2072-2111`); `run_harness` checks profile and retrieval version (`:2153-2157`). The artifact is printed to stderr, not written to a file. |
| 3. Leakage is zero; ephemeral agent has no memory | The runner asserts zero total leakage (`memory_eval/long_horizon.rs:1544-1549, 2153-2157`); `probe_ephemeral` asserts no memory block (`:1347-1398`). `long_horizon_standard` executes these checks. |
| 4. Standard fits the CI budget; Long is opt-in | `run_harness` guards Standard at 60 seconds optimized / 120 seconds debug (`memory_eval/long_horizon.rs:2136-2151`). `long_horizon_long_profile` is `#[ignore]`, selected with the test runner’s `--ignored` option (`:2202-2205`). **Partial:** no runtime was observed in this closure. |
| 5. Baseline is recorded before harness tuning | **Not evidenced.** No tracked M017 long-horizon baseline file exists. The harness emits a `LONG_HORIZON_JSON_ARTIFACT` block to stderr (`memory_eval/long_horizon.rs:2072-2111`); the checked-in Standard/Large table at `architecture/memory.md:487-497` is the older retrieval baseline, not a saved 90-day M017 run. |
| 6. Existing Standard and Large `memory_eval` numbers are unchanged | `memory_evaluation_corpus_reports_m007_metrics` and `memory_evaluation_large_corpus_meets_its_minimums` remain in `memory_eval.rs:4102-4156` and `:4070-4100`; M017 uses separate tests `long_horizon_scenario_generation_is_fixed` and `long_horizon_standard`. The published Standard/Large values remain in `architecture/memory.md:487-497`. **Partial:** the legacy tests check thresholds/minimums, not exact parity, and no fresh parity run was performed here. |
| 7. No product schema, provider call, network access or live-data write | The runner is test-only, uses a temporary SQLite store (`memory_eval/long_horizon.rs:1-5, 433-437`) and records `provider_calls: 0` (`:1457-1463`). M017 adds no migration or product schema change. This is source evidence; no test was run here. |

### Commands and results

```sh
cargo test --offline -p eggui-core -- --test-threads=1
# 23 passed; 0 failed

cargo test --offline -p eggui-store -- --test-threads=1
# 295 passed; 0 failed

cargo test --offline -p eggui-server --bin eggui -- --test-threads=1
# 928 passed; 0 failed; 5 ignored

cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings
# clean

cargo fmt --all -- --check
# clean

npm --prefix web run check
# 0 errors, 0 warnings

npm --prefix web run build
# pass

npm --prefix web run test
# 103 files, 1,047 passed

npx playwright test e2e/bots.spec.ts
# 12 passed

npx playwright test e2e/bot-memory-line.spec.ts
# 5 passed
```

These are the whole-line gates at the closure commit plus the closure
corrections, not a per-plan subset. One `e2e/bots.spec.ts` run that started
while the web unit suite was still finishing failed two timing-sensitive cases:
the spent-budget case read the bot's first-run charge before it landed
(`remaining_today` 1000 instead of 0), and the dream case waited 90 s for a
wake the scheduler had not started yet. Both pass when the spec runs on its
own, and the recorded runs above are those alone runs.

### Migration and compatibility

No migration and no product schema change for M017. The runner is in the server’s test evaluation module and writes only to its temporary store. Other migrations in the implementation commit belong to separate milestones.

### Known risks and limits

- There is no tracked M017 JSON baseline. When run with output capture disabled, the human report and JSON appear on stderr under `LONG_HORIZON_JSON_ARTIFACT`; no file path is written. The only checked-in comparable baseline is the M010 Standard/Large table in `architecture/memory.md:487-497`: 612/4,436 items; `recall@5` 0.905/0.947, `paraphrase_recall@5` 0.955/0.864, and miss rate 0.045/0.091. Those values are not long-horizon metrics and do not prove a pre-tuning M017 run was recorded.
- Standard’s guard allows 120 seconds in debug and 60 seconds optimized; actual duration was not measured here. Long is selected with `--ignored`.
- The legacy Standard/Large tests do not assert exact historical-value parity, and neither they nor the long-horizon gates were run in this closure.
- The fixture is a deterministic regression scenario, not a provider-quality or production-answer benchmark.

### Recommendation

**Closed with exceptions.** The harness and isolation checks are implemented. Record a durable LongHorizon JSON baseline before tuning or relying on the M018 handoff; the existing M010 table is not that artifact.

---

## Audit line — M015 evaluation-integrity corrective pass

Status: **closed** (corrective evidence recorded 2026-12-18).

Plan: [Memory M017](../../implementation/memory/017-m015-evaluation-integrity-corrective.md). Corrects: [Memory M015](015-status.md). Gate dossier: [M015 gate dossier](015-gate-dossier.md). Architecture: [Scoped memory](../../../architecture/memory.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. M017 changes no product schema, route, UI or export format; it corrects the M015 evaluation harness and its closure evidence. Schema on the measured tree: `SCHEMA_VERSION = 53` (from [Memory M016](016-status.md) migration `0053_memory_awareness_upper_index.sql`). `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: none. M017 is a harness and evidence-integrity pass.

### Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| Awareness coverage, map-then-search recall, hidden-answer rate and no-map ablation use hidden targets only; injected and hidden `n` are reported separately. | `measure_awareness_evidence` derives hidden targets as the complement of the injected set in the composed snapshot. Final Months report `campaign_evidence.awareness_slice`: `injected_n = 6`, `hidden_n = 6`, coverage 6/6, map-then-search 6/6, no-map 0/6, hidden-answer 6/6, 6 searches. Test: `m015_awareness_evidence_reports_coverage_recall_and_no_map_ablation`. | The no-map ablation is a structural lower bound over hidden targets, recorded in `measurement_metadata.no_map_ablation`; it is not independent evidence. |
| A behavioral miss is recorded as a lower rate; a report with partial metrics is written and parses; fixture invariants remain errors. | Tests `m015_awareness_partial_hidden_miss_writes_five_of_six_report`, `m015_agent_partial_goal_miss_writes_partial_report` and `m015_lifecycle_partial_citation_miss_writes_partial_report`; awareness, agent, lifecycle and replay measurement uses counters and writes the report before exact acceptance assertions. | A miss produces a partial rate with its `n`; fixture invariants (foreign scope, count, unknown id) remain errors. |
| The agent baseline is the defined old-bundle/newest-100 set and includes the artifact types the old bundle actually carried. | `measure_agent_evidence` uses `unified_newest_100_across_facts_episodes_and_summary_nodes_top5`. Final Months report `campaign_evidence.agent_slice`: goal 3/3, summary 1/1, unified newest-100 baseline 2/3, root summary visible 1/1, descendant leaks 0/2; `measurement_metadata.agent_baseline` records the baseline definition. Test: `m015_agent_evidence_recalls_goal_summary_and_isolates_descendants`. | The baseline is a unified newest-100 set across facts, episodes and summary nodes with a top-5 context cutoff; 2/3 is a recorded behavioral miss, not an aborted run. |
| Report merges refuse incompatible baseline, schema, seed, scale or host evidence and retain matching evidence without loss. | `check_report_provenance` validates baseline, schema, seed, scale, host and build profile before preserving or merging a report. Tests: `m015_report_merges_reject_incompatible_provenance_without_data_loss` and `m015_latency_report_merge_preserves_evaluation_fields_and_targets`. | A mismatched merge is refused without rewriting the existing report; a matching merge replaces only the latency block and refreshes the known limits. |
| M015 closure percentiles match the final report and log; every other number matches the retained report. | Final Months report `/tmp/eggui-m017-report.json` and log `/tmp/eggui-m017-months.log`; final latency report `/tmp/eggui-m017-latency.json` and log `/tmp/eggui-m017-latency.log`; retrieval p50/p95/p99 **24,795 / 49,006 / 59,570 us** (n=2,011). | All closure tables below match the retained report; the earlier 27,116 / 50,495 / 51,789 us numbers are replaced. |
| The v5 FTS row/top-ten claim is backed by retained evidence or removed from the docs; the v4/v5 recall comparison and M004 decision remain accurate. | Retained `retrieval_comparison`: v4 `paraphrase_recall@5 = 0.909` / `paraphrase_miss_rate = 0.045` (n=22) vs v5 `0.000` / `1.000` (n=22), `default_flip = not_authorized`. The unretained v5 FTS row/top-ten diagnostic claim was removed or softened to an explicit non-claim in `015-status.md`, `015-gate-dossier.md` and `architecture/memory.md`. | No v5 FTS row count, version or per-probe top-ten result is claimed; only the retained v4/v5 recall comparison is reported. |
| M004 remains unauthorized unless the unchanged thresholds are met and a new ADR/plan is accepted; v5 remains default-off; `MEMORY_RETRIEVAL_VERSION = 4`; no product schema/route/UI/export change. | Final report `gate.enabled = false`, `gate.decision = "M004 remains unauthorized"`, `retrieval_version_default = 4`; test `m015_gate_dossier_records_exact_decision_and_never_enables_m004`. | The measured v4 paraphrase numbers stay inside the gate; no default, threshold, schema, route, UI or export change is made. |
| The final Months and latency runs execute on the M016-corrected tree, and all broad checks and closure records are updated with actual results. | Both opt-in runs passed on the schema-53 tree (Months 1 passed, 818.55s; latency 1 passed, 116.59s); report provenance records schema 53, seed `5561998553747177804` and baseline `8fd8325`. Final workspace Rust and web gates and the Playwright specs passed; M015, M016, M011–M014, Agents 003/004/005, architecture, roadmap and registry were updated. | Deterministic fixture evidence in a `test-debug` build; no live provider, model, owner dataset or network retrieval call is used. |

### Final evaluation provenance

Final report: `/tmp/eggui-m017-report.json` (merged Months + latency), standalone latency report `/tmp/eggui-m017-latency.json`, logs `/tmp/eggui-m017-months.log` and `/tmp/eggui-m017-latency.log`.

- Schema: `53`; baseline: `8fd8325`; seed: `5561998553747177804`; build profile: `test-debug`.
- Host: `os=macos arch=aarch64 cpu=Apple M4 Pro cpu_count=14 memory_bytes=25769803776`.
- Retrieval: `retrieval_version_default = 4`; v5 default-off; `gate.enabled = false`; `gate.decision = "M004 remains unauthorized"`; `default_flip = "not_authorized"`.
- Matrix: 8 queries, 5 warm-ups, 40 samples per operation, `failed_n = 0`.

### Hidden/injected and slice results

- **Months corpus:** 2,011 scenarios (1,987 answerable), 69,252 stored items (9,309 global, 59,943 project), 7,000 distractors per focus scope, 180 simulated days.
- **Awareness slice:** hidden-only denominator; `injected_n = 6`, `hidden_n = 6`; coverage 6/6 (1.000), map-then-search 6/6 (1.000), no-map ablation 0/6 (0.000), hidden-answer rate 6/6 (1.000), 6 successful searches. The no-map result is a structural lower bound and not independent evidence.
- **Agent slice:** goal 3/3 (1.000), summary 1/1 (1.000), unified newest-100 baseline 2/3 (0.667), root summary visible, descendant leaks 0/2. Baseline definition: `unified_newest_100_across_facts_episodes_and_summary_nodes_top5`.
- **Lifecycle slice:** cold mark 1/1, cold search 1/1, warm-on-citation 1/1, exact cold match and context 1/1, nonmatching prompt exclusion 1/1, restore 1/1, protected-not-cold 4/4, duplicate supersession 1/1, ordinary cold rows 0/1.
- **Replay:** 60 compactions, 500 wakes, 60 immutable spans, maximum summary 2,632 bytes; 30/90/180-day checkpoints all `true`; consolidation scanned 0 rows / superseded 0 rows.

### Final Months metrics

| Metric | Value | n |
|---|---:|---:|
| `recall@5` | 0.9830565 | 1,987 |
| `recall@10` | 0.9856568 | 1,987 |
| `mrr@10` | 0.9129508 | 1,987 |
| `paraphrase_recall@5` | 0.9090909 | 22 |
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
| Retrieval p50 / p95 / p99 | 24,795 / 49,006 / 59,570 us | 2,011 |

### Final latency matrix (ms, n=40, failed_n=0)

| Items | Operation | p50 | p95 | p99 |
|---:|---|---:|---:|---:|
| 1,000 | Fact v4 | 10.433 | 13.635 | 22.012 |
| 1,000 | Fact v5 opt-in | 17.361 | 22.354 | 24.362 |
| 1,000 | Awareness snapshot | 3.208 | 3.376 | 3.387 |
| 1,000 | Unified search | 4.326 | 9.131 | 9.302 |
| 1,000 | Agent context | 18.114 | 23.009 | 31.747 |
| 10,000 | Fact v4 | 15.902 | 43.655 | 46.034 |
| 10,000 | Fact v5 opt-in | 76.100 | 104.536 | 107.150 |
| 10,000 | Awareness snapshot | 3.097 | 3.203 | 3.309 |
| 10,000 | Unified search | 4.921 | 56.764 | 57.742 |
| 10,000 | Agent context | 24.926 | 34.179 | 36.780 |
| 50,000 | Fact v4 | 35.961 | 183.452 | 186.140 |
| 50,000 | Fact v5 opt-in | 368.122 | 573.016 | 620.437 |
| 50,000 | Awareness snapshot | 3.181 | 3.815 | 6.606 |
| 50,000 | Unified search | 11.097 | 302.100 | 307.058 |
| 50,000 | Agent context | 47.151 | 70.231 | 96.261 |
| 100,000 | Fact v4 | 64.985 | 374.704 | 378.661 |
| 100,000 | Fact v5 opt-in | 820.619 | 1,431.444 | 1,941.241 |
| 100,000 | Awareness snapshot | 3.933 | 4.875 | 6.362 |
| 100,000 | Unified search | 29.038 | 765.233 | 1,396.901 |
| 100,000 | Agent context | 92.219 | 178.729 | 229.954 |

The 50k reference targets were measured: awareness snapshot **met** (3.815 ms vs 15 ms), fact v4 **missed** (183.452 ms vs 75 ms), unified search **missed** (302.100 ms vs 100 ms). The two retrieval/search misses remain recorded and block any default retrieval flip. Awareness is stale at 50k and 100k (`awareness_stale = true`) by design above the 10,000-row bounded reconciliation cap and reconciled/complete at 1k and 10k. Measurements are from a `test-debug` build on the recorded host.

### Executed validation

| Command | Observed result |
|---|---|
| `cargo test -p eggui-server --locked m015_ -- --nocapture` | Passed on the final schema-53 tree: 10 passed, 0 failed, 1 ignored (8.23s), 913 filtered out. |
| `cargo test -p eggui-server --locked memory_eval -- --nocapture` | Passed on the final schema-53 tree: 33 passed, 0 failed, 5 ignored (88.64s), 886 filtered out. |
| `EGGUI_MEMORY_EVAL_MONTHS=1 EGGUI_MEMORY_EVAL_REPORT=/tmp/eggui-m017-report.json cargo test -p eggui-server --locked memory_eval_months -- --ignored --nocapture` | Passed: 1 passed, 0 failed (818.55s); 2,011 scenarios / 69,252 items; report written on the M016-corrected schema-53 tree. |
| `EGGUI_MEMORY_EVAL_LATENCY=1 EGGUI_MEMORY_EVAL_LATENCY_FULL=1 EGGUI_MEMORY_EVAL_LATENCY_REPORT=/tmp/eggui-m017-latency.json EGGUI_MEMORY_EVAL_REPORT=/tmp/eggui-m017-report.json cargo test -p eggui-server --locked memory_eval_latency -- --ignored --nocapture` | Passed: 1 passed, 0 failed (116.59s); 1k–100k matrix, 40 samples per operation, 0 failures; merged into the report with refreshed known limits. |
| `cargo fmt --all -- --check` | Passed: clean. |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed: clean. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 7 test binaries, 1,256 passed, 0 failed, 7 ignored. |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` | Passed: 102 files, 1,054 tests. |
| `npm exec --yes --package=node@22 -- npm --prefix web run build` | Passed: `✓ built in 5.87s` (existing >500 kB chunk warning). |
| `cd web && ./node_modules/.bin/playwright test e2e/memory-lifecycle.spec.ts e2e/memory.spec.ts e2e/agents-003-memory-proposals.spec.ts e2e/agents-004-durable-questions.spec.ts` | Passed: 10 tests (54.4s) on the final schema-53 tree after deleting the stale schema-52 test DB; the memory-only rerun passed 4 tests (35.0s). |

One intermediate workspace rerun under external host load hit the known noise-sensitive store check `retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories` (selective p95 15.344 ms vs 15 ms); its isolated rerun passed (13.727 ms), and the subsequent full workspace run passed with **1,256 passed, 0 failed, 7 ignored** (fmt and strict clippy clean). The migration `IF NOT EXISTS` recovery guard was verified by reopening a copied schema-52 database that already had the three 0053 indexes: the server stayed up and the temp database advanced to `user_version = 53`.

### Implementation files

- `crates/eggui-server/src/memory_eval.rs`: hidden-target accounting, partial metrics/report counters, unified newest-100 agent baseline, provenance-checked report preservation/merge, refreshed known limits and softened v5 comparison.
- Closure/architecture docs: `plans/closure/memory/015-status.md`, `plans/closure/memory/015-gate-dossier.md`, this record, `architecture/memory.md`, `plans/subsystems/memory-roadmap.md` and `plans/registry.md`.
- No product schema, route, UI, export-format or retrieval-default change.

### Known limits and handoff

- Evidence is deterministic fixture evidence in a `test-debug` build; no live provider, model, owner dataset or network retrieval call is used, and production latency is not claimed.
- M004 remains unauthorized; v5 stays default-off and `MEMORY_RETRIEVAL_VERSION = 4`. Any default flip needs a new ADR and plan.
- The 50k awareness target is met, but the 50k fact v4 and unified search reference targets remain missed and continue to block a default retrieval flip.
- Awareness stays stale above the 10,000-row bounded reconciliation cap at 50k and 100k; counts are exact and facets remain bounded to the existing caps.
- The opt-in owner-dataset LongMemEval benchmark was not run because no owner dataset was supplied; Standard, Large, Months, slices, replay and latency fixture evidence is complete.
- No commits were made; the worktree remains uncommitted over baseline `8fd8325`.
