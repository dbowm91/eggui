# ADR-0049 — Content-plane availability after H015

Status: **accepted**, 2026-12-12 by owner decision. The decision below is the
2026-12-12 draft's proposal, unchanged except for the owner decision recorded in the
last section. This ADR authorizes no product change by itself; the follow-on work it
opens is a new numbered plan.

Related: [H015 content-plane HA spike](../implementation/hosting/015-content-plane-ha-spike.md), [H015 evidence note](../research/2026-12-12-content-plane-ha-spike.md), [ADR-0048 criteria/default](ADR-0048-content-plane-high-availability-criteria.md), [ADR-0045 placement](ADR-0045-account-placement-routing-and-node-lifecycle.md), [H012 backup/import](../implementation/hosting/012-account-placement-routing-and-node-lifecycle.md), [H016 scheduled per-account backups](../implementation/hosting/016-scheduled-per-account-backups-and-rpo.md).

## Context

ADR-0048 kept per-account SQLite with backup/restore as the default until H015 produced evidence. H015 measured the real local H012 backup/import path on a roughly 1-GiB synthetic account and exercised a disposable local snapshot copier and a PostgreSQL RLS/query prototype. The corpus was highly compressible repeated text; no second host, production shipper, scheduled backup interval or release-profile load was tested. The evidence note records exact observations and their limits.

## Decision

1. **Keep option C as the supported default:** one SQLite content database per account, restored with the H012 account-import path. This is a conservative operational default, not proof that C meets any particular customer RPO.
2. **Require operators to set and monitor a per-account backup interval.** The interval is a setable value: the default is 24 hours, an operator may set a shorter interval for an account, and 24 hours is the interval this ADR accepts for hosted accounts. A longer interval is outside what this ADR accepts, and changing that takes a new owner decision. RPO is that interval until an actual scheduled-backup/failure drill measures otherwise. The measured 42.10-s local import is not an RPO.
3. **Do not authorize production WAL shipping or a Postgres content store in this ADR.** The local copier and 215-line RLS prototype are evidence about feasibility only; neither satisfies the scale-line correctness or performance gate.
4. **Keep the decision reversible.** A later ADR may select WAL shipping or Postgres after representative 1/10/50-GiB restore tests, 50-stream release measurements, two-host failure/resume drills, an explicit tenant-isolation review and a bounded migration plan.
5. **No automatic promotion or second writer.** Exactly one node may write an account. Any future standby must be fenced before promotion and prove that the prior writer cannot return as a second writer.
6. **The follow-on work is a new numbered plan.** The setable interval, the scheduled per-account backup, the freshness monitoring judged against that interval, and the restore drill that would replace the interval with a measured RPO are [H016](../implementation/hosting/016-scheduled-per-account-backups-and-rpo.md). Acceptance of this ADR opens that plan; it does not implement it.

## Alternatives considered

- **A — per-account SQLite with WAL shipping.** Attractive because it preserves the content store. The local copier reduced one debug 50-stream run from 13,363 to 12,466 completions and lost ten deliberately post-snapshot runs when stopped. Its byte counter was repeated local file-copy work, and it did not apply copied WAL on a second host. Rejected for production selection until a real shipper demonstrates replay, durability, resume and single-writer fencing.
- **B — Postgres content store.** The prototype validated ten representative SQL shapes and basic RLS in PostgreSQL 17.12. It did not port the 71-version schema, FTS5, triggers, JSON behavior or the existing tests. The preliminary full-port estimate is 26–41 engineer-weeks. Rejected as an immediate migration absent measured benefit and owner-approved funding.
- **C — H012 backup/restore only.** Current behavior and lowest migration risk. The local ~1-GiB import took 42.10 s and verified all three files; its backup took 126.15 s under concurrent generation. A 10-GiB H012 backup took 1,264.65 s and produced a 34,587,437-byte archive from an exceptionally compressible synthetic corpus; its local import took 408.44 s and verified three files at schema v71. The schedule interval/RPO and 50-GiB restore remain unmeasured. Selected as the default, with explicit limitations.

## Consequences

Compatibility: no content schema, API or data format changes. Existing SQLite accounts continue to use H012 bundles. A node loss still makes that account unavailable until an operator restores and places it; this ADR does not promise automatic failover. The owner stated on 2026-12-12 that the per-account backup interval is a setable value and that 24 hours is reasonable. This ADR therefore records 24 hours as the accepted interval for hosted accounts: the default, the value the monitoring treats as the policy, and the value an account keeps when an operator configures nothing. A shorter interval is allowed per account; a longer one is outside what this ADR accepts, and taking one needs a new owner decision. That interval is the RPO until a drill measures otherwise.

What this ADR does not authorize: product-code changes, a production WAL shipper, Postgres content storage, automatic failover, multi-writer access, or treating synthetic local timings as service objectives.

## Owner decision

Accepted on 2026-12-12: option C is the interim default, and the per-account backup interval is a **setable value**, with **24 hours** as the default and the interval this ADR accepts for hosted accounts. The owner stated that the interval must be set by the operator rather than fixed in the product, and that 24 hours is reasonable. The owner stated no ceiling: the limit recorded here is this ADR's own, and the owner's answer is recorded as it was given. The follow-on work is opened as [H016](../implementation/hosting/016-scheduled-per-account-backups-and-rpo.md), which owns the setable interval, the scheduled backup, the monitoring and the drill that would measure the real RPO.

A tighter accepted interval reopens option A only with a real two-host shipping/fencing drill; it does not authorize the scratch copier.
