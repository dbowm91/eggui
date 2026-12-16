# Hosting H030 — H022 corrective: process-accurate control metrics and documented scope

Status: **closed** (2026-12-15; [closure record](../../closure/hosting/030-status.md)). Corrective to [H022](022-capacity-baseline-and-release-load-measurements.md), drafted from the 2026-12-15 read-only review of `a4e5097..4875a9d` at HEAD `4875a9d`. The review found that the two router-topology report rows attribute only the content-node process's control-operation counters to the router topology, and that the research note calls the eight-family counter "total control operations" without stating its scope. The single-node rows are unaffected because one process holds both roles.

Repository baseline: `4875a9d` (branch `feat/reconcile-agent-web-memory-20261122`, with the pre-existing owner closure assets left untouched).

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md). Applicable ADRs:
[ADR-0045](../../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md) (single-node and router topology),
[ADR-0046](../../adrs/ADR-0046-control-plane-storage.md) (SQLite and Postgres control planes),
[ADR-0048](../../adrs/ADR-0048-content-plane-high-availability-criteria.md) and
[ADR-0049](../../adrs/ADR-0049-content-plane-ha.md) (capacity evidence must be measured and labelled). No new ADR: no schema, placement, route or public metrics contract moves.

Primary class: capacity measurement, metric-scope accuracy and evidence reconciliation.

## 1. Objective

H022 delivered the bounded metric families, the harness modes and the named-host baseline. The review of `4875a9d` found two evidence defects in that delivery:

- In router topology the bench scrapes `/api/v1/admin/metrics` from the router's public base, which the router proxies to the content node. The router process has its own control store and metrics registry, so its session, placement, node, rate-charge and username reads are absent from the reported totals.
- `eggui_control_ops_total{op}` counts a closed set of eight operation families. The research note and closure records call the resulting figures "Total control operations" and "control operations per request" without distinguishing counted from uncounted control calls such as `session_epoch`, settings or audit reads.

This plan makes the metric's scope explicit in code, report metadata and prose, and adds a safe router-process collection path so router-topology rows can report per-process and summed counts. It changes no product route, schema, auth rule, placement rule or backup format.

## 2. Readiness and dependencies

- **HARD:** Hosting H022 is conditionally closed with its implementation and baseline present; this plan is the corrective pass for the evidence defects. H023 and H024 are closed or conditionally closed and consume the metric; H026 also consumes it; H028 and H029 do not block.
- **INTERFACE:** `crates/eggui-bench/src/main.rs` (metrics scrape, report schema, router launch), `crates/eggui-core/src/metrics.rs` (family help/test), `crates/eggui-control/src/backend.rs` (observer sites and operation enum usage), `crates/eggui-server/src/router.rs` and `main.rs` (router role startup and metrics route), `plans/research/2026-12-14-capacity-baseline.md`, and the H022/H024/H026 closure records.
- **OPERATIONAL:** the router-topology rows need the existing Postgres and optional local MinIO services; no secret is placed in an argument, report or log. Re-running the two router rows is sufficient; the full 27-row matrix is not repeated.

## 3. Inspected current-state evidence

Every item below is read from `4875a9d`.

**F1 — Router-topology totals are content-node-only.** In router topology the bench sets `final_base = router_base` (`crates/eggui-bench/src/main.rs:2008`), constructs the admin client at that base (`:2016-2017`), and scrapes `metrics_before`/`metrics_after` there (`:2029-2031`, `:2063-2065`). The router serves only `/api/v1/healthz` and `/api/v1/readyz` locally and forwards the fallback, including `/api/v1/admin/metrics`, to the owned node (`crates/eggui-server/src/router.rs:248-250`, `:308-360`). The router process itself reads control state for placement and node lookup (`router.rs:195-199`), readiness (`:260`), login username lookup (`:473`) and address rate charging (`:348-359`, skipped at baseline when `PeerAddr` is absent). None of those calls reaches the scraped content-node registry. The research note reports `router-pg-s3-stream-10-s200` as 442 control ops and `router-pg-probe-200` as 396 without identifying the process scope (`plans/research/2026-12-14-capacity-baseline.md:75-79`).

**F2 — "Total control operations" is an eight-family subset.** `eggui_control_ops_total` is incremented only through `record_control_operation` (`crates/eggui-control/src/backend.rs:116`), with sites grouped as the eight closed operations: account read, session lookup, session touch, permissions read, rate charge, node read, placement read and work queue (`backend.rs:211-448`, `:548-763`, `:1139`, `:1253-1792`). Request-path and admin control methods outside that mapping are not counted, for example `session_epoch` (`backend.rs:1114-1119`, called by `session_cache.rs:113` and `authorization_cache.rs:158`), `server_setting` (`backend.rs:652`, used at `admin.rs:580` and `rate_limit.rs:130`), `list_audit` (`backend.rs:775`, used at `admin.rs:545`) and `account_quota` (`backend.rs:1085`, used at `quotas.rs:55`). The research note calls the number "Total control operations" (`plans/research/2026-12-14-capacity-baseline.md:66`) and the H022 acceptance table calls it "control operations" (`plans/closure/hosting/022-status.md:23-26`); the H024 and H026 before/after tables compare the same counted subset. The eight-family minimum matches the H022 plan's example enum, so the reduction evidence within that definition is valid; the claim that the number is the installation's total control work is not.

## 4. Why H022's gates missed these defects

- The metrics tests assert family presence, help/type, closed label cardinality and absence of identifiers; they do not compare the counter with the control backend's public methods or with a second process.
- The bench tests parse the report and check router topology origin sharing (`router_topology_uses_one_shared_public_origin_for_both_roles`), not which process produced `metrics_before`/`metrics_after`. The router topology starts two processes with no scrape of the router registry.
- The research note and closure prose were written from the single-node rows and carried the same "total control operations" wording into the topology rows. No gate reads or validates evidence prose.

## 5. Invariants and non-goals

- **Counters stay bounded and identifier-free.** No account, node, session, username or token label is added; existing families and label sets remain.
- **Measurements remain measured.** Every row keeps its provenance; unmeasured or per-process-only figures are labelled, never synthesized into a total.
- **No public metrics exposure is introduced.** Any router-local collection added here is opt-in, loopback-only and disabled by default, so a public router does not gain an unauthenticated metrics surface.
- **No product behavior change.** No schema, route, CLI default, rate rule, placement rule or backup format changes; single-node report fields remain backwards-readable.
- **Non-goals:** making the eight-family counter cover every control method (that would change an existing metric's meaning and cardinality), rerunning the whole 27-row matrix, changing the frozen baseline binary, or changing H024/H026's measured cache/pagination results.

## 6. Expected changes

### 6.1 State the counted-family scope in code, report and evidence

Keep the eight-family counter semantics but make them explicit:

- Update `eggui_control_ops_total`'s help/documentation and the metrics exposition test so it describes the instrumented closed families rather than implying every control call.
- Add additive report metadata to the bench report, for example `control_ops_scope: "eight_closed_families"` and per-process source information (`control_ops_by_process`), while keeping existing fields populated so old readers still parse. Tests assert the additive fields and backward-readable schema.
- Correct the research note, H022 closure and any H024/H026 sentences that call these values "total control operations": state that they are counted operations for the eight instrumented families, and that router-topology rows currently or previously reflected the content-node process only. Keep the historical numbers as historical observations with the corrected scope; do not rewrite them as new measurements.

### 6.2 Collect the router process's counters safely

Expose the router role's existing in-process bounded registry through an **opt-in loopback-only** diagnostics listener (for example `EGGUI_ROUTER_METRICS_ADDR`, unset by default, accepting only a loopback bind). The listener serves the same bounded metrics text, opens no account database and has no identifiers or secrets. A non-loopback address is refused at startup. The public router listener and its forwarded `/api/v1/admin/metrics` behavior are unchanged; the normal admin route remains session-gated at the node. The bench router launch supplies a loopback address, scrapes both processes before and after the scenario, and records content-node, router-process and summed control operations separately with a deterministic field layout. If this listener is rejected as an interface/security change, the stop condition below applies and the plan is limited to the 6.1 scope/label correction with router-side operations recorded as unmeasured.

### 6.3 Re-measure only the router topology rows

When 6.2 lands, rerun the two existing router topology commands using the existing private backend files and update the research note and H022 closure with the measured per-process content, router and summed figures. Label the commands, backend/service use and host caveats exactly as before. Do not rerun or synthesize single-node rows; H024/H026's single-node before/after comparison remains valid under the documented eight-family definition.

## 7. Work packages

1. **Metric help and report schema scope.** Update the metric documentation/help and exposition tests; add additive scope/process fields to the bench report and its backwards-readable schema tests. Gate: `cargo test -p eggui-core --lib metrics` and `cargo test -p eggui-bench`.
2. **Loopback router metrics collection.** Add the opt-in loopback-only listener (or record the owner/security refusal that triggers the stop condition), wire the bench router launch and dual-process scrape, and test that non-loopback binds are refused and that no router metric contains identifiers. Gate: router metrics unit test, bench router-topology report test, and an end-to-end router-topology dry run.
3. **Evidence reconciliation.** Correct the research note, H022 closure, and H024/H026 references to the counted families and process scope; if 6.2 landed, replace the two router rows' figures with measured per-process and summed values and record the exact commands.
4. **Broad gates and closure.** Run the focused suites, formatting, clippy and the affected server router tests; write the closure record under `plans/closure/hosting/030-status.md` and reconcile H022's closure and registry/roadmap statuses.

## 8. Crash, cancel and concurrency semantics

The metrics listener is read-only and never blocks request paths or opens a database. Scraping both processes before and after a scenario remains a snapshot of counters; if a scrape fails, the row is marked failed/unmeasured rather than silently using one process. Scrubbed or refused backend configuration is reported without secrets. No new durable state or background task is added.

## 9. Migration and compatibility

No schema change (control schema stays 9), no route change on the public listener, no new required environment variable and no change to metric family names or label sets. The only new configuration is the optional loopback diagnostics bind; unset preserves current behavior. Report schema additions are additive and old readers continue to work.

## 10. Tests and verification commands

- `cargo test -p eggui-core --lib metrics`
- `cargo test -p eggui-bench`
- `cargo test -p eggui-server --bin eggui -- router --test-threads=4` (and focused metrics/router tests)
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- If 6.2 lands, the two router topology commands from the H022 closure using the private mode-600 backend files, with reports written only under ignored `target/`; verify no secret appears in report, stdout/stderr or logs.

## 11. Acceptance

1. `eggui_control_ops_total` help/docs, bench report and evidence prose state the eight-family counted scope; no record calls a counted subset an installation total.
2. Router-topology reports identify the process producing each metric; when the loopback listener lands, they carry measured content-node, router-process and summed counts, or explicitly record router-process counts as unmeasured with the stop reason.
3. The existing metric cardinality/no-identifier tests and report backwards-readability tests pass; non-loopback metrics binds are refused.
4. H022's closure record, the research note and the H024/H026 scope references are reconciled, and the plan's closure record records exact commands and results.
5. No schema, public route, auth rule, placement rule or backup-format change.

## 12. Stop conditions

Stop and re-scope if: exposing router metrics requires a public or unauthenticated route, an ADR or an interface change the owner has not authorized; a loopback listener would be reachable through the public listener or would require opening account data; or re-running the router rows would require altering the frozen baseline binary or a secret-bearing configuration. In that case, record router-process control operations as unmeasured, complete the label/prose scope correction only, and do not claim summed topology totals.

## 13. Closure evidence and handoff

Closure evidence lives in `plans/closure/hosting/030-status.md` with the works-to-evidence matrix, exact commands/results, report paths under ignored `target/`, secrets-absence check, and either measured dual-process rows or the recorded stop reason. Handoff: H024/H026 keep their existing measurements under the explicit eight-family scope; H028/H029 consume the corrected note. No product behavior changes beyond the opt-in diagnostics listener.
