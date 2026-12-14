# Hosting H017 — H016 corrective: a retry at the interval, a corrupt value at the default, and an export that says what it copies

Status: **closed** (2026-12-14, with a [closure record](../../closure/hosting/017-status.md)).
Corrective to [H016](016-scheduled-per-account-backups-and-rpo.md), drafted from the
2026-12-13 audit of `9345198` against the H016 plan and its closure record. It closed
the three follow-on findings that record left open and changed no acceptance item H016
already met. H016 is recorded `closed`, its condition discharged by this plan, and its
closure record annotates the findings rather than rewriting them.

Repository baseline: `bc8cad3` (branch `feat/reconcile-agent-web-memory-20261122`,
clean tree on 2026-12-14).

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md). Applicable ADRs:
[ADR-0049](../../adrs/ADR-0049-content-plane-ha.md) (option C, the per-account SQLite with
the H012 backup and import path, and the 24-hour accepted interval),
[ADR-0045](../../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md) (the quiesced move and
its verified hash manifest), [ADR-0047](../../adrs/ADR-0047-attachment-object-storage.md)
(content-addressed objects and the bucket backend, so a bundle may carry attachment metadata
rather than bytes). No new ADR: no durable decision, schema, bundle format or route moves.

Primary class: storage operations, with an invariant reading behind it. One capability: a
backup that waits its own interval whatever failed, an interval setting that a bad value
cannot make faster than accepted, and a guide that says what the export copies.

## 1. Objective

H016 made the accepted interval a fact of the running system, and its five acceptance items
are met. The audit that closed it found three defects that the gates did not, and it recorded
them as follow-on rather than fixing them.

The first is a retry schedule that contradicts the interval. `run_account_backup` returns
`Err` when the interval read or the freshness write fails, and the fleet answers `Err` with
the queue's 1 s–8 s backoff, so a failed backup is retried four more times within seconds
instead of one interval later — the behaviour the handler's own failure path was already
written to produce.

The second is a setting that a corrupt value can make expensive. A stored interval outside
the accepted range is clamped to the nearest bound, so a hand-written `0` becomes 1,000 ms,
the fastest interval any route may set, and the account is backed up with no idle gap. An
unreadable value falls back to the 24-hour default, so two corrupt values behave differently.

The third is a sentence that claims more than the code does. The guide says the snapshot is a
consistent image of the account; the database is, and the tree is not, because
`export_account` copies the tree before it takes the snapshot.

This plan fixes all three without moving a bound that is policy, the stall rule, the stale
count, the bundle format or the schema.

## 2. Readiness and dependencies

- **HARD:** Hosting H016 — the three findings reproduced at `9345198` and still at
  `bc8cad3`, because no code changed after them; H016 was recorded `conditionally closed`
  pending this plan, and this plan is what discharged it. H012 closed (the bundle, its
  manifest and `export_account`); H013
  closed (the queue, the account lease and `WorkDisposition`); H014 closed (the
  content-addressed objects and the bucket backend).
- **INTERFACE:** `run_account_backup` and `WorkDisposition`
  (`worker_fleet.rs:70`); `interval_from_settings` and `IntervalSource`
  (`backup_interval.rs:129`); `write_account_bundle` and `export_account`
  (`account_move.rs:391`, `:194`); `fail_work_item` on both backends
  (`eggui-control/src/work_queue.rs:241`, `postgres/work_queue.rs:137`);
  `ControlStore::set_server_setting`.
- **OPERATIONAL:** none. The drill's measured RPO and RTO stand: no work package moves a
  bundle's contents or the accepted default interval.

## 3. Inspected current-state evidence

Every item below is read from `bc8cad3`, not inferred.

**F1 — A failed backup takes the queue's backoff.** `run_account_backup`
(`scheduled_backup.rs:163`) reads the interval with `?` (`:174`) and writes the
freshness time with `?` (`:183`), so both return `Err`. The fleet's `Err` arm
(`worker_fleet.rs:859-866`) calls `fail_work_item`, which retries with
`retry_backoff_ms(attempts)` — 1 s, 2 s, 4 s, 8 s
(`eggui-control/src/work_queue.rs:126-129`) — and marks the item `failed` at attempts
≥ 5 (`:265-272`). The handler's own failure path is already one interval:
`WorkDisposition::Fail` (`worker_fleet.rs:841-866`) re-arms the item `Queued` at
`retry_at_ms`, resets attempts to 0 and keeps `last_error`. A failed export already
uses it (`scheduled_backup.rs:196-204`), so only the two control-plane failures bypass it.
The second is the expensive one: the bundle has already been written and verified
(`:181`) when the freshness write fails.

**F2 — A stored interval outside the range is clamped to the bound.**
`interval_from_settings` (`backup_interval.rs:129-147`) clamps into
`[MIN_BACKUP_INTERVAL_MS, MAX_BACKUP_INTERVAL_MS]` — 1,000 ms and 24 hours
(`:41-48`) — and reports `IntervalSource::Account` for it. `set_interval`
refuses both ends (`:178-187`), the view publishes both (`:229-231`), and
`set_interval` is the only production writer of `account_backup_interval/<id>`
(`:189`). The clamp therefore holds a bad value to the fastest *accepted* interval
rather than below the floor, and the account's backups run back to back: the worker polls once
a second (`worker_fleet.rs:59`), so the effective rate is bounded by the export itself
and never by an idle gap. A stored value that does not parse falls back to the default.

**F3 — The tree is copied before the snapshot.** `export_account`
(`account_move.rs:194`) copies the account tree into staging (`:232`,
`copy_account_files` at `:691`), takes the SQLite snapshot afterwards (`:246`),
and hashes the staged tree for the manifest (`:269-283`). `account export` quiesces
first: it calls `begin_move` and refuses if it cannot, and the router answers 503 for the
account while the move is in flight (`main.rs:1375-1397`). The scheduled worker and
`eggui backup --account` call `write_account_bundle` directly with no quiesce
(`scheduled_backup.rs:181`), and the guide advertises that command as running "without
stopping the server" (`docs/hosting-deployment.md:318`). The guide's per-account section
then says the snapshot "is a consistent image of the account whatever the live database was
doing at the time" (`:354-361`). The database is; the tree is a copy taken before it.
The store removes the database reference before the bytes on a delete
(`library.rs:309-311`), so a delete in the window can leave the snapshot referencing
bytes the copy did not see, and a create in the window leaves the copy without bytes the
snapshot references.

## 4. Why H016's gates missed these defects

- **The retry schedule.** The six gate tests (`scheduled_backup/gate.rs:164, 213, 257, 292,
  344, 385`) drive a healthy control plane or a failing export.
  `a_failed_backup_writes_no_bundle_and_moves_no_time` (`:213`) covers the export
  failure, which already takes the one-interval path; no test makes the interval read or the
  freshness write fail, so the `?` at `:174` and `:183` was never taken.
- **The clamp.** `a_stored_interval_outside_the_accepted_range_is_held_to_the_bound`
  (`backup_interval.rs:339-357`) asserts the clamp as designed, so the test agreed with
  the defect: it never asks what the account's backup rate becomes.
- **The guide's sentence.** No test reads a document, and the export gate runs against a quiet
  account, so the window has no fixture. `account export` quiesces, so the move path —
  the paragraph above the sentence — cannot reproduce it either.

## 5. Invariants and non-goals

- **One bundle writer, one restore path.** `write_account_bundle` stays the only writer
  and `verify_bundle` the only verifier; the bundle format, its manifest, the published
  rename and the import path do not change.
- **The interval policy does not move.** `MIN_BACKUP_INTERVAL_MS`,
  `MAX_BACKUP_INTERVAL_MS`, both refusals and the 24-hour default are ADR-0049's, and this
  plan changes neither end. `set_interval` still refuses 999 ms and anything above 24 hours
  with the named codes.
- **A failed backup still advances neither the bundle nor the time**, keeps the reason on its
  item, and is retried one interval later.
- **Readiness does not move.** The stall window, the lease-expiry rule and the stale count are
  unchanged, and a `Queued` item at `now + interval` on the owning node is left alone
  by the projection.
- **The account lease still serialises the handler**, so two workers never back up one account
  at once.
- **Non-goals:** quiescing a live backup, holding the attachment barrier across an export,
  changing the stall window, adding failover or WAL shipping, and changing the schema, the
  bundle format, a route, a permission entry or a work kind.

## 6. Expected changes

### 6.1 A failure waits one interval

`run_account_backup` keeps its signature and no longer returns `Err` for a
control-plane failure; a worker without the account registry is still an `Err`, and that
is a misconfigured worker rather than an account failure. The interval
lookup falls back to `DEFAULT_BACKUP_INTERVAL_MS` when it fails, and both control-plane
failure arms return `Ok(WorkDisposition::Fail { error, retry_at_ms: now + interval })`, so
the fleet's `Fail` branch re-arms the item at that instant with attempts reset and the
reason kept. `now` is read before the interval lookup. The fleet's `Err` arm stays as
it is for every other kind, because an unrecognised handler error is still a failure.

### 6.2 A corrupt interval is the default

`interval_from_settings` returns the default for a stored value outside the range,
exactly as it already does for a missing or unparseable one, so every corrupt value has one
behaviour and a bad setting cannot make an account's backups more frequent than the default.
The doc comment says so, and the view keeps publishing `min_interval_ms` and
`max_interval_ms`, so an operator still learns the accepted range from the route.

### 6.3 The guide and the export say what is copied

The guide's per-account section says the snapshot is a consistent image of the account
*database*, that the tree is copied around it, and that a file written or deleted between the
copy and the snapshot can therefore be absent from the bundle or referenced by the restored
database; it says the move quiesces the account and a live backup does not.
`export_account`'s doc comment states the same limit. Two code options are considered and
rejected here, and the record says why. Holding `lock_attachments` across both steps is the
pattern the whole-dataset backup uses (`local_ops.rs:129`), but the delete paths hold it
exclusively (`library.rs:241, 280, 425`) and the upload path does not hold it at all, so
the barrier would not stop a create without serialising every upload behind each per-account
backup. Snapshotting first moves the hole from a create to a delete only if a write stores
its bytes before its row, which this plan did not verify: the delete order is the half that
was read (`library.rs:309-311`), and the upload path's order against `register_attachment`
(`eggui-store/src/lib.rs:11861`) is the check a repair pass would need first. A bundle that is complete for a `local` account under a
live backup is a later line, and an `s3` account's bundle already carries no bytes.

## 7. Work packages

1. **The retry.** Owner: `crates/eggui-server/src/scheduled_backup.rs` and its gate.
   Both control-plane failures return the one-interval disposition. Tests:
   `a_failed_interval_read_retries_at_the_default_interval` drops
   `server_settings` in the fixture's control database and asserts `Ok(Fail)` with
   `retry_at_ms == now + DEFAULT_BACKUP_INTERVAL_MS` and no bundle;
   `a_failed_freshness_write_retries_at_the_accounts_interval` holds the write lock on a
   second connection and asserts the same with the account's own interval. The control
   database is in WAL mode, so a write transaction on a second connection blocks the
   freshness write while the interval read still succeeds: that is the ordering the finding
   names, and it needs no test-only seam. A `#[cfg(test)]` switch inside
   `eggui-control` would not have worked, because a dependency is not built with the
   server's test configuration, and a unit test over a disposition helper would not fail
   on the original code, which had no disposition to test.
2. **The default.** Owner: `crates/eggui-server/src/backup_interval.rs`. The
   out-of-range branch returns the default. Test:
   `a_stored_interval_outside_the_accepted_range_is_the_default` replaces the clamp test
   and asserts the default with `IntervalSource::Default` for `0` and for
   `MAX * 4`; the two refusal tests stay green unchanged.
3. **The guide.** Owner: `docs/hosting-deployment.md` and the `export_account` doc
   comment. No code. Verified by reading the diff of both files and by the corrected finding in
   the H016 record; no test reads a document.
4. **Gates and the record.** The broad gates below, then the H016 closure record, the registry
   and the roadmap.

## 8. Crash, cancel and concurrency semantics

- **A `Fail` re-arm is one upsert** keyed by the item's id, so a repeated attempt cannot
  create a second item for one account, and the account lease still serialises the handler.
- **The projection does not pull the retry forward.** The item is `Queued` on the owning
  node and the projection skips a `Queued` item on its own node, so the 60-second
  projection leaves the interval the handler set.
- **An operator still owns the retry.** `POST /api/v1/admin/work-items/{id}/retry` puts a
  failed item back on the queue, and it is unchanged.
- **A crash mid-backup is unchanged**: the queue lease expires, the item becomes claimable
  again, and the partial bundle is never published.
- **One corrupt setting is read the same way everywhere**, because the handler, the projection
  and the report all read `interval_from_settings`, so the scheduler and the staleness
  judgement cannot disagree about an account.

## 9. Migration and compatibility

No schema, no migration, no bundle format change and no route change. A control plane that
holds an interval outside the accepted range changes behaviour on upgrade — from the nearest
bound to the default — and that is the correction: no route can write such a value, because
`set_interval` refuses both ends, so only a hand-written control database or a restored
plane can hold one. The record states it, so an operator who wrote `0` by hand knows the
account moves to the 24-hour default rather than to continuous backups.

## 10. Tests and verification commands

Focused tests are WP1 and WP2's. Broad gates, from `/Users/davidbowman/projects/eggui`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4
cargo test -p eggui-control --lib
```

The Postgres control suite is needed only if `fail_work_item` changes; it does not. The
MinIO suite is not needed: no blob path changes. The drill is not re-run: no bundle content,
no default interval and no export step moves.

## 11. Acceptance

1. A control-plane failure on the interval read or on the freshness write returns a failure
   disposition that re-arms the item one interval later, resets its attempts and keeps its
   reason; no second bundle is written within the interval, and the original code fails both new
   tests.
2. A stored interval outside the accepted range is the 24-hour default and is reported with
   source `default`; `PUT` still refuses 999 ms and 172,800,000 ms with the named
   codes, and the view still publishes the accepted range.
3. The guide and `export_account`'s doc say the snapshot is a consistent image of the
   database, name the copy around it, the window and the move's quiesce, and claim nothing
   about the tree. No code path changes.
4. No schema, migration, route, permission entry, work kind or bundle format changes, and the
   drill's measured RPO and RTO stand.
5. Every gate in §10 passes, and the H016 closure record, the registry and the roadmap name
   this plan and the findings it closes.

## 12. Stop conditions

Stop and re-scope if: a one-interval retry needs a queue or disposition contract change; the
freshness-write failure cannot be produced without a production-visible switch; the
out-of-range branch cannot return the default without moving a refusal or the accepted range;
the guide's sentence cannot be made true without changing the export's ordering, which would
make this a code plan and need the barrier or the repair pass decided first; or an acceptance
item needs a schema, a migration or a bundle format change.

## 13. Closure evidence and handoff

Closure evidence: `plans/closure/hosting/017-status.md`, with a five-item
requirements-to-evidence matrix, the exact commands and their results, the two negative proofs
(each new test fails on `bc8cad3`), the migration impact, the known risks and a
`closed | conditionally closed | blocked | corrective pass required` recommendation.

Handoff: H016's five acceptance items stay met, and its closure record is annotated by this
plan rather than rewritten. The three findings the record lists become claims of the 017
closure record. A bundle that is complete for a `local` account under a live backup,
and the attachment barrier or repair pass that would provide it, are the next step in this line
and are not started here.
