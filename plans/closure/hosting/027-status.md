# H027 — implementation status: staged uploads, shared bounded cache, and off-runtime password hashing

Status: **closed** (2026-12-15; implementation commit `bba69c7`, integrated; H033 corrective in the uncommitted working tree, closed). No control/content schema migration, route, DTO, attachment-key, password-parameter/PHC, or bundle-format change. The implementation preserves schema 9 and the ADR-0047 authenticated-proxy attachment contract. H033 corrected the barrier root, staged publication sync ordering, cancellation cleanup and cache invalidation; the hard-crash orphan window is documented and still open.

Related: [H027 plan](../../implementation/hosting/027-request-path-resource-isolation-attachments-cache-and-password-hashing.md), [H033 closure](033-status.md), [H033 plan](../../implementation/hosting/033-h027-corrective-attachment-barrier-durability-cleanup-and-cache-invalidation.md), [ADR-0047](../../adrs/ADR-0047-attachment-object-storage.md), [hosting deployment guide](../../../docs/hosting-deployment.md), [H030 closure](030-status.md), [H031 closure](031-status.md), and [H032 closure](032-status.md). Implementation was developed on worktree branch `h027` based on `32a590c` and integrated as `bba69c7`.

## What landed

- **Bounded staged uploads** (`crates/eggui-server/src/upload_staging.rs`, `src/main.rs`): request bodies are streamed into private staged files under `data_dir/.upload-staging`; `EGGUI_UPLOAD_STAGING_CONCURRENCY` defaults to 4 and accepts 1..=32. Saturation returns HTTP 503 `upload_busy` before reading the body. The 25 MiB attachment limit and 64 MiB request cap are unchanged. Normal completion and read/generation errors clean staged files and release permits; startup sweeps stale files. Default peak staging capacity is 100 MiB plus filesystem overhead. Publication cleanup for an unregistered local or S3 write is reference-safe via the H033 guard (see below).
- **Streaming blob writes and bounded publication barrier** (`src/blob/{local.rs,mod.rs,s3.rs,signing.rs}`, `src/blob_service.rs`, `src/blob_ops/gate.rs`, `src/main.rs`): local installation is hash-checked and atomic; S3 sends the staged file through one signed PUT. One canonical node-wide barrier root—`local_ops::attachment_barrier_root` / `AppState::attachment_barrier_root`—is shared by upload publication, delete, GC/sweep, Library purge and the backup shared lock for hosted and single-owner layouts. The barrier covers publication only, not body receipt, classification, extraction or S3 transfer. `persist_staged` syncs the object temporary file before its rename and the metadata temporary before its rename; a sync failure cleans both temporaries and publishes nothing. Existing account isolation, object keys, quota behavior, extraction ordering and backup/export contracts are retained.
- **Node-wide bounded attachment read cache** (`src/blob_ops/cache.rs`, `src/blob_service.rs`): one shared cache keyed by `(account_id, sha256)`, controlled by `EGGUI_BLOB_CACHE_MIB` (default 1024 MiB, `0` disables, valid range 0..=65536), with a 4096-entry cap, LRU eviction, short lock sections and hit verification outside the lock. H033 completes invalidation on attachment delete, GC delete, sweep, account removal, runtime close, LRU eviction and registry removal. Verified hits remain outside the lock; invalidation takes only the short cache lock after backend I/O.
- **Reference-safe publication guard** (`PublicationGuard` in `src/main.rs:5432-5520`): armed after the backend object write and before catalogue registration, disarmed once registration succeeds. Explicit errors await cleanup under the canonical barrier; a dropped future or panic spawns a bounded current-runtime cleanup (30-second timeout). Cleanup re-checks content references and removes only an unreferenced object, catalogue row and cache entry; bytes registered by another upload for the same SHA are preserved and cleanup is idempotent. A runtime already shutting down logs the documented window.
- **Off-runtime password work** (`src/password_hash.rs`, `src/auth.rs`, `src/admin.rs`): Argon2 operations run in blocking workers under a process-wide four-permit semaphore, including unknown-user verification. Existing hash parameters and PHC format are unchanged.
- **Deployment documentation** (`docs/hosting-deployment.md`): records both environment variables, bounds, `upload_busy`, staging cleanup/disk sizing, the canonical barrier root, sync ordering, cancellation cleanup, the cache invalidation points, the hard-crash window and the unchanged scheduled-backup consistency model.
- **Test adjustments**: stale upload call sites now use staging; lifecycle/error/cancellation and local/S3 staged-PUT coverage was added. The LRU test's budget was corrected to 6 bytes for three 3-byte entries; the separate 4097-key test proves the 4096-entry cap. H033 adds barrier-root/same-SHA race, sync-ordering/sync-failure, cancellation/cleanup-preservation, GC/sweep/registry invalidation and live MinIO cancellation gates.

## Requirements-to-evidence

| Acceptance area | Evidence |
| --- | --- |
| Streaming uploads, admission bound, private staging, cleanup, startup cleanup, and unchanged attachment limits | `upload_staging` tests (8/8), main-server upload/concurrency/startup tests in the full suite; H033 cancellation and cleanup tests below |
| Local and S3 staged puts, integrity, durable publication and one canonical barrier root | `staged_put_installs_verified_bytes_and_refuses_a_changed_source` (1/1); live S3 round-trip and live MinIO cancellation against local endpoint (62/62 blob tests); blob lifecycle tests (15/15); `h033_barrier_root_is_node_wide_for_hosted_and_single_owner`, `h033_hosted_upload_and_delete_of_same_sha_serialize_on_canonical_barrier`, `h033_persist_staged_syncs_object_and_metadata_before_rename`, `h033_sync_failure_prevents_upload_publication_and_rows` |
| Bounded shared cache, LRU, account/key bounds and complete invalidation | `blob_ops::cache::tests` (5/5), `blob_ops_attachment` (15/15); `h033_gc_delete_invalidates_shared_cache`, `h033_sweep_invalidates_shared_cache`, `accounts::registry::tests::h033_registry_close_and_eviction_invalidate_the_node_read_cache` |
| Reference-safe cancellation cleanup | `h033_cancelled_upload_cleans_unregistered_object_and_control_row`, `h033_explicit_cleanup_removes_unregistered_object_row_and_cache`, `h033_cleanup_preserves_bytes_registered_by_another_upload`, `h033_live_minio_cancelled_upload_cleans_unregistered_object` |
| Off-runtime Argon2 and four-permit bound | `password_hash::tests` (2/2), also included in final server suite |
| Schema/API and broad regression compatibility | Full server suite, control suites, formatting, clippy and diff checks below; no schema/API DTO/key/bundle changes; migration diff empty |

## Commands and results

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check && git diff --check` | Passed |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| `cargo test -p eggui-control --lib` | **67 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,550 passed, 0 failed, 10 ignored** (367.24 s) |
| `cargo test -p eggui-server --bin eggui -- h033 --test-threads=1` | **11 passed** |
| `cargo test -q -p eggui-server --bin eggui -- upload_staging --test-threads=1` | **8 passed** |
| `cargo test -q -p eggui-server --bin eggui -- staged_put_installs_verified_bytes_and_refuses_a_changed_source --test-threads=1` | **1 passed** |
| `cargo test -q -p eggui-server --bin eggui -- blob_ops_attachment --test-threads=1` | **15 passed** |
| `cargo test -q -p eggui-server --bin eggui -- blob_ops::cache::tests --test-threads=1` | **5 passed** |
| `cargo test -q -p eggui-server --bin eggui -- password_hash::tests --test-threads=1` | **2 passed** |
| `cargo test -q -p eggui-server --bin eggui -- library --test-threads=1` | **10 passed** |
| `cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | **62 passed** |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | **62 passed, 0 failed** against local MinIO, including live cancellation |
| `cargo test -p eggui-server --bin eggui -- --test-threads=1 memory_eval::long_horizon::long_horizon_standard --nocapture` | **1 passed** in isolation (15.54 s); also passed in the final broad run |

Note: an earlier broad-suite attempt saw the existing `memory_eval::long_horizon::long_horizon_standard` debug 120-second guard report 128.228 s; its isolated run and the final full suite passed. No memory-evaluation code was changed. The corrected cache LRU test setup was a test-only adjustment.

Integrated-branch validation (2026-12-15, from `/Users/davidbowman/projects/eggui`):

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,550 passed, 0 failed, 10 ignored** (367.24 s), including upload staging, blob lifecycle/cache, password hashing, H033 cancellation/cache and S3-gated coverage. |
| `cargo test -p eggui-control --lib` | 67 passed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 67 passed. |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | **62 passed, 0 failed** against local MinIO. |
| `git diff --exit-code -- crates/eggui-control/migrations crates/eggui-store/migrations` | Passed; empty diff. |
| `cargo test -p eggui-store --lib` | 428 passed, 1 known load-sensitive retrieval p95 failure; all pool/cache tests passed. |
| Web gates (`generate:client-api-types`, `check:client-api-types`, `check`, `build`, and Node 22 `test`) | Passed; 143 files / 1,330 web tests passed under Node 22. |

## H033 corrective evidence

- **Barrier root and race:** `h033_barrier_root_is_node_wide_for_hosted_and_single_owner` and `h033_hosted_upload_and_delete_of_same_sha_serialize_on_canonical_barrier` pass. Hosted upload, delete, GC/sweep, Library and the backup shared lock all use the node-wide root; staging remains under the base data dir.
- **Sync before rename:** `h033_persist_staged_syncs_object_and_metadata_before_rename` and `h033_sync_failure_prevents_upload_publication_and_rows` pass.
- **Cancellation and preservation:** the four H033 cancellation/cleanup tests above pass, including the live MinIO cancellation in the 62-test blob filter. No un-catalogued object or dangling row remains after cleanup; a concurrent upload that registered the same SHA preserves its bytes.
- **Cache invalidation:** GC, sweep and registry close/eviction tests pass; delete invalidates the cache after the backend delete attempt. Cache bounds/LRU/verified-hit behavior is unchanged.
- **Baseline negative proofs on clean `4875a9d`:** `h033_baseline_negative_hosted_upload_and_delete_do_not_share_barrier` failed (upload/delete roots differ), `h033_baseline_negative_cancelled_upload_leaves_unregistered_object` failed (un-catalogued object remained), and `h033_baseline_negative_gc_delete_leaves_shared_cache_stale` failed (stale cache entry remained). The sync-ordering baseline probe requires the new `with_staged_sync_hook` seam and does not compile there; this is documented in the H033 closure.
- **Hard-crash window:** a `SIGKILL` between the object write and catalogue registration cannot run the in-process guard and may leave an un-catalogued object until sweep/operator cleanup. This window is documented and **not claimed closed**; closing it needs a durable publish journal/pending-object state and a schema change (H033 stop condition). Staged local temporary files are subject to startup sweep; a crash before rename publishes nothing.

## Configuration and compatibility

- `EGGUI_UPLOAD_STAGING_CONCURRENCY`: default 4, range 1..=32; fallback to 4 on malformed/out-of-range input. The request receives `503 upload_busy` with `Retry-After: 1` at saturation before its body is consumed.
- `EGGUI_BLOB_CACHE_MIB`: default 1024 MiB, range 0..=65536; `0` disables caching and invalid values fall back to 1024 MiB. Cache entries are capped at 4096.
- Control schema remains 9; no migration, route/DTO change, attachment-key change, password parameter/PHC change, or bundle-format change. ADR-0047's authenticated proxied reads remain intact.
- Per-account scheduled-backup consistency is unchanged. H028 owns backup-at-scale and live-upload interference measurements.

## Measurements not taken and remaining risks

No upload/cache/login latency, throughput, resident-memory, or cache-hit-rate benchmark was run; H022-style before/after performance measurements remain unmeasured and are not claimed. H028's backup/RPO and 50-stream measurements also remain outstanding. The default staging bound uses up to roughly 100 MiB of temporary disk at four concurrent maximum-size uploads, and cache contention/hit-rate behavior under production load is not measured. The H033 hard-crash orphan window remains open as detailed above. These are measurement/failure-window follow-ups, not known correctness failures in the corrected paths.

## Recommendation

**Closed.** The acceptance gates, live S3 round trip and cancellation, full server and control suites, formatting and strict Clippy all pass; the barrier, sync, cleanup and cache corrections are verified; compatibility constraints are preserved and unmeasured performance work is explicitly assigned to H022/H028.
