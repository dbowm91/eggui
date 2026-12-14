# H025 — implementation status and validation evidence

Status: **implementation complete; closure pending validation** (2026-12-14). No schema or migration changed. The implementation is in the assigned `h025` worktree; it is not committed. Focused H025 gates pass, but the full server suite and warnings-denied clippy gates have not completed.

Related: [H025 plan](../../implementation/hosting/025-content-node-capacity-reporting-runtime-density-and-eviction.md), [hosting roadmap](../../subsystems/hosting-roadmap.md), [hosting guide](../../../docs/hosting-deployment.md).

## Implemented

- Node capacity configuration, real runtime/stream reporting, hard runtime admission with LRU eviction and typed refusal, process-wide SSE limiter and response-lifetime permits, typed HTTP mapping, router/admin capacity behavior, store cache sizing and doctor/operator reporting.
- The concurrent-open test accepts only the intended typed refusal when all slots are reserved and asserts the registry hard bound. The runtime-capacity HTTP test uses the expected cookie header and top-level API error envelope.
- No control/content schema changes.

## Store-pool investigation

The cache-size diff adds a bounded value parser and a `OnceLock` resolution of `EGGUI_STORE_CACHE_KIB`; each connection then receives one bounded negative-KiB `cache_size` pragma. `ConnectionPool::open` still clamps the requested size to 1..=16 and performs one finite open per slot; there is no retry loop in the changed path. The process that the root reported as busy is no longer present. The focused pool/cache filter and the specifically reported `widget_snapshots_export_import_format_four_and_legacy_rules` test both passed in isolation in 1.23 s and 2.57 s respectively.

## Validation run

| Command / gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass, exit 0. |
| `cargo test -p eggui-server --bin eggui -- accounts::registry --test-threads=1` | 5 passed. |
| `cargo test -p eggui-server --bin eggui -- capacity::tests --test-threads=1` | 3 passed. |
| `cargo test -p eggui-server --bin eggui -- auth::tests::runtime_capacity_is_a_typed_503_after_login --test-threads=1` | 1 passed. |
| `cargo test -p eggui-server --bin eggui -- run_events_holds_node_capacity_until_response_drop -- --test-threads=1` | 1 passed; live count/gauge held through response and released on drop. |
| `cargo test -p eggui-server --bin eggui -- node_agent --test-threads=1` | 7 passed. |
| `cargo test -p eggui-server --bin eggui -- router::tests --test-threads=1` | 16 passed. |
| `cargo test -p eggui-server --bin eggui -- placement_admin --test-threads=1` | 5 passed. |
| `cargo test -p eggui-server --bin eggui -- two_node --test-threads=1` | 4 passed. |
| `cargo test -p eggui-store --lib pool -- --test-threads=1` | 9 passed. |
| `cargo test -p eggui-store --lib widget_snapshots_export_import_format_four_and_legacy_rules -- --test-threads=1` | 1 passed (the test named in the root's report). |
| `cargo test -p eggui-store --lib` | 428 passed, 1 failed: existing load-sensitive `retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories`; selective p95 was 28.7 ms against a 15 ms threshold. This does not establish a cache-pool regression; the reported widget test passed separately. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | Timed out at 300 s while still progressing through general server tests; no complete pass/fail summary. No server test process from this run remained afterward. |
| `cargo clippy -p eggui-server -p eggui-store --all-targets -- -D warnings` | Not run; a root-owned baseline replay measurement was active, so further build/test load was avoided. |

## Remaining closure gates / risks

- Run warnings-denied clippy for the affected crates and complete the full server suite after the root baseline measurement releases the host.
- Re-evaluate the store p95 result under an unloaded host if required; only the isolated focused cache and reported widget tests are currently verified.
- H025 remains open and uncommitted until those broad gates are resolved.
