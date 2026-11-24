# Memory M017 — closure record

Status: **closed with exceptions.**

Implementation commit: `5bc3de8` (`feat(memory): add long-running bot memory and bounded harness self-improvement`).

Plan: [Memory M017](../../implementation/memory/017-long-horizon-bot-memory-evaluation.md).

## What changed

- A fixed-seed, fake-clock Standard scenario simulates 90 days, 1,000 bot wakes and 200 owner turns in a temporary SQLite store.
- The runner drives the production wake lifecycle, bot context composition/retrieval, consolidation, dream and retention paths. Provider-dependent extraction quality is marked unmeasured.
- The report emits per-slice metrics and run metadata. The 365-day/10,000-wake Long profile is an ignored test.

## Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. Deterministic 90-day, 1,000-wake run uses production composition/retrieval | `long_horizon_scenario_generation_is_fixed` asserts identical scenarios, 90 days, 1,000 wakes and 200 owner turns (`crates/eggui-server/src/memory_eval/long_horizon.rs:2160-2195`). `long_horizon_standard` executes the runner (`:2197-2200`); the runner uses a temporary store (`:433-437`) and production `build_bot_context` (`:1685-1689`). |
| 2. Metrics are reported per slice with n, seed, commit, profile and retrieval version | `print_artifact` emits a metadata header, per-slice n/metrics table and JSON (`memory_eval/long_horizon.rs:2072-2111`); `run_harness` checks profile and retrieval version (`:2153-2157`). The artifact is printed to stderr, not written to a file. |
| 3. Leakage is zero; ephemeral agent has no memory | The runner asserts zero total leakage (`memory_eval/long_horizon.rs:1544-1549, 2153-2157`); `probe_ephemeral` asserts no memory block (`:1347-1398`). `long_horizon_standard` executes these checks. |
| 4. Standard fits the CI budget; Long is opt-in | `run_harness` guards Standard at 60 seconds optimized / 120 seconds debug (`memory_eval/long_horizon.rs:2136-2151`). `long_horizon_long_profile` is `#[ignore]`, selected with the test runner’s `--ignored` option (`:2202-2205`). **Partial:** no runtime was observed in this closure. |
| 5. Baseline is recorded before harness tuning | **Not evidenced.** No tracked M017 long-horizon baseline file exists. The harness emits a `LONG_HORIZON_JSON_ARTIFACT` block to stderr (`memory_eval/long_horizon.rs:2072-2111`); the checked-in Standard/Large table at `architecture/memory.md:487-497` is the older retrieval baseline, not a saved 90-day M017 run. |
| 6. Existing Standard and Large `memory_eval` numbers are unchanged | `memory_evaluation_corpus_reports_m007_metrics` and `memory_evaluation_large_corpus_meets_its_minimums` remain in `memory_eval.rs:4102-4156` and `:4070-4100`; M017 uses separate tests `long_horizon_scenario_generation_is_fixed` and `long_horizon_standard`. The published Standard/Large values remain in `architecture/memory.md:487-497`. **Partial:** the legacy tests check thresholds/minimums, not exact parity, and no fresh parity run was performed here. |
| 7. No product schema, provider call, network access or live-data write | The runner is test-only, uses a temporary SQLite store (`memory_eval/long_horizon.rs:1-5, 433-437`) and records `provider_calls: 0` (`:1457-1463`). M017 adds no migration or product schema change. This is source evidence; no test was run here. |

## Commands and results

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

## Migration and compatibility

No migration and no product schema change for M017. The runner is in the server’s test evaluation module and writes only to its temporary store. Other migrations in the implementation commit belong to separate milestones.

## Known risks and limits

- There is no tracked M017 JSON baseline. When run with output capture disabled, the human report and JSON appear on stderr under `LONG_HORIZON_JSON_ARTIFACT`; no file path is written. The only checked-in comparable baseline is the M010 Standard/Large table in `architecture/memory.md:487-497`: 612/4,436 items; `recall@5` 0.905/0.947, `paraphrase_recall@5` 0.955/0.864, and miss rate 0.045/0.091. Those values are not long-horizon metrics and do not prove a pre-tuning M017 run was recorded.
- Standard’s guard allows 120 seconds in debug and 60 seconds optimized; actual duration was not measured here. Long is selected with `--ignored`.
- The legacy Standard/Large tests do not assert exact historical-value parity, and neither they nor the long-horizon gates were run in this closure.
- The fixture is a deterministic regression scenario, not a provider-quality or production-answer benchmark.

## Recommendation

**Closed with exceptions.** The harness and isolation checks are implemented. Record a durable LongHorizon JSON baseline before tuning or relying on the M018 handoff; the existing M010 table is not that artifact.