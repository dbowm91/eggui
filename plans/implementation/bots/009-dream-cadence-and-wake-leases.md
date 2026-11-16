# Bots M009 — Dream cadence and wake leases: threshold dreaming, a five-minute bot tick, and a lease that survives a long run

Status: **closed**, 2026-11-14 — see [the closure record](../../closure/bots/009-status.md). Corrective pass for the dream-lateness limit recorded in
[the M004 closure record](../../closure/bots/004-status.md) and the fixed 30-minute
wake deadline recorded in [the M003 closure record](../../closure/bots/003-status.md).

Repository baseline: `1ddadd3` with the uncommitted Bots M001–M004 working tree
(schemas 26–29). Preserve all of it; this plan is additive.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md). Applicable ADRs:
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md). Process:
[planning process](../../003-planning-process.md) §5.

Primary class: capability, with scheduling-correctness invariants.

## 1. Objective

Make a bot's background maintenance responsive rather than six-hourly: a dream
runs after a compaction, after a bounded number of wakes, or at the daily floor,
whichever comes first; and a wake's lease is extended by the run that owns it so
a legitimately long turn is not cancelled at a fixed deadline, while a dead run
is still reclaimed and a stale owner cannot settle a wake it no longer holds.

## 2. Readiness and dependencies

HARD: Bots M003 closed (`bot_wakes`, claim, watchdog, reconcile) and Bots M004
closed (compaction, dream, continuity).

INTERFACE: `bots/dream.rs:38–64` (`dream_due_at`, `schedule_due`);
`bots/compaction.rs:33–35` (`COMPACTION_MESSAGE_THRESHOLD` 200,
`COMPACTION_BYTE_THRESHOLD` 96 KiB) and `:78` `compact_bot`;
`bots/wakes.rs:17` `WAKE_DEADLINE_MS` (30 min), `:136` `reconcile`, `:249`
`watchdog`, the claim and finish paths; `scheduled_tasks.rs` `tick` and
`MAINTENANCE_INTERVAL_MS` (6 h); `conversation_summaries.updated_at_ms`;
`bots.last_dream_at_ms`; `bot_wakes.attempts`, `started_at_ms`.

SOFT: M008 changes what a dream consolidates (the composed context), not when it
runs. M007 adds the unmetered count; the dream charge is unchanged.

OPERATIONAL: a fake clock or a short interval for the bot tick; a fixture
provider that stalls a wake past the old deadline; a seeded summary with an
`updated_at_ms` after `last_dream_at_ms`.

## 3. Inspected current-state evidence

- Dream scheduling is a due check on the six-hour maintenance pass
  (`scheduled_tasks.rs:38`), so a dream can run up to about six hours after
  `dream_hour` and compaction shares the same cadence. The M004 closure records
  this as a known limit.
- The threshold-based direction is the one comparable systems take: Letta runs
  consolidation after a configured number of completed steps or after the context
  is compacted, not on a wall-clock hour, and treats the schedule as a frequency
  setting that trades tokens for freshness
  ([memory & dreaming](https://docs.letta.com/configuration/memory),
  [sleep-time compute](https://www.letta.com/blog/sleep-time-compute/)).
- A wake is claimed with `attempts` and a fixed 30-minute deadline
  (`wakes.rs:17`), and the watchdog cancels a `running` wake older than that
  (`:249`). A long coding turn inside a wake is therefore killed at 30 minutes
  even while it is making progress; the M003 closure records this.
- Queue literature is unambiguous that a fixed visibility timeout is a lease,
  that long work needs a heartbeat extension, and that a stale holder needs a
  fencing token so it cannot settle work it no longer owns
  ([SQS consumer patterns](https://serhiismetanskyi.com/docs/aws/sqs/03-consumer-patterns/),
  [Temporal](https://docs.temporal.io/activity-definition)).
- `bot_wakes` has `attempts`, `claimed_at_ms`, `started_at_ms` and `finished_at_ms`
  but no heartbeat and no token; `finish` is unconditional, so a stale path could
  settle a wake after a reclaim.
- `conversation_summaries.updated_at_ms` already tells us when a compaction last
  installed a summary, and `bot_wakes` already records completed wakes, so both
  threshold triggers are derivable without a new table.

## 4. Invariants and non-goals

Invariants: one open wake per bot still holds; a dream never runs while another
wake is open (it retries on the next pass, and an explicit dream upgrades an open
wake's trigger); a dream runs at least once per local day after `dream_hour`
(the floor) and no more than once per hour (the interval); a compaction-triggered
dream is enqueued in the same pass that installs the summary; a wake lease is
extended only by the run that holds the token; a wake settles only with the
current token; the watchdog cancels only an expired lease; reconciliation still
requeues once and then fails; a stale finish is recorded, never applied.

Non-goals: a second scheduler loop; multi-process or distributed workers; leases
shared across machines; changing the one-open-wake index; changing the wake
brief or the context builder; changing the dream token cap; sub-minute timers.

## 5. Expected changes

Storage (schema 31):

```sql
ALTER TABLE bot_wakes ADD COLUMN heartbeat_at_ms INTEGER;
ALTER TABLE bot_wakes ADD COLUMN lease_token INTEGER NOT NULL DEFAULT 0
  CHECK(lease_token >= 0);
CREATE INDEX bot_wakes_lease ON bot_wakes(state, heartbeat_at_ms);
```

Server:

- A **bot maintenance pass** every five minutes inside the existing scheduler
  loop (same loop, a second cadence): lease/watchdog, compaction check, dream
  due check. The six-hourly maintenance keeps its other duties and no longer
  owns bot compaction or dreaming.
- **Dream due** becomes a predicate over three triggers with a one-hour minimum
  interval: (a) `dream_hour` floor passed since `last_dream_at_ms`; (b) the
  installed summary's `updated_at_ms` is newer than `last_dream_at_ms`
  (compaction happened); (c) twelve completed wakes since `last_dream_at_ms`.
  It still skips while another wake is open and retries on the next pass.
- **Compaction-triggered dream**: the pass that installs a summary enqueues the
  dream immediately after the transaction commits, so the threshold is
  responsive without waiting for the floor.
- **Wake lease**: claim increments `lease_token` and sets `heartbeat_at_ms`.
  The dispatch heartbeats every 60 s while the run is alive
  (`UPDATE ... WHERE id=? AND lease_token=?`). The lease TTL is 5 minutes; the
  hard maximum runtime is 2 hours. The watchdog cancels a `running` wake whose
  heartbeat is older than the TTL, or whose `started_at_ms` is older than the
  hard maximum, and records `watchdog`.
- **Fencing**: `finish` requires the current `lease_token`; a finish with a stale
  token is ignored and recorded as a stale settle (audit only, no state change).
  Reconciliation uses the same rule.
- The `WAKE_DEADLINE_MS` constant is replaced by `WAKE_LEASE_TTL_MS` and
  `WAKE_MAX_RUNTIME_MS`; the old name is removed rather than left as a second
  source of truth.

Web:

- The wake panel shows "running for N minutes" from the heartbeat and marks a
  cancelled wake as `watchdog` with a plain sentence. No new control.

## 6. Ordered work packages

- WP1 — Schema 31, lease token and heartbeat columns; store accessors.
- WP2 — The five-minute bot maintenance pass; move compaction and dreaming onto
  it; keep the six-hour pass for its other work.
- WP3 — The three dream triggers with the floor and the interval; tests for each
  and for their interaction.
- WP4 — Heartbeat in dispatch, lease TTL, hard maximum, watchdog rewrite.
- WP5 — Fencing in `finish` and `reconcile`; stale-settle recording.
- WP6 — Wake panel copy and the running-duration display.
- WP7 — Docs and closure evidence.

## 7. Crash, cancel, error and concurrency semantics

A crash after claim but before the first heartbeat leaves a lease that expires;
reconcile requeues once, then fails. A crash during a run leaves `running` with a
run id; the watchdog cancels the run and marks the wake failed. A stalled but
live run stops heartbeating and is reclaimed after the TTL; if it later tries to
settle, the stale token is rejected. A dream that fails leaves `last_dream_at_ms`
unchanged and the previous continuity intact; the next pass retries because the
trigger is still true. Two passes cannot enqueue two dreams: the enqueue
coalesces into the open wake and the one-hour interval is checked under the same
transaction. A compaction that commits while a dream is queued leaves the trigger
true until the dream completes, which is the intended "dream after compaction"
semantics.

## 8. Migration and compatibility

Schema 31 is additive; existing wakes get `lease_token = 0` and no heartbeat, so
the first reconcile after the upgrade treats a `running` wake with no heartbeat
as expired under the new rule. To avoid a spurious failure on upgrade, the
migration sets `heartbeat_at_ms = started_at_ms` for rows in `claimed`/`running`.
No route changes shape; the wake panel's new text is additive.

## 9. Focused tests

- Dream due after a compaction installs a summary; not due again within the
  interval; due at the daily floor; due after twelve completed wakes.
- A dream is not enqueued while another wake is open, and is enqueued on the
  next pass.
- The five-minute pass compacts at the threshold and dreams in the same pass.
- A heartbeat extends a run past the old 30-minute deadline; a run without
  heartbeats is cancelled after the TTL; the hard maximum cancels a heartbeating
  run at two hours.
- A stale `finish` is rejected and recorded; the current token settles.
- Reconcile requeues once and then fails; the upgrade migration does not fail an
  in-flight wake.
- The wake panel shows the running duration and the watchdog sentence.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`npm --prefix web run check`; `npm --prefix web run test`; `npm --prefix web run
build`; a browser gate for the wake panel. Restart evidence: a claimed wake with
a live run recovers exactly once under the new lease; a heartbeat-extended wake
survives a restart boundary without duplicating.

## 11. Documentation

`architecture/bots.md` gains the bot maintenance cadence, the three dream
triggers with the floor and interval, and the lease/heartbeat/fencing rules; the
M003 and M004 closure records gain correction notes; the roadmap and registry are
updated.

## 12. Acceptance criteria

A dream runs within minutes of a compaction, at least once a day after the floor,
and at most once an hour; a long wake is not killed while it heartbeats and is
still reclaimed when it stops; a stale owner cannot settle a wake; a restart
neither duplicates nor loses a wake; the six-hour maintenance no longer owns bot
compaction or dreaming.

## 13. Stop conditions

Stop for a duplicated dream or wake, a wake without a terminal outcome, a lease
that cannot be reclaimed, a stale settle that changes state, a dream that can
starve other wakes, or a second scheduler loop.

## 14. Closure and handoff

Closure requires `plans/closure/bots/009-status.md` with the requirements-to-
evidence matrix, exact commands, a fake-clock test matrix for the three triggers,
restart and cancellation evidence, a browser capture of the wake panel, and known
risks. Then update the roadmap and registry and inspect M010 for readiness.
