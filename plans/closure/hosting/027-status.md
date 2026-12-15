# H027 — implementation status: staged uploads, shared bounded cache, and off-runtime password hashing

Status: **closed** (2026-12-15; implementation commit `bba69c7`, integrated). No control/content schema migration, route, DTO, attachment-key, password-parameter/PHC, or bundle-format change. The implementation preserves schema 9 and the ADR-0047 authenticated-proxy attachment contract.

Related: [H027 plan](../../implementation/hosting/027-request-path-resource-isolation-attachments-cache-and-password-hashing.md), [ADR-0047](../../adrs/ADR-0047-attachment-object-storage.md), [hosting deployment guide](../../../docs/hosting-deployment.md). Implementation was developed on worktree branch `h027` based on `32a590c` and integrated as `bba69c7`.

## What landed

- **Bounded staged uploads** (`crates/eggui-server/src/upload_staging.rs`, `src/main.rs`): request bodies are streamed into private staged files under `data_dir/.upload-staging`; `EGGUI_UPLOAD_STAGING_CONCURRENCY` defaults to 4 and accepts 1..=32. Saturation returns HTTP 503 `upload_busy` before reading the body. The 25 MiB attachment limit and 64 MiB request cap are unchanged. Cancellation, read errors and normal completion clean staged files and release permits; startup sweeps stale files. Default peak staging capacity is 100 MiB plus filesystem overhead.
- **Streaming blob writes and shorter publication barrier** (`src/blob/{local.rs,mod.rs,s3.rs,signing.rs}`, `src/blob_service.rs`, `src/blob_ops/gate.rs`, `src/main.rs`): local installation is hash-checked and atomic; S3 sends the staged file through a single signed PUT. The attachment barrier no longer covers body receipt, classification, transfer or extraction; it covers only publication. Existing account isolation, object keys, quota behavior, extraction ordering and backup/export contracts are retained.
- **Node-wide bounded attachment read cache** (`src/blob_ops/cache.rs`, `src/blob_service.rs`): one shared cache keyed by `(account_id, sha256)`, controlled by `EGGUI_BLOB_CACHE_MIB` (default 1024 MiB, `0` disables, valid range 0..=65536), with a 4096-entry cap, LRU eviction, short lock sections and hit verification outside the lock. Account removal and deletes invalidate entries.
- **Off-runtime password work** (`src/password_hash.rs`, `src/auth.rs`, `src/admin.rs`): Argon2 operations run in blocking workers under a process-wide four-permit semaphore, including unknown-user verification. Existing hash parameters and PHC format are unchanged.
- **Deployment documentation** (`docs/hosting-deployment.md`): records both environment variables, bounds, `upload_busy`, staging cleanup/disk sizing, cache behavior and the unchanged scheduled-backup consistency model.
- **Test adjustments**: stale upload call sites now use staging; lifecycle/error/cancellation and local/S3 staged-PUT coverage was added. The LRU test's budget was corrected to 6 bytes for three 3-byte entries; the separate 4097-key test proves the 4096-entry cap.

## Requirements-to-evidence

| Acceptance area | Evidence |
| --- | --- |
| Streaming uploads, admission bound, private staging, cancellation/error cleanup, startup cleanup, and unchanged attachment limits | `upload_staging` tests (8/8), main-server upload/concurrency/startup tests in the full suite |
| Local and S3 staged puts, integrity and durable publication | `staged_put_installs_verified_bytes_and_refuses_a_changed_source` (1/1); live S3 round-trip against local MinIO-compatible endpoint (1/1); blob lifecycle tests (15/15) |
| Bounded shared cache, LRU, account/key bounds and invalidation | `blob_ops::cache::tests` (5/5), `blob_ops_attachment` (15/15) |
| Off-runtime Argon2 and four-permit bound | `password_hash::tests` (2/2), also included in final server suite |
| Schema/API and broad regression compatibility | Full server suite, control suite, formatting, clippy and diff checks below; no schema/API DTO/key/bundle changes |

## Commands and results

| Command | Result |
| --- | --- |
| `cargo check -p eggui-server --bin eggui` | Passed |
| `cargo test -p eggui-server --bin eggui --no-run` | Passed |
| `cargo fmt --all -- --check && git diff --check` | Passed |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| `cargo test -p eggui-control --lib` | **60 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1499 passed, 0 failed, 10 ignored** (418.75 s) |
| `cargo test -q -p eggui-server --bin eggui -- --test-threads=4 upload_staging` | **8 passed** |
| `cargo test -q -p eggui-server --bin eggui -- --test-threads=4 staged_put_installs_verified_bytes_and_refuses_a_changed_source` | **1 passed** |
| `cargo test -q -p eggui-server --bin eggui -- --test-threads=4 blob_ops_attachment` | **15 passed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 password_hash::tests` | **2 passed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 blob_ops::cache::tests` | **5 passed** |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- --test-threads=1 live_s3_round_trip_when_enabled --nocapture` | **1 passed** against local MinIO-compatible endpoint |
| `cargo test -p eggui-server --bin eggui -- --test-threads=1 memory_eval::long_horizon::long_horizon_standard --nocapture` | **1 passed** in isolation (15.54 s); it also passed in the final broad run |

Note: an earlier broad-suite attempt saw the existing `memory_eval::long_horizon::long_horizon_standard` debug 120-second guard report 128.228 s; its isolated run and the final full suite passed. No memory-evaluation code was changed. The corrected cache LRU test setup was a test-only adjustment.

Integrated-branch validation (2026-12-15, from `/Users/davidbowman/projects/eggui`):

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,525 passed, 0 failed, 10 ignored** (342.98 s), including upload staging, blob lifecycle/cache, password hashing and S3-gated coverage. |
| `cargo test -p eggui-control --lib` | 65 passed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 65 passed. |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | **52 passed, 0 failed** against local MinIO. |
| `cargo test -p eggui-store --lib` | 428 passed, 1 known load-sensitive retrieval p95 failure; all pool/cache tests passed. |
| Web gates (`generate:client-api-types`, `check:client-api-types`, `check`, `build`, and Node 22 `test`) | Passed; 143 files / 1,330 web tests passed under Node 22. |

## Configuration and compatibility

- `EGGUI_UPLOAD_STAGING_CONCURRENCY`: default 4, range 1..=32; fallback to 4 on malformed/out-of-range input. The request receives `503 upload_busy` with `Retry-After: 1` at saturation before its body is consumed.
- `EGGUI_BLOB_CACHE_MIB`: default 1024 MiB, range 0..=65536; `0` disables caching and invalid values fall back to 1024 MiB. Cache entries are capped at 4096.
- Control schema remains 9; no migration, route/DTO change, attachment-key change, password parameter/PHC change, or bundle-format change. ADR-0047's authenticated proxied reads remain intact.
- Per-account scheduled-backup consistency is unchanged. H028 owns backup-at-scale and live-upload interference measurements.

## Measurements not taken and remaining risks

No upload/cache/login latency, throughput, resident-memory, or cache-hit-rate benchmark was run; H022-style before/after performance measurements remain unmeasured and are not claimed. H028's backup/RPO and 50-stream measurements also remain outstanding. The default staging bound uses up to roughly 100 MiB of temporary disk at four concurrent maximum-size uploads, and cache contention/hit-rate behavior under production load is not measured. These are measurement follow-ups, not known correctness failures.

## Recommendation

**Closed.** The acceptance gates, live S3 round trip, full server and control suites, formatting and strict Clippy all pass; compatibility constraints are preserved and unmeasured performance work is explicitly assigned to H022/H028.