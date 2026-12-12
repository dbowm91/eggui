# ADR-0047 — Attachment object storage

Status: **accepted**, 2026-12-12 by owner decision. It is the object-storage
decision [H014](../implementation/hosting/014-attachment-object-storage.md) needed.
H014 stays blocked on
[H011](../implementation/hosting/011-shared-control-plane-and-distributed-limits.md),
so acceptance removes the ADR blocker only.

Related: [ADR-0043](ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
(the per-account data root this changes), [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md)
(local first), [attachments](../../architecture/attachments.md),
[hosting roadmap](../subsystems/hosting-roadmap.md).

## Context

An attachment is a file inside the account's data root, written through
`AttachmentStore`, with its metadata row in the account's content database. That is
correct for one node and wrong for three reasons at more than one:

1. **A move copies bytes.** ADR-0045 moves an account by copying its directory, so
   a tenant with gigabytes of attachments takes the same time and the same disk
   headroom as a tenant with none, twice.
2. **A backup copies bytes.** Per-account backup is the restore story, and it
   currently carries every attachment with it.
3. **A node's disk is a tenant's ceiling.** A large tenant is placed by disk
   capacity, which couples placement to content size for no benefit.

None of this needs a rewrite of the content schema. The metadata row already names
the attachment by id, byte length, media type, name and SHA-256.

## Decision

1. **A `BlobStore` trait owns blob bytes, with two backends.** A local backend
   keeps the shipped on-disk layout, so a self-hosted install is unchanged. An
   S3-compatible backend stores the same bytes in object storage. The trait is the
   seam; no handler talks to a bucket directly.
2. **Keys are content-addressed.** A key is derived from the attachment's SHA-256,
   so identical bytes are stored once per account scope and an upload that already
   exists is not written twice. The existing SHA-256 column is the key source; no
   new hash is introduced.
3. **Reads are proxied and authenticated, never presigned URLs.** The browser
   never holds a bucket credential and never receives a long-lived URL that
   outlives the session. ADR-0042's session is the authorisation, and the proxy
   applies the same account boundary as every other route.
4. **A migration is resumable and never destructive first.** Moving an account's
   blobs to the object backend writes the new copy, verifies it against the
   recorded hash, records its key, and only then removes the local file. A failed
   migration leaves the local file in place and the attachment readable.
5. **A backup stops carrying bytes.** A backup records the metadata and the blob
   keys, so a restore re-links the keys rather than copying the attachments. A
   local-backend install still copies its files, because there is nothing else to
   link to; the plan must say which story it is testing.
6. **The local backend stays supported indefinitely.** A self-hosted installation
   is the primary case in ADR-0001's stance and does not need a bucket.

## Alternatives considered

- **Keep attachments local and accept the copy cost.** No new dependency and no
  migration. Rejected as the permanent answer because it makes a tenant's disk
  size a placement input and a backup size a recovery time, but it stays the
  default until H014 lands.
- **Store blobs as database rows.** Simplest transactionally and inherits backup
  and integrity for free. Rejected: it inflates the content database that ADR-0043
  keeps small enough to move, and SQLite is a poor container for large binary
  pages.
- **Presigned URLs straight to the browser.** Fewer bytes through the server and
  no proxy. Rejected because ADR-0042 and the tenant boundary both require the
  server to authorise the read, and a presigned URL is a capability that outlives
  the session that created it.
- **A shared POSIX filesystem for attachments.** No new dependency and no API
  change. Rejected for the same reason as the content directory: locking and
  durability over a network filesystem are not something this project will depend
  on.

## Consequences

Compatibility: the local backend keeps the on-disk layout and every existing
attachment stays readable. The S3 backend is a new external hard dependency for
installations that choose it, and no dependency at all for those that do not. The
content schema is unchanged, because the metadata row already carries the hash
this decision keys on.

Affected subsystems: attachments, backup and restore, accounts, deployment,
`doctor`, and the attachment routes.

What this ADR does **not** authorize: a CDN, direct browser access to a bucket, or
moving attachments between accounts.
