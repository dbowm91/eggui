# Multi-tenant capacity and the scaling line — evidence and options

Date: 2026-12-11. Baseline: `a8d7a8d` on `feat/reconcile-agent-web-memory-20261122`.
Method: code inspection only. **No benchmark was run and no production traffic was
observed.** Every number in §4 is a modelled range derived from the code paths in
§3; [H006](../implementation/hosting/006-capacity-instrumentation-and-load-harness.md)
exists to replace them with measurements. This note proposes candidate plans; per
[the planning process](../003-planning-process.md) it carries no status and needs no
closure record.

## 1. Question

EggUI's hosted mode serves several accounts from one process
([ADR-0042](../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md),
[ADR-0043](../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)).
What is the capacity of that design for a growing userbase, what are the concrete
bottlenecks, and how should the codebase scale in production without silently
abandoning the isolation model that H001–H005 built?

## 2. What the architecture is today

- **One process, one host.** `eggui serve` binds one listener; a data-directory lock
  refuses a second process on the same directory (`main.rs:23990` is the static
  handler; the lock is described in [hosting deployment](../../docs/hosting-deployment.md)).
  There is no cluster mode and no shared cache.
- **Tenancy is a directory boundary.** One account owns
  `<data_dir>/accounts/<id>/` with its own `eggui.sqlite3`, `providers.toml`,
  attachments, MCP configuration and coding workspaces
  (`accounts/paths.rs:32-60`). Identity, sessions, roles, grants, quotas and
  audit live in a second database, `control.sqlite3` (`eggui-control`).
- **Runtimes open lazily and close under an LRU bound of 32**
  (`accounts/registry.rs:20`, `:106-140`). A runtime with a live run is pinned.
- **Work runs in the web process.** Scheduled tasks, bot wakes, memory extraction,
  library capture and coding maintenance are in-process loops
  (`scheduled_tasks.rs:64`, `library.rs:396/440`, `memory_worker.rs:53/111`,
  `coding/maintenance.rs:25/63`).
- **The control plane is one SQLite file.** Sessions, accounts, quotas and usage
  are read and written through `ControlStore::call`, which opens a connection per
  operation (`eggui-control/src/lib.rs:120-141`, `:603`).
- **Rate limits and SSE stream permits are process-local** and reset on restart, as
  `rate_limit.rs:1-6` states.

## 3. Cost model by path

| Path | Evidence | Operations per unit | Bounded by |
|---|---|---|---|
| Append one provider event | `main.rs:12475-12483` (`next_event_sequence` → `get_run`); `main.rs:12666`; `lib.rs:17755` | 2 connection opens, 2 SELECTs, 1 `BEGIN IMMEDIATE` + INSERT + UPDATE + COMMIT (fsync) | SQLite write lock per account |
| Replay one run event | `main.rs:23520`, `:23560` | 1 query per emitted event although 500 are fetched | connection setup |
| Idle SSE stream | `main.rs:23549-23555` | 1 query every 150 ms | connection setup |
| Any store call | `lib.rs:16974-16986`, `:17722-17740` | open + 3 PRAGMAs + scalar-function registration | blocking pool |
| Scheduler tick | `main.rs:843-862` | one runtime open per serviceable account: migration check, `recover_incomplete_runs`, providers TOML, MCP load | 15 s cadence, 32-runtime LRU |
| Control-plane read | `eggui-control/src/lib.rs:603` | open + query | single SQLite writer |
| Static asset | `main.rs:23990-24023` | 18 MB embedded, no `Cache-Control`, no ETag, no compression | per-node bandwidth |

Two details matter more than the rest:

1. **Every event is two store calls and one fsync.** `next_event_sequence` reads the
   run row to learn `last_sequence` and then `append_event_tx` opens an immediate
   transaction, re-reads the run, inserts the event, updates the run and commits.
   `Store::call` opens a fresh connection for each half, and SQLite's
   `synchronous` is per connection; `open_connection` does not set it, so every
   call takes SQLite's default, FULL (verified on SQLite 3.51.2: a database created
   with FULL reopens reporting `synchronous=2`). The event journal therefore
   fsyncs per token chunk.
2. **Sequence numbers must be contiguous.** `append_event_tx` rejects any sequence
   that is not `last_sequence + 1` (`lib.rs:17755-17820`). Coalescing deltas is
   therefore a numbering change, not only a buffering change.

## 4. Where the capacity goes

Assumptions, stated so they can be falsified: an active stream emits 10–50
`TextDelta` events per second (provider chunking dependent); a connection setup
costs roughly 50–200 µs; WAL commits serialise per database.

- **Write path per stream.** 10–50 events/s × (2 opens + 1 fsync) = 20–100 opens/s
  and 10–50 fsyncs/s for one active stream.
- **50 concurrent streams.** 1,000–5,000 opens/s and 500–2,500 fsyncs/s across the
  host. On cloud block storage (~1–3 ms per fsync) that already exceeds the
  device; on local NVMe (~0.1–0.3 ms) it uses a quarter to three quarters of the
  write budget.
- **Scheduler at N accounts.** Every tick visits every serviceable account and opens
  its runtime. At 100 accounts the 15-second loop alone performs ~6.7 opens/s; at
  1,000 accounts, ~67 opens/s, each including a recovery scan and an MCP load. Past
  32 accounts the LRU evicts what the previous iteration opened, so the tick churns
  the whole set rather than reusing it.
- **Replay.** A 500-event run replay issues 500 queries, one per event, even though
  each query already fetched up to 500 rows.
- **Control plane.** One SQLite writer for all accounts: sessions touched at most
  once a minute per session, quota claims per provider request, admin writes. It is
  not the first bottleneck, but it is a single writer with no failover.
- **Assets.** 18 MB in the binary, including 2.2 MB of JavaScript and several
  3.4 MB PNGs; every cold load re-fetches without validators.

Modelled envelopes for one node (not measured):

| Storage class | Concurrently streaming accounts | Stored accounts |
|---|---|---|
| Local NVMe, 8 vCPU | 150–400 | ~1,000 after H009 |
| Cloud block storage, 8 vCPU | 30–60 | 200–500 |
| Slow volume (shared/high-latency fsync) | 10–30 | 100–200 |

The second column is gated by the tick fan-out, not by disk; H009 is what moves it.
The first column is gated by fsyncs per event; H008 is what moves it.

## 5. What is verified, what is modelled

Verified by inspection: the per-event two-call path; the contiguity requirement;
the connection-per-call store; the O(accounts) tick; the one-query-per-event replay;
the absence of a metrics route; the absence of cache headers on embedded assets;
process-local rate limits; the 32-runtime bound.

Modelled, not measured: every latency and throughput figure; the connection-setup
cost; the provider chunk rate; the storage-class envelopes. No load harness exists
(`scripts/` holds `import-pet.mjs` and `package-smoke.sh`; the `retrieval_p95`
test is a unit-level bound, not a load test).

Not examined: provider-side rate limits, the cost of MCP child processes per open
runtime, WAL checkpoint behaviour under sustained writes, and backup/restore time at
scale. Each is a candidate work package inside the plans below.

## 6. The three stages

**Stage A — one node, measured.** H006 metrics and harness; H007 connection
lifecycle; H008 event coalescing and batched replay; H009 due-work scheduling and
account schema inventory; H010 asset delivery. These are contained changes that move
one node from "tens of streams" to "hundreds of streams" and from "hundreds of
accounts" to "low thousands", if the model is right. H006 must land first so the
rest can be judged.

**Stage B — sharded cells.** H011 shared control plane and distributed limits; H012
account placement and routing; H013 background worker fleet; H014 attachment object
storage. Accounts share nothing on disk, so sharding by account preserves isolation,
per-tenant backups and the database-per-tenant model. The control plane becomes the
only shared state.

**Stage C — content-plane HA.** H015 is a time-boxed decision spike, not an
implementation: per-tenant SQLite with WAL shipping, versus a Postgres content
store, versus cells with backup/restore only. The store is 41,448 lines of
SQLite-specific SQL (FTS5, triggers, PRAGMAs, `user_version` migrations), so this
decision must be made on measured RPO/RTO and effort, not on preference.

## 7. Decisions the owner must make

Stage B and C need accepted ADRs before their plans can be ready. The next free ADR
number is 0045. These are **decision requests, not drafted ADRs**: no file for
0045–0048 exists yet, and writing and accepting them is the owner's step before
H011–H015 can be promoted from blocked.

1. **ADR-0045 — multi-node placement.** Accept account-sharded cells: one node owns
   an account's directory at a time, a router maps account to node, content is never
   on shared storage, and a failed node is restored from backup rather than failed
   over automatically. Alternative: consistent-hash load balancing without placement
   state (rejected: no account move, no drain, no single-writer guarantee).
2. **ADR-0046 — control storage.** Accept Postgres as the control plane at Stage B
   (accounts, sessions, roles, audit, quotas, usage, work queue). Alternative: keep
   SQLite with per-node caches and leases (cheaper, but no shared revocation and no
   failover). Provider secrets stay in per-account files either way.
3. **ADR-0047 — attachment object storage.** Accept an S3-compatible bucket for
   attachment bytes, with the app proxying reads in pass 1. Alternative: node-local
   bytes with per-node backup (simpler, but ties an account to a node's disk).
4. **ADR-0048 — content-plane HA.** Choose between per-tenant SQLite with WAL
   shipping, a Postgres content store, and cells with backup/restore only, on the
   evidence H015 produces.

## 8. What this note does not establish

It does not prove any capacity number, any failure mode, or any migration cost. It
does not benchmark SQLite, the provider path, or the browser. It does not examine
multi-region, billing, self-registration, OIDC or team accounts; those remain outside
the hosting roadmap. It does not authorize code: the plans below are the handoffs.

## 9. References

- [Hosting roadmap](../subsystems/hosting-roadmap.md), [registry](../registry.md).
- [ADR-0042](../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md),
  [ADR-0043](../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md).
- [2026-12-07 hosted readiness](2026-12-07-hosted-daemon-and-multi-tenant-readiness.md).
- [Conversation storage](../../architecture/conversation-storage.md),
  [runtime and HTTP](../../architecture/runtime-and-http.md),
  [hosting deployment](../../docs/hosting-deployment.md).
- Plans: [H006](../implementation/hosting/006-capacity-instrumentation-and-load-harness.md),
  [H007](../implementation/hosting/007-store-connection-lifecycle-and-pragma-profile.md),
  [H008](../implementation/hosting/008-event-journal-coalescing-and-batched-replay.md),
  [H009](../implementation/hosting/009-due-work-scheduling-and-account-schema-inventory.md),
  [H010](../implementation/hosting/010-static-asset-delivery.md),
  [H011](../implementation/hosting/011-shared-control-plane-and-distributed-limits.md),
  [H012](../implementation/hosting/012-account-placement-routing-and-node-lifecycle.md),
  [H013](../implementation/hosting/013-background-worker-fleet.md),
  [H014](../implementation/hosting/014-attachment-object-storage.md),
  [H015](../implementation/hosting/015-content-plane-ha-spike.md).
