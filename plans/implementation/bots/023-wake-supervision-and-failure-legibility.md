# Bots M023 — Wake supervision and failure legibility

Status: **ready** (2026-11-30). SQL migration 60, additive.

> **Reconciliation note (2026-12-21):** WP3's backoff and cap were superseded by
> [Agents 004](../agents/004-long-horizon-continuity-and-wake-resilience.md) and
> [Agents 005](../agents/005-agents-003-004-audit-corrective.md) in merge
> `59706e9`: four automatic retries with 60 s, 5 min, 30 min and 2 h backoff.
> The original text below is preserved as written; see
> [Bots M031](031-wake-retry-policy-reconciliation.md).

The steering plan [Bots M022](022-orchestrator-steering.md) assumes a pending line
survives an owner interruption and that a failed wake is noticed. Neither is true
today, so this plan is the mechanical half. Its only hard dependency was
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md)
acceptance, recorded on 2026-11-30, and it changes no delegation contract, so it is
ready to implement on its own.
Primary class: bots, reliability.
Owner surface: Bots (wake panel and activity), Autonomy (stalled items).
Refs: [bots roadmap](../../subsystems/bots-roadmap.md),
[Bots M003](003-autonomous-wakes-and-continuation.md),
[Bots M009](009-dream-cadence-and-wake-leases.md),
[Bots M012](012-continuity-durability-and-wake-recall.md),
[Bots M015](015-effective-context-and-background-dream-isolation.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md),
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md).

## 1. Repository baseline

- HEAD 84c945d, schema 56, clean tree.
- `finish_for_run` (`crates/eggui-server/src/bots/wakes.rs:125-190`) settles the
  wake a terminal run belongs to. On failure it stores `error_code` and a
  500-character `error_message`. It schedules nothing.
- `bot_wakes` already carries `state`, `attempts`, `error_code`, `error_message`,
  a lease token and a `productive` flag; a failed wake is a terminal row with no
  successor.
- `next_wake_at_ms` on the bot is display-only (migration 0028); nothing reads it to
  decide whether work will resume.
- The dream path already has the shape this plan needs: `dream_consecutive_failures`,
  `dream_paused_until_ms` and `dream_notice_at_ms` on `bots`
  (`crates/eggui-store/migrations/0055_bot_dream_failure_and_context_measure.sql:12-15`),
  a backoff, and one owner notice per pause episode. The generic wake path has none
  of it.
- `bots/mod.rs:46-68` runs the periodic `maintain` pass: an approval scrub, the
  wake watchdog, compaction, dream scheduling, checks and memory maintenance. None
  of them starts a work wake, and `reconcile` states the same rule for itself
  (`wakes.rs:190` onward).
- An owner message settles the wake it preempts as `cancelled` with
  `error_code=owner`; the pinned test is
  `crates/eggui-server/src/bots/mod.rs:3529-3532`.
- `invalid_connection` is `ProviderError::InvalidProfile`
  (`crates/eggui-integrations/src/openai.rs:161`), a class raised by many
  client-side validations in one place (`:1009-1063`). It does not identify one
  cause, and nothing on the wake row records which validation fired.
- Live evidence from the 2026-11-30 review: a timer wake failed
  `invalid_connection` with zero tokens, no successor wake was created, and the bot
  was dormant for more than eleven hours with zero queued wakes and a null
  `next_wake_at_ms` while still `active`. The 2026-11-29 pass had already recorded
  338 of 344 dream wakes failing the same way at a five-minute cadence with no
  backoff.
- Server logging is configured through `EnvFilter` (`crates/eggui-server/src/main.rs:731-733`),
  so an integration-level failure detail is available at debug and is not part of
  the default output.

## 2. Objective

A failed wake must not end a line of work silently. The harness records why it
failed, retries with a bounded backoff, notifies the owner once per episode, and
re-arms work that an owner interruption displaced. A bot that is `active` with
live items always has a pending wake or a recorded reason why it does not.

## 3. Readiness and dependencies

- **Hard:** ADR-0036 acceptance, met on 2026-11-30. It was required because this
  plan ships alongside a change that increases delegation volume.
- **Interface:** `bot_wakes` rows and their settlement, the `bots` row, the
  `maintain` pass, the wake scheduler, the bots activity surface, and the provider
  error class.
- **Soft:** [Bots M022](022-orchestrator-steering.md) for the team block that shows
  a stalled line.
- **Operational:** a live observation window with a deliberately failed provider
  binding, so the retry and the notice are exercised against a real failure and not
  only a fixture.

## 4. Inspected current-state evidence

- The settlement path is the single place every terminal run reaches, including the
  owner cancel route, so a retry decision belongs there and needs no second hook.
- `attempts` on the wake row already counts claims, so a backoff can reuse it
  rather than adding a counter per wake.
- The dream columns are the exact precedent: per-bot consecutive failures, a
  paused-until instant and a notice fence. Mirroring them keeps one mental model.
- The wake scheduler admits at most one open wake per bot through the unique index
  `bot_wakes_one_open`, so a retry must be a new row created after the settlement,
  never a mutation that would collide.
- `productive` distinguishes a wake that did work from one that did not, which is
  the signal a stall detector needs to avoid retrying a genuinely idle bot.
- A provider failure returns zero tokens, so a retry costs nothing until the
  provider is reachable; the backoff is therefore a correctness measure, not a cost
  measure.

## 5. Invariants

- At most one open wake per bot, enforced by the existing unique index; a retry is
  created only after the previous wake is terminal.
- A retry never duplicates work: it carries the same trigger and reason, and the
  reason states that it is a retry with its attempt number.
- Backoff is bounded and monotonic: a fixed base, exponential growth and a ceiling,
  with a cap on consecutive automatic retries before the bot pauses and the owner is
  told once.
- An owner cancellation is not a failure and is never retried automatically.
- A bot in `paused`, `retired`, `archived` or over budget is never retried.
- The owner notice is fenced per episode, exactly as the dream notice is.
- Nothing here deletes a wake, a message or an item.
- No new provider call is made to diagnose a failure.

## 6. Non-goals

- No provider failover, no model substitution, no credential repair.
- No new wake trigger value.
- No change to dream cadence or to the dream backoff.
- No change to the wake lease or the watchdog.
- No claim that `invalid_connection` identifies a specific validation; this plan
  records and classifies, it does not re-diagnose.

## 7. Expected changes

**Storage.** Migration 60 adds `bots.wake_consecutive_failures INTEGER NOT NULL
DEFAULT 0 CHECK >= 0`, `bots.wake_paused_until_ms INTEGER` and
`bots.wake_notice_at_ms INTEGER`, mirroring the dream columns.

**Settlement.** `finish_for_run` gains a retry decision: on a retryable failure it
increments the counter and schedules a successor wake at the backoff instant; on a
success it resets the counter and the notice fence; on an owner cancellation it
does neither.

**Re-arm on preemption.** When an owner message settles a work wake as
`error_code=owner`, the work the wake carried is re-armed as a successor wake
rather than dropped.

**Stall detection.** `maintain` schedules a wake for an `active` bot that has a
live or queued item and no open wake and no pending retry, at most once per stall
episode.

**Legibility.** The activity surface shows the last failure code, a bounded detail,
the next retry instant and the attempt count; the integration boundary records its
validation detail at warn level with the wake id so the default log carries it.

## 8. Work packages

**WP1 — Schema 60 and the bot fields.** Add the three columns with the same checks
as the dream columns, extend the bot row mapper and the accessor. *Verifiable when:*
a migration test shows every pre-existing bot at zero failures and null instants.

**WP2 — Retryable classification.** Define which terminal codes are retryable and
which are not, over the real vocabulary in `ProviderError::code`
(`crates/eggui-integrations/src/openai.rs:159-174`): retryable are
`invalid_connection`, `provider_rate_limited`, `provider_timeout`,
`provider_unreachable`, `provider_error`, `provider_malformed_response` and the
server-side `interrupted`; not retryable are `owner`, `cancelled`,
`budget_exhausted`, `dream_budget_exhausted`, `missing_secret`,
`provider_unauthorized`, `provider_forbidden` and `provider_response_too_large`.
`invalid_connection` is retryable only because it is the class the live bot died on
and its cause is not distinguishable at the wake row; the retry is capped and ends
in one owner notice, which is the honest response to a class we cannot classify.
*Verifiable when:* a table-driven test pins every code in the vocabulary to one
decision and fails on an unknown code.

**WP3 — Backoff and successor wake.** Implement the schedule at settlement and the
counter reset on success. *Verifiable when:* a test fails a wake three times and
asserts the three scheduled instants, the ceiling, and the counter reset after a
success.

**WP4 — Pause and one notice.** After the retry cap, pause the bot with a reason,
write one owner notice, and stop scheduling. *Verifiable when:* a test crosses the
cap and asserts one notice, the paused state and no further wake.

**WP5 — Re-arm on owner preemption.** Settle the preempted wake as cancelled with
`error_code=owner` and create a successor for the work it carried, preserving the
existing cancellation semantics. *Verifiable when:* the pinned test at
`crates/eggui-server/src/bots/mod.rs:3529-3532` still passes and a new test asserts
the successor wake.

**WP6 — Stall detection in maintain.** Add the `active`-with-work-and-no-open-wake
case with an idempotent episode guard. *Verifiable when:* a test with a live item
and no wake schedules exactly one, and a second tick schedules none.

**WP7 — Failure legibility.** Extend the activity surface and the wake panel with
code, bounded detail, next retry and attempts; raise the integration validation
detail to warn with the wake id. *Verifiable when:* a web test renders the four
facts and a log assertion catches the warn line.

## 9. Crash, cancel, error and concurrency semantics

- A crash between settlement and successor creation is repaired by the `maintain`
  stall detector, which is why WP6 is not optional.
- Two servers are not supported, but the one-open-wake index still makes a
  duplicate retry fail loudly rather than run twice.
- An owner message during a retry delay preempts the retry, and the retry is
  re-armed through WP5.
- A wake that fails because the bot was paused mid-run is not retried; the pause is
  the answer.
- A retry that succeeds resets the counter, so unrelated failures do not accumulate
  across days.
- A stale lease token still wins: settlement is fenced exactly as it is today, and a
  stale settle creates no successor.

## 10. Migration and compatibility

- Migration 60 is additive with a zero default and rewrites no row.
- An older binary ignores the columns and keeps the no-retry behaviour, which is the
  current behaviour; nothing regresses on a downgrade.
- No client contract change; the activity surface reads the existing wake rows plus
  the two new bot instants.
- Existing failed wakes are not backfilled into retries; the change applies to wakes
  that settle after the upgrade.

## 11. Tests

*Focused.* The retryable table; three failures and the ceiling; the reset; the cap,
the pause and the single notice; the preemption re-arm; the stall detector and its
episode guard; the web facts.

*Broad.* The whole bots suite, the wake and lease suite, the reconciliation suite,
the sidebar working-indicator tests, and the web bots tab suite.

## 12. Verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server bots:: -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
```

Then on the dev instance with a deliberately broken provider binding: one failed
wake, its successor, the pause and the single notice, recorded with timestamps.

## 13. Docs

The bots architecture page gains the retry, backoff, notice and stall rules and the
statement that `invalid_connection` is a class rather than one cause; the bots
roadmap gains the milestone; the registry row is added.

## 14. Acceptance

1. A retryable wake failure schedules a successor at the backoff instant and
   increments the counter.
2. A success resets the counter and the notice fence.
3. Crossing the retry cap pauses the bot and writes exactly one owner notice.
4. An owner cancellation is not retried, and the work it displaced is re-armed.
5. An `active` bot with live work and no open wake receives exactly one wake from
   `maintain`, and a second tick adds none.
6. The activity surface shows the last failure code, a bounded detail, the next
   retry and the attempt count.
7. The integration validation detail reaches the default log with the wake id.
8. The full gate set is green and migration 60 rewrites no row.

## 15. Stop conditions

- ADR-0036 is amended in a way that contradicts a work package here.
- A retry cannot be created without violating the one-open-wake index.
- A successor wake could duplicate work already carried by a live item.
- The stall detector would retry a paused, retired or over-budget bot.
- Any work package would need to delete a wake or a message.
- The live failure cannot be reproduced against a broken binding, which would leave
  acceptance item 7 unproven and must be said so plainly rather than waived.

## 16. Closure evidence and handoff

The closure record gives the implementation commits, a requirements-to-evidence
matrix for the eight items, the retry timeline with real timestamps, the notice
count, the stall detector transcript, the activity-surface rendering, and an
explicit note that the provider failure was induced rather than the original live
one. It must not present an induced failure as proof of the original cause.
Handoff: with M022 and M023 closed, an autonomous bot has a delegation contract, a
visible team, a budget it can ask about, tools it inherits, a workspace of its own,
and a wake that survives a bad provider day.