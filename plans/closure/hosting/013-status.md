# H013 — implementation status: the background worker fleet is closed

Status: **closed**, 2026-12-12, at control schema 8 (reconciled 2026-12-14 by
[H019](019-status.md)). Five of the six acceptance
items are proved by a gate that runs real workers against a real control
database; the sixth is the single-host behaviour, which the gate's
`--no-workers` case covers.

**H019 corrective follow-up.** The 2026-12-14 audit found that acceptance item 2
was proved by a gate that simulated lease expiry at the claim API and modeled the
run with an in-memory set, never by a handler outliving its lease. [H019](019-status.md)
renews the work-item lease, fences every disposition on the claimed `attempts`,
releases an account on a panicking handler and counts expired leases in the
readiness stall rule; the new gates and their negative proofs are in the H019
record. The original gate remains as the claim-API expiry check.

The gate is `crates/eggui-server/src/worker_fleet/gate.rs`. It uses the
shipped control store, the shipped claim statement and the shipped fleet, so
what it proves is the queue's behaviour and not a model of it.

## What landed

**1. Control schema 8** (`crates/eggui-control/migrations/0008_workers.sql`
and its Postgres twin). Two tables: `work_items` and `account_lease`. An
index on `(node_id, state, due_at_ms)` is the claim path. The plane moves
from schema 7 to schema 8 and both backends migrate in place.

**2. The queue store** (`crates/eggui-control/src/work_queue.rs` for SQLite,
`crates/eggui-control/src/postgres/work_queue.rs` for Postgres). Twelve
dispatch methods on `ControlStore`: `enqueue_work_item`,
`claim_work_items`, `complete_work_item`, `fail_work_item`,
`reschedule_work_item`, `cancel_work_item`, `list_work_items`,
`queue_depth`, `acquire_account_lease`, `release_account_lease`,
`account_lease` and `list_account_leases`.

**3. The claim is one statement and it is safe under concurrency.** SQLite
claims in an immediate transaction. Postgres claims in a CTE that ends in
`FOR UPDATE SKIP LOCKED`, so two workers never claim the same row and a
waiting worker skips the rows another worker holds instead of blocking on
them. A claim takes a lease owner and a lease expiry; a crashed worker
leaves an expired lease, and the item becomes claimable again rather than
being lost.

**4. The fleet** (`crates/eggui-server/src/worker_fleet.rs`). A fleet is
built for one node, one set of kinds and one concurrency limit, and it
refuses to start when an enabled kind has no handler. The claim loop leases
the account before the account store is opened, releases both afterwards, and
redirects an item whose account lives on another node instead of running it
locally. The lease is sixty seconds and the drain gives the current item ten
seconds before the leases are released.

**5. The five kinds have per-account entry points.** The task handler calls
the shipped `reconcile_running`, `watchdog` and `start_due`; the bot
handler calls the shipped `wakes::reconcile` and `wakes::start_due`. The
memory, Library and coding kinds had no callable per-account entry point, so
one was extracted from each of their loops: `memory_worker::run_account_work`,
`library::run_account_maintenance` and
`coding::maintenance::run_account_maintenance`.

**6. The worker role** (`eggui worker --node-id ID --kinds tasks,bots,memory,library,coding`).
It claims work for the accounts placed on its node and serves no request. It
takes its own shared lock on the data directory, so two workers may run on
one node and a content node may run beside them, and it never registers the
node: the content node owns the node row.

**7. The web node runs no background work** (`eggui serve --no-workers`).
The in-process memory, task, Library and coding loops do not spawn, and the
startup passes that belong to a kind move with it. A single-host install
keeps today's behaviour: without the flag, or without a worker, the loops run
exactly as before.

**8. The producer.** A worker projects the due index into work items at
startup, so a worker that starts on an installation whose work is already
due claims it. A manual run is enqueued for the node that owns the account
while a worker's announcement is fresh, so a manual run happens where the
account lives.

**9. Readiness and the admin surface.** `readyz` reports the queue depth
by kind, the age of the oldest due item, the number of leased items and the
heartbeat of the worker that serves the node, and a queue more than five
minutes overdue makes the node not ready. Four admin routes list the queue,
report its depth, retry a failed item and cancel a queued one.

## The gate transcript

| Gate | What it did | What it observed |
| --- | --- | --- |
| `worker_fleet_two_workers_process_one_hundred_items_once` | Two real fleets claimed 100 due items from one control database | Every item ran exactly once: the run count equals the item count and no account-side effect was repeated |
| `worker_fleet_expired_lease_retries_without_duplicate_run_effect` | A worker's lease was expired without the work being finished | The item was claimed again and the account-side effect happened once, not twice |
| `worker_fleet_refuses_work_placed_on_another_node` | A worker claimed an item whose account was placed on another node | The item was refused and redirected to its owning node; no account store was opened |
| `worker_fleet_drain_finishes_current_item_and_stops_claiming` | The fleet was drained while an item was in flight | The current item finished, the fleet stopped claiming and the lease was released |
| `worker_fleet_no_workers_serves_and_projects_without_running_work` | The web mode was started and the due index projected | The web process served and projected, and ran no work |
| `readiness_reports_the_queue_and_fails_when_it_stalls` | The queue was read at readiness, then a long-overdue item was queued | The depth was reported, and the node answered 503 once the oldest due item was more than five minutes overdue |

## The acceptance items

| # | Acceptance item | State |
| --- | --- | --- |
| 1 | Two workers process 100 due items exactly once each; the run count equals the item count | **proved**: the gate ran two fleets over 100 due items and every item ran once |
| 2 | A killed worker's item is retried after lease expiry and no run is duplicated | **proved for the claim API, qualified and extended by [H019](019-status.md)**: the original gate called `claim_work_items` directly at `+6 ms` and modeled the run with an in-memory set, never a handler outliving its lease. H019 adds a real fleet gate with a short lease and a second worker: the handler's lease is renewed, nothing is reclaimed, and the item runs and completes once. The original claim-API expiry check remains |
| 3 | A worker refuses work for an account placed on another node | **proved**: the gate saw the refusal and the redirect, and no account store opened |
| 4 | A web node with `--no-workers` serves requests and runs no scheduled task | **proved**: the gate's web mode served and projected and ran nothing |
| 5 | Queue depth and oldest due age are visible in `readyz`; a stalled queue returns 503 | **proved**: the readiness test saw the depth and the 503 |
| 6 | Single-host behaviour is unchanged when the fleet is not enabled | **proved**: without the flag the in-process loops spawn as before, and without a worker's fresh announcement a manual run still runs on the node that received it |

## H019 corrective reconciliation

The H016 drill's 68.7-second scheduled backup outlived the fixed 60-second
work-item lease. Only the account lease was renewed, so another poll could reclaim
the item; the old handler's completion was rejected and the item ran again.
[H019](019-status.md) adds `renew_work_item_lease` in both backends, renews both
leases in the fleet's handler loop (cancelling a handler whose lease is lost),
and fences `complete_work_item`, `fail_work_item`, `reschedule_work_item` and a new
conditional `rearm_work_item` on the claimed `attempts`. `WorkDisposition::Fail`
no longer uses the unconditional enqueue. A panicking handler now releases its
active account, and `queue_depth` counts expired leased rows so a lone expired
lease turns readiness red.

## Divergences from the plan

1. **The worker is a separate process that shares the node's data
   directory.** It opens the account stores of the node it serves, so it
   cannot take the content node's exclusive server lock. It takes its own
   lock file and locks it shared, because two workers on one node are
   allowed and the account lease is what serialises them.
2. **The worker never registers the node.** The content node owns the node
   row, and a second registration would bump the generation and invalidate
   the placements that are already there. The worker refuses to start when
   the node is not registered.
3. **The worker's liveness lives in a control-plane setting, not in the node
   row.** The node row belongs to the content node. The worker writes
   `worker_heartbeat/<node>` every five seconds and announces itself under
   `worker_fleet/enabled`.
4. **A manual run is enqueued only while the worker's announcement is
   fresh.** A worker that stopped answering must not strand a manual run, so
   a stale announcement falls back to the node's own execution.
5. **The readiness queue is the installation's queue.** The control plane is
   shared by every node, so the depth a node reports is the whole
   installation's depth, not only the items placed on it.
6. **The five kinds needed three new entry points.** The plan assumed the
   existing loops could be called per account; the memory, Library and
   coding loops could not, so their per-account bodies were extracted into
   one function each and the loops now call the same function.
7. **The worker does not run the task's bot half.** The task kind runs the
   scheduled tasks, the bot kind runs the bot wakes, and the two are separate
   kinds in the queue, so an account may have both items due at once.
