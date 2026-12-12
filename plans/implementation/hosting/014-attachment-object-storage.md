# H014 — Attachment object storage

Status: **ready** (2026-12-12; H011 closed). ADR-0047 was accepted by owner
decision, so the object-storage decision is made; H011 closed on 2026-12-12, which was
this plan's only block. Planning only; no
code or schema change is implemented. Baseline `a8d7a8d`.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: a new ADR is required because it adds an external hard dependency and moves
user bytes outside the node. Attachment capabilities, the 25 MiB per-object cap and the
Library contract are unchanged.
Research: [2026-12-11 multi-tenant capacity](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md).

Primary class: storage and blob delivery.

## 1. Objective

Take attachment bytes off the node's data disk so an account's storage stops being tied
to one machine, a node's disk stays bounded, backups become incremental, and a moved
account does not drag gigabytes through the move procedure. Keep SQLite metadata local;
move only the bytes.

## 2. Readiness and dependencies

- **Hard:** an accepted object-storage ADR (ADR-0047); H011 closed (control plane and
  per-account storage metadata).
- **Soft:** H012 (moves), H013 (migration work items), H010 (delivery headers).
- **Operational:** an S3-compatible bucket with versioning, encryption and a lifecycle
  policy; credentials from a private file or environment, never the database.

## 3. Inspected current-state evidence

- `AttachmentStore::new(directory)` is a local directory per account
  (`accounts/runtime.rs:60-63`); bytes live under `accounts/<id>/attachments/`.
- The per-object cap is 25 MiB (schema 18, `architecture/conversation-storage.md:3`),
  and `DefaultBodyLimit` on the upload route is the existing request bound
  (`main.rs:1700`).
- The Library indexes assets in `library_assets` and its GC deletes unreferenced
  bytes (schema 20); document extraction stores derived text in schema 21 tables.
- Backup archives the database and referenced attachments from the data directory
  ([hosting deployment](../../../docs/hosting-deployment.md)); its cost grows with total
  bytes.
- An account move in H012 exports the whole directory, including every attachment.

## 4. Invariants and non-goals

- **Per-account isolation.** Every object key is prefixed with the account id; a key
  from another account is never readable, guessable or listable through the app.
- **Content addressing.** The object key includes the SHA-256 of the bytes; a read
  verifies the hash on a cache miss and never serves a mismatched object.
- **No secret in the database.** Bucket credentials come from the environment or a
  private file; the control plane stores only the bucket name and the backend mode.
- **The existing contract holds.** Upload caps, allowed types, Library references, trash
  and GC, portable export (bytes excluded) and extraction output are unchanged.
- **Reads stay authenticated.** Pass 1 proxies reads through the app so Host, Origin,
  session and permission checks apply; presigned URLs are a measured follow-up.
- **Non-goals:** CDN, public buckets, cross-account deduplication, client-side
  encryption, and moving document-extraction tables.

## 5. Expected changes

**Backend trait.** `BlobStore` with `put`, `get`, `get_range`, `delete`,
`stat` and `list_prefix`; a local backend over the current directory and an S3
backend. Candidate client: `aws-sdk-s3` with a Rustls client, or an equivalent; the plan
fixes no version or feature list until the ADR verifies the published crate surface.
The local backend stays the default for single-host installs.

**Keys.** `accounts/<account_id>/attachments/<sha256>` for content-addressed bytes;
derived extraction artifacts stay local and are regenerable. A small
`attachment_objects` table (control schema 9) records `(account_id, sha256, bytes,
backend, created_at_ms)` so GC and verification do not list the bucket on every pass.

**Upload.** Stream the request to a temp file under the 25 MiB cap, hash while writing,
then `put`; an interrupted upload leaves no visible object. Duplicate bytes within an
account reuse the key.

**Read.** Proxy through the authenticated route with `Range` support; on a miss, fetch
the object, verify the hash and cache it in a bounded local cache (1 GiB default,
evictable). A hash mismatch is a 500 with a named code and a metric, never a served
object.

**Migration.** `eggui attachments migrate --account A --to s3` copies each object,
verifies the hash, records the row and flips the account's backend; the local copy is
retained until a verified sweep. `doctor` reports accounts with objects missing from
the backend or with a hash mismatch.

**GC and lifecycle.** The existing Library GC deletes the object and the row; the bucket
lifecycle expires incomplete multipart uploads and noncurrent versions.

**Backup.** The backup command stops carrying attachment bytes for an S3-backed account
and records the bucket and object count instead; the restore verifies that the bucket
holds every referenced hash.

**Docs.** `docs/hosting-deployment.md` gains the bucket configuration, credential
handling, the migration command and restore verification; the README data-and-privacy
note states that attachment bytes leave the node.

## 6. Work packages

1. **ADR and configuration.** Bucket, region, endpoint, credentials file, TLS trust,
   and the refusal to start when an S3-backed account has no reachable bucket.
2. **Trait and local backend.** Contract suite; the local backend must pass it before
   any S3 code is written.
3. **S3 backend.** Put, get, range, delete, stat, list prefix, retries and timeouts.
4. **Upload and read paths.** Streaming, hashing, temp files, range proxy, cache,
   mismatch handling.
5. **Schema 9 and migration.** Object rows, per-account backend, the migrate command,
   the verification sweep.
6. **Backup and doctor.** Byte-less backup for S3 accounts, restore verification,
   mismatch reporting.
7. **Failure drills.** Bucket unreachable, slow, and returning a corrupted object.

## 7. Crash, cancel and concurrency semantics

An upload crash leaves a temp file that a startup sweep removes; no partial object is
visible because the key is the hash. A read during a bucket outage serves from the
cache when present and returns 503 otherwise. A migration interrupted mid-account
leaves the account on the local backend; the sweep resumes from the recorded hashes.
GC and migration do not run concurrently for one account: both take the account lease
from H013.

## 8. Migration and compatibility

Control schema 9 is additive. Content schema is unchanged; `library_assets` and
`message_attachments` keep their rows. Portable export still excludes bytes, so an
import needs the bucket or the local copy. A binary without this plan refuses a
configured S3 backend rather than writing bytes locally in an S3 account.

## 9. Tests and verification

Focused: trait contract on both backends; hash mismatch; range requests; cache eviction;
GC deletes one object and leaves a referenced one; migration resumability; backup
without bytes and restore verification. Integration: a local S3-compatible server in CI
(MinIO or an equivalent) behind `EGGUI_TEST_S3`; skip and record otherwise.

`@sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 attachment
EGGUI_TEST_S3=1 cargo test -p eggui-server --bin eggui -- --test-threads=1 blob_s3
`@

## 10. Acceptance

1. An account on the S3 backend uploads, lists, downloads, ranges and deletes an
   attachment without touching the node's attachment directory.
2. A corrupted object is refused with a named error and never served.
3. Migration copies every object with a verified hash and is resumable; a failure leaves
   the account on its previous backend.
4. GC removes an unreferenced object and keeps a referenced one; the bucket lifecycle
   expires incomplete uploads.
5. A backup of an S3-backed account contains no attachment bytes and its restore verifies
   the bucket holds every referenced hash.
6. The local backend still passes the same contract suite and remains the default.
7. No credential appears in the database, a log, an export or a browser response.

## 11. Stop conditions

Stop and re-scope if: a read must bypass authentication to work; a hash mismatch can be
served; migration cannot be verified per object; the bucket becomes required for a
single-host install; or the client dependency cannot be pinned and audited.

## 12. Closure evidence and handoff

The closure record names the ADR, the bucket configuration, schema 9, the contract-suite
output on both backends, the migration and failure drills, the backup evidence and the
full gate output. It states whether a real S3-compatible service ran. H015 uses the
bucket as the replication target if that option is chosen.
