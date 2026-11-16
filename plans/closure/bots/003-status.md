# Bots M003 — Autonomous wakes and continuation: closure record

Status: **closed**. A bot works without the owner typing: it wakes on a timer it
sets, on standing work, on a finished task, on a notification or on a manual
request; each wake is one ordinary run with a bounded brief and one terminal
outcome; and it continues after a pause or a restart.

Plan: [003-autonomous-wakes-and-continuation](../../implementation/bots/003-autonomous-wakes-and-continuation.md).
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
ADR: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).

## What changed

| Area | Change |
|---|---|
| Storage | Schema 28: `bot_wakes` (trigger, reason, state, times, `attempts`, `run_id` FK `ON DELETE SET NULL`, error fields) with `bot_wakes_due`, `bot_wakes_bot_created` and the partial unique `bot_wakes_one_open` on `(bot_id) WHERE state IN ('queued','claimed','running')`; `bots.next_wake_at_ms`, `wake_cap_per_day`, `model_connection_id`, `model_id`, and the internal `next_wake_reason`/`next_wake_trigger`. |
| Wake store | `enqueue` coalesces into the open wake (appends the reason, keeps the earlier instant, upgrades the trigger to `dream` when a dream coalesces); `claim_due` is one conditional update; `finish`; `reconcile`; `watchdog`. |
| Claim predicate | Due, oldest first; bot active, not budget-paused, model bound, remaining allowance positive, no active run in the conversation, and fewer than two wakes in `claimed`/`running` globally. |
| Scheduler | The existing tick reconciles, watches and claims; one run per claimed wake; a bot wake never starves a due task. Restart requeues a stale claim once, then fails it. |
| Model binding | The owner's first successful run in the bot conversation records its model pair on the bot; a wake reuses it. Without a binding a wake is `skipped` with `no_model` and a notification — the bot never runs before the owner engages it, and no model is guessed. |
| Brief | `build_bot_brief` states identity and standing instructions, the trigger and reason, up to five open loops, the remaining budget and one rule: do only what is due, then schedule the next wake or stop. Bounded, with the M004 context seam. |
| Tools | `bot_schedule_wake` (`in_minutes` 5–1440, `reason`, optional `trigger`), bot runs only, validates the interval, the reason and the daily cap, sets `next_wake_at_ms` and enqueues. `notify_owner` is enabled for bot runs. |
| Routes | `POST /api/v1/bots/{id}/wake` (202, coalescing), `GET /api/v1/bots/{id}/wakes?limit=N`; `BotRecord` carries `next_wake_at_ms`, `wake_cap_per_day`, `wakes_today`, `wake_running`. |
| Web | A working indicator on the row, "Wake now" first in the menu with next-wake and wakes-today text, and a wake panel in Settings with the cap and a recent history. |

## Evidence

### Gates at this milestone

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test -p eggui-store -p eggui-server -- --test-threads=1` | server 575 passed, store 161 passed |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 763 passed |
| `npm --prefix web run build` | built |

Counts are at this milestone's closure; later milestones raise them. The final
line totals are in the [M004 closure record](004-status.md): 802 Rust tests,
785 web tests and 4 browser gates.

### Tests added

34 Rust tests: coalescing, the one-open-wake index, exclusive claim, the claim
refusals (paused, budget-paused, out of budget, no model, active run), skip on
budget, the daily cap, the watchdog, reconcile requeue-then-fail, reconcile from a
terminal run, due order, the global cap, no duplicate run, a task still starting
in the same tick, brief bounds and content, the tool's gate and validation, the
model-binding rule, and owner precedence over a queued wake. 30 web tests for the
working indicator, the menu order and disabled rules, and the wake panel.

### Browser gates

The wake test requests a manual wake, observes the working indicator on the row
while the scheduler claims and runs it, then asserts the wake history (Manual ·
Completed) and the successor the wake scheduled (Timer · Queued) with the next
wake time and the day's count against the cap.
Screenshots: `screenshots/07-bot-working-indicator.png`,
`08-bot-wake-history.png`.

The run waits for the 15 s scheduler tick, so it is the slowest gate (~25 s).

## Corrections

- **2026-11-14 — fixed wake deadline replaced by Bots M009.** The 30-minute
  deadline is replaced by a heartbeat-extended, fenced lease in
  [Bots M009](../../implementation/bots/009-dream-cadence-and-wake-leases.md);
  see [its closure record](009-status.md). The parked-successor design is
  retained.

## Acceptance status

- A bot can be given standing work, schedule its next wake and wake on its own: **yes**.
- Each wake is one run with a bounded brief and a terminal outcome: **yes**.
- The owner sees a working indicator and can wake it manually: **yes**.
- A finished task or a notification can wake it: **yes** (task runs and task notifications in a bot conversation).
- A pause (owner or budget) stops wakes and a resume continues them: **yes**.
- A restart neither loses nor duplicates a wake: **yes**.
- A wake never starts without budget: **yes**.

## Known limits and deviations

- **Parked successor.** A wake schedules its next wake while it is still
  `running`, and the required one-open-wake index counts `running` as open, so
  the successor is parked on `bots.next_wake_reason`/`next_wake_trigger` and
  materialized as a new `queued` wake in the same transaction that settles the
  running one. This preserves the index and makes "after a completed wake with
  open work, a next wake exists" true.
- **Replaced by Bots M009.** A manual wake is claimed on the next scheduler tick
  (15 s). A running wake used to be cancelled after a fixed 30-minute deadline; it
  now heartbeats under a fenced lease with a five-minute TTL and a two-hour hard
  maximum. See [the M009 closure record](009-status.md).
- Notification wake triggers are task notifications in a bot-owned conversation.
  A bot's own `notify_owner` does not self-wake, which prevents a loop.
- One open wake per bot means a long-running wake absorbs later triggers by
  coalescing instead of running them in parallel.
- A bot does not run while the EggUI server is stopped.
