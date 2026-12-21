# Bots M023 — closure record

Status: **closed**, with the induced live failure not run and stated below.

Implementation commit `1e9cf0e`, merged into `b02374e` on branch
`feat/reconcile-agent-web-memory-20261122`. Schema advanced from 56 to **60** in
the same wave; migration 60 is additive. Local commits only, nothing pushed.

Plan: [Bots M023](../../implementation/bots/023-wake-supervision-and-failure-legibility.md).
Decision: [ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md),
accepted 2026-11-30 by owner direction.

> **Reconciled 2026-12-21.** Merge `59706e9` combined this line with
> [Agents 004](../../implementation/agents/004-long-horizon-continuity-and-wake-resilience.md)
> and [Agents 005](../../implementation/agents/005-agents-003-004-audit-corrective.md).
> The live policy is four automatic retries with 60 s, 5 min, 30 min and 2 h
> backoff, re-derived by `continuity::BOT_WAKE_MAX_RETRIES` and
> `continuity::BOT_WAKE_RETRY_BACKOFF_MS`. That policy supersedes this record's
> original five-retry, 60 s-doubling-to-30-min policy. The corrective record is
> [Bots M031](../../implementation/bots/031-wake-retry-policy-reconciliation.md).

## Implementation scope

- Migration 60 adds `bots.wake_consecutive_failures` (non-negative, default 0),
  `bots.wake_paused_until_ms` and `bots.wake_notice_at_ms`, mirroring the dream
  columns of migration 55 (`crates/eggui-store/migrations/0060_bot_wake_supervision.sql`).
- The retryable vocabulary is one pure policy module
  (`crates/eggui-store/src/bot_wake_retry.rs`): `retryable_wake_error` returns
  `Option<bool>` so an unknown code is explicitly not retryable and stays
  distinguishable. The reconciled backoff is single-sourced in
  `crates/eggui-store/src/continuity.rs`: `BOT_WAKE_MAX_RETRIES = 4` and
  `BOT_WAKE_RETRY_BACKOFF_MS = [60_000, 300_000, 1_800_000, 7_200_000]`.
  `bot_wake_retry` re-derives the cap from `continuity::BOT_WAKE_MAX_RETRIES`;
  the superseded 60 s-doubling-to-30-min helper was removed by
  [Bots M031](../../implementation/bots/031-wake-retry-policy-reconciliation.md).
- The retry decision runs inside the existing fenced settlement transaction,
  `schedule_automatic_wake_retry`, so the counter increment, the successor wake
  row and the terminal state commit together. The single-open-wake index is never
  violated: a successor is created only after the previous wake is terminal.
- A success resets the counter and the notice fence; a non-retryable code and an
  owner cancellation reset neither.
- Crossing the cap pauses the wake line, writes exactly one fenced owner notice and
  schedules nothing further.
- An owner message still settles the queued wake as `cancelled`/`owner` and now also
  creates a successor for the work it displaced, with an `owner-rearmed:` reason.
  `an_owner_start_binds_the_model_and_cancels_the_queued_wake` in
  `crates/eggui-server/src/bots/mod.rs` keeps its meaning and asserts the successor.
- `maintain` schedules one stall wake for an `active` bot with live delegated work
  and no open wake, reusing the existing `task` trigger and a `stall:` reason, with a
  durable episode guard and no new column
  (`maintain_enqueues_one_wake_for_live_delegated_work_without_an_open_wake` in
  `crates/eggui-server/src/bots/mod.rs`; `enqueue_stalled_bot_wake` in the store).
- Legibility: the wake panel shows the retry failure count, the next retry instant,
  the error code and a 180-character bounded detail
  (`web/src/lib/components/bots/BotWakePanel.svelte`), and settlement emits one
  `warn` line through `warn_bot_wake_failure` carrying the wake id, run id, code
  and the bounded detail in `crates/eggui-server/src/bots/wakes.rs`.

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | A retryable wake failure schedules a successor at the backoff instant and increments the counter. | `retryable_wake_failures_schedule_backoff_and_success_resets_the_episode` asserts four successive scheduled instants (60 s, 5 min, 30 min and 2 h) against `continuity::retry_delay_ms` in a bounded settlement window, plus the incremented counter. |
| 2 | A success resets the counter and the notice fence. | Same test; the reset is the second half of its assertion set. |
| 3 | Crossing the retry cap pauses the bot and writes exactly one owner notice. | `retry_cap_pauses_the_bot_and_writes_one_owner_notice`. |
| 4 | An owner cancellation is not retried, and the work it displaced is re-armed. | `an_owner_start_binds_the_model_and_cancels_the_queued_wake` asserts the settled `cancelled`/`owner` wake plus exactly one `queued` successor with an `owner-rearmed:` reason. |
| 5 | An `active` bot with live work and no open wake receives exactly one wake, and a second tick adds none. | `maintain_enqueues_one_wake_for_live_delegated_work_without_an_open_wake`, whose second tick asserts one wake. |
| 6 | The activity surface shows the last failure code, a bounded detail, the next retry and the attempt count. | `web/src/lib/components/bots/bot-wake-panel.test.ts` cases `renders the retry failure count and next retry instant` and `explains when the retry cap has paused the bot`; the error-code row is rendered per wake row. 112 tests across 9 files pass. |
| 7 | The integration validation detail reaches the default log with the wake id. | `terminal_events_settle_the_wake_exactly_once` drives a failed event through `append_terminal` and asserts the emitted warning carries wake id, run id, code and exactly the 180-character bound; the helper is `warn_bot_wake_failure`. |
| 8 | The full gate set is green and migration 60 rewrites no row. | Focused gates below; `schema_sixty_adds_wake_retry_defaults_without_rewriting_existing_bots`; live-data copy rehearsal below. |

## Gates

Run by the parent on the implementation tree at `1e9cf0e`, which is the tree merged
as `b02374e`. Baseline on the parent tree before any change is in parentheses.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Clean. |
| `cargo clippy -p eggui-store -p eggui-server -p eggui-integrations --all-targets -- -D warnings` | Clean. |
| `cargo test -p eggui-store --lib -- --test-threads=1` | 310 passed, 0 failed (baseline 305). |
| `cargo test -p eggui-server bots:: -- --test-threads=1` | 175 passed, 0 failed. |
| `npx vitest run src/lib/components/bots` (Node 22) | 9 files, 112 tests passed. |
| `npm --prefix web run check` | 0 errors, 0 warnings. |

The whole `eggui-server` suite was not run against this worktree in isolation. It is
run on the integrated tree instead: 975 passed, 5 ignored, 0 failed. The worktree
numbers above exclude the A009 tests, so they are lower than the merged count.

Node 22 is required for the web suite on this machine: `jsdom@30` pulls
`undici@8`, which fails under the default Node 20 with
`Cannot read properties of undefined (reading 'bind')`. Pre-existing environment
fault, not a change from this plan.

## Migration rehearsal on real data

On a copy of the live database at `/tmp/a009-rehearsal/eggui.sqlite3`, the live
file was never opened for writing. Before: schema 56 and one bot. After applying
migrations 0057-0060 in order: `user_version = 60`, the same bot row, and
`wake_consecutive_failures = 0` with both new instants null. `PRAGMA
integrity_check` reports `ok`.

## Deviations recorded

- **2026-12-21 policy supersession:** the four-attempt/60 s/5 min/30 min/2 h
  policy from Agents 004/005 superseded this record's original five-retry,
  60 s-doubling-to-30-min policy in merge `59706e9`. [Bots M031](../../implementation/bots/031-wake-retry-policy-reconciliation.md)
  removes the dead M023 helper and pins the reconciled schedule in the settlement
  and continuity tests. The historical gates below predate that merge.
- The retry decision lives in the store settlement transaction rather than in
  `finish_for_run`. `finish_for_run` remains the entry point and now also emits the
  warning; the decision moved to where the lease fence and the terminal state
  already commit atomically, which removes the crash window the plan's WP6 stall
  detector would otherwise have to repair.
- `eggui-integrations` has no direct `tracing` dependency, so the validation detail
  is logged at `warn` in the server settlement path, which is the first place that
  knows both the detail and the wake id. No dependency was added.
- The attempt count shown to the owner is `wake_consecutive_failures`, the retry
  episode counter, not the per-row `attempts` claim count. The label reads
  `Wake retry failures`, so the two are not conflated in the UI.
- Existing tests changed deliberately: the restart test now expects the interrupted
  retry successor, and the owner-cancel test now expects the re-armed successor.
  Neither assertion was deleted.
- The focused `bots::` gate was not sufficient for a change that widens a DTO.
  Migration 60 added three bot columns, and
  `client_api_group_wire_goldens_match_current_handler_json` in
  `crates/eggui-server/src/main.rs` compares the `/api/v1/bots` handler JSON against
  a golden that lives outside the `bots::` module, so a focused run could not see
  it. The integrated suite failed on exactly that test; commit `acd31fa` carries the
  three fields into the golden. The gate list in this plan is the reason it was
  missed, and that is recorded rather than the gate being described as green on the
  first try.

## Measured limits

- **The induced live provider failure was not run.** The plan asks for one failed
  wake, its successor, the pause and the single notice against a deliberately broken
  binding on the dev instance. The dev instance and the live database were left
  untouched, so acceptance item 7 is proven by the log-capture test only. It is not
  claimed as observed against a real provider failure.
- `invalid_connection` remains a class, not a diagnosed cause. Retrying it is a
  bounded response to a code we cannot classify, and the plan's non-goal stands: no
  provider failover, no credential repair.
- A stall wake is created at most once per episode by a durable reason match, not by
  a stored episode id. Two servers running against one database are unsupported
  anyway, and the single-open-wake index still makes a duplicate fail loudly.

## Recommendation

`closed`. Every acceptance item has an executable test, the focused gate set is green
on the merged tree, and migration 60 was rehearsed on a copy of real data with no
row rewritten. The induced live failure remains unrun and is stated rather than
waived.
