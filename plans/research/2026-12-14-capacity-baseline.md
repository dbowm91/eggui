# Capacity baseline and release load measurements — 2026-12-14

Date: 2026-12-14 (runs started 2026-12-14 22:4x and completed 2026-12-15 00:0x local host time).
Status: evidence note for [H022](../implementation/hosting/022-capacity-baseline-and-release-load-measurements.md); closure at [022-status.md](../closure/hosting/022-status.md), with the metric-scope, process-scope and dual-process router-topology re-measurement in [H030](../closure/hosting/030-status.md). This note records **measured** release-build numbers only. No debug run is used as a capacity claim.

## 1. Host, profiles, binaries, and method

- **Host:** Apple M4 Pro, 14 CPU cores, 25,769,803,776 bytes RAM, macOS 26.6.2 (25G83), arm64 (`aarch64-apple-darwin`), APFS SSD, about 138 GB free at run time. `rustc 1.89.0 (29483883e 2025-08-04)`.
- **Profile:** release (`--release`). Every matrix row was run with the frozen baseline server binary built from commit `32a590c93c43ff8c830d3432746abc0ca155f143` (pre-H023; includes H018–H021 and the H022 metrics/harness): `target/bench-baseline-bin/eggui`, sha256 `5303ac640c3128b597122f43429a9ef39ce1333b396b9b5f1d9438c538a6815d`. The server binary was never rebuilt during the matrix.
- **Bench binary:** `target/bench-baseline-bin/eggui-bench`. Core-matrix rows (all single-node SQLite/local rows below) used sha256 `53664a25dacb092e4654d90383d63ceea150586a39d0eb5a7911f44b5cd04f6f`. Router-topology and scrape-check rows used sha256 `59450fba131677634bd9a5a18ff58e5fad7406c87232eae3210f98cb626558c6` after the harness fix in `20dba69` (router topology now gives router and content node one shared `EGGUI_PUBLIC_URL` and sends that Origin; single-node behavior is unchanged). The frozen baseline server is untouched.
- **Scratch isolation:** every row ran with a fresh harness-owned `target/bench-*` scratch directory, private mode-600 config, loopback ports only, and no owner data or owner keys. Reports and raw logs remain under `target/bench-baseline-reports/` and `target/bench-*/` (ignored; not committed).
- **Fixture setup:** `--stored-accounts N` creates N accounts through the admin API and activates only `--active-accounts K`; setup timing is reported separately in `setup_ms` and is not included in scenario percentiles. The harness temporarily raises admin request budgets for fixture creation and restores the original limits before restart/measurement; measured requests are never retried. Setup-only HTTP 429s are retried (bounded). Stream/replay/open rows use the deterministic 1 GiB attachment corpus (43 chunks × 24 MiB, fixed xorshift64* seed) and upload it before measurement.
- **Monitor sidecar caveats:** `server_rss_kb` and `server_cpu_seconds_lb` come from a 0.2 s sampler over the whole invocation (**setup + scenario**), summing descendant `eggui` processes (content + router for topology rows). They are maxima/lower bounds over that window, not scenario steady-state. `bench_rss_bytes` is the bench process's own peak RSS (`RUSAGE_SELF`). `ps %CPU` is a process-lifetime average on macOS, so CPU lower bounds are useful for order-of-magnitude comparisons only.
- **Wall-duration caveat:** `wall_duration_ms` is measured from before `corpus_open` to after `run_scenario`; it includes the 43 corpus-open requests. The admin scraper starts after `corpus_open` and stops before `metrics_after`, so scrape latency applies to the run window while wall comparisons include corpus-open noise.
- **Shared-host load caveat:** worker builds/tests and other local workloads ran during parts of the matrix; load averages observed ranged roughly 5–23. Timing rows are reproducible in shape and order of magnitude, but individual p95 values (especially 50-stream rows) varied substantially between runs; compare rows within the same period and treat single-run p95s as observed points, not tight bounds.
- **Commands:** each row was invoked as `target/run-baseline-row.sh <name> <scenario> [options]` from `/Users/davidbowman/projects/eggui`; the script runs `target/bench-baseline-bin/eggui-bench <scenario> [options]` under the monitor and stores `<name>.log`, `<name>.json`, `<name>.monitor.json` in `target/bench-baseline-reports/`. Examples:
  - `target/run-baseline-row.sh stream-50-s200 stream --stored-accounts 200 --active-accounts 50 --streams 50`
  - `target/run-baseline-row.sh probe-10000 probe --stored-accounts 10000 --probe-requests 90 --probe-rps 10`
  - `target/run-baseline-row.sh s50-scrape-on-2 stream --stored-accounts 200 --active-accounts 50 --streams 50 --scrape-interval-ms 100`
  - `dropdb --if-exists eggui_bench && createdb eggui_bench && target/run-baseline-row.sh router-pg-s3-stream-10-s200 stream --stored-accounts 200 --active-accounts 10 --streams 10 --topology router --control-backend postgres --attachment-backend s3 --backend-config /Users/davidbowman/projects/eggui/target/bench-config/postgres-s3.env`
  - `dropdb --if-exists eggui_bench && createdb eggui_bench && target/run-baseline-row.sh router-pg-probe-200 probe --stored-accounts 200 --probe-requests 90 --probe-rps 10 --topology router --control-backend postgres --backend-config /Users/davidbowman/projects/eggui/target/bench-config/postgres.env`
  - Other rows use the argument patterns in the tables (`idle`, `crud`, `probe`, `stream`, `replay` with `--stored-accounts` / `--active-accounts` / `--streams` as shown). Private backend config files are mode 600 and contain DSN/S3 credentials; no secret appears in this note, reports, or logs.

## 2. Core matrix — single node, SQLite control, local attachments

All rows use release `eggui` + `eggui-bench`, topology `single`, control `sqlite`, attachments `local`, corpus 1 GiB for stream/replay. `Control`, `Store ops`, `Opens`, `Busy`, `Events/flushes`, and `Replay` are Prometheus before/after deltas from the frozen server. `Opens` shows count and opens/operation. `Probe/corpus p95` is route p95 ms for probe rows (accounts/nodes/readyz) or corpus-open request p95 ms for stream/replay rows. `Server RSS` is MiB (sampled whole-invocation maximum) and `CPU s` is the whole-invocation CPU-seconds lower bound.

### 200 stored accounts

| Row | Setup s | Wall ms | First p95 ms | Complete p95 ms | Counted control ops | Store ops | Opens (per op) | Busy | Events/flushes | Replay | Probe/corpus p95 | Server RSS MiB | CPU s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---:|---:|
| idle-200 | 1.2 | 0 | – | – | 4 | 0 | 0 (0) | 0 | 0/0 | 0 | – | 183.2 | 3.6 |
| crud-200 | 1.4 | 116 | 13.0 | 49.5 | 44 | 162 | 0 (0) | 0 | 8/2 | 8 | – | 174.4 | 4.1 |
| probe-200 | 1.1 | 8908 | – | – | 544 | 0 | 0 (–) | 0 | 0/0 | 0 | 6.2 / 6.5 / 9.9 | 184.0 | 4.2 |
| stream-10-s200 | 9.9 | 2952 | 117.2 | 117.2 | 307 | 900 | 96 (0.107) | 0 | 40/10 | 34 | 77.0 | 375.3 | 15.0 |
| stream-50-s200 | 25.0 | 5430 | 1271.0 | 1293.9 | 825 | 4509 | 360 (0.080) | 0 | 200/50 | 150 | 120.9 | 731.6 | 43.1 |
| replay-10-s200 | 9.5 | 2734 | 48.6 | 75.9 | 347 | 953 | 76 (0.080) | 0 | 40/10 | 50 | 61.4 | 359.0 | 13.6 |
| replay-50-s200 | 15.8 | 4388 | 816.4 | 816.4 | 1025 | 5013 | 348 (0.069) | 0 | 200/50 | 166 | 63.6 | 648.6 | 34.2 |

### 1,000 stored accounts

| Row | Setup s | Wall ms | First p95 ms | Complete p95 ms | Counted control ops | Store ops | Opens (per op) | Busy | Events/flushes | Replay | Probe/corpus p95 | Server RSS MiB | CPU s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---:|---:|
| idle-1000 | 3.1 | 0 | – | – | 4 | 0 | 0 (0) | 0 | 0/0 | 0 | – | 183.5 | 17.2 |
| crud-1000 | 3.4 | 92 | 6.6 | 34.2 | 44 | 160 | 0 (0) | 0 | 8/2 | 8 | – | 189.0 | 18.1 |
| probe-1000 | 3.9 | 8914 | – | – | 546 | 57 | 76 (1.333) | 0 | 0/0 | 0 | 9.4 / 13.0 / 15.4 | 221.7 | 23.3 |
| stream-10-s1000 | 12.0 | 2799 | 61.7 | 87.9 | 305 | 970 | 136 (0.140) | 0 | 40/10 | 40 | 61.3 | 438.8 | 32.3 |
| stream-50-s1000 | 18.1 | 4548 | 1087.4 | 1126.1 | 826 | 3804 | 336 (0.088) | 0 | 200/50 | 112 | 62.8 | 660.0 | 54.3 |
| replay-10-s1000 | 11.6 | 2908 | 82.5 | 107.2 | 345 | 977 | 140 (0.143) | 0 | 40/10 | 50 | 62.3 | 416.2 | 31.1 |
| replay-50-s1000 | 17.5 | 4314 | 1113.0 | 1113.0 | 1026 | 3968 | 352 (0.089) | 0 | 200/50 | 164 | 59.4 | 705.4 | 50.9 |

### 10,000 stored accounts

| Row | Setup s | Wall ms | First p95 ms | Complete p95 ms | Counted control ops | Store ops | Opens (per op) | Busy | Events/flushes | Replay | Probe/corpus p95 | Server RSS MiB | CPU s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---:|---:|
| idle-10000 | 78.0 | 0 | – | – | 4 | 0 | 0 (0) | 0 | 0/0 | 0 | – | 317.4 | 465.4 |
| crud-10000 | 84.3 | 155 | 18.9 | 47.3 | 44 | 163 | 4 (0.025) | 0 | 8/2 | 8 | – | 297.1 | 496.9 |
| probe-10000 | 89.7 | 8909 | – | – | 550 | 400 | 448 (1.120) | 0 | 0/0 | 0 | 33.2 / 8.6 / 42.4 | 543.0 | 516.5 |
| stream-10-s10000 | 93.6 | 3081 | 89.6 | 89.6 | 306 | 908 | 176 (0.194) | 0 | 40/10 | 34 | 63.0 | 641.2 | 516.5 |
| stream-50-s10000 | 106.8 | 4718 | 1171.7 | 1171.7 | 826 | 4068 | 436 (0.107) | 0 | 200/50 | 119 | 66.6 | 766.9 | 534.4 |
| replay-10-s10000 | 98.1 | 2950 | 66.0 | 79.1 | 346 | 1082 | 264 (0.244) | 0 | 40/10 | 50 | 63.1 | 733.3 | 506.4 |
| replay-50-s10000 | 92.7 | 4893 | 1558.2 | 1558.2 | 1025 | 3959 | 438 (0.111) | 0 | 200/50 | 143 | 80.9 | 737.8 | 448.4 |

**Reading the core matrix**

- **Counted control calls per request (eight instrumented families).** Every probe row ran exactly 90 HTTP requests (30 each to `/api/v1/admin/accounts`, `/api/v1/admin/nodes`, `/api/v1/readyz`) at 10 rps with 0 failures. Counted control operations were 544, 546, and 550 at 200, 1,000, and 10,000 stored accounts → **6.04, 6.07, and 6.11 counted ops/request**. `eggui_control_ops_total` counts only the eight instrumented families (`account_read`, `session_lookup`, `session_touch`, `permissions_read`, `rate_charge`, `node_read`, `placement_read`, `work_queue`); `session_epoch`, settings, audit and quota reads are outside the counter, so these numbers are not installation-wide control totals. The closed metric breakdown at 200/1,000/10,000 was account_read 151/153/152, permissions_read 61/61/61, rate_charge 152/152/152, node_read 60/60/60, placement_read 60/60/60, work_queue 60/60/60, session_lookup 0/0/1, session_touch 0/0/4. For stream/replay rows the raw totals include the 43 corpus-open requests; e.g. stream-10-s200 307 control ops (74 account_read, 74 permissions_read, 148 rate_charge, 9 session_lookup) and stream-50-s200 825 ops; replay-10-s200 347 and replay-50-s200 1,025 ops. crud rows consistently used 44 control ops (11 account_read, 11 permissions_read, 22 rate_charge). These are the H024 before figures.
- **H007 store opens and busy.** `eggui_store_busy_total` stayed **0** in every row, including all stream-50 rows. Pool connection opens per store operation were 0 on warm crud-200/1000, 0.025 on crud-10000 (4 opens/163 ops), 0.069–0.244 on 10/50-stream and replay rows, and 1.33 / 1.12 on probe-1000 / probe-10000 (more opens than recorded ops because some opens occur outside timed op wrappers). The SQLite pool reuses connections; no SQLITE_BUSY failure occurred.
- **H008 first-event and replay.** Current p95 first-event latency is measured for every stream/replay row: 117.2 ms (stream-10-s200) → 1271.0 ms (stream-50-s200), 61.7 → 1087.4 ms at 1000, 89.6 → 1171.7 ms at 10000; replay p95 is 48.6 → 816.4 ms (200), 82.5 → 1113.0 ms (1000), 66.0 → 1558.2 ms (10000). The two named metric families are live: 40 events/10 flushes (10 streams) and 200 events/50 flushes (50 streams), with per-stream flush duration reported in the scrape. Historical pre-H008 before/after numbers cannot be reconstructed from this baseline; these are the new measured baseline values.
- **Scaling shape.** Stored-account count changes setup cost and readiness/admin p95 (probe accounts p95 6.2 → 9.4 → 33.2 ms; readyz 9.9 → 15.4 → 42.4 ms) but leaves crud p95 and 10-stream scenario p95 roughly flat. Concurrent streaming/replay is the dominant latency and memory driver: stream-50 p95 is 800–1550 ms across stored counts, and at 200/1,000 stored accounts whole-invocation server RSS grows from ~360–440 MiB at 10 streams to ~650–770 MiB at 50 streams (with the 1 GiB corpus and setup included); at 10,000 stored accounts the 10k fixture setup peak raises even 10-stream rows to 641–733 MiB. **Highest tested point with no HTTP failure or store-busy event:** 50 concurrent streams / 50 active accounts at 200, 1,000, and 10,000 stored accounts, and 10,000 stored accounts for idle/crud/probe. 100 concurrent streams was not measurable on this frozen binary (see §4).

## 3. Shared-control and topology rows

The two rows in this section are **historical content-node-only** observations from the H022 baseline run: the public scrape reached only the content-node process, so the counts exclude the router process's own control calls. They are retained as historical evidence, not installation totals. [H030](../closure/hosting/030-status.md) corrected the provenance and added the dual-process re-measurement below.

| Row | Setup s | Wall ms | First p95 ms | Complete p95 ms | Counted control ops (content-node process) | Store ops | Opens (per op) | Busy | Events/flushes | Replay | Corpus-open p95 | Server RSS MiB | CPU s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| router-pg-s3-stream-10-s200 | 57.7 | 9842 | 82.2 | 90.1 | 442 | 2618 | 512 (0.196) | 0 | 40/10 | 37 | 327.4 (p50 166.1) | 1430.1 | 58.2 |
| router-pg-probe-200 | 26.2 | 8908 | – | – | 396 | 445 | 251 (0.564) | 0 | 0/0 | 0 | – | 937.4 | 26.3 |

- **`router-pg-s3-stream-10-s200`** used 200 stored / 10 active / 10 streams, topology `router` (content node + router roles of the frozen baseline binary), Postgres control (`eggui_bench` recreated empty before the run), and S3 attachments against local MinIO (`eggui-bench` bucket). The 1 GiB corpus uploaded and read back through the router with 43 requests, 0 failures, p50 166.1 ms / p95 327.4 ms / p99 336.7 ms (the same corpus on local disk was ~59–77 ms p95). The public scrape reached only the content-node process (the router proxies `/api/v1/admin/metrics` to the node), so these are content-node-process counted control operations for the eight instrumented families: account_read 77, permissions_read 74, placement_read 74, rate_charge 148, session_lookup 10, session_touch 59 → 442. The router process's own control calls were not measured in this historical row; see the H030 dual-process re-measurement below. Wall includes the slower S3 corpus open; scenario completion p95 (90.1 ms) is comparable to the single-node 10-stream row. RSS is the summed max of content+router descendants over setup+scenario, including the S3 migration and corpus upload.
- **`router-pg-probe-200`** used 200 stored accounts, Postgres control, local attachments, topology router. All 90 probe requests succeeded (0 failures): p95 accounts 8.66 ms, nodes 8.05 ms, readyz 1.24 ms. The public scrape reached only the content-node process, so these are content-node-process counted control operations for the eight instrumented families: account_read 92, permissions_read 61, node_read 30, placement_read 91, rate_charge 122, session_lookup 0, session_touch 0 → 396. The router process's own control calls were not measured in this historical row. Store ops 445 with 251 opens (0.564 opens/op). The readyz route on the router does not open content runtimes, so its latency is not comparable to the single-node readyz number.
- Other topology/backend combinations (for example replay or crud through router+Postgres+S3) were not run; the two rows above are the historical content-node-only evidence for this baseline. No row failed.

### H030 dual-process re-measurement (2026-12-15)

H030 added an opt-in loopback-only router metrics listener (`EGGUI_ROUTER_METRICS_ADDR`) and reran only the two router-topology rows with the current release pair. Both processes were scraped before and after the scenario. The counts below use the eight closed instrumented families (`account_read`, `session_lookup`, `session_touch`, `permissions_read`, `rate_charge`, `node_read`, `placement_read`, `work_queue`) and are not installation totals.

| Row | Setup ms | Wall ms | First p95 ms | Complete p95 ms | Content-node counted (before → after, Δ) | Router counted (before → after, Δ) | Summed counted (before → after, Δ) | Other measured values |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| `router-pg-s3-stream-10-s200` | 46,273.0 | 5,540.8 | 29.1 | 63.1 | 19 → 272 (253) | 4 → 114 (110) | 23 → 386 (363) | 1 GiB corpus: 43 requests, 0 failures, p50 124.4 ms / p95 127.3 ms / p99 128.0 ms; store ops 1,319, opens 264, busy 0; events/flushes 40/10, replay 40 |
| `router-pg-probe-200` | 25,954.4 | 8,905.1 | — | — | 20 → 294 (274) | 4 → 103 (99) | 24 → 397 (373) | 90/90 probe requests, 0 failures; p95 accounts 4.25 ms, nodes 5.91 ms, readyz 0.72 ms; store ops 455, opens 261, busy 0; 4.14 summed counted ops/request |

- Both rows reported `control_ops_scope: "eight_closed_families"` and `measured: true` for both `content_node` and `router`; the summed values are arithmetic sums of the two measured deltas, not installed totals. The 363/373 counted operations replace the active router-topology figures in this note; the historical content-node-only rows (442/396) remain labelled historical above and are not directly comparable.
- Archived ignored reports: `target/bench-h030-reports/router-pg-s3-stream-10-s200.json` and `target/bench-h030-reports/router-pg-probe-200.json`; both were checked for the configured S3 access and secret substrings with 0 occurrences. The mode-600 backend config files under ignored `target/bench-config/` are not committed.

## 4. Unmeasured rows and failures

- **`stream-100` (s200/s1000/s10000) — unmeasured: shipped 64-connection cap.** The initial `stream-100-s200` attempt (100 active accounts / 100 streams) failed during the run before writing a report: the harness reported `eggui-bench: error sending request for url (http://127.0.0.1:57910/api/v1/conversations)`; a diagnostic login variant failed at `/api/v1/auth/login` with the same reqwest transport error. Root cause: `eggserve-server` 0.5.0 defaults `RuntimeConfig.max_connections` to 64 (`DEFAULT_MAX_CONNECTIONS`, `~/.cargo/registry/.../eggserve-server-0.5.0/src/config.rs:230`) and `crates/eggui-server/src/main.rs` builds `RuntimeConfig` without overriding `max_connections`. The harness holds admin connections plus per-active-user clients; 100 concurrent stream clients exceed the 64-connection cap, so a subset of requests is refused/closed before completion. The server process stayed alive and healthy and direct curl logins for the missing users returned 200; the failure is a connection limit, not FD exhaustion (server lsof ~344 fds, ulimit 1,048,575). Raising `max_connections` would change product server behavior, which H022 explicitly excludes; therefore stream-100 is recorded as unmeasured due to the shipped connection cap. `stream-100-s1000` and `stream-100-s10000` were not attempted after this diagnosis. A follow-up capacity plan should decide whether to expose/raise the connection limit before claiming 100-stream capacity; the node stream admission default from H025 is separate (256 streams) and does not change this HTTP connection cap.
- **H006 scrape-overhead target — measured and missed on the baseline.** Two off/on pairs were run with the frozen baseline server (details below): wall-duration deltas +2.56% and +8.85%, and scrape p95 218.9 ms and 1291.9 ms, both above H006's <1% and <10 ms acceptance targets. Run-to-run variance was large; the measurement is reported as observed, not smoothed. This is a baseline result, not a claim that H006 passes.
- **Historical H007/H008 before/after comparisons** are not reconstructible now without reverting later code; per the H022 plan the current values in §2 are recorded as the new baseline and the old comparisons are left unproved.
- **Debug runs** were not used for any number here. The 10,000-account setup times (78–107 s) and whole-invocation CPU lower bounds (448–534 s) are dominated by fixture creation (10,000 admin account creates with password hashing and admin/control writes) and must not be read as scenario-only cost.

## 5. H006 scrape-overhead check

Commands (same frozen baseline server; `s50-scrape-on` adds `--scrape-interval-ms 100`):

```sh
target/run-baseline-row.sh s50-scrape-off   stream --stored-accounts 200 --active-accounts 50 --streams 50
target/run-baseline-row.sh s50-scrape-on    stream --stored-accounts 200 --active-accounts 50 --streams 50 --scrape-interval-ms 100
target/run-baseline-row.sh s50-scrape-off-2 stream --stored-accounts 200 --active-accounts 50 --streams 50
target/run-baseline-row.sh s50-scrape-on-2  stream --stored-accounts 200 --active-accounts 50 --streams 50 --scrape-interval-ms 100
```

| Pair | Off wall ms | On wall ms | Wall delta | Off complete p95 ms | On complete p95 ms | Scrape requests | Failures | Scrape p50 ms | Scrape p95 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 (host had one remaining worker test) | 4175.9 | 4282.7 | +2.56% | 626.7 | 263.0 | 15 | 0 | 11.80 | 218.87 |
| 2 (no worker builds/tests) | 4010.7 | 4365.6 | +8.85% | 322.1 | 1134.3 | 6 | 0 | 38.23 | 1291.93 |

Observations: the scrape-on rows added 4 control ops per scrape (pair 1 control 825 → 885; pair 2 825 → 849) and 0 failures. Only 6–15 scrapes completed during the short run because a scrape can take hundreds of milliseconds under 50 concurrent SQLite streams, blocking the scraper loop. Both wall deltas exceed 1% and both scrape p95 values exceed 10 ms; the H006 acceptance target is **not met by the baseline** under this load. The earlier single `stream-50-s200` row (825 control ops, 5430 ms wall) shows the same wide run-to-run variance. H022 records this as the measured baseline for later plans (e.g. H024/H026 changes may be compared against these reports using the same command).

## 6. Capacity units (handoff to H025/H028)

These are observed units from the tables above; they are order-of-magnitude planning inputs, not SLOs.

- **Per stored account (idle/setup):** admin-API fixture setup took ~1.1–1.4 s for 200 accounts, ~3.1–3.9 s for 1,000, and ~78–107 s for 10,000 (includes admin account creation, password hashing, and active-user login/corpus where applicable). Whole-invocation server max RSS grew from ~183–184 MiB at 200/1,000 stored accounts to ~317 MiB at 10,000 idle (~15 KiB per additional stored account across 1,000→10,000, dominated by setup/control state and allocator retention, not steady-state per-tenant memory). Readiness/admin reads scale with stored accounts: probe accounts p95 6.2 → 9.4 → 33.2 ms and readyz p95 9.9 → 15.4 → 42.4 ms at 200 → 1,000 → 10,000.
- **Per concurrent stream:** at 10 streams, 305–347 control ops / 900–1082 store ops / 34–50 replay batches per scenario, with whole-invocation server RSS ~359–439 MiB at 200/1,000 stored accounts (641–733 MiB at 10,000 stored accounts, where the 10k setup dominates the peak) and p95 completion 76–117 ms at 200 accounts. At 50 streams, 825–1026 control ops / 3804–5013 store ops / 112–166 replay batches per scenario, whole-invocation server RSS ~649–767 MiB, p95 completion ~816–1558 ms. At 200/1,000 stored accounts, moving 10 → 50 streams added roughly 221–357 MiB of sampled server max RSS (~5.5–8.9 MiB per additional concurrent stream at 1 GiB corpus), with store busy remaining 0; at 10,000 stored accounts the setup peak masks most of that increment. The 50-stream rows are the highest measured load point; no 100-stream claim is made because of the 64-connection cap.
- **H025 density input:** baseline default page cache 8 MiB × pool 4 = 32 MiB per open account-runtime connection set (H025 makes the cache configurable and estimates 32 accounts × 4 × 8 MiB = 1 GiB at defaults); measured whole-invocation RSS at 50 streams (~650–770 MiB) and 10 streams (~360–440 MiB) is consistent with runtime/cache plus corpus/setup peaks, and H025's real capacity reporter is the follow-up instrument for steady-state runtimes.
- **H028 backup/RPO input:** this note does not measure backup throughput/RPO at 1/10/50 GiB; H028 owns those rows. H022's deterministic 1 GiB corpus, 10k-account fixture, and host/profile metadata are the conventions to reuse.

## 7. References

- [H022 plan](../implementation/hosting/022-capacity-baseline-and-release-load-measurements.md), [H022 closure](../closure/hosting/022-status.md), [H030 closure](../closure/hosting/030-status.md).
- [H006 closure](../closure/hosting/006-status.md), [H007 closure](../closure/hosting/007-status.md), [H008 closure](../closure/hosting/008-status.md).
- [2026-12-11 capacity review](2026-12-11-multi-tenant-capacity-and-scaling.md) — its modelled envelopes are superseded for rows measured above; unmeasured envelope entries remain modelled and are not capacity evidence.
