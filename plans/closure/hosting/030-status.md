# H030 — implementation status: process-accurate control metrics and documented scope

Status: **closed** (2026-12-15; no commit). The metric scope, report schema, opt-in router diagnostics listener and both router-topology re-measurements are complete. H022's metric-scope/process evidence defect is discharged; H022 itself remains conditionally closed for the unrelated `stream-100` unmeasured row and the measured H006 scrape-overhead miss.

Related: [H030 plan](../../implementation/hosting/030-h022-corrective-router-process-control-metrics-and-scope.md), [H022 closure](022-status.md), [capacity baseline note](../../research/2026-12-14-capacity-baseline.md), [H024 closure](024-status.md), [H026 closure](026-status.md), [H031 closure](031-status.md), [H032 closure](032-status.md), [H033 closure](033-status.md), [hosting roadmap](../../subsystems/hosting-roadmap.md), [deployment guide](../../../docs/hosting-deployment.md).

## What landed

- **Explicit counted scope.** `eggui_control_ops_total` help/docs and the bench report state that the counter covers the eight closed instrumented families (`account_read`, `session_lookup`, `session_touch`, `permissions_read`, `rate_charge`, `node_read`, `placement_read`, `work_queue`) only. `session_epoch`, settings, audit and quota reads are outside the counter; no record describes these values as an installation total.
- **Additive report metadata.** The bench report now carries `control_ops_scope: "eight_closed_families"`, `control_ops_by_process` with `content_node` and `router` entries (`measured`, `before`, `after`), and `control_ops_summed` only when both processes are measured and addition does not overflow. Existing report fields remain backward-readable; the schema and parser tests cover single-node and router layouts.
- **Opt-in loopback router metrics listener.** `EGGUI_ROUTER_METRICS_ADDR` is unset by default. When set, a router may bind a loopback IPv4/IPv6 address with a non-zero port and serves the same bounded, process-local metrics text; it opens no account database, adds no public route and leaves the public `/api/v1/admin/metrics` proxy behavior unchanged. Non-loopback addresses (including `0.0.0.0`, `[::]`, remote IPs, hostnames and port 0) are refused at startup.
- **Dual-process bench collection.** Router topology starts the content node and router from the same release tree, passes the loopback metrics address only to the router process, scrapes both processes before and after the scenario, and reports content-node, router-process and summed counted operations separately.
- **Evidence reconciliation.** The research note keeps the historical content-node-only rows as historical observations with corrected scope and adds the measured dual-process rows below. H022, H024 and H026 closure references use the counted eight-family wording; the deployment guide records the scope and diagnostics listener.

## Router-topology re-measurement

Commands (same release pair `target/release/eggui-bench` + `target/release/eggui` from the current tree; private mode-600 backend files under ignored `target/bench-config/`; no secret in arguments, reports or logs):

```sh
dropdb --if-exists eggui_bench && createdb eggui_bench
target/release/eggui-bench stream --stored-accounts 200 --active-accounts 10 --streams 10 \
  --topology router --control-backend postgres --attachment-backend s3 \
  --backend-config target/bench-config/postgres-s3.env
dropdb --if-exists eggui_bench && createdb eggui_bench
target/release/eggui-bench probe --stored-accounts 200 --probe-requests 90 --probe-rps 10 \
  --topology router --control-backend postgres \
  --backend-config target/bench-config/postgres.env
```

| Row | Setup ms | Wall ms | First p95 ms | Complete p95 ms | Content-node counted (before → after, Δ) | Router counted (before → after, Δ) | Summed counted (before → after, Δ) | Other measured values |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| `router-pg-s3-stream-10-s200` | 46,273.0 | 5,540.8 | 29.1 | 63.1 | 19 → 272 (253) | 4 → 114 (110) | 23 → 386 (363) | 1 GiB corpus: 43 requests, 0 failures, p50 124.4 ms / p95 127.3 ms / p99 128.0 ms; store ops 1,319, opens 264, busy 0; events/flushes 40/10, replay batches 40 |
| `router-pg-probe-200` | 25,954.4 | 8,905.1 | — | — | 20 → 294 (274) | 4 → 103 (99) | 24 → 397 (373) | 90/90 probe requests, 0 failures; p95 accounts 4.25 ms, nodes 5.91 ms, readyz 0.72 ms; store ops 455, opens 261, busy 0; 4.14 summed counted ops/request |

- Both rows report `control_ops_scope: "eight_closed_families"` and `measured: true` for both `content_node` and `router`; the summed values are arithmetic sums of the two measured deltas, not installed totals.
- Archived ignored reports: `target/bench-h030-reports/router-pg-s3-stream-10-s200.json` and `target/bench-h030-reports/router-pg-probe-200.json`. Both reports were checked for the configured S3 access and secret substrings: 0 credential occurrences. The backend config files are mode 600 and are not committed.
- The 363/373 counted operations are current integrated-branch observations and are not directly comparable to the historical frozen-baseline content-node-only rows (442/396). They replace the router-topology figures in the active evidence; the historical values remain labelled historical.

## Requirements-to-evidence

| Acceptance item | Evidence |
|---|---|
| 1. Eight-family counted scope in help, report and prose; no installation-total claim | `crates/eggui-core/src/metrics.rs` help and metrics test; `crates/eggui-bench/src/main.rs` `CONTROL_OPS_SCOPE`/schema tests; `docs/hosting-deployment.md`; research note §2–§3; reconciled H022/H024/H026 records and this closure. |
| 2. Router-topology reports identify the process and carry measured content-node/router/summed counts | Bench `router_topology_report_keeps_processes_separate_and_sums_measured_counts`, `router_topology_report_never_invents_an_unmeasured_or_overflowing_total` and `single_node_report_does_not_claim_a_router_process`; measured rows above with both processes `measured: true`; reports under `target/bench-h030-reports/`. |
| 3. Cardinality/no-identifier and backward-readability tests pass; non-loopback binds refused | `cargo test -p eggui-core --lib metrics` (9 passed); `cargo test -p eggui-bench` (21 passed); router tests include `router_metrics_address_is_opt_in_and_loopback_only` and `router_metrics_listener_refuses_non_loopback_and_serves_identifier_free_text`; report-schema/backwards tests in the bench suite. |
| 4. H022 closure, research note, H024/H026 scope references reconciled; closure records exact commands/results | Reconciled links and wording in [022](022-status.md), [024](024-status.md), [026](026-status.md), the research note and this record; commands/results above. |
| 5. No schema, public route, auth, placement or backup-format change | `git diff --exit-code -- crates/eggui-control/migrations crates/eggui-store/migrations` passed; no public route or auth/placement/backup-format file changed; only the opt-in loopback diagnostics listener was added. |

## Validation

| Command | Result |
|---|---|
| `cargo test -p eggui-core --lib metrics` | 9 passed, 0 failed. |
| `cargo test -p eggui-bench` | 21 passed, 0 failed. |
| `cargo test -p eggui-server --bin eggui -- router --test-threads=1` | 32 passed, 0 failed. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,550 passed, 0 failed, 10 ignored** (367.24 s). |
| `cargo test -p eggui-control --lib` | 67 passed, 0 failed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 67 passed, 0 failed. |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `git diff --check` | Passed. |
| `git diff --exit-code -- crates/eggui-control/migrations crates/eggui-store/migrations` | Passed; empty diff. |
| Archived H030 report credential scan | 2 reports checked, 0 credential substrings. |

## Limits and handoff

- Only the two router-topology rows were rerun; single-node matrix rows were not rerun or synthesized. The frozen baseline binary and historical before/after rows are unchanged.
- Metrics remain process-local snapshots; the launcher scrapes both roles before and after, and a failed scrape fails the row rather than using one process silently.
- H024/H026 measurements retain their existing single-node content-process scope; H028/H029 consume the corrected note. The independent corrective lines are complete: H031 and H033 are closed, and H032 is conditionally closed with its query-plan limitation recorded.

**Closed.** The H022 metric-scope/process defect and its acceptance items are discharged, with no schema, public route, auth, placement or backup-format change.
