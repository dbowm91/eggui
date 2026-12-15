# H025 — implementation status: content-node capacity reporting, runtime density, and admission bounds

Status: **closed** (2026-12-15). Implementation commit `9af838b` (integrated on the hosting branch; test-only reporter gate in `868b0a5`). Integrated formatting, warnings-denied workspace clippy, focused H025 tests, the full server suite, SQLite/Postgres control suites and the live S3 blob tests pass. No control or content schema migration changed; control schema remains 9.

Related: [H025 plan](../../implementation/hosting/025-content-node-capacity-reporting-runtime-density-and-eviction.md), [hosting roadmap](../../subsystems/hosting-roadmap.md), [active planning registry](../../registry.md), [deployment guide](../../../docs/hosting-deployment.md), and the [H022 capacity baseline](../../research/2026-12-14-capacity-baseline.md).

## What landed

- **Real capacity reporting.** A node process now reports its live open-runtime count and live node-wide SSE stream count through heartbeat, `GET /api/v1/readyz`, the router node view and the admin node list, alongside effective runtimes/streams capacities. `capacity::NodeStreamLimiter` and `NodeCapacityReporter` replace the zero-reporting placeholder.
- **Hard runtime admission with safe eviction.** `AccountRegistry` accepts an explicit limit and admits at most that many open or reserved runtimes per node process. An idle unpinned LRU runtime may be evicted; a pinned runtime is never evicted. When every slot is pinned, a new account receives HTTP 503 `node_capacity_reached` without leaking a runtime or slot. Existing accounts, active runs and cancels keep working; failed/cancelled opens release their reservation.
- **Hard node-wide stream admission.** At most `EGGUI_NODE_MAX_STREAMS` live run-event streams exist per node process; the permit and `SseStreamGuard` live for the response lifetime and release on completion, cancellation, error or client drop. At capacity a new stream receives HTTP 503 `stream_capacity_reached` before any per-account lease is consumed; the existing per-account SSE cap and its `rate_limited` (429) refusal are unchanged.
- **Router/placement behavior.** The router no longer pre-refuses on a soft node-capacity heartbeat, and `explain_placement` no longer reports transient runtime/stream usage as `node_full`; the owning node makes the admission decision and its typed refusal passes through the router.
- **Configuration and store cache.** `EGGUI_MAX_OPEN_ACCOUNTS` defaults to 32 (valid 1..=256); `EGGUI_NODE_MAX_STREAMS` defaults to 256 (valid 1..=4096); `EGGUI_STORE_CACHE_KIB` defaults to 8192 KiB (valid 512..=65536) and is applied as a bounded negative SQLite `cache_size` pragma per connection; invalid/out-of-range values fall back safely with a warning. `doctor` reports effective values and the page-cache estimate `max_open_accounts × store_pool_size × store_cache_kib` without paths or secrets.

## Requirements-to-evidence

| Acceptance item | Evidence |
|---|---|
| 1. Heartbeat/readyz/router/admin show real open-runtime and live stream counts plus capacities | `capacity::tests::capacity_reporter_reads_open_runtimes_and_live_node_streams`, `node_agent::tests::heartbeat_updates_usage_and_preserves_registered_capacity`, `tests::run_events_holds_node_capacity_until_response_drop`; full server suite passes. |
| 2. Low runtime limit never exceeds the bound; pinned full node returns 503 `node_capacity_reached`; existing accounts/cancels work; failures release slots | `accounts::registry::tests::concurrent_distinct_opens_never_exceed_the_configured_bound`, `one_account_opens_once_under_concurrent_callers`, `pinned_runtime_refuses_new_account_but_keeps_existing_account_available`, `failed_open_releases_its_reserved_slot`, `a_closed_account_opens_again`, and `auth::tests::runtime_capacity_is_a_typed_503_after_login` (runtime limit 1; reporter test also uses limit 2). |
| 3. Low node stream limit admits exactly the limit; next gets 503 `stream_capacity_reached` without an account lease; release on end/error/disconnect; per-account 429 unchanged; ordinary API reads/cancels work at capacity | `capacity::tests::stream_limit_is_atomic_and_permits_release_on_drop` (limit 1), `tests::run_events_holds_node_capacity_until_response_drop` (limit 1: first stream 200, second 503 `stream_capacity_reached`, drop releases), plus router/two-node/rate-limit tests. |
| 4. `sse_streams` gauge and reported active-stream count stay correct for the whole response lifetime | `run_events_holds_node_capacity_until_response_drop` asserts the gauge and limiter count while the response is open, after refusal, and after response drop. |
| 5. Router removes blanket `NodeFull` pre-refusal; placement no longer reports transient `node_full`; routing/move/drain/token/ownership tests pass | `placement_admin::tests::transient_node_usage_does_not_make_a_placement_unplaceable`, `node_agent::tests::guard_*`, `two_node::*`, and router tests pass in the full server suite. |
| 6. Three environment settings validate/fall back safely; SQLite uses the configured bounded cache pragma; `doctor` reports effective values and memory estimate | `capacity::tests::capacity_settings_default_validate_and_fall_back` (defaults 32/256, boundaries 1/256 and 1/4096, malformed fallback), store tests `the_store_cache_setting_has_bounded_defaults_and_parsing` and `an_explicit_cache_setting_reaches_the_sqlite_pragma`, and `local_ops::tests::doctor_reports_the_runtime_bound_and_the_descriptor_budget`. |
| 7. No schema migration; fmt, clippy, focused filters and full server suite pass; closure records configurations, commands and unmeasured density | Met below; full default density was not exercised as a live 32-pinned-runtime/256-stream run, and that limit is recorded explicitly. |

## Configuration and exact limits tested

| Setting | Default | Valid range / fallback | Tested values |
|---|---:|---|---|
| `EGGUI_MAX_OPEN_ACCOUNTS` | 32 | 1..=256; invalid falls back to 32 | Parser: defaults, 1, 256, malformed/out-of-range fallback. Live/focused registry/auth gates: limits 1 and 2. |
| `EGGUI_NODE_MAX_STREAMS` | 256 | 1..=4096; invalid falls back to 256 | Parser: defaults, 1, 4096, malformed/out-of-range fallback. Live stream gate: limit 1; reporter test: limit 2. |
| `EGGUI_STORE_CACHE_KIB` | 8192 KiB | 512..=65536; invalid falls back to 8192 | Store parser test covers defaults/bounds/fallback; explicit-value test asserts the pragma receives the configured value. |
| `EGGUI_STORE_POOL` (existing) | 4 | clamped 1..=16 | Repeated in pool tests; default page-cache estimate uses 4. |

At the defaults, the reported page-cache estimate is 32 runtimes × 4 connections × 8,192 KiB = **1 GiB** (plus per-runtime overhead). The [H022 baseline](../../research/2026-12-14-capacity-baseline.md) measured whole-invocation server RSS of about 360–440 MiB at 10 streams (200/1,000 stored accounts), about 641–733 MiB at 10 streams with the 10k fixture peak, and about 649–767 MiB at 50 streams; those are whole-invocation maxima including setup and corpus upload, not steady-state runtime/cache measurements.

## Exact commands and results

Focused H025 worktree gates (commit `9af838b`):

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed. |
| `cargo test -p eggui-server --bin eggui -- accounts::registry --test-threads=1` | 5 passed. |
| `cargo test -p eggui-server --bin eggui -- capacity::tests --test-threads=1` | 3 passed. |
| `cargo test -p eggui-server --bin eggui -- auth::tests::runtime_capacity_is_a_typed_503_after_login --test-threads=1` | 1 passed. |
| `cargo test -p eggui-server --bin eggui -- run_events_holds_node_capacity_until_response_drop -- --test-threads=1` | 1 passed. |
| `cargo test -p eggui-server --bin eggui -- node_agent --test-threads=1` | 7 passed. |
| `cargo test -p eggui-server --bin eggui -- router::tests --test-threads=1` | 16 passed. |
| `cargo test -p eggui-server --bin eggui -- placement_admin --test-threads=1` | 5 passed. |
| `cargo test -p eggui-server --bin eggui -- two_node --test-threads=1` | 4 passed. |
| `cargo test -p eggui-store --lib pool -- --test-threads=1` | 9 passed. |

Integrated-branch validation (2026-12-15, from `/Users/davidbowman/projects/eggui`):

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed after moving the test-only `NoCapacity` reporter behind `#[cfg(test)]` in `868b0a5`. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,525 passed, 0 failed, 10 ignored** (342.98 s), including the H025 capacity, registry, stream-lifetime, placement, router and two-node tests above. |
| `cargo test -p eggui-control --lib` | 65 passed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 65 passed. |
| `cargo test -p eggui-store --lib` | 428 passed, 1 failed: the known pre-existing load-sensitive retrieval p95 guard (29.3 ms vs 15 ms under shared-host load); all pool/cache tests passed. |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | 52 passed, 0 failed. |

## Migration impact

None. No files under `crates/eggui-control/migrations` or `crates/eggui-store/migrations` changed for H025; control schema remains 9 and content schema is unchanged. Configuration is additive environment only; no route/DTO or bundle-format change.

## Not measured and remaining risks

- **Full default density was not exercised live:** no run pinned 32 open runtimes or opened 256 concurrent node streams. Those limits are verified by parser/unit/low-limit end-to-end tests, not a production-size load test.
- **Memory estimate is arithmetic:** 32 × 4 × 8 MiB = 1 GiB page cache ignores allocator/runtime overhead and does not include an active benchmark corpus; steady-state RSS at the default density is unmeasured. The H022 baseline is whole-invocation and includes setup and corpus upload.
- **Eviction policy details:** unlockable/busy runtime eviction, filesystem latency during database open, and fairness under a sustained pinned-account churn were not separately benchmarked; the tests cover slot accounting, pinned refusal and release semantics.
- **H022's connection cap:** the HTTP layer still defaults to 64 connections (`eggserve-server`), independent of the 256 node stream limit; 100-stream load remains unmeasured for that reason.
- **Router capacity behavior changed intentionally:** a stale heartbeat no longer pre-refuses; clients receive the node's typed 503 only when admission actually refuses.

## Recommendation

**Closed.** All seven acceptance items are met by implementation and tests on the integrated branch, with no schema change; the unmeasured full-default-density footprint and live-host memory are recorded as measurement limits rather than hidden.
