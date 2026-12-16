# H026 — implementation status: bounded operations, readiness and worker fairness

Status: **conditionally closed** (reconciled 2026-12-15; implementation commit `c8e065f`; H032 corrective implemented in the uncommitted working tree). The operational implementation, backend/focused gates, 2,000/10,000-account backup/schedule projection fixtures and integrated validation pass. Two conditions remain explicit: the focused admin browser smoke was not run, and the strict per-page database-work bound is not proven because both backends use the existing `(node_id, state)` index and then sort by `account_id` (no schema/index change was made). The web unit suite passes 143 files / 1,330 tests under Node 22; Node 20 hits an Undici zstd environment limitation. No control/content schema migration or index was added; control schema remains 9.

Related: [H026 plan](../../implementation/hosting/026-bounded-operations-readiness-admin-backup-scheduling-and-worker-fairness.md), [H032 closure](032-status.md), [H032 plan](../../implementation/hosting/032-h026-corrective-node-scoped-projection-and-cursor-commit.md), [hosting roadmap](../../subsystems/hosting-roadmap.md), [deployment guide](../../../docs/hosting-deployment.md), [H027 closure](027-status.md), [H030 closure](030-status.md), [H031 closure](031-status.md), and [H033 closure](033-status.md).

## What landed

- **Control store:** bounded account and placement keyset pages; placement aggregate counts; batched setting/placement/work-item reads and schedule seeding; atomic bulk projection enqueue that does not overwrite queued/live-leased rows; node-scoped readiness queries; bounded deletion of old `done`/`cancelled` work items. SQLite and Postgres share the contract checks. H032 adds `list_placements_page_for_node`, a validated bounded node-scoped placement page with an account-id keyset cursor, implemented in both backends while leaving the global placement page unchanged.
- **Readiness and backup freshness:** readiness now queries queue depth and live leases for the local/content node, uses placement counts rather than materializing placements, and reads a compact stale-backup summary through a per-node, single-flight cache with a 60-second maximum TTL. Admin backup freshness returns an account page with global totals.
- **Admin API/UI:** accounts, placements and backup freshness accept validated keyset `limit`/`cursor` parameters and return `next_cursor`; node listing counts placements with SQL aggregation. The admin Users page loads the first account page and offers “Load more accounts.” Generated API schema/types were updated.
- **Projection and workers:** H032 switches backup projection to local-node ready placement pages and commits its in-memory cursor only after settings reads, work-item reads and enqueue succeed. Schedule projection stages the next account cursor and commits only after selection, schedule seeding and projection succeed; post-claim stage/read/enqueue errors release claimed schedules for retry. The retry test injects failure at each of the seven hooked stages and checks idempotent same-page retry without duplicate or overwritten work. `EGGUI_WORKER_CONCURRENCY` defaults to 4 and accepts 1–32; claims rotate across enabled kinds. `EGGUI_WORK_ITEM_RETENTION_DAYS` defaults to 30 and accepts 1–365; hourly sweeps delete at most four 500-row batches of old terminal work.
- **Compatibility:** no schema/index change, no backup interval/retry change, no bundle-format change, and no change to three-bundle retention or H019 lease renewal/fencing. Deployment documentation records the bounded defaults, node-scoped projection and the query-plan limitation.

## Requirements-to-evidence

| Acceptance item | Evidence and limitation |
| --- | --- |
| 1. Bounded, node-scoped backup projection with due/retry/state semantics and rotating progress committed after success | `scheduled_backup` focused tests pass (13). H032's `list_placements_page_for_node` pages only the local node's ready placements using the existing `(node_id, state)` index; backup projection commits its cursor only after settings/work-item/enqueue success, and `backup_projection_retries_every_failed_page_stage_without_overwriting_work` injects failure at each stage. The 2,000/10,000 multi-node fixture is measured below. **Limitation:** the index is followed by an `account_id` sort, so the returned page is capped but strict per-page database work is not proven; no schema/index change was added. |
| 2. Batched schedule projection and bounded eventual seeding with success-committed rotation | `worker_fleet` focused tests pass (18). Schedule projection runs bounded account pages, stages its cursor and commits only after success; the seven-stage failure injection test verifies retry and idempotency. 2,000/10,000 schedule fixture observations are below. |
| 3. Node-scoped readiness and compact cached freshness | `backup_freshness` focused tests pass (7); `worker_fleet` readiness tests pass. The readiness integration test passes after its fixture was corrected to use `node_id = local` (`crates/eggui-server/src/main.rs:26878`). The freshness-cache test explicitly verifies single-flight cached results and refresh after expiry. |
| 4. Paginated admin APIs and web account paging | Placement/admin focused tests pass (5 and 8). Generated client check, Svelte check and build pass. The web unit suite passes **143 files / 1,330 tests** under Node v22.23.5 (under Node v20.20.2 Vitest fails before test load in Undici's zstd decompressor import — a toolchain limitation, not a test failure). The focused admin browser smoke was **not run**. |
| 5. Bounded terminal retention | Shared SQLite/Postgres control contract verifies bounded deletion removes only old done/cancelled rows and leaves failed work; worker configuration/fleet tests pass. |
| 6. Fair claims, configurable concurrency and H019 compatibility | Worker-fleet fairness, one-slot rotation, env-parser, lease-renewal/fencing and drain tests pass; shared backend contract passes on SQLite and Postgres. |
| 7. Broad validation and evidence | Rust checks, server suite, SQLite/Postgres control suites, web typecheck/build and web unit tests pass below. The 2,000/10,000 backup/schedule fixtures are now measured; the focused admin browser smoke and a full H022 before/after comparison remain outstanding; the H032 query-plan limitation remains explicit. |

## Validation run

| Command | Result |
| --- | --- |
| `cargo test -p eggui-control --lib` | 67 passed, 0 failed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 67 passed, 0 failed, including the shared contract on Postgres. |
| `cargo test -p eggui-server --bin eggui -- scheduled_backup --test-threads=1` | **13 passed, 0 failed**. Backup 2k/10k fixture observations below. |
| `cargo test -p eggui-server --bin eggui -- worker_fleet --test-threads=1` | **18 passed, 0 failed**. Schedule 2k/10k fixture observations below. |
| SQLite node-page EXPLAIN test with `-- --nocapture` | Passed; existing index used, temporary B-tree sort observed. |
| PostgreSQL `postgres_node_scoped_page_can_use_the_existing_node_state_index` with `--exact ... --nocapture` | Passed; existing index scan plus `account_id` sort observed. |
| `cargo test -p eggui-server --bin eggui -- readiness_reports_the_queue_and_fails_when_it_stalls -- --exact --test-threads=1` | 1 passed after fixing the old fixture's node id to `local`. |
| `cargo test -p eggui-server --bin eggui -- backup_freshness::tests::freshness_summary_cache_coalesces_and_expires_by_ttl -- --exact --test-threads=1` | 1 passed; explicitly exercises TTL expiry and refresh. |
| `cargo test -p eggui-server --bin eggui -- memory_eval::long_horizon::long_horizon_standard -- --exact --test-threads=1` | 1 passed in 16.29 s. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,550 passed, 0 failed, 10 ignored** (367.24 s), after the readiness fixture correction and H032/H031/H033. |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `git diff --check` | Passed. |
| `npm --prefix web run check:client-api-types` | Passed. |
| `npm --prefix web run check` | Passed; zero Svelte errors/warnings. |
| `npm --prefix web run build` | Passed, with dependency-annotation and chunk-size warnings. |
| `npm --prefix web test` (Node v20.20.2) | **Environment failure:** Vitest reported 143 worker-start errors at `undici/lib/interceptor/decompress.js:78` (`createZstdDecompress.bind`) because Node 20 lacks the zstd decompressor Undici 8 requires; no test file loaded. Rerun under installed Node v22.23.5 passed **143 files / 1,330 tests**. |
| Focused admin browser smoke | **Not run.** |

Integrated-branch validation (2026-12-15, from `/Users/davidbowman/projects/eggui`):

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed. |
| `cargo test -p eggui-control --lib` | 67 passed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 67 passed. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,550 passed, 0 failed, 10 ignored** (367.24 s). |
| `npm --prefix web run generate:client-api-types`, `check:client-api-types`, `check`, `build` | Passed; `svelte-check` reported 0 errors and 0 warnings. |
| `PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web test` | **143 files, 1,330 tests passed, 0 failed** under Node v22.23.5. |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | 62 passed, 0 failed against local MinIO. |
| `cargo test -p eggui-store --lib` | 428 passed, 1 known load-sensitive retrieval p95 failure; no H026 control test failed. |

### H032 2,000/10,000 fixture observations

These are local multi-node fixture observations, not SLOs or cross-host capacity claims. The fixture registers `node-a` and `node-b`, interleaves placements between them, and counts page boundaries through per-test stage hooks.

| Projection | Placements/accounts | Coverage | Page calls (local-node) | Observed projection calls | Setup | Projection |
|---|---:|---:|---:|---:|---:|---:|
| Backup | 2,000 | 2,000/2,000 | 8 | 32 | 285 ms | 66 ms |
| Backup | 10,000 | 10,000/10,000 | 40 | 160 | 360 ms | 383 ms |
| Schedule | 2,000 | 2,000/2,000 | 8 account pages | 56 | 22 ms | 190 ms |
| Schedule | 10,000 | 10,000/10,000 | 40 account pages | 280 | 87 ms | 1,056 ms |

The backup fixture reported 100% local-node coverage in 8/40 pages for 2k/10k, and confirming that interleaved placements on the other node are not projected. The schedule fixture reported full coverage in 8/40 account pages. The observed projection calls include the bounded per-page settings/work-item reads and enqueues, not pages outside the projection. Raw reports remain ignored under `target/`; the values above are the durable summary.

### Integrated release probe sample (2026-12-15)

To compare the bounded readiness/admin paths against H022, the integrated release binary (built from the current branch, sha256 `605ee77741db26b4b465afcd5861665cb01f557f862d47dc9911771e54ee29f5`) was run with the same frozen bench binary (sha256 `59450fba131677634bd9a5a18ff58e5fad7406c87232eae3210f98cb626558c6`) on the same host, single-node SQLite/local, 90 probe requests at 10 rps. The after rows are the integrated H023–H027 branch, so they do not isolate H026's share; they show the combined result.

| Row | Requests / failures | Counted control ops, eight families (before → after) | Ops/request (before → after) | Route p95 ms accounts / nodes / readyz (before → after) |
|---|---:|---:|---:|---|
| probe-200 | 90 / 0 → 90 / 0 | 544 → 393 | 6.04 → 4.37 | 6.2 / 6.5 / 9.9 → 1.29 / 1.13 / 1.29 |
| probe-1000 | 90 / 0 → 90 / 0 | 546 → 397 | 6.07 → 4.41 | 9.4 / 13.0 / 15.4 → 1.74 / 1.09 / 1.86 |
| probe-10000 | 90 / 0 → 90 / 0 | 550 → 414 | 6.11 → 4.60 | 33.2 / 8.6 / 42.4 → 3.26 / 1.09 / 3.48 |

The before and after columns count only the eight instrumented families in `eggui_control_ops_total`; they are not installation totals. The single-node before and after rows are content-node process counts; H030 records the metric-scope correction and dual-process rows. The probe rows show fewer counted control operations per request and substantially lower admin/readiness p95 at 200, 1,000 and 10,000 stored accounts, including the 10,000-account fixture. They exercise readiness and admin listings, not backup/schedule projection; the H032 fixtures above cover those paths. Setup time is reported separately in the raw reports and is not part of route p95; after-row RSS is not claimed because the monitor sidecar's baseline-binary path filter did not match the integrated binary path. Raw reports remain in ignored `target/bench-baseline-reports/` and `target/bench-integrated-reports/`.

## Unmeasured / remaining

- The **focused admin browser smoke remains unrun**. The web unit suite passes under Node 22; the Node 20 environment limitation is recorded above rather than represented as a code failure.
- **Strict per-page database-work bound is not proven.** SQLite uses `SEARCH account_placement USING INDEX account_placement_node (node_id=? AND state=?)` with `USE TEMP B-TREE FOR ORDER BY`; Postgres uses `Index Scan using account_placement_node` with a `Sort Key: account_id` and filter. The existing `(node_id, state)` index filters rows, and the keyset cursor returns a bounded page, but the sort means database work is not demonstrably bounded by the page size. Adding an account-id-ordered index or schema is prohibited by H026/H032 and is recorded as a stop condition; a separately authorized query/index design is required to claim that bound.
- A full H022-style before/after comparison was not run for every H026 path. Capacity, service-level timing and scale improvements beyond measured rows are therefore unclaimed; the 2k/10k fixtures are local observations, not SLOs.
- No 2,000- or 10,000-account **cross-host** benchmark was run; the fixtures are single-host multi-node database fixtures.

## Recommendation

**Conditionally closed.** The implementation, SQLite/Postgres shared contract, focused worker/admin/readiness tests, H032 node-scoped projection and success-committed cursors, 2,000/10,000 multi-node fixtures, final full server suite and web typecheck/build/unit tests pass, with no schema change. Keep the two conditions explicit: the focused admin browser smoke is unrun, and the strict per-page database-work bound is unproven because the existing index lacks account-id ordering (a documented stop condition, not a claimed pass). The integrated probe sample covers readiness/admin at up to 10,000 stored accounts; the H032 fixtures cover backup/schedule projection locally.
