# Hosting H009 — Due-work scheduling and account schema inventory: closure record

Status: **closed** (2026-12-12). The schedule index, its leases, the five worker
loops, the producers, the seeding pass and the schema inventory are implemented
and covered by passing tests, the sweeper and `doctor` were verified end to end
on a scratch data directory, and the tick itself is measured. A tick over 200
accounts holding one due row opens **one** runtime and takes **1.13–1.14 ms**
against **1.07 ms** for a one-account tick, 6–7% above it and inside the plan's
20% bound, and the cold tick that opens the account is 264–272 ms against
261–284 ms. Four defects found while closing this
record are fixed: the admin account-create route left a new account without
schedule rows, the tick re-read every account to resolve a claim it had already
made, the due counter counted visits rather than due rows, and the content-schema
write repeated on every runtime open.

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
| `1ec8c03` | docs(hosting): close H009 conditionally and correct the roadmap and the registry |
| `f62b73b` | fix(schedule): close the last producer gaps and lock the migration sweep (H009) |
| `f5587b2` | fix(control): seed the schedule rows on the audited account create (H009) |
| `138f82f` | feat(schedule): a tick reads only the accounts it claimed (H009) |
| this commit | docs(hosting): close H009 with the tick measurement and the two defects it found |

## What changed

| Area | Change |
|---|---|
| Control schema 5 | `account_schedule(account_id, kind, next_at_ms, lease_owner, lease_until_ms, updated_at_ms)`, primary key `(account_id, kind)`, the `account_schedule_due` index, and `accounts.content_schema_version` / `content_checked_at_ms`. Six kinds; `PRAGMA user_version = 5`. |
| Store API | `accounts_after`, `record_content_schema`, `content_schema_of`, `content_schema_counts` (three SUMs), `lagging_content_accounts`, `seed_account_schedules`, `accounts_without_schedule`, `upsert_schedule`, `claim_due_schedules` (one bounded query, 60 s lease, optimistic re-check, disabled and state filtered), `advance_schedule`, `release_schedule`. |
| Consumer | `crates/eggui-server/src/due_work.rs`: `due_visits(kind)` claims a batch of at most 32 rows under the lease, maps each row to one runtime open, and returns a visit whose `finish` writes the row's next instant or whose `release` gives it back. A single-account process has no registry and therefore no index, so it gets its one state every tick exactly as before. |
| Tick scope | The claim is resolved against the claimed ids only, through `accounts_to_service_among`, not against the whole account list. |
| Loops | The five loops that tick (scheduled tasks, library, memory extraction, memory maintenance, coding) read the due index. The two startup passes (library, coding) still enumerate, because a startup pass must reach every account. |
| Next instants | The tasks loop advances to the account's next task occurrence or bot wake, capped at 60 s, and to the 15 s tick while a task run is in flight, so a crashed run is still recovered as fast as before. Library advances by its six-hour purge, coding by its five-minute idle sweep, memory by 60 s. The memory six-hour **sweep** still enumerates: a sweep must reach every account, not one batch. |
| Producers | Task create, patch, delete and run-now; the model's `schedule_task` tool; a page-refresh schedule; a bot wake enqueue; an extraction job enqueue; a manual consolidation. Each pulls the account's row forward so the loop wakes at the occurrence instead of at the safety cadence. |
| Account create | Both insert paths write the account row and its six schedule rows together. The audited path is the admin route's, and it used to write only the account row. |
| Seeding | `seed_missing_schedules` runs before any loop starts and writes a row per kind for every account that has none. It exists because a due query can only return rows that exist: without it, an installation whose accounts predate the index would be stranded. It is idempotent, so an interrupted pass resumes, and it logs a count only. |
| Inventory | `AccountRegistry::runtime` records the content schema when it opens a runtime, which is where the content migration runs, once per account per process. `readyz` gains `content_schema {current, lagging, unknown}`; `doctor` names the lagging accounts with the remedy; `eggui migrate --accounts all` opens every account, migrates it, updates the inventory and prints the before and after version per username. It takes the same data-directory lock as `serve`, so it refuses rather than races a running server. |
| Metrics | `eggui_scheduler_due_total` counts the rows the control plane said were due, including a row whose account could not be opened; `eggui_scheduler_accounts_visited_total` counts the accounts a tick opened. Both had no producer before this milestone and were permanently zero. `eggui_scheduler_tick_duration_ms` keeps observing under the same loop labels. |

## Requirements-to-evidence matrix

| Plan `10 | Status and evidence |
|---|---|
| 1. 200 accounts and one due task: a tick opens at most two runtimes, and its duration is within 20% of a one-account tick | **met.** `a_tick_over_two_hundred_accounts_opens_at_most_two_runtimes` builds both fixtures through a real control plane and a real registry, parks 199 of the 200 accounts an hour ahead, and asserts one visit and a warm tick that opens nothing. Measured on this host, one due row in both fixtures: |

| Run | Cold tick | Warm tick, median of 20 | Runtimes open |
|---|---|---|---|
| 1 account | 261–284 ms | 1.07 ms | 1 |
| 200 accounts | 264–272 ms | 1.13–1.14 ms | 1 |

Each row is three runs on an idle machine. The cold tick is dominated by the
one account's first open, which runs its 71 content migrations, and both fixtures
pay it once, so their ranges overlap. The warm tick is the steady state of a
hosted process, where the registry keeps the runtime open, and it is the tick
where the account count could still show: it does, by **6–7%**, a ratio of
**1.06–1.07x** against the plan's 20% bound. The test asserts the open count and
not the clock, because the suite already carries one load-sensitive p95 guard and
a timing assertion would add a second.

| Plan | Status and evidence |
|---|---|
| 2. No due occurrence is lost or claimed twice; an expired lease is reclaimable in a test | **met.** `one_due_row_among_two_hundred_accounts_is_the_only_one_claimed` asserts that a second owner sees nothing while the lease stands and that an explicit release makes the row claimable again. `a_disabled_account_is_skipped_and_an_unopenable_one_is_advanced_past` adds the two failure shapes on one batch: a disabled account is never claimed, and an account whose data root is a regular file cannot be opened, so the tick advances its row by the safety window instead of releasing it and does not retry it on the next tick. The control suite covers lease expiry and the 60 s bound. One branch is **not** covered by a test: the one that skips an account disabled or removed between the claim and the open. Both queries carry the same active-and-not-disabled filter, so the branch needs a write to land between two statements of one tick; a sleep-based race would be flaky, and the branch is the same advance-and-continue path the unopenable account exercises. |
| 3. Every existing scheduled-task and bot test passes unchanged | **met.** `scheduled` 20 passed and `bots` 217 passed, 3 ignored, with no existing test edited. |
| 4. `readyz` reports content-schema lag counts; `doctor` names lagging accounts; the sweeper brings a deliberately old account to the current version | **met, verified end to end.** On a scratch data directory an account recorded at v70 was migrated to v71 by `eggui migrate --accounts all`, its data root was created, the inventory moved to 71, and `eggui doctor` printed `content schema lags this binary on 1 account(s): verify@example.test (v70); remedy: run eggui migrate --accounts all`. The on-disk check independently read v71, which shows the two surfaces are distinct: the database was current while the inventory was stale. `readyz` is covered by `readiness_contains_only_version_aggregate_count_and_migration_state`, which pins the fourth field to three counts. |
| 5. The seeding pass is resumable and logs its progress without naming conversation content | **met at 50 accounts.** `the_seeding_pass_converges_at_scale_and_resumes_after_an_interruption` creates 50 accounts, then removes every `account_schedule` row through a second connection, which is the state an installation restored from before schema 5 is in. The pass writes all 300 rows; it then removes the rows of 17 accounts, which is what a pass that stopped early leaves behind, and the next start finishes those 17 and leaves the other 33 alone. Both runs end with `accounts_without_schedule` empty for all six kinds and a claim that returns a full 32-row batch. The log line carries a count and a literal kind and no identifier, and the pass issues no per-account read it did not have to: `accounts_without_schedule` is one query per kind. |

## Defects found while closing the record

1. **The admin account-create route left the account without a schedule row.**
   The route writes through `insert_account_audited`, which writes the row
   through `insert_account_row`, and that helper did not seed
   `account_schedule`; only the plain `insert_account` path did. An account
   created from the admin surface therefore had no row for any kind, so no due
   query could return it and no loop visited it until the next restart ran the
   seeding pass. Fixed in `f5587b2`; the row writer now writes both, and the
   seeding is `ON CONFLICT DO NOTHING`, so the startup pass stays a no-op for an
   account that already has its rows. The test that proves it fails before the
   fix with `tasks should be seeded by the audited create`.
2. **The tick read every account to resolve a claim it had already made.**
   `due_visits_inner` claimed its batch and then asked for the whole serviceable
   account list to find out whether each row's account was still active. At 200
   accounts that read costs **0.95 ms** against **0.54 ms** for the ids the tick
   already holds, on a warm tick of about 1.3 ms, so it would have put the tick
   outside plan item 1's bound while looking O(1) in the due query. Fixed in
   `138f82f`.
3. **The due counter counted visits.** `eggui_scheduler_due_total` was one
   number, added as `visits.len()`, which is the same value
   `eggui_scheduler_accounts_visited_total` already carried; a claimed row whose
   account could not be opened was counted as neither. The two now differ and
   each matches its name.
4. **The content-schema write repeated on every open.** It ran on every
   `runtime()` open, so an evicted and reopened account wrote the value already
   recorded. The write now happens once per account per process, which is sound
   because the open is what migrates: the first open in a process is the only
   one that can change the recorded version. A failed write is still retried on
   the next open, so the inventory converges.

## Reconciliation note (2026-12-20)

When the Space line was merged with the six-plan audit line, the memory
extraction and memory maintenance loops were found sharing the single `memory`
schedule row: whichever ticked first advanced the row by 60 seconds and starved
the other, so a queued consolidation waited until the test timeout. The memory
maintenance loop now consumes the seeded `maintenance` row
(`due_work::KIND_MAINTENANCE`), still bounded by the same lease and safety
cadence, and a manual consolidation pulls that row forward. Memory extraction
stays on `memory`. No schema or content migration is needed, and divergence 6
above is superseded for `maintenance`.

## Divergences

1. **The content schema is recorded by the registry, not by `Store::open`.** The
   plan puts the write in `Store::open`. `eggui-store` cannot depend on
   `eggui-control`, and a store has no account id, so the write moved to
   `AccountRegistry::runtime`: the one place that both opens the store and knows
   the account. The effect is the same and the cost is one UPDATE on an already
   open control connection, now once per account per process.
2. **The loops do not keep their old cadence.** Visiting every account at the old
   cadence would have left a tick O(accounts), which is the cost this milestone
   exists to remove. Each loop now advances by the account's next real need, and
   the 60 s safety cap bounds a producer this server does not know about.
3. **A failed visit releases the lease instead of advancing it.** The plan
   advances at the end of a successful tick. A failure in the loop body now
   releases, so the row is retried on the next tick rather than delayed by a
   whole safety cadence. A failure to *open* the account advances by the safety
   window instead, because opening is not transient in the same way and retrying
   it every tick would spend the batch on a broken account.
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
9. **The claim is resolved per id, which is a control API the plan did not name.**
   `accounts_to_service_among` is new. The alternative was to keep the plan's
   shape and accept a tick that reads every account, which fails plan item 1 at
   200 accounts and would fail it sooner at 1,000.

## Measured, and not measured

Measured: the due query returns one row among 200 accounts in 0.66–0.71 ms; a
tick at 200 accounts opens one runtime in 1.13–1.14 ms warm and 264–272 ms cold,
against 1.07 ms and 261–284 ms at one account, three runs each; lease contention,
release and advance; the
seeding pass over 50 accounts including an interrupted run; the sweeper and
`doctor` against a real control database and a real account root.

Not measured, and out of scope for this milestone: any number at 1,000 accounts
or beyond (the plan names 200); the Postgres variant, which H011 owns; and the
tick duration on a host other than this one. The two tick figures are the only
ones a later plan may quote for SQLite on this class of host, and they are a
measurement of this implementation, not a capacity claim.

H013 inherits the lease and the queue shape; H011 ports the table to Postgres
without changing it.

## Gates

- `cargo test -p eggui-control -- --test-threads=4`: **32 passed**, plus
  `tests/due_schedule.rs`: **4 passed** (3 before this record's commits).
- `cargo test -p eggui-store -- --test-threads=4`: **426 passed**, 0 failed.
- `cargo test -p eggui-server --bin eggui -- --test-threads=4`: **1322 passed, 0 failed,
  10 ignored** (318.7 s). Three of those tests are this record's.
- Focused: `scheduled` 20, `bots` 217 (3 ignored), `memory` 116 (3 ignored),
  `library` 9, `coding` 181 (3 ignored), `hosting` 8, `doctor` 4,
  `due_work::tests` 3.
- `cargo fmt --all -- --check`: clean. `cargo clippy --workspace --all-targets --
  -D warnings`: clean.
- End to end: `eggui migrate --accounts all` on a scratch data directory created
  the control database at v5, migrated a v70 account to v71, created its data
  root, and updated the inventory; `eggui doctor` named the laggard and the
  remedy.
