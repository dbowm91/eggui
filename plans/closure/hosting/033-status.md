# H033 — implementation status: canonical attachment barrier, durable staged publication, cancellation cleanup, and cache invalidation

Status: **closed** (2026-12-15; implemented in the uncommitted working tree). The canonical node-wide barrier root, staged object and metadata `sync_all` ordering, reference-safe publication guard for local and S3 writes, complete shared-cache invalidation and the H027 closure reconciliation are complete. Live MinIO cancellation cleanup, the focused and full suites and the baseline negative proofs are recorded below. The hard-crash orphan window remains explicitly open and is not claimed closed.

Related: [H033 plan](../../implementation/hosting/033-h027-corrective-attachment-barrier-durability-cleanup-and-cache-invalidation.md), [H027 closure](027-status.md), [H027 plan](../../implementation/hosting/027-request-path-resource-isolation-attachments-cache-and-password-hashing.md), [ADR-0047](../../adrs/ADR-0047-attachment-object-storage.md), [H030 closure](030-status.md), [H031 closure](031-status.md), [H032 closure](032-status.md), [hosting roadmap](../../subsystems/hosting-roadmap.md), and [deployment guide](../../../docs/hosting-deployment.md).

## What landed

- **One canonical node-wide barrier root.** `local_ops::attachment_barrier_root` (`crates/eggui-server/src/local_ops.rs:76-98`) returns the node base data directory when a hosted account registry exists and the content store's parent for a single-owner layout; `AppState::attachment_barrier_root` exposes it (`src/main.rs:879`). Upload publication (`src/main.rs:5550`), delete (`src/main.rs:5946`), GC (`src/main.rs:5702`), Library purge (`src/library.rs:236,277,438`) and the backup shared lock all use this one root, so hosted multi-account uploads no longer lock a per-account parent that delete/GC never take. Staging stays under the base data directory (`data_dir/.upload-staging`).
- **Durable staged local publication.** `persist_staged` (`src/main.rs:3823`) now creates and syncs the object temporary file before renaming it to the object path, then creates and syncs the metadata temporary file before renaming it to the metadata path. A copy, write, permission or sync error removes both temporaries and prevents publication of the object or metadata; the metadata temporary is no longer written only after the object rename. `with_staged_sync_hook` is the test seam used to inject those failures and observe ordering.
- **Reference-safe cancellation guard.** `PublicationGuard` (`src/main.rs:5432-5520`) is armed after the backend object write and before catalogue registration and disarmed once `register_attachment` succeeds. On explicit errors it awaits `cleanup_publication` under the canonical barrier: it re-checks content references and removes only an unreferenced object, catalogue row and cache entry. On a dropped future or panic it spawns the same cleanup as a bounded current-runtime task with a 30-second timeout; a runtime already shutting down logs the documented shutdown window. Cleanup preserves bytes and rows that another upload has registered for the same SHA, and is idempotent when both uploads cancel. This applies to both local and S3 publication paths.
- **Complete cache invalidation.** `blob_ops::gc::delete_object` invalidates the shared `(account_id, sha256)` cache after a successful backend delete attempt whether or not the object still existed (`src/blob_ops/gc.rs:86-112`); `sweep_blob_objects` goes through that path (`src/main.rs:5741`). Registry close and LRU eviction remove all entries for the account (`src/accounts/registry.rs:240,321`), and account removal/deletion continues to invalidate through the registry. The cache keeps its 4096-entry cap, LRU eviction, short lock sections and outside-lock hit verification.
- **Documentation and closure reconciliation.** The deployment guide now states the canonical barrier root, staged object/metadata sync ordering, cancellation cleanup, the invalidation points and the hard-crash window. [H027's closure](027-status.md) line 11 and related text are corrected to name these invalidation points and link this record.

## Requirements-to-evidence

| Acceptance item | Evidence and status |
|---|---|
| 1. Canonical node-wide barrier root used by upload, delete, GC/sweep, Library purge and backup shared lock; hosted and single-owner layouts; staging under base data dir; same-SHA upload-vs-delete serialization | **Met.** `blob_ops::gate::h033_barrier_root_is_node_wide_for_hosted_and_single_owner` asserts the hosted registry base root and the single-owner fallback. `blob_ops::gate::h033_hosted_upload_and_delete_of_same_sha_serialize_on_canonical_barrier` exercises the canonical root with a held upload and delete. Code uses the shared helper at `library.rs:236,277,438`, `main.rs:5550,5702,5946`, and the backup shared lock. |
| 2. `persist_staged` syncs the object temp before object rename and metadata temp before metadata rename; injected sync failure prevents publication and rows; ordering test passes | **Met.** `blob_ops::gate::h033_persist_staged_syncs_object_and_metadata_before_rename` records that the object temp was synced before the object rename and the metadata temp before the metadata rename. `blob_ops::gate::h033_sync_failure_prevents_upload_publication_and_rows` injects a sync failure and asserts no published object, metadata or control row remains. |
| 3. Reference-safe publication guard for explicit errors and dropped futures in local and S3 paths; cleanup preserves registered bytes; runtime-shutdown behavior documented; live MinIO cancellation passes | **Met, with the hard-crash window documented.** `blob_ops::gate::h033_cancelled_upload_cleans_unregistered_object_and_control_row`, `h033_explicit_cleanup_removes_unregistered_object_row_and_cache`, `h033_cleanup_preserves_bytes_registered_by_another_upload`, and `h033_live_minio_cancelled_upload_cleans_unregistered_object` pass; the live test ran in the 62-test live MinIO blob filter. `PublicationGuard::drop` records the runtime-shutdown warning path. The SIGKILL window is outlined below. |
| 4. Delete, GC, sweep and runtime close/eviction/removal invalidate the shared cache; no stale read; bounded cache/LRU/verified-hit/short-lock behavior preserved | **Met.** `blob_ops::gate::h033_gc_delete_invalidates_shared_cache`, `blob_ops::gate::h033_sweep_invalidates_shared_cache`, and `accounts::registry::tests::h033_registry_close_and_eviction_invalidate_the_node_read_cache`. The existing `blob_ops::cache::tests` (5/5), `blob_ops_attachment` (15/15) and full blob filter (62/62, including live MinIO) pass. |
| 5. H027 closure line 11 and related docs reconciled; no schema/migration/route/DTO/attachment-key/password/bundle change; closure record has matrix, commands/results, negative proofs, live-S3 outcome and hard-crash window | **Met.** [H027 closure](027-status.md) line 11 now names delete, GC, sweep, runtime close/eviction/removal and links this record; [deployment guide](../../../docs/hosting-deployment.md) updated. Migration diff empty; control schema stays 9. This record lists the commands, results, negative proofs, live MinIO run and hard-crash window. |
| 6. No secret in arguments, logs, reports, fixtures or closure evidence | **Met.** No credential value appears in any command, log, report or this record; live MinIO uses the repository's local test defaults and the environment endpoint only. |

## Exact commands and results

Run from `/Users/davidbowman/projects/eggui`, final host Apple M4 Pro, macOS 26.6.2 arm64.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed. |
| `cargo test -p eggui-server --bin eggui -- h033 --test-threads=1` | **11 passed, 0 failed** (3.78 s). |
| `cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | **62 passed, 0 failed** (8.18 s). |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | **62 passed, 0 failed** (9.13 s) against local MinIO; includes `h033_live_minio_cancelled_upload_cleans_unregistered_object`. |
| `cargo test -p eggui-server --bin eggui -- upload_staging --test-threads=1` | **8 passed, 0 failed**. |
| `cargo test -p eggui-server --bin eggui -- library --test-threads=1` | **10 passed, 0 failed** (3.83 s). |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,550 passed, 0 failed, 10 ignored** (367.24 s). |
| `cargo test -p eggui-control --lib` | 67 passed, 0 failed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 67 passed, 0 failed. |
| `git diff --exit-code -- crates/eggui-control/migrations crates/eggui-store/migrations` | Passed; empty migration diff. |
| `git diff --check` | Passed. |

## Baseline negative proofs

A disposable worktree of clean `4875a9d` with its own target directory carried test-only negative probes. Three probes compiled and failed as expected; the sync-ordering probe requires the new `with_staged_sync_hook` seam and does not compile on that baseline. No product code was changed in the baseline worktree; the worktree and target directory were removed after the run, and the probe tests are not retained in the branch (only the recorded failure assertions below remain).

- `blob_ops::gate::h033_baseline_negative_hosted_upload_and_delete_do_not_share_barrier` failed with `baseline hosted upload root and delete root differ (true), so delete bypassed the upload barrier`.
- `blob_ops::gate::h033_baseline_negative_cancelled_upload_leaves_unregistered_object` failed with `baseline cancelled upload left an un-catalogued object (row gone: true)`.
- `blob_ops::gate::h033_baseline_negative_gc_delete_leaves_shared_cache_stale` failed with `baseline GC delete left a stale shared cache entry`.
- `h033_baseline_negative_sync_ordering`: **not runnable on baseline**; it requires the new `with_staged_sync_hook` seam and therefore does not compile there. The current-tree ordering and sync-failure tests above cover the behavior; the baseline defect is established by inspection of the old post-rename metadata write and the missing pre-rename `sync_all`, not by a compiled baseline assertion.

## Hard-crash orphan window (open)

A `SIGKILL` between the backend object write and catalogue registration cannot run the in-process `PublicationGuard`. An un-catalogued object may therefore remain in the bucket until a later sweep or operator cleanup; this window is bounded to that crash interval and is **not claimed closed**. Closing it would require a durable publish journal or pending-object state (a schema change) and is the H033 stop condition. A crash before the local staged rename publishes neither the object nor the metadata row; staged temporary files remain subject to the existing startup stale-file sweep. Explicit errors and dropped futures are handled by the guard as described above; only process death in that interval is uncovered.

## Migration impact

None. No schema migration, table, column or index; control schema stays 9 and the migration diff is empty. No route, DTO, attachment object-key layout, upload limit, staging concurrency default, cache bound, password/PHC parameter or bundle-format change. ADR-0047's authenticated-proxy contract and H020's reference-safe delete ordering are preserved. The changes are the corrected barrier mutual exclusion, restored staged sync ordering, cancellation cleanup of unregistered writes, complete cache invalidation and reconciled evidence.

## Limits and handoff

- **Hard-crash window remains open** as detailed above and is not represented as closed.
- **No latency, throughput, resident-memory or cache-hit-rate benchmark** was run for H033; H022-style performance comparisons remain unmeasured and are not claimed.
- **H027 measurement follow-ups remain unmeasured** and assigned to H022/H028 as before; this corrective is correctness and lifecycle work.
- **Runtime shutdown** can abort the spawned drop cleanup if the process runtime is already gone; that is the same documented window, logged redacted rather than claimed as guaranteed cleanup.
- Handoff: H020's reference-safe deletion and ADR-0047 remain in force; H028's backup semantics are unchanged; H030, H031 and H032 are independent corrective lines. The deployment guide, H027 closure, registry and roadmap are reconciled to this record.

**Closed.** The canonical barrier root, staged object/metadata sync ordering, reference-safe cancellation cleanup, complete cache invalidation, live MinIO cancellation gate, focused and full suites and the available baseline negative proofs pass, with the hard-crash orphan window explicitly documented and still open. No schema migration or secret exposure.
