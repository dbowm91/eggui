# Hosting H019 — H013/H016 corrective: work-item leases renew, stale writers are fenced, and readiness sees a dead worker

Status: **closed** (2026-12-14, with a [closure record](../../closure/hosting/019-status.md)). Corrective to [H013](013-background-worker-fleet.md) and
[H016](016-scheduled-per-account-backups-and-rpo.md), drafted from the 2026-12-14 audit of
`1255777` against H011–H017. The work item's 60-second lease is never renewed while a
handler runs, although the H016 drill's scheduled backup took 68.7 s; a reclaimed item
is rescheduled and then written by a stale handler without a fencing token; a panicking
handler leaks its account from the fleet's active set; and readiness never turns red
for a dead worker holding the only leased item of its kind. No schema change is
needed for the lease renewal and readiness fixes; the fencing check can use the
existing `attempts` value.

Repository baseline: `1255777` (branch `feat/reconcile-agent-web-memory-20261122`,
clean tree on 2026-12-14 apart from the owner's untracked closure screenshots).

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md). Applicable ADRs:
[ADR-0048](../../adrs/ADR-0048-content-plane-high-availability-criteria.md) and
[ADR-0049](../../adrs/ADR-0049-content-plane-ha.md) (backup interval and RPO/RTO are
unchanged); H013's queue contract in `eggui-control` is an interface dependency. No new
ADR: no durable decision moves.

Primary class: distributed work-queue concurrency and availability reporting.

## 1. Objective

H013 gave background work a queue with a 60-second work-item lease and a separate
60-second account lease that the fleet renews while a handler runs. H016 added a
backup handler whose measured 1-GiB run is 68.7 s. The account lease is renewed; the
work-item lease is not. Once the item's lease expires, another poll can reclaim the row
while the first handler is still running, the same worker's `active_accounts` guard
reschedules it to `now + 1 s`, and the stale handler's completion is rejected because
the row is no longer leased to it. The item then runs again immediately, defeating the
one-interval retry and the one-run guarantee. Separately, the `Fail` disposition
overwrites the item with an unconditional upsert, a panicking handler leaves its
account permanently blocked on that worker, and readiness treats a kind with only an
expired leased item as healthy because `queue_depth`'s oldest-due value covers only
`queued` rows.

The correction makes the work-item lease live as long as the handler, fences every
disposition on the claim generation, releases the active account on every join result,
and counts an expired lease as due work for the stall rule. The queue's public
behaviour, the account lease's 60-second constant, the 30-second revocation bound and
the backup interval are unchanged.

## 2. Readiness and dependencies

- **HARD:** Hosting H013 closed (queue, work items, account lease and fleet); H016
  closed (the `backup` kind and `WorkDisposition::Fail`). H017 closed (H016's retry
  disposition is unchanged).
- **INTERFACE:** `WorkFleet`, `process_item`, `run_loop`, `readiness` in
  `crates/eggui-server/src/worker_fleet.rs`; the control methods `claim_work_items`,
  `complete_work_item`, `fail_work_item`, `reschedule_work_item`, `enqueue_work_item`,
  `acquire_account_lease` and `queue_depth` in `crates/eggui-control/src/work_queue.rs`
  and `postgres/work_queue.rs`; `QueueDepth` and `WorkerReadiness` views in the
  readiness/admin handlers.
- **OPERATIONAL:** the Postgres control suite must run for any changed queue SQL; the
  server suite runs both backends for the SQLite path.

## 3. Inspected current-state evidence

Every item below is read from `1255777`.

**F1 — The work-item lease is not renewed.** `WORK_LEASE_MS` is 60,000 ms and
`ACCOUNT_LEASE_MS` is 60,000 ms (`worker_fleet.rs:55-57`). `claim_work_items` is called
with `WORK_LEASE_MS` (`worker_fleet.rs:655-663`; the SQL sets `lease_until_ms=$2` at
`postgres/work_queue.rs:95`). `process_item` renews only the account lease in its
select loop (`worker_fleet.rs:790-819`: `acquire_account_lease` every
`ACCOUNT_LEASE_RENEW_INTERVAL`); there is no `renew_work_item_lease` method or call in
either backend. The H016 closure record's drill measured the scheduled backup at
68,727 ms (`plans/closure/hosting/016-status.md:179`), longer than the work lease.
`claim_work_items` reclaims `state='leased' AND lease_until_ms <= now` on every poll
(`postgres/work_queue.rs:95`; `worker_fleet.rs:59` polls every second), so a second
worker or the same worker can take the row while the first handler is still running.
On the same worker `active_accounts.insert` is false (`worker_fleet.rs:669-680`) and the
row is `reschedule_work_item`'d to `now + 1 s`, which clears `lease_owner`; on another
worker the account-lease acquisition fails (`:761-777`) and the row is also rescheduled
to `now + 1 s`. When the first handler finishes, `complete_work_item` requires
`lease_owner=$2` (`postgres/work_queue.rs:126`), the rescheduled row has no owner, so
completion returns false and the queued item runs again one second later. The claimed
"one interval" retry does not hold for a handler longer than 60 s.

**F2 — Stale dispositions are not fenced.** `complete_work_item` and
`reschedule_work_item` match only `id` and `lease_owner`
(`postgres/work_queue.rs:126,189`; SQLite `work_queue.rs:222,281`).
`WorkDisposition::Fail` clones the claimed item and calls `enqueue_work_item`
(`worker_fleet.rs:841-858`), whose Postgres SQL is an unconditional upsert
(`postgres/work_queue.rs:56-58`; SQLite `work_queue.rs:141`). A handler whose lease was
reclaimed by another worker, or whose row was taken by the same owner after re-claim,
still has the same owner id and can overwrite `state`, `lease_owner`, `lease_until_ms`,
`attempts`, `due_at_ms` and `last_error`. The `attempts` counter increments on every
claim and is the existing generation value that distinguishes claims.

**F3 — A panicking handler leaks its account.** `run_loop` spawns tasks returning the
account id (`worker_fleet.rs:680-687`) and removes the account only on
`Some(Ok(account_id))` (`:696-703` and the drain at `:706-714`). A handler panic makes
`join_next` yield `Some(Err(JoinError))`; the account id is dropped and stays in
`active_accounts` for the life of the worker. Every later item for that account is
then rescheduled to `now + 1 s` forever (`:669-680`) and never runs on that worker.

**F4 — Readiness ignores a dead worker's only leased item.** `queue_depth` computes
`oldest_due_at_ms` only for `state='queued'` (`postgres/work_queue.rs:231-249`; SQLite
`work_queue.rs:341-360`). `readiness` (`worker_fleet.rs:345-380`) builds `draining`
from unexpired leased items and sets `stalled` only when a kind has an
`oldest_due_at_ms` older than `STALLED_QUEUE_MS`. If a worker dies holding the only item
for a kind, the row stays `leased` with no queued row for that kind: `queued=0`,
`oldest_due_at_ms=None`, `draining` excludes the expired lease, and `stalled` is false
forever while no worker asks for that kind. The H016 closure record claims the
opposite at `plans/closure/hosting/016-status.md:128-133`.

**F5 — The closure evidence overstates both claims.** H013's acceptance item 2 says
"A killed worker's item is retried after lease expiry and no run is duplicated" is
proved by a gate that calls `claim_work_items` directly at `+6 ms` and models the run
claim with an in-memory `HashSet` (`worker_fleet/gate.rs:189-225`); no fleet handler
runs longer than its lease. H016's readiness gate creates an unexpired leased item and
an overdue queued `backlog-item`, then expires the lease while the queued backlog
remains (`worker_fleet/gate.rs:467-500`), so the `stalled` assertion passes because of
the backlog, not because of the expired leased item. H016's record also still describes
the stored interval as "clamped to the nearest bound"
(`plans/closure/hosting/016-status.md:240`), which H017 changed to the default.

## 4. Why H013 and H016's gates missed these defects

- The expired-lease gate (`worker_fleet/gate.rs:189`) does not start a fleet or a
  handler. It claims with a 5 ms lease, re-claims 6 ms later as another worker, and
  asserts a `HashSet` cannot insert the same id twice. It never tests a live handler
  outliving its lease, so no renewal was needed and the reschedule/complete race was
  never exercised.
- The fleet tests that do run `WorkerFleet` use short handlers that finish well within
  the fixed 60-second lease. There is no configurable timing seam and no test advances
  or shrinks the work lease.
- The readiness gate always adds a queued overdue backlog beside the leased row
  (`worker_fleet/gate.rs:478-479`), so `oldest_due_at_ms` is present from that row; a
  kind with only an expired leased item is not tested.
- No test makes a handler panic; the `join_next` result is only checked for `Ok`.

## 5. Invariants and non-goals

- **One live claim per work item.** A handler's claim is renewed while it runs; once a
  lease expires and is reclaimed, the old claim cannot complete, reschedule, fail or
  re-arm the row.
- **Account serialisation stays.** `acquire_account_lease` and the account lease's
  60-second duration are unchanged; two workers still cannot run one account at once.
- **The backup interval and retry policy do not move.** `WorkDisposition::Fail` still
  re-arms at `retry_at_ms`, resets attempts on a successful re-arm and keeps the reason;
  H017's one-interval behaviour stands.
- **Readiness rule gains expired leases, not lost leases.** An unexpired lease still
  means draining; an expired leased item now counts as due work for the stall window,
  and the five-minute `STALLED_QUEUE_MS` and stale-backup count do not move.
- **Non-goals:** changing the schema, adding a new lease table, changing queue claim
  order, changing `WORK_LEASE_MS`/`ACCOUNT_LEASE_MS` defaults, automatic retry of
  panicked handlers beyond releasing the account slot, and changing the admin retry
  route.

## 6. Expected changes

### 6.1 Renew the work-item lease

Add `renew_work_item_lease(id, owner, attempts, now_ms, lease_ms) -> Result<bool,
ControlError>` to both backends and `ControlStore`: update `lease_until_ms = now +
lease_ms` and `updated_at_ms = now` where `id`, `state='leased'`, `lease_owner` and
`attempts` match and the current `lease_until_ms` has not already expired. Return
whether one row changed. In `process_item`'s select loop, renew the work-item lease and
the account lease on the renewal cadence; if either returns false or errors, stop the
handler (drop its future) and log a lost lease without writing a disposition. The
renewal cadence is shorter than the lease (the existing 15-second
`ACCOUNT_LEASE_RENEW_INTERVAL` works for the 60-second default; make it derived as
lease/4 if the test timing seam is introduced).

### 6.2 Fence every write on the claim generation

Add the claimed `attempts` (and owner) to `complete_work_item`, `reschedule_work_item`,
`fail_work_item` and a new conditional re-arm method (or extend `fail_work_item` with a
queued/retry variant). Each update is conditional on `id`, `lease_owner` and `attempts`,
so a stale handler cannot overwrite a newer claim. Replace the `WorkDisposition::Fail`
`enqueue_work_item` call with the conditional re-arm: set `state='queued'`,
`due_at_ms=retry_at_ms`, `attempts=0` (or record the reset only if it owns the claim),
keep `last_error`, clear the lease columns, and report whether the row changed; log a
warning when it did not. `enqueue_work_item` remains for projection, admin enqueue and
the redirect path, never for a running handler's disposition. Update both backends and
the contract tests; existing callers pass the claimed item's attempts.

### 6.3 Release the active account on every join result

Track each spawned task's account id independently of its return value: use the
`JoinSet` task id (for example `join_next_with_id`, or a map from the spawn handle's id
to the account id) and remove the account for both `Ok` and `Err` results, including
the drain path in `run_loop`. A panicked handler must not leave its account blocked.

### 6.4 Count expired leases in the stall rule

Change `queue_depth` (both backends) to take the current time, or add a sibling query,
so `oldest_due_at_ms` is the minimum `due_at_ms` over `state='queued'` rows and over
`state='leased'` rows whose `lease_until_ms <= now_ms`. Keep the existing `draining`
rule from unexpired leased items: a kind with an unexpired lease is not stalled; a kind
with an expired leased item and no unexpired lease is judged by that due age. Update
the readiness/admin callers and tests; `WorkerReadiness.oldest_due_age_ms` follows the
same value.

### 6.5 Configurable timings for a real long-handler gate

Make the fleet's lease and renewal durations configurable in construction (defaults
kept as today) so a gate can use a short lease and renewal interval and prove a
handler that outlives its lease is renewed rather than reclaimed.

## 7. Work packages

1. **Control queue renewal and fencing.** Owner: `crates/eggui-control/src/work_queue.rs`,
   `postgres/work_queue.rs`, `lib.rs`/dispatch. Add `renew_work_item_lease` and the
   conditional `attempts` checks on complete/fail/reschedule/re-arm. Tests in both
   backends: renewal extends only the matching live claim; an expired or wrong-owner
   renewal returns false; a stale `attempts` completion/reschedule/re-arm changes no
   row and a newer claim's fields survive; a valid claim completes once. Run the
   shared contract suite against SQLite and Postgres.
2. **Fleet renewal, disposition and panic handling.** Owner:
   `crates/eggui-server/src/worker_fleet.rs` and its gate. Renew both leases in the
   handler loop; use the conditional re-arm for `Fail`; track task ids for
   `active_accounts`. New gates: a handler sleeps well past a short test work lease
   while the fleet runs, and a second worker's claim finds nothing to reclaim and the
   handler runs exactly once; a handler that panics releases its account so the next
   item for that account runs on the same fleet; a stale handler's disposition after a
   simulated reclaim leaves the newer claim intact.
3. **Readiness expired-lease truth.** Owner: `worker_fleet.rs` readiness and both
   `queue_depth` implementations. Tests: a lone `leased` item whose `lease_until_ms` is
   in the past and whose `due_at_ms` is older than five minutes makes `stalled` true;
   a lone unexpired leased item does not; an unexpired lease plus an overdue queued
   backlog stays not stalled; an expired lease plus backlog is stalled (the existing
   test updated to assert the expired-lease reason, not just the backlog).
4. **Negative proof on `1255777`.** Run the new long-handler renewal gate, the stale
   disposition gate, the panic gate and the lone-expired-lease readiness gate before
   the fix; record each failure (duplicate handler/claim, overwritten row, stuck
   account, `stalled == false`).
5. **Records and registry.** Correct H013 closure acceptance item 2 to state that its
   gate simulated expiry at the claim API and that H019 adds the real fleet proof;
   correct H016's claim that a dead worker turns readiness red without a queued
   backlog, and its stale "clamped to the nearest bound" wording in acceptance item 1
   to the H017 default; update the H013/H016 records' recommendations to
   `corrective pass required` until H019 closes, then back to `closed` with the H019
   pointer; update the registry and roadmap.

## 8. Crash, cancel and concurrency semantics

- **A live handler is not reclaimed.** Its work-item lease is renewed before expiry;
  if renewal fails or the row is gone, the handler is cancelled and writes no
  disposition.
- **A killed worker is unchanged.** Its work-item lease expires in 60 seconds and
  another worker claims it; the account lease expiry follows the same 60-second rule.
- **A stale claim cannot overwrite a new one.** Every disposition update is conditional
  on the claim's owner and `attempts`; a failed condition leaves the newer row intact
  and logs the loss.
- **A panic releases the account slot.** The task join error removes the account from
  the worker's active set; the queue row still expires by lease if it was not
  completed.
- **A queued item and an expired leased item both count as due** for the stall window;
  an unexpired lease still suppresses the stall for its kind.
- **Drain still waits for current handlers** up to `DRAIN_TIMEOUT` and aborts the rest;
  the work-item lease expiry after an abort is the existing crash path.

## 9. Migration and compatibility

No schema or migration change. `attempts` already exists in `work_items`; the fencing
check uses it. The receipt and cutover coverage for `work_items` and `account_lease`
belongs to H018. The queue's SQL changes are contract-compatible with existing queued
rows; a row claimed by an old binary has `attempts` set as today, so an upgraded worker
can fence against it. `queue_depth`'s signature change is internal to the server and
admin views; no DTO field is removed and `oldest_due_at_ms` keeps its meaning while
including expired leases.

## 10. Tests and verification commands

Focused tests are WP1–WP3's. Broad gates, from `/Users/davidbowman/projects/eggui`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-control --lib
EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1
cargo test -p eggui-server --bin eggui -- --test-threads=4 worker_fleet
cargo test -p eggui-server --bin eggui -- --test-threads=4 scheduled_backup
cargo test -p eggui-server --bin eggui -- --test-threads=4
```

The Postgres row is required because the queue SQL changes in both backends. No MinIO
suite is needed: no blob path changes. The H016 drill is not re-run: the bundle writer,
interval and freshness record do not move.

## 11. Acceptance

1. A handler that runs longer than its work-item lease keeps its lease by renewal; a
   second worker finds nothing to reclaim, the handler runs exactly once, and the item
   is completed by its original claim. The new gate fails on `1255777` (negative
   proof recorded).
2. A stale claim cannot complete, reschedule, fail or re-arm a row that has been
   reclaimed or re-claimed; the newer claim's owner, attempts, state and due time
   survive; the new gate fails on `1255777`.
3. A panicking handler releases its account from the fleet's active set; a later item
   for that account runs on the same worker; the new gate fails on `1255777`.
4. Readiness reports `stalled` for a kind whose only item is an expired leased item
   older than the stall window, does not report stalled for an unexpired lease, and
   still suppresses a stall for a kind with an unexpired lease and an overdue queued
   backlog; the lone-expired-lease gate fails on `1255777`.
5. The account lease, backup interval, retry disposition, `WorkDisposition` semantics
   and admin endpoints are unchanged; no schema or migration is added; the H013/H016
   records are corrected and point at H019; the registry and roadmap list H019; the
   gates in §10 pass.

## 12. Stop conditions

Stop and re-scope if: fencing requires a new schema column or a new table; the queue
contract cannot change `complete_work_item`/`reschedule_work_item` signatures without a
breaking caller outside the workspace; renewing the work lease would change the
crash-recovery bound for a killed worker; the readiness query change cannot be expressed
in both backends without changing the admin DTO; or a handler cannot be cancelled
safely when its lease is lost (a non-cancellable export would need its own lease design
before this plan proceeds).

## 13. Closure evidence and handoff

Closure evidence: `plans/closure/hosting/019-status.md`, with a requirements-to-evidence
matrix covering the four defects, exact commands and results on SQLite and Postgres,
the negative proofs on `1255777`, the migration impact (none), known risks (cancelling
a handler whose lease is lost; short test timings) and a
`closed | conditionally closed | blocked | corrective pass required` recommendation.

Handoff: H019 makes work-item claims fenced and renewable and makes readiness tell the
truth about an expired sole lease. H018 fixes control cutover table coverage, H020
fixes attachment object lifecycle and restore verification, and H021 fixes session
cache outage behaviour, rate double-charging and H012 record truth; none of those is
started here.
