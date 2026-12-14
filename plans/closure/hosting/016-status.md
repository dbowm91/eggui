# H016 — implementation status: scheduled per-account backups and the RPO drill are closed

Status: **closed**, 2026-12-14 (reconciled 2026-12-14 by [H019](019-status.md)).
Implementation commit: `9345198`. Every acceptance
item is proved by a gate that runs the shipped code; the drill ran against a real
account on a real node and restored a real bundle into a second directory. The control-plane schema did not move: the
interval rides the existing server-settings table, so no migration and no content
schema change ship with this work.

The condition that made this record conditional is discharged. The three follow-on
findings the audit found after the gates above ran are closed by
[H017](../../implementation/hosting/017-h016-corrective-backup-retry-and-export-truth.md) and its [closure record](017-status.md), which changed no
acceptance item in this record: a failed backup took the queue's short backoff
instead of its own interval, a stored interval outside the accepted range was held
to a bound rather than to the default, and the guide claimed the account was
consistent rather than the database. The findings below are kept as the audit
recorded them.

Related: [H016 plan](../../implementation/hosting/016-scheduled-per-account-backups-and-rpo.md),
[ADR-0049](../../adrs/ADR-0049-content-plane-ha.md), [H015 closure record](015-status.md),
[H012 closure record](012-status.md), [H013 closure record](013-status.md),
[hosting guide](../../../docs/hosting-deployment.md).

## What landed

**1. The interval** (`crates/eggui-server/src/backup_interval.rs`). A per-account
interval in the control plane, under the server setting
`account_backup_interval/<account_id>`, holding milliseconds. An absent interval
means 86,400,000 ms — 24 hours, the value ADR-0049 accepts. `GET` and `PUT`
`/api/v1/admin/accounts/<id>/backup-interval` read and write it, with ServerRead
and ServerManage. A longer interval is refused and the refusal names the accepted
value, because raising the ceiling takes an owner decision and not a configuration
value. A stored interval outside the accepted range is clamped to the nearest bound
and an unparseable one falls back to the default, so a bad value cannot make an
account un-backable. The interval is configuration and never content: it enters no
bundle, no export and no log line.

**2. The scheduled job** (`crates/eggui-server/src/scheduled_backup.rs`). A sixth
work kind, `backup`, in the H013 queue. `project_due_backups` enqueues an account
when its own interval has elapsed — an account that was never backed up is due
immediately — and the projection is scoped to the node that runs it and to the
kinds its worker claims, so a deployment that does not claim the `backup` kind
enqueues nothing. The handler writes the bundle through
`account_move::write_account_bundle`, the same writer the operator's
`eggui backup --account` uses, so a scheduled bundle and a hand-written bundle are
the same bytes with the same manifest and one restore path serves both. The bundle
is written to a temporary path and published by a rename, so a half-written bundle
is never visible as a restore point, and the freshness time moves only after the
bundle is written and verified: a failed backup advances neither the bundle nor
the time. A failed export is recorded on the queue item with the reason and
re-arms the item one full interval later rather than the queue's generic short
backoff, which would contradict the interval the operator set. The interval read
and the freshness write return an error and take that backoff; the corrective
pass below records it as an open finding.

**3. The monitoring** (`crates/eggui-server/src/backup_freshness.rs`,
`crates/eggui-server/src/hosting.rs`). Staleness is judged per account against its
own interval, so an account on a one-hour interval goes stale after an hour and one
on the default goes stale after 24 hours. The freshness report shows the interval it
judged each account against beside the last backup and the age, and readiness
carries `stale_backup_accounts`: the number of accounts that do not meet their own
interval, including the accounts never backed up.

## Three defects the work found and fixed

The implementation was proved against the running product rather than only against
its own tests, and that found three defects that the unit tests did not. All three
are fixed and all three are covered by a gate.

**A. The worker could never start against a live node** (pre-existing, from H013).
`crates/eggui-server/src/main.rs` refused a worker unless the node state was
`healthy` or `draining`. No such state exists: the control plane's vocabulary is
`ready`, `draining` and `unreachable` (`eggui_control::placement`). A worker started
against a node the server had registered therefore exited with `Error: the node
node-a is ready` — it read the real state and compared it against a name that no
node can hold. The H013 gate had only exercised the fleet in process, so the
command-line path was never run. The check now accepts `ready` and `draining` and
refuses `unreachable`, using the constants the control plane defines.

**B. A bundle carried the database's write-ahead log, and a restore could silently
revert rows.** `account_move::copy_directory_contents` skipped the account database
itself but copied the `eggui.sqlite3-wal` and `eggui.sqlite3-shm` sidecars beside
it. Those sidecars belong to the live database, not to the snapshot the export
writes. The hazard is not theoretical: with the log copied before the snapshot and
the account written to in between, SQLite recovers the older log over the newer
snapshot and the restored database reverts to the older pages. A standalone
reproduction showed a six-row snapshot restored with the stale log as two rows, and
the same snapshot restored without the sidecars as six rows. The export now excludes
the sidecars from the copy and from the manifest, reusing the helper the
whole-installation backup path already used. The regression test
`export_omits_the_database_sidecars_so_a_restore_keeps_every_row` fails when either
filter is removed.

**C. The drill harness never finished a run.** The harness wrote a `TextDelta` and
no terminal event, so the conversation kept an active generation and the next
`begin_run` was refused with `StoreError("This conversation already has an active
generation.")`. The harness now writes a terminal `Completed` event, so each seeded
message is a complete run and the same conversation can be written to repeatedly.
This was a defect in the drill harness, which lives under `target/` and is not
product code.

## Corrective pass: two availability defects the audit found

An audit of `9345198` after closure found two defects that the gates and the drill
did not reach. Both are fixed in `18cda63` and `59d05ba`, and each has a gate of
its own.

**D. The projection queued work that no worker may claim.** `project_due_backups`
took no kinds, and `run_worker` spawned it whatever `--kinds` the worker was given.
A worker started with the kinds an existing installation already had
(`tasks,bots,memory,library,coding`) therefore armed every due account on its node,
nothing claimed those items, and `worker_fleet::readiness` — which took the oldest
queued item across every kind and every node — reported the queue stalled five
minutes later, so `GET /api/v1/readyz` answered 503 for the whole installation.
The claim above that a deployment which does not claim the `backup` kind is never
left with due work nobody claims was true only for `serve --no-workers`. The
projection now takes the worker's kinds and enqueues nothing when the worker does
not claim `backup`; `a_worker_without_the_backup_kind_queues_no_backup` fails when
the guard is removed.

**E. The first sweep tripped the stall rule even with the kind claimed.** The
projection arms up to 256 accounts at once with a due time in the past — an account
last backed up two days ago on a one-day interval is armed a day overdue — and
draining that backlog takes far longer than the five-minute window: four workers at
68.7 s per 1 GiB account drain about 17 accounts in five minutes. Readiness counted
that backlog as a stall from the first second of the sweep and stayed 503 until it
drained, for as long as 73 minutes on 256 drill-sized accounts. The rule now judges
each kind: a kind whose oldest due item is more than five minutes overdue **and that
holds no unexpired lease** is stalled. A kind a worker is draining is progress
rather than a stall. H016 intended a kind whose worker died to turn readiness red
once its last lease expired, but the implementation's `queue_depth` counted only
queued rows, so a dead worker holding the kind's only item stayed green;
[H019](019-status.md) fixes `queue_depth` to count expired leased rows as due work,
adds a lone-expired-lease gate, and updates
`worker_fleet_readiness_is_not_stalled_by_a_drained_backlog` to assert the expired
lease's due time. The claim path still reclaims an expired item only for a worker
that asks for its kind, so counting the stale rows as a drain would hide the stall
readiness exists to report.

Three smaller findings are follow-on here, and the recommendation above is
conditional on them:

- `run_account_backup` returns `Err` when the interval read or the freshness write
  fails, and the fleet answers `Err` with the queue's 1 s–1 h backoff. A bundle
  whose freshness write failed once is therefore re-exported up to four more times
  within minutes instead of one interval later.
- A stored interval below the floor is clamped up to 1,000 ms rather than to the
  24-hour default, so a hand-written `0` asks for one backup per second, the rate
  the floor exists to prevent. A stored value that does not parse does fall back to
  the default.
- The guide's sentence says the snapshot is a consistent image of the account. The
  database is; the tree is not, because `export_account` copies the tree before it
  takes the snapshot, so an attachment written in between is referenced by the
  restored database and absent from the bundle.

Reading the code for this status corrected two of those sentences. 1,000 ms is
`MIN_BACKUP_INTERVAL_MS` and the shortest interval the route accepts, so a stored
`0` is held to the fastest accepted interval, and what a one-second interval
produces is back-to-back backups rather than one per second: the worker polls once
a second and an export takes as long as it takes. And `account export` does
quiesce the account, because `begin_move` runs before the export reads anything
and the router answers 503 while the move is in flight, so the third finding is
about `eggui backup --account` and the scheduled job, which run against a live
account, and about the guide's sentence in the per-account section rather than the
one in the move section.

## What was measured

The drill ran by hand against a real account and a real node, and it is not a unit
test. The harness is disposable and lives under `target/h016-drill`; the script is
`target/h016-drill/run.sh` and its transcript is `target/h016-drill-run/drill.log`.

Host: Apple M4 Pro, Darwin 25.6.0 arm64, macOS 26.6.2. The binary was the release
build of the shipped `eggui` (`target/release/eggui`, built 2026-12-13 00:24:54).

The corpus matches the H015 spike's 1-GiB corpus so the backup cost is comparable:
588 runs of a 900,000-character body over 256 conversations, 1,066,430,464 bytes of
account database. It is synthetic and exceptionally compressible, exactly as the
spike's was, and it is not representative of tenant content.

| Measurement | Observed | Interpretation and limit |
| --- | --- | --- |
| Corpus | 1,066,430,464 bytes; 1,177 messages; 1,176 run events | 588 runs of 900 KB over 256 conversations, matching the H015 spike's 1-GiB corpus. |
| Scheduled backup | 68,727 ms wall; bundle 3,495,683 bytes | The scheduled worker claimed the account on its node and wrote the bundle. The H015 spike's operator-command backup of the same corpus took 126.15 s in a debug build; this is a release build. It excludes network transfer and second-host variance. |
| Bundle contents | `manifest.json`, `account/eggui.sqlite3` | No database sidecar. The manifest names one file and hashes it. |
| Restore (RTO) | 2,672 ms wall into a second directory | The whole `eggui account import` of the 1-GiB bundle: verification, staging and install. The H015 spike's debug-build import of the same corpus took 42.10 s. Local same-host, local disk, warm page cache; it excludes network transfer, failure detection and service restart, and it is not a service objective. |
| Data loss window (RPO) | at most 69,430 ms | The bundle holds every write up to the snapshot and lost every write after it. The snapshot instant lies between the newest write the bundle holds (1797121606387) and the oldest write it lost (1797121675817), so the window is bounded above by the difference. The freshness record reports 68,077 ms, from the backup's start to the last committed write; it stores the start rather than the snapshot, so the recorded restore point looks older than the data it holds. That direction is the safe one. |
| Exact loss | 16 messages, 16 run events, 7,200,664 message bytes | Measured by identity, not by timestamp. See below. |
| What the restore holds | 1,177 messages, 1,176 run events, 529,251,538 content bytes | Exactly what the source held when the snapshot was taken. Nothing was lost or reverted in the restore itself. |

The exact loss is 16 messages and 16 run events, and the arithmetic is exact: the
drill wrote 8 runs after the bundle was taken, and each run is one user message,
one assistant message, one `text_delta` event and one `completed` event. The source
held 1,193 messages and 1,192 run events; the restore holds 1,177 and 1,176. Every
lost identity is one of those 8 runs, and nothing before the bundle was taken was
lost. The loss was measured by diffing the message identifiers and the
`(run_id, sequence)` event identities between the source database and the restored
database, because a timestamp cannot measure it: the freshness record stores the
instant the backup began, while the snapshot is taken during the export, so a write
that lands in between is inside the bundle by neither measure. The same distinction
bounds the window: the drill can say the loss window was at most 69,430 ms, and
cannot narrow it further without instrumenting the export itself.

## How the drill was run

The harness is disposable and lives under `target/h016-drill`; it is not product
code and it is not committed, exactly as the H015 spike's harness was not. The
commands below are the drill, and the transcript is `target/h016-drill-run/drill.log`.

```sh
# 1. the installation starts and seeds its first account; the web node runs no
#    worker of its own, so the worker below is the only claimant
target/release/eggui serve --data-dir DATA --config-dir CONFIG \
  --bind 127.0.0.1:8791 --role single --node-id node-a --no-workers

# 2. the corpus: 588 runs of 900 KB over 256 conversations, each run finished by a
#    terminal event
target/release/h016-drill seed --data-dir DATA --account ACCOUNT \
  --messages 588 --bytes 900000 --label corpus --conversations 256

# 3. the scheduled backup runs on the node that owns the account
EGGUI_BACKUP_DIR=BACKUPS target/release/eggui worker --node-id node-a \
  --kinds backup --data-dir DATA --config-dir CONFIG

# 4. the loss: eight more runs, written after the bundle was taken
target/release/h016-drill seed --data-dir DATA --account ACCOUNT \
  --messages 8 --bytes 900000 --label loss --conversation CONVERSATION

# 5. the server stops, and the bundle is restored into a second directory
target/release/eggui account import --bundle BUNDLE --account ACCOUNT \
  --data-dir RESTORE --config-dir CONFIG

# 6. the exact loss, measured by identity rather than by timestamp
target/release/h016-drill diff --source-dir DATA --restored-dir RESTORE --account ACCOUNT
```

The `diff` compares the message identifiers and the `(run_id, sequence)` event
identities of the two databases, and reports how many identities the source holds
and the restore does not.

## Acceptance items

| # | Acceptance item | State |
| --- | --- | --- |
| 1 | An administrator sets an interval for an account and reads it back; an account with no interval reports the 24-hour default. | **Met**: `backup_interval.rs` holds the route handlers, the default, the refusal above the maximum and the default fallback for an out-of-range stored value (originally described as clamping; corrected by H017), with eight unit tests, and the route contract and permission entries ship with it. Proved live against the shipped server: an account with no interval reported 86,400,000 ms with the source `default`, a `PUT` of 3,600,000 ms was accepted and read back, and a `PUT` of 172,800,000 ms was refused with HTTP 400 and the code `backup_interval_too_long`, naming the accepted 24-hour value; the refusal left the stored interval unchanged. |
| 2 | The scheduled job writes that account's bundle on the interval and the freshness time moves with it; a failed backup moves neither the bundle nor the time. | **Met**: the drill ran the shipped `eggui worker --kinds backup` against a live node and it wrote the bundle and moved the freshness record; the queue item was re-armed one interval later. A failure returns a disposition that records the reason and re-arms the item a full interval later, and the freshness time moves only after the bundle is written and verified. |
| 3 | The report marks an account stale against its own interval, and readiness carries the stale count. | **Met**: `freshness_report` judges each account against its own interval, the admin view shows that interval beside the last backup, and readiness carries `stale_backup_accounts`. |
| 4 | A real drill restores a real bundle into a second directory and states the measured RPO, the measured RTO and the exact loss. | **Met**: the drill above restored a 1-GiB bundle into a second directory with the server stopped and states all three. |
| 5 | No content schema change and no bundle format change, and the existing import path restores a scheduler-written bundle. | **Met**: the control-plane schema stayed at 9 and the content schema was untouched; the drill's restore used the unchanged `eggui account import` path on a bundle the scheduler wrote. |

## H019 corrective reconciliation

The drill's 68.7-second scheduled backup outlived the fleet's 60-second work-item
lease. Only the account lease was renewed, so another poll could reclaim the item
and reject the stale handler's completion. [H019](019-status.md) renews the
work-item lease alongside the account lease, fences dispositions on the claimed
`attempts`, replaces the unconditional `Fail` re-arm with a conditional one,
releases an account on a panicking handler, and makes readiness count expired
leased rows. No backup interval, handler outcome or bundle format changed, so the
measured RPO and RTO above stand.

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | 1,433 passed, 0 failed, 10 ignored (1,431 before the corrective pass below) |
| `cargo test -p eggui-control --lib` | 57 passed, 0 failed |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 57 passed, 0 failed |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | 32 passed, 0 failed, against a real MinIO server |
| The drill itself | the transcript in the table above |

Every row above was re-run on `59d05ba` after the corrective pass: fmt and clippy
are clean again and the server suite is 1,433 passed, because the two new gates
join it. The control and MinIO rows were not re-run there: no change reaches
`eggui-control` or the blob store.

## Limits and omissions

The drill is a local observation on one host, not a service objective.

- The corpus is synthetic repeated-x content and is exceptionally compressible, so
  the bundle is 3.5 MB for a 1-GiB account and the archive size is not
  representative of tenant content. No high-entropy or attachment corpus was run.
- The restore is local, same-host, local disk, with a warm page cache. It measures
  no network transfer, no failure detection and no service restart, and it is not
  the time to restore a service.
- The default bundle destination is the node's own disk (`<data-dir>/backups`), so a
  bundle protects against corruption and operator error, not against the loss of the
  node. Point `EGGUI_BACKUP_DIR` at a shared volume when the bundle has to survive
  the node. No shared-volume or second-host restore was measured.
- The drill wrote 8 runs inside the loss window. The window was created by the
  drill, so the 69,430 ms bound measures the window the drill opened, not the
  system's behaviour under a real outage, and it does not bound the loss for an
  account of another size or a different write rate.
- One drill run on one host. No repeated trial, no variance figure, and no
  release-profile capacity run for the backup kind against many accounts at once.
- The `backup` kind was claimed by one worker on one node. The two-node case — a
  move in flight while a backup projects, or a node lost mid-backup — was not
  drilled.

The measured RPO replaces the accepted 24-hour interval for this corpus on this
host and is not a service objective for every account size. The 24-hour default
remains the accepted interval ADR-0049 names.

## What was not done

No automatic failover, no WAL shipping, no Postgres content store and no second
writer ship with this work, and none of them is in scope. The content schema did not
move. The interval ceiling was not raised: 24 hours is the accepted value, and
raising it takes an owner decision.

## Follow-on work

The three findings above are closed by
[H017](../../implementation/hosting/017-h016-corrective-backup-retry-and-export-truth.md) and its [closure record](017-status.md): a failed backup now
retries on its own interval, a stored interval outside the accepted range is the
default rather than the nearest bound, and the guide and `export_account`'s doc say
the snapshot is a consistent image of the database rather than of the account. The
017 record carries the two gates, their negative proofs and the migration impact, and
this record's acceptance items did not move.

A bundle that is complete for a `local` account under a live backup, and the
attachment barrier or repair pass that would provide it, are the next step in this
line and are not started.

Everything else in this plan is done. The measured RPO and RTO above are the
baseline a later scale line can compare against; a shared-volume or second-host
restore, and a drill against high-entropy content, are the measurements the limits
above name and are not claimed here.

## Recommendation

**closed**, with the H019 corrective discharged; see [H019](019-status.md).
