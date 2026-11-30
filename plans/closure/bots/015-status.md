# Bots M015 — closure record

Status: **closed.**

Implementation commit `e287668` on branch
`feat/reconcile-agent-web-memory-20261122`. Schema moved 54 → **56** (M015 adds 55; M016 adds 56 in the same
pass). No message is deleted or rewritten.

Plan: [Bots M015](../../implementation/bots/015-effective-context-and-background-dream-isolation.md).
Decision: [ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md)
(accepted 2026-11-29).

## Implementation scope

- Migration `0055_bot_dream_failure_and_context_measure.sql` adds
  `bots.dream_consecutive_failures` (non-negative), `bots.dream_paused_until_ms`,
  `bots.dream_notice_at_ms` and `runs.context_bytes`, all additive with defaults.
- `runs.context_bytes` records what a run actually sent, written in the provider
  loop before the 900 KiB non-bot guard. A failed oversized run keeps its number.
- `GET /api/v1/conversations/{id}/context` returns the effective measure:
  `measure` (`composed` for a bot, `assembled` otherwise), `source`, `bytes`,
  `cap_bytes`, summary version/watermark, live and archived counts, the
  background branch and its message count, and the dream failure state. It never
  rebuilds a prompt: it reads the last run on the branch.
- Wake and dream runs write to the deterministic background branch
  `<conversation>:background`, created with `INSERT OR IGNORE`. The brief and the
  answer live there; the owner selected branch, branch loaders and accounting
  never include it. `Store::begin_background_run` is the only writer path.
- Dream scheduling pre-checks the provider connection, the failure pause and the
  backoff instant. A dream that cannot start is never enqueued: no message, no
  wake cap and no failure count. A dream that started and failed increments the
  counter and waits 5 m, 15 m, 1 h, 6 h inside the wake settlement transaction;
  five consecutive failures pause dreaming and write exactly one notice. A model
  binding change resets the episode.
- The web composer reads the server measure instead of stored bytes, removes the
  230,400-token warning, keeps send unblocked, and the Context panel shows the
  measure, summary/archive state, background count and dream state.

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | A ≥1.9 MB stored bot branch shows an effective measure ≤96 KiB and sends | `tests::the_context_route_reports_the_effective_measure_and_the_archive_state` (composed 42,000 B, cap 98,304 B); existing `tests::an_owner_turn_sends_the_composed_chat_context_not_the_full_branch`; `web/src/lib/components/chat/composer-context.test.ts` |
| 2 | A wake/dream adds no message to the owner branch; the brief and answer are on the background branch | `bots::wakes::tests::a_due_wake_starts_one_run_with_the_bot_model_binding` asserts the brief on the background branch and no brief in the owner branch; `Store::background_branch` / `ensure_background_branch` |
| 3 | Invalid connection: at most five attempts on 5 m/15 m/1 h/6 h, then one pause notice; no transcript from a non-started dream | `bots::dream::tests::a_failed_dream_backs_off_and_pauses_with_one_notice_until_rebound`; `bots::dream::tests::a_dream_is_not_enqueued_for_a_bot_that_could_only_skip_it` (dangling connection) |
| 4 | Wake lease, one-open-wake, daily cap and budget tests stay green | Full server suite: 936 passed, 5 ignored |
| 5 | Core, store, server, Clippy, rustfmt, web check/build/test and the browser specs | See Gates below |

## Gates

```sh
cargo test --offline -p eggui-core -- --test-threads=1        # 23 passed
cargo test --offline -p eggui-store -- --test-threads=1       # 298 passed
cargo test --offline -p eggui-server --bin eggui -- --test-threads=1  # 936 passed, 5 ignored
cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings  # clean
cargo fmt --all -- --check                                    # clean
npm --prefix web run check                                    # 0 errors, 0 warnings
npm --prefix web run build                                    # passed
npm --prefix web run test                                     # 104 files, 1,053 tests
```

Browser: `web/e2e/bots.spec.ts` and `web/e2e/bot-memory-line.spec.ts` on a fresh
test-fixtures server and data directory: **17 passed** (3.9 min). The run also
exposed and verified one boundary the isolation created: a dream resolves its
proposal quote against the owner's conversation, not the server-authored
background brief (`evidence_branch_id`). Screenshots were regenerated and
reverted, never committed.

## Live data

Before: the `twentyracoons` conversation held 349 messages and 1,904,598 bytes,
of which 341 were wake briefs; 338 of 344 dream wakes failed with
`invalid_connection` every five minutes. The migration is additive, so the first
maintenance pass under the new build stops new briefs entering the owner branch
and backs off the failures. The live database was inspected read-only; it was
not migrated or rewritten during this pass.

## Known limits

- Historical wake briefs and dream answers already in an owner branch stay there
  until the next qualifying compaction archives the prefix (Bots M016, in the
  same pass). No historical message is rewritten.
- The model-assisted handoff is deferred to Bots M016's recorded limit; this plan
  adds no model call. Follow-up: [Bots M019](../../implementation/bots/019-metered-model-assisted-summary.md)
  owns the metered call and [Local Ops M002](../../implementation/local-ops/002-portable-format-11-summaries-and-archive.md)
  owns format 11; see [the 2026-11-30 remediation note](../../research/2026-11-30-known-limit-remediation.md).
- The composer no longer derives a token budget at all; `contextTokens` and
  `contextTokenLimit` remain internal conversions of the server measure.

## Recommendation

`closed`. No failed gate. The one pre-existing load-sensitive browser case
(`bots.spec.ts:372`, assistant reply streaming) is recorded in the browser
section when it recurs.