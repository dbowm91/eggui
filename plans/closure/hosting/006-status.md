# Hosting H006 — Capacity instrumentation and the load harness: closure record

Status: **conditionally closed** (2026-12-11). The registry, the route and the
instrumentation are implemented and covered by passing tests. **Three of the six
acceptance items are not met**, because no capacity run was made on this host:
there is no measured before/after number, so no later plan may quote one.

Plan: [006](../../implementation/hosting/006-capacity-instrumentation-and-load-harness.md).
Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: none. No schema, no protocol and no external dependency.

## Implementation commits on this branch

| Commit | Subject |
|---|---|
| `fe7c9dd` | feat(metrics): a bounded metric registry with closed label sets (H006) |
| `845a861` | feat(store): record operation, commit and connection metrics (H006) |
| `9707c33` | feat(metrics): an administrator-only Prometheus scrape and account gauges (H006) |
| `daf9ac3` | feat(metrics): worker-loop, run, stream and provider instrumentation (H006) |
| `49f571d` | Add isolated capacity benchmark harness |

## What changed

| Area | Change |
|---|---|
| Registry | `crates/eggui-core/src/metrics.rs`: `Counter`, `Gauge`, `CounterVec<L>`, `Histogram`, `HistogramVec<L>` over atomics, and the 16 families of plan §5. A label type is an enum, so a family cannot gain a series. It lives in `eggui-core` because `eggui-store` records the store families and cannot depend on the server. |
| Store | `Store::call_op(op, f)` times one operation under a closed `StoreOp`; `call` delegates as `StoreOp::Other`. 162 write commits go through `commit_timed`, which records the fsync cost of one write. |
| Registry runtime | `AccountRegistry` records open duration, the open counter and the `open` gauge on open, close and insert. |
| Route | `GET /api/v1/admin/metrics` returns `text/plain; version=0.0.4` from atomics only. It requires `server.read`. The route contract is now **301 method+path pairs over 240 paths**. |
| Loops and streams | `account_states_timed(loop)` records tick duration and accounts visited per loop; `ActiveRunGuard` and `SseStreamGuard` move `eggui_runs_active` and `eggui_sse_streams`; the provider drain records an outcome in {success, error, cancelled}. |
| Harness | `crates/eggui-bench`: an embedded mock OpenAI-compatible SSE provider, four scenarios (`idle`, `stream`, `replay`, `crud`), and a JSON report. It is not a dependency of any product crate. |

## Requirements-to-evidence matrix

| Plan §10 | Status and evidence |
|---|---|
| 1. The route returns every family in §5; a non-administrator is refused | **met** — `metrics_scrape_needs_the_operator_permission` and `metrics_scrape_is_prometheus_text_and_opens_no_database` pass; the latter also asserts the body names no account, session or username. `every_family_renders_with_its_help_and_type` covers all 16 families. |
| 2. A test fails above 64 label sets or on a label outside the closed enum | **met** — `labels_stay_inside_the_closed_set_and_never_grow_the_scrape` asserts ≤64 per family and that 2,000 increments add no exposition line; `every_label_index_matches_its_position_in_all` rejects a duplicate label. |
| 3. A scrape during a 50-stream run adds <1% duration and <10 ms | **not measured** — no 50-stream run was made on this host. |
| 4. The harness reproduces `stream-10` and `stream-50` and writes a report | **partly met** — the harness builds, its 7 tests pass, and all four scenarios were smoke-run against a real server on scratch data, writing a report. No `stream-10`/`stream-50` capacity numbers were recorded. |
| 5. The baseline report replaces the research note's modelled envelopes with measured ones | **not met** — the review's envelopes remain labelled modelled in [the research note](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md). |
| 6. The owner's data directory, providers file and keys are never read by the harness | **met** — the harness refuses a data directory it did not create and writes only under `target/bench-*`; every smoke run used its own scratch directory. |

## Exact commands and results

`@sh
cargo test -p eggui-core --lib metrics                     # 9 passed
cargo test -p eggui-server --bin eggui -- --test-threads=4 metrics   # 6 passed
cargo test -p eggui-benchl                                # no such package
cargo test -p eggui-bench                                  # 7 passed
cargo test -p eggui-server -- --test-threads=4 client_api_contract permissions  # 7 passed
cargo test -p eggui-store -- --test-threads=4                # 426 passed, 0 failed
cargo fmt --all -- --check                                 # clean
cargo clippy --workspace --all-targets -- -D warnings      # clean
`@

## Known risks and what this record does not claim

- **No number in this record is a measurement of capacity.** The only measured
  facts are test counts and that the scenarios ran.
- A metric family left at zero is a family whose producer path no test drives
  (`eggui_scheduler_due_total`).
- The scrape is process-local, so two nodes report two windows until H011.

## Handoff

H007 consumes `eggui_store_conn_opens_total` and `eggui_store_op_duration_ms`;
H008 consumes `eggui_sse_replay_batches_total`; H009 needs a before/after on
`eggui_scheduler_tick_duration_ms`, which requires a fixture H009 must add.
The route must be added to a scrape configuration by an operator, not by a plan.
