# H013 — Background worker fleet

Status: **blocked on H011, H012 and H009 closure** (2026-12-11). Planning only; no code,
schema or deployment change is implemented. Baseline `a8d7a8d`.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: none beyond H011's control-plane ADR and H012's topology ADR. ADR-0015's
claim semantics remain the authority for task runs.
Research: [2026-12-11 multi-tenant capacity](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md).

Primary class: process topology and concurrency.

## 1. Objective

Take background work out of the HTTP process. Move scheduled tasks, bot wakes, memory
extraction, library capture and coding maintenance onto a durable work queue that
workers claim with leases, partitioned by the account's placement node, so web nodes
scale for requests and workers scale for work without either running the other's
scheduler.

## 2. Readiness and dependencies

- **Hard:** H009 (schedule index and leases), H011 (shared control plane), H012
  (placement), all closed.
- **Soft:** H006 metrics for queue depth and claim latency.
- **Interface:** the five existing loops and their per-account functions; the task and
  bot claim paths.

## 3. Inspected current-state evidence

- Five in-process loops today: `scheduled_tasks::spawn` (`scheduled_tasks.rs:46-80`),
  `library::spawn` (`library.rs:396/440`), `memory_worker`
  (`memory_worker.rs:53/111`), `coding::spawn_maintenance`
  (`coding/maintenance.rs:25/63`), plus bot wake reconciliation inside the scheduler
  tick.
- The scheduler ticks every 15 seconds with a two-run cap and an eight-run global limit
  (`scheduled_tasks.rs:33-36`); claims are transactional in each account's SQLite
  (`architecture/runtime-and-http.md:76`).
- `AppState::account_states` opens every serviceable account per tick
  (`main.rs:843-862`) until H009 replaces it with the due query.
- The data-directory lock allows one process per directory, so a worker that opens an
  account's store must be the node that owns the account.
- `readyz` has no queue or worker state (`main.rs:6910-6938`).

## 4. Invariants and non-goals

- **One scheduler per account.** A work item is claimed under a lease; a second worker
  cannot run it concurrently.
- **Account affinity.** A worker may only claim work for an account placed on its node.
- **At-least-once with idempotent claims.** A crash repeats a claim; the existing
  transactional run claim absorbs the repeat, so an occurrence never becomes two runs.
- **Graceful drain.** SIGTERM stops claiming, lets the current item finish within ten
  seconds and releases the lease.
- **The web process runs no background work when `--no-workers` is set.**
- **Non-goals:** Celery-style routing, a separate message broker, fairness across
  tenants beyond the existing per-account caps, and changing any task, bot or memory
  semantic.

## 5. Expected changes

**Control schema 8:**

`text
work_items(id TEXT PRIMARY KEY, kind TEXT NOT NULL, account_id TEXT NOT NULL,
  node_id TEXT NOT NULL, due_at_ms INTEGER NOT NULL, state TEXT NOT NULL,
  attempts INTEGER NOT NULL, lease_owner TEXT, lease_until_ms INTEGER,
  payload_json TEXT, last_error TEXT, updated_at_ms INTEGER NOT NULL)
account_lease(account_id TEXT PRIMARY KEY, owner TEXT NOT NULL,
  until_ms INTEGER NOT NULL)
`

An index on `(node_id, state, due_at_ms)` drives the claim.

**Producer.** H009's `account_schedule` rows are projected into `work_items` when
due — either by the scheduler projection or by a trigger-equivalent write in the same
transaction. Task and bot mutations may enqueue immediately for run-now.

**Claim.** One statement:
`UPDATE work_items SET lease_owner = $1, lease_until_ms = $2, state = 'leased'
WHERE id IN (SELECT id FROM work_items WHERE node_id = $3 AND state = 'queued'
AND due_at_ms <= $4 ORDER BY due_at_ms FOR UPDATE SKIP LOCKED LIMIT $5)
RETURNING ...`.
The worker then takes the account lease before opening the account store, runs the
existing per-account function, releases both, and writes the next `due_at_ms`.

**Roles.** `eggui worker --node-id n1 --kinds tasks,bots,memory,library,coding`;
`eggui serve --no-workers` for web nodes. A single-host install keeps today's
behaviour by default.

**Failure handling.** `attempts` increments per claim; exponential backoff up to one
hour; after five attempts the item becomes `failed` and appears in the admin surface
with a bounded error. A crashed lease expires in 60 seconds and is claimable again.

**Readiness.** `readyz` reports queue depth by kind, oldest due age, leased count and
worker heartbeat; a queue older than five minutes returns 503.

**Docs.** `docs/hosting-deployment.md` gains the worker role, its service unit, the
`--no-workers` flag and the drain procedure.

## 6. Work packages

1. **Schema 8 and claim store.** Work items, account lease, SKIP LOCKED claim, expiry,
   attempts and backoff; unit tests for each transition.
2. **Producer.** Project H009's schedule into work items; run-now path; reconciliation
   on startup.
3. **Worker binary/role.** Kind registry, per-kind handler mapping to the existing
   functions, bounded concurrency, drain, heartbeat.
4. **Web separation.** `--no-workers`, startup refusal if a loop still spawns, and a
   test that the web process enqueues but does not run.
5. **Admin and readiness.** Queue depth, failures, retry and cancel; `readyz` fields.
6. **Two-worker gate.** The test in §9.

## 7. Crash, cancel and concurrency semantics

A worker crash leaves a lease that expires in 60 seconds; the item is retried and the
underlying run claim prevents a duplicate. A killed account open leaves the SQLite WAL
for the next open. A drain finishes the current item and releases; an item interrupted
by a hard kill is retried. Two workers on one node are allowed; the account lease
serialises them. A worker never claims an account placed on another node.

## 8. Migration and compatibility

Control schema 8 is additive. The in-process loops remain compiled and are selected by
configuration until the worker path is proven, then default to the worker path for
multi-node installs. Single-host installs keep in-process work. Task, bot and memory
data are unchanged; no content migration.

## 9. Tests and verification

Focused: claim and expiry; backoff; failed item; account lease; node affinity; drain.
Integration: two workers on one node with 100 due items — every item runs once; kill -9
one worker mid-item — the item is retried and the run is not duplicated; a web process
with `--no-workers` runs no task.

`@sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-control -- --test-threads=4 work
cargo test -p eggui-server --bin eggui -- --test-threads=1 worker_fleet
`@

## 10. Acceptance

1. Two workers process 100 due items exactly once each; the run count equals the item
   count.
2. A killed worker's item is retried after lease expiry and no run is duplicated.
3. A worker refuses work for an account placed on another node.
4. A web node with `--no-workers` serves requests and runs no scheduled task.
5. Queue depth and oldest due age are visible in `readyz`; a stalled queue returns
   503.
6. Single-host behaviour is unchanged when the fleet is not enabled.

## 11. Stop conditions

Stop and re-scope if: any occurrence can run twice; a worker can open an account it does
not own; the queue needs a broker outside the control plane; or the web process cannot
be cleanly separated from the loops.

## 12. Closure evidence and handoff

The closure record names schema 8, the claim and expiry tests, the two-worker and kill
evidence, the drain transcript and the full gate output. It states the default for
single-host installs. H014 adds blob migration work items; H015 may add replication
work items under the same queue.
