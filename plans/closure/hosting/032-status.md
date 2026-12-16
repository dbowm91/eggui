# H032 — implementation status: node-scoped projection and success-committed cursors

Status: **conditionally closed** (2026-12-15; implemented in the uncommitted working tree). Backup projection and both cursor-retry paths are implemented and covered; the 2,000/10,000 multi-node fixtures are measured; documentation, H026 closure, registry and roadmap are reconciled. Two conditions remain explicit: the strict per-page database-work bound is not established because SQLite and PostgreSQL use the existing `(node_id, state)` index to filter rows but then sort by `account_id` (no schema/index change was made), and H026's focused admin browser smoke is still unrun. No commit was created.

Related: [H032 plan](../../implementation/hosting/032-h026-corrective-node-scoped-projection-and-cursor-commit.md), [H026 closure](026-status.md), [H026 plan](../../implementation/hosting/026-bounded-operations-readiness-admin-backup-scheduling-and-worker-fairness.md), [hosting deployment guide](../../../docs/hosting-deployment.md), [hosting roadmap](../../subsystems/hosting-roadmap.md), [registry](../../registry.md), [H030 closure](030-status.md), [H031 closure](031-status.md), and [H033 closure](033-status.md).

## What landed

- Added shared `list_placements_page_for_node` with ready-state filtering, validated bounded limit and account-id keyset cursor; implemented in SQLite and PostgreSQL and covered by shared contract tests. The global placement page remains unchanged.
- Backup projection now pages only the local node's ready placements and commits its in-memory cursor after settings reads, work-item reads and enqueue succeed.
- Schedule projection stages the next account cursor and commits only after selection, schedule seeding and projection succeed. Post-claim stage/read/enqueue errors release claimed schedules for retry. The retry test injects failure at each of the seven hooked stages and verifies retry/idempotency without duplicate or overwritten work.
- Removed the schedule wrapper that had no call sites after the page-hook refactor. Removed the test-only process-global operation counter; large fixtures count operation boundaries through per-test stage hooks.
- Updated `docs/hosting-deployment.md` with node scope, success-committed retry behavior and the exact query-plan limitation; reconciled [H026 closure](026-status.md), [roadmap](../../subsystems/hosting-roadmap.md) and [registry](../../registry.md).
- Added the 2,000/10,000 multi-node call-count/coverage fixture observations recorded below. These are local fixture observations, not SLOs or cross-host capacity claims.

## Requirements-to-evidence

| Acceptance item | Evidence and limitation |
| --- | --- |
| 1. Shared node-scoped placement page and query plan | `list_placements_page_for_node` is implemented for both backends with shared contract checks (`crates/eggui-control/src/backend.rs`, `placement.rs`, `postgres/nodes.rs`, `contract.rs`). SQLite EXPLAIN: `SEARCH account_placement USING INDEX account_placement_node (node_id=? AND state=?) | USE TEMP B-TREE FOR ORDER BY`. PostgreSQL EXPLAIN: `Index Scan using account_placement_node` with `(node_id,state)` index conditions, `account_id` filter, then `Sort Key: account_id`. The index filter is used and the returned page is bounded, but the sort means page-size-bounded database work is **not proven**. No schema/index change was added, per constraint; this is the plan's documented query-bound stop condition. |
| 2. Node-scoped backup and bounded schedule rotation | `scheduled_backup::gate::node_scoped_backup_rotation_is_independent_of_interleaved_nodes` and `worker_fleet::gate::schedule_projection_rotates_bounded_account_pages_across_nodes` pass. 2k/10k fixtures report full coverage through 8/40 local-node pages for backup and 8/40 account pages for schedule; interleaved placements on the other node are not projected by the backup page. |
| 3. Cursor retry and idempotency | Backup failure injection covers placement-page/settings/work-item/enqueue stages. Schedule injection covers account-page/account-selection/seed/due-claim/placement-read/existing-work-read/enqueue stages. Both suites verify unchanged cursor after injected failure, same-page retry, and no duplicate or overwritten work. |
| 4. 2,000/10,000 fixtures | Backup: 2k placements, 2,000/2,000 coverage, 8 local-node page calls, 32 observed projection calls, setup 285 ms / projection 66 ms; 10k, 10,000/10,000 coverage, 40 page calls, 160 observed calls, setup 360 ms / projection 383 ms. Schedule: 2k accounts, 2,000/2,000 coverage, 8 pages, 56 observed calls, setup 22 ms / projection 190 ms; 10k, 10,000/10,000 coverage, 40 pages, 280 observed calls, setup 87 ms / projection 1,056 ms. These local fixture observations are not SLOs. |
| 5. Docs/closure reconciliation | Deployment documentation, H026 closure, roadmap and registry are updated and link this record. H026's focused admin browser smoke remains unrun; it is an H026 condition, not a code failure in H032, and is recorded in the H026 closure. |
| 6. No schema/contract changes | `git diff --exit-code -- crates/eggui-control/migrations crates/eggui-store/migrations` passes; no migration or index change. Global admin placement paging was left unchanged. |

## Validation run

| Command | Result |
| --- | --- |
| `cargo test -p eggui-control --lib` | 67 passed, 0 failed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 67 passed, 0 failed; configured PostgreSQL tests ran. |
| SQLite node-page EXPLAIN test with `-- --nocapture` | Passed; existing index used, temporary B-tree sort observed. |
| PostgreSQL `postgres_node_scoped_page_can_use_the_existing_node_state_index` with `--exact ... --nocapture` | Passed; existing index scan plus `account_id` sort observed. |
| `cargo test -p eggui-server --bin eggui -- scheduled_backup --test-threads=1 --nocapture` | **13 passed, 0 failed**. Backup 2k/10k fixture observations above. |
| `cargo test -p eggui-server --bin eggui -- worker_fleet --test-threads=1 --nocapture` | **18 passed, 0 failed**. Schedule 2k/10k fixture observations above. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,550 passed, 0 failed, 10 ignored** (367.24 s). |
| `cargo fmt --all -- --check` | Passed on the final integrated tree. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed on the final integrated tree. |
| `git diff --check` | Passed. |
| `git diff --exit-code -- crates/eggui-control/migrations crates/eggui-store/migrations` | Passed; empty diff. |

Note: the earlier focused H032 run had workspace-wide formatting/Clippy blocked by then-uncommitted out-of-scope edits in `crates/eggui-bench/src/main.rs` and `crates/eggui-server/src/main.rs`. Those edits landed through the other corrective work; the final integrated gates above pass. No out-of-scope fix was made from this line, and no commit was created.

## Remaining limitations and handoff

- The current index does not provide account-id ordering. The observed sort means the returned page is capped but the strict database-work bound requested by H032 is not demonstrated. Adding an account-id-ordered index or schema is prohibited by this line; a separately authorized query/index design is required to claim acceptance item 1 or a strict per-page database-work bound. This is a documented stop condition, not a claimed pass.
- The focused admin browser smoke remains unrun and is tracked by [H026's conditional closure](026-status.md). H032's own fixtures and the 1,550-test server suite pass; no browser result is claimed.
- The 2k/10k fixture observations were measured on one host with local multi-node control rows; no cross-host or SLO claim is made.
- No commit was created.

**Conditionally closed.** Node-scoped backup projection, success-committed backup/schedule cursors, retry injection, 2,000/10,000 fixtures, documentation and closure reconciliation are complete and the final gates pass, with the query-plan limitation and unrun H026 admin browser smoke recorded explicitly.
