# H006 — Capacity instrumentation and the load harness

Status: **ready** (2026-12-11). Planning only; no code, route, schema or web change is
implemented. Baseline `a8d7a8d`; the owner's uncommitted screenshot files under
`plans/closure/**/screenshots` are preserved.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: none. No external dependency, no stored-data change and no protocol change.
Research: [2026-12-11 multi-tenant capacity](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md).

Primary class: observability and capacity.

## 1. Objective

Make capacity measurable before any behaviour changes. Add a bounded, in-process
metrics registry with fixed label sets and an administrator-only Prometheus text
route, instrument the store, the account registry, the worker ticks and the stream
paths, and add a load harness that creates accounts, drives concurrent runs against a
mock provider, replays finished runs and reports p50/p95/p99. Every later plan in the
scale line is judged against numbers this plan produces.

## 2. Readiness and dependencies

- **Hard:** none. The code is closed and the route is additive.
- **Soft:** H007–H015 consume the metric names in §5; this plan freezes them first.
- **Operational:** a scratch data directory for the harness; no access to the owner's
  data directory or provider keys.

## 3. Inspected current-state evidence

- The router exposes `/api/v1/healthz` and `/api/v1/readyz` only
  (`main.rs:1583`); `readyz` reports control schema, account count and migration
  state (`main.rs:6910-6938`). There is no metrics route and no counter registry.
- Diagnostics are tracing events (`main.rs:1268`, `:1409`) with no aggregation and
  no scrape surface.
- `Store::call` is the single database seam (`lib.rs:16974-16986`); 347 call sites
  run through it. It is the natural place for operation timing without touching every
  query.
- `AppState` is built once (`main.rs:671-1004`) and cloned per request; a shared
  `Arc<Metrics>` fits the existing shape.
- `scripts/` holds `import-pet.mjs` and `package-smoke.sh`; there is no load or
  performance harness. The `retrieval_p95` store test is a unit-level bound, not a
  concurrent load run.
- The capacity figures in the research note are modelled from these paths and are
  explicitly not measured.

## 4. Invariants and non-goals

- **Bounded cardinality.** Labels come from closed sets only. No account id, run id,
  conversation id, model id, URL or prompt text ever becomes a label.
- **Administrator-only.** The route requires the existing administrator permission
  that guards `/api/v1/admin/*`; a non-administrator receives the ordinary forbidden
  response.
- **No request-path blocking.** Counters and histograms are atomics; observation never
  takes a lock a request holds, allocates a label map or awaits.
- **No new external dependency.** No `prometheus`, `metrics` or OpenTelemetry
  crate; fixed-bucket histograms are ~150 lines and are unit-tested.
- **Harness isolation.** The harness refuses to run against a data directory that
  contains accounts it did not create, and writes only under `target/bench-*`.
- **Non-goals:** alerting, dashboards, distributed tracing, per-account billing
  attribution, profiling, and any behaviour change to scheduling, storage or
  streaming.

## 5. Expected changes

**Registry.** A new `crates/eggui-server/src/metrics.rs` with `Counter` (u64
atomic), `Gauge` (i64 atomic) and `Histogram` (fixed buckets in milliseconds:
1, 2, 5, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10000, +Inf). A process-wide
`Arc<Metrics>` in `AppState`. Families:

| Name | Type | Labels |
|---|---|---|
| `eggui_store_ops_total` | counter | `op` (closed enum) |
| `eggui_store_op_duration_ms` | histogram | `op` |
| `eggui_store_conn_opens_total` | counter | none |
| `eggui_store_commit_duration_ms` | histogram | none |
| `eggui_store_pool_inflight` | gauge | none |
| `eggui_store_pool_wait_ms` | histogram | none |
| `eggui_account_runtime_open` | gauge | none |
| `eggui_account_runtime_opens_total` | counter | none |
| `eggui_account_runtime_open_duration_ms` | histogram | none |
| `eggui_scheduler_tick_duration_ms` | histogram | `loop` |
| `eggui_scheduler_accounts_visited_total` | counter | `loop` |
| `eggui_scheduler_due_total` | counter | `loop` |
| `eggui_runs_active` | gauge | none |
| `eggui_sse_streams` | gauge | none |
| `eggui_sse_replay_batches_total` | counter | none |
| `eggui_provider_request_duration_ms` | histogram | `outcome` (closed enum) |

**Instrumentation.** `Store::call_op(op, f)` takes a `&'static str` from a closed
`StoreOp` enum; the existing `call` delegates with `StoreOp::Other`. The hot
methods (event append, run read, `events_after`, conversation list, message insert,
attachment metadata) pass their own value; the rest stay `Other`. The account
registry times open and eviction. A blocking gauge wraps `spawn_blocking`.

**Route.** `GET /api/v1/admin/metrics` returns `text/plain; version=0.0.4` with
`# HELP`/`# TYPE` lines and cumulative bucket counts. It reads atomics only and
never opens a database.

**Harness.** A new workspace member `crates/eggui-bench` (no product dependency on
it) with four scenarios: `idle` (N accounts, no runs, measures tick cost),
`stream` (N accounts × M concurrent runs), `replay` (open `/runs/{id}/events`
after completion) and `crud` (conversation and message churn). It embeds a mock
OpenAI-compatible provider with configurable chunk interval, chunk count and failure
mode, drives the real HTTP API with a cookie jar, and writes a JSON report:
scenario, account count, stream count, duration, p50/p95/p99 of first event, event
interval and run completion, peak RSS, and the metric scrape before and after.

**Docs.** `architecture/runtime-and-http.md` gains the metrics route; the harness
usage is documented in `docs/local-operations.md` as a development tool, not a
production endpoint.

## 6. Work packages

1. **Registry and unit tests.** Counter, gauge, histogram bucket math and rendering;
   a test that the rendered text parses as Prometheus exposition format.
2. **Store and pool instrumentation.** `StoreOp`, `call_op`, open and commit
   timing, inflight gauge; a test that a labelled call increments only its own family.
3. **Registry, scheduler and stream instrumentation.** Account open, tick, active
   runs and SSE gauges at the existing spawn and stream sites.
4. **Admin route and authorization.** Route, content type, admin check, and the
   forbidden path for a non-administrator; a test that the route opens no database.
5. **Harness crate.** Mock provider, admin login, account creation, conversation and
   run driving, SSE consumption, replay, report writer, cleanup.
6. **Baseline report.** Run `idle`, `stream-10`, `stream-50`, `replay-500` and
   `crud` on this host, store the report and the exact commands in the closure
   record, and correct the research note's modelled figures if they disagree.

## 7. Crash, cancel and concurrency semantics

Metrics are process-local and lossy: a restart resets every counter, and the harness
records its window boundaries so two runs are comparable. Observation never changes a
run's outcome; a scrape during a stream reads atomics only. The harness stops runs with
the ordinary cancel route, waits for `Interrupted`/`Cancelled` terminals, and
deletes only the accounts it created, matched by the harness prefix in the username.
A harness crash leaves `target/bench-*` behind and touches nothing else.

## 8. Migration and compatibility

No schema change, no stored-data change and no protocol change. The route is
additive under `/api/v1/admin`; the client contract gains one route. Metrics names
are versioned by the `eggui_` prefix and are frozen by this plan so later plans can
reference them.

## 9. Tests and verification

Focused: histogram math; exposition parsing; label cardinality (a test enumerates
every family and fails above 64 distinct label sets); admin-only access; no-database
scrape; harness smoke (3 accounts × 2 streams) in CI.

`@sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 metrics
cargo test -p eggui-bench
cargo build --release -p eggui-server
`@

The release build is required for the baseline; a debug build is not a capacity
measurement and the report must name the profile.

## 10. Acceptance

1. `GET /api/v1/admin/metrics` returns every family in §5 in Prometheus text; a
   non-administrator is refused.
2. A test fails if any family exceeds 64 label sets or gains a label that is not in
   the closed enum.
3. Scraping during a 50-stream run adds less than 1% to run duration and less than
   10 ms to the scrape.
4. The harness reproduces `stream-10` and `stream-50` on this host and writes a
   report naming the profile, commit, host, account count, stream count and p50/p95/p99
   for first event, event interval and completion.
5. The baseline report replaces the research note's modelled envelopes with measured
   ones, or states precisely why the model could not be tested.
6. The owner's data directory, providers file and API keys are never read by the
   harness.

## 11. Stop conditions

Stop and re-scope if: a proposed label cannot come from a closed set; the scrape
needs a database read; instrumentation changes a run outcome or exceeds the 1%
overhead budget; the harness cannot create accounts without touching owner data; or
the release build cannot be produced on this host.

## 12. Closure evidence and handoff

The closure record names the metric families, the route, the cardinality test, the
overhead measurement, the baseline report path and the full gate output. H007, H008,
H009 and H010 cite the baseline; H011 and H012 consume the same metric names. The
record states what remains unmeasured: provider latency, WAL checkpoint behaviour,
MCP child-process cost and backup time.
