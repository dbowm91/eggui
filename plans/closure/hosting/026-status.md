# H026 — implementation status: bounded operations, readiness and worker fairness

Status: **conditionally closed** (reconciled 2026-12-15; implementation commit `c8e065f`). The operational implementation and backend/focused gates pass on the integrated branch. The 2,000/10,000-account backup-projection call-count/timing fixtures and the focused admin browser smoke were not run; the web unit suite failed under Node 20 because Undici 8 could not bind the Node 20 zstd decompressor, and passes 143 files / 1,330 tests under Node 22. No scale result beyond the measured rows is claimed. No control/content schema migration or index was added; control schema remains 9.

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
| 4. Paginated admin APIs and web account paging | Placement/admin focused tests pass (5 and 8). Generated client check, Svelte check and build pass. The web unit suite passes **143 files / 1,330 tests** under Node v22.23.5 (under Node v20.20.2 Vitest fails before test load in Undici's zstd decompressor import — a toolchain limitation, not a test failure). The focused admin browser smoke was **not run**. |
| 5. Bounded terminal retention | Shared SQLite/Postgres control contract verifies bounded deletion removes only old done/cancelled rows and leaves failed work; worker configuration/fleet tests pass. |
| 6. Fair claims, configurable concurrency and H019 compatibility | Worker-fleet fairness, one-slot rotation, env-parser, lease-renewal/fencing and drain tests pass; shared backend contract passes on SQLite and Postgres. |
| 7. Broad validation and evidence | Rust checks, server suite, SQLite/Postgres control suites, web typecheck/build and web unit tests pass below. Large-account backup-projection fixtures, the focused admin browser smoke and a full H022 before/after comparison remain outstanding. |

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
| `npm --prefix web test` (Node v20.20.2) | **Environment failure:** Vitest reported 143 worker-start errors at `undici/lib/interceptor/decompress.js:78` (`createZstdDecompress.bind`) because Node 20 lacks the zstd decompressor Undici 8 requires; no test file loaded. Rerun under installed Node v22.23.5 passed **143 files / 1,330 tests** (see integrated validation below). |
| Focused admin browser smoke | **Not run.** |

Integrated-branch validation (2026-12-15, from `/Users/davidbowman/projects/eggui`):

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed. |
| `cargo test -p eggui-control --lib` | 65 passed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 65 passed. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,525 passed, 0 failed, 10 ignored** (342.98 s). |
| `npm --prefix web run generate:client-api-types`, `check:client-api-types`, `check`, `build` | Passed; `svelte-check` reported 0 errors and 0 warnings. |
| `PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web test` | **143 files, 1,330 tests passed, 0 failed** under Node v22.23.5. |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | 52 passed, 0 failed (H027 coverage, shared branch). |
| `cargo test -p eggui-store --lib` | 428 passed, 1 known load-sensitive retrieval p95 failure; no H026 control test failed. |

### Integrated release probe sample (2026-12-15)

To compare the bounded readiness/admin paths against H022, the integrated release binary (built from the current branch, sha256 `605ee77741db26b4b465afcd5861665cb01f557f862d47dc9911771e54ee29f5`) was run with the same frozen bench binary (sha256 `59450fba131677634bd9a5a18ff58e5fad7406c87232eae3210f98cb626558c6`) on the same host, single-node SQLite/local, 90 probe requests at 10 rps. The after rows are the integrated H023–H027 branch, so they do not isolate H026's share; they show the combined result.

| Row | Requests / failures | Control ops (before → after) | Ops/request (before → after) | Route p95 ms accounts / nodes / readyz (before → after) |
|---|---:|---:|---:|---|
| probe-200 | 90 / 0 → 90 / 0 | 544 → 393 | 6.04 → 4.37 | 6.2 / 6.5 / 9.9 → 1.29 / 1.13 / 1.29 |
| probe-1000 | 90 / 0 → 90 / 0 | 546 → 397 | 6.07 → 4.41 | 9.4 / 13.0 / 15.4 → 1.74 / 1.09 / 1.86 |
| probe-10000 | 90 / 0 → 90 / 0 | 550 → 414 | 6.11 → 4.60 | 33.2 / 8.6 / 42.4 → 3.26 / 1.09 / 3.48 |

The probe rows show fewer control operations per request and substantially lower admin/readiness p95 at 200, 1,000 and 10,000 stored accounts, including the 10,000-account fixture. They exercise readiness and admin listings, not backup/schedule projection; the 2,000/10,000 backup-projection call-count fixture remains unmeasured. Setup time is reported separately in the raw reports and is not part of route p95; after-row RSS is not claimed because the monitor sidecar's baseline-binary path filter did not match the integrated binary path. Raw reports remain in ignored `target/bench-baseline-reports/` and `target/bench-integrated-reports/`.

## Unmeasured / remaining

- No 2,000- or 10,000-account backup-projection fixture was run, and no control-operation call-count/timing comparison for backup/schedule projection is available. The H022 10,000-stored-account probe and the integrated probe sample above cover readiness/admin, not backup projection.
- A full H022-style before/after comparison was not run for every H026 path. Capacity, service-level timing and scale improvements beyond measured rows are therefore unclaimed.
- The focused admin browser smoke remains outstanding; the web Vitest unit suite passes under Node 22 and the Node 20 environment limitation is recorded above rather than represented as a code failure.

## Recommendation

**Conditionally closed.** The implementation, SQLite/Postgres shared contract, focused worker/admin/readiness tests, final full server suite and web typecheck/build/unit tests pass, with no schema change. Keep the condition explicit until the 2,000/10,000-account backup-projection call-count/timing fixtures and the focused admin browser smoke are completed; the integrated probe sample covers readiness/admin at up to 10,000 stored accounts but not backup projection.
