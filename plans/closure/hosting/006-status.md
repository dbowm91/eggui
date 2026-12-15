# Hosting H006 — Capacity instrumentation and the load harness: closure record

Status: **conditionally closed** (reconciled 2026-12-14 with H022 evidence). The
registry, the route, the instrumentation, the harness metadata and the release
baseline measurements are implemented and pass their gates. Item 3 was measured
by [H022](../../research/2026-12-14-capacity-baseline.md) and **does not meet its
target** (scrape overhead far above 1% / 10 ms on the frozen baseline); items 4
and 5 are now met by the H022 reports and research note. The 100-stream row is
unmeasured because the shipped baseline HTTP connection limit is 64; see the
H022 note. No unmeasured number is quoted as measured.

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
| 3. A scrape during a 50-stream run adds <1% duration and <10 ms | **measured, target not met (2026-12-14)** — [H022 baseline](../../research/2026-12-14-capacity-baseline.md) ran two off/on pairs with the frozen release baseline: scrape p95 was 218.9 ms and 1,291.9 ms (p50 11.8 and 38.2 ms), wall duration changed +2.56% and +8.85%, with 0 scrape failures; see §5 of the note. The target is not met on the baseline. |
| 4. The harness reproduces `stream-10` and `stream-50` and writes a report | **met (H022)** — release reports exist for stream-10 and stream-50 at 200, 1,000 and 10,000 stored accounts (and replay-10/50, crud, probe, idle), recording profile, host metadata, stored/active counts, topology/backends, corpus and scenario percentiles. `stream-100` is recorded unmeasured in the note because the frozen baseline's 64-connection limit aborts the 100-client run. |
| 5. The baseline report replaces the research note's modelled envelopes with measured ones | **met for measured rows (H022)** — [the 2026-12-14 baseline note](../../research/2026-12-14-capacity-baseline.md) supersedes the modelled envelopes with measured values and exact commands, and lists every unmeasured row with its reason; the 2026-12-11 note remains a historical modelled document. |
| 6. The owner's data directory, providers file and keys are never read by the harness | **met** — the harness refuses a data directory it did not create and writes only under `target/bench-*`; every smoke run used its own scratch directory. |

## Exact commands and results

```sh
cargo test -p eggui-core --lib metrics                     # 9 passed
cargo test -p eggui-server --bin eggui -- --test-threads=4 metrics   # 6 passed
cargo test -p eggui-bench                                  # 7 passed
cargo test -p eggui-server -- --test-threads=4 client_api_contract permissions  # 7 passed
cargo test -p eggui-store -- --test-threads=4                # 426 passed, 0 failed
cargo fmt --all -- --check                                 # clean
cargo clippy --workspace --all-targets -- -D warnings      # clean
```

## H022 reconciliation (2026-12-14)

The measurement gaps this record left open are now documented in
[2026-12-14-capacity-baseline.md](../../research/2026-12-14-capacity-baseline.md) and
[022-status.md](022-status.md). The harness gained stored/active account
separation, run metadata, probe and router/Postgres/S3 modes, corpus metadata and
scrape-overhead mode; the frozen baseline server is commit
`32a590c93c43ff8c830d3432746abc0ca155f143` and the raw reports remain under
the ignored `target/bench-baseline-reports/` directories. Item 3 remains a
measured miss (not a pass); the 100-stream row is explicitly unmeasured.

## Known risks and what this record does not claim

- **No number in this record is a measurement of capacity.** The measured numbers
  live in the H022 research note; this record keeps only test counts and links.
- A metric family left at zero is a family whose producer path no test drives
  (`eggui_scheduler_due_total`).
- The scrape is process-local, so two nodes report two windows until H011.

## Handoff

H007 consumes `eggui_store_conn_opens_total` and `eggui_store_op_duration_ms`;
H008 consumes `eggui_sse_replay_batches_total`; H009 needs a before/after on
`eggui_scheduler_tick_duration_ms`, which requires a fixture H009 must add.
The route must be added to a scrape configuration by an operator, not by a plan.
