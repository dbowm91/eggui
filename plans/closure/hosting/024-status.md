# H024 — implementation status: control-plane hot-path caches and pools

Status: **conditionally closed** (2026-12-14). The implementation and functional gates are complete; the H022 before/after control-call and p95 measurements required by acceptance item 1 were not run. No performance improvement is claimed, and H024 remains conditional on recording those measurements.

Related: [H024 plan](../../implementation/hosting/024-control-plane-hot-path-authorization-caches-and-pools.md), [hosting roadmap](../../subsystems/hosting-roadmap.md), [active planning registry](../../registry.md), [deployment guide](../../../docs/hosting-deployment.md), and [ADR-0046](../../adrs/ADR-0046-control-plane-storage.md).

Implementation was validated in the `h024` worktree on top of `32a590c`; no commit had been made when this record was prepared. No control/content schema or migration changed.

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
| Reduce repeated authenticated-path control work without regressing measured p95 | **Partial** | Functional cache behavior is covered by auth/session tests; H022 before/after control calls per request and p95 were not measured. This is the outstanding condition. |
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

H022's comparative control-operation count and p95 evidence, including the requested old-tree negative comparison, were **not run**. These results are intentionally not inferred from unit tests or compile-time instrumentation.

## Rate timestamp-marker risk

The atomic charge stores successful outcomes with `updated_at_ms = now_ms`; refusals use `now_ms - 1`, except `i64::MIN`, which uses `i64::MIN + 1`. This makes returned timestamp equality a one-statement outcome tag; it does not change token or refill state. A consumer that treats `updated_at_ms` as an exact refusal-attempt timestamp would be wrong. A search of production control/server code found no current cleanup/reader of that column; the router diagnostic reads only `tokens_milli`. H023 plans a future cleanup using both `updated_at_ms` and `refilled_at_ms` with a conservative eight-day full-refill horizon. That future consumer must preserve the marker caveat; the denial skew is at most one millisecond and must not be used as an exact event time.

## Known risks and handoff

- H022 comparison data is missing, so no measured hot-path improvement or capacity claim is made. Complete and attach those measurements before treating H024 as unconditionally closed.
- Caches are process-local and bounded; aggregate memory scales with node/process count. Revocation remains bounded by 30 seconds; placement cache remains at most 2 seconds and does not replace the fresh node guard.
- Pool capacity is per process, so operators must size the total across server roles and Postgres poolers. Acquisition can fail after five seconds under saturation.
- A full touch queue or process crash can lose pending touches, which can only cause earlier idle expiry.
- Future consumers of rate `updated_at_ms`, especially H023 cleanup, must account for the denial marker and not treat it as an exact refusal timestamp.

## Recommendation

**Conditionally closed.** Functional implementation and validation gates pass with no schema migration. H022's before/after control-call and p95 measurements remain the explicit unmet acceptance item; keep the performance condition open and do not claim a measured gain.
