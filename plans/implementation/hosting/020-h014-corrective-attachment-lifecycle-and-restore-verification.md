# Hosting H020 — H014 corrective: attachment deletes, shared hashes, cache and restore verification

Status: **closed** (2026-12-14, with a [closure record](../../closure/hosting/020-status.md)). Corrective to [H014](014-attachment-object-storage.md),
drafted from the 2026-12-14 audit of `1255777` against H011–H017. The bucket delete
path loses the attachment metadata before it looks it up, so an HTTP delete leaves the
object and the `attachment_objects` row behind; content-addressed duplicate bytes are
deleted while another attachment still uses the hash; the upload and report rollback
paths have the same ordering gap; the bounded read cache the plan required is unused;
a control-plane read failure silently falls back to the node's disk for an S3 account;
and `eggui account import` does not verify the bucket although the whole-install
restore path does. No schema change is required; the bundle manifest gains an optional
object-hash list for S3 accounts, and older S3 bundles are refused rather than claimed
verified.

Repository baseline: `1255777` (branch `feat/reconcile-agent-web-memory-20261122`,
clean tree on 2026-12-14 apart from the owner's untracked closure screenshots).

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md). Applicable ADRs:
[ADR-0047](../../adrs/ADR-0047-attachment-object-storage.md) (content-addressed keys,
the bucket backend and no split accounts), [ADR-0049](../../adrs/ADR-0049-content-plane-ha.md)
(per-account backup and import) and [ADR-0045](../../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md)
(quiesced move and hash-verified bundle). No new ADR: the backend boundary and
content addressing do not move.

Primary class: blob storage lifecycle and restore verification.

## 1. Objective

H014 moved attachment bytes to a content-addressed object store and added a
restore-side bucket check. The audit found that the delete contract reads the content
row after the caller has already removed it, so the bucket path is skipped on every
HTTP and rollback delete; that deleting one of two attachments sharing a SHA removes
the shared object; that the read cache is dead code; that a failed control-plane read
returns the local backend and splits an S3 account; and that the per-account import
command does not run the bucket verification the plan promised. The correction makes
the lifecycle operations safe by construction, uses the cache, fails closed when the
backend cannot be read, and verifies the bucket on the per-account import path as well
as the whole-install restore.

## 2. Readiness and dependencies

- **HARD:** Hosting H014 closed (schema 9, `AttachmentBackend`, `BlobReadCache`, object
  catalogue and migration); H012 closed (account move and bundle manifest); H016
  closed (scheduled per-account backup). H017 closed (export truth is unchanged).
- **INTERFACE:** `AttachmentStore`/`AttachmentBackend` in `crates/eggui-server/src/main.rs`;
  `eggui_store::Store::{register_attachment, attachment_meta, unregister_attachment}`;
  `eggui_control::ControlStore` object methods (`record_attachment_object`,
  `delete_attachment_object`, `list_attachment_objects`); `blob_service::{account_backend,
  attachment_store, s3_store, read_credentials}`; `blob_ops::{backup, cache, gc, gate}`;
  `account_move::{Manifest, AttachmentSummary, export_account, import_account}`;
  `local_ops::{restore, verify_restored_bucket}`.
- **OPERATIONAL:** a real S3-compatible server for the live gates (`EGGUI_TEST_S3=1`,
  `EGGUI_TEST_S3_ENDPOINT`); the default suite skips the live cases as today, while the
  new unit/contract gates run without a bucket.

## 3. Inspected current-state evidence

Every item below is read from `1255777`.

**F1 — Delete looks up the row after the caller deleted it.** `delete_attachment`
(`main.rs:4998`) calls `state.store.unregister_attachment(id)` first (`:5004`), which
deletes the content `attachments` row (`eggui-store/src/lib.rs:12493-12528`), and only
then calls `state.attachments.delete(&id)` (`main.rs:5019`). `AttachmentBackend::delete`
(`main.rs:3734`) does `backend.content.attachment_meta(id)` (`:3741`); the row is gone,
so it skips the object delete and `delete_attachment_object` (`:3750-3757`) and returns
`Ok(false)`; the route returns 204 (`:5021-5022`). The bucket object and the control
`attachment_objects` row remain until a later GC pass, and the storage quota keeps
counting them. The same unregister-then-delete ordering is in
`discard_report_attachments` (`main.rs:14857-14860`), the report and document/browser
rollback paths (`documents/deliver.rs:119-131`, `browser/deliver.rs:105-214`), the
upload rollback after a failed `register_attachment` (`upload_attachment`,
`main.rs:4624` and its error arm, where `attachment_meta` is also absent because the
row was never written), and `library::delete_blobs` after `purge_library_asset` /
`empty_library_trash` has already removed the content row (`library.rs:250-258, 300-313`).

**F2 — Shared content-addressed bytes are deleted by the first attachment.** Object keys
are `accounts/<account_id>/attachments/<sha256>` and duplicate bytes reuse the key
(`main.rs:3765-3780`; `blob/mod.rs` object key). `AttachmentBackend::delete` deletes
the object and the one control row without checking whether another content
`attachments` row still references the same SHA; the second attachment then fails
`get_verified` with `NotFound`. `blob_ops::gc::delete_object` has a dead duplicate-row
guard (`rows.iter().filter(|row| row.sha256 == sha256).count() > 1` can never be true
because `(account_id, sha256)` is the primary key, `blob_ops/gc.rs:61-78`) and
`hash_is_referenced` only checks message/library/page references, not another live
attachment row with the same SHA (`gc.rs:17-58`).

**F3 — Rollback and generated-file deletes inherit F1.** `upload_attachment` calls
`state.attachments.delete(&record.id)` after a failed `register_attachment`
(`main.rs:4668-4681`); `documents/deliver.rs` and `browser/deliver.rs` call the same
after a failed Library capture; `discard_report_attachments` unregisters every report
attachment and then deletes (`main.rs:14857-14860`). Each calls `AttachmentBackend::delete`
with no content row for the id, so the bucket object and `attachment_objects` row
remain. The gate that claims the delete works calls `attachments.delete(&record.id)`
directly while the content row is still present (`blob_ops/gate.rs:525-638`), so it
never exercised the unregister-first order the product uses.

**F4 — The read cache is dead code.** `BlobReadCache` (1 GiB default LRU) is implemented
and unit-tested in `blob_ops/cache.rs:28-120,126-180`, but no production code
constructs or calls it; `AttachmentBackend::get` (`main.rs:3842-3880`) always calls
`store.get_verified(&key)`. H014 plan §5 required a bounded local cache on a read miss
(1 GiB default, evictable) and §6 WP4 listed the cache; the H014 record does not list
the omission as a divergence.

**F5 — A control read failure silently sends an S3 account to local disk.**
`blob_service::account_backend` (`blob_service.rs:51-63`) logs a warning and returns
`BackendKind::Shipped` when `blob_ops::account_backend` errors, and `attachment_store`
(`:152-156`) then returns `AttachmentStore::new(directory)`. During a control-plane
outage an account whose setting is `s3` uploads, reads and deletes on the node's
attachment directory, splitting its bytes. The closure record lists this as landed
behaviour in item 4 and claims item 8 (a bucket that cannot be opened never falls back
to local), which only covers `s3_store()` returning `None` and building the S3 backend
with `store: None` (`:158-181`). H014 plan §8 says a binary that cannot honour the
backend refuses rather than writing bytes locally in an S3 account; a control read
failure is the same split. `read_credentials` (`blob_service.rs:101-138`) also reads
`EGGUI_S3_CREDENTIALS_FILE` without checking that it is a private file, unlike the
DSN permission check H011 added.

**F6 — Per-account import never verifies the bucket.** `account_move::Manifest` and
`AttachmentSummary` (`account_move.rs:40-62`) record only `backend`, `object_count` and
`total_bytes`; `export_account` (`:201-300`) writes that summary and omits hashes.
`import_account` (`:433-600`) verifies only the tar files against the manifest and has
no `BlobStore` or control argument; `eggui account import` (`main.rs:1409`) calls it
without touching the bucket. The whole-install restore path does call
`local_ops::verify_restored_bucket` (`main.rs:1802-1808`; definition
`local_ops.rs:1231-1305`), but no gate runs that shipped path, and the H014 backup gate
only calls `backup::verify_restore` with an empty `LocalBlobStore`
(`blob_ops/gate.rs:410-440`). H014 acceptance item 5 says the restore verifies the
bucket for every referenced hash; the per-account restore does not, and the live
bucket backup test proves only the summary helper, not the command.

**F7 — The closure record overstates the delete and restore proofs.** The H014
acceptance table marks item 1 proved by `blob_ops_bucket_account_keeps_its_bytes_out_of_the_node_directory`,
which calls `attachments.delete` directly and registers the content row manually
(`blob_ops/gate.rs:525-638`), and marks item 5 proved by the empty `LocalBlobStore`
gate above. Item 4 documents the local fallback on a failed control read without
listing it as a divergence or qualifying acceptance 1/8. The read-cache requirement is
not mentioned in the divergence list.

## 4. Why H014's gates missed these defects

- The bucket gate constructs `AttachmentStore::with_backend` directly, calls `put`,
  manually `register_attachment`, then calls `attachments.delete(&record.id)` while
  the content row still exists. It never routes through `delete_attachment` or the
  rollback paths, so the unregister-first ordering in `main.rs`/`library.rs` was never
  exercised.
- The gate registers one attachment per hash; it never uploads two distinct attachments
  with identical bytes, so shared-key deletion was never tested.
- The cache unit test covers `BlobReadCache` in isolation and no gate checks that a
  second read avoids the bucket or that the backend holds a cache at all.
- No gate makes the control-plane backend read fail; the failure-drill text covers a
  bucket that is configured but unreachable (`s3_store()` returns `None`), not a
  control read error before the backend name is known.
- The backup gate tests `backup_attachment_summary` and `verify_restore` against an
  empty local store; the account import path is tested only for local files, and the
  whole-install restore verification call has no gate.

## 5. Invariants and non-goals

- **The content database stays authoritative for references.** An attachment that is
  referenced by a message, Library row or page can still not be deleted; an in-use
  refusal leaves object and control row untouched.
- **Shared bytes survive until the last attachment using them is gone.** Content
  addressing still stores one object per `(account, sha256)`; a delete removes the
  object and catalogue row only when no other attachment row references the hash.
- **A bucket-backed account never silently writes to the node's disk.** An unreadable
  control setting, an unknown backend name, a missing bucket configuration or an
  unreachable bucket fails the attachment operation with `attachment_backend_unavailable`
  (503), never local fallback. A legacy local attachment for an account that moved to
  S3 remains readable through the documented pre-migration fallback.
- **Reads verify the hash.** A cache hit is re-verified by `BlobReadCache::get`; a miss
  fetches and verifies before caching; a mismatch is still `attachment_hash_mismatch`.
- **Restores verify the bucket when the manifest says S3.** The whole-install restore
  keeps its current verification and gains a gate; `eggui account import` performs the
  same check before it writes account files.
- **Non-goals:** changing the key scheme, cross-account deduplication, adding a schema
  or migration, changing upload caps or allowed types, moving extraction tables, or
  presigned URLs.

## 6. Expected changes

### 6.1 Delete takes known metadata and checks remaining references

Give `AttachmentBackend`/`AttachmentStore` a delete entry point that accepts the
attachment metadata or record (`AttachmentRecord`/`AttachmentMeta`) instead of
re-reading the content row; keep `delete_shipped` for legacy files. Add a content-store
query that counts remaining `attachments` rows by SHA (`Store::attachment_count_by_sha`
or `attachment_ids_with_sha`). For a bucket attachment:

1. Resolve and hold the metadata before the content row is removed, or use a new
   `Store::unregister_attachment_returning_meta` that checks references, deletes the row
   and returns the metadata atomically.
2. If the content delete is refused (Library/message/page reference), stop without
   touching the object or catalogue row.
3. If no content attachment row with the same SHA remains, delete the bucket object;
   on `NotFound` treat it as already gone; on another error keep the catalogue row and
   return an error so the route reports 500 rather than 204 and doctor/GC can retry.
4. Delete the `attachment_objects` row only after the object delete succeeded or was
   already absent, and only when no other attachment row shares the SHA; if another
   attachment still uses the hash, keep both object and catalogue row and leave the
   other attachment readable.
5. Remove the legacy node file when present.

Update every caller to pass metadata: the HTTP delete route, report discard, upload
rollback (which has the record from `put` and no content row), document/browser
rollback, and Library purge/empty-trash (capture metadata before the purge transaction
or have the purge outcome carry the attachment metadata). Update `blob_ops::gc` to
replace the ineffective duplicate-row count with the content-store SHA count, while
keeping its existing referenced-object rule.

### 6.2 Wire the read cache

Hold a shared `Arc<BlobReadCache>` on `AttachmentStore`/`AttachmentBackend` (default
1 GiB budget; evictable) and make `AttachmentBackend::get` check the cache by SHA
before `store.get_verified`, inserting verified bytes on a miss. A bucket delete
invalidating the last reference for a SHA clears that cache entry; a hash mismatch is
never cached. Keep the local/shipped path unchanged.

### 6.3 Fail closed on an unreadable backend setting

Change `blob_service::account_backend` to return `Result<BackendKind, String>` (or an
explicit unavailable state); `attachment_store` builds an unavailable attachment store
whose operations return `attachment_backend_unavailable` when the control read fails
or the stored backend name is not `local`/`s3`. Do not return `AttachmentStore::new` on
those errors. Keep the existing S3 backend with `store: None` for a configured-but-
unreachable bucket, so both failure modes behave the same (503, never local disk). Add
the Unix permission check to `read_credentials` (refuse a file readable or writable by
group/other, matching the DSN file rule) with a unit test for 0600 versus 0644.

### 6.4 Carry object hashes in the bundle and verify on import

Add an optional `#[serde(default)] objects: Vec<ManifestAttachmentObject>` (SHA-256 and
byte length) to `AttachmentSummary`; `export_account` populates it for an `s3` account
from `control.list_attachment_objects` (or the content attachment rows), keeping the
existing fields for compatibility. `import_account` gains a verification hook/store
parameter; for an `s3` summary it requires the object list (a bundle without it is
refused with a named `attachment_hashes_missing`-style error), verifies every hash and
length in the configured bucket with `BlobStore::get_verified`, and refuses a missing or
mismatched object before writing any file to the target. For a `local` summary the
existing tar hash verification is unchanged. The whole-install restore keeps
`verify_restored_bucket`; if verification fails, the command returns a named error
naming the account and hash and leaves the previous data recoverable rather than
silently reporting success.

## 7. Work packages

1. **Delete ordering and shared hashes.** Owner: `crates/eggui-server/src/main.rs`,
   `crates/eggui-store/src/lib.rs`, `crates/eggui-server/src/library.rs`,
   `documents/deliver.rs`, `browser/deliver.rs`, `blob_ops/gc.rs` and the gate.
   Implement the known-metadata delete and remaining-SHA check; update all callers.
   Tests: the HTTP delete route (or its shared helper) after an S3 `put` and content
   registration removes both the bucket object and the `attachment_objects` row; two
   attachments with identical bytes keep the object and row when the first is deleted
   and remove them when the second is deleted; an in-use refusal leaves both untouched;
   a failed registration rollback leaves no object or row; a report discard leaves no
   object or row; a library purge leaves no object or row.
2. **Read cache wiring.** Owner: `AttachmentBackend::get`, `blob_ops/cache.rs`,
   `main.rs`. Add the shared cache, use it on reads, invalidate on last-reference
   delete. Tests: a cache miss reads the bucket once; a second read is served from the
   cache without a bucket call; eviction under a small test budget reloads; a
   corrupted cache entry is dropped and re-fetched; a mismatch is never cached.
3. **Fail-closed backend and credential permissions.** Owner:
   `blob_service.rs`, `main.rs` attachment route error mapping. Tests: a control read
   failure or unknown backend setting makes upload/read/delete return
   `attachment_backend_unavailable` (503) and writes no local `.blob` file; an S3
   account whose `s3_store` is unavailable behaves the same; a 0644 credentials file is
   refused and a 0600 file is accepted (Unix).
4. **Bundle hashes and bucket verification.** Owner: `account_move.rs`, `main.rs`
   `run_account_command`/`restore`, `blob_ops::backup`, `local_ops.rs`. Add the optional
   object list, populate it on export, verify it in import, and gate the shipped paths.
   Tests: an S3 bundle carries the object hashes and no attachment bytes; import
   succeeds against a bucket holding every hash; import refuses a missing hash and a
   tampered object before writing account files; an old S3 bundle without hashes is
   refused with the named error; the whole-install restore gate exercises
   `verify_restored_bucket` with a missing/tampered object and a complete bucket.
5. **Negative proof on `1255777`.** Run the HTTP delete gate, the shared-hash gate, the
   rollback gate, the cache gate, the control-outage gate and the S3 import gate on
   the baseline; record each failure (orphan object/row, second attachment broken,
   second bucket GET, local `.blob` written, import accepts missing object).
6. **Records and registry.** Correct H014 closure acceptance items 1 and 5 to name
   what the original gates actually called and what H020 adds; record the local
   fallback and read-cache omissions as findings; set H014's recommendation to
   `corrective pass required` until H020 closes, then back to `closed` with the H020
   pointer; update the registry and roadmap.

## 8. Crash, cancel and concurrency semantics

- **Delete is ordered content-row first, object second when refusal is possible.** The
  content unregister checks references atomically; if it refuses, the object and
  catalogue row are untouched. If the object delete fails after the content row is
  gone, the catalogue row is kept for doctor/GC retry and the caller gets an error,
  never a false 204.
- **Shared hashes are reference-counted by querying the authoritative content rows.** A
  racing second upload of the same bytes either records its row before the count or
  after; if after, its `put` re-creates the object and catalogue row, and the content
  key remains valid.
- **A cache entry is keyed by SHA and re-verified on every hit**, so a failed delete
  invalidation cannot serve bytes whose object is gone; invalidation on the last
  reference keeps memory bounded.
- **A control outage fails closed for new operations** rather than splitting an
  account; already-read legacy local files remain readable as the documented
  pre-migration path.
- **Import verifies every hash before writing**, so a corrupt or missing bucket object
  leaves the target untouched; a restore that fails bucket verification reports the
  missing hash and preserves the previous data directory for recovery.

## 9. Migration and compatibility

No schema or migration change. The `Manifest` gains an optional `objects` list with
`#[serde(default)]`; local bundles and old bundles without the field still deserialize
and import as before when their summary is `local`. An old `s3` bundle without hashes
is refused rather than claimed verified; the operator can re-export it with the new
binary. The `attachment_objects` table and key scheme are unchanged. The read cache is
process-local and disposable; a restart starts cold. No route, permission or bundle
file layout changes beyond the added manifest field.

## 10. Tests and verification commands

Focused tests are WP1–WP4's. Broad gates, from `/Users/davidbowman/projects/eggui`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 blob
cargo test -p eggui-server --bin eggui -- --test-threads=4 attachment
EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1
cargo test -p eggui-server --bin eggui -- --test-threads=4
cargo test -p eggui-control --lib
```

The MinIO row is required for the live bucket paths. The Postgres control suite is not
required unless the change touches a control query; no control schema changes are
planned. The H016 drill is not re-run: no bundle writer or interval setting moves for a
local account.

## 11. Acceptance

1. Deleting an S3-backed attachment through the HTTP route, report discard, upload
   rollback, document/browser rollback and Library purge removes the bucket object and
   the `attachment_objects` row (or returns an error keeping the row for retry); an
   in-use attachment leaves both untouched.
2. Two attachments with identical bytes remain readable after one is deleted; deleting
   the last attachment removes the shared object and catalogue row; GC keeps an object
   while another attachment row with that SHA remains.
3. The read cache serves a repeated read without a second bucket call, respects its
   byte budget, re-verifies hits and is invalidated on the last-reference delete.
4. A failed control backend read or an unknown backend name returns
   `attachment_backend_unavailable` (503) without writing to the node's attachment
   directory; a configured-but-unreachable bucket already behaves this way; the
   credentials file must be private.
5. An S3 account bundle carries the object hashes and no attachment bytes; `eggui
   account import` verifies the bucket before writing and refuses missing or mismatched
   objects; whole-install restore verification is covered by a gate; the new tests fail
   on `1255777` (negative proof recorded).
6. No schema, migration, route, permission entry or key scheme changes; the H014
   closure record is corrected and points at H020; the registry and roadmap list H020;
   the gates in §10 pass.

## 12. Stop conditions

Stop and re-scope if: a safe delete requires a schema column or transaction across
content and control stores; the content-store SHA count cannot be added without
changing an existing public store API; the bundle manifest change cannot remain
backward-compatible for local bundles; bucket verification in `account import` cannot
be done before writing without changing the import staging design; or the control
outage policy conflicts with an accepted availability decision requiring owner
sign-off.

## 13. Closure evidence and handoff

Closure evidence: `plans/closure/hosting/020-status.md`, with a requirements-to-evidence
matrix for the six defects, exact commands and results on SQLite and live MinIO, the
negative proofs on `1255777`, the migration impact (optional manifest field; old S3
bundles refused), known risks and a
`closed | conditionally closed | blocked | corrective pass required` recommendation.

Handoff: H020 makes attachment deletes reference-safe, wires the cache, fails closed on
backend lookup, and verifies S3 bundles on both restore paths. H018 fixes control
cutover coverage, H019 work-lease renewal and readiness, and H021 session-cache/rate
behaviour plus H012 record truth; none of those is started here.
