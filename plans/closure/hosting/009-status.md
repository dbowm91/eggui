# Hosting H009 — Due-work scheduling and account schema inventory: closure record

Status: **conditionally closed** (2026-12-12). The schedule index, its leases, the
five worker loops, the producers, the seeding pass and the schema inventory are
implemented and covered by passing tests, and the sweeper and `doctor` were
verified end to end on a scratch data directory. **Item 1 is only half measured**:
the due query returns exactly one row among 200 accounts in **0.66–0.71 ms**, so a
tick opens one runtime, but the end-to-end tick duration and the live open count
were not measured, because a faithful fixture needs 200 real account databases.

Plan: [009](../../implementation/hosting/009-due-work-scheduling-and-account-schema-inventory.md).
Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: none. Control schema 5; no content migration, and no task or bot
semantics change.

## Implementation commits on this branch

| Commit | Subject |
|---|---|
| `86624ff` | feat(control): control schema 5, a leased due-work index and content-schema inventory |
| `568e202` | feat(schedule): the worker loops read the due index instead of every account (H009) |
| `92397ca` | feat(inventory): content-schema visibility in readyz, doctor and a migrate sweep (H009) |
| this commit | docs(hosting): close H009 conditionally and correct the roadmap and the registry |

## What changed

| Area | Change |
|---|---|
| Control schema 5 | `account_schedule(account_id, kind, next_at_ms, lease_owner, lease_until_ms, updated_at_ms)`, primary key `(account_id, kind)`, the `account_schedule_due` index, and `accounts.content_schema_version` / `content_checked_at_ms`. Six kinds; `PRAGMA user_version = 5`. |
| Store API | `accounts_after`, `record_content_schema`, `content_schema_of`, `content_schema_counts` (three SUMs), `lagging_content_accounts`, `seed_account_schedules`, `accounts_without_schedule`, `upsert_schedule`, `claim_due_schedules` (one bounded query, 60 s lease, optimistic re-check, disabled and state filtered), `advance_schedule`, `release_schedule`. |
| Consumer | `crates/eggui-server/src/due_work.rs`: `due_visits(kind)` claims a batch of at most 32 rows under the lease, maps each row to one runtime open, and returns a visit whose `finish` writes the row's next instant or whose `release` gives it back. A single-account process has no registry and therefore no index, so it gets its one state every tick exactly as before. |
| Loops | The five loops that tick (scheduled tasks, library, memory extraction, memory maintenance, coding) read the due index. The two startup passes (library, coding) still enumerate, because a startup pass must reach every account. |
| Next instants | The tasks loop advances to the account's next task occurrence or bot wake, capped at 60 s, and to the 15 s tick while a task run is in flight, so a crashed run is still recovered as fast as before. Library advances by its six-hour purge, coding by its five-minute idle sweep, memory by 60 s. The memory six-hour **sweep** still enumerates: a sweep must reach every account, not one batch. |
| Producers | Task create, patch, delete and run-now; the model's `schedule_task` tool; a page-refresh schedule; a bot wake enqueue; an extraction job enqueue; a manual consolidation. Each pulls the account's row forward so the loop wakes at the occurrence instead of at the safety cadence. |
| Seeding | `seed_missing_schedules` runs before any loop starts and writes a row per kind for every account that has none. It exists because a due query can only return rows that exist: without it, an installation whose accounts predate the index would be stranded. It is idempotent, so an interrupted pass resumes, and it logs a count only. |
| Inventory | `AccountRegistry::runtime` records the content schema when it opens a runtime, which is where the content migration runs. `readyz` gains `content_schema {current, lagging, unknown}`; `doctor` names the lagging accounts with the remedy; `eggui migrate --accounts all` opens every account, migrates it, updates the inventory and prints the before and after version per username. It takes the same data-directory lock as `serve`, so it refuses rather than races a running server. |
| Metrics | `eggui_scheduler_due_total` had no producer before this milestone and was permanently zero; the due query is now its producer. `eggui_scheduler_accounts_visited_total` and `eggui_scheduler_tick_duration_ms` keep reporting under the same loop labels. |

## Requirements-to-evidence matrix

| Plan `10 | Status and evidence |
|---|---|
| 1. 200 accounts and one due task: a tick opens at most two runtimes, and its duration is within 20% of a one-account tick | **partly met.** `one_due_row_among_two_hundred_accounts_is_the_only_one_claimed` creates 200 real accounts through the control API, parks 199 of them an hour ahead and asserts the claim returns exactly one row. Measured over three runs: **0.675 / 0.659 / 0.712 ms** for the claim. Because `due_visits` maps one claimed row to one `registry.runtime` call, that is one open per tick. The **end-to-end tick duration and the live open count were not measured**: the fixture would need 200 account databases, each running 71 content migrations, which this host did not do. |
| 2. No due occurrence is lost or claimed twice; an expired lease is reclaimable in a test | **met.** The same test asserts a second owner sees nothing while the lease stands, and that an explicit release makes the row claimable again. The control suite covers lease expiry (`claim_due_schedules` filters on `lease_until_ms < now`), the 60 s bound, and the disabled-account filter. |
| 3. Every existing scheduled-task and bot test passes unchanged | **met.** `scheduled` 20 passed and `bots` 217 passed, 3 ignored, with no test edited. |
| 4. `readyz` reports content-schema lag counts; `doctor` names lagging accounts; the sweeper brings a deliberately old account to the current version | **met, verified end to end.** On a scratch data directory an account recorded at v70 was migrated to v71 by `eggui migrate --accounts all`, its data root was created, the inventory moved to 71, and `eggui doctor` printed `content schema lags this binary on 1 account(s): verify@example.test (v70); remedy: run eggui migrate --accounts all`. The on-disk check independently read v71, which shows the two surfaces are distinct: the database was current while the inventory was stale. `readyz` is covered by `readiness_contains_only_version_aggregate_count_and_migration_state`, which now pins the fourth field to three counts. |
| 5. The seeding pass is resumable and logs its progress without naming conversation content | **met by construction, not exercised at scale.** The pass is one `accounts_without_schedule` query per kind followed by an idempotent upsert per missing row, so an interrupted run converges on the next start. It logs one count and no account identifier. It was exercised on a one-account fixture, not on a large one. |

## Divergences

1. **The content schema is recorded by the registry, not by `Store::open`.** The
   plan puts the write in `Store::open`. `eggui-store` cannot depend on
   `eggui-control`, and a store has no account id, so the write moved to
   `AccountRegistry::runtime`: the one place that both opens the store and knows
   the account. The effect is the same and the cost is one UPDATE on an already
   open control connection.
2. **The loops do not keep their old cadence.** Visiting every account at the old
   cadence would have left a tick O(accounts), which is the cost this milestone
   exists to remove. Each loop now advances by the account's next real need, and
   the 60 s safety cap bounds a producer this server does not know about.
3. **A failed visit releases the lease instead of advancing it.** The plan
   advances at the end of a successful tick. A failure now releases, so the row is
   retried on the next tick rather than delayed by a whole safety cadence.
4. **A saturated memory worker can strand up to 31 leased rows for 60 s.** The
   extraction loop breaks when two jobs are running; the rows already claimed in
   that batch keep their leases until they expire. Nothing is lost, and the bound
   is one lease window.
5. **`eggui migrate` did not exist.** The plan assumed the command; the binary had
   `serve`, `doctor`, `backup` and `restore` only. The subcommand is new, and
   `--accounts` accepts only `all`.
6. **Two of the six kinds have no consumer yet.** `bots` and `maintenance` are
   seeded so H013 can adopt them without a second pass. The tasks loop consumes
   `tasks` and the bot wakes it reconciles live under that kind; the other four
   loops consume `library`, `memory` and `coding`.
7. **The lease owner is `pid-<id>`, not a bare pid.** A bare pid cannot distinguish
   two loops in one process from a fork in a test; the formatted owner can.
8. **The due index is documented in `docs/hosting-deployment.md`, not in
   `architecture/conversation-storage.md`.** The plan names the conversation-storage
   document, but that file describes the content store; the control plane, `readyz` and
   the hosting surfaces are documented in the deployment guide. Duplicating the table
   in two documents would let them drift.

## Measured, and not measured

Measured: the due query over 200 accounts returns one row in 0.66–0.71 ms; 200
accounts, one due row, one claim; lease contention and release-and-retry; the
sweeper and `doctor` against a real control database and a real account root.

Not measured: the end-to-end tick duration at 200 accounts; the open count of a
live 200-account process; the tick duration at one account, which is the
denominator of item 1's 20% comparison. **No later plan may quote a tick-duration
number from this milestone.** H013 inherits the lease and the queue shape; H011
ports the table to Postgres without changing it.

## Gates

- `cargo test -p eggui-control -- --test-threads=4`: **32 passed**, plus
  `tests/due_schedule.rs`: **3 passed**.
- `cargo test -p eggui-store -- --test-threads=4`: **426 passed**, 0 failed.
- `cargo test -p eggui-server --bin eggui -- --test-threads=4`: **1319 passed, 0
  failed, 10 ignored** (326.7 s).
- Focused: `scheduled` 20, `bots` 217 (3 ignored), `memory` 116 (3 ignored),
  `library` 9, `coding` 181 (3 ignored), `hosting` 8, `doctor` 4.
- `cargo fmt --all -- --check`: clean. `cargo clippy --workspace --all-targets --
  -D warnings`: clean.
- End to end: `eggui migrate --accounts all` on a scratch data directory created
  the control database at v5, migrated a v70 account to v71, created its data
  root, and updated the inventory; `eggui doctor` named the laggard and the
  remedy.
