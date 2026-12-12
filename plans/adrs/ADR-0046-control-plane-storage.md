# ADR-0046 — Shared control-plane storage

Status: **accepted**, 2026-12-12 by owner decision. It is the control-storage
decision [H011](../implementation/hosting/011-shared-control-plane-and-distributed-limits.md)
needed. Acceptance removed the ADR blocker rather than the milestone's, and the
milestone's second dependency is now met as well: H009 closed on 2026-12-12
([closure record](../closure/hosting/009-status.md)), so H011 is **ready**.
[ADR-0045](ADR-0045-account-placement-routing-and-node-lifecycle.md) depends on it.

Related: [ADR-0043](ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
(the control plane and the per-account data root),
[ADR-0042](ADR-0042-remote-exposure-accounts-and-sessions.md) (sessions and
remote exposure), [hosting roadmap](../subsystems/hosting-roadmap.md).

## Context

The control plane is one SQLite file, `<data_dir>/control.sqlite3`, at control
schema 4. It already holds exactly the state that stops being per-node the moment
there is more than one node: accounts, sessions, roles, global providers and their
grants, quotas, server settings and the audit log. ADR-0043 decision 1 deliberately
kept conversations, messages, memory, attachments and provider secrets out of it.

Two shipped mechanisms assume one process reads that file:

1. **Sessions.** A session is an opaque row, and a request is authenticated by
   reading it. On one node that is a local read; on two nodes a session issued by
   node A must be accepted by node B, which means both must read one session store.
2. **Rate limits and SSE permits.** `rate_limit.rs` keeps token buckets and the
   SSE stream cap in process memory. Two nodes therefore allow twice the configured
   budget, and the tenth SSE stream is refused only on the node it reaches.

SQLite on a shared filesystem is not the answer: ADR-0045 already rejects shared
storage for content, and for the control plane the same objection applies with more
force, because every request in the installation writes to it (session touch, audit,
quota, a limit check).

## Decision

1. **The control store becomes a Postgres database behind the existing contract.**
   `ControlStore`'s methods keep their signatures and their semantics; only their
   implementation changes. The SQLite backend stays as the single-host backend, so a
   self-hosted installation still runs one process and one file with no Postgres.
2. **The control plane is the only shared state.** Decision 1 does not widen
   ADR-0043: content, attachments, provider secrets and memory stay out of it.
3. **A session cache has a bounded revocation window of 30 seconds.** A node may
   cache a session it validated, and a revoked session is refused everywhere
   within 30 seconds. The window is a number in `doctor` and in the closure
   record, not an implementation detail, because it is the longest a revoked
   device can keep working.
4. **Token buckets and SSE leases become shared rows, not process memory.** A
   bucket is claimed and released in the control store, and an SSE lease is a row
   with an owner and an expiry, so the cap is the installation's cap. A lease
   whose node is gone expires; the row is the record ADR-0042's device list
   already needs.
5. **Control schema 6** adds the shared session cache metadata, the bucket and
   lease tables, and the node registry ADR-0045 needs.
6. **A provider secret never enters the control store.** Decision 2 restates the
   existing rule because a shared database is exactly where a secret would
   otherwise leak across tenants.

## Alternatives considered

- **SQLite on a shared volume.** No new dependency and no new operation. Rejected
  because the control plane is written on every request, and SQLite's locking over
  a network filesystem is the failure mode this repository already refuses for
  content.
- **Keep SQLite per node and replicate.** Fewer new components. Rejected: session
  and rate-limit state would be eventually consistent, so a revoked session would
  work on a node that had not yet seen the revocation, and a limit would be
  enforced per node rather than per installation.
- **etcd or Consul for sessions and limits.** A correct distributed store with
  leases. Rejected as a second storage system to operate: the control plane
  already needs a relational database for accounts, roles, quotas and audit, and one
  system with the right transaction boundary is less to run than two.
- **Stateless sessions (a signed token, no server row).** Removes the shared read
  entirely. Rejected because ADR-0042 requires server-side session listing and
  immediate revocation, and a signed token cannot be revoked before it expires.

## Consequences

Compatibility: the single-host SQLite backend keeps its schema and its behaviour,
so a self-hosted install is unaffected and needs no Postgres. A multi-node install
needs one Postgres instance, which is an external hard dependency and is why it
needs an ADR rather than a plan.

A 30-second revocation window is a real, stated weakening of "immediate
revocation": H003's immediate revocation stays true on one node and becomes
"within 30 seconds" across nodes. That must be written in the admin UI, not only
in this document.

Affected subsystems: control, auth, rate limiting, accounts, local operations,
deployment, and the admin console.

What this ADR does **not** authorize: a Postgres content store, cross-account
content search, or automatic failover of the control plane itself.
