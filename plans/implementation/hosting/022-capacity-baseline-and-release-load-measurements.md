# Hosting H022 — Capacity baseline and release load measurements

Status: **conditionally closed** (2026-12-15; [closure record](../../closure/hosting/022-status.md)). The bounded metrics, harness and named-host release matrix are implemented and the research note records exact commands and results. The `stream-100` row is unmeasured because the frozen baseline's shipped HTTP connection cap is 64, and H006's scrape-overhead target was measured and missed; see the closure record for the explicit conditions. H030 closed the metric-scope/process evidence correction: the counted counter covers the eight instrumented families only (not installation totals), and both router-topology rows were re-measured with separate content-node and router-process scrapes.

Repository baseline: `1255777` (branch `feat/reconcile-agent-web-memory-20261122`) plus the uncommitted H018–H021 working tree (2026-12-14). The owner's closure screenshot edits under `plans/closure/**` are not part of this line.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md). Applicable ADRs: [ADR-0045](../../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md) (single-node/router topology), [ADR-0046](../../adrs/ADR-0046-control-plane-storage.md) (SQLite and Postgres control planes), [ADR-0047](../../adrs/ADR-0047-attachment-object-storage.md) (local and S3 attachment backends), and [ADR-0048](../../adrs/ADR-0048-content-plane-high-availability-criteria.md) / [ADR-0049](../../adrs/ADR-0049-content-plane-ha.md) (capacity evidence must be measured before any content-plane decision). No new ADR is required for measurement and instrumentation.

Primary class: capacity measurement, benchmark harness, and metrics completeness.

## 1. Objective

Replace the modelled envelopes in [the 2026-12-11 capacity review](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md) with measured, reproducible release-profile numbers for the shipped request paths. The existing harness can start one server, create up to 1,000 accounts through the admin API, and run four scenarios, but no capacity report exists: H006 left three of six items unmet, H007 left the p95/open-per-operation/`stream-50` busy count unmeasured, and H008 left p95 first-event latency unmeasured while two named metric families were never added. Later plans H023–H029 need a baseline that states per-host CPU, memory, storage, profile, topology, corpus size, and workload so capacity and regression claims are comparable rather than extrapolated.

## 2. Readiness and dependencies

- **HARD:** H006, H007 and H008 are **conditionally closed** (2026-12-11); their recorded unmet items are measurement gaps only, and this plan is the explicit discharge path for those conditions, following the H017/H016 corrective precedent. No other H006–H008 condition is open. H018–H021 are **closed** (2026-12-14) in the working tree, and ADR-0045–ADR-0049 are accepted.
- **INTERFACE:** `crates/eggui-bench/src/main.rs` (scenarios, CLI, report schema, scratch ownership); `crates/eggui-core/src/metrics.rs` (closed-label registry and exposition); `crates/eggui-server/src/main.rs` (admin metrics route, server startup); `crates/eggui-control/src` (control operation boundaries); `crates/eggui-store/src/pool.rs` and `lib.rs` (store pool and pragma profile).
- **SOFT:** H023–H029 consume the baseline and may add their own focused measurements; H022's core matrix must be run on the final topology of a consumer plan when that plan makes a capacity claim. H025 (runtime density) and H028 (backup/RPO) use the host and corpus conventions established here.
- **OPERATIONAL:** A release build on one named host with recorded CPU, RAM, OS, storage type, and free space; scratch directories only (the harness refuses any data directory it did not create); local Postgres and MinIO rows run when those services are configured, and every skipped row is recorded as unmeasured with the reason.

## 3. Inspected current-state evidence

Every item below is read from the current tree.

**F1 — No measured capacity baseline exists.** H006's closure marks item 3 (scrape overhead during a 50-stream run) "not measured", item 4 (reproduce `stream-10`/`stream-50` and write reports) "partly met" with only smoke runs, and item 5 (replace the research note's modelled envelopes with measured ones) "not met". H007's closure marks the 95% opens-per-operation target "not measured", p95 "not measured", and the `stream-50` busy count "not measured"; it also states no separate busy-retry counter exists. H008's closure marks p95 first-event latency "not measured" and records that two of three named metric families were absent. The research note explicitly labels its envelopes modelled (`plans/research/2026-12-11-multi-tenant-capacity-and-scaling.md:4-5, 98-99`).

**F2 — The harness is single-node and setup-heavy.** `crates/eggui-bench/src/main.rs:261-267` caps `--accounts` at 1,000 and `--streams` at 256. `run_benchmark` starts one `eggui serve` process with a cleared environment (`:637-760`), creates every account sequentially through `POST /api/v1/admin/accounts` (`:812-842`), logs in every created user, creates a conversation per user, and then runs `idle|stream|replay|crud`. The report (`:100-120`) records scenario, account/stream counts, wall duration, first-event/inter-event/completion percentiles, peak RSS, and before/after metric text, but not build profile, host facts, corpus size/compressibility, stored versus active accounts, setup duration, control backend, attachment backend, topology, or readiness/admin probe latency.

**F3 — Missing named metric families.** `crates/eggui-core/src/metrics.rs` exposes the H006 closed-label families (store operations/commits/connections, account runtime opens/duration, scheduler ticks, active runs, SSE streams and replay batches, provider duration). The H008 named families `eggui_events_appended_total` and `eggui_event_flush_ms` are not registered, and there is no control-operation counter to measure control calls per request. H007 also lacks a SQLite busy counter in the store error path.

**F4 — Topology and backend rows are absent.** There is no harness mode for the documented router → content-node topology, Postgres control store, or S3 attachment backend, and no readiness/admin probe scenario. The server does expose `/api/v1/readyz` and the session-gated admin metrics route (`main.rs:2679`), and the control and attachment backends are selectable through existing configuration, so the gap is harness coverage rather than missing product capability.

## 4. Invariants and explicit non-goals

- **No modelled number is presented as measured.** Every number in the baseline note names the host, profile, topology, backend, account count, stream count, corpus size, and exact command. Values from debug runs are labelled debug and never used as capacity claims.
- **Owner data is never read.** The harness continues to create and verify its own `target/bench-*` scratch marker and refuses any non-owned data directory, providers file, or key. Secrets (DSN passwords, S3 credentials, session cookies) never appear in reports, logs, or the research note.
- **Scratch starts pristine.** Each run refuses a scratch control plane that already contains non-bootstrap accounts; measured scenario timing excludes fixture creation, which is reported separately.
- **No product behavior change.** Instrumentation is additive and bounded by closed label enums; no schema change, no new route, no change to store SQL, durability pragmas, control semantics, auth, placement, or backup format.
- **No optimization in this plan.** H022 measures current behavior; performance changes belong to H023–H029. The only harness work is what is necessary to produce fair, bounded, repeatable measurements.
- **Non-goals:** automatic failover, content-store migration, WAL shipping, CDN/presigned delivery, changing SLOs or rate-limit defaults, and adding unbounded labels such as account IDs, usernames, session IDs, node IDs, or raw paths to metrics.

## 5. Expected changes

### 5.1 Close the missing metric families

Add closed-label families, with the same atomic/registry rules as H006:

- `eggui_events_appended_total` (count of emitted generation events persisted) and `eggui_event_flush_ms` (histogram of coalescing flush duration), matching the names H008 promised; instrument the append and flush paths without changing coalescing behavior.
- A bounded control-operation family, for example `eggui_control_ops_total{op}` with a closed operation enum for session lookup, account read, permissions read, placement read, rate charge, session touch, node read, and work-queue operations. Instrument at the control call boundary so the report can show calls per request and H024 can prove a reduction. No account, node, session, or username labels.
- A store busy counter, for example `eggui_store_busy_total`, incremented when SQLite returns busy/locked and the operation waits or fails. This gives H007's `stream-50` busy count a real measurement without adding a retry loop.
- Update `every_family_renders_with_its_help_and_type` and the label-set bound tests to the new fixed family count; assert that 2,000 increments add no new label series and that no family exposes identifiers or content.

### 5.2 Extend the harness without weakening isolation

Keep the existing scenarios and report fields, and make the following additive capabilities available:

- **Stored versus active accounts.** Support up to 10,000 stored fixture accounts while logging in and creating conversations only for the active users a scenario needs (for example, one per stream or a bounded CRUD pool). Fixture creation may use bounded concurrent admin API calls; record `setup_ms` separately and never include it in scenario latency. Preserve the existing semantics when the old `--accounts` flag is used.
- **Run metadata.** Record build profile (release/debug, with debug labelled non-capacity), target triple if available, CPU model/cores, RAM, OS, storage type, free space, `--accounts`/stored/active counts, `--streams`, corpus bytes and compressibility, control backend (sqlite/postgres), attachment backend (local/s3), topology (single/router), and `setup_ms`. Pass only an explicit allowlist of non-secret configuration; supply DSN/S3 configuration from a private scratch file as the existing control/S3 configuration expects, and redact it from the report and logs.
- **Topologies and backends.** Add a router → content-node mode using a shared control plane and the existing router binary role, plus selection of the existing Postgres control and S3 attachment backends where configured. The single-node SQLite/local row remains the default. Do not add a second server launch mechanism outside the product binary.
- **Probe scenario.** Add a scenario that samples `GET /api/v1/readyz` and bounded admin list routes at a fixed request rate against the stored-account fixture, reporting request latency percentiles and HTTP failure counts. Keep `/api/v1/admin/metrics` out of the timed request loop except for the H006 scrape-overhead check.
- **Corpus generation.** Generate or load a deterministic account corpus at requested sizes (at minimum 1 GiB for stream/replay/open measurements; larger corpora are owned by H028) and record exact bytes and how they were generated. The corpus must be reproducible and must not copy owner data.

Report-schema additions are additive/optional so existing reports remain readable; update `report-schema` and its tests. Failure-mode and stream timing remain as shipped.

### 5.3 Run the baseline matrix and publish the evidence note

Run the matrix on one named host, using release for every capacity claim:

- **Core row:** single node, SQLite control, local attachments; 200, 1,000 and 10,000 stored accounts; `idle`, `crud`, `probe` and `stream` at 10, 50 and 100 concurrent streams; `replay` at 10 and 50; 1 GiB corpus where a scenario opens/streams/replays account content. Record failures, HTTP errors, SQLite busy count, RSS, and CPU where available.
- **Shared-control/topology row:** Postgres control with the router → content-node path, using the same scenario sizes that fit the host; local MinIO/S3 attachment reads with a bucket-backed account. Run when the configured services are reachable; if a service is unavailable, mark the row unmeasured with the reason and do not infer its numbers.
- **H006 scrape check:** measure the latency/probe delta of scraping `/api/v1/admin/metrics` during a 50-stream run against the same run without the scrape, including the <1% duration and <10 ms acceptance target from H006.
- **H007/H008 checks:** record store opens versus operations (opens per operation), current p95 for `crud`/`stream`/`replay`, `stream-50` busy count, and current p95 first-event latency. Where a pre-change comparison cannot be reproduced without reverting later code (for example the pre-H008 build), state that the historical regression item cannot be proved retroactively and record the current value as the new baseline instead of inventing a before number.

Write `plans/research/2026-12-14-capacity-baseline.md` with: the exact commands; host and profile; a measured matrix table; the observed control calls per request from the new metric; measured limits and the highest tested point without invariant violation; explicit gaps/unmeasured rows; and a short "capacity unit" section describing the measured per-stream and per-stored-account costs used by H025/H028. Keep raw JSON reports under `target/bench-*` or copy a sanitized, bounded transcript into the closure directory if needed; do not commit large raw artifacts.

### 5.4 Reconcile conditional closure records

Update `plans/closure/hosting/006-status.md`, `007-status.md` and `008-status.md` to point at H022's evidence. Mark an item met only when the plan's own gate measures it; for retroactive items that cannot be reconstructed, record the limitation and leave the original conditional status or update the wording truthfully rather than declaring a pre-change comparison proved. Update the roadmap and registry entries for H022 and the reconciled records only after the evidence exists.

## 6. Work packages

1. **Metrics completeness.** Owner: `crates/eggui-core/src/metrics.rs`, store/control/server instrumentation sites, metrics tests. Add the closed families in `5.1, wire event append/flush, control operation, and busy counters, and update bounded-label/exposition tests. Gate: new families render with help/type, label cardinality stays fixed, no account/secret text appears in a scrape.
2. **Harness metadata and fixture model.** Owner: `crates/eggui-bench`. Add run metadata, stored/active account separation (bounded concurrent fixture setup with setup timing), probe scenario, corpus metadata, and report-schema updates/tests. Gate: `cargo test -p eggui-bench` passes; `report-schema` validates old and new reports; scratch ownership refusals still pass; a 10,000-stored-account `idle`/`probe` run completes without logging in all stored accounts.
3. **Topology/backend rows.** Owner: `crates/eggui-bench` and existing server configuration surfaces. Add router→node mode and Postgres/S3 selection without embedding secrets in arguments/output; test the launch and refusal paths. Gate: a router→node run targets the router endpoint and routes one request through to a node; secrets are absent from report, stdout/stderr, and logs; skipped backend rows are reported, not fabricated.
4. **Baseline matrix.** Owner: operator/implementer with the host. Build release server/bench binaries, run the core matrix and available shared-control/topology rows, collect exact commands/results, and write the research note. Gate: every claimed row has a report and each unmeasured row has a reason; H006 scrape-overhead measurement is recorded; event/control/busy metrics are visible in before/after scrapes.
5. **Closure-record reconciliation.** Owner: plans. Update H006/H007/H008 closure wording truthfully, update roadmap/registry statuses and links, and hand the measured baseline to H023–H029. Gate: no closure record claims an unmeasured or non-reproducible before/after number.

## 7. Crash, cancel, error and concurrency semantics

- **Harness crash/failure:** scratch directories are owned by the harness; a failed run leaves its report/log in `target/bench-*` only, never touches owner data, and a subsequent run uses a fresh scratch path. Fixture creation failure aborts before measuring and never reports a partial matrix row as complete.
- **Concurrent fixture creation:** bounded in-flight admin calls; the server remains authoritative for account creation, Argon2 costs, and per-account directories. Setup time is measured separately.
- **Stream cancellation and errors:** each scenario records request failures and premature closures; a cancelled/failed stream must release leases and stream slots exactly as production does. The report must not hide refused or timed-out requests inside a lower percentile sample count.
- **Metrics concurrency:** counters/gauges remain atomic; histograms use the existing bounded implementation. A scrape during load is read-only and never blocks request paths or opens a database.

## 8. Migration and compatibility

No schema or migration change. Existing metrics routes retain their format and permission; new families are additive and closed-label. Existing harness scenarios/options continue to work; report additions are additive so prior reports remain valid. Configuration files and scratch isolation are unchanged; no persisted harness state exists. The research note supersedes the modelled envelopes as the measured reference, while preserving the old note's historical text and explicitly labelling its models.

## 9. Focused and broad tests and verification commands

Focused gates are the metrics/exposition tests and `cargo test -p eggui-bench`. Broad gates, from `/Users/davidbowman/projects/eggui`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-core --lib metrics
cargo test -p eggui-bench
cargo test -p eggui-server --bin eggui -- --test-threads=4 metrics
cargo test -p eggui-store --lib pool::
cargo test -p eggui-store --lib
```

A release run is a measurement, not a unit test; record commands in the research note, for example:

```sh
cargo build --release -p eggui-server --bin eggui
cargo build --release -p eggui-bench --bin eggui-bench
./target/release/eggui-bench idle --accounts 200
./target/release/eggui-bench stream --accounts 200 --streams 50
./target/release/eggui-bench probe --accounts 10000
```

The exact flag spelling for new harness options is fixed by WP2 and recorded with the results; no command in this plan is claimed as executed.

## 10. Documentation

- `plans/research/2026-12-14-capacity-baseline.md`: the measured baseline and explicit unmeasured rows.
- `docs/hosting-deployment.md`: metrics families and the release-profile measurement procedure; note that debug numbers are not capacity claims and list the required host metadata.
- `plans/closure/hosting/006-status.md`, `007-status.md`, `008-status.md`: reconciled evidence links and remaining limitations.
- `plans/subsystems/hosting-roadmap.md` and `plans/registry.md`: H022 status and the capacity baseline link.

## 11. Acceptance

1. The closed-label metric families for event append/flush, control operations, and store busy are exposed through the existing admin metrics route, with bounded cardinality and no identifiers or secrets; tests pass.
2. The harness supports 10,000 stored accounts without logging in all of them, records profile/host/backend/topology/corpus/setup metadata, supports a readiness/admin probe scenario, and keeps scratch isolation and secret redaction.
3. The core release matrix runs to completion on a named host and the research note records exact commands, measured values, and every unmeasured row with a reason; the old modelled envelopes are explicitly superseded for measured rows.
4. H006's scrape-overhead check, H007's opens/operation and busy measurements, and H008's current first-event p95 are either measured or explicitly recorded as not measurable retroactively; the three closure records no longer claim unmeasured numbers.
5. No product behavior, schema, route, auth rule, placement rule, or backup format changes; `cargo fmt --all -- --check`, clippy with warnings denied, the focused tests, and the relevant server/store suites pass.

## 12. Stop conditions

Stop and re-scope if: measuring requires reading or modifying owner data; the harness cannot create a 10,000-account fixture without bypassing product auth/control invariants; adding a metric would require an unbounded label or expose account-identifying data; the host/services cannot provide a required row and no other host is authorized (record it unmeasured rather than fabricate); a measurement changes product behavior or durability because of test hooks; or the work drifts from measurement into optimization owned by H023–H029.

## 13. Closure evidence and handoff

Closure evidence: `plans/closure/hosting/022-status.md` with a requirements-to-evidence matrix, exact commands and results, host/profile details, report/transcript references, migration impact (none), known risks/limits, and a `closed | conditionally closed | blocked | corrective pass required` recommendation. The research note is the durable artifact; closure must state which rows ran and which did not.

Handoff: H023 uses the effective-client and request-path baseline to prove its security/rate changes; H024 compares control calls per request against H022's measured value; H025 uses the measured host memory/runtime data to justify density defaults; H026 measures readiness/admin before/after; H028 owns the larger backup/RPO measurements. H022 does not change production behavior and does not claim any capacity number itself until the matrix has run.
