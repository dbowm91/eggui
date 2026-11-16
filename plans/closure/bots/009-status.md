# Bots M009 — Dream cadence and wake leases: closure record

Status: **closed**, 2026-11-14. Bot maintenance moved to a five-minute pass that
owns lease reclamation, compaction and dreaming; a dream is due at the
`dream_hour` floor, after a compaction, or after twelve completed wakes, at most
once an hour; and a wake holds a fenced lease with a 60 s heartbeat, a five-minute
TTL and a two-hour hard maximum, so a long run survives while a stale owner can
no longer settle it. Schema 31.

Plan: [009-dream-cadence-and-wake-leases](../../implementation/bots/009-dream-cadence-and-wake-leases.md).
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
ADR: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).

## What changed

| Area | Change |
|---|---|
| Storage | Schema 31: `bot_wakes.heartbeat_at_ms`, `bot_wakes.lease_token` (default 0, `CHECK >= 0`), `bot_wakes_lease(state, heartbeat_at_ms)`; the migration seeds `heartbeat_at_ms = started_at_ms` for in-flight rows. |
| Cadence | A five-minute bot maintenance pass inside the existing scheduler loop owns lease/watchdog, compaction and dreaming; the six-hourly maintenance no longer owns bot compaction or dreaming. |
| Dream due | Three triggers with a one-hour minimum interval: the `dream_hour` floor, a summary installed after `last_dream_at_ms` (a compaction, enqueued in the same pass), and twelve completed wakes. It skips while another wake is open and retries; bots that could only skip (no model, no allowance) are not enqueued. |
| Lease | Claim increments `lease_token` and sets a heartbeat; the dispatch heartbeats every 60 s under the token; TTL 5 minutes, hard maximum 2 hours. The watchdog cancels an expired lease with `state='failed'`, `error_code='watchdog'` and a plain sentence. |
| Fencing | `finish` and reconcile are token-fenced; a stale settle is logged and changes nothing. `WAKE_DEADLINE_MS` was replaced by `WAKE_LEASE_TTL_MS`/`WAKE_MAX_RUNTIME_MS`. |
| Payload and web | The wake payload adds `heartbeat_at_ms`; the web wake panel shows "running for N minutes" (or "less than a minute") from `heartbeat_at_ms ?? started_at_ms` and a Watchdog badge plus the server sentence. |

## Evidence

### Final line gates

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | 840 passed: core 14, integrations 27, server 631, store 168 |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 813 passed (67 files) |
| `npm --prefix web run build` | built |
| `npm --prefix web run test:e2e -- bots.spec.ts` | 8 passed (4 existing M001–M004 + 4 new), screenshots 10–13 |

These are the corrective line's final totals at M010's closure; the M009-specific
coverage is the test set named below.

### Tests added

Dream triggers (`crates/eggui-server/src/bots/dream.rs`):
`a_dream_is_due_at_the_floor_after_a_compaction_or_after_twelve_wakes`,
`the_pass_schedules_one_dream_at_the_floor_and_moves_the_clock_on_completion`,
`twelve_completed_wakes_make_a_dream_due_without_the_floor`,
`a_dream_waits_for_the_open_wake_slot_and_runs_on_the_next_pass` and
`a_dream_is_not_enqueued_for_a_bot_that_could_only_skip_it`. Compaction:
`the_five_minute_pass_compacts_and_dreams_after_the_summary_commits`. Lease and
fencing (`bots/wakes.rs`):
`a_heartbeat_extends_a_run_past_the_old_thirty_minute_deadline`,
`a_run_without_heartbeats_is_cancelled_after_the_lease_ttl`,
`the_hard_maximum_cancels_a_heartbeating_run_at_two_hours`,
`a_stale_finish_is_rejected_and_the_current_token_settles`,
`a_restart_keeps_a_heartbeat_extended_wake_and_never_duplicates_it`,
`reconcile_finishes_a_running_wake_from_its_terminal_run` and
`reconcile_fails_a_running_wake_whose_run_is_gone`. Scheduler:
`the_five_minute_cadence_runs_the_bot_maintenance_pass`. Store upgrade:
`schema_thirty_upgrades_a_running_wake_without_failing_it` (migrations through 30,
then 31, asserting the in-flight row still settles). Web (`bot-wake-panel.test.ts`):
the sub-minute wording, whole minutes, the heartbeat over the start time, the
watchdog badge plus server sentence, the fixed fallback sentence, and the
unchanged ordinary failure.

### Browser gates

`a running wake shows its lease duration in the wake panel` binds a model, sends
the first owner message, starts a manual wake, waits for the working indicator,
then asserts the Settings wake panel states "running for …" for the live wake and
that the duration disappears once the wake settles as completed.
Screenshot: `screenshots/12-bot-wake-lease.png`.

## Defects found and fixed

- **The fenced settle path dropped its workspace notification.** After the lease
  rewrite, a wake completed on the server but the sidebar working indicator never
  cleared, because the terminal settle no longer called the workspace change
  signal. The settle path now notifies after the terminal transition
  (`crates/eggui-server/src/bots/wakes.rs`), so the sidebar and Settings reflect
  the completion without a reload. The browser gate asserts the indicator and the
  settled panel.

## Requirements to evidence

| Acceptance criterion (§12) | Evidence |
|---|---|
| A dream runs within minutes of a compaction. | `the_five_minute_pass_compacts_and_dreams_after_the_summary_commits` (same pass) and the compaction trigger in `a_dream_is_due_at_the_floor_after_a_compaction_or_after_twelve_wakes`; the cadence is `BOT_MAINTENANCE_INTERVAL_MS` = 5 minutes. |
| A dream runs at least once a day after the floor and at most once an hour. | The floor trigger and `DREAM_MIN_INTERVAL_MS` (one hour) in `a_dream_is_due_at_the_floor_after_a_compaction_or_after_twelve_wakes`; `the_pass_schedules_one_dream_at_the_floor_and_moves_the_clock_on_completion` asserts one enqueue and the completed clock. |
| A long wake is not killed while it heartbeats and is still reclaimed when it stops. | `a_heartbeat_extends_a_run_past_the_old_thirty_minute_deadline`, `a_run_without_heartbeats_is_cancelled_after_the_lease_ttl`, `the_hard_maximum_cancels_a_heartbeating_run_at_two_hours`. |
| A stale owner cannot settle a wake. | `a_stale_finish_is_rejected_and_the_current_token_settles`; a stale settle is logged and changes nothing. |
| A restart neither duplicates nor loses a wake. | `a_restart_keeps_a_heartbeat_extended_wake_and_never_duplicates_it`, `reconcile_finishes_a_running_wake_from_its_terminal_run`, `reconcile_fails_a_running_wake_whose_run_is_gone`, and the schema-30 → 31 upgrade case `schema_thirty_upgrades_a_running_wake_without_failing_it`. |
| The six-hour maintenance no longer owns bot compaction or dreaming. | `scheduled_tasks::tick` runs `bots::maintain` on the five-minute cadence, and `bots::maintain` is exactly watchdog + compaction + dream scheduling; `maintenance()` retains only the scheduled-task duties; `the_five_minute_cadence_runs_the_bot_maintenance_pass`. |

## Known limits and deviations

- Reclaim latency is the TTL plus up to one five-minute pass.
- A persistently failing dream retries every five minutes and can consume the
  daily wake cap.
- Budget auto-resume remains six-hourly (M002 scope) and was not moved onto the
  bot pass.
- The 60 s heartbeat loop is not timed in a test; the store call and the watchdog
  decisions are covered with timestamp fixtures.
