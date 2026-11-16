# Bots M007 — Metering completeness: closure record

Status: **closed**, 2026-11-14. The bot ledger is complete: every provider call
made on a bot's behalf — the main loop, tool subcalls, coding turns, deep-research
planners/verifiers/repairs/synthesizers and search-worker aspects — writes exactly
one charge keyed by the durable run-event sequence, and a call whose provider
reports no usage is recorded as a zero-token `'none'` row and counted as unmetered
instead of vanishing. A patched temporary increase always carries the
next-local-midnight expiry.

Plan: [007-metering-completeness](../../implementation/bots/007-metering-completeness.md).
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
ADRs: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md) (the action budget
this accounting feeds).

## What changed

| Area | Change |
|---|---|
| Storage | Schema 30: `bot_usage_calls.usage_source` (`'provider'` \| `'none'`, default `'provider'`) plus `bot_usage_calls_bot_source(bot_id, day, usage_source)` for the per-day unmetered count. |
| Charge taxonomy | `BotUsageCharge` with `reported`. A provider-reported call charges `input_tokens + output_tokens` and records cached tokens without charging them; a call with no reported usage writes exactly one zero-token `'none'` row per `(run_id, call_index)` and increments the unmetered count. The charge key remains the durable run-event sequence, so a replay is still idempotent. |
| Sink | `BotUsageSink` appends one `Usage` event per deep-research planner/verifier/repair/synthesizer call and per search-worker provider call to the owning bot run's log, so those calls charge through the same dispatch path as the main loop. It is a no-op for a non-bot run. |
| Reconciliation | Recovers a durable `Usage` event that has no charge and preserves its source; a `'none'` row is never upgraded to a token charge. |
| Budget expiry | `PATCH /api/v1/bots/{id}` with a positive `temp_budget_extra` sets the next-local-midnight expiry; `0` clears both the extra and the expiry. `POST /temp-increase` is unchanged. |
| Routes | `GET /api/v1/bots/{id}/usage` adds `unmetered_calls` per day; `GET /api/v1/bots` adds `unmetered_today`. |
| Web | The shared budget editor and the Settings budget block show "N call(s) reported no usage today. They are recorded but cannot be charged." (the editor pluralizes "1 call" / "N calls"). |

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

These are the corrective line's final totals at M010's closure; the M007-specific
coverage is the test set named below.

### Tests added

Server accounting (`crates/eggui-server/src/bots/budget.rs`):
`a_usage_event_is_charged_with_its_exact_counters_and_key`,
`a_subcall_sink_appends_one_usage_event_and_charges_it_once`,
`a_call_without_provider_usage_is_recorded_as_unmetered_once`,
`main_subcall_and_coding_calls_charge_exactly_once_and_sum`,
`reconciliation_recovers_a_missing_subcall_charge_with_its_source` and
`a_charged_subcall_survives_a_restart_without_a_second_charge`.
Parent integrations: `a_bot_planner_call_is_charged_once_and_a_non_bot_run_is_unchanged`
(`deep_research.rs`) and `an_aspect_call_inside_a_bot_run_is_charged_exactly_once`
(`search_worker.rs`). Routes: `bot_payloads_report_unmetered_calls_today_and_per_day`,
`a_bot_run_through_the_live_drain_charges_one_unmetered_call`, and the PATCH
expiry assertions in `bot_budget_defaults_patch_bounds_and_temp_increase_expiry`
(set, clear, and `/temp-increase` unchanged). Store:
`uncharged_bot_usage_reports_the_event_source_and_keeps_none_none` and
`bot_usage_source_schema_30_upgrades_a_populated_schema_29_database`.
Web: the budget-menu case in `bots-sidebar.test.ts` and the Settings case in
`bots-settings.test.ts` for the unmetered sentence and its zero-case absence.

### Browser gates

`a provider that reports no usage is recorded as an unmetered call` binds a model,
sends one owner message through the fixture provider (which returns no usage),
polls `GET /api/v1/bots/{id}` until `unmetered_today > 0`, then asserts the
Settings row states "N call(s) reported no usage today" and "recorded but cannot
be charged".
Screenshot: `screenshots/10-bot-unmetered-calls.png`.

## Defects found and fixed

The browser gate found two defects that the server tests could not see:

- **A no-usage streamed call vanished from the ledger.** The streaming adapter
  emitted a `Usage` event only when the provider reported tokens, so a call that
  reported none produced no event at all and no charge row. It now emits exactly
  one `Usage` event per streamed call, with null token counters when the provider
  reports none (`crates/eggui-integrations/src/openai.rs`, `send_usage_once`), so
  the charge path sees the call and records it as `'none'`.
- **A new charge did not notify the workspace.** The Settings budget row stayed
  stale after the first call until a reload. The charge path now calls the
  workspace change signal when it records a new charge
  (`crates/eggui-server/src/bots/budget.rs`), so the sidebar and Settings refresh
  on their own.

## Requirements to evidence

| Acceptance criterion (§12) | Evidence |
|---|---|
| Every model call made for a bot is visible in `bot_usage_calls`. | `BotUsageSink` appends one `Usage` event per deep-research and search-worker call to the bot run's log; `a_subcall_sink_appends_one_usage_event_and_charges_it_once`, `a_bot_planner_call_is_charged_once_and_a_non_bot_run_is_unchanged` and `an_aspect_call_inside_a_bot_run_is_charged_exactly_once` assert one row per call. A subcall that completes after its run is terminal is the recorded exception below. |
| The sum of charged calls equals `usage_today`. | `main_subcall_and_coding_calls_charge_exactly_once_and_sum`; the day row is updated only when the call insert was new, so the day total is the sum of the distinct charged rows. |
| A deep-research call and a search-worker call inside a bot run are charged exactly once. | The two integration tests above, plus `a_charged_subcall_survives_a_restart_without_a_second_charge` for the replay case. |
| A call without provider usage is recorded and counted as unmetered instead of vanishing. | `a_call_without_provider_usage_is_recorded_as_unmetered_once` (one `'none'` row, zero tokens, replay does not duplicate), `a_bot_run_through_the_live_drain_charges_one_unmetered_call`, `bot_payloads_report_unmetered_calls_today_and_per_day`, and screenshot 10. |
| A restart and a replay never double-charge. | `a_usage_event_is_charged_with_its_exact_counters_and_key`, `a_charged_subcall_survives_a_restart_without_a_second_charge` and `reconciliation_recovers_a_missing_subcall_charge_with_its_source`; the `(run_id, call_index)` key is the durable event sequence, unchanged. |
| A temporary increase always expires at the next local midnight. | `bot_budget_defaults_patch_bounds_and_temp_increase_expiry` asserts PATCH sets `temp_budget_until_ms` to the next local midnight for a positive extra, PATCH `0` clears both, and `/temp-increase` keeps its behaviour. |

## Known limits and deviations

- A subcall that completes after its run is already terminal is logged and not
  charged. The run log is the ledger, and a terminal run no longer drains events.
- Provider error terminals do not synthesize a `Usage` event, so a call that
  failed before any usage arrived records nothing rather than a `'none'` row.
- The pre-existing
  `retrieval_p95_stays_below_five_ms_at_five_thousand_memories` benchmark is
  flaky under load; it is unrelated to this milestone and fails intermittently
  with or without it.
- The unmetered count is per day and per bot, not per run; the run log remains
  the reconcilable source when a count needs explaining.
