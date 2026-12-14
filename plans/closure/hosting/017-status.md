# H017 — implementation status: the H016 corrective is closed

Status: **closed**, 2026-12-14. Corrective to [H016](016-status.md), which is now
closed: the three follow-on findings its record lists are closed, and none of its
five acceptance items changed. Implementation commits: `78977c3` (WP1),
`04f626f` (WP2) and `2ef1695` (WP3). No schema, migration, bundle
format, route, permission entry or work kind moved, so the drill's measured RPO and
RTO stand.

Related: [H017 plan](../../implementation/hosting/017-h016-corrective-backup-retry-and-export-truth.md),
[H016 closure record](016-status.md), [H016 plan](../../implementation/hosting/016-scheduled-per-account-backups-and-rpo.md),
[ADR-0049](../../adrs/ADR-0049-content-plane-ha.md), [hosting guide](../../../docs/hosting-deployment.md).

## What landed

**1. A failed backup retries on its own interval** (`78977c3`, WP1).
`run_account_backup` no longer returns `Err` for a control-plane failure: a
worker without the account registry is still `Err`, and that is a misconfigured worker
rather than an account failure. An interval read that fails
falls back to the accepted default before the export, and both control-plane
failure arms return `Ok(WorkDisposition::Fail { error, retry_at_ms })`: the interval
failure before the bundle and the freshness failure after it is written and verified.
The fleet's existing `Fail`
branch (`worker_fleet.rs:841`) re-arms the item `Queued` at that
instant, resets `attempts` to 0 and keeps the reason in `last_error`,
so a failed backup is retried one interval later instead of on the queue's 1 s-8 s
backoff. The fleet's `Err` arm still handles every other kind, because an
unrecognised handler error is still a failure.

**2. A corrupt interval is the default** (`04f626f`, WP2).
`interval_from_settings` returns the 24-hour default with source
`Default` for a stored value outside `[1,000 ms, 24 h]`, exactly as it
already did for a missing or unparseable one. Every corrupt value now has one
behaviour, and a hand-written `0` cannot ask for a backup per worker poll.
`set_interval` still refuses 999 ms with `backup_interval_too_short`
and 172,800,000 ms with `backup_interval_too_long`, the 24-hour ceiling did
not move, and the view still publishes `min_interval_ms` and
`max_interval_ms`.

**3. The guide and the export say what is copied** (`2ef1695`, WP3). The
guide's per-account section and `export_account`'s doc comment say the
snapshot is a consistent image of the account database, not of the account: the tree
is copied before the snapshot is taken, a file written between them is absent from
the bundle and a file deleted between them is in the bundle and referenced by
nothing, so a restored database can reference bytes the bundle does not carry. Both
say `account export` quiesces the account and `eggui backup --account`
and the scheduled job take no such step. No executable line changed.

## Acceptance items

| # | Acceptance item | State |
| --- | --- | --- |
| 1 | A control-plane failure on the interval read or on the freshness write returns a failure disposition that re-arms the item one interval later, resets its attempts and keeps its reason; no second bundle is written within the interval, and the original code fails both new tests. | **Met**: `run_account_backup` returns `Ok(Fail)` on both paths, and the two gates pass against the shipped handler (10 passed in the `scheduled_backup` filter) and both fail on `bc8cad3` (negative proof below). The gates assert the disposition with the exact `retry_at_ms`, the kept reason and no bundle; the fleet's unchanged `Fail` branch resets the attempts and keeps the reason. The freshness gate holds the control database's write lock on a second connection, so the interval read succeeds while the freshness write fails. |
| 2 | A stored interval outside the accepted range is the 24-hour default and is reported with source `default`; `PUT` still refuses 999 ms and 172,800,000 ms with the named codes, and the view still publishes the accepted range. | **Met**: `a_stored_interval_outside_the_accepted_range_is_the_default` asserts the default and `IntervalSource::Default` for `0` and `MAX * 4`, and it fails on the clamp (negative proof below). The two refusal tests still pass unchanged, `set_interval`'s two refusals and the 24-hour ceiling are untouched, and `BackupInterval::view` still publishes both bounds. |
| 3 | The guide and `export_account`'s doc say the snapshot is a consistent image of the database, name the copy around it, the window and the move's quiesce, and claim nothing about the tree. No code path changes. | **Met**: the diff of `2ef1695` holds the rewritten paragraph in `docs/hosting-deployment.md` and the added doc comment on `export_account`; both name the database, the copy before the snapshot, the window and the quiesce, and neither claims the tree is consistent. The commit changes one document and one doc comment and no executable line. No test reads a document, so this item's evidence is the diff, not a gate. |
| 4 | No schema, migration, route, permission entry, work kind or bundle format changes, and the drill's measured RPO and RTO stand. | **Met**: the three commits change two Rust files and one document, and no SQL, migration, route signature, permission entry or work kind is added or changed (the `backup` kind is H016's). The control-plane schema stays 9 and the content schema does not move. The drill is not re-run because no bundle content, default interval or export step moved, so its measured RPO and RTO stand. |
| 5 | Every gate in §10 passes, and the H016 closure record, the registry and the roadmap name this plan and the findings it closes. | **Met**: the gate table below is green; the H016 record now reads `closed` and points at this plan and record, and the registry and the roadmap name both. |

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | clean, after WP2 and at the end |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean, after WP2 (10.56 s) and cached at the end (0.38 s) |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 scheduled_backup` | 10 passed, 0 failed (9.43 s), after WP1 |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 backup` | 37 passed, 0 failed (13.89 s), after WP2 |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | 1,435 passed, 0 failed, 10 ignored (400.26 s) |
| `cargo test -p eggui-control --lib` | 57 passed, 0 failed (3.26 s) |
| The Postgres control suite | not run: `fail_work_item` did not change, and the disposition re-arms through `enqueue_work_item`, which both backends already implement |
| The MinIO blob suite | not run: no blob path changed |
| The drill | not run: no bundle content, default interval or export step moved |

## Negative proofs

**WP1, the two new gates.** The implementation was stashed — the gates were kept
and `scheduled_backup.rs` was dropped — and both gates were run unchanged
against `bc8cad3`. They compile against the old handler and fail on it.

~~~text
running 2 tests
test scheduled_backup::gate::a_failed_interval_read_retries_at_the_default_interval ... FAILED
test scheduled_backup::gate::a_failed_freshness_write_retries_at_the_accounts_interval ... FAILED

thread 'scheduled_backup::gate::a_failed_interval_read_retries_at_the_default_interval' panicked at crates/eggui-server/src/scheduled_backup/gate.rs:290:6:
a control-plane failure is a disposition, not a handler error: "the backup interval could not be read: Control database operation failed: no such table: server_settings"

thread 'scheduled_backup::gate::a_failed_freshness_write_retries_at_the_accounts_interval' panicked at crates/eggui-server/src/scheduled_backup/gate.rs:344:6:
a control-plane failure is a disposition, not a handler error: "the backup time could not be recorded: Control database operation failed: database is locked"

test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 1443 filtered out; finished in 6.81s
~~~

**WP2, the replaced gate.** The accepted module was saved, the old clamp was put
back, and the new gate was run against it: a stored `0` reads back as
1,000 ms, the fastest accepted interval, instead of the 24-hour default.

~~~text
thread 'backup_interval::tests::a_stored_interval_outside_the_accepted_range_is_the_default' panicked at crates/eggui-server/src/backup_interval.rs:348:9:
assertion `left == right` failed
  left: 1000
 right: 86400000

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1444 filtered out; finished in 0.02s
~~~

WP3 has no negative proof and needs none: no executable line changed, so its
evidence is the diff itself (`git show 2ef1695`), not a test.

## Migration impact

None. No schema, migration, route, permission entry, work kind or bundle format
changes, so a restore of an existing bundle and the import path are unchanged. One
behaviour changes on upgrade: a control plane that holds an interval outside the
accepted range — which only a hand-written control database or a restored plane can
hold, because `set_interval` refuses both ends — now reports the 24-hour
default rather than the nearest bound. An operator who wrote `0` by hand sees
the account move to the default. The plan states it, and the guide's interval
section already publishes the accepted range.

## Known risks

- **The retry depends on the fleet's `Fail` branch**, which is unchanged and
  already used by a failed export. The projection skips a `Queued` item on its
  own node, so the 60-second projection does not pull the retry forward, and
  `POST /api/v1/admin/work-items/{id}/retry` still forces one.
- **The freshness gate takes the 5-second busy timeout.** It holds a write
  transaction on a second connection, so the freshness write blocks while the
  interval read succeeds; the test therefore adds about five seconds to the suite.
- **The export's window remains for a live backup.** The bundle can reference bytes
  it does not carry, and a `local` account backed up under writes can still
  produce one. The guide now states it instead of claiming consistency; the
  attachment barrier or a verified snapshot-first repair is the next step and is not
  started.
- **The interval's upgrade behaviour change is intended**, and the plan and this
  record state it: it is the correction, not a regression.

## Limits and omissions

- One host, one SQLite control plane. The Postgres control suite was not re-run
  because `fail_work_item` did not change; the disposition re-arms through
  `enqueue_work_item`, which both backends already implement and their
  suites cover. The MinIO suite was not re-run because no blob path changed.
- The freshness gate proves the ordering with a write lock on a second connection,
  not with a production-visible switch: a failure only a crash produces is not
  covered.
- WP3 has no executable gate. No test reads a document, so the claim rests on the
  diff and on the guide's reader.
- The drill was not re-run, so the measured RPO and RTO are the H016 measurement
  unchanged, not a new one.

## Follow-on work

A bundle that is complete for a `local` account under a live backup, and the
attachment barrier or repair pass that would provide it, are the next step in this
line and are not started. The plan records the two rejected code options and why:
holding `lock_attachments` across both steps would serialise every upload
behind each per-account backup, and snapshotting first would only move the gap if a
write stored its bytes before its row, which this work did not verify.

## Recommendation

**closed.** The two code findings each have a gate that fails on `bc8cad3`,
the guide's claim is replaced by one the code supports, and no acceptance item of
H016 moved. H016 is recorded `closed` with this plan and this record as its
discharged condition.
