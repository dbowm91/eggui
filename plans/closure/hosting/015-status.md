# H015 — Content-plane HA decision spike is closed

Status: **closed**, 2026-12-12. The spike produced its evidence note and draft ADR without changing product code, and the owner accepted [ADR-0049](../../adrs/ADR-0049-content-plane-ha.md) on 2026-12-12: option C — per-account SQLite with the H012 backup/import path — is the supported default, and the per-account backup interval is a setable value, with 24 hours as the default and the interval ADR-0049 accepts for hosted accounts. The condition that made this record **conditionally closed** is discharged, because the proposed decision is now accepted. The limits recorded below are the spike's evidence limits, not an outstanding owner decision, and none of them is a failed gate. Option C remains a conservative supported default, not a measured RPO/RTO claim.

Related: [H015 plan](../../implementation/hosting/015-content-plane-ha-spike.md), [evidence note](../../research/2026-12-12-content-plane-ha-spike.md), [accepted ADR-0049](../../adrs/ADR-0049-content-plane-ha.md), [accepted ADR-0048 criteria](../../adrs/ADR-0048-content-plane-high-availability-criteria.md), [H012 backup/import plan](../../implementation/hosting/012-account-placement-routing-and-node-lifecycle.md), [H016 scheduled per-account backups](../../implementation/hosting/016-scheduled-per-account-backups-and-rpo.md).

## What the spike produced

**1. The evidence note** (plans/research/2026-12-12-content-plane-ha-spike.md). It records the host, corpus, commands, measurements, option B effort/isolation inventory, and measurement gaps. It distinguishes observations from estimates and does not claim a production HA result.

**2. The accepted decision** (plans/adrs/ADR-0049-content-plane-ha.md). It keeps option C—per-account SQLite with the H012 backup/import path—as the supported default; it requires operators to set and monitor a per-account backup interval, which becomes that account’s RPO; it rejects production WAL shipping and a Postgres content-store migration for now; and it describes the consequences. The owner accepted it on 2026-12-12, which discharged the condition on this record and opened the follow-on plan [H016](../../implementation/hosting/016-scheduled-per-account-backups-and-rpo.md).

The spike used a throwaway harness under target/ha-spike. It changed no product code. The harness was not a production shipping path and is not a supported component.

## What was measured

The note reports one machine and debug-profile results: Apple M4 Pro (14 CPUs, 25,769,803,776 bytes RAM), macOS 26.6.2 (25G83), SQLite CLI 3.51.2 and Python 3.14.2. At inspection the host had 314 GiB free. The harness and SQL prototype ran in Cargo’s debug profile, not the release profile required for H006 capacity baselines.

The 1-GiB target corpus was 1,067,376,640 bytes (588 runs, 256 conversations; 48.496 s to generate). The 10-GiB target was 10,733,883,392 bytes (5,922 runs, 256 conversations; 270.348 s to generate). Both used real eggui-store, but each generated user message contained 900,000 repeated x characters. This is exceptionally compressible synthetic content, not representative tenant content; no high-entropy or attachment corpus was generated. The evidence note contains the exact commands and their scratch paths.

| Option / workload | Observed result | Interpretation and limit |
| --- | --- | --- |
| C — H012 backup, ~1 GiB | 126.15 s wall; 3 files and 1,067,409,408 bytes reported; archive 3,490,454 bytes. | Actual per-account H012 backup. It overlapped the 10-GiB corpus writer for part of the run, so it is a loaded observation, not isolated throughput. |
| C — H012 backup, ~10 GiB | 1,264.65 s wall; 3 files and 10,733,916,160 bytes reported; archive 34,587,437 bytes. | Actual H012 backup on the repeated-x synthetic corpus; archive size is not representative of normal content. |
| C — H012 import, ~1 GiB | 42.10 s wall; 3 files verified, content schema v71; restored database 1,067,376,640 bytes. | Actual local same-host/local-disk import. It excludes network transfer, failure detection, service restart, and second-host variance. This local import duration is not RPO. |
| C — H012 import, ~10 GiB | 408.44 s wall; 3 files verified, content schema v71; restored SQLite database 10,733,883,392 bytes. | Actual account import and restore on the same host/local disk using the synthetic repeated-x corpus. It excludes network transfer, failure detection, service restart, and second-host variance. |
| C — scheduled-backup RPO | Not measured. | No backup schedule/interval was running. Under the accepted default, RPO is the operator-set per-account backup interval until a scheduled-backup failure drill measures otherwise. |
| C — list and FTS queries | At 1 GiB: 256 conversations, 6 pages; list 0.007190 s; five FTS calls, 250 returned rows total, 9.817758 s. At 10 GiB: list 0.008149 s; five FTS calls, 250 rows total, 89.168765 s. | Debug direct-store harness, one run per size; FTS time is the total for five calls, not per-request percentiles. Repeated-x text is an extreme FTS corpus. |
| A — 50 streams, copier off | 13,363 completed runs / 10 s (1,336.3/s); peak WAL 31,497,624 bytes. | Seven per-account SQLite databases, 50 concurrent actors, eight-active-run cap per database; direct store, no provider or HTTP. |
| A — 50 streams, copier on | 12,466 / 10 s (1,246.6/s); peak WAL 36,544,624 bytes; 6,229,133,144 copied bytes, 582,562,039 B/s. | 6.7% fewer completions than the single copier-off run. The local toy copier repeatedly copied complete WAL/SHM files and periodically made SQLite backup snapshots; its byte counter is copy-work, not unique WAL or network egress. One debug run per mode; no repeated trial or release build. |
| A — kill/restart and stale-snapshot drill | Resume marker recovered. Snapshot-to-last-commit gap 0.181 s; local snapshot copy + Store open 0.048369 s. Restored 4/24 message rows and 4/24 events; 20 message rows and 20 event rows were absent (10 lost runs). | RPO observation is the last completed snapshot to last source commit; RTO observation is local copy/open only. The agent was stopped before ten source writes. This does not prove continuous WAL application or two-host failover. |
| B — PostgreSQL prototype | A 215-line scratch SQL prototype ran on local PostgreSQL 17.12. Ten tenant-scoped tables, forced RLS policies, ten prepared query shapes, read isolation, and cross-tenant write rejection passed. | Validates a basic query/RLS shape only. It is not a content-store port or benchmark, and the app.tenant_id GUC is not a security boundary against a shared role able to issue arbitrary SQL. |

The 10-GiB H012 import completed in 408.44 s wall; 3 files were verified at content schema v71 and the restored SQLite database was 10,733,883,392 bytes. The 50-GiB account tree and restore were not attempted. The note’s about 34.0 minutes for 50 GiB is linear arithmetic from 408.44 s / 9.997 GiB × 50, not a forecast or SLO.

## Acceptance items

| # | Acceptance item | State |
| --- | --- | --- |
| 1 | The note states RPO, RTO, and write cost for each exercised option, with corpus, host, and commands. | **Partly met**: host, synthetic corpora, and exact commands are recorded. A has one debug 50-stream comparison and a toy drill with explicitly bounded RPO/RTO observations; C has 1-GiB and 10-GiB backup/import timings but its scheduled RPO is unmeasured. B’s prototype is described, but its performance, RPO, and RTO were not measured. This is evidence with limits, not a complete comparable RPO/RTO/write-cost result for every option. The unmeasured scheduled RPO is now an accepted interval of 24 hours under ADR-0049, and the drill that would replace it with a measurement belongs to H016. |
| 2 | The note states the option B effort estimate and isolation-reproof count. | **Met**: it gives 26–41 engineer-weeks (approximately ±50%), for one senior Rust/Postgres engineer with test/review support. Its code-inspection inventory is 344 store dispatch/query paths, every table and migration in the 71-version schema, 427 store tests, and 23 account-isolation tests. The counts are inventory/reproof scope, not tests newly run. |
| 3 | The draft ADR names the recommendation, rejected alternatives, and consequences. | **Met**: ADR-0049 names C, explains why A and B are not authorized for production, and states compatibility, availability, operator, and no-automatic-failover consequences. The owner accepted it on 2026-12-12; the decision adds the setable interval with a 24-hour default and opens H016. |
| 4 | No product file changes; the tree is clean after the spike. | **Partly met**: no product code changed, and no file under crates/ or web/ was touched by the spike. A clean tree cannot be claimed: the evidence note records pre-existing dirty work, and the plans working tree carries extensive pre-existing owner changes, including files under plans/closure/. Those changes are preserved and were not the spike’s. |
| 5 | The owner can accept or reject the ADR without reading code. | **Met**: the note gives the evidence and limits, while ADR-0049 states the proposal, alternatives, consequences, and required owner decision. The owner accepted it on 2026-12-12 from the record and the evidence note. |

## Limits and omissions

These measurements are local observations, not HA service objectives. The corpora are highly compressible repeated-x synthetic data on one machine; the harness and prototype ran in debug mode, and the stream comparison had one run per mode. The A copier is a local toy file copier, not a production-grade shipper. The B prototype is not the content-store migration and does not establish Postgres performance or security beyond its limited test shape. The C imports measure local copy/open, not detection, transfer, restart, or service restoration. The note’s “not measured” list is carried forward in full:

- 50-GiB corpus and restore;
- representative high-entropy content or attachments;
- a second host or network;
- a production-grade shipping path;
- the scheduled-backup RPO;
- the release-profile 50-stream effect;
- steady-state WAL growth;
- Postgres performance;
- restore under live load; and
- repeated-run variance.

No data-plane RPO/RTO claim can be inferred from the local toy measurements. In particular, 42.10 s is the observed local 1-GiB import duration, not an RPO, and option C’s RPO is the backup interval the operator sets and monitors, which ADR-0049 accepts as 24 hours by default.

## What was not done

No product code, content schema, replication, production WAL shipping, or Postgres content store was implemented. No second-host failure/resume drill, release-profile capacity run, scheduled-backup RPO measurement, or scale-line restore drill was completed. ADR-0049 was accepted on 2026-12-12, so the follow-on plan it opens exists: [H016 — Scheduled per-account backups and the RPO drill](../../implementation/hosting/016-scheduled-per-account-backups-and-rpo.md) is **ready** and owns the setable interval, the scheduled backup, the monitoring and the drill. The recommendation to keep C is explicitly a conservative default, not a measured RPO/RTO guarantee.

## Follow-on work

[H016](../../implementation/hosting/016-scheduled-per-account-backups-and-rpo.md) implements the accepted decision: a setable per-account backup interval with a 24-hour default, the scheduled job that writes the account’s bundle and advances its freshness record, monitoring that judges each account against its own interval, and a restore drill that would replace the interval with a measured RPO and RTO. Its hard dependencies hold today: ADR-0049 is accepted, and H011, H012 and H013 are closed.

## What an operator does until H016 lands

Run `eggui backup --account <id> --out <bundle.tar.gz>` on the accepted interval — 24 hours by default, shorter if the operator sets it — and watch `GET /api/v1/admin/backups`, which reports each account’s last backup, its age, and a `stale` flag. The shipped staleness threshold is already 24 hours (`backup_freshness.rs`, `DEFAULT_STALE_AFTER_MS`). Until the scheduled job exists, the interval is an operator habit, and the RPO is whatever the operator actually keeps.
