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
accounts) and **H016 is closed** (2026-12-13, with a closure record:
the setable per-account interval with a 24-hour default, the scheduled backup that
writes the account's bundle through the existing export path, per-account staleness
with the stale count in readiness, and a real drill that restored a 1-GiB bundle into
a second directory and measured the RPO, the RTO and the exact loss; three follow-on
findings — a failed backup took the queue's short backoff instead of its own interval,
a stored out-of-range interval was held to a bound rather than to the default, and the
guide's "consistent image of the account" was true of the database and not of the
tree — were closed by H017 on 2026-12-14). No capacity figure in that review is
measured; H006 exists to replace it.

**H017 — H016 corrective: a retry at the interval, a corrupt value at the default, and an export that says what it copies** (storage operations; **closed** 2026-12-14, with a closure record, corrective to H016, whose condition it discharged). A failed backup retries on its own interval instead of the queue's 1 s–8 s backoff, so a bundle whose freshness write failed once is not re-exported four more times within seconds. A stored interval outside the accepted range falls back to the 24-hour default instead of the nearest bound, so a hand-written `0` cannot ask for back-to-back backups. The guide and `export_account`'s doc say the snapshot is a consistent image of the database rather than of the account, because the tree is copied before it, and a live backup is not quiesced. No schema, no migration, no bundle format and no route move, so the drill's measured RPO and RTO stand. See
[H017](../implementation/hosting/017-h016-corrective-backup-retry-and-export-truth.md).

The 2026-12-14 audit of H011–H017 found four corrective lines, all **closed** (2026-12-14, each with a closure record):

**H018 — H011 corrective: the control-plane cutover copies every table at schema 9** (control-plane storage; **closed** 2026-12-14, with a [closure record](../closure/hosting/018-status.md); corrective to H011). The audit found the cutover's copy list omitted schema-8 `work_items` and `account_lease` and schema-9 `attachment_objects`, and the receipt and rollback list also omitted schema-7 `nodes`, `account_placement` and `account_move`, so a current cutover lost rows and did not receipt them. H018 adds the six tables, a fail-closed schema-vs-list guard and schema-9 copy, emptiness, receipt and rollback gates; no schema or migration change. The cutover, receipt and rollback now cover all eighteen tables and the new tests fail on `1255777`. See [H018](../implementation/hosting/018-h011-corrective-control-cutover-schema-coverage.md).

**H019 — H013/H016 corrective: work-item leases renew, stale writers are fenced, and readiness sees a dead worker** (work-queue concurrency; **closed** 2026-12-14, with a [closure record](../closure/hosting/019-status.md); corrective to H013 and H016). A 68.7-second backup outlived the 60-second work-item lease because only the account lease was renewed; the item was reclaimed, rescheduled and rerun, and stale dispositions could overwrite a new claim. A panicking handler leaked its account, and readiness stayed green for a kind whose sole item was an expired leased row. H019 renews and fences the work-item lease with the existing `attempts` value, releases accounts on join errors, counts expired leases in the stall rule and adds real long-handler gates; no schema change. All gates pass on SQLite and Postgres and the new gates fail on `1255777`. See [H019](../implementation/hosting/019-h013-h016-corrective-work-lease-renewal-and-readiness.md).

**H020 — H014 corrective: attachment deletes, shared hashes, cache and restore verification** (blob lifecycle; **closed** 2026-12-14, with a [closure record](../closure/hosting/020-status.md); corrective to H014). The audit found HTTP and rollback deletes removed the content row before `AttachmentBackend::delete` read its metadata, so the bucket object and catalogue row stayed; shared content-addressed bytes were deleted with the first attachment; the 1 GiB read cache was unused; a control read failure silently fell back to the node disk; and `eggui account import` never verified the bucket. H020 makes deletes metadata-driven and reference-safe, wires the cache, fails closed on the backend setting, checks credentials-file permissions, carries S3 object hashes in the manifest and verifies them on import and restore; no schema change. Live MinIO gates pass and ten new gates fail on `1255777`. See [H020](../implementation/hosting/020-h014-corrective-attachment-lifecycle-and-restore-verification.md).

**H021 — H011/H012 corrective: session-cache outage, one rate charge, and H012 closure truth** (authentication and closure reconciliation; **closed** 2026-12-14, with a [closure record](../closure/hosting/021-status.md); corrective to H011 and H012). The audit found the session cache propagated a failed epoch read and failed cached sessions after five seconds instead of serving to the 30-second TTL; the router and the node both charged the account rate bucket; and H012's closed record said all seven items were proved while its table marked three partly proved and its router trust token was unimplemented. H021 serves cached sessions through epoch failures, enforces the account budget once at the node, adds SSE, move-content and drain proofs, implements the router trust token (`EGGUI_ROUTER_TOKEN_FILE`) and reconciles the H011/H012 records; no schema change. The cache, double-charge and token-refusal gates fail on `1255777`. See [H021](../implementation/hosting/021-h011-h012-corrective-session-cache-rate-and-h012-record.md).

The 2026-12-14 scalability audit of H011–H021 found the remaining scale gaps: no measured release capacity baseline; no router-served static/login front door; spoofable or duplicated client-address/rate accounting and uncleaned rate buckets; soft-capped content nodes reporting no real capacity and a blanket router refusal; hot-path authorization reads/writes and fixed pools; O(all-account/all-work-item) readiness, admin listings, backup projection and worker claims; buffered/uploads under a node-wide lock, per-account caches and synchronous Argon2; unmeasured backup/RPO at 1/10/50 GiB; and non-atomic new-account placement. Eight implementation plans were written on 2026-12-14, with no schema migration and no new accepted ADR; H022–H027 are implemented (2026-12-15), with H028 and H029 still ready: [H022](../implementation/hosting/022-capacity-baseline-and-release-load-measurements.md) (capacity baseline and release measurements; discharges H006–H008 measurement gaps), [H023](../implementation/hosting/023-router-front-door-trusted-client-identity-and-single-charge-limits.md) (router front door, trusted client identity and single-charge limits), [H024](../implementation/hosting/024-control-plane-hot-path-authorization-caches-and-pools.md) (control hot-path caches and configurable pools), [H025](../implementation/hosting/025-content-node-capacity-reporting-runtime-density-and-eviction.md) (content-node capacity reporting, runtime density and admission bounds), [H026](../implementation/hosting/026-bounded-operations-readiness-admin-backup-scheduling-and-worker-fairness.md) (bounded readiness, admin listings, backup projection, worker fairness and retention), [H027](../implementation/hosting/027-request-path-resource-isolation-attachments-cache-and-password-hashing.md) (staged uploads, shared bounded read cache and off-runtime password hashing), [H028](../implementation/hosting/028-backup-throughput-retention-and-rpo-at-scale-evidence-and-decision.md) (backup/RPO at-scale evidence and draft ADR-0050 spike, no product code) and [H029](../implementation/hosting/029-automatic-placement-for-newly-created-accounts.md) (atomic explicit/automatic placement for new accounts). Status summary (reconciled 2026-12-15): H022 and H026 are **conditionally closed**; H023, H024, H025, H027, H030, H031 and H033 are **closed**; H032 is **conditionally closed** (documented query-plan limitation); see [H022](../closure/hosting/022-status.md), [H023](../closure/hosting/023-status.md), [H024](../closure/hosting/024-status.md), [H025](../closure/hosting/025-status.md), [H026](../closure/hosting/026-status.md), [H027](../closure/hosting/027-status.md), [H030](../closure/hosting/030-status.md), [H031](../closure/hosting/031-status.md), [H032](../closure/hosting/032-status.md) and [H033](../closure/hosting/033-status.md). H028 and H029 remain ready, each with its own evidence, gates and stop condition. Automatic failover, rebalancing, WAL shipping/Postgres content storage and shared observability remain deferred in the later-decisions section.

The 2026-12-15 read-only review of H022–H027 at `4875a9d` found defects in the capacity baseline's control-metric process scope, the router's production peer identity, login limiter and static CSP parity, bounded-operation projection paging and cursor commit, and attachment barrier root, local publish durability, cancellation cleanup and cache invalidation. Four corrective lines were implemented on 2026-12-15 (each with its own evidence, gates and stop condition; no schema migration and no new ADR): H030, H031 and H033 are **closed**; H032 is **conditionally closed** with its query-plan limitation recorded; H026's focused admin browser smoke remains unrun.

**H030 — H022 corrective: process-accurate control metrics and documented scope** (capacity measurement and evidence scope; **closed** 2026-12-15, with a [closure record](../closure/hosting/030-status.md); corrective to H022). The router-topology report rows scrape only the content node's control registry, and the eight-family `eggui_control_ops_total` is described as "total control operations". Makes the counted-family scope explicit in metric help, report metadata and evidence prose; adds an opt-in loopback-only router-process metrics listener (or records the stop reason and limits to the label/prose correction); reruns only the two router-topology rows; no schema, public route or ADR change. See [H030](../implementation/hosting/030-h022-corrective-router-process-control-metrics-and-scope.md).

**H031 — H023 corrective: production peer identity, fail-closed login limiting, and router CSP parity** (edge identity, authentication and static headers; **closed** 2026-12-15, with a [closure record](../closure/hosting/031-status.md); corrective to H023). The production `ConnectionInfoExt` peer is never read by the router, so forwarded identity collapses, address charging is zero, canonical forwarding overwrites XFF/proto/host and node admin audit sources are absent; the login limiter drops failures for unseen usernames at 4,096 lockouts; and the router static fallback hardcodes the base app CSP. Shares transport-peer resolution and a CSP builder, makes effective-client charging exactly once in total and the limiter fail closed at capacity, propagates source identity through audit, and discharges H023's baseline negative proofs and browser login smoke; no schema or new ADR. See [H031](../implementation/hosting/031-h023-corrective-production-peer-identity-limiter-and-csp-parity.md).

**H032 — H026 corrective: node-scoped backup projection and success-committed cursors** (control-plane paging and projection scheduling; **conditionally closed** 2026-12-15, with a [closure record](../closure/hosting/032-status.md); corrective to H026). Scheduled backup projection pages all placements globally and filters to the local node, and both backup and schedule projection advance cursors before page work succeeds. Adds a node-scoped placement page using the existing `account_placement_node(node_id, state)` index on SQLite and Postgres (keyset on `account_id`, no schema or new index), switches backup projection to local-node pages and commits both backup and schedule projection cursors only after success (schedule projection stays account-sourced bounded pages unless fixtures require an allowed no-schema node-scoped account query), and adds error-injection plus the 2,000/10,000 multi-node call-count fixtures H026 left unmeasured; no schema. See [H032](../implementation/hosting/032-h026-corrective-node-scoped-projection-and-cursor-commit.md).

**H033 — H027 corrective: canonical attachment barrier, durable staged publication, cancellation cleanup, and cache invalidation** (attachment lifecycle and cache coherence; **closed** 2026-12-15, with a [closure record](../closure/hosting/033-status.md); corrective to H027). Upload publication locks the node base data dir while delete, GC and Library lock a per-account store parent; staged local publish lost `sync_all`; a dropped S3 upload future can leave an un-catalogued object; and GC/sweep and runtime close/eviction skip cache invalidation while the H027 closure claims otherwise. Unifies the node-wide barrier root and backup lock, restores object and metadata sync before rename, adds a reference-safe cancellation guard for local and S3 writes (disarmed after registration), completes GC/sweep and close/eviction/removal cache invalidation, and reconciles the H027 closure; no schema or new ADR. See [H033](../implementation/hosting/033-h027-corrective-attachment-barrier-durability-cleanup-and-cache-invalidation.md).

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

### Scaling-pass invariants (H022–H029)

- A capacity claim requires a measured release baseline from H022; every modelled or unmeasured row is labelled and no synthetic local timing is quoted as a service objective.
- Client identity at the edge is the rightmost trusted forwarded hop; forwarding is canonical and one request is charged once at one layer; the login limiter keys on a bounded effective client address; rate buckets are cleaned in bounded batches without schema.
- Authorization and placement caches never weaken the 30-second session-revocation bound or node ownership/generation fencing; node placement and node-list caches stay within a 2-second TTL and revalidate before placement; session-cache outage behavior remains H021's.
- A content node's own capacity is authoritative: the router does not blanket-refuse at a soft cap; existing accounts, cancels and streams are not starved by a capacity limit; eviction preserves active runtimes or refuses cleanly; runtime/stream/store-cache limits are explicit validated settings.
- Operational paths stay bounded: readiness, admin listings, schedule/backup projection, retention and worker claims are bounded by page, batch, cache or explicit retention, and worker capacity is configurable and fair across enabled kinds.
- Request-path resource use stays bounded per node: uploads stage under a concurrency limit and stream into local or S3 storage, the publication barrier covers only the commit, one node-wide byte/entry-bounded read cache serves bucket accounts with short locks and verified hits, and Argon2 never blocks async runtime workers beyond a bounded permit set.
- Backup/restore at scale is measured before any A/B storage change: ADR-0049 item-4 gates (1/10/50 GiB, 50-stream release, two-host failure/resume, isolation review and bounded migration plan) are evidence gates; draft ADR-0050 decides nothing until the owner accepts it.
- H022–H029 add no schema migration and no automatic failover, rebalance or capacity-weighted placement; new-account placement is atomic, explicit or least-placement among ready fresh content nodes, and existing accounts are not moved.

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

**H022 — Capacity baseline and release load measurements** (capacity measurement; **conditionally closed** 2026-12-15, with a [closure record](../closure/hosting/022-status.md); H006–H008 conditionally closed measurement gaps discharged by this plan; soft H023–H029). Adds bounded measurement instrumentation and a release load harness, runs the named-host release baseline (27 completed report rows), and records unmeasured rows explicitly; `stream-100` is unmeasured because the frozen baseline's shipped HTTP connection cap is 64, and H006's scrape-overhead target was measured and missed. No schema and no intended product behavior change. [H030](../closure/hosting/030-status.md) corrected the counted eight-family scope and added the dual-process router rows (stream summed 23→386; probe summed 24→397 counted operations). See [H022](../implementation/hosting/022-capacity-baseline-and-release-load-measurements.md).

**H023 — Router front door, trusted client identity, and single-charge rate limits** (edge routing and rate accounting; **closed** 2026-12-15, with a [closure record](../closure/hosting/023-status.md); H012 and H021 closed; H031 corrective closed; soft H022, H024). Makes the router serve the static shell and login page, derives the effective client from the rightmost trusted X-Forwarded-For hop with canonical forwarding, charges an address once, keys the login limiter on the bounded effective client, and cleans rate buckets without schema. Integrated at `0d4cf2c` plus static-fallback plugin CSP fix `8c3656b`; [H031](../closure/hosting/031-status.md) closed the corrective with production peer identity, fail-closed limiter, router/node CSP parity, clean-`1255777` baseline negative proofs (4/4 failed as expected) and HTTPS browser login smoke (4/4 passed). See [H023](../implementation/hosting/023-router-front-door-trusted-client-identity-and-single-charge-limits.md).

**H024 — Control-plane hot path, authorization caches, and configurable pools** (control plane; **closed** 2026-12-15, with a [closure record](../closure/hosting/024-status.md); H011, H012, H018–H021 closed; H023 soft/coordination; soft H022, H025). Adds authorization/placement caches bounded by the 30-second revocation and 2-second node-placement TTLs, single-statement rate charging, a SQLite control pool and configurable Postgres pool (`EGGUI_CONTROL_POOL_SIZE`, default 8, 1..=32), and coalesced session-touch writes; no schema. Integrated at `0cc2542`; the recorded H022 baseline vs integrated probe/crud sample shows fewer control operations per request and flat-to-improved p95. See [H024](../implementation/hosting/024-control-plane-hot-path-authorization-caches-and-pools.md).

**H025 — Content-node capacity reporting, runtime density, and admission bounds** (content-node capacity; **closed** 2026-12-15, with a [closure record](../closure/hosting/025-status.md); H011, H012, H013 and H021 closed; soft H022, H026, H029). Reports real open-runtime and active-stream capacity, exposes bounded runtime/stream/store-cache settings, returns named 503 capacity refusals at the node, removes the router's blanket `NodeFull` refusal and transient `node_full` placement reason, and safely evicts idle runtimes; no schema. Integrated at `9af838b`; formatting, warnings-denied clippy, focused gates and the full server suite pass; full-default-density memory remains unmeasured. See [H025 plan](../implementation/hosting/025-content-node-capacity-reporting-runtime-density-and-eviction.md).

**H026 — Bounded operations: readiness, admin listings, backup projection, and worker fairness at scale** (operational scaling; **conditionally closed** 2026-12-15, with a [closure record](../closure/hosting/026-status.md); H009, H011–H013, H016–H021 closed; H032 corrective conditionally closed; soft H022, H024, H025; H029 shares the admin DTO/client; H027 independent). Makes readiness node-scoped with aggregate counts and a ≤60 s single-flight stale-backup count cache, paginates admin accounts/placements/backups, bounds backup and schedule projection with rotating pages and bulk seeding, adds terminal-work retention (`EGGUI_WORK_ITEM_RETENTION_DAYS`, default 30, 1..=365) and configurable fair worker concurrency (`EGGUI_WORKER_CONCURRENCY`, default 4, 1..=32); no schema. Integrated at `c8e065f`; integrated gates and web unit tests pass, and a 10,000-stored-account probe sample records lower control operations and readiness/admin p95. [H032](../closure/hosting/032-status.md) added node-scoped backup projection and success-committed backup/schedule cursors and measured the 2,000/10,000 multi-node fixtures (backup coverage 2,000/2,000 and 10,000/10,000 in 8/40 local-node pages; schedule 8/40 account pages). The focused admin browser smoke remains unrun and the strict per-page database-work bound is unproven because the existing `(node_id, state)` index is followed by an `account_id` sort. See [H026](../implementation/hosting/026-bounded-operations-readiness-admin-backup-scheduling-and-worker-fairness.md).

**H027 — Request-path resource isolation: staged attachment uploads, a shared bounded read cache, and off-runtime password hashing** (request-path isolation; **closed** 2026-12-15, with a [closure record](../closure/hosting/027-status.md); H001–H003, H012, H014, H018, H020, H021 closed; H004 interface — conditionally closed only on the unrelated store-suite p95 guard with its quota/upload path shipped, not discharged here; soft H022, H025, H028). Streams uploads to a guarded staged file under `EGGUI_UPLOAD_STAGING_CONCURRENCY` (default 4, 1..=32; 503 `upload_busy`), streams local/S3 puts from the staged file, narrows the attachment barrier to the publication commit, replaces per-account caches with one node-wide `(account_id, sha256)` cache under `EGGUI_BLOB_CACHE_MIB` (default 1024, 0 disables, 0..=65536; 4096-entry cap), and runs Argon2 off the async runtime under four permits; no schema. Integrated at `bba69c7`; integrated gates and live S3 blob tests pass (62/62 against local MinIO), with latency/memory unmeasured. [H033](../closure/hosting/033-status.md) corrected the canonical node-wide barrier root, restored staged object/metadata `sync_all` before rename, added reference-safe cancellation cleanup and completed delete/GC/sweep/runtime close/eviction/removal cache invalidation; the hard-crash orphan window remains documented and open. See [H027](../implementation/hosting/027-request-path-resource-isolation-attachments-cache-and-password-hashing.md).

**H028 — Backup throughput, retention, and RPO at scale: an evidence and decision spike** (storage architecture evidence; **ready** 2026-12-14; ADR-0049 accepted; H011–H021 closed; soft H022, H026, H027). Measures release 1/10/50-GiB backup/import/restore across local and bucket-backed corpora, 50-stream interference, two-host failure/resume/fencing drills, retention/storage/worker-day synthesis, isolation review and bounded A/B migration outlines, then writes the research note and draft ADR-0050; no product code or schema and no recommendation of A/B without every ADR-0049 item-4 gate. See [H028](../implementation/hosting/028-backup-throughput-retention-and-rpo-at-scale-evidence-and-decision.md).

**H029 — Automatic placement for newly created accounts** (account provisioning; **ready** 2026-12-14; H001–H003, H011, H012, H018, H021 closed; soft H022, H025, H026, H027, H023/H024 TTL coordination). Adds optional explicit `node_id` and atomic account+schedule+audit+placement creation on both backends, with automatic least-placement selection among ready fresh content nodes (tie-break by `node_id`), named 400/409/503 errors, no directory on a non-owning admin node, and no failover or rebalance; no schema. See [H029](../implementation/hosting/029-automatic-placement-for-newly-created-accounts.md).

**H030 — H022 corrective: process-accurate control metrics and documented scope** (capacity measurement and evidence scope; **closed** 2026-12-15, with a [closure record](../closure/hosting/030-status.md); corrective to H022; H022 conditionally closed; H023/H024/H026 conditional or closed consumers; soft H028/H029; no schema). Makes `eggui_control_ops_total`'s eight-family scope explicit in metric help, bench report metadata and evidence prose, corrects the research note/H022 closure "total control operations" wording, adds the opt-in loopback-only router-process metrics listener and reruns only the two router-topology rows; both processes were scraped and measured (stream: content-node 19→272, router 4→114, summed 23→386; probe: 20→294, 4→103, summed 24→397 counted operations); no public route or ADR change. See [H030](../implementation/hosting/030-h022-corrective-router-process-control-metrics-and-scope.md).

**H031 — H023 corrective: production peer identity, fail-closed login limiting, and router CSP parity** (edge identity, authentication and static headers; **closed** 2026-12-15, with a [closure record](../closure/hosting/031-status.md); corrective to H023; H012, H021 closed, H005 proxy surface implemented; soft H022, H024 effective identity; no schema). Shares transport-peer resolution for node and router (reading `ConnectionInfoExt`), makes the router charge the effective client exactly once in total (node token suppression preserved) and treat a missing peer fail-closed, forwards the real client/proto/host for cookie/HSTS/login/audit, propagates source into admin audit, makes the limiter fail closed at capacity instead of dropping unseen-username failures, shares one plugin/worker-aware CSP builder between router and node, and discharges H023's baseline negative proofs and browser login smoke; no schema or new ADR. See [H031](../implementation/hosting/031-h023-corrective-production-peer-identity-limiter-and-csp-parity.md).

**H032 — H026 corrective: node-scoped backup projection and success-committed cursors** (control-plane paging and projection scheduling; **conditionally closed** 2026-12-15, with a [closure record](../closure/hosting/032-status.md); corrective to H026; H009, H011–H013, H016–H021 closed; soft H022, H024, H025; H027 independent; H029 admin DTO untouched; no schema). Adds a node-scoped placement page using the existing `account_placement_node(node_id, state)` index on SQLite and Postgres (keyset on `account_id`, no schema or new index), switches backup projection to local-node pages and makes both backup and schedule projection commit their cursors only after all page work succeeds (schedule projection stays account-sourced bounded pages unless fixtures require an allowed no-schema node-scoped account query), and adds error-injection tests plus the measured 2,000/10,000 multi-node call-count/coverage fixtures (backup 8/40 pages, schedule 8/40 pages, full coverage); the strict per-page database-work bound remains unproven because the existing index is followed by an `account_id` sort, and the H026 admin browser smoke remains unrun; no schema. See [H032](../implementation/hosting/032-h026-corrective-node-scoped-projection-and-cursor-commit.md).

**H033 — H027 corrective: canonical attachment barrier, durable staged publication, cancellation cleanup, and cache invalidation** (attachment lifecycle and cache coherence; **closed** 2026-12-15, with a [closure record](../closure/hosting/033-status.md); corrective to H027; H001–H003, H012, H014, H018, H020, H021 closed; H004 interface untouched; soft H022, H025, H028; no schema). Unifies the node-wide barrier root shared by upload publication, delete, GC/sweep, Library and the backup shared lock, restores object and metadata `sync_all` before rename in `persist_staged`, adds a reference-safe cancellation cleanup guard for local and S3 writes (disarmed after registration) with a live MinIO test, completes cache invalidation on delete/GC/sweep and runtime close/eviction/removal, and reconciles the H027 closure claim; live MinIO cancellation and the focused/full suites pass, while the hard-crash orphan window remains documented and open; no schema or new ADR. See [H033](../implementation/hosting/033-h027-corrective-attachment-barrier-durability-cleanup-and-cache-invalidation.md).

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
  draft. The store suite's p95 guard was still red at closure, for a reason that predates
  this milestone (it passes on the merged tree's serial run); the aggregate browser suite is green with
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

The 2026-12-14 scaling pass leaves these decisions unplanned and ADR-gated: automatic failover, promotion, rebalancing/drain migration and a cell/shard topology (ADR-0045 leaves failover undecided; H029 is placement for new accounts only); production WAL shipping or a Postgres content store (H028/ADR-0050 must first produce ADR-0049 item-4 evidence and an owner acceptance); presigned media or CDN delivery (revisit ADR-0047 first); cross-node observability aggregation, tracing, alerting and remote metrics exposure/auth beyond process-local metrics and bounded readiness (H022/H026 supply instrumentation and readiness only); and capacity-weighted placement or autoscaling (needs H022 measurements and a new placement decision).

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

The 2026-12-14 scaling pass adds its own risk register: leftmost/raw-peer client identity allowing X-Forwarded-For spoofing or proxy bypass; authorization/placement cache TTLs weakening the 30-second session-revocation or node-generation bound; a node capacity refusal or blanket router refusal starving existing sessions, cancels or streams; O(all-account) readiness, admin, projection or claim paths returning at scale; uploads buffering whole bodies or holding a node-wide barrier across network/staging and blocking backups or other accounts; per-account or unbounded caches and synchronous Argon2 exhausting node memory or CPU; backup growth outrunning the 24-hour RPO, storage or worker-day capacity; automatic placement being mistaken for failover or rebalance; and H026/H029/admin DTO changes drifting apart. Every scaling-pass plan carries a stop condition, and every closure record must state which numbers were measured and which were not.

The 2026-12-15 review of H022–H027 adds its corrective risk register: production transport peer identity being dropped by the router wiring (zero address charges, shared keys and insecure cookie/HSTS decisions); a limiter at capacity silently dropping failures for fresh usernames; router static CSP losing plugin/worker parity; global projection scans delaying per-node accounts; projection cursors advancing before page work succeeds and skipping pages until wrap; attachment barrier roots diverging across upload, delete/GC and Library; local staged publication losing fsync; cancelled uploads leaving un-catalogued objects; and cached bytes surviving GC or account eviction. Every corrective plan carries a stop condition, and every closure record must state what was measured and what was not. Status after reconciliation: H030, H031 and H033 are **closed**; H032 is **conditionally closed** (query-plan limitation, H026 admin browser smoke unrun); the H033 hard-crash orphan window remains open and documented. H030, H031 and H033 measured both router processes, baseline negative proofs and live MinIO cleanup respectively; H032 measured 2,000/10,000 local fixtures but not a page-size-bounded database-work proof.
