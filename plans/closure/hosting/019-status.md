# H019 — implementation status: work-item leases renew, stale writers are fenced, and readiness sees a dead worker

Status: **closed** (2026-12-14). Corrective to [H013](013-status.md) and
[H016](016-status.md), drafted from the 2026-12-14 audit of `1255777`. No schema or
migration changed. The implementation is in the working tree on top of `1255777`
(uncommitted at the time of this record; no commit was made).

Related: [H019 plan](../../implementation/hosting/019-h013-h016-corrective-work-lease-renewal-and-readiness.md),
[H013 closure record](013-status.md), [016 closure record](016-status.md),
[hosting roadmap](../../subsystems/hosting-roadmap.md).

## What landed

- **`crates/eggui-control/src/work_queue.rs`** and
  **`crates/eggui-control/src/postgres/work_queue.rs`**
  - Added `renew_work_item_lease(id, owner, attempts, now_ms, lease_ms) -> Result<bool, ControlError>`,
    requiring `state='leased'`, matching owner and `attempts`, and an unexpired
    lease (`lease_until_ms > now_ms`).
  - Fenced `complete_work_item`, `fail_work_item` and `reschedule_work_item` on
    `id`, `state='leased'`, `lease_owner` and the claimed `attempts`.
  - Added conditional `rearm_work_item(id, owner, attempts, due_at_ms, error, now_ms)`:
    queued/retry due, `attempts=0`, keeps `last_error`, clears lease columns,
    returns whether a row changed.
  - `queue_depth(now_ms)` now takes the clock and computes `oldest_due_at_ms` over
    queued rows and leased rows whose `lease_until_ms <= now_ms`.
- **`crates/eggui-control/src/backend.rs`** dispatches the new and changed methods.
- **`crates/eggui-control/src/contract.rs`** runs the shared checks on SQLite and
  Postgres: `a_work_item_lease_renews_only_for_the_live_claim`,
  `work_item_dispositions_are_fenced_by_the_claim_generation`,
  `queue_depth_counts_expired_leases_as_due_work`.
- **`crates/eggui-server/src/worker_fleet.rs`**
  - Added `FleetTimings` and `WorkerFleet::new_with_timings`; `WorkerFleet::new`
    keeps the production defaults (60 s work lease, 60 s account lease, 1 s poll,
    15 s renewal, 10 s drain).
  - Renews both the work-item lease and the account lease each renewal interval.
    If renewal returns false or errors, the fleet logs a lost lease, drops the
    handler future, releases the account lease and writes no disposition.
  - Tracks spawned task ids to account ids and removes the active account on
    `Ok`, `Err`/panic, drain and abort paths.
  - Passes the claimed `attempts` to every disposition; `WorkDisposition::Fail`
    now uses the conditional re-arm instead of `enqueue_work_item`. `enqueue_work_item`
    remains for projection, admin enqueue and redirect paths.
  - `readiness` passes `now_ms` to `queue_depth`; the admin depth helper uses the
    current clock without changing its DTO or signature.
- **Tests added** in `worker_fleet/gate.rs`: real short-lease long-handler renewal
  (`worker_fleet_long_handler_keeps_its_lease_by_renewal`), panic release
  (`worker_fleet_panicking_handler_releases_account_for_next_item`), stale Complete
  and stale Fail fencing
  (`worker_fleet_stale_handler_disposition_after_reclaim_leaves_newer_claim_intact`,
  `worker_fleet_stale_fail_disposition_does_not_overwrite_newer_claim`), and
  readiness cases `worker_fleet_readiness_reports_lone_expired_lease_as_stalled`,
  `worker_fleet_readiness_does_not_stall_a_lone_unexpired_lease`,
  `worker_fleet_readiness_is_not_stalled_by_a_drained_backlog` (updated to assert
  the expired lease's due time) and `worker_fleet_default_timings_keep_production_values`.

## Requirements-to-evidence matrix

| Acceptance item | Evidence |
| --- | --- |
| 1. A handler outliving its work-item lease keeps it by renewal; a second worker finds nothing to reclaim; the handler runs once and completes under its original claim. | `worker_fleet_long_handler_keeps_its_lease_by_renewal` runs a real fleet with short timings and a second worker; asserts no reclaim, attempts remain 1, and one completion. Negative proof on `1255777` had the second worker reclaim and run the item while the first handler was live. |
| 2. A stale claim cannot complete, reschedule, fail or re-arm a reclaimed or re-claimed row; newer claim fields survive. | Shared contract checks `work_item_dispositions_are_fenced_by_the_claim_generation` and `a_work_item_lease_renews_only_for_the_live_claim` run on SQLite and Postgres; fleet gates `worker_fleet_stale_handler_disposition_after_reclaim_leaves_newer_claim_intact` and `worker_fleet_stale_fail_disposition_does_not_overwrite_newer_claim`. Baseline stale Complete overwrote the newer claim (`left: Done, right: Leased`). |
| 3. A panicking handler releases its account; a later item for that account runs on the same worker. | `worker_fleet_panicking_handler_releases_account_for_next_item`; baseline timed out with the account blocked. |
| 4. Readiness reports `stalled` for a lone expired leased item older than the stall window, not for an unexpired lease, still suppresses a stall when an unexpired lease has an overdue backlog, and counts an expired lease plus backlog as stalled for the expired-lease reason. | `worker_fleet_readiness_reports_lone_expired_lease_as_stalled`, `worker_fleet_readiness_does_not_stall_a_lone_unexpired_lease` and `worker_fleet_readiness_is_not_stalled_by_a_drained_backlog`; contract check `queue_depth_counts_expired_leases_as_due_work`. Baseline failed the lone-expired-lease test and reported the backlog due time instead of the older expired-lease due time. |
| 5. Account lease, backup interval, retry disposition, `WorkDisposition`, admin endpoints unchanged; no schema or migration; H013/H016 records corrected; registry and roadmap list H019; gates pass. | No migration or DTO change. H013 item 2 and H016 readiness/interval wording are corrected with this record; registry and roadmap updated. Gates below. |

## Exact commands and results

Run from `/Users/davidbowman/projects/eggui` (integrated tree unless noted):

| Command | Result |
| --- | --- |
| `cargo test -p eggui-control --lib` | **60 passed, 0 failed** |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | **60 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 worker_fleet` | **13 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 scheduled_backup` | **10 passed, 0 failed** |
| `cargo clippy -p eggui-control --all-targets -- -D warnings` | clean |
| `rustfmt --edition 2024 --check` on the six owned files | clean |
| `cargo fmt --all -- --check` (final integrated tree) | clean (exit 0) |
| `cargo clippy --workspace --all-targets -- -D warnings` (final integrated tree) | clean (exit 0) |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` (final integrated tree) | **1485 passed, 0 failed, 10 ignored** (367.16 s) |

The worker also validated the fleet and scheduled-backup filters in an isolated copy
before the other workers' server edits compiled (13 and 10 passed); the integrated
runs above reproduce those results in the shared tree.

## Negative proof on baseline `1255777`

Command: `cargo test -p eggui-server --bin eggui -- --test-threads=4 worker_fleet`
on an isolated baseline copy with the new gates. Result: exit 101, **6 passed; 5
failed**, 62.55 s.

- `worker_fleet_long_handler_keeps_its_lease_by_renewal`: `a second worker
  reclaimed and ran the item while its handler was still live` (`left: 1, right: 0`).
- `worker_fleet_stale_handler_disposition_after_reclaim_leaves_newer_claim_intact`:
  `a stale disposition overwrote the newer claim` (`left: Done, right: Leased`).
- `worker_fleet_panicking_handler_releases_account_for_next_item`: handler
  panicked, then timed out with `a panicking handler leaked its account and blocked
  the next item`.
- `worker_fleet_readiness_reports_lone_expired_lease_as_stalled`: `a lone expired
  leased item older than the stall window must make readiness stalled`.
- `worker_fleet_readiness_is_not_stalled_by_a_drained_backlog`: `the expired
  lease's due time is counted as due work` (baseline reported the backlog due time
  instead of the older expired-lease due time).

The contract checks for renewal and fencing were also new on baseline; the control
suite's new checks fail on `1255777` because the renewal and re-arm methods and the
`attempts` fencing did not exist.

## Migration impact

None. No schema, migration, lease duration, backup interval or work-kind change. The
fencing check reuses the existing `work_items.attempts` value. Existing queued and
leased rows remain compatible; an upgraded worker can fence against a claim made by
an old binary because `attempts` is already incremented on every claim.

## Known risks

- **Cancelling a lost-lease handler.** Lost-lease handling drops the handler future;
  a non-cancellable blocking handler can continue running after cancellation, but its
  fenced disposition can no longer overwrite the newer claim.
- **Short test timings.** Tests use sub-second leases and poll intervals to prove
  renewal and reclaim without waiting 60 seconds; production defaults are asserted
  separately by `worker_fleet_default_timings_keep_production_values`.
- **Expired leased rows and reclaim.** An expired leased row is counted as due for
  readiness but is only reclaimed when a worker of its kind polls; this matches the
  existing claim path and the plan's rule.

## Recommendation

**closed.** Every acceptance item is proved by a gate that fails on `1255777` (or by
the shared contract checks), the production defaults and admin DTOs are unchanged, and
no schema change is introduced.
