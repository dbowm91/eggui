# H016 — Scheduled per-account backups and the RPO drill

Status: **closed** (2026-12-14). [ADR-0049](../../adrs/ADR-0049-content-plane-ha.md) was
accepted by owner decision on 2026-12-12, and H011, H012 and H013 are closed, so every
hard dependency holds. The implementation and the drill shipped together; the
[closure record](../../closure/hosting/016-status.md) carries the measured RPO, the
measured RTO and the exact loss. The recommendation's condition is discharged:
[H017](017-h016-corrective-backup-retry-and-export-truth.md) and its
[closure record](../../closure/hosting/017-status.md) closed the three follow-on
findings, and no acceptance item above changed.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: [ADR-0049](../../adrs/ADR-0049-content-plane-ha.md) — option C is the supported
default, and the per-account backup interval is a setable value, with 24 hours as the default and the
interval ADR-0049 accepts for hosted accounts.
Research: [2026-12-12 content-plane HA spike](../../research/2026-12-12-content-plane-ha-spike.md).

Primary class: storage operations.

## 1. Objective

Make the accepted backup interval a fact of the running system instead of an operator
habit. An administrator sets a per-account interval — 24 hours by default, the value the
owner accepted — the system backs that account up on that interval, records the bundle as
the account's restore point, and reports every account whose backup is older than its own
interval. A drill then replaces the interval with a measured RPO and RTO, so the number
the product claims stops being an accepted policy value.

## 2. Readiness and dependencies

- **Hard:** ADR-0049 accepted (2026-12-12); H012 closed (per-account bundle, export and import, freshness record); H013 closed (the durable work queue, the account lease and the worker fleet); H011 closed (the shared control plane).
- **Soft:** H014 (an S3-backed account's bundle carries attachment metadata, not bytes, so its backup is cheaper than a local one); H012's move machinery, which already writes the same bundle and the same hash manifest.
- **Operational:** a second host or a second data directory to restore into, and an account whose size is stated before the drill.

## 3. Inspected current-state evidence

- The per-account bundle already exists. `eggui backup --account <id> --out <bundle.tar.gz>` runs `account_move::export_account` and then records the backup time (`crates/eggui-server/src/main.rs:1614`, dispatched at `main.rs:1704`).
- The freshness record already exists: one control-plane server setting per account, `account_backup_freshness/<account_id>`, written by `record_backup` and read by `read_backup_time` (`crates/eggui-server/src/backup_freshness.rs:28`, `:45`, `:59`). The key carries no content, and one account's backup never overwrites another's.
- The report already exists: `GET /api/v1/admin/backups` returns every account with its last backup time, its age and a `stale` flag (`crates/eggui-server/src/main.rs:2534`, the permission rule at `crates/eggui-server/src/permissions.rs:192`).
- The shipped staleness threshold is already 24 hours (`backup_freshness.rs:34`, `DEFAULT_STALE_AFTER_MS`), so the reporting side already agrees with the accepted decision.
- **There is no scheduler.** The worker fleet knows five kinds — tasks, bots, memory, library and coding — and no backup kind (`crates/eggui-server/src/worker_fleet.rs:32`, `:43`); nothing in the fleet reads a backup interval, and no work item carries a backup due time. Today a backup is an operator command.
- The bundle is also the move artefact, so a scheduled backup and a move produce the same bytes and the same verification; one bundle writer, one restore path.
- The measured cost of one backup on the H015 synthetic corpus was 126.15 s at ~1 GiB and 1,264.65 s at ~10 GiB, so a scheduled job must not serialise every account behind one another.
- The route contract is declared in `schema/client-api-routes.json` and every route needs a `RouteRule` in `permissions.rs`; a new route without both is a startup error.

## 4. Invariants and non-goals

- **One bundle writer.** The scheduled backup and the operator command write the same bundle through the same code path, and the bundle format does not change.
- **A backup never runs on the wrong node.** A scheduled backup runs only where the account is placed, under the account lease, so one account is never backed up twice at once.
- **A failed backup never advances the freshness record.** The record moves only after the bundle is written and verified.
- **The interval is per account and setable.** An absent interval means the 24-hour default; an operator may set a shorter interval; an interval longer than the accepted one is out of policy under ADR-0049, so the route refuses it and the refusal names the accepted value; changing that takes a new owner decision, not a configuration value.
- **Isolation survives.** A scheduled backup reads one account's directory; the report reads the control plane only.
- **Non-goals:** automatic failover, WAL shipping, a Postgres content store, a second writer, and any change to the content schema.

## 5. Expected changes

**Storage.** A per-account interval in the control plane: a server setting per account,
`account_backup_interval/<account_id>`, holding milliseconds and defaulting to 24 hours
when absent. It rides the existing server-settings table, so the control-plane schema
version does not move and the content schema is untouched.

**Queue.** One new work kind, `backup`, in the H013 queue, so a due account is claimed by
the worker on the node that owns it, under the existing account lease and the existing
60-second lease with its crash recovery. The due-time projection enqueues an account when
its own interval elapses, not when a global tick fires.

**Protocol.** A route to read and write an account's interval
(`GET`/`PUT /api/v1/admin/accounts/<id>/backup-interval`), the freshness report showing
the interval it judges against beside the last backup, and readiness carrying the count of
accounts whose backup is older than their own interval. Both the route contract entry and
the `RouteRule` ship with it.

**Security.** The route is admin-only, like the freshness report it sits beside. An
interval is configuration, not content: it never enters a bundle, an export or a log line.

## 6. Work packages

1. **The interval.** A setable per-account interval with a 24-hour default, the refusal of an interval longer than the accepted one, and the admin route that reads and writes it. The freshness report shows the interval it is judging against.
2. **The scheduled job.** The `backup` work kind, the due-time projection that enqueues an account when its interval elapses, and the handler that writes the bundle through the existing export path, verifies it and records the freshness time.
3. **The monitoring.** Staleness becomes per account — an account with a one-hour interval is stale after an hour — readiness carries the stale count, and the admin view shows the interval beside the last backup and the age.
4. **The drill.** A restore of a real bundle into a second directory with the server stopped, on an account of a stated size, recording the wall time and the exact loss: the last committed message and event before the bundle was taken, against the state after the restore. This is the drill that turns the accepted interval into a measured RPO and RTO.

## 7. Crash, cancel and concurrency semantics

A backup that fails writes no bundle and moves no freshness time; the account's next
attempt is one interval later, and the stale set says so in the meantime. A worker killed
mid-backup lets its queue lease expire, so the item becomes claimable again, and a
partially written bundle is never published because the export writes to a temporary path
and publishes only on success. Two nodes never back up one account at once, because the
account lease serialises the handler and the queue is partitioned by placement node. The
drill states exactly what was lost: the messages and events written after the bundle was
taken, and nothing before it.

## 8. Migration and compatibility

None. An installation with no interval set keeps today's behaviour plus the 24-hour
default, and the bundle format does not change, so a bundle written by the scheduler
restores through the existing import path and one written by hand still does.

## 9. Tests and verification

Focused: the interval default, the refusal above the maximum, the per-account staleness
boundary, the handler that writes a bundle and records the time, the refusal of a second
writer for one account, and the route contract and permission entries for the new route.
Broad:

`@sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4
cargo test -p eggui-control --lib
`@

The drill is run by hand against a real account and its numbers go in the closure record;
it is not a unit test.

## 10. Acceptance

1. An administrator sets an interval for an account and reads it back; an account with no interval reports the 24-hour default.
2. The scheduled job writes that account's bundle on the interval and the freshness time moves with it; a failed backup moves neither the bundle nor the time.
3. The report marks an account stale against its own interval, and readiness carries the stale count.
4. A real drill restores a real bundle into a second directory and states the measured RPO, the measured RTO and the exact loss.
5. No content schema change and no bundle format change, and the existing import path restores a scheduler-written bundle.

## 11. Stop conditions

Stop and re-scope if: the scheduled backup cannot be serialised with the existing account
lease without a second writer; a bundle written by the scheduler cannot be restored by the
existing import path; the per-account staleness cannot be read from the control plane
without a schema change; or the drill cannot state its loss.

## 12. Closure evidence and handoff

The closure record gives the implementation commit, the commands and their results, the
drill's corpus, host, measured RPO, measured RTO and exact loss, and the mapping from each
acceptance item to its evidence. It also records what the drill still does not cover, so
the measured RPO is not read as a service objective for every account size.

The closure record is [plans/closure/hosting/016-status.md](../../closure/hosting/016-status.md).
It was written on 2026-12-13. The drill ran against a real 1-GiB account on a real node
and restored a real bundle into a second directory: the scheduled backup took 68.7 s, the
restore took 2.7 s, and the exact loss was 16 messages and 16 run events, measured by
identity rather than by timestamp. The work also found and fixed three defects, which
the record describes: a worker that could never start against a live node, a bundle that
carried the account database's write-ahead log and could therefore revert rows on a
restore, and a drill harness that never finished a run.
