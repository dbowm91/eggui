# H024 — implementation status: control-plane hot-path caches and pools

Status: **closed** (2026-12-15; implementation commit `0cc2542` integrated). The implementation, functional gates and integrated validation pass. The H022 baseline and the integrated-branch post-change sample are recorded below: probe control operations per request fell by 24.7–27.8% and admin/readiness p95 improved at 200, 1,000 and 10,000 stored accounts; crud control operations halved and completion p95 was flat-to-improved within shared-host noise. No performance claim is made for rows not measured.

Related: [H024 plan](../../implementation/hosting/024-control-plane-hot-path-authorization-caches-and-pools.md), [H030 closure](030-status.md), [hosting roadmap](../../subsystems/hosting-roadmap.md), [active planning registry](../../registry.md), [deployment guide](../../../docs/hosting-deployment.md), and [ADR-0046](../../adrs/ADR-0046-control-plane-storage.md).

Implementation was developed in the `h024` worktree on top of `32a590c` and integrated as `0cc2542`; the record was updated after integrated validation on 2026-12-15. No control/content schema or migration changed.

## What landed

- Authorization state and permission caching is bounded and invalidated on local writes; the existing 30-second session-revocation bound and fail-closed behavior for expired/uncached entries remain intact.
- Router placement/node reads are cached only within the 2-second window; node ownership/generation is still checked fresh at the node before account access.
- Rate charging is a single atomic statement on SQLite and Postgres, preserving refill, refusal, burst, and remaining-token semantics.
- SQLite control connections are reused in a bounded pool (default 4); Postgres pool size is configurable through `EGGUI_CONTROL_POOL_SIZE` (default 8, 1–32). Both use a five-second acquisition timeout.
- Session-touch writes use a bounded, coalescing write-behind queue (256 pending writes); dropped or process-lost touches can only shorten idle lifetime and cannot revive revoked/expired sessions.
- Deployment documentation covers pool sizing, cache/revocation windows, touch behavior, and the rate outcome timestamp marker.

Implementation files: `crates/eggui-control/src/backend.rs`, `contract.rs`, `lib.rs`, `postgres/limits.rs`, `postgres/mod.rs`, `postgres/roles_audit.rs`, `role_audit.rs`, `crates/eggui-server/src/admin.rs`, `auth.rs`, `main.rs`, `router.rs`, new `authorization_cache.rs`, new `session_touch.rs`, and `docs/hosting-deployment.md`.

## Acceptance evidence

| Requirement | Result | Evidence / limit |
| --- | --- | --- |
| Reduce repeated authenticated-path control work without regressing measured p95 | **Pass** | Auth/session tests cover cache behavior and invalidation. In the measured integrated sample below, probe control operations fell from 544→393, 546→397 and 550→414 at 200/1,000/10,000 stored accounts (6.04/6.07/6.11 → 4.37/4.41/4.60 ops/request); `permissions_read` fell to 0 and `account_read` dropped on probe rows, and route p95 improved. Crud control ops halved (44→22); crud-200 completion p95 was 50.2 vs 49.5 ms in one pair and 34.1 vs 43.9 ms in a repeat, and crud-10000 fell 47.3→36.9 ms — flat-to-improved within shared-host noise, with no measured regression. |
| Preserve invalidation, outage behavior, and the 30-second revocation bound | **Pass** | Auth/session-cache suites pass; cached authorization remains TTL-bounded and expired/uncached reads fail closed. |
| Keep router caching within 2 seconds and retain fresh placement fencing | **Pass** | Router, node-agent, and two-node suites pass; the node still performs the ownership/generation guard. |
| Atomic equivalent rate charging on both backends | **Pass** | SQLite and configured Postgres control suites pass (63 tests each), including rate contract/concurrency coverage. |
| Bounded pools, configurable Postgres sizing, cancellation/panic safety, and deployment guidance | **Pass** | Control tests pass on SQLite and Postgres; workspace clippy passes; guide documents defaults, bounds, timeout, and aggregate sizing. |
| Non-blocking bounded touch write-behind with safe drops | **Pass** | Full server suite passes; touch queue is bounded and only updates timestamps, so it cannot restore revoked or expired state. |
| No schema/migration, route/DTO, placement, or content-format change | **Pass** | No migration/schema or route/DTO/content-format files changed; placement remains freshly fenced at the node. |

## Validation run

Commands run from the H024 worktree:

`cargo fmt --all -- --check`

`cargo clippy --workspace --all-targets -- -D warnings`

Focused server suites: `cargo test --quiet -p eggui-server --bin eggui -- --test-threads=4 auth` (37 passed); same command with `session_cache` (7), `router` (22), `two_node` (4), `node_agent` (7), and `rate_limit` (12).

`cargo test -p eggui-control --lib` (63 passed).

`EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` (63 passed).

`cargo test -p eggui-server --bin eggui -- --test-threads=4` completed successfully: **1,491 passed, 0 failed, 10 ignored** (563.94 s). Local Postgres connectivity was also checked (`SELECT 1` returned `1`).

When the worktree record was prepared, H022's comparative control-operation count and p95 evidence had **not been run**. The integrated post-change sample below was added on 2026-12-15; it is a baseline-versus-integrated comparison, not an old-tree negative proof.

## Integrated validation and H022 comparison (2026-12-15)

Integrated commit `0cc2542`; root branch validation from `/Users/davidbowman/projects/eggui`:

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed. |
| `cargo test -p eggui-control --lib` | 65 passed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 65 passed. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,525 passed, 0 failed, 10 ignored** (342.98 s). |
| `cargo test -p eggui-store --lib` | 428 passed, 1 known load-sensitive retrieval p95 failure; no H024 test failed. |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | 52 passed, 0 failed. |
| Web gates (`generate:client-api-types`, `check:client-api-types`, `check`, `build`, Node 22 `test`) | Passed; 143 files / 1,330 tests passed under Node 22. |

Before rows are H022 frozen-baseline release rows (`target/bench-baseline-bin/eggui`, sha256 `5303ac64…`, bench sha256 `59450fba…`). After rows used the integrated release server built from the current branch (sha256 `605ee77741db26b4b465afcd5861665cb01f557f862d47dc9911771e54ee29f5`) and the same bench binary, same host (Apple M4 Pro, 14 cores, 24 GiB RAM, macOS 26.6.2), single-node SQLite/local, 90 probe requests at 10 rps (probe) or 2 active accounts (crud). Host load was about 5.0 at the start of the sample. The after rows are the integrated H023–H027 branch, so they show the combined result and cannot isolate H024's share; H024's own tests separately prove cache hits, invalidation and atomic charging. After-row RSS is not claimed because the baseline monitor sidecar's path filter did not match the integrated binary.

| Row | Counted control ops, eight families (before → after) | Ops/request (before → after) | p95 (before → after) |
|---|---:|---:|---|
| probe-200 | 544 → 393 | 6.04 → 4.37 (−27.8%) | accounts 6.2 → 1.29 ms; nodes 6.5 → 1.13 ms; readyz 9.9 → 1.29 ms |
| probe-1000 | 546 → 397 | 6.07 → 4.41 (−27.4%) | accounts 9.4 → 1.74 ms; nodes 13.0 → 1.09 ms; readyz 15.4 → 1.86 ms |
| probe-10000 | 550 → 414 | 6.11 → 4.60 (−24.7%) | accounts 33.2 → 3.26 ms; nodes 8.6 → 1.09 ms; readyz 42.4 → 3.48 ms |
| crud-200 run 1 | 44 → 22 | — | completion 49.5 → 50.2 ms; first-event 13.0 → 10.9 ms |
| crud-200 repeat | 44 → 22 | — | completion 43.9 → 34.1 ms; first-event 8.3 → 2.4 ms |
| crud-10000 | 44 → 22 | — | completion 47.3 → 36.9 ms; first-event 18.9 → 4.47 ms |

The before and after columns count only the eight instrumented families in `eggui_control_ops_total`; they are not installation totals. The single-node before and after rows are content-node process counts; H030 records the metric-scope correction and the separate dual-process router-topology rows. Raw reports remain in the ignored `target/bench-baseline-reports/` and `target/bench-integrated-reports/` directories. Probe control-operation breakdown confirmed the expected cache effect: `permissions_read` went from 61 to 0 on all three probe rows, and `account_read` fell from 151→61, 153→65 and 152→82. Rate charging remained one charge per request (152 per row). Crud control operations halved because account and permission reads dropped to 0 while rate charges stayed at 22. No row reported a store busy event or HTTP/probe failure.

## Rate timestamp-marker risk

The atomic charge stores successful outcomes with `updated_at_ms = now_ms`; refusals use `now_ms - 1`, except `i64::MIN`, which uses `i64::MIN + 1`. This makes returned timestamp equality a one-statement outcome tag; it does not change token or refill state. A consumer that treats `updated_at_ms` as an exact refusal-attempt timestamp would be wrong. A search of production control/server code found no current cleanup/reader of that column; the router diagnostic reads only `tokens_milli`. H023 plans a future cleanup using both `updated_at_ms` and `refilled_at_ms` with a conservative eight-day full-refill horizon. That future consumer must preserve the marker caveat; the denial skew is at most one millisecond and must not be used as an exact event time.

## Known risks and handoff

- The post-change comparison is a single integrated-branch sample (plus one crud-200 repeat) under shared-host load; it measures the combined H023–H027 result, not the isolated H024 delta. The 50-stream after-row and per-path causal attribution were not measured. No capacity number in this record is a service objective.
- Caches are process-local and bounded; aggregate memory scales with node/process count. Revocation remains bounded by 30 seconds; placement cache remains at most 2 seconds and does not replace the fresh node guard.
- Pool capacity is per process, so operators must size the total across server roles and Postgres poolers. Acquisition can fail after five seconds under saturation.
- A full touch queue or process crash can lose pending touches, which can only cause earlier idle expiry.
- Future consumers of rate `updated_at_ms`, especially H023 cleanup, must account for the denial marker and not treat it as an exact refusal timestamp.

## Recommendation

**Closed.** Functional implementation, integrated validation gates and the H022 before/after control-call and p95 comparison are recorded, with no schema migration. The comparison is integrated-branch evidence rather than isolated H024 attribution, and the shared-host/no-RSS caveats above remain explicit.
