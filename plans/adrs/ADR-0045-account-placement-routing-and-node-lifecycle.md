# ADR-0045 — Account placement, generations and node lifecycle

Status: **accepted**, 2026-12-12 by owner decision. It is the placement decision
[H012](../implementation/hosting/012-account-placement-routing-and-node-lifecycle.md)
needed before it could leave **blocked**. H012 stays blocked on
[H011](../implementation/hosting/011-shared-control-plane-and-distributed-limits.md),
so acceptance removes one blocker rather than starting implementation;
[H013](../implementation/hosting/013-background-worker-fleet.md) inherits it through
H012.

Related: [ADR-0043](ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
(the account boundary and the control plane), [ADR-0046](ADR-0046-control-plane-storage.md)
(the shared control store this depends on), [ADR-0042](ADR-0042-remote-exposure-accounts-and-sessions.md)
(remote exposure), [hosting roadmap](../subsystems/hosting-roadmap.md).

## Context

H002's account boundary is a directory, and one process owns one data directory.
ADR-0043 decision 1–3 make the control plane the only shared state and keep a
content database per account. That is exactly one node's worth of topology: a second
process on the same data directory is refused by `local_ops::server_lock`, and
`AppState::account_states` resolves every serviceable account's runtime on every
tick.

The 2026-12-11 capacity review measured the consequence: one node is the whole
installation, so its CPU, its descriptor bound (32 open runtimes), its disk and its
upgrade window are the installation's. A growing userbase cannot be served by a
larger single machine forever, and a single machine is also a single failure
domain. Nothing in the shipped code places an account anywhere, because there is
only one place.

Three properties have to hold before content can live on more than one node:

1. A request must reach the node that owns the account's content, and the router
   must not need the content to route.
2. A session must be verifiable on a node that did not issue it, which is why this
   ADR depends on ADR-0046.
3. A move must not leave two nodes writing one account directory, which is the
   scale-line invariant.

## Decision

1. **A node registry lives in the control plane.** `nodes(id, address, role,
   generation, last_seen_ms, state)` records every node. A node's generation is
   monotonic and increments when it restarts, so a stale lease can never win.
2. **Placement is by account, with a generation.** `account_placement(account_id,
   node_id, generation, state)` names exactly one owning node per account. The
   generation increments on every move. A request carries the account, never a
   placement; the router reads the placement.
3. **The router is stateless and proxies by account.** It holds no content
   database, terminates TLS (or sits behind the terminator ADR-0042 requires),
   authenticates from the shared control store, resolves placement, and forwards.
   It never opens an account database.
4. **The owning node enforces ownership.** A node refuses a request whose
   placement generation is not its own, so a stale router cannot cause a second
   writer. This is the check that makes invariant 2 mechanical rather than
   conventional.
5. **A move is quiesced, hashed and generation-checked.** A move stops accepting
   the account, waits for its runs to settle, closes the runtime, verifies the
   directory against a hash manifest, copies, verifies the copy, bumps the
   generation, then reopens. A failed move leaves the account where it was and the
   placement unchanged.
6. **Each account is backed up per account.** A backup names one account and its
   generation, so a restore restores one tenant rather than the installation.
7. **Control schema 7** carries the node registry, the placement table and the
   move journal. Content schema is unchanged.
8. **Automatic failover is not decided here.** A lost node is restored from its
   per-account backups onto a new node; whether that happens automatically is a
   later decision with its own evidence.

## Alternatives considered

- **One larger machine.** The cheapest path and the one shipping today. Rejected as
  the permanent answer because it has a ceiling and one failure domain, but it stays
  the default until H012 lands.
- **Shard by request.** No placement table, any node serves any account. Rejected:
  it puts one account's content on two nodes, which the scale-line invariant and
  SQLite's single-writer rule both forbid.
- **Shared storage for the content directory.** Tempting because it removes the
  copy step. Rejected: a SQLite database on a network filesystem depends on
  locking the filesystem may not implement, which is the failure mode ADR-0043
  avoided by one file per account on local storage.
- **Consistent hashing without a registry.** Fewer moving parts, no control table.
  Rejected: a hash ring cannot express a quiesced move or refuse a stale writer,
  so it cannot satisfy decisions 4 and 5.

## Consequences

Compatibility: no content-schema change and no export change. A single-node
install keeps working with one row in the node registry, so the shipped
installation is a degenerate case of this topology rather than a second code path.
Control schema 7 refuses an older binary.

Affected subsystems: accounts, control, local operations, the HTTP runtime, backup
and restore, and `doctor`.

What this ADR does **not** authorize: automatic failover, cross-account content
search, a content CDN, or reading another account's database from a router.

## Open questions for the owner

- Is a stateless router a separate process (as decision 3 assumes), or the same
  binary with a `--router` role?
- Must a move be owner-visible, or may it happen whenever an account is idle?
