# Hosting H024 — Control-plane hot path, authorization caches, and configurable pools

Status: **closed** (2026-12-15; implementation commit `0cc2542`; [closure record](../../closure/hosting/024-status.md)). The implementation and integrated validation pass; the H022 baseline and integrated post-change probe/crud sample record fewer control operations per request and improved or flat p95 within shared-host noise. The after sample reflects the integrated H023–H027 branch, not isolated H024 attribution. Control-operation figures use H030's eight-family counted scope and are not installation totals; H030's dual-process router-topology rows are separate. No control or content schema change.

Repository baseline: `1255777` (branch `feat/reconcile-agent-web-memory-20261122`) plus the uncommitted H018–H021 working tree (2026-12-14). The owner's closure screenshot edits under `plans/closure/**` are not part of this line.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md). Applicable ADRs: [ADR-0046](../../adrs/ADR-0046-control-plane-storage.md) (shared control store, 30-second session revocation bound, shared buckets), [ADR-0045](../../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md) (node ownership/generation fencing), and [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md) (default-deny sessions). No new ADR: this plan stays within the accepted control-plane and revocation contract. Moving to an external cache, changing the revocation bound, or caching placement on a node without local fencing would require an ADR or a separate placement design.

Primary class: control-plane read/write reduction, authorization caching, connection pooling, and session-touch concurrency.

## 1. Objective

Reduce the control-plane work an authenticated request performs without weakening session revocation, account-disablement, role-change, or one-writer fencing. Today `require_session` reads the session, account row, permissions, placement, and account runtime on each request, charges a shared rate-bucket write transaction, and every 60 seconds awaits a session-touch write; the control SQLite backend opens a fresh connection per call, and the Postgres pool size is fixed at eight. This plan adds bounded, invalidation-safe caches for account state and permissions, combines router placement/node reads where safe, reduces the shared rate charge to one atomic statement per backend, makes control pools bounded and configurable, and moves session touch off the critical path with a bounded write-behind path.

## 2. Readiness and dependencies

- **HARD:** H011, H012 and H021 **closed** (2026-12-14; shared control contract, session cache, placement router, single account rate charge); H018–H020 closed for the control/work/attachment baselines. H023 is a **soft/coordination** dependency because it changes the same request/admission and rate-limit files; land H023 first or coordinate ownership, but H024 does not require H023's new behavior to compile.
- **INTERFACE:** `auth::require_session` and `RequestSecurity`/`AccountContext`; `session_cache::SessionCache` (30 s TTL, 5 s epoch poll, retry backoff); `node_agent::PlacementGuard::check`; `router::RouterState`/placement cache; `rate_limit::SharedLimits`; `eggui-control` `charge_rate_bucket`, `call`/connection open, Postgres pool options; H022's closed control-operation metric.
- **SOFT:** H022's measured control calls per request and p95 latencies provide the before/after reference; H025 changes capacity reporting on the router node read but does not change authorization semantics.
- **OPERATIONAL:** Local Postgres for the Postgres pool/rate/SQL contract rows; fake-clock/test control wrappers for caching and touch gates; no external cache or new service.

## 3. Inspected current-state evidence

Every item below is read from the current tree.

**F1 — The authenticated request path performs several control operations.** `auth::require_session` (`crates/eggui-server/src/auth.rs:484-611`) performs the session lookup through `state.sessions.lookup` (cached after the first lookup, with the H021 outage behavior), then `account_by_id`, then `check_account_request` (a shared rate-bucket write), then `permissions_for_account`, then the placement guard's `placement_for` read, then opens/retrieves the account runtime, and calls `touch_session`. `touch_session` (`:970-978`) awaits `control.touch_session` whenever 60 seconds have elapsed (`SESSION_TOUCH_INTERVAL_MS` at `:206`). The router separately resolves the session, charges the address bucket, reads/caches placement (2 s TTL, `router.rs:35, 147, 173-215`), and reads `node_by_id` on a proxy (`:362-380`). H021 removed the duplicate account charge and H023 removes the duplicate address charge, but the account/permission/placement reads and the rate write remain on the hot path.

**F2 — Authorization state is read fresh every request, while placement must stay fresh for fencing.** No account or permission cache exists beside `SessionCache`; `permissions_for_account` is called on every request even when the route only needs session state. `PlacementGuard::check` (`crates/eggui-server/src/node_agent.rs:250-290`) reads `placement_for` and compares the node id and forwarded generation before the account database opens; this fresh read is what makes the H012 one-writer invariant mechanical. `SessionCache` already has a bounded 4,096-entry cache, 30-second TTL and 5-second epoch poll with outage retry (`session_cache.rs:15-30`).

**F3 — SQLite control calls open a connection every time; Postgres pool size is fixed.** `ControlStore::call` runs `task::spawn_blocking` and calls `open_connection(&path)` for every operation (`crates/eggui-control/src/lib.rs:929-939`, `open_connection` `:1181-1198`). The Postgres backend creates `PgPoolOptions::new().max_connections(8).acquire_timeout(5s)` (`postgres/mod.rs:75-76`; test schemas use 4 at `:108`), with no environment/config override. There is no reused SQLite control connection pool and no per-process total-connection guidance for multiple routers/nodes/workers sharing Postgres.

**F4 — The rate charge uses an explicit transaction with two statements.** `charge_rate_bucket` on SQLite (`lib.rs:976-1015`) runs `BEGIN IMMEDIATE`, an upsert that refills and returns `tokens_milli`, a conditional second update that subtracts one token, and `COMMIT`; Postgres does the same with a transaction and two queries (`postgres/limits.rs:22-55`). The token math and refusal behavior must remain identical.

**F5 — Session touch is awaited on the request path.** `touch_session` awaits the control update; on Postgres or a slow/contended control store, a request at the 60-second touch boundary pays the control round trip before it proceeds. Many sessions crossing the boundary at once can pile up control writes; conversely, dropping a touch is safe for correctness because expiry can only become earlier, never later, and a revoked row remains revoked.

## 4. Invariants and explicit non-goals

- **Revocation and authorization bounds do not lengthen.** Account state, permissions, and sessions are cached no longer than the existing 30-second session-cache bound. Local admin mutations (disable/enable, role change, password reset, custom role permission changes) invalidate the local auth cache synchronously before returning and advance the shared epoch for other processes; cross-process changes are observed within the existing bound. Expired entries fail closed, including during a control outage; only unexpired cached entries may serve through an outage, matching H021's session-cache rule.
- **Node placement fencing stays fresh.** Authorization caching must never cache `placement_for` on the content node or skip the generation/ownership check. A request routed with a stale generation is still refused before opening an account database. Router placement caching remains the existing short TTL and the node remains authoritative; any combined router placement+node cache must expire within the existing 2-second placement-cache window and cannot weaken the node check.
- **Rate accounting is unchanged.** One account token is consumed per authenticated request; refusal/refill/burst/remaining values match the two-statement implementation, and concurrent processes charging one bucket cannot over-spend. H023 owns address-bucket single-charge and cleanup; this plan optimizes the SQL shape without changing policy.
- **Pools are bounded and fail predictably.** Every process has a bounded control pool; acquisition waits up to a documented timeout and returns the existing typed control error on exhaustion, never an unbounded connection count. SQLite writes remain serialized by SQLite with the existing busy timeout; pooling is not a claim of parallel SQLite writers.
- **Touch write-behind cannot revive state.** A touch only updates `last_seen_at_ms`/`expires_at_ms` for a validated session; dropping a queued touch is allowed and can only shorten idle lifetime. A revoked or expired session stays unusable; background writes never delay or fail a response.
- **Non-goals:** schema/migration changes, extending the 30-second revocation bound, caching placement on the node, caching session tokens outside `SessionCache`, adding Redis or another external cache, changing rate-limit algorithms/defaults, H023's address cleanup, content-store redesign, or upgrading the Postgres/tokio/sqlx dependency stack.

## 5. Expected changes

### 5.1 Bounded account and permission cache with invalidation

Add a process-local bounded cache (same order as `SessionCache`, e.g. 4,096 entries) keyed by account id, holding the account snapshot and its permission list with a fetch timestamp and the shared epoch observed. On a hit within the 30-second TTL, `require_session` skips `account_by_id` and `permissions_for_account`; on a miss it reads them and stores the result. Cached entries include disabled/missing accounts or are invalidated safely so a disabled account cannot remain usable beyond the bound. On expiry, a control read failure fails closed (no stale service past TTL); an unexpired entry may serve through a control outage until TTL, consistent with H021. On role/state/password or role-permission mutation paths, invalidate the local cache synchronously and bump the shared session epoch (or the existing auth invalidation mechanism) so other processes refresh within the bound. Keep `must_change_password` and `AccountContext` fields consistent; do not let a cached permission list bypass the default-deny route policy. Tests cover hit/miss, TTL expiry, disabled account, role change, custom permission change, password-reset forced change, outage with fresh/expired entry, and local immediate invalidation.

### 5.2 Preserve placement fencing while reducing router/node reads

On the content node, keep `PlacementGuard::check` as a fresh `placement_for` read per request (or, only if a later design adds a local ownership state updated by the placement protocol, prove that state cannot serve a moved account; not in this plan). On the router, replace separate `placement_for` and `node_by_id` reads with a bounded cache entry that carries both the placement and node row for at most the existing 2-second placement TTL (or a single control read that returns both). A cached node row must not extend availability past the existing heartbeat grace check semantics; capacity/state changes remain eventually refreshed within the TTL and the node remains authoritative for capacity/ownership. Tests cover a move bumping generation, stale router generation refused by the node, node state/heartbeat refusal within the cache window, and eviction of stale cache entries.

### 5.3 One-statement shared rate charge

Implement `charge_rate_bucket` as one atomic statement per backend (SQLite and Postgres) that computes the refill, returns/charges when at least one token is available, and leaves the refusal refill timestamp semantics identical. The statement must be atomic under concurrent processes: two nodes racing for the last token allow exactly one, and the returned remaining level matches the existing algorithm at boundary values (0, 999, 1,000, burst cap, elapsed refill). Keep the existing control-error fallback in `SharedLimits`. Tests run the backend-neutral contract and concurrency checks against SQLite and Postgres and compare boundary math to the previous implementation; no schema change.

### 5.4 Bounded, configurable control pools

Add a bounded reused-connection pool for the SQLite control backend (inside the existing `spawn_blocking` call boundary) with the same pragma profile needed for correctness (busy timeout, foreign keys, secure delete, synchronous full; WAL remains file-level), and make the Postgres pool size configurable. Use one additive environment variable, for example `EGGUI_CONTROL_POOL_SIZE`, parsed to 1–32 and defaulting to 8 for Postgres and a bounded SQLite size (for example 4–8) that preserves current concurrency; malformed/out-of-range values fall back to the documented default and the effective value is logged/reported by `doctor`/startup without printing connection strings. Preserve the 5-second acquire timeout (or document a bounded equivalent) and return the existing control-unavailable error on exhaustion. Ensure a cancelled caller cannot leak a connection: the blocking operation still returns or replaces its slot, and a broken connection is reopened. Update deployment docs with total-connection arithmetic across router, content nodes, workers, and migration/admin processes, and note compatibility with an external Postgres pooler/HA deployment without introducing one. Tests: SQLite connections are reused (open counter stays flat after warmup), concurrent acquisitions respect the bound/timeout, pragma profile is preserved, Postgres honors the configured size and timeout, and a pool never grows beyond its bound.

### 5.5 Bounded session-touch write-behind

Change the request-path touch from an awaited write to a bounded, process-local write-behind mechanism: record a pending touch keyed by session id (coalescing multiple requests within the existing 60-second interval), and let a small bounded background worker (or bounded semaphore/spawn set) perform `control.touch_session`. If the queue/budget is full, drop the pending touch instead of waiting; the next request after the interval retries. Never enqueue a touch for a request that failed session/account validation. Keep the exact idle/expiry semantics from the stored session and `touch_session` SQL; a dropped touch is safe because it can only shorten the idle window, never extend a revoked session or revive an expired one. Update tests with a controllable slow/blocked touch writer to prove request latency does not wait for touch, the queue/bound holds, and idle expiry/revocation behavior remains correct.

## 6. Work packages

1. **Auth context cache and invalidation.** Owner: `auth.rs`, session/epoch plumbing, admin/role mutation paths, tests. Implement the bounded account+permission cache with TTL/outage rules and synchronous local invalidation plus shared epoch bump for remote changes. Gate: repeated requests skip account/permission control reads (H022 control-op metric shows the reduction); role/state/password/permission changes take effect within the documented bound; local changes are immediate; placement guard remains a fresh read; no auth test regressions.
2. **Router placement/node cache.** Owner: `router.rs`/control read API. Combine or cache placement+node within the existing 2-second TTL without changing node fencing or heartbeat/state refusal semantics. Gate: move/generation/stale-node tests and two-node/router tests pass; control reads per proxied request fall on cache hits.
3. **Single-statement rate charge.** Owner: `eggui-control` SQLite/Postgres and rate-limit contract tests. Replace the two-statement transaction with one atomic statement per backend, preserving refusal/refill/return semantics. Gate: contract and concurrent last-token tests pass on SQLite and Postgres; control-op/statement shape is measured.
4. **Control pools.** Owner: `eggui-control` SQLite pool/Postgres options, server startup/doctor, deployment docs. Implement reuse/bounds/config and tests. Gate: SQLite opens stay flat/reused, Postgres configured size/timeout honored, cancellation/panic does not leak slots; docs state total connection sizing.
5. **Session-touch write-behind.** Owner: `auth.rs`/server task plumbing. Add bounded coalesced touch worker/drop behavior and tests. Gate: a blocked touch write does not delay an authenticated response; queue is bounded; expiry/revocation semantics unchanged.
6. **Negative/baseline proof and broad gates.** Owner: implementer. Use H022's control-op metric to record before/after control calls and p95 for authenticated API/stream requests; run focused and broad suites (SQLite and Postgres). Gate: measured reduction is recorded, no regression in two-node ownership or revocation tests.

## 7. Crash, cancel, error and concurrency semantics

- **Control outage:** unexpired cached auth/permission entries may serve until the 30-second TTL; expired/new entries fail closed; login/new account reads fail closed. Rate charge falls back to process-local limits as today. Node placement and runtime checks still fail closed when their control read fails (no cached ownership). Pool acquire errors map to the existing control error; requests do not hang beyond the pool timeout.
- **Cache races:** a cache miss racing a local mutation must not cache a stale pre-mutation snapshot after invalidation; use an epoch/version check or invalidation generation around the fetch-before-store path. The cache is bounded and purge/eviction cannot drop a live entry unsafely. A cancelled request never leaves a poisoned lock (poison-safe handling).
- **Pool cancellation/panic:** a caller cancelled while a blocking control operation runs cannot leak a slot; the slot is returned/replaced when the operation finishes. A panicking operation is contained by `spawn_blocking` and its slot is discarded/reopened.
- **Touch concurrency:** touches are coalesced per session, bounded globally, and dropped when full. A touch racing revocation/expiry cannot clear `revoked_at_ms` or make an expired session valid; the SQL only updates timestamps on the row. A process crash loses pending touches (safe: earlier expiry at worst).
- **Rate bucket:** the single statement is atomic; a refusal leaves the bucket uncharged and the refill instant preserved as before; a control failure falls back without double charging.

## 8. Migration and compatibility

No schema or migration change. All caches are process-local and disposable on restart; rolling upgrades coexist with older nodes (old nodes perform more reads; shared control rows are unchanged). The control pool env is additive with existing defaults preserved where possible; malformed values fall back to documented defaults rather than disabling limits. Postgres DSN/password handling is unchanged and secrets never appear in logs/metrics. Session revocation remains bounded at 30 seconds across nodes as ADR-0046 requires; single-node immediate local invalidation paths remain at least as strong as before. No route, DTO, event, placement, backup, or content-format changes.

## 9. Focused and broad tests and verification commands

Focused gates are the auth/session cache, route permission invalidation, router/two-node placement, rate-limit contract/concurrency and control pool tests. From `/Users/davidbowman/projects/eggui`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 auth
cargo test -p eggui-server --bin eggui -- --test-threads=4 session_cache
cargo test -p eggui-server --bin eggui -- --test-threads=4 router
cargo test -p eggui-server --bin eggui -- --test-threads=4 two_node
cargo test -p eggui-server --bin eggui -- --test-threads=4 node_agent
cargo test -p eggui-server --bin eggui -- --test-threads=4 rate_limit
cargo test -p eggui-control --lib
EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1
```

Full server suite: `cargo test -p eggui-server --bin eggui -- --test-threads=4`. H022 control-op metrics give the before/after numbers; run the same authenticated API/stream scenario on the old and new trees and record control calls per request. Negative proofs: on `1255777` the repeated-request control count is higher and the blocked-touch latency is paid; record those measurements rather than claiming a new cache API compiles on the old tree. No MinIO suite is required.

## 10. Documentation

- `docs/hosting-deployment.md`: control pool env/bounds and total connection sizing across roles (including Postgres pooler/HA compatibility note), cache/revocation window behavior, session touch write-behind safety, rate bucket statement shape/behavior if operational notes need it.
- `plans/subsystems/hosting-roadmap.md` and `plans/registry.md`: H024 status/links; closure record `plans/closure/hosting/024-status.md`.

## 11. Acceptance

1. Repeated authenticated requests within the account/permission TTL skip the account and permission control reads; H022's measured control operations per request and p95 improve or do not regress, and the measured before/after is recorded.
2. State/role/password/custom-permission changes invalidate authorization within the documented bound; local admin changes are immediately effective; disabled accounts cannot authenticate beyond the bound; an expired entry fails closed during a control outage; the 30-second session revocation bound is unchanged and proven.
3. Node placement/generation fencing stays a fresh read and all move/wrong-node/stale-generation/two-node tests pass; the router placement/node cache does not extend the 2-second placement window or bypass heartbeat/state checks.
4. The rate bucket charge is one atomic statement per backend with identical refill, refusal, burst, and remaining-token semantics under concurrent last-token races on SQLite and Postgres.
5. SQLite control connections are reused within a bounded pool; Postgres pool size is configurable within bounds with the documented timeout; cancellation/panic cannot leak or grow the pool; total connection guidance is documented.
6. A blocked touch write does not delay the authenticated response; the touch queue is bounded; dropped touches can only shorten idle lifetime; revocation/expiry semantics remain correct.
7. No schema, migration, route, DTO, placement, or content format changes; fmt, clippy, focused suites, full server suite, and SQLite/Postgres control suites pass.

## 12. Stop conditions

Stop and re-scope if: safe caching would require extending the 30-second revocation bound or weakening a documented immediate local revocation guarantee; preserving one-writer fencing would require caching placement on the node without a locally fenced ownership design; the combined router read or cache requires a control schema change; the rate grammar needs a schema/protocol change or cannot preserve exact boundary semantics; SQLite pooling increases lock errors beyond the existing busy-timeout contract without a bounded retry design; Postgres pooler/HA compatibility needs a new dependency or protocol decision; or dropped/queued touches would change idle or revocation semantics.

## 13. Closure evidence and handoff

Closure evidence: `plans/closure/hosting/024-status.md` with a requirements-to-evidence matrix, exact commands/results, control-call and latency before/after measurements, migration impact (none), known risks (in-process cache memory, pool sizing across processes, dropped touches), and a `closed | conditionally closed | blocked | corrective pass required` recommendation.

Handoff: H025 reports real node capacity through the same router node read; H026 uses the pooled control backend and H022 control metrics for bounded readiness/admin/projection; H027 moves blocking Argon2 work off the async runtime; H023's trust/limits rules remain authoritative. H024 does not change placement/failover behavior, account storage, or rate-limit policy.
