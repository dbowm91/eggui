# ADR-0048 — Content-plane high availability: the criteria and the default

Status: **accepted**, 2026-12-12 by owner decision. It is the content-plane HA
decision [H015](../implementation/hosting/015-content-plane-ha-spike.md) needed, and
H015 is the spike that produces the evidence this ADR asks for. H015 stays blocked on
[H011](../implementation/hosting/011-shared-control-plane-and-distributed-limits.md),
so acceptance removes the ADR blocker only.

Related: [ADR-0043](ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
(one content database per account), [ADR-0045](ADR-0045-account-placement-routing-and-node-lifecycle.md)
(placement and moves), [ADR-0046](ADR-0046-control-plane-storage.md) (the shared
control plane), [hosting roadmap](../subsystems/hosting-roadmap.md).

## Context

The content store is the part of EggUI that changes last, for a stated reason: the
content crate is 41,448 lines of SQLite-specific SQL. A Postgres content store is
not a configuration change, it is a rewrite of that surface, and it would touch
FTS5 search, the JSON columns, the triggers and 66 migrations.

The owner's direction is shard-first: one node owns an account's content at a time,
the control plane is the only shared state, sharding is by account and never by
request. That direction answers *scale*. It does not answer *availability*: if the
node that owns an account is lost, that account is unavailable until
ADR-0045's restore puts it somewhere.

There are three candidate answers and none of them has been measured on this
codebase. Choosing between them from preference would be exactly the decision the
planning process forbids.

## Decision

1. **The default is per-tenant SQLite with no replication, restored from
   per-account backups.** That is what ships and what ADR-0045 decision 8 already
   says. It stays the default until the spike produces evidence, not because it is
   the best of the three.
2. **The spike compares exactly three candidates** and no others, so the work is
   bounded:
   - **(a) Per-tenant SQLite with WAL shipping.** Ship the WAL stream to a warm
     standby, promote on loss. Change to product code: nothing in the content
     crate; new work in replication, promotion and split-brain prevention.
   - **(b) A Postgres content store.** Rewrite the 41,448-line content surface
     for one engine and get the engine's HA tooling. This is the largest change
     and the one the "content store changes last" invariant exists to defer.
   - **(c) Cells, with backup and restore only.** Split accounts into cells of
     bounded size, so a lost cell is restored rather than failed over. This is a
     placement change on top of ADR-0045, not a storage change.
3. **The spike measures named numbers on this codebase**, and the closure record
   states which were measured and which were not. At minimum: recovery time for a
   tenant of a stated size, steady-state write amplification, the change surface
   in the content crate, and whether a promoted standby can be proven to be the
   only writer.
4. **A candidate is disqualified, not merely disfavoured, if it breaks a
   scale-line invariant.** WAL shipping that cannot prove a single writer, or a
   Postgres store that loses the FTS behaviour the search surface depends on, is
   out before cost is considered.
5. **Nothing in this ADR authorizes a content-schema change.** H015 changes no
   product code. A candidate that wins the comparison needs a new ADR and a new
   plan; this one chooses the evidence, not the storage.

## Alternatives considered

- **Pick the Postgres content store now.** It is the conventional answer and it
  is the candidate with the most operational tooling behind it. Rejected as a
  decision made from convention: it is a 41,448-line rewrite, and the comparison
  that would justify it has not been run.
- **Pick WAL shipping now.** It leaves the content crate almost untouched, which
  makes it the cheapest candidate by change surface. Rejected for the same reason:
  cheap to write is not the same as correct to operate, and split-brain is exactly
  the failure the scale-line invariant forbids.
- **Do nothing and make no decision.** Honest and zero cost. Rejected because
  a lost node then means an unavailable account with an unstated recovery time,
  which is a gap the owner asked to review rather than a position.
- **Replicate the whole data directory instead of the content database.** Reuses
  the move machinery. Rejected: it replicates attachment bytes (ADR-0047) and
  couples content availability to attachment size.

## Consequences

Compatibility: none directly, because this ADR ships no code. It sets the default
so that an installation with no replication is a supported configuration rather
than an unfinished one, and it makes the recovery time of that configuration a
number the closure record must state.

Affected subsystems: content storage, backup and restore, placement, the search
surface, and `doctor`.

What this ADR does **not** authorize: automatic failover, a Postgres content
store, WAL shipping, a product-code change in the content crate, or any claim that
one of the three candidates is measured before the spike measures it.
