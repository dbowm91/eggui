# Bots M012 — Continuity durability and wake recall

Status: **closed**, 2026-11-16, at schema 35. Quality/corrective pass from the
2026-11-16 bot-memory research review. Post-line, independent of M005/M006. Owns
migration `0035`, which landed after Memory M009's `0034`, so both numbers stand.
Closure record: [012-status](../../closure/bots/012-status.md).

Repository baseline: `32612e3a4f265dcacf8b31542cc20f073a3f990e` (schema 33, clean
tree apart from the untracked `.worktrees/` and `node_modules/`). Preserve Bots
M001–M011 and the Memory M001–M008 behavior.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md). Applicable ADRs:
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (bots,
wakes, continuity note), [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md)
(the bot folder is a memory scope). Process: [planning process](../../003-planning-process.md) §5.

Primary class: context quality and data durability.

## 1. Objective

Two failures motivate this milestone.

**The self-model is not recoverable.** `set_bot_continuity` replaces the note in
place and only increments a version; there is no previous text and no guard. A
bad dream can delete the bot's goals, open loops and lessons with no rollback.
This plan keeps one previous note, refuses a catastrophic shrink by default, and
makes the previous note visible to the owner.

**A wake does not see its own history.** The wake's retrieval query is built from
the pending owner message (none in a wake), recent owner turns, the continuity
note's first 500 characters, and otherwise the bot's name. The wake's trigger and
reason — the most specific signal available — are not part of the query. And the
brief's open loops list only queued/claimed/running wakes, so completed and
failed outcomes disappear. This plan feeds the trigger and reason into retrieval
and adds a bounded "Recent outcomes" section built from the wakes the bot already
stores.

Why the existing tests missed it: continuity tests assert the current note and
the version, never the previous text; wake-brief tests use one open wake and never
a terminal outcome; the retrieval query tests use a pending owner message.

## 2. Readiness and dependencies

HARD: Bots M008 (the composed context and the context preview), Bots M009 (the
five-minute maintenance pass and the dream cadence). Bots M011 is closed and
unaffected.

INTERFACE: `bots::context::build_bot_context`, `ContextProfile`, `memory_query`
(`crates/eggui-server/src/bots/context.rs`); `brief_context` and `render_brief`
(`crates/eggui-server/src/bots/brief.rs`); `set_bot_continuity` and
`bot_memory_state` (`crates/eggui-store/src/lib.rs`); `bot_continuity` and
`context_preview` (`crates/eggui-server/src/bots/mod.rs`); `list_bot_wakes` and
`run_events` `tool_activity` labels; `BotMemoryPanel.svelte` and the Context panel.

SOFT: Memory M009's authoritative snapshot (the recall hint and the outcomes
section do not depend on it; the snapshot test does).

OPERATIONAL: a bot with a model binding; a fixture provider; a browser gate.

## 3. Inspected current-state evidence

- `set_bot_continuity` runs one `UPDATE bots SET continuity=?, continuity_version=
  continuity_version+1` (`crates/eggui-store/src/lib.rs:5009-5053`). There is no
  `previous_continuity` column and no refusal path; the only bound is 8 KiB.
- The continuity route returns the current note, version, dream schedule and
  summary diagnostics (`crates/eggui-server/src/bots/mod.rs:693-720`); it has no
  previous note.
- `memory_query` builds the prompt from the pending owner text, up to three recent
  user turns from the tail, and the continuity note's first 500 characters; if
  all are empty it uses the bot name
  (`crates/eggui-server/src/bots/context.rs:521-556`).
- `brief_context` calls `build_bot_context` with `pending_message_id=None`
  (`crates/eggui-server/src/bots/brief.rs:76-88`), so the wake reason is never a
  retrieval input.
- Open loops filter to `queued|claimed|running` and take five
  (`crates/eggui-server/src/bots/brief.rs:68-71`). Terminal wakes are stored but
  never rendered.
- `bot_wakes` carries `state`, `trigger`, `reason`, `error_code`, `error_message`,
  `run_id` and `productive` (`crates/eggui-store/migrations/0028_bot_wakes.sql`,
  `0032_bot_wake_pacing.sql`). `run_events` carries `tool_activity` with a
  human-facing `label` (`crates/eggui-store/src/lib.rs:3727`).
- The context preview hardcodes `ContextProfile::Chat` and passes no pending
  message (`crates/eggui-server/src/bots/mod.rs:672`), so it cannot show a wake's
  composition.
- `BotMemoryPanel.svelte` reads `continuity`, `continuity_version`,
  `last_dream_at_ms`, `summary_version`, `summary_updated_at_ms` and
  `summary_through_message_id`; it has no previous-note surface.

## 4. Invariants and non-goals

Invariants:

- Every accepted continuity write rotates the current note into
  `previous_continuity` with its timestamp in the same immediate transaction;
  a refused write changes neither text and only increments
  `continuity_refusals`.
- A replacement is refused when the previous note is at least 512 bytes and the
  new note is less than 50% of the previous byte length, unless the tool call
  passes `allow_shrink=true`. The refusal is a typed error
  (`continuity_shrink_refused`) with the previous and proposed sizes.
- The continuity note stays bounded to 8 KiB and remains a single text field;
  this plan does not parse sections.
- The wake retrieval query includes the trigger and a bounded reason (at most 500
  characters) in addition to the existing inputs; the query stays under the
  existing 2,000-byte cap.
- The wake brief includes at most 8 terminal wakes, each one line, inside a 2 KiB
  section; the line carries the state, trigger, `productive`, error code and at
  most three distinct tool labels. No brief text and no memory text is copied
  into the section.
- The composition order is `summary`, `continuity`, `recent outcomes`, `tail`,
  `memory` for both profiles; every cut keeps its `[truncated]` marker and the
  overall 68 KiB (wake) / 96 KiB (chat) caps.
- The context preview is read-only and never creates a run, message, snapshot or
  job.
- Scope isolation is unchanged: outcomes and continuity belong to one bot.

Non-goals:

- Structured continuity sections, a parser, or a per-section editor.
- A new memory store, semantic retrieval or a change to the memory block.
- Changing the dream cadence, the 8 KiB cap or the 3-call continuity budget.
- Auto-applying a previous note (restore is a display action, not a write path in
  this milestone).
- A model-writable memory path (Bots M013).

## 5. Expected changes

### 5.1 Migration 0035 and continuity rotation

```sql
ALTER TABLE bots ADD COLUMN previous_continuity TEXT;
ALTER TABLE bots ADD COLUMN previous_continuity_at_ms INTEGER;
ALTER TABLE bots ADD COLUMN continuity_refusals INTEGER NOT NULL DEFAULT 0;
```

- `set_bot_continuity(id, text, allow_shrink)` becomes one immediate transaction:
  read the current note and size; if the shrink rule refuses, increment
  `continuity_refusals` and return `BOT_CONTINUITY_SHRINK_REFUSED`; otherwise
  rotate `continuity` into `previous_continuity` with `updated_at_ms`, write the
  new text, increment `continuity_version`, and return the state including the
  previous note.
- `BotMemoryState` gains `previous_continuity`,
  `previous_continuity_at_ms`, `continuity_refusals`.
- The `set_bot_continuity` tool gains `allow_shrink` (boolean, default false) and
  its result reports the version, the new size, the previous size and whether the
  shrink was allowed. The dream brief explains the guard and tells the model to
  set `allow_shrink=true` only when it is deliberately pruning stale loops.

### 5.2 Trigger-aware recall

- Add `WakeRecall { trigger: String, reason: String }`; `build_bot_context` gains
  `recall: Option<&WakeRecall>`.
- `memory_query` appends `"<trigger>: <reason>"` (bounded to 500 characters) after
  the pending text and recent turns, before the continuity excerpt. The total
  query stays under 2,000 bytes.
- `brief_context` passes the current wake's trigger and reason; the chat profile
  passes `None` (the owner's pending message is its signal).
- `context_preview` accepts `profile=wake|chat` and an optional `reason`
  (2,000-character bound); `wake` builds a `WakeRecall` from the reason and shows
  the wake sections. It also accepts an optional `pending_message_id` so the chat
  preview can exclude the pending message and retrieve with it, matching the run.

### 5.3 Recent outcomes

- `BriefContext` gains `recent_outcomes: Vec<String>`.
- `brief_context` loads up to 12 recent wakes (`list_bot_wakes`), selects
  terminal states (`completed|failed|cancelled|skipped`) up to 8, and renders one
  line each:
  `- <local time> · <trigger> · <state> · <productive|idle> · <error_code or "ok"> · <reason, 120 chars>`.
- Tool labels: one bounded batch query over `run_events` for the selected
  `run_id`s, `json_extract(event_json,'$.event.type')='tool_activity'`, distinct
  `label`, at most 3 per run. A missing label renders nothing.
- The section is capped at 2 KiB and placed after continuity. Open wakes remain
  in the existing "Open loops" section; terminal wakes never appear there.
- The composition order becomes summary, continuity, recent outcomes, tail,
  memory for both profiles. `sections` metadata keeps the same section names plus
  `outcomes`, so the Context panel renders it generically.

### 5.4 Web

- `BotMemoryPanel.svelte` gains a collapsed "Previous note (v{n-1})" disclosure
  with its timestamp and the refusal count ("{n} rewrites refused by the shrink
  guard"). The current note keeps its existing display.
- The Context panel shows the new `outcomes` section and the new order; its tests
  update. The panel's detail string states the count and the cap.
- No new route; `GET /api/v1/bots/{id}/continuity` returns the new fields.

## 6. Ordered work packages

- WP1 — Migration 0035, `BotMemoryState` fields, `set_bot_continuity` rotation and
  shrink guard, store tests.
- WP2 — Tool `allow_shrink`, typed refusal, dream-brief wording, handler tests.
- WP3 — `WakeRecall`, `memory_query` hint, call sites, retrieval tests.
- WP4 — Recent-outcomes query/render, section order, brief tests.
- WP5 — Preview `profile`/`reason`/`pending_message_id`, web panel, panel tests.
- WP6 — Docs, roadmap, registry, closure.

## 7. Crash, cancel, error and concurrency semantics

- Rotation and the new text commit in one immediate transaction; a crash leaves
  either the old state or the new state, never a note with a missing previous
  text.
- A refused write increments the counter and commits; the current and previous
  notes are unchanged.
- Two concurrent writes serialize on the immediate transaction; the second sees
  the first as `previous_continuity`, so the newest write always has the prior
  note available.
- A missing tool label or a deleted run renders `ok`/nothing; the section never
  fails the brief.
- A preview with an unknown `profile` returns 400; a reason over the bound is
  truncated with a marker, never rejected.
- A wake that is terminal but has no `run_id` (skipped) renders without tools.

## 8. Migration and compatibility

Migration `0035` is additive. Existing bots get `previous_continuity=NULL`,
`previous_continuity_at_ms=NULL` and `continuity_refusals=0`; the first write
after the upgrade has no previous note, so the shrink guard does not fire. The
continuity route adds fields; an older web build ignores them. The tool's new
optional parameter is backward compatible. The composition order changes for
both profiles; the context preview and the tests are the only consumers that
assert order. A bot with no terminal wakes shows no outcomes section.

## 9. Focused tests

- Store: v1→v2 keeps v1 as previous; v3 keeps v2; a refusal leaves both texts and
  increments the counter; a 1,000-byte note to 300 bytes is refused without
  `allow_shrink` and accepted with it; a 400-byte note to 200 bytes is allowed
  (below the 512-byte floor); the 8 KiB cap still refuses an oversized note.
- Tool: the refusal returns `continuity_shrink_refused` with both sizes; the
  accepted result reports the version and the previous size; the 3-call budget is
  unchanged.
- Recall: a wake with reason `disk full on /var` retrieves the disk memory and not
  the deploy memory; a wake with no reason falls back to the continuity note; the
  query never exceeds 2,000 bytes; a chat with a pending message is unchanged.
- Outcomes: 8 terminal wakes render 8 lines; a 9th is dropped; open wakes stay in
  open loops; a failed wake shows its error code; a skipped wake renders; tool
  labels are distinct and capped at 3; the section is capped at 2 KiB and marks a
  cut.
- Order: the wake and chat sections are summary, continuity, outcomes, tail,
  memory; the total stays under the profile cap.
- Preview: `profile=wake&reason=...` returns the wake sections; a
  `pending_message_id` excludes that message from the tail and includes it in the
  query; the preview writes nothing.
- Web: the previous-note disclosure, the refusal count, the outcomes section and
  the order.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`npm --prefix web run check`; `npm --prefix web run test`; `npm --prefix web run
build`. Browser gate: with a fixture provider, write a note, write a second note,
and confirm the Memory panel shows the previous note and version; force a
shrinking rewrite and confirm the refusal count and the unchanged note; open the
Context panel for a wake and confirm the outcomes section and the order. Restart
evidence: a note written before a restart keeps its previous note after the
restart.

## 11. Documentation

`architecture/bots.md` gains the continuity history and shrink guard, the
trigger-aware recall, the outcomes section, the composition order and the preview
parameters. `plans/001-terminology-and-domain-model.md` gains **wake outcome** if
the UI uses the term. The bots roadmap and registry are updated; the closure
record records the browser capture, the retrieval probe and the migration
evidence.

## 12. Acceptance criteria

- A continuity write retains the previous note; a catastrophic shrink is refused
  by default, can be explicitly allowed, and is visible to the owner.
- A wake retrieves against its trigger and reason; the query and section stay
  bounded.
- Terminal wake outcomes are visible in the brief and the Context panel, with
  state, productive flag, error code and bounded tool labels.
- The preview can show the wake composition and match the run's pending message.
- All gates pass.

## 13. Stop conditions

Stop for: a lost previous note; a silent shrink; an unbounded outcomes section;
brief or memory text copied into the outcomes section; a wake reason that pushes
the query over its cap; a preview that writes; a composition that exceeds the
profile cap; a continuity write that is not atomic.

## 14. Closure and handoff

Closure requires `plans/closure/bots/012-status.md` with a
requirements-to-evidence matrix, exact commands and results, a browser capture of
the previous note/refusal/outcomes, a retrieval probe for a reason-bearing wake,
the migration upgrade evidence, and known risks (the shrink guard is a size
heuristic, not a semantic diff; tool labels are display strings, not tool names).
Then update the bots roadmap and registry, and inspect Bots M013 and Memory M010
for readiness.
