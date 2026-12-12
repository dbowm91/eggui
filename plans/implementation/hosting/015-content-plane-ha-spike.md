# H015 — Content-plane HA: a decision spike

Status: **closed** (2026-12-12). ADR-0048 was accepted by owner decision, so the HA
criteria were fixed; H011 closed on 2026-12-12, which was this plan's only block. The spike
produced the evidence note and [ADR-0049](../../adrs/ADR-0049-content-plane-ha.md), and the
owner accepted that ADR on 2026-12-12; the follow-on plan it opens is
[H016](../../implementation/hosting/016-scheduled-per-account-backups-and-rpo.md). Planning
only. **This plan produced evidence and a decision, not a product change.** Closure record:
[closure record](../../closure/hosting/015-status.md).

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: the spike exists to produce the ADR; it does not presume its outcome.
Research: [2026-12-11 multi-tenant capacity](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md).

Primary class: storage architecture.

## 1. Objective

Decide how an account's content survives the loss of its node. Compare three models on
measured RPO/RTO, write cost, operational burden and migration effort, then write the
research note and the draft ADR. No content store is rewritten during this plan.

## 2. Readiness and dependencies

- **Hard:** H011 closed (shared control plane); an accepted ADR gate for the spike's
  output (ADR-0048). H012 is a soft dependency: its restore path is the baseline.
- **Soft:** H014, if object storage is the replication target.
- **Operational:** a second host or VM for restore drills; a representative corpus.

## 3. Inspected current-state evidence

- The content store is SQLite: 71 schema versions and a 41,448-line
  `eggui-store/src/lib.rs` with FTS5 tables, triggers and PRAGMAs
  (`architecture/conversation-storage.md`).
- WAL and `synchronous=FULL` are the durability baseline
  (`lib.rs:17124-17127`); a per-account database is one file plus WAL and SHM.
- Backup is a whole-account archive; restore requires a stopped server
  ([hosting deployment](../../../docs/hosting-deployment.md)).
- H012's failure model is restore from the last backup: RPO equals the backup interval,
  RTO equals restore time, and both are unmeasured at scale.
- No replication, shipping or second-writer path exists anywhere in the workspace.

## 4. Invariants and non-goals

- **The spike changes no product code.** Any harness lives under `target/` and is
  deleted or trashed at the end.
- **Isolation survives every option.** Directory boundary or row-level tenancy, an
  account's data is never readable by another.
- **The measured numbers are reproducible.** Corpus, workload, hardware and commands are
  recorded.
- **A recommendation may be "do nothing yet".** If cells with backup/restore meet the
  owner's RPO, that is a valid outcome.
- **Non-goals:** implementing replication, choosing a vendor, multi-region, and changing
  the export format.

## 5. Expected changes (spike artifacts only)

**Option A — per-tenant SQLite with WAL shipping.** Ship the WAL and periodic snapshots
to object storage (a Litestream-style agent), restore to a new node on failure. Expected
RPO seconds, RTO minutes, no multi-writer, no store rewrite. Risks: restore correctness
under concurrent writes, snapshot retention, and the cost of continuous shipping per
account.

**Option B — a Postgres content store.** `tenant_id` on every table with row-level
security, or schema-per-tenant. Expected RPO 0 with a managed HA cluster, RTO minutes,
but a rewrite of the 41k-line store, FTS5 replaced by Postgres full-text, triggers and
PRAGMAs re-expressed, and every content test re-run. This option is measured for effort,
not implemented.

**Option C — cells with backup/restore only.** Today's H012 model, with per-account
backups on a schedule, measured restore time, and an explicit RPO. Expected RPO equal to
the backup interval, RTO equal to restore, zero rewrite.

**Measurements.** For each option that can be exercised: bytes/s of shipping or copying,
restore time for 1 GB, 10 GB and 50 GB account trees, write-throughput effect on a
50-stream workload (H006), WAL growth under sustained writes, and the number of places
tenant isolation must be re-proven.

**Artifacts.** A research note under `plans/research/` and a draft ADR under
`plans/adrs/` with the recommendation and the rejected alternatives.

## 6. Work packages

1. **Corpus and protocol.** Three account sizes, three workloads (streaming, conversation
   list, FTS search), fixed commands and a repeatable host description.
2. **Baseline.** Measure option C on the H012 restore path.
3. **Option A harness.** WAL shipping and restore drill in a throwaway setup.
4. **Option B estimate.** A 200-line schema and query spike over the ten hottest store
   methods, plus a line-by-line effort estimate for the full port.
5. **Isolation review.** For each option, list every place a tenant predicate would be
   required and whether the existing tests would catch a miss.
6. **Decision.** Write the note and the draft ADR; present the numbers and a
   recommendation.

## 7. Failure and drill semantics

Each drill simulates node loss at a write-heavy moment: stop the node, restore on a
second host, reopen the account, compare the last committed message and event sequence
with the source, and state exactly what was lost. A drill that cannot state its loss is
not evidence. Option A's drill also kills the shipping agent and restarts it to test
resume.

## 8. Migration and compatibility

None in this plan. The chosen option's migration becomes a new numbered plan after the
ADR is accepted; option B's migration would be the largest, and the estimate is part of
the decision.

## 9. Tests and verification

The spike has no product tests. Its verification is a repeatable protocol: the same
commands against the same corpus produce the same RPO/RTO within a stated tolerance, and
the note names every measurement that was not taken.

`@sh
cd /Users/davidbowman/projects/eggui
# The harness is throwaway and lives under target/; nothing here runs in CI.
git status --porcelain -- crates web plans
`@

## 10. Acceptance

1. A research note states RPO, RTO and write-cost for each exercised option, with the
   corpus, host and commands.
2. The note states the effort estimate and the isolation-reproof count for option B.
3. A draft ADR names the recommendation, the rejected alternatives and the consequences.
4. No product file changes; the tree is clean after the spike.
5. The owner can accept or reject the ADR without reading code.

## 11. Stop conditions

Stop and re-scope if: the corpus is not representative and a synthetic one cannot stand
in; a drill cannot state its loss; option B's estimate cannot be bounded; or the spike
starts to modify product code.

## 12. Closure evidence and handoff

The closure record links the research note and the draft ADR, lists the drills and their
measured loss, and states that no product code changed. The accepted ADR opens a new
numbered implementation plan; a rejected ADR leaves H012's restore model as the answer
and records the RPO the owner accepted.
