# Bots M002 — Token budget, pause and the bot menu

Status: **ready**; hard dependency on [M001](001-bot-identity-lifecycle-and-sidebar.md). [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) accepted 2026-11-13. No implementation started.

Repository baseline: planning at `1ddadd3` with 18 uncommitted files in the tree. M001 is expected to land schema 26 first; this milestone takes schema 27. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md). Applicable ADRs: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md), [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md) (the durable-run and notification patterns), [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md).

Primary class: capability.

## 1. Objective

Make cost the bot's binding control. Each bot has a daily token allowance (default 500,000,000) that the owner can change per bot, plus a temporary increase that lasts until the next local day. Usage is charged exactly from the run's own counters. When the allowance is spent the bot pauses, its sidebar icon changes, the Start action is disabled, and the `...` menu offers the budget and a temporary increase. When allowance returns — a new day, a raised budget, or a temporary increase — the bot returns to active work without the owner restarting it.

This milestone covers accounting, enforcement, the pause states, the menu and the Settings controls. It does not add autonomous wakes (M003), context compaction (M004) or capability grants (M005).

## 2. Readiness and dependencies

HARD: M001 closed (bots table, lifecycle routes, sidebar rows, Settings subsection, change signal).

INTERFACE: `GenerationEventKind::Usage` (`crates/eggui-core/src/lib.rs:53`) and its emission per provider call (`crates/eggui-server/src/bounded_generation.rs:212,277`); the run event log (`run_events`, `crates/eggui-store/src/lib.rs:4907`); `dispatch_run` (`crates/eggui-server/src/main.rs:10103`) and `start_run` (`:4661`); the coding handler's `TurnUsage` (`crates/eggui-server/src/coding/host.rs`); settings validation (`patch_settings` at `:2889`, the coding range checks at `:3040`); the local timezone helper used by scheduled tasks (`scheduled_tasks::default_timezone`); the sidebar dropdown pattern in `SidebarContent.svelte:150-190`.

SOFT: M003 consumes the `budget_paused` state and the pre-wake check.

OPERATIONAL: a fixture provider that reports usage on several calls per run; a browser for the menu, disabled Start and the paused icon.

## 3. Inspected current-state evidence

- Token usage is already an event: `GenerationEventKind::Usage { input_tokens: Option<u64>, output_tokens: Option<u64> }` (`crates/eggui-core/src/lib.rs:53`). The bounded provider stream records the last usage of a call (`bounded_generation.rs:195-230`) and the dispatch loop appends usage events to the run log.
- The coding turn reports its own counters separately: `TurnUsage` in `crates/eggui-server/src/coding/host.rs` feeds the `Usage:` line in the compact result (asserted at `crates/eggui-server/src/main.rs:23342`). It is not a run event today, so a uniform budget needs one Usage event per coding call.
- Runs are started by `start_run` (`:4661`) through `Store::begin_run` (`crates/eggui-store/src/lib.rs:6664`) and executed by `dispatch_run` (`:10103`); the model call loop lives in that dispatch path, which is the only place a pre-call budget check can be exact.
- Settings are flat `app_settings` values with range validation in `patch_settings` (`:2889`, `:3040`); coding already demonstrates a numeric setting with a range and a message (`coding_max_running_workspaces`, `crates/eggui-store/src/lib.rs:1567`).
- There is no per-run or per-conversation usage aggregate and no budget table. `run_events` is append-only and keyed by `(run_id, sequence)`, so a replay-safe charge needs its own key rather than an aggregate increment.
- The sidebar has a working `...` dropdown for conversations (`SidebarContent.svelte:150-190`) with menu items, separators and danger styling; the bot menu should reuse that component, not invent one.
- The Settings page has a coding subsection with numeric fields, hints and a validation summary (`SettingsPage.svelte:660-730`); a Bots subsection follows the same pattern.
- Notifications already carry `conversation_id` and `read_at_ms` (`notifications` schema), so a bot's unread indicator is a query; M002 adds a notification when a bot pauses for budget so the owner learns why.
- The scheduler maintenance tick already runs every few minutes (`scheduled_tasks.rs` maintenance interval) and is the natural place to return a `budget_paused` bot to `active` when allowance returns.

## 4. Invariants and non-goals

Invariants: the metric is `input_tokens + output_tokens`; cached tokens are recorded for display and never charged twice; a charge is keyed by `(run_id, call_index)` so a replay or restart cannot double-charge; the allowance is `daily_token_budget` plus `temp_budget_extra` while `temp_budget_until_ms > now`; a bot run never starts a model call when remaining is zero; overshoot is bounded by one model call; `budget_paused` is set by the system and cleared only by allowance returning or the owner resuming with budget available; a retired bot is never auto-resumed; the owner cannot start a bot whose remaining budget is zero; a temporary increase expires at the next local-day boundary and is not cumulative across days.

Non-goals: currency estimates or a price table; per-model budgets; shared or pooled budgets across bots; provider-side rate limiting; charging non-bot conversations; refunds or manual adjustments beyond editing the budget; per-tool-call budgets.

## 5. Expected changes

Storage (schema 27):

```sql
ALTER TABLE bots ADD COLUMN daily_token_budget INTEGER NOT NULL DEFAULT 500000000
  CHECK(daily_token_budget >= 0);
ALTER TABLE bots ADD COLUMN temp_budget_extra INTEGER NOT NULL DEFAULT 0
  CHECK(temp_budget_extra >= 0);
ALTER TABLE bots ADD COLUMN temp_budget_until_ms INTEGER;

CREATE TABLE bot_usage_calls (
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  run_id TEXT NOT NULL,
  call_index INTEGER NOT NULL,
  day TEXT NOT NULL,
  input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0,
  cached_tokens INTEGER NOT NULL DEFAULT 0,
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY (run_id, call_index)
);
CREATE INDEX bot_usage_calls_bot_day ON bot_usage_calls(bot_id, day);

CREATE TABLE bot_usage_days (
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  day TEXT NOT NULL,
  input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0,
  cached_tokens INTEGER NOT NULL DEFAULT 0,
  model_calls INTEGER NOT NULL DEFAULT 0,
  updated_at_ms INTEGER NOT NULL,
  PRIMARY KEY (bot_id, day)
);
```

Server: a `bots::budget` module with `allowance_today`, `used_today`, `remaining_today`, `charge_call` (insert-or-ignore into `bot_usage_calls`, then update the day row only when the insert was new), `temp_increase`, and `reset_day`. `dispatch_run` gains a bot mode: before each provider call it checks remaining and fails the run with a `budget_exhausted` gap when spent; on each Usage event it charges the call. `handle_build_software` appends one Usage event from `TurnUsage` so VM work is charged. `start_run` refuses a bot conversation whose remaining is zero with a typed `bot_budget_exhausted`. The maintenance tick returns `budget_paused` bots to `active` when remaining is positive and the bot was active before the pause.

Routes: `GET /api/v1/bots` includes `daily_token_budget`, `temp_budget_extra`, `temp_budget_until_ms`, `usage_today`, `allowance_today`, `remaining_today`; `PATCH /api/v1/bots/{id}` accepts `daily_token_budget` (0–10,000,000,000) and `temp_budget_extra` (0–10,000,000,000); `POST /api/v1/bots/{id}/temp-increase` sets the extra and `temp_budget_until_ms` to the next local midnight.

Web: bot rows gain the paused and budget-paused icon treatment; the `...` menu gains Budget…, Temp increase (an inline numeric field and Apply), Pause/Start (Start disabled and explained when remaining is zero) and Retire; the Settings Bots subsection gains the budget field, today's usage, the temporary increase and the same state actions.

## 6. Ordered work packages

- WP1 — Migration 27, `bot_usage_calls`/`bot_usage_days`, and the budget accessors with an idempotent `charge_call`.
- WP2 — Accounting from Usage events in `dispatch_run`, plus one Usage event per coding call.
- WP3 — Enforcement: pre-call check, `budget_exhausted` terminal gap, `budget_paused` transition, `start_run` refusal.
- WP4 — Allowance arithmetic: daily budget, temporary increase until the next local midnight, day rollover, `reset_day` on the maintenance tick.
- WP5 — Auto-resume: `budget_paused` → `active` when remaining is positive; notification explaining the pause and the resume.
- WP6 — Routes and payloads, including validation and typed errors.
- WP7 — Sidebar menu, paused icon states, Settings controls, and the unread notification dot interaction.
- WP8 — Docs and closure evidence.

## 7. Crash, cancel, error and concurrency semantics

Charging is idempotent: a replay of the same `(run_id, call_index)` does not change the day row. A crash after the provider call but before the charge loses at most that call's tokens; the run's Usage event is durable in `run_events`, so a reconciliation pass can recover the missing charge by scanning Usage events without a matching `bot_usage_calls` row. Two runs for one bot cannot both pass the pre-call check into a zero allowance: the check reads the day row under one transaction, and the global run cap bounds the race to one call each. A cancelled run charges what it used. A budget pause during a run terminates that run with a gap and leaves the conversation readable. Temp-increase expiry is evaluated from the timestamp, never from a timer. Concurrent edits to `daily_token_budget` are last-write-wins and are visible on the next check.

## 8. Migration and compatibility

Schema 27 is additive; `bots` rows created by M001 receive the 500,000,000 default and zero extra. No existing table changes shape. The `GET /api/v1/bots` payload grows fields; the web client tolerates their absence during a rolling build. No change to the coding image or the host protocol.

## 9. Focused tests

Budget: allowance arithmetic with and without a temporary increase; expiry at the local midnight boundary; day rollover; exact charging across three calls; replay idempotence; a coding call charged once; a run refused when remaining is zero; a run terminated with `budget_exhausted` when the allowance runs out mid-run; overshoot at most one call. Lifecycle: `budget_paused` set and cleared; retired bot never auto-resumed; Start refused while out of budget. Routes: validation bounds, typed errors, temp-increase sets the right expiry. Web: menu items, disabled Start with an explanation, paused icon class, Settings field round-trip. Playwright: exhaust a fixture bot, see the paused icon, open the menu, apply a temporary increase, see it resume.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace --all-targets -- --test-threads=1`; `npm --prefix web run check`; `npm --prefix web run build`; `npm --prefix web run test`; the Playwright suite. Restart evidence is required: a charged day survives a server restart and is not re-charged.

## 11. Documentation

`architecture/bots.md` (or the bots section) gains the budget model, the local-day window, the charge metric, the temporary increase and the pause/resume rules; the roadmap and registry are updated; the Settings copy states that cached tokens are recorded but not charged and that the budget is per local day.

## 12. Acceptance criteria

A new bot starts with a 500,000,000 daily allowance. Usage from chat and from coding calls is charged once and is visible per day. The owner can change the allowance per bot and add a temporary increase that expires at the next local midnight. When the allowance is spent the bot is `budget_paused`, its sidebar icon is visibly paused, Start is disabled with a reason, and the menu offers the budget and a temporary increase. A temporary increase or a new day returns the bot to active without a manual restart. A restart never double-charges.

## 13. Stop conditions

Stop for a non-idempotent charge, a double charge across restart, an allowance that can be exceeded by more than one call, a bot that starts work at zero budget, a pause state that cannot be cleared, or any currency/price table creeping into scope.

## 14. Closure and handoff

Closure requires `plans/closure/bots/002-status.md` with a requirements-to-evidence matrix, exact commands and results, restart and replay evidence, browser evidence for the menu and paused icon, and known risks. Then update the roadmap (M002 closed, M003 promoted) and the registry.
