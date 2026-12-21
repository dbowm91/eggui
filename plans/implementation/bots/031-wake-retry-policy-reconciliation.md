# Bots M031 — Wake retry policy reconciliation

Status: **closed** (2026-12-21); [closure record](../../closure/bots/031-status.md).
Implemented on the working tree from base `59706e9`; no commit or push was
created without the owner's request. The audit findings below describe the
pre-corrective tree. No schema, API, event or export change is required.

Corrective pass for [Bots M023](023-wake-supervision-and-failure-legibility.md),
found by the 2026-12-21 audit of merge `59706e9`. That merge brought the six
production-readiness correctives onto the line that already carried
[Agents 004](../agents/004-long-horizon-continuity-and-wake-resilience.md) and
[Agents 005](../agents/005-agents-003-004-audit-corrective.md). Both lines
changed the bot-wake retry policy; the merged tree keeps the Agents 004/005
runtime while Bots M023's superseded policy module, tests and records remain.

Repository baseline: `main` at
`59706e9aed00231bea091aebf56e5c99da559f5a`, clean. Merged schema 78
(migrations 0072–0078), export format 13, `MEMORY_RETRIEVAL_VERSION = 4`,
Rust MSRV 1.89.0. The merge parents are `a542364` (Space and audit lines) and
`2714bcf` (six production-readiness correctives).

Source roadmaps: [bots-roadmap](../../subsystems/bots-roadmap.md) and
[autonomy-roadmap](../../subsystems/autonomy-roadmap.md).
Applicable ADRs:
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) and
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md)
(accepted 2026-11-30 by owner direction).
Process: [planning process](../../003-planning-process.md) §2 and §5.

Primary class: correctness and documentation reconciliation — one authoritative
retry policy, no behavior expansion and no new security boundary.

## 1. Objective

One policy must govern automatic bot-wake retries in code, tests and records.
The live, correct policy is Agents 004/005's:

- `continuity::BOT_WAKE_MAX_RETRIES = 4`
  (`crates/eggui-store/src/continuity.rs:7`);
- `BOT_WAKE_RETRY_BACKOFF_MS = [60_000, 300_000, 1_800_000, 7_200_000]`
  (`continuity.rs:8`) — 60 s, 5 min, 30 min and 2 h;
- `continuity::retry_delay_ms(attempt)` (`continuity.rs:54`) returns 0 for
  attempt 0 or out of range and the array entry otherwise;
- settlement pauses when `failures > BOT_WAKE_MAX_AUTOMATIC_RETRIES` and
  otherwise schedules the successor at `now + continuity::retry_delay_ms(...)`
  (`crates/eggui-store/src/lib.rs:23927,23985`); `enqueue_stalled_bot_wake`
  uses the same cap (`lib.rs:8164`).

Bots M023's original 5-retry, 60 s-doubling-to-30-min policy is superseded.
This plan removes its dead code and pins the merged policy in the settlement
tests, then corrects the Bots M023 records that still describe the old policy.

## 2. Readiness and dependencies

- **HARD:** none open. `59706e9` is on `main`; this plan edits only files in
  the clean main worktree.
- **INTERFACE:** `crates/eggui-store/src/bot_wake_retry.rs`,
  `crates/eggui-store/src/continuity.rs`, `crates/eggui-store/src/lib.rs`;
  `plans/closure/bots/023-status.md`,
  `plans/implementation/bots/023-wake-supervision-and-failure-legibility.md`,
  `plans/registry.md`, `plans/subsystems/bots-roadmap.md` and
  `architecture/agents.md`.
- **SOFT:** none. The merged tree has no other caller of the superseded helper.
- **Operational:** no live server, data directory or port is used; the store
  tests open temporary SQLite databases.

## 3. Inspected evidence and why the original tests missed it

- **Dead duplicate policy remains.** `bot_wake_retry.rs:5` was changed from 5
  to 4 in the final merge, but `BOT_WAKE_RETRY_BASE_MS` and
  `BOT_WAKE_RETRY_CAP_MS` (`:9,11`), the old `retry_delay_ms` (`:49`) and
  the unit test `retry_delay_doubles_and_saturates_at_thirty_minutes` (`:100`)
  all survive under `#[allow(dead_code)]` (`:8,10,48`) with comments saying
  they are retained for the Bots M023 policy tests. No production caller uses
  them: the only external use is the settlement test at `lib.rs:40691`.
- **Settlement tests do not pin the live schedule.**
  `retryable_wake_failures_schedule_backoff_and_success_resets_the_episode`
  (`lib.rs:40547`) loops over `[(1, 60_000), (2, 120_000), (3, 240_000)]`
  (`:40552`) and asserts only `retry.scheduled_for_ms >= before + delay_ms`
  (`:40589`). `retry_cap_pauses_the_bot_and_writes_one_owner_notice`
  (`lib.rs:40646`) loops `1..=BOT_WAKE_MAX_AUTOMATIC_RETRIES + 1` (`:40651`)
  but asserts against `crate::bot_wake_retry::retry_delay_ms(failure)`
  (`:40691`), the superseded helper. The live delays are equal to or larger
  than the old lower bounds (60 s/5 min/30 min/2 h vs 60 s/120 s/240 s/480 s),
  so both tests pass without ever checking the 5 min, 30 min or 2 h instants.
  `continuity::tests::wake_retry_helpers_classify_and_bound_reasons`
  (`continuity.rs:625`) checks only attempts 0, 1, 4 and 5, not 2 and 3.
- **Why the original tests missed it.** Bots M023 was written against its own
  helper and tests; Agents 004/005 were written against `continuity::retry_delay_ms`
  and never went through `bot_wake_retry.rs`. The collision entered at merge
  `a542364`, where `bot_wake_retry.rs` still had 5 retries and the old helper
  while settlement already used `continuity.rs` and four attempts. Merge
  `59706e9` lowered the cap constant to 4 but kept the old helper and the
  lower-bound tests, so both sides' suites stayed green and no test compared a
  settled successor's instant with the live policy.
- **Records are stale.** `plans/closure/bots/023-status.md:21-22` claims
  "`retry_delay_ms` is 60 s doubling to a 30-minute ceiling … the cap is five
  automatic retries", and its requirement row 1 (`:50`) says "asserts three
  successive scheduled instants" with pre-merge line numbers `:33541`.
  `plans/registry.md:632` repeats "60 s doubling to a 30-minute ceiling with
  five automatic retries". `plans/subsystems/bots-roadmap.md:76` still lists
  M023 as "ready" although the closure record says closed. The Bots M023 plan's
  §5 invariants and WP3 (`plans/implementation/bots/023-wake-supervision-and-failure-legibility.md:101-103,162`)
  describe a fixed-base exponential ceiling with no numbers and carry no
  reconciliation note. `architecture/agents.md:213` states the four-attempt
  bound but not the backoff.
- **What the audit cleared.** The unlisted-fetch removal, Eggsearch capability
  refactor, renamed check-runner test and mode-aware bot-brief headers are
  intentional and not part of this defect.

## 4. Invariants and non-goals

Invariants:

- Automatic wake retries stay capped at four attempts with backoff 60 s, 5 min,
  30 min and 2 h, saturating arithmetic, one open wake per bot, the daily wake
  cap checked before scheduling a retry, a single owner notice at the cap and a
  counter reset on success.
- The retryable-code vocabulary, the fenced settlement transaction, the existing
  public re-exports (`BOT_WAKE_MAX_AUTOMATIC_RETRIES`, `BOT_WAKE_MAX_RETRIES`,
  `BOT_WAKE_RETRY_BACKOFF_MS`, `retry_delay_ms`, `retry_reason`) and the
  existing test coverage all remain.
- No schema, migration, API, export-format or UI change.

Non-goals: changing the wake state machine, dream backoff, scheduler fairness or
concurrency, or editing the outer feature worktree, the root checkout or the live
server.

## 5. Expected changes and work packages

### WP1 — One retry policy source (store)

In `crates/eggui-store/src/bot_wake_retry.rs`:

- define `BOT_WAKE_MAX_AUTOMATIC_RETRIES` from
  `continuity::BOT_WAKE_MAX_RETRIES` (cast to `i64`) so the cap has one source;
- delete `BOT_WAKE_RETRY_BASE_MS`, `BOT_WAKE_RETRY_CAP_MS`, the old
  `retry_delay_ms`, their three `#[allow(dead_code)]` attributes and the
  `retry_delay_doubles_and_saturates_at_thirty_minutes` unit test;
- keep `retryable_wake_error` and its table test unchanged.

Verifiable when `bot_wake_retry.rs` contains no dead-code allowance and no
second delay implementation, `lib.rs`'s re-exports still compile, and
`cargo test --locked -p eggui-store --lib -- --test-threads=1 bot_wake_retry::tests`
passes.

### WP2 — Pin the reconciled schedule in tests (store)

- `retryable_wake_failures_schedule_backoff_and_success_resets_the_episode`
  (`lib.rs:40547`): cover failures 1 through 4, expect the delays from
  `continuity::retry_delay_ms` (60 s, 5 min, 30 min, 2 h) and assert the
  successor's `scheduled_for_ms` falls inside
  `[before + delay, after + delay]` where `after` is captured after
  settlement. Keep the counter and success-reset assertions.
- `retry_cap_pauses_the_bot_and_writes_one_owner_notice` (`lib.rs:40646`):
  replace the `crate::bot_wake_retry::retry_delay_ms` call with
  `continuity::retry_delay_ms` and the same bounded window, while keeping the
  loop through `BOT_WAKE_MAX_AUTOMATIC_RETRIES + 1` so the fifth failure pauses
  the bot and writes exactly one notice.
- `continuity::tests::wake_retry_helpers_classify_and_bound_reasons`
  (`continuity.rs:625`): add assertions for attempts 2 (300,000) and 3
  (1,800,000) alongside the existing 0, 1, 4 and 5 cases.

Verifiable when the focused settlement tests pass and would fail if the old
5-retry/30-minute policy, a zero backoff or a wrong attempt count were used again.

### WP3 — Reconcile the Bots M023 records

- `plans/closure/bots/023-status.md`: add a dated reconciliation banner
  (2026-12-21) naming merge `59706e9`, Agents 004/005 and this plan; state the
  four-attempt/60 s/5 min/30 min/2 h policy supersedes the old one. Update the
  implementation bullet at `:18-22` and requirement row 1 at `:50`, and
  re-anchor test references to current line numbers (or omit line numbers in
  favour of test names). Add the supersession to "Deviations recorded".
- `plans/implementation/bots/023-wake-supervision-and-failure-legibility.md`:
  add a reconciliation note near the status header saying WP3's backoff and cap
  were superseded by Agents 004/005; leave the original plan text as written.
- `plans/registry.md:632`: replace the old retry clause with the four-attempt
  policy and 60 s/5 min/30 min/2 h backoff, link the closure record and this
  corrective plan.
- `plans/subsystems/bots-roadmap.md:76-82`: mark M023 closed (with its closure
  record) and note the reconciled schedule; record that the old "ready" status
  predates closure and the merge.
- `architecture/agents.md:213`: name the 60 s/5 min/30 min/2 h backoff in the
  existing four-attempt sentence.

Verifiable when no Bots M023 record still says five automatic retries or
30-minute ceiling, the roadmap status matches the closure record, and the
documentation links resolve.

### WP4 — Verification

Run, from the clean main worktree with Node 22 not required (no web change):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --locked -p eggui-store --lib -- --test-threads=1 bot_wake_retry::tests
cargo test --locked -p eggui-store --lib -- --test-threads=1 retryable_wake_failures_schedule_backoff_and_success_resets_the_episode
cargo test --locked -p eggui-store --lib -- --test-threads=1 retry_cap_pauses_the_bot_and_writes_one_owner_notice
cargo test --locked -p eggui-store --lib -- --test-threads=1 continuity::tests::wake_retry_helpers_classify_and_bound_reasons
cargo test --locked -p eggui-store -- --test-threads=1
```

The broad serial gate (`cargo test --workspace --all-targets --locked --
--test-threads=1`) is the final proof. No browser or web-unit gate is needed
because this plan changes no web file.

## 6. Crash, cancel, error and concurrency semantics

No runtime change. Settlement remains one fenced transaction; a stale lease,
owner cancellation and a budget or daily-cap refusal behave exactly as they do
today. Removing the dead helper changes no state transition, and the
one-open-wake index is untouched.

## 7. Migration and compatibility

No schema or migration change; schema stays 78. No API, event or export-format
change; export format stays 13. `BOT_WAKE_MAX_AUTOMATIC_RETRIES` stays public
and equal to 4. The removed helper and constants were crate-private and are not
re-exported from `crates/eggui-store/src/lib.rs` (`:76-80`).

## 8. Focused and broad tests

Focused: the `bot_wake_retry` module test, the two settlement tests, the
continuity retry helper test and `cargo test --locked -p eggui-store --lib`.
Broad: the whole `eggui-store` package, then the workspace serial gate. The
existing Bots M023 evidence matrix is revised in WP3 to point at the same tests
with current line numbers.

## 9. Acceptance

- One retry policy exists: `continuity.rs` defines the cap and the schedule;
  `bot_wake_retry.rs` only classifies codes and re-derives the cap.
- The settlement tests assert the four delays (60 s, 5 min, 30 min, 2 h) and the
  pause after the fourth retry, for failures 1 through 5.
- The Bots M023 closure record, plan, registry row, roadmap and
  `architecture/agents.md` agree with the live policy.
- The focused and broad gates pass on the final tree, recorded in a new closure
  record `plans/closure/bots/031-status.md`.

## 10. Stop conditions

Stop and report (do not guess) if:

- a production caller of the removed helper appears outside `bot_wake_retry.rs`
  and the settlement test;
- a test depends on five automatic retries or a 30-minute ceiling — rewrite only
  that assertion to pin the reconciled policy, never delete coverage;
- the change would alter dream backoff, scheduler fairness or the daily cap
  behaviour;
- any schema, API or export diff appears.

## 11. Closure evidence and handoff

After WP1–WP4 pass, write `plans/closure/bots/031-status.md` with the
implementation commit, the exact commands and results, the updated requirements
matrix (pointing at the new test lines), the documentation changes and the
"no schema / no web gate" statement. Until then this plan stays **ready** and
the audit finding is open. Do not commit or push without the owner's request.
