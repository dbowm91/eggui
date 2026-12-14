# H020 — implementation status: attachment deletes, shared hashes, cache and restore verification

Status: **closed** (2026-12-14). Corrective to [H014](014-status.md), drafted from the
2026-12-14 audit of `1255777`. No schema or migration changed; the bundle manifest
gains an optional object-hash list for S3 accounts. The implementation is in the
working tree on top of `1255777` (uncommitted at the time of this record; no commit
was made).

Related: [H020 plan](../../implementation/hosting/020-h014-corrective-attachment-lifecycle-and-restore-verification.md),
[H014 closure record](014-status.md), [ADR-0047](../../adrs/ADR-0047-attachment-object-storage.md),
[hosting guide](../../../docs/hosting-deployment.md).

## What landed

- **`crates/eggui-store/src/lib.rs`**
  - Added `attachment_count_by_sha`, `unregister_attachment_returning_meta`,
    `prune_unreferenced_attachments_returning_meta` and
    `delete_unreferenced_attachments_returning_meta`; legacy methods delegate to the
    metadata-returning variants.
  - `PurgedLibraryAsset` / `PurgedLibraryBatch` carry the attachment metadata
    captured before the content row is removed, so Library purge can delete by known
    metadata rather than looking up a deleted row.
- **`crates/eggui-server/src/main.rs`**
  - `AttachmentStore` has a fail-closed unavailable state and
    `AttachmentDeleteError` mapping to `503 attachment_backend_unavailable` or
    `500 attachment_storage_error`.
  - Replaced id-only delete with `delete_known` / `delete_meta` / `delete_record`:
    the object and `attachment_objects` row are removed only when no content row
    shares the SHA; a failed object delete keeps the catalogue row and returns an
    error; a legacy node file is cleaned best-effort. All callers were updated:
    HTTP delete, upload rollback, report discard, document/browser rollback,
    conversation delete and Library purge/empty-trash.
  - Added a shared `Arc<BlobReadCache>` (1 GiB default) and wired
    `AttachmentBackend::get` to check the cache by SHA, verify hits, insert verified
    misses, cache no mismatch, and invalidate on last-reference delete.
  - CLI `account import` passes `ImportAttachmentVerification::Configured`; the
    whole-install restore's bucket verification failure returns
    `restore_bucket_verification_failed` naming the account and hash and preserves
    the rollback path.
- **`crates/eggui-server/src/blob_ops/cache.rs`**: added `remove` and test-only
  overwrite support.
- **`crates/eggui-server/src/blob_ops/gc.rs`**: uses the content-store SHA count
  plus existing reference rules; the dead duplicate-row guard was removed.
- **`crates/eggui-server/src/blob_service.rs`**: `account_backend` returns a result;
  unknown backend names and control reads build an unavailable store instead of a
  local store; `read_credentials` refuses symlinks/non-regular files and any Unix
  group/other permission (0600 accepted, 0644 refused); the S3 backend shares the
  read cache.
- **`crates/eggui-server/src/account_move.rs`**: `ManifestAttachmentObject`,
  optional `#[serde(default)] objects` on `AttachmentSummary`, and
  `ImportAttachmentVerification`. S3 export populates object hashes from
  `control.list_attachment_objects`; S3 import verifies every hash and length via
  `BlobStore::get_verified` before writing account files, with named errors
  `attachment_hashes_missing`, `attachment_object_missing`,
  `attachment_object_mismatch` and `attachment_backend_unavailable`. Local export
  and import are unchanged.
- **`crates/eggui-server/src/local_ops.rs`**: split `verify_restored_bucket` into
  the shipped environment wrapper and `verify_restored_bucket_with_store`, with a
  shipped-path gate covering complete, missing, tampered and rollback recovery.
- **`crates/eggui-server/src/library.rs`**,
  **`documents/deliver.rs`**, **`browser/deliver.rs`**: delete blobs using captured
  metadata, propagate delete errors as appropriate.
- **`crates/eggui-server/src/two_node.rs`** and **`scheduled_backup/gate.rs`**:
  import call-site adaptation only (`ImportAttachmentVerification::Unavailable` for
  local accounts).
- **`docs/hosting-deployment.md`**: documents private credentials-file permissions,
  the bounded read cache, shared-hash delete semantics, fail-closed backend behaviour,
  S3 bundle hash verification and the named import/restore errors.

## Requirements-to-evidence matrix

| Acceptance item | Evidence |
| --- | --- |
| 1. Deleting an S3-backed attachment through HTTP, report discard, upload rollback, document/browser rollback and Library purge removes the bucket object and `attachment_objects` row (or returns an error keeping the row for retry); an in-use attachment leaves both untouched. | Gates `blob_ops_attachment_http_delete_removes_bucket_object_and_row`, `blob_ops_attachment_report_discard_leaves_no_object_or_row`, `blob_ops_attachment_upload_rollback_leaves_no_object_or_row`, `blob_ops_attachment_library_purge_leaves_no_object_or_row`, `blob_ops_attachment_in_use_delete_leaves_object_and_row` and `blob_ops_attachment_delete_failure_keeps_catalogue_row_and_reports_500`. Baseline's HTTP delete, report discard, upload rollback and Library purge gates failed with orphan objects/rows. |
| 2. Two attachments with identical bytes remain readable after one is deleted; deleting the last removes the shared object and row; GC keeps an object while another attachment row with that SHA remains. | `blob_ops_attachment_shared_hash_survives_first_delete` and `blob_ops_attachment_gc_keeps_object_while_attachment_row_shares_hash`. Baseline failed with the second attachment broken and GC deleting the object still named by attachment rows. |
| 3. The read cache serves a repeated read without a second bucket call, respects its byte budget, re-verifies hits and is invalidated on last-reference delete. | `blob_ops_attachment_cache_serves_second_read_without_bucket_call`, `blob_ops_attachment_cache_evicts_and_reloads_under_budget`, `blob_ops_attachment_cache_drops_corrupted_entry_and_refetches`, `blob_ops_attachment_cache_never_stores_hash_mismatch`; cache unit tests in `blob_ops/cache.rs`. Baseline's second read counted 2 bucket calls instead of 1. |
| 4. A failed control backend read or unknown backend name returns `attachment_backend_unavailable` (503) without writing to the node's attachment directory; a configured-but-unreachable bucket behaves the same; the credentials file must be private. | `blob_ops_attachment_control_read_failure_upload_fails_closed`, `blob_ops_attachment_unknown_backend_upload_fails_closed`, `blob_ops_attachment_s3_unavailable_gate` and `blob_service_credentials_file_must_be_private` (0600 accepted, 0644 refused). Baseline accepted upload (201) under control failure and unknown backend and returned 404 instead of 503 for an unavailable S3 read. |
| 5. An S3 bundle carries object hashes and no attachment bytes; `eggui account import` verifies the bucket before writing and refuses missing or mismatched objects; whole-install restore verification is gated; new tests fail on `1255777`. | `attachment_s3_bundle_carries_hashes_and_no_bytes_and_import_verifies_bucket`, `attachment_s3_import_refuses_missing_bucket_object`, `attachment_s3_import_refuses_tampered_bucket_object_before_writing`, `attachment_s3_import_refuses_manifest_length_mismatch`, `attachment_s3_old_bundle_without_hashes_is_refused`, and `restore_bucket_verification_covers_complete_missing_tampered_and_rollback`. Negative proof notes below. |
| 6. No schema, migration, route, permission entry or key scheme change; H014 record corrected and points at H020; registry and roadmap list H020; gates pass. | No migration or route change; the manifest adds an optional `objects` field. H014 record corrected; registry/roadmap updated. Gates below. |

## Exact commands and results

Run from `/Users/davidbowman/projects/eggui` on the integrated tree:

| Command | Result |
| --- | --- |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 blob_ops_attachment_` | **15 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 blob_service_` | **1 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 attachment_s3_` | **6 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 restore_bucket_verification_covers` | **1 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 account_move::tests` | **14 passed, 0 failed** |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | **48 passed, 0 failed** against MinIO on `127.0.0.1:9000` |
| `cargo test -p eggui-store --lib -- --test-threads=4` | **427 passed, 0 failed** |
| `cargo test -p eggui-control --lib` | **60 passed, 0 failed** |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean (worker final run) |
| `cargo fmt --all -- --check` | clean (final integrated tree, exit 0) |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean (final integrated tree, exit 0) |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1485 passed, 0 failed, 10 ignored** (367.16 s, final integrated tree) |

## Negative proof on baseline `1255777`

Command `cargo test -p eggui-server --bin eggui -- --test-threads=4 blob_ops_attachment_`
on an isolated baseline copy: compiled, **0 passed; 10 failed**.

- GC shared hash: `GC deleted an object still named by attachment rows: DeleteObjectReport { object_deleted: true, row_deleted: true, skipped_referenced: false, failure: None }`.
- Cache second read: `left: 2 right: 1`.
- HTTP delete: `HTTP delete left the bucket object behind`.
- Control read failure: `left: (201, "")` vs `right: (503, "attachment_backend_unavailable")`.
- Library purge: `library purge left the bucket object behind`.
- S3 unavailable read: `left: (404, "attachment_not_found")` vs `right: (503, "attachment_backend_unavailable")`.
- Report discard: `report discard left object <hash> behind`.
- Shared hash: `deleting the first attachment broke the second one sharing its hash: Err("Attachment was not found.")`.
- Unknown backend: `left: (201, "")` vs `right: (503, "attachment_backend_unavailable")`.
- Upload rollback: `failed registration rollback left the bucket object behind`.

Two baseline captures could not be observed because concurrent non-owned worker edits
broke compilation at that time: the credentials-permission test and the S3-import
tests. The baseline gap is structural rather than behavioural: `1255777`'s
`AttachmentSummary` has no object-hash list, `import_account` has no verification
hook and `read_credentials` has no permission check, so those new tests do not exist
or do not compile against baseline. The whole-install restore verification call was
functional at baseline but had no shipped-path gate; `restore_bucket_verification_covers_complete_missing_tampered_and_rollback`
now exercises it. The ten observed failures above cover the lifecycle, shared-hash,
cache and fail-closed defects.

## Migration impact

No schema or migration change, no route or permission change, no key-scheme change.
The bundle manifest adds an optional `objects` list (`#[serde(default)]`): local
bundles and old local bundles deserialize and import as before. An old `s3` bundle
with objects but no hash list is refused with `attachment_hashes_missing` and must
be re-exported with this binary; an S3 bundle with zero recorded objects keeps its
existing attachmentless behaviour. The read cache is process-local and disposable,
cold after restart.

## Known risks

- **Cache memory.** The default 1 GiB cache is process-local; operators with tight
  memory budgets should account for it. Hits are re-verified so a stale entry cannot
  serve tampered bytes, and mismatches are never cached.
- **Delete failure.** If the bucket delete fails after the content row is removed, the
  catalogue row is retained for doctor/GC retry and the caller receives an error
  rather than a false 204.
- **Legacy local fallback.** An `s3` account can still read a pre-migration local
  `.blob` file when the bucket is reachable and reports not-found; when the backend
  or bucket is unavailable, the operation fails closed.
- **Old S3 bundles.** Operators must re-export S3 bundles created before this binary
  to obtain the hash list; import deliberately refuses the unverifiable old bundle.

## Recommendation

**closed.** All six acceptance items are proved by the integrated gates and the live
MinIO run, the ten observed baseline failures show the defects on `1255777`, and the
two unobserved baseline captures are structural absences with the new gates passing.
