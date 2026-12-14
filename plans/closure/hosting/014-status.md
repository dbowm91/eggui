# H014 — implementation status: attachment object storage is closed

Status: **closed**, 2026-12-12, at control schema 9 (reconciled 2026-12-14 by
[H020](020-status.md)). Every acceptance item is
proved by a gate that runs the shipped code; six of them run against a real
MinIO server on `127.0.0.1:9000` with the bucket `eggui-test`.

**H020 corrective follow-up.** The 2026-12-14 audit found five gaps the original
gates missed: delete looked up attachment metadata after the content row was
deleted, shared-hash bytes were deleted with the first attachment, the bounded
read cache was never wired, a failed control backend read fell back to local
disk, and `eggui account import` did not verify the bucket. [H020](020-status.md)
fixes each and adds gates that fail on `1255777`; acceptance items 1, 4, 5 and the
GC rule are corrected or extended below.

Related: [H014 plan](../../implementation/hosting/014-attachment-object-storage.md),
[ADR-0047](../../adrs/ADR-0047-attachment-object-storage.md), [H012 closure record](../012-status.md),
[hosting guide](../../../docs/hosting-deployment.md).

## What landed

**1. The blob seam** (`crates/eggui-server/src/blob/`). A `BlobStore` trait
with `put`, `get`, `get_verified`, `get_range`, `delete`, `stat` and
`list_prefix`. Object keys are content addressed:
`accounts/<account_id>/attachments/<sha256>`, so identical bytes are stored
once per account and a key names the bytes it holds. One contract suite
(`blob/contract.rs`) runs against every backend, and the local backend passes
it.

**2. An S3 backend that signs its own requests** (`blob/s3.rs`,
`blob/signing.rs`). The plan named `aws-sdk-s3` as the candidate client.
That crate requires rustc 1.94.1 and the workspace pins 1.89, so the backend
implements the published Signature Version 4 specification over `reqwest`
instead of taking a dependency the workspace cannot build. The signature
covers the host, the timestamp, the payload hash and every header the request
carries; changing a byte of the body changes the signature.

**3. Control schema 9** (`crates/eggui-control/migrations/0009_attachment_objects.sql`
and its Postgres twin). One table, `attachment_objects`, with
`(account_id, sha256, bytes, backend, created_at_ms)`. It is the catalogue
that lets verification and garbage collection work from recorded facts
instead of listing the bucket on every pass.

**4. The per-account backend switch** (`blob_service.rs`). One control-plane
setting per account, `attachment_backend/<account_id>`, holds `local` (the
default: the shipped on-disk layout, byte for byte unchanged) or `s3`. An
unknown name and a failed control read originally kept the bytes on the node;
the audit recorded that as a defect because it splits an S3 account across local
disk and bucket during a control outage. [H020](020-status.md) makes both fail
closed with `503 attachment_backend_unavailable` and writes no local file.

**5. The server wiring** (`main.rs`). `AttachmentStore` gained an optional
`AttachmentBackend`, so an account on the bucket backend stores, reads and
deletes its bytes through the object store and never writes into its node's
attachment directory. Reads are hash-verified; a mismatch is a 500 with the
code `attachment_hash_mismatch` and is never served. The authenticated read
route supports `Range` and answers `206 Partial Content` with a
`Content-Range`, or `416` with `bytes */<length>` for a range the object
cannot satisfy. An attachment written before its account moved is still served
from the node's directory. The bounded read cache required by the plan was not
wired in H014; [H020](020-status.md) adds the shared 1 GiB cache with hit
re-verification, eviction and last-reference invalidation, and fixes deletes to
use metadata captured before the content row is removed and to preserve shared
SHA objects while another attachment row references the hash.

**6. The operator commands.** `eggui attachments migrate --account ID --to s3`
copies each object, verifies it against its recorded hash, records the row and
flips the account's backend only after the copy succeeds; it is resumable, and
a failure leaves the account on its previous backend with the failing hashes
named. `eggui attachments doctor [--account ID]` reports objects missing from
the backend and objects whose bytes no longer match their hash.

**7. Byte-less backups and byte-less moves** (`local_ops.rs`,
`account_move.rs`). A backup of an account on the bucket backend carries the
control-plane facts and the object hashes instead of the bytes, and the
restore checks the bucket for every referenced hash. An account move omits
the attachment directory for the same reason. The audit found the per-account
import did not verify the bucket and the backup manifest did not carry the
object list; [H020](020-status.md) adds the manifest `objects` list, verifies
every hash and length in `eggui account import` before writing account files,
refuses old S3 bundles without hashes, and gates the whole-install restore
verification.

**8. A bucket that is configured but unreachable never falls back to the
node's disk.** An account on the bucket backend whose bucket cannot be opened
keeps every attachment operation failing with `attachment_backend_unavailable`
(503), because a split account is worse than a broken one. [H020](020-status.md)
extends the same fail-closed rule to a failed control-plane backend read and an
unknown backend name, and requires `EGGUI_S3_CREDENTIALS_FILE` to be an
owner-only regular file.

## The live proof

The proof ran against a real MinIO server, not a mock:

~~~sh
EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 \
  cargo test -p eggui-server --bin eggui -- blob:: --test-threads=1
EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 \
  cargo test -p eggui-server --bin eggui -- blob_ops --test-threads=1
~~~

Without `EGGUI_TEST_S3` the live cases print that they are skipped and the
suite still passes, so the default test run never depends on a running bucket.

## The gate transcript

| Gate | What it did | What it observed |
| --- | --- | --- |
| `blob::s3::tests::live_s3_round_trip_when_enabled` | Put, read, verify, range-read, stat, list and delete one object in the real bucket | Every step answered from MinIO; the object was gone after the delete |
| `blob_ops::gate::blob_ops_s3_contract_and_migration_run_when_enabled` | Ran the shared contract suite against the real bucket and migrated one real attachment into it | The contract passed on S3 and the migrated object was readable from the bucket by its key |
| `blob_ops::gate::blob_ops_bucket_account_keeps_its_bytes_out_of_the_node_directory` | Put an attachment for an account on the bucket backend, read it back and deleted it | The node's attachment directory held no `.blob` file, the bytes were in the bucket under the account's key, the read returned them and the delete removed the object and its row |
| `blob_ops::gate::blob_ops_backend_refuses_a_corrupted_object` | Replaced the stored object with different bytes and read it | The read was refused with `attachment_hash_mismatch` and status 500; the tampered bytes were never returned |
| `blob_ops::gate::blob_ops_backend_reads_a_pre_migration_attachment_from_the_node` | Read an attachment written before its account moved to the bucket | The bytes were served from the node's directory |
| `blob_ops::gate::blob_ops_migration_is_verified_and_resumable` | Migrated two objects and migrated the same account again | The first run copied and verified both and flipped the backend; the second copied nothing and skipped both |
| `blob_ops::gate::blob_ops_failed_copy_keeps_previous_backend_and_names_hash` | Failed one copy during a migration | The account stayed on `local` and the failing object was named by its hash |
| `blob_ops::gate::blob_ops_source_hash_mismatch_is_refused_before_target_put` | Tampered with a source object before migrating it | The copy was refused before the target was written and the account stayed on `local` |
| `blob_ops::gate::blob_ops_doctor_reports_missing_and_mismatched_objects` | Removed one recorded object and corrupted another | The doctor named the missing hash and the mismatched hash |
| `blob_ops::gate::blob_ops_gc_deletes_only_unreferenced_objects` | Asked the collector to delete a referenced object and an unreferenced one | The referenced object and its row survived; the unreferenced object and its row were removed |
| `blob_ops::gate::blob_ops_control_plane_keeps_no_bucket_credential` | Selected the bucket backend for an account and read the control database file | The stored setting was `s3` and nothing else, and the database file held no credential marker |
| `blob::signing::tests::the_signing_key_matches_the_published_aws_vector` | Derived a signing key from the AWS example credentials | The key matched the vector the AWS documentation publishes |
| `blob::signing::tests::a_signed_request_matches_the_reference_signature` | Signed one fixed request | The signature matched an independent implementation of the specification |

## The acceptance items

| # | Acceptance item | State |
| --- | --- | --- |
| 1 | An account on the S3 backend uploads, lists, downloads, ranges and deletes an attachment without touching the node's attachment directory | **proved and corrected by [H020](020-status.md)**: the original live bucket gate `blob_ops_bucket_account_keeps_its_bytes_out_of_the_node_directory` put an attachment, manually registered the content row, and called `attachments.delete(&record.id)` directly while the row still existed; it never exercised the product's unregister-first order through the HTTP route or rollback paths, so HTTP delete left the object and `attachment_objects` row behind and shared-hash deletes broke the second attachment. H020 makes deletes metadata-driven and reference-safe and adds gates for the HTTP delete, report discard, upload rollback, Library purge, shared hash and an in-use refusal; the bucket client's live round trip still covers list and range against MinIO |
| 2 | A corrupted object is refused with a named error and never served | **proved**: the gate corrupted the stored object and the read was refused with `attachment_hash_mismatch` |
| 3 | Migration copies every object with a verified hash and is resumable; a failure leaves the account on its previous backend | **proved**: three gate cases cover the copy, the resume and the failure |
| 4 | GC removes an unreferenced object and keeps a referenced one; the bucket lifecycle expires incomplete uploads | **proved for the collector, corrected by [H020](020-status.md)**: the gate keeps a referenced object and removes an unreferenced one. H020 fixes GC to also keep an object while another live attachment row with the same SHA-256 remains (the original duplicate-row guard was dead code). The lifecycle that expires incomplete multipart uploads is a bucket configuration, documented in the hosting guide, not code this plan ships |
| 5 | A backup of an S3-backed account contains no attachment bytes and its restore verifies the bucket holds every referenced hash | **proved and corrected by [H020](020-status.md)**: the original backup gate only called `backup::verify_restore` with an empty `LocalBlobStore`, and `eggui account import` did not verify the bucket at all; the manifest had no object hash list and the whole-install restore verification call had no shipped-path gate. H020 adds the optional `objects` list to the S3 manifest, verifies every hash and length in `eggui account import` before writing account files, refuses old S3 bundles without hashes with `attachment_hashes_missing`, and gates `verify_restored_bucket` with complete, missing, tampered and rollback cases |
| 6 | The local backend still passes the same contract suite and remains the default | **proved**: the local backend passes the shared contract, and the default backend of a new account is `local` |
| 7 | No credential appears in the database, a log, an export or a browser response | **proved**: the credentials come from the environment or a private file; the control plane stores the backend mode and nothing else, the gate reads the control database file and finds no credential marker, and the client's `Debug` output is redacted |

## Two defects the live proof found

The live proof earned its place. The first run against MinIO failed, and the
failure was invisible in the error the client returned.

**1. The signing key was derived without the `AWS4` prefix.** The
specification signs with `HMAC("AWS4" + secret, date)`; the implementation
used the secret alone. Every signature was therefore wrong, and MinIO
answered `403 SignatureDoesNotMatch`. The prefix is now applied, and the
published AWS vector is a regression test so the step cannot be dropped
again.

**2. The HTTP client adds a header the signature did not cover.** `reqwest`
puts `accept: */*` on every request, and MinIO refuses a request that
carries a header the signature does not cover (`AccessDenied`). The header is
now signed as well as sent.

**3. The client swallowed the reason.** A failed request reported only
`S3 put failed for bucket ...`, so the service's status and its error code
were lost. The status and the code the service named are now part of the
error, which is what made the two defects above findable.

## H020 corrective reconciliation

The 2026-12-14 audit found five gaps the H014 gates missed: the product's
delete order removed the content row before reading its metadata; shared-hash
bytes were deleted with the first attachment and GC's duplicate guard could
never fire; the 1 GiB `BlobReadCache` was never constructed by production code;
a failed control backend read or unknown backend name silently returned the
local store; and the per-account import did not verify the bucket. H020
([closure record](020-status.md)) corrects each, makes deletes metadata-driven and
reference-safe, wires the cache, fails closed on backend lookup and credentials
permissions, adds S3 manifest object hashes with pre-write verification, and
updates the hosting guide. The ten observed negative-proof failures on `1255777`
are recorded in the H020 record.

## Divergences from the plan

1. **The S3 client is a hand-written SigV4 signer, not `aws-sdk-s3`.** The
   crate requires a newer compiler than the workspace pins, and the plan
   stopped short of fixing a version or feature list.
2. **The default account backend is the shipped on-disk layout, not the
   content-addressed local seam.** The seam's local store is the doctor's and
   migration's store map. Routing the default account through the seam would
   have changed the shipped layout from `attachments/<id>.blob` to a
   content-addressed name, which the restore check and the whole-install
   backup both depend on.
3. **The bucket name is in the environment, not in the control plane.** The
   plan allowed the control plane to keep the bucket name; it keeps neither
   the name nor the credential, so a database dump carries no bucket
   configuration at all.
4. **A range read verifies the whole object and then slices it.**
   `get_verified` reads the object to check its hash, so a range request
   costs one full read. The alternative would serve bytes that were never
   verified.
5. **A migrated account keeps its local copy.** Removing it is a separate,
   deliberate step, as the plan requires; the copy is not swept
   automatically.
6. **Only `s3` is offered as a migration target.** The plan names the
   command without naming the targets, and one target is one fewer way to
   move bytes somewhere unintended.
7. **The bucket's versioning, encryption and lifecycle are operator
   configuration.** The hosting guide says what to configure; the
   application does not provision a bucket.
8. **A shared-hash delete keeps the bucket object while another content row
   references the hash** (H020). The content rows are authoritative for the
   reference count; the object row and cache entry are removed only on the last
   reference. An old S3 bundle without the manifest hash list is refused rather
   than claimed verified.

## Recommendation

**closed**, with the H020 corrective discharged; see [H020](020-status.md).
