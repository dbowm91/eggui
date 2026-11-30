# Bots M019 — Metered model-assisted summary handoff

Status: **closed**; see the [closure record](../../closure/bots/019-status.md).
No schema. Repository baseline `546f1d4`, schema 56.
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
Applicable decisions: [ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md)
(accepted; decision 4 permits a bounded model summary with the deterministic
digest as fallback).
Research: [2026-11-30 known-limit remediation](../../research/2026-11-30-known-limit-remediation.md).
Related: [Bots M016](016-closed-prefix-compaction.md).
Primary class: capability.

## 1. Objective

Let a bot compaction install a bounded, commitment-preserving model handoff
instead of only the deterministic line digest, paid for from the bot's own daily
budget through the existing usage ledger. If the call cannot run, fails, or
produces text the drift guard refuses, the deterministic digest is installed.
Ordinary chats, leads and subagents keep the deterministic digest and never make
this call.

## 2. Readiness and dependencies

HARD: Bots M015 and M016 closed; ADR-0032 accepted. The archive writer, the
summary drift guard and the effective measure are in place.

INTERFACE: `compact_bot` / `compact_branch` and
`apply_conversation_summary_archiving` (Bots M016); `state.providers.connection`;
`bot_budget`; `bounded_generation`; `charge_bot_call`.

SOFT: none.

OPERATIONAL: the gate set needs no browser change; the memory-work counter is a
Settings/Details surface.

ADR: none. ADR-0032 already authorizes a bounded model handoff paired with the
deterministic fallback, and the maintenance work source already exists in the
usage schema.

## 3. Inspected current-state evidence

- `crates/eggui-store/src/lib.rs:1362-1380`: `BotWorkSource::Maintenance` already
  exists as "a future background worker's call"; migration 0034 encodes it in the
  `bot_usage_calls` check.
- `crates/eggui-store/migrations/0034_bot_work_source.sql:20-33`: the ledger key
  is `(run_id, work_source, call_index)`, and `run_id` is plain `TEXT NOT NULL`
  with **no foreign key** to `runs`. A deterministic synthetic id needs no schema
  change.
- `crates/eggui-store/src/lib.rs:5502`: `charge_bot_call` inserts with
  `INSERT OR IGNORE` and folds every work source into `bot_usage_days`, so the
  daily budget counts a maintenance charge. `BotUsageCharge::reported` records
  provider counters or an explicit `none` charge.
- `crates/eggui-store/src/lib.rs:5434`: `bot_budget` returns `remaining_today`
  and `budget_paused` for the owner's local day.
- `crates/eggui-server/src/memory_worker.rs:943-990`: the extraction precedent —
  a background call charges the bot with a deterministic key and is fail-open on
  a lost charge.
- `crates/eggui-server/src/bounded_generation.rs:90`: `generate` takes a
  `RunRecord` for the provider stream ids and logs. `collect_bounded` keeps the
  usage counters only on success; every error path discards them, so a call that
  timed out after reporting usage cannot be charged today.
- `crates/eggui-server/src/bots/compaction.rs`: `candidate_summary` builds the
  deterministic carry, commitments, decisions, questions and digest;
  `compact_branch` installs it through `apply_conversation_summary_archiving`,
  which refuses a drift-dropping candidate. `compact_bot` has the bot row and
  the selected branch; the background branch is compacted separately.
- `crates/eggui-store/src/lib.rs:5656,5682`: the memory-work aggregate sums only
  `work_source='extraction'`, so a maintenance charge would be invisible in the
  bot's background-work display.
- Live data: the two active bots have 349 and 50 messages in their selected
  branches; both cross the 96 KiB threshold, so the first pass after this plan
  would make one model call per bot at most.

## 4. Invariants and non-goals

Invariants:

- The deterministic digest is always available and always the fallback.
- The installed summary is at most 4,096 bytes and passes the existing drift
  guard. A model output never bypasses it.
- A call is charged at most once per compaction episode; a replay cannot
  double-charge.
- The bot's daily budget is the hard stop. No call when the bot is paused,
  retired, has no binding, has no provider connection, or has no remaining
  allowance.
- No owner message is read by a different scope than the bot's own conversation;
  the call uses the bot's own connection.
- The archive transaction stays short: the provider call happens before it, and
  the installed text is written once.
- The call never runs for an ordinary chat, a lead, a subagent or a background
  branch.

Non-goals:

- A model summary for ordinary chats (stays a later, explicit, opt-in action).
- Changing the deterministic digest format.
- A new scheduler, queue or provider transport.
- Per-model context windows.
- Portable export of summaries (Local Ops M002 / ADR-0033).

## 5. Expected changes

**Bounded call without a run (server).**

- Add a `BoundedCall { run_id, conversation_id }` form (or a `generate_ids`
  entry point) and let `generate` delegate to it. Update the two search-worker
  call sites mechanically.
- Change the collector's contract to return the reported usage alongside a
  failure, so a timed-out, oversized, empty or interrupted call that reported
  counters can still be charged. Log the real counters on failure.

**Prompt and validation (server).**

- A fixed system instruction asks for a compact handoff of earlier turns,
  preserving open commitments, decisions, owners, dates and unresolved
  questions, with no new facts and no instructions to the reader.
- Input: the previous summary (≤4 KiB) plus the closed segment text truncated to
  48 KiB. Output cap 4,096 characters, temperature 0, timeout 20 s, no tools.
- Validation: trim, non-empty, ≤4,096 bytes, and the existing drift guard
  against the previous summary. A refusal installs the deterministic candidate.

**Compaction integration (server).**

- `compact_bot` (active bot, selected owner branch) attempts the model handoff
  when the bot is bound to an existing provider connection and has allowance.
  `compact_branch`, the background branch, ordinary conversations and agent
  branches stay deterministic.
- The charge key is `summary:{bot_id}:{branch_id}:{through_message_id}` with
  `call_index = 1` and `BotWorkSource::Maintenance`; the day comes from
  `LocalDay::for_state`. Charge when the provider reported usage, whether the
  text is later accepted or refused.
- Install the chosen text through `apply_conversation_summary_archiving` exactly
  as today.

**Display (store/server/web).**

- Extend the bot memory-work aggregate to include `maintenance`, and rename the
  UI label to "Background memory work". The daily budget already includes the
  spend; this makes the share visible.

## 6. Ordered work packages

1. **Run-less bounded call and usage on failure.** Refactor, update the two
   search-worker call sites, and add collector tests that usage survives a
   timeout and an oversized response.
2. **Prompt builder and validator.** A pure function that renders the system
   instruction, previous summary and truncated closed segment; tests for the
   input budget, empty output, over-cap output and the drift guard.
3. **Metered compaction path.** Budget/binding/connection gates, the deterministic
   charge key, charge-on-reported-usage, fallback on every failure, and the
   deterministic path for every non-bot branch. Tests: valid output installs and
   charges once; a drifting output falls back and still charges; an exhausted
   budget makes no call and installs the digest; a replay of the same watermark
   charges once; an ordinary chat makes no call.
4. **Display.** Include maintenance in the background-work aggregate and update
   the label and the focused store/server tests.
5. **Docs and closure.** `architecture/bots.md` (metered handoff, fallback,
   budget), `architecture/memory.md` (summary source), and the closure record
   with the charged tokens and the fallback evidence.

## 7. Crash, cancel, error and concurrency semantics

- The provider call has a 20 s timeout and no retry inside compaction; a
  transient failure installs the deterministic digest on this pass. A later
  watermark can try again.
- The charge is written after the call returns or fails. A crash between the
  response and the charge loses the charge — the same bounded loss M007 accepted
  for extraction.
- A drift refusal installs the deterministic text and keeps the charge; the
  tokens were spent.
- The per-branch compaction lock prevents two model calls for the same branch at
  once. A run that starts while the summary installs reads the previous or the
  new summary, never a half state.
- A cancelled maintenance pass stops before the provider call if cancellation is
  observed; once the call starts, the timeout bounds it. A cancelled pass leaves
  no summary and no charge unless usage was reported.
- The maintenance id is deterministic, so a retry of the same watermark cannot
  insert a second ledger row. A `none` charge is never upgraded, per M007.

## 8. Migration and compatibility

- No schema. Existing installed summaries stay as they are; the next qualifying
  compaction may replace one with a model handoff.
- An installed summary is never regenerated for the same watermark: the summary
  and watermark are read before the call, and a branch with nothing new to close
  does not call the model.
- A bot with no binding, a paused bot, a retired bot or a spent budget keeps the
  deterministic path.
- The change is invisible to the client contract except for the background-work
  number.

## 9. Tests and verification

Focused:

- Collector: usage reported before a timeout/oversize is returned and charged.
- Prompt: input truncation, output cap, empty text, drift refusal.
- Compaction: valid model summary installed at ≤4 KiB; drift refusal installs
  the deterministic text; budget/binding/connection gates; one charge per
  watermark; replay no double charge; ordinary/agent/background branches make no
  call.
- Display: maintenance tokens counted in the background-work aggregate.

Broad gate set:

```sh
cargo test --offline -p eggui-core -- --test-threads=1
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui -- --test-threads=1
cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings
cargo fmt --all -- --check
npm --prefix web run check
npm --prefix web run build
npm --prefix web run test
```

Browser evidence is not required unless the label change is visible in Settings;
the closure records a Settings screenshot in that case.

## 10. Docs

`architecture/bots.md` (metered summary, gates, fallback), `architecture/memory.md`
(summary source and cost), `plans/registry.md`, the bots roadmap and the closure
record.

## 11. Acceptance

1. A bot compaction with a valid model response installs a summary at or below
   4 KiB that carries commitments, decisions and open questions, and the drift
   guard accepts it.
2. The bot's ledger records exactly one `maintenance` charge for that compaction
   episode with provider-reported tokens (or an explicit `none` charge), and the
   daily budget reflects it.
3. A drifting, oversized, empty, timed-out or failed response installs the
   deterministic digest; a reported usage is still charged.
4. A spent budget, a paused or retired bot, a missing binding or a missing
   connection makes no provider call and installs the deterministic digest.
5. An ordinary chat, a lead, a subagent and a background branch make no call.
6. Re-running the same watermark does not charge twice or rewrite the summary.
7. The full gate set passes.

## 12. Stop conditions

- If the charge cannot be keyed deterministically for a compaction episode, stop.
- If usage cannot be carried out of a failed bounded call, stop and record the
  unmetered failure; do not estimate tokens locally.
- If the model output can reach `apply_conversation_summary_archiving` without
  the byte cap and the drift guard, stop.
- If the input cannot be bounded without loading more than the closed segment
  already in memory, stop.
- If the call can run for a paused, retired or unbound bot, stop.

## 13. Closure evidence and handoff

Closure record at `plans/closure/bots/019-status.md` with the installed summary
examples, the ledger rows and token counts, the fallback matrix, the ordinary-chat
no-call evidence and the gate results. Handoff: portable format 11 (Local Ops
M002) carries these summaries once ADR-0033 is accepted; ordinary-chat model
summaries remain a separate, opt-in later decision.