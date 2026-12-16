# H022 — implementation status: capacity baseline and release load measurements

Status: **conditionally closed** (2026-12-15). The bounded metrics, benchmark harness, named-host release matrix and reconciled closure records are implemented and the integrated gates pass. Two conditions remain explicit: the required `stream-100` row is unmeasured because the frozen baseline's shipped HTTP connection cap is 64, and H006's scrape-overhead check was measured and **missed** its <1% / <10 ms target on that baseline. Historical pre-H007/H008 before/after comparisons cannot be reconstructed. No schema or migration changed.

Related: [H022 plan](../../implementation/hosting/022-capacity-baseline-and-release-load-measurements.md), [capacity baseline note](../../research/2026-12-14-capacity-baseline.md), [H030 metric-scope correction](030-status.md), [hosting roadmap](../../subsystems/hosting-roadmap.md), [active planning registry](../../registry.md), and the reconciled [H006](006-status.md), [H007](007-status.md) and [H008](008-status.md) closure records.

## Implementation commits

| Commit | Subject |
|---|---|
| `82b8ec8` | feat(metrics): add H022 metric families and control/store instrumentation |
| `32a590c` | feat(eggui-bench): add H022 capacity harness modes |
| `a721592` | feat(eggui-bench): measure admin scrape overhead |
| `45208f7` | fix(eggui-bench): raise fixture rate limits during setup |
| `20dba69` | fix(eggui-bench): share public origin in router topology |

The baseline server was frozen from `32a590c93c43ff8c830d3432746abc0ca155f143` and was never rebuilt during the matrix.

## Requirements-to-evidence matrix

| Acceptance item | Evidence and status |
|---|---|
| 1. Closed-label event append/flush, control-operation and store-busy families render with help/type, bounded cardinality and no identifiers/secrets | **met.** `cargo test -p eggui-core --lib metrics` passed 9 tests; `cargo test -p eggui-bench` passed 17 tests; the full server suite includes the metrics exposition tests. The registry now exposes 20 families, including `eggui_events_appended_total`, `eggui_event_flush_ms`, `eggui_control_ops_total{op}` (counted control operations in the eight instrumented families only, not an installation total) and `eggui_store_busy_total`. Scrapes in the matrix were non-empty and contained no account/session/username identifiers. |
| 2. Harness supports 10,000 stored accounts without logging in all of them, records metadata, supports probe and preserves scratch/secret isolation | **met.** Stored/active separation, run metadata, probe scenario, deterministic 1 GiB corpus, router/Postgres/S3 modes and scrape-overhead mode are in `crates/eggui-bench`. The 10,000-stored-account `idle`, `crud`, `probe`, `stream-10` and `stream-50` rows completed; probe rows activated only their bounded probe users. Each row used a fresh harness-owned `target/bench-*` scratch directory and private mode-600 backend files; no DSN or S3 credential appears in reports, logs or the note. `20dba69` fixes router-topology origin handling by giving router and content node one shared `EGGUI_PUBLIC_URL`; the bench test `router_topology_uses_one_shared_public_origin_for_both_roles` passes. |
| 3. Core release matrix completes on a named host; note records commands, values and every unmeasured row with a reason | **conditionally met.** 27 completed release report rows are archived under ignored `target/bench-baseline-reports/`: 21 core single-node rows (idle/crud/probe and stream/replay at 10/50 streams across 200/1,000/10,000 stored accounts), two router/Postgres rows (one with S3 attachments), and four H006 scrape off/on rows. The `stream-100` row is **unmeasured** because 100 clients exceed `eggserve-server`'s shipped 64-connection cap; raising it would change product behavior outside H022. The note records this and all other unmeasured rows. |
| 4. H006 scrape check, H007 opens/busy and H008 current first-event/p95 are measured or explicitly recorded as not retroactively measurable; closure records reconciled | **met with a measured H006 miss and unproved historical comparisons.** The H006 scrape pairs measured wall deltas **+2.56%** and **+8.85%** and scrape p95 **218.9 ms** and **1,291.9 ms** (0 failures), so H006's target is not met on this baseline. H007 opens/operation and busy count 0 are measured; H008 current first-event/replay p95 and event/flush counts are measured, while the pre-H008 comparison remains unprovable because H006 recorded no baseline. [006](006-status.md), [007](007-status.md) and [008](008-status.md) are reconciled to the note without inventing before numbers. |
| 5. No product behavior/schema/route/auth/placement/backup-format change; required gates pass | **met.** H022's commits are additive metrics/harness changes; no migration, schema version, route, auth, placement or backup-format change was made. Integrated `cargo fmt --all -- --check`, warnings-denied workspace clippy, focused tests, full server suite, SQLite/Postgres control suites, live S3 blob tests and web gates pass; the store suite's single known load-sensitive retrieval p95 guard is recorded below. |

## Exact commands and results

Host/profile for the measurements: Apple M4 Pro, 14 cores, 25,769,803,776 bytes RAM, macOS 26.6.2 (25G83), arm64/aarch64-apple-darwin, APFS SSD, ~138 GB free, `rustc 1.89.0`. All capacity rows used release binaries: frozen server `target/bench-baseline-bin/eggui` sha256 `5303ac640c3128b597122f43429a9ef39ce1333b396b9b5f1d9438c538a6815d` and bench `target/bench-baseline-bin/eggui-bench` (core-matrix sha256 `53664a25dacb092e4654d90383d63ceea150586a39d0eb5a7911f44b5cd04f6f`; topology/scrape rows used `59450fba131677634bd9a5a18ff58e5fad7406c87232eae3210f98cb626558c6` after `20dba69`). Raw reports and monitor JSON remain under ignored `target/bench-baseline-reports/`; the durable summary is [2026-12-14-capacity-baseline.md](../../research/2026-12-14-capacity-baseline.md).

Measurement row examples (all invoked through `target/run-baseline-row.sh <name> <scenario> [options]`):

```sh
target/run-baseline-row.sh stream-50-s200 stream --stored-accounts 200 --active-accounts 50 --streams 50
target/run-baseline-row.sh probe-10000 probe --stored-accounts 10000 --probe-requests 90 --probe-rps 10
target/run-baseline-row.sh s50-scrape-on-2 stream --stored-accounts 200 --active-accounts 50 --streams 50 --scrape-interval-ms 100
dropdb --if-exists eggui_bench && createdb eggui_bench
target/run-baseline-row.sh router-pg-s3-stream-10-s200 stream --stored-accounts 200 --active-accounts 10 --streams 10 --topology router --control-backend postgres --attachment-backend s3 --backend-config /Users/davidbowman/projects/eggui/target/bench-config/postgres-s3.env
dropdb --if-exists eggui_bench && createdb eggui_bench
target/run-baseline-row.sh router-pg-probe-200 probe --stored-accounts 200 --probe-requests 90 --probe-rps 10 --topology router --control-backend postgres --backend-config /Users/davidbowman/projects/eggui/target/bench-config/postgres.env
```

Integrated validation (from `/Users/davidbowman/projects/eggui`, 2026-12-15):

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed after gating the test-only capacity reporter in `868b0a5`. |
| `cargo test -p eggui-core --lib metrics` | 9 passed. |
| `cargo test -p eggui-bench` | 17 passed. |
| `cargo test -p eggui-control --lib` | 65 passed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 65 passed. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,525 passed, 0 failed, 10 ignored** (342.98 s). |
| `cargo test -p eggui-store --lib` | 428 passed, 1 failed: the pre-existing load-sensitive `retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories` (selective p95 29.3 ms vs 15 ms under shared-host load; also failed on pre-hosting baseline `aa21f0f`). No H022 pool test failed. |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | 52 passed, 0 failed, against local MinIO. |
| `npm --prefix web run generate:client-api-types` / `check:client-api-types` / `check` / `build` | Passed; `svelte-check` reported 0 errors and 0 warnings. |
| `npm --prefix web test` | Under Node v20.20.2 it failed before loading tests (143 worker-start errors at `undici/lib/interceptor/decompress.js:78` because Node 20 lacks the zstd decompressor Undici 8 binds). Under installed Node v22.23.5: **143 files, 1,330 tests passed, 0 failed**. |

## Baseline results at a glance

- **Core single-node matrix (SQLite control, local attachments):** 200, 1,000 and 10,000 stored accounts each ran idle, crud, probe, stream-10, stream-50, replay-10 and replay-50. Every stream/replay row used the deterministic 1 GiB corpus. Probe rows ran 90/90 requests with 0 failures and 544 / 546 / 550 counted control operations in the eight instrumented families (6.04 / 6.07 / 6.11 counted ops/request). `session_epoch`, settings, audit and quota reads are not counted, so these are not totals of all control calls. `eggui_store_busy_total` stayed **0** on every row. Completion p95: crud 49.5 / 34.2 / 47.3 ms; stream-10 117.2 / 87.9 / 89.6 ms; stream-50 1,293.9 / 1,126.1 / 1,171.7 ms; replay-10 75.9 / 107.2 / 79.1 ms; replay-50 816.4 / 1,113.0 / 1,558.2 ms. Opens/operation ranged from 0 on warm crud to 0.069–0.244 on stream/replay and 1.12–1.33 on probe rows. Whole-invocation server RSS was ~183–184 MiB at 200/1,000 idle, ~317 MiB at 10k idle, ~360–440 MiB at 10 streams (200/1,000), ~641–733 MiB at 10 streams (10k), and ~649–767 MiB at 50 streams; setup at 10k took 78–107 s and dominates whole-invocation CPU lower bounds. **Highest tested point with no HTTP failure or store busy event:** 50 concurrent streams at 200, 1,000 and 10,000 stored accounts, and 10,000 stored accounts for idle/crud/probe.
- **Shared-control/topology:** `router-pg-s3-stream-10-s200` completed with 43 S3 corpus requests (0 failures, p50 166.1 ms / p95 327.4 ms / p99 336.7 ms), 442 counted control operations for the eight instrumented families, 2,618 store ops, busy 0, completion p95 90.1 ms, summed descendant RSS 1,430.1 MiB during setup+scenario. `router-pg-probe-200` ran 90/90 probe requests with 0 failures: p95 accounts 8.66 ms, nodes 8.05 ms, readyz 1.24 ms; 396 counted control operations, 445 store ops / 251 opens, busy 0, RSS 937.4 MiB. In both historical rows the public scrape reached only the content-node process; the router process's own control calls were not measured, so the figures are content-node-process counts, not installation totals. [H030](030-status.md) records the process-scope correction and the dual-process re-measurement: `router-pg-s3-stream-10-s200` counted content-node 19 → 272 (Δ253), router-process 4 → 114 (Δ110), summed 23 → 386 (Δ363); `router-pg-probe-200` counted content-node 20 → 294 (Δ274), router-process 4 → 103 (Δ99), summed 24 → 397 (Δ373). Both H030 rows had `measured: true` for both processes and `control_ops_scope: "eight_closed_families"`; the historical rows above remain labelled historical and are not installation totals.
- **H006 scrape check:** two off/on pairs on the frozen baseline produced wall deltas +2.56% and +8.85%, scrape p95 218.9 ms and 1,291.9 ms, p50 11.8 ms and 38.2 ms, 15 and 6 scrapes, 0 failures; scrape-on added 4 counted control operations per scrape. Both target thresholds are missed. Run-to-run variance was large under shared-host load.
- **Unmeasured / not claimed:** `stream-100` (all stored sizes; shipped 64-connection cap, diagnosed with direct curl logins still healthy); additional topology/backend combinations; a separate `replay-500`; historical pre-H007/H008 before/after comparisons; full-default-density H025 runtime/cache exercise; debug numbers as capacity. Whole-invocation RSS/CPU lower bounds include setup and corpus upload, and scrape comparisons include corpus-open noise because the scraper starts after corpus open.

## Migration impact

None. Control schema remains 9; no migration, route/DTO, auth rule, placement rule, backup format or content format changed by H022. The metrics are additive closed-label families and the harness report additions are backwards-readable.

## Known risks and limitations

- The frozen baseline server is pre-H023–H027; its numbers are a baseline, not a measurement of the integrated H023–H027 branch. Post-change comparison rows must name their server binary and use the same harness independently.
- Shared-host load (observed load averages roughly 5–23 during parts of the matrix) makes individual p95 values, especially 50-stream and scrape rows, noisy. Treat rows as observed points; the note records the caveat.
- `stream-100` cannot be measured without changing the shipped connection cap or using a different product binary; H025's node stream admission default (256) does not change that HTTP cap.
- H006's scrape-overhead target remains unmet on this baseline, not smoothed or waived here.
- Raw reports are intentionally not committed (ignored under `target/`); the committed research note is the durable evidence, with exact commands and row values.

## Recommendation

**Conditionally closed.** The implementation, metrics, harness, release matrix and reconciled records are complete for every row the frozen baseline can run, and all required code/test gates pass. Keep the condition explicit for the unmeasured `stream-100` row and the measured H006 target miss; do not claim 100-stream capacity or a passing scrape-overhead target.
