# Bots M007 — Metering completeness: every model call on a bot's behalf is charged

Status: **closed**, 2026-11-14 — see [the closure record](../../closure/bots/007-status.md). Corrective pass for the metering residual recorded in
[the M002 closure record](../../closure/bots/002-status.md) (deep-research and
search-worker calls are not charged) and the temporary-increase expiry gap
recorded in the same record.

Repository baseline: `1ddadd3` with the uncommitted Bots M001–M004 working tree
(schemas 26–29). Preserve all of it; this plan is additive. The four closure
records stay as written except for the corrections this plan makes explicit.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md). Applicable ADRs:
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md) (the action budget
this plan's accounting feeds). Process: [planning process](../../003-planning-process.md) §5.

Primary class: correctness fix with accounting-integrity invariants.

## 1. Objective

Make the bot's token budget a complete ledger: every provider call made on
behalf of a bot run — the main loop, tool subcalls, coding turns, deep-research
planners/verifiers/synthesizers, and search-worker aspects — is charged exactly
once, and a call whose provider reports no usage is recorded as an unmetered
call rather than disappearing. Close the temporary-increase expiry gap so a
budget can never be widened permanently by accident.

## 2. Readiness and dependencies

HARD: Bots M002 closed (schema 27, `bot_usage_calls`/`bot_usage_days`,
`charge_usage_event`, reconciliation) and Bots M004 closed (the coding Usage
event and the wake path).

INTERFACE: `bots/budget.rs:207` `charge_usage_event` and `:234`
`reconcile_bot_charges`; the dispatch charge context
(`crates/eggui-server/src/main.rs:10396` region) and the pre-call check
(`:11114` region); `bounded_generation.rs:212,277`;
`deep_research.rs:833,1071`; `search_worker.rs:2824`; `coding/host.rs`
`TurnUsage`; `bots/mod.rs:207–255` (PATCH budget fields) and the
`/temp-increase` route; `web/src/lib/components/bots/BotBudgetEditor.svelte`.

SOFT: M009 (wake leases) shares the run event log but does not change the charge
key. M005 consumes the action budget this accounting enables.

OPERATIONAL: a fixture provider that reports usage on the main call but omits it
on a subcall; a fixture deep-research bundle; a bot with a small daily budget.

## 3. Inspected current-state evidence

- The charge key is `(run_id, call_index)` where `call_index` is the durable
  run-event sequence of the Usage event (`bots/budget.rs:207`), and the day row
  is updated only when the call row was new. Replay and restart are already
  exact; the key does not need to change.
- The dispatch loop charges every Usage event appended to the bot run's log and
  performs the pre-call budget check there. That covers main-loop calls, tool
  subcalls that drain through the provider, and coding turns (which append one
  Usage event from `TurnUsage`).
- Deep research emits `GenerationEventKind::Usage` at `deep_research.rs:833` and
  `:1071`, and the search worker at `search_worker.rs:2824`, but those events go
  to the bundle/worker stream, not the bot run's event log, so the bot is never
  charged for them. This is the residual named in the M002 closure record.
- `bounded_generation.rs:212,277` collects usage for bounded text calls; a call
  whose provider omits `usage` yields `None` and today produces no charge and no
  record at all, so the residual is invisible.
- `PATCH /api/v1/bots/{id}` accepts `temp_budget_extra` (`bots/mod.rs:207`) and
  stores it without touching `temp_budget_until_ms` (`:248`). Only
  `POST /temp-increase` sets the expiry, so a PATCH can grant a permanent extra.
- `bot_usage_calls` has `input_tokens`, `output_tokens`, `cached_tokens` and no
  provenance column; the web budget editor shows usage and allowance but has no
  unmetered count.

## 4. Invariants and non-goals

Invariants: every provider call made on behalf of a bot run writes exactly one
charge keyed `(run_id, call_index)`; a call is charged from its own reported
usage, never estimated; a call with no reported usage is recorded with zero
tokens and `usage_source = 'none'` and counts as unmetered; cached tokens are
recorded but never charged; the sum of charged calls for a day equals
`usage_today`; a replay, retry or restart never double-charges; a bot run can
never spend tokens off-ledger; the temporary extra always carries an expiry.

Non-goals: a currency price table; per-tool-call budgets (M005's action budget
is separate); estimating tokens locally when the provider reports nothing;
charging non-bot conversations; provider-side rate limiting; re-scoring
historical days.

## 5. Expected changes

Storage (schema 30):

```sql
ALTER TABLE bot_usage_calls ADD COLUMN usage_source TEXT NOT NULL DEFAULT 'provider'
  CHECK(usage_source IN ('provider','none'));
CREATE INDEX bot_usage_calls_bot_source ON bot_usage_calls(bot_id, day, usage_source);
```

Server:

- A `BotUsageSink` passed into deep research and the search worker when the
  parent run belongs to a bot. Each subcall appends one Usage event to the bot
  run's event log (the same append path the dispatch loop uses) so the existing
  charge key stays exact. The sink carries `run_id` and is a no-op for non-bot
  runs.
- `charge_usage_event` records `usage_source = 'provider'` when either token
  count is present and `'none'` when both are absent; a `'none'` row is inserted
  once per `(run_id, call_index)` and charges zero.
- `GET /api/v1/bots/{id}/usage` returns `unmetered_calls` per day and
  `GET /api/v1/bots` carries `unmetered_today`.
- `PATCH /api/v1/bots/{id}` sets `temp_budget_until_ms` to the next local
  midnight whenever `temp_budget_extra` is patched to a positive value, and
  clears both when patched to zero. `POST /temp-increase` keeps its behaviour.
- Reconciliation extends to `usage_source`: a durable Usage event without a
  charge row is recovered with its source; a `'none'` charge is never turned
  into a token charge.

Web:

- The shared budget editor shows "N calls reported no usage today" when
  `unmetered_today > 0`, with a one-line explanation that they are recorded but
  cannot be charged.
- The Settings budget block shows the same number next to today's usage.

## 6. Ordered work packages

- WP1 — Schema 30 and the `usage_source` write path; unit tests for the charge
  key with and without usage.
- WP2 — `BotUsageSink` plumbing into deep research and the search worker, with
  the parent run's event log as the ledger; a no-op for ordinary chats.
- WP3 — Reconciliation extension and the per-day unmetered count.
- WP4 — Temporary-increase expiry on PATCH, with the zero case.
- WP5 — Routes and payloads (`unmetered_today`, `unmetered_calls`).
- WP6 — Web budget editor and Settings copy.
- WP7 — Docs and closure evidence.

## 7. Crash, cancel, error and concurrency semantics

A crash between a subcall's Usage event and its charge loses at most that call;
reconciliation recovers it from the run log. Two subcalls cannot share a
`call_index`: the run-event sequence is assigned by the append path under the
run's single writer. A cancelled deep-research run charges the calls it made and
records nothing for the calls it never started. A `'none'` charge is idempotent
and never upgraded by a later replay. A concurrent PATCH and `/temp-increase`
are last-write-wins on both the extra and the expiry; the expiry is always
non-null when the extra is positive.

## 8. Migration and compatibility

Schema 30 is additive; existing `bot_usage_calls` rows default to `'provider'`,
which is correct for every call charged before this plan (they all came from
provider-reported Usage events). No route changes shape for existing clients; the
new fields are additive. No change to the coding image, the host protocol or the
wake queue.

## 9. Focused tests

- A deep-research planner call inside a bot run is charged once with the
  reported tokens; a non-bot run is unchanged.
- A search-worker aspect call is charged once.
- A provider call with no `usage` writes one `'none'` row, charges zero, and
  increments `unmetered_today`; a replay does not duplicate it.
- Three calls (main, subcall, coding) charge exactly once each and
  `usage_today` equals their sum.
- Reconciliation recovers a subcall's missing charge from the run log and
  preserves its source.
- PATCH `temp_budget_extra` sets the next-local-midnight expiry; PATCH `0`
  clears the extra and the expiry; `/temp-increase` is unchanged.
- The web budget editor renders the unmetered count and hides it at zero.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`npm --prefix web run check`; `npm --prefix web run test`; `npm --prefix web run
build`; the bots browser gate for the budget editor. Restart evidence: a charged
subcall survives a restart and is not re-charged.

## 11. Documentation

`architecture/bots.md` gains the complete-ledger rule, the `usage_source`
taxonomy and the unmetered count; the M002 closure record gains a correction note
that its deep-research residual is closed by this plan; the roadmap and registry
are updated.

## 12. Acceptance criteria

Every model call made for a bot is visible in `bot_usage_calls`; the sum of
charged calls equals `usage_today`; a deep-research call and a search-worker call
inside a bot run are charged exactly once; a call without provider usage is
recorded and counted as unmetered instead of vanishing; a restart and a replay
never double-charge; a temporary increase always expires at the next local
midnight.

## 13. Stop conditions

Stop for a call that can spend tokens without a charge row, a double charge
across restart, an estimate that is charged as if reported, an unmetered count
that cannot be reconciled to the run log, or scope drift into currency pricing or
per-tool budgets.

## 14. Closure and handoff

Closure requires `plans/closure/bots/007-status.md` with a requirements-to-evidence
matrix, exact commands and results, a restart/replay evidence pair, a browser
capture of the unmetered count, and known risks. Then update the roadmap, the
registry and the M002 closure correction note, and inspect M008 for readiness.
