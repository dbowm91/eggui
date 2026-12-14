# Hosting Roadmap

Status: **accepted direction**, 2026-12-07. [ADR-0042](../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md)
and [ADR-0043](../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
are **accepted** by owner decision. H001–H003 are **closed**; H004 and H005 are
**conditionally closed** (2026-12-08) with closure records. The H004 store-suite
load-sensitive p95 guard failed, as it did at the pre-hosting baseline `aa21f0f`;
H005's public-URL browser gate ran and passed over real HTTPS in front of a
local proxy, and the committed systemd unit booted in a Linux guest and was
still active after a real reboot, but the committed launchd unit was never
booted, because this host cannot create the account the plist requires. The
aggregate browser suite is green: [Chat M021](../closure/chat/021-status.md)
corrects, in the product, the owner-message routing defect that 14 of its 15
failures had exposed, and the suite now runs **248 tests: 247 passed, 1 skipped,
0 failed** (16.4m, exit 0). That shared gate no longer precedes this milestone
line; the store suite's p95 guard does, so it is recorded as a known limit rather
than claimed as green.

A scale line H006–H015 was planned on 2026-12-11 from the
[capacity review](../research/2026-12-11-multi-tenant-capacity-and-scaling.md):
H006–H010 cover measurement and the single-node hot paths. H006, H007, H008 and H010 are
**conditionally closed** (2026-12-11 and 2026-12-12) with closure records, and **H009 is
closed** (2026-12-12): a tick over 200 accounts opens one runtime in 1.13–1.14 ms
against 1.07 ms at one account. **H011 is closed** (2026-12-12): one contract suite of 25 checks runs
against both backends, and the cross-process revocation, shared-limit, lease-expiry and
secret-absence proofs pass. The owner accepted all four ADRs
on 2026-12-12 — [ADR-0045](../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md),
[ADR-0046](../adrs/ADR-0046-control-plane-storage.md),
[ADR-0047](../adrs/ADR-0047-attachment-object-storage.md) and
[ADR-0048](../adrs/ADR-0048-content-plane-high-availability-criteria.md). **H012 is closed**
(2026-12-12, with a closure record): two real content nodes behind one router
serve disjoint accounts, a move is quiesced and hash-verified, a request for
the other node's account is refused before its database opens, and a drained
node accepts no new account. **H014 is closed** (2026-12-12, with a closure record: a
real MinIO server proved the bucket round trip, the corrupted-object refusal, the
resumable migration and the byte-less backup) and **H015 is closed**
(2026-12-12, with a closure record: the evidence note is delivered and the owner accepted
ADR-0049 the same day, so option C is the supported default and the per-account backup
interval is a setable value, with 24 hours as the default and the interval ADR-0049 accepts for hosted
accounts) and **H016 is conditionally closed** (2026-12-13, with a closure record:
the setable per-account interval with a 24-hour default, the scheduled backup that
writes the account's bundle through the existing export path, per-account staleness
with the stale count in readiness, and a real drill that restored a 1-GiB bundle into
a second directory and measured the RPO, the RTO and the exact loss; three follow-on
findings remain — a failed backup takes the queue's short backoff instead of its own
interval, a stored out-of-range interval is held to a bound rather than to the
default, and the guide's "consistent image of the account" is true of the database
and not of the tree — and H017 is ready to close them). No capacity figure in that review is
measured; H006 exists to replace it.

**H017 — H016 corrective: a retry at the interval, a corrupt value at the default, and an export that says what it copies** (storage operations; **ready** 2026-12-14, corrective to H016, which is conditionally closed pending it). A failed backup retries on its own interval instead of the queue's 1 s–8 s backoff, so a bundle whose freshness write failed once is not re-exported four more times within seconds. A stored interval outside the accepted range falls back to the 24-hour default instead of the nearest bound, so a hand-written `0` cannot ask for back-to-back backups. The guide and `export_account`'s doc say the snapshot is a consistent image of the database rather than of the account, because the tree is copied before it, and a live backup is not quiesced. No schema, no migration, no bundle format and no route move, so the drill's measured RPO and RTO stand. See
[H017](../implementation/hosting/017-h016-corrective-backup-retry-and-export-truth.md).

Baseline `7c58094` plus the uncommitted Integration M019 working tree.

## Owner / invariants

Turn a loopback-only single-owner app into a daemon that one person can
self-host on a server and that can also serve a public installation with several
accounts, without abandoning the current single-owner experience.

- One account is one owner: one username, one password hash, one role, one data
  root, one set of conversations, memory, bots and providers.
- Authentication is default-deny. A route without a declared session and
  permission requirement is a startup error.
- The default `admin`/`admin` credential is a bootstrap, not a deployment:
  a non-loopback listener is refused while the password is still default.
- The admin console never reads another account's content. Audit records
  actions, not transcripts.
- Provider secrets never leave the server and never enter an export, a log, a
  screenshot or another account's file.
- Per-account isolation is a directory boundary, not a predicate that every
  query must remember.
- One process owns one data directory, and from H012 one node owns an account's
  content at a time. The scheduler never runs twice for an account.
- Existing single-owner data is adopted by copy, verified, and left intact as a
  rollback until the owner deletes it.
- A public deployment is HTTPS-only, and TLS terminates upstream: a reverse
  proxy, a cloud load balancer or a WAF, never this process. Plain HTTP on a
  non-loopback interface is refused at startup.
- Limits protect the administrator's own keys, not the user's choice: a quota
  applies only to a granted global provider. A BYO provider is never counted or
  refused.

### Scale-line invariants (H006–H015)

- A capacity claim requires a measured baseline from H006; no modelled envelope is
  quoted as fact.
- One node owns an account's content at a time; an account directory is never writable
  from two nodes or from shared storage.
- The control plane is the only shared state; content is never shared between nodes.
- Sharding is by account, never by request.
- A move is quiesced, hashed and generation-checked; a failed move leaves the account
  where it was.
- Sessions, rate limits and quotas are enforced once at the control plane after H011;
  before it, one node is the whole installation.
- The content store changes last; H015 decides on evidence, not preference.

## Milestones

**H001 — The account boundary: bootstrap admin, sessions and login** (security;
ready — ADR-0042 accepted 2026-12-07). Schema: a new `control.sqlite3`, version 1. One
administrator created on first run as `admin`/`admin` with a forced change;
Argon2id hashes; opaque server-side sessions in an `HttpOnly` cookie; login,
logout, me and change-password routes; default-deny middleware over all 226
existing routes; `#/login` and the forced-change screen; a login helper for all
55 Playwright specs; the ADR-0029 schema and generated client change. The
existing content database is untouched and still single-tenant. See
[H001](../implementation/hosting/001-account-boundary-bootstrap-sessions-and-login.md).

**H002 — Tenant isolation and account provisioning** (security and storage;
blocked on H001 closure — ADR-0043 accepted 2026-12-07). Control schema version 2 and the per-account
data root; `AccountPaths`; an `AccountRuntime` registry that replaces the single
`AppState` content services; lazy open with a 32-database bound; multi-account
workers and scheduler; account-scoped caches and leases; a one-time adoption of
the legacy database and directories; a minimal `#/admin` users list that creates
and disables accounts and sets the builtin `admin`/`user` role; server backup,
restore and `doctor` coverage. See
[H002](../implementation/hosting/002-tenant-isolation-and-account-provisioning.md).

**H003 — Roles, custom permissions, audit and the full admin console** (security
and UI; blocked on H002). Control schema version 3. A server-side permission
catalogue, custom roles as named permission sets, per-route permission
declarations, immediate revocation, account password reset, session listing and
revocation, the audit view and the complete `#/admin` surface. See
[H003](../implementation/hosting/003-roles-permissions-audit-and-admin-console.md).

**H004 — Provider access: per-account BYO, global providers and quotas**
(capability; **conditionally closed**, 2026-12-08; control schema version 4, plus the content-store migrations 0068 and 0069 that this plan's §8 does not anticipate).
Delivered per-account `providers.toml`; an admin-managed global provider
catalogue whose secrets live only in a private server file; account and role
grants enforced at dispatch; model-picker labelling; usage attribution; a daily
token cap over granted global-provider use only; and admin-settable storage and
coding-workspace limits. BYO providers stay unlimited. The store-suite
load-sensitive p95 guard failed, as it did at the pre-hosting baseline `aa21f0f`.
A concurrent-upload deadlock that this milestone's storage-quota work
introduced was found by running the gates and fixed, with a regression test. The
aggregate browser suite is green with [Chat M021](../closure/chat/021-status.md):
**248 tests, 247 passed, 1 skipped, 0 failed** (16.4m, exit 0).
Hard: H002 closed. See [H004](../implementation/hosting/004-provider-access-byo-global-and-quotas.md)
and the [closure record](../closure/hosting/004-status.md).

**H005 — Hosted daemon and remote access** (operations; **conditionally
closed**, 2026-12-08; no content-schema change). Delivered non-loopback bind
behind an HTTPS public URL and trusted TLS-terminating proxy; origin and Host
allowlists; secure cookies and HSTS; login and API rate limits; a data-directory
process lock; systemd and launchd units; health and readiness; device-session
management; upgrade, backup and restore documentation; and `eggui doctor`
checks. The public-URL browser gate ran and passed 4/4 over real HTTPS through
an ephemeral tunnel in front of a local proxy, and the committed systemd unit
booted in a Linux guest and was still active after a real reboot with the
installed file byte-identical to the committed one. The committed launchd unit
was never booted, so §10 item 9 is half met. The trusted proxy is the loopback peer, and
the owner confirmed on 2026-12-08 that it stays loopback-only rather than gaining a
non-loopback allowlist, so the proxy and the app are assumed to share a host. The
aggregate browser suite is green with [Chat M021](../closure/chat/021-status.md):
**248 tests, 247 passed, 1 skipped, 0 failed** (16.4m, exit 0).
Hard: H001 and H002 closed. See
[H005](../implementation/hosting/005-hosted-daemon-and-remote-access.md) and the
[closure record](../closure/hosting/005-status.md).

**H006 — Capacity instrumentation and the load harness** (observability;
**conditionally closed**, 2026-12-11). A bounded metric registry with a closed label set and an administrator-only
Prometheus text route; a load harness with an embedded mock provider and four scenarios
(idle, stream, replay, CRUD); and the baseline report every later plan is judged against.
No schema, no external dependency. See
[H006](../implementation/hosting/006-capacity-instrumentation-and-load-harness.md).

**H007 — Store connection lifecycle and pragma profile** (storage performance;
**conditionally closed**, 2026-12-11). Delivered a bounded per-account connection pool
(`EGGUI_STORE_POOL`, default 4, clamped 1–16), one pragma profile per connection
(`synchronous=FULL`, 8 MiB page cache, memory temp store), an exclusive path for
whole-database operations, and the descriptor footprint in `doctor`. SQL text,
transactions and durability are unchanged. No schema. Connection reuse is proven by a
test, but the plan's three measurement items — opens per operation, p95 on `crud` and
`stream`, and a busy count under `stream-50` — were **not measured**, so no later plan
may quote them. Corruption handling is best effort and documented as such. See
[H007](../implementation/hosting/007-store-connection-lifecycle-and-pragma-profile.md)
and the [closure record](../closure/hosting/007-status.md).

**H008 — Event journal coalescing and batched replay** (streaming performance;
**conditionally closed**, 2026-12-11). Text deltas coalesce into one event per 100 ms or
8 KiB window, the persisted sequence is renumbered once per emitted event, replay serves
the batch it fetched with one query for up to 500 events and a one-second keep-alive, and
a cancel flushes buffered text before the terminal event. Event JSON, version,
`synchronous=FULL` and the client contract are unchanged. No schema. Five of six
acceptance items are met; p95 first-event latency is **not measured**, because H006 left
no baseline. **Two of the three metric families the plan names do not exist** and were not
added, so append and flush cost stay unobservable, and the capacity runs were not made.
See [H008](../implementation/hosting/008-event-journal-coalescing-and-batched-replay.md)
and the [closure record](../closure/hosting/008-status.md).

**H009 — Due-work scheduling and account schema inventory** (scheduling and upgrades;
**closed**, 2026-12-12). Control schema 5: an `account_schedule` index with
leases, so a worker tick costs the work that is due rather than the number of accounts.
The five ticking loops read it, producers pull a row forward when a task, a wake or an
extraction is created, and a seeding pass keeps an account that predates the index from
being stranded. Content-schema visibility reaches `readyz`, `doctor` and
`eggui migrate --accounts all`. The due query returns **one row among 200 accounts in
0.66–0.71 ms**, and a tick over those accounts opens **one** runtime in **1.13–1.14 ms**
warm against **1.07 ms** for one account, 6–7% above it and inside the plan's 20%
bound. Closing the record
found and fixed four defects: the admin account-create route left a new account with no
schedule row, the tick re-read every account to resolve a claim it had already made, the
due counter counted visits rather than due rows, and the content-schema write repeated on
every open. See
[H009](../implementation/hosting/009-due-work-scheduling-and-account-schema-inventory.md)
and the [closure record](../closure/hosting/009-status.md).

**H010 — Static asset delivery** (web delivery; **conditionally closed**, 2026-12-11).
Delivered immutable caching for hashed assets, revalidation for the entry document, gzip
with a bounded in-memory cache, and a dist byte budget now enforced in CI. No new
dependency. The owner raised the budget on 2026-12-11 to **20 MB total and 4 MB per
asset** rather than shrink the five referenced pet PNGs, which would have been a visual
change: the tree stays at 19.01 MB and the gate passes with about 1 MB of headroom, so
**no byte was cut**. The browser gate now passes **3 of 3** against a real server,
and running it corrected three readings of item 4: a response event is not a
re-download (`immutable` saves bytes, not requests, on a reload), the first load keeps
fetching after the sidebar mounts, and Chromium's reload sends no `If-None-Match`.
See
[H010](../implementation/hosting/010-static-asset-delivery.md) and the
[closure record](../closure/hosting/010-status.md).

**H011 — Shared control plane and distributed limits** (control-plane storage;
**closed** 2026-12-12; H009 closed 2026-12-12 and ADR-0046 accepted 2026-12-12). A Postgres control
store behind the existing contract, a session cache with a 30-second revocation bound, shared token
buckets and SSE leases, a one-statement quota claim, and a verified cutover with a receipt and a
rollback window. Control schema 6. The SQLite single-host backend remains and is still the default.
The closure added one contract suite of 25 checks run against both backends, and it found a real
defect: a fresh Postgres plane seeded no builtin roles, so every account lookup found nothing. See
[H011](../implementation/hosting/011-shared-control-plane-and-distributed-limits.md) and the
[closure record](../closure/hosting/011-status.md).

**H012 — Account placement, routing and node lifecycle** (topology; **closed** 2026-12-12, with a
[closure record](../closure/hosting/012-status.md); H011 closed 2026-12-12 and ADR-0045 accepted 2026-12-12). A node registry, account placement with
generations, a stateless router that proxies by account, a node-side ownership check,
quiesced account moves with hash verification, and per-account backups. Control schema
7. Two real content nodes behind one router serve disjoint accounts; a move carries a
verified per-file hash manifest; a request for the other node's account is refused
before its database opens; a drained node accepts no new account. Automatic failover
is not delivered; a lost node is restored from the last per-account backup. See
[H012](../implementation/hosting/012-account-placement-routing-and-node-lifecycle.md).

**H013 — Background worker fleet** (process topology; **closed** 2026-12-12, with a [closure record](../closure/hosting/013-status.md); H012 closed 2026-12-12 and H011 closed 2026-12-12).
A durable work queue partitioned by placement node, per-account leases, drain,
backoff and an admin view; web nodes run no background work when `--no-workers` is set.
Control schema 8. Two real workers process 100 due items exactly once, an expired
lease is retried without a duplicated run, a worker refuses work placed on
another node, a web node with `--no-workers` runs nothing, and readiness reports
the queue and answers 503 once it is more than five minutes overdue. See
[H013](../implementation/hosting/013-background-worker-fleet.md).

**H014 — Attachment object storage** (blob storage; **closed** 2026-12-12, with a
[closure record](../closure/hosting/014-status.md); H011 closed 2026-12-12 and ADR-0047 accepted 2026-12-12). A `BlobStore` with a local and an S3 backend, content-addressed
keys, authenticated proxy reads, a resumable migration, and backups that stop carrying
bytes. Control schema 9. A real MinIO server proved the round trip: an account on the
bucket backend kept its bytes out of the node's attachment directory, a corrupted object
was refused with `attachment_hash_mismatch` and never served, a migration was verified
and resumable, and a failed copy left the account on its previous backend. The S3 client
signs its own SigV4 because `aws-sdk-s3` needs a newer compiler than the workspace pins;
the live proof found two defects in it, a signing key derived without the `AWS4` prefix
and an `accept` header the signature did not cover, and both are now regression-tested.
See
[H014](../implementation/hosting/014-attachment-object-storage.md).

**H015 — Content-plane HA: a decision spike** (storage architecture; **closed** 2026-12-12, with a
[closure record](../closure/hosting/015-status.md); H011 closed 2026-12-12, ADR-0048 accepted
2026-12-12 and ADR-0049 accepted 2026-12-12). Measures per-tenant SQLite with WAL shipping,
a Postgres content store, and cells with backup/restore only; produces a research note
and a draft ADR. It changes no product code. The evidence note is delivered and the owner
accepted [ADR-0049](../adrs/ADR-0049-content-plane-ha.md) on 2026-12-12: option C — per-account
SQLite with the H012 backup/import path — is the supported default, and the per-account
backup interval is a setable value, with 24 hours as the default and the interval ADR-0049 accepts for
hosted accounts. The 10-GiB H012 import ran in 408.44 s and the 1-GiB import
in 42.10 s on one host against a debug-profile synthetic corpus; those are local
observations, not service objectives. See
[H015](../implementation/hosting/015-content-plane-ha-spike.md).

**H016 — Scheduled per-account backups and the RPO drill** (storage operations; **closed** 2026-12-13,
with a [closure record](../closure/hosting/016-status.md); ADR-0049 accepted 2026-12-12,
H011, H012 and H013 closed). Turns the accepted interval into
a fact of the running system: a setable per-account interval with a 24-hour default, a
scheduled job that writes the account's bundle through the existing export path and
advances its freshness record, monitoring that judges each account against its own
interval, and a restore drill that replaced the interval with a measured RPO and RTO.
The drill ran against a real 1-GiB account and restored a real bundle into a second
directory: the scheduled backup took 68.7 s, the restore took 2.7 s, and the exact
loss was 16 messages and 16 run events, measured by identity rather than by timestamp.
The control-plane schema stayed at 9 and the content schema did not move. The work
also found and fixed three defects — a worker that could never start against a live
node, a bundle that carried the database's write-ahead log and could revert rows on a
restore, and a drill harness that never finished a run. See
[H016](../implementation/hosting/016-scheduled-per-account-backups-and-rpo.md).

## The close-first items outside this subsystem

The 2026-12-07 competitive review raised five gaps. Three are planned outside
the hosting line and can land on the single-tenant tree:

- **Policy UI over capability grants** —
  [Bots M029](../implementation/bots/029-capability-policy-modes.md): allow /
  ask / block modes over the shipped MCP-invocation grant surface, without
  weakening ADR-0020. Ready.
- **Demonstration capture** —
  [Bots M030](../implementation/bots/030-demonstration-capture.md): an
  owner-chosen run becomes a bounded, redacted playbook **draft** without a
  model call. **Conditionally closed** (2026-12-08; [closure record](../closure/bots/030-status.md)).
  A browser gate captures a completed run as a draft from the bot memory panel
  and shows that the capture never promotes it. Acceptance item 1 is met only
  on the per-step-evidence path; fallback
  tool-call steps carry no evidence and deterministic admission refuses the
  draft. The store suite's p95 guard is still red, for a reason that predates
  this milestone; the aggregate browser suite is green with
  [Chat M021](../closure/chat/021-status.md).
- **Owner task queue** —
  [Autonomy A014](../implementation/autonomy/014-owner-task-queue.md): a
  read-only items view with status, assignee, budget, verification and
  deliverables. Ready.

The other two — the remote surface and the always-on story — are H001/H005 and
H002, because they cannot be honest without authentication and a supervised
process.

## Later decisions, not planned

Billing and metering in currency; email delivery and self-service password
reset; OIDC/SSO; built-in TLS and ACME; open self-registration and verification;
team or organisation accounts; admin impersonation or cross-account content search; a Telegram, Lark
or Feishu messaging bridge; Windows service units. Each is a new ADR when it is wanted.
A Postgres control plane, multi-node placement, attachment object storage and
content-plane HA are no longer deferred: they are H011, H012, H014 and H015, with
H013 moving background work onto a worker fleet; each is blocked on the ADR its plan
names.

## Acceptance and risks

The line is accepted only when a fresh install reaches the login screen with the
default credential, forces a change, refuses a non-loopback bind while the
default stands, refuses a public bind without an HTTPS public URL and proxy
trust, and lets an admin create a second account whose data is invisible to the
first. The measured risks are cross-tenant leaks through shared process
state (caches, notifies, browser profiles, preview grants), SQLite file-descriptor
and lock pressure at 32 open databases, lazy migrations across many accounts, and
proxy trust mistakes. Each plan carries its own gate; no gate is satisfied by a
unit test alone for a boundary that a browser can reach.

The scale line adds its own risk register: a modelled envelope that the H006 benchmark
contradicts; a connection pool that increases lock contention instead of reducing it; a
coalescing window that loses the last words of an answer on a crash; a control plane
that becomes a single point of failure without an HA Postgres; an account move that
strands bytes on a failed node; and a Postgres content-store estimate that understates a
41k-line rewrite. Every plan carries a stop condition, and every closure record must
state which numbers were measured and which were not.
