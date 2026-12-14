# H026 — implementation status: bounded operations, readiness and worker fairness

Status: **conditionally closed** (2026-12-14). The operational implementation and backend/focused gates pass. The 2,000/10,000-account call-count/timing fixtures and H022 before/after measurements were not run; the web unit suite failed during Vitest worker startup, and the focused admin browser smoke was not run. No capacity or scale result is claimed. No control/content schema migration or index was added; control schema remains 9.

Related: [H026 plan](../../implementation/hosting/026-bounded-operations-readiness-admin-backup-scheduling-and-worker-fairness.md), [hosting roadmap](../../subsystems/hosting-roadmap.md), [deployment guide](../../../docs/hosting-deployment.md).

## What landed

- **Control store:** bounded account and placement keyset pages; placement aggregate counts; batched setting/placement/work-item reads and schedule seeding; atomic bulk projection enqueue that does not overwrite queued/live-leased rows; node-scoped readiness queries; bounded deletion of old `done`/`cancelled` work items. SQLite and Postgres share the contract checks.
- **Readiness and backup freshness:** readiness now queries queue depth and live leases for the local/content node, uses placement counts rather than materializing placements, and reads a compact stale-backup summary through a per-node, single-flight cache with a 60-second maximum TTL. Admin backup freshness returns an account page with global totals.
- **Admin API/UI:** accounts, placements and backup freshness accept validated keyset `limit`/`cursor` parameters and return `next_cursor`; node listing counts placements with SQL aggregation. The admin Users page loads the first account page and offers “Load more accounts.” Generated API schema/types were updated.
- **Projection and workers:** backup projection processes a bounded rotating placement page and batches settings/work-item reads and enqueue. Schedule seeding/projection advances by account pages. `EGGUI_WORKER_CONCURRENCY` defaults to 4 and accepts 1–32; claims rotate across enabled kinds. `EGGUI_WORK_ITEM_RETENTION_DAYS` defaults to 30 and accepts 1–365; hourly sweeps delete at most four 500-row batches of old terminal work.
- **Compatibility:** no schema/index change, no backup interval/retry change, no bundle-format change, and no change to three-bundle retention or H019 lease renewal/fencing. Deployment documentation records the bounded defaults and behavior.

## Requirements-to-evidence

| Acceptance item | Evidence and limitation |
| --- | --- |
| 1. Bounded backup projection with due/retry/state semantics and rotating progress | `scheduled_backup` focused tests pass (10). Projection pages placements and bulk reads/enqueues. The 2,000/10,000-account call-count/timing fixtures were **not run**, so no scale claim is made. |
| 2. Batched schedule projection and bounded eventual seeding | `worker_fleet` focused tests pass (15); schedule seeding runs by account page and projection batches placement/work-item reads. No scale call-count fixture was run. |
| 3. Node-scoped readiness and compact cached freshness | `backup_freshness` focused tests pass (7); `worker_fleet` readiness tests pass. The readiness integration test passes after its fixture was corrected to use `node_id = local` (`crates/eggui-server/src/main.rs:26878`). The freshness-cache test explicitly verifies single-flight cached results and refresh after expiry. |
| 4. Paginated admin APIs and web account paging | Placement/admin focused tests pass (5 and 8). Generated client check, Svelte check and build pass. The web unit suite did not complete (see below); the focused admin browser smoke was **not run**. |
| 5. Bounded terminal retention | Shared SQLite/Postgres control contract verifies bounded deletion removes only old done/cancelled rows and leaves failed work; worker configuration/fleet tests pass. |
| 6. Fair claims, configurable concurrency and H019 compatibility | Worker-fleet fairness, one-slot rotation, env-parser, lease-renewal/fencing and drain tests pass; shared backend contract passes on SQLite and Postgres. |
| 7. Broad validation and evidence | Rust checks and server suite pass below. The web unit test gate remains blocked by the observed Vitest/Undici worker-start failure. H022 and large-account measurements remain outstanding. |

## Validation run

| Command | Result |
| --- | --- |
| `cargo test -p eggui-control --lib` | 60 passed, 0 failed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 60 passed, 0 failed, including the shared contract on Postgres. |
| Focused server filters: `scheduled_backup`, `worker_fleet`, `backup_freshness`, `placement_admin`, `admin::` | 10, 15, 7, 5 and 8 passed, respectively. |
| `cargo test -p eggui-server --bin eggui -- readiness_reports_the_queue_and_fails_when_it_stalls -- --exact --test-threads=1` | 1 passed after fixing the old fixture’s node id to `local`. |
| `cargo test -p eggui-server --bin eggui -- backup_freshness::tests::freshness_summary_cache_coalesces_and_expires_by_ttl -- --exact --test-threads=1` | 1 passed; explicitly exercises TTL expiry and refresh. |
| `cargo test -p eggui-server --bin eggui -- memory_eval::long_horizon::long_horizon_standard -- --exact --test-threads=1` | 1 passed in 16.29s. An earlier full-suite run took 126.46s under load against its 120s limit. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,489 passed, 0 failed, 10 ignored** (492.09s), after the readiness fixture correction. |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `git diff --check` | Passed. |
| `npm --prefix web run check:client-api-types` | Passed. |
| `npm --prefix web run check` | Passed; zero Svelte errors/warnings. |
| `npm --prefix web run build` | Passed, with dependency-annotation and chunk-size warnings. |
| `npm --prefix web test` | **Failed to start cleanly:** Vitest reported 143 unhandled worker-start errors at `undici/lib/interceptor/decompress.js:78`, `TypeError: Cannot read properties of undefined (reading 'bind')`. The unit suite is not claimed as passed; cause was not diagnosed. |
| Focused admin browser smoke | **Not run.** |

## Unmeasured / remaining

- No 2,000- or 10,000-account fixture was run, and no control-operation call-count/timing comparison is available.
- No H022 before/after measurement was run. Capacity, service-level timing and scale improvements are therefore unclaimed.
- The web Vitest unit suite and focused admin browser smoke remain outstanding; the observed worker-start failure is recorded above rather than represented as a green test.

## Recommendation

**Conditionally closed.** The implementation, SQLite/Postgres shared contract, focused worker/admin/readiness tests and final full server suite pass, with no schema change. Keep the condition explicit until the 2,000/10,000-account and H022 measurements are recorded and the web unit/browser gates can be completed.
