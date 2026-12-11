# H009 — Due-work scheduling and account schema inventory

Status: **ready** (2026-12-11). Planning only; no code or schema change is implemented.
Baseline `a8d7a8d`.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md)
(claim semantics) is unchanged. This plan moves the schedule index to the control
plane; it does not change task, bot or run semantics.
Research: [2026-12-11 multi-tenant capacity](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md).

Primary class: process scheduling and upgrade operations.

## 1. Objective

Make the cost of a worker tick proportional to the work that is due, not to the number
of accounts on the host. Add a control-plane schedule index that every worker loop
queries, with leases that are safe for one process today and for several nodes in
H011/H013, and make each account's content-schema version visible so a deploy can see
which tenants are still on an old schema.

## 2. Readiness and dependencies

- **Hard:** none.
- **Soft:** H006 measures the tick before and after; H011 and H013 consume the lease
  and the schedule table; H012 moves the table to Postgres without changing its shape.
- **Interface:** `AccountRegistry::service_accounts`, `AppState::account_states`,
  every worker loop, `readyz` and `doctor`.

## 3. Inspected current-state evidence

- `AppState::account_states` resolves a runtime for every serviceable account
  (`main.rs:843-862`): `registry.service_accounts()` then `registry.runtime(id)`
  for each, which opens the store, parses `providers.toml` and loads MCP.
- Five loops call it: `scheduled_tasks.rs:64`, `library.rs:396` and `:440`,
  `memory_worker.rs:53` and `:111`, `coding/maintenance.rs:25` and `:63`.
- The registry evicts beyond 32 open runtimes (`accounts/registry.rs:20`), so above 32
  accounts a tick re-opens what the previous iteration evicted.
- `Store::open` runs the content migrations on every open
  (`lib.rs:2748-2774`), then `recover_incomplete_runs` and the bot-check recovery;
  a tick therefore pays a migration check and a recovery scan per account.
- `readyz` reports control schema, account count and migration state only
  (`main.rs:6910-6938`); it does not report content-schema lag across accounts.
- `doctor` warns when on-disk account roots exceed the open bound
  (`local_ops.rs:401-413`) but cannot say which accounts are behind.

## 4. Invariants and non-goals

- **No lost occurrence.** A restart may lose an occurrence, as ADR-0015 allows, but a
  schedule row must never be skipped while it is due and unleased.
- **No duplicate claim.** A due row is claimed under a lease; a second claim waits for
  expiry. The existing transactional task claim remains the authority for the run row.
- **One owner per account.** In one process this is trivial; the lease is written so
  H011 and H013 can rely on it.
- **Disabled accounts are skipped** without starving the others.
- **Timezone and recurrence semantics unchanged.** The schedule index stores an
  absolute due instant computed by the existing code.
- **Non-goals:** a general job queue (H013), distributed consensus, changing task
  recurrence, changing bot budgets, and moving content data into the control plane.

## 5. Expected changes

**Control schema 5** (`crates/eggui-control/migrations/0005_control.sql`):

`text
account_schedule(account_id TEXT NOT NULL, kind TEXT NOT NULL,
  next_at_ms INTEGER NOT NULL, lease_owner TEXT, lease_until_ms INTEGER,
  updated_at_ms INTEGER NOT NULL, PRIMARY KEY(account_id, kind))
accounts.content_schema_version INTEGER
accounts.content_checked_at_ms INTEGER
`

Kinds: `tasks`, `bots`, `maintenance`, `library`, `memory`, `coding`.

**Producers.** Task and bot mutation routes upsert the account's `next_at_ms` when a
schedule is created, changed, paused, resumed or run now. Account creation seeds a
row per kind with `next_at_ms = now`. A tick advances a kind's row when it runs,
to the next computed occurrence or a fixed cadence.

**Consumer.** One control query per loop:
`SELECT account_id, kind FROM account_schedule WHERE next_at_ms <= ?now
AND (lease_until_ms IS NULL OR lease_until_ms < ?now) ORDER BY next_at_ms LIMIT ?batch`.
The loop leases (`lease_owner = process id`, `lease_until_ms = now + 60 s`), opens
only those accounts through the existing registry, runs the existing per-account
function, advances the row and releases. The first start after the migration performs
one seeding pass that opens each account once; it is logged, resumable and bounded.

**Schema inventory.** `Store::open` writes `content_schema_version` and
`content_checked_at_ms` to the account row. `readyz` adds
`content_schema: {current, lagging, unknown}`; `doctor` lists lagging accounts;
`eggui migrate --accounts all` walks every account, opens it and reports the
before/after version.

**Instrumentation.** `eggui_scheduler_accounts_visited_total`,
`eggui_scheduler_due_total` and `eggui_scheduler_tick_duration_ms` (H006 names).

**Docs.** `docs/local-operations.md` documents the migrate command, the `readyz`
content-schema fields and the `doctor` laggard list;
`architecture/conversation-storage.md` records the control-schema schedule index.

## 6. Work packages

1. **Control schema 5.** Migration, version constant, upgrade test and refusal of a
   newer control database.
2. **Schedule store API.** Upsert, due query, lease, release, advance; unit tests for
   each transition and for a lease that expires.
3. **Producers.** Task and bot mutations, account creation, and the seeding pass.
4. **Worker loops.** Replace `account_states()` enumeration with the due query in all
   five loops; keep the per-account function bodies unchanged.
5. **Schema inventory.** Account column updates, `readyz` payload, `doctor` list,
   the `migrate --accounts` command.
6. **Measurement.** A 200-account fixture: tick duration with no due work and with one
   due account; open count per tick; before/after against H006.

## 7. Crash, cancel and concurrency semantics

A lease expires after 60 seconds; a crashed loop leaves rows claimable again, and the
existing transactional claim still prevents a duplicate run. Advancing the row is the
last step of a successful tick, so a crash after a run but before the advance repeats
the tick, which the task claim absorbs. A disable mid-tick is observed on the next
control read and the account is skipped. Lease ownership is recorded even in a
single-process build so the two-process test can assert it.

## 8. Migration and compatibility

Control schema 5 is additive; an older binary refuses it. The seeding pass is
idempotent. Content schema is unchanged, so no account database is rewritten by this
plan. Task and bot exports are unchanged. Until H012, the control database stays
single-host SQLite; the table shape is chosen so the Postgres port is a type and
statement change, not a redesign.

## 9. Tests and verification

Focused: migration; upsert/lease/advance/expiry; a 200-account fixture where a tick
with one due account opens one runtime; no duplicate run when two ticks overlap; a
disabled account skipped; seeding resumability; `readyz` counts; `doctor` laggard
list; the sweeper. Broad: the scheduled-task, bots and library suites.

`@sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-control -- --test-threads=4
cargo test -p eggui-server --bin eggui -- --test-threads=4 scheduled
cargo test -p eggui-server --bin eggui -- --test-threads=4 account
`@

## 10. Acceptance

1. With 200 accounts and one due task, a tick opens at most two runtimes and its
   duration is within 20% of a tick with one account.
2. No tick loses a due occurrence or claims a row twice; an expired lease is
   reclaimable in a test.
3. Every existing scheduled-task and bot test passes unchanged.
4. `readyz` reports content-schema lag counts; `doctor` names lagging accounts;
   the sweeper brings a deliberately old account to the current version.
5. The seeding pass is resumable and logs its progress without naming conversation
   content.

## 11. Stop conditions

Stop and re-scope if: a due occurrence is lost or duplicated; the seeding pass cannot
complete on a large fixture within its bound; a task or bot semantic changes; the
control schema change requires a content migration; or the lease needs a real
distributed lock before H011.

## 12. Closure evidence and handoff

The closure record names the control schema version, the tick and open counts for the
200-account fixture, the lease tests, the `readyz`/@doctor` output, the sweeper
evidence and the full gate output. H012 needs the placement lease; H011 ports the
table; H013 turns the due query into a worker queue.
