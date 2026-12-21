# Bots M031 — closure record

Status: **closed** (2026-12-21).

Implementation commit `5d9039d` on branch `reconcile/space-main-20261220`,
pushed to `origin/reconcile/space-main-20261220` after the owner's request.
The implementation base is `59706e9aed00231bea091aebf56e5c99da559f5a` in the
main-line worktree
`.worktrees/feat-auto-20261217-5706c8ba/.worktrees/reconcile-space-main-20261220`.
Schema stays 78, export format 13, `MEMORY_RETRIEVAL_VERSION = 4` and Rust MSRV
1.89.0. No migration, API, export-format or web file changed.

Plan: [Bots M031](../../implementation/bots/031-wake-retry-policy-reconciliation.md).
Corrected record: [Bots M023 closure](023-status.md) and [Bots M023 plan](../../implementation/bots/023-wake-supervision-and-failure-legibility.md).

## Changes

- `crates/eggui-store/src/continuity.rs:7-8` is the one policy source:
  `BOT_WAKE_MAX_RETRIES = 4` and
  `BOT_WAKE_RETRY_BACKOFF_MS = [60_000, 300_000, 1_800_000, 7_200_000]`.
- `crates/eggui-store/src/bot_wake_retry.rs:7` re-derives
  `BOT_WAKE_MAX_AUTOMATIC_RETRIES` from `continuity::BOT_WAKE_MAX_RETRIES`;
  the file keeps only `retryable_wake_error` and its table test. The superseded
  base/ceiling constants, old `retry_delay_ms` helper, dead-code allowances and
  doubling unit test are gone.
- `crates/eggui-store/src/lib.rs:40547` pins failures 1 through 4 with the
  delays from `continuity::retry_delay_ms` and asserts each successor falls in
  `[before + delay, after + delay]`, then resets the counter on success.
  `crates/eggui-store/src/lib.rs:40657` loops through
  `BOT_WAKE_MAX_AUTOMATIC_RETRIES + 1`, uses the same bounded window for each
  permitted retry, and asserts the fifth failure pauses the bot with one owner
  notice and no open wake.
- `crates/eggui-store/src/continuity.rs:628` asserts attempts 0, 1, 2, 3, 4 and
  5 (0, 60 s, 5 min, 30 min, 2 h, 0).
- Bots M023 records are reconciled in
  `plans/closure/bots/023-status.md`, the
  [Bots M023 plan](../../implementation/bots/023-wake-supervision-and-failure-legibility.md),
  `plans/registry.md`, `plans/subsystems/bots-roadmap.md` and
  `architecture/agents.md`. No M023 record still says five automatic retries,
  a 30-minute ceiling or a 60-second doubling backoff.

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | One retry policy exists: `continuity.rs` defines the cap and schedule; `bot_wake_retry.rs` only classifies codes and re-derives the cap. | `crates/eggui-store/src/continuity.rs:7-8`; `crates/eggui-store/src/bot_wake_retry.rs:7`; no dead-code allowance and no second delay implementation remain. |
| 2 | Settlement tests assert the four delays (60 s, 5 min, 30 min, 2 h) and the pause after the fourth retry, for failures 1 through 5. | `retryable_wake_failures_schedule_backoff_and_success_resets_the_episode` (`crates/eggui-store/src/lib.rs:40547`); `retry_cap_pauses_the_bot_and_writes_one_owner_notice` (`crates/eggui-store/src/lib.rs:40657`); `wake_retry_helpers_classify_and_bound_reasons` (`crates/eggui-store/src/continuity.rs:628`). |
| 3 | The Bots M023 closure record, plan, registry row, roadmap and `architecture/agents.md` agree with the live policy. | The five records linked under **Changes**; a stale-policy grep for five retries, the 30-minute ceiling and 60-second doubling returned no matches. |
| 4 | The focused and broad gates pass on the final tree. | Exact commands and results below. |
| 5 | No schema, migration, API, export-format or web change is introduced. | Only the store policy/test files and documentation changed; no web gate is required. |

## Gates

Run on the working tree above with Node not required.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Clean (exit 0). |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Clean (exit 0). |
| `cargo test --locked -p eggui-store --lib -- --test-threads=1 bot_wake_retry::tests` | 1 passed, 0 failed, 451 filtered out. |
| `cargo test --locked -p eggui-store --lib -- --test-threads=1 retryable_wake_failures_schedule_backoff_and_success_resets_the_episode` | 1 passed, 0 failed. |
| `cargo test --locked -p eggui-store --lib -- --test-threads=1 retry_cap_pauses_the_bot_and_writes_one_owner_notice` | 1 passed, 0 failed. |
| `cargo test --locked -p eggui-store --lib -- --test-threads=1 continuity::tests::wake_retry_helpers_classify_and_bound_reasons` | 1 passed, 0 failed. |
| `cargo test --locked -p eggui-store -- --test-threads=1` | 472 passed, 0 failed, 0 ignored across 4 binaries (452 lib + 11 + 9 + 0 doc). |
| `cargo test --workspace --all-targets --locked -- --test-threads=1` | 2,259 passed, 0 failed, 13 ignored across 10 binaries; exit 0. |
| `git diff --check` | Clean (exit 0). |

The workspace passed count is one below the pre-plan 2,260 because the superseded
`retry_delay_doubles_and_saturates_at_thirty_minutes` unit test was removed by
WP1; the focused coverage was replaced by the reconciled settlement and
continuity assertions above.

## Limits

- The owner requested the commit and push after implementation passed; no CI
  completion was awaited.
- No schema migration, live server, data directory, browser gate or web unit gate
  was used; the plan changes no web file.
