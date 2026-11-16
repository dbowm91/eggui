# Bots M002 — Token budget, pause and the bot menu: closure record

Status: **closed**. Cost is the bot's binding control: a per-bot daily token
allowance, exact idempotent charging from the run's own usage, a pre-call
enforcement point, a visible paused state, a temporary increase until the next
local midnight, and an automatic return to work when allowance returns.

Plan: [002-bot-token-budget-and-pause-controls](../../implementation/bots/002-bot-token-budget-and-pause-controls.md).
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
ADR: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).

## What changed

| Area | Change |
|---|---|
| Storage | Schema 27: `bots.daily_token_budget` (default 500,000,000), `temp_budget_extra`, `temp_budget_until_ms`, `budget_paused`; `bot_usage_calls` keyed `(run_id, call_index)`; `bot_usage_days` keyed `(bot_id, day)`. |
| Accounting | `charge_bot_call` inserts one call row and updates the day row only when the insert was new, so a replay, retry or restart never double-charges. `call_index` is the durable run-event sequence of the Usage event, which makes the charge exactly reconstructable. |
| Metric and window | `input_tokens + output_tokens`; cached tokens are recorded but not charged. The day key is the owner's local `YYYY-MM-DD` from the scheduler timezone. Allowance = daily + a non-expired temporary extra. |
| Enforcement | Before each provider call in a bot run, a zero remaining allowance terminates the run with `budget_exhausted`, sets `budget_paused`, notifies the owner on the bot conversation and leaves one terminal event. `start_run` refuses at zero with `bot_budget_exhausted` before writing a message. |
| Coding | `handle_build_software` appends exactly one Usage event per coding call from the host's `TurnUsage`, so VM work is charged like any other call. |
| Return to work | The maintenance tick clears `budget_paused` for active bots whose remaining allowance is positive again and notifies once; raising the budget, adding a temporary increase or a manual resume also clears it immediately. Retired and owner-paused bots are never auto-resumed. |
| Reconciliation | `uncharged_bot_usage` finds durable Usage events without a matching charge and recovers them at dispatch start and on the maintenance tick. |
| Routes | `PATCH /api/v1/bots/{id}` accepts both budget numbers in `0..=10_000_000_000` (`invalid_budget`); `POST /api/v1/bots/{id}/temp-increase` sets the extra and the next-local-midnight expiry; `GET /api/v1/bots/{id}/usage?days=N` returns per-day rows. `BotRecord` carries `usage_today`, `allowance_today`, `remaining_today` and `budget_paused`. |
| Guards | A bot conversation cannot be moved out of its folder (`bot_conversation_locked`) and the hidden folder cannot be deleted through the generic route (`bot_folder_locked`). |
| Web | Out-of-budget row treatment with text, the `...` menu (Budget…, Temp increase with the local expiry, Pause/Start, Retire), Start disabled and explained at zero allowance, and the same controls plus usage in Settings. |

## Evidence

### Gates at this milestone

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test -p eggui-store -p eggui-server -- --test-threads=1` | server 549 passed, store 153 passed |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 733 passed |
| `npm --prefix web run build` | built |

Counts are at this milestone's closure; later milestones raise them. The final
line totals are in the [M004 closure record](004-status.md): 802 Rust tests,
785 web tests and 4 browser gates.

### Tests added

20 Rust tests: allowance with and without a temporary increase, the midnight
boundary, day rollover, three calls charged exactly, replay idempotence, a
coding call charged once, reconciliation from run events, the zero-budget
refusal, mid-run termination, overshoot bounded by one call, the pause
notification, auto-resume and its refusals, validation bounds, the usage list
ordering and the two new guards. 19 web tests covering the predicates, the budget
round-trip, the refusal path, the menu order and disabled rules, the paused and
out-of-budget classes, and the Settings editor.

### Browser gates

The budget test spends the allowance through a real run (the fixture provider
reports usage), pauses the bot, drops the daily budget below the spent amount,
and asserts the amber out-of-budget row, the disabled Start and Wake now with
the budget explanation, the inline temporary increase, the return to normal and
the resumed bot, then the same numbers in Settings.
Screenshots: `screenshots/05-bot-out-of-budget-menu.png`,
`06-bot-budget-settings.png` (1,280 used of 1,001,000 allowed · 999,720
remaining; temporary increase expiring at the next local midnight).

This gate also proved the explanation order matters: a paused bot with no
budget now explains the budget rather than telling the owner to start it, since
Start is disabled. The rule is covered by a unit test.

## Corrections

- **2026-11-14 — metering residual closed by Bots M007.** The deep-research and
  search-worker gap and the temporary-increase expiry gap recorded below are
  fixed by [Bots M007](../../implementation/bots/007-metering-completeness.md);
  see [its closure record](007-status.md). This record stays as the M002 evidence.

## Acceptance status

- A new bot starts with a 500,000,000 daily allowance: **yes**.
- Usage from chat and coding is charged once and visible per day: **yes**.
- The allowance can be changed per bot; a temporary increase expires at the next local midnight: **yes**.
- When spent, the bot is `budget_paused`, the row is visibly paused, Start is disabled with a reason, and the menu offers the budget and a temporary increase: **yes**.
- A temporary increase or a new day returns the bot to active without a manual restart: **yes**.
- A restart never double-charges: **yes**, by the `(run_id, call_index)` key and reconciliation.

## Known limits and deviations

- **Closed by Bots M007.** Deep-research and search-worker provider calls used to
  emit Usage events into their own bundle streams, not the bot run log, so they
  were not charged. They now append one Usage event to the owning bot run's log
  through `BotUsageSink` and are charged like any other call. Main-loop calls,
  tool subcalls that flow through the provider drain, and coding calls are
  unchanged. See [the M007 closure record](007-status.md).
- **Closed by Bots M007.** `PATCH temp_budget_extra` used to store the extra
  without setting an expiry; it now sets the next-local-midnight expiry for a
  positive value and clears both for zero. `POST /temp-increase` is unchanged.
  See [the M007 closure record](007-status.md).
- An owner can still chat with a paused or retired bot. Pause stops autonomous
  work, not the owner's own messages, which is the M003 contract.
- The computed `usage_today`/`allowance_today`/`remaining_today` fields are filled
  at the HTTP boundary because the store has no timezone; enforcement always
  reads `Store::bot_budget`, never those placeholders.
