# Memory M009 — Bot memory evidence boundary, authoritative snapshot and extraction accounting

Status: **closed**, 2026-11-16, at schema 34. Corrective pass for the bot memory
boundary found by the 2026-11-16 bot-memory research review. References Bots
M004/M008 and Memory M006. Owns migration `0034`; it landed before Bots M012
(`0035`) and M013 (`0036`), so both numbers stand. Closure record:
[009-status](../../closure/memory/009-status.md).

Repository baseline: `32612e3a4f265dcacf8b31542cc20f073a3f990e` (schema 33, clean
tree apart from the untracked `.worktrees/` and `node_modules/`). Preserve the
existing Bots M001–M011 and Memory M001–M008 behavior; this plan is additive.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md). Applicable
ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md)
(scoped memory and provenance), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md)
(bots own a hidden memory project), [ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md)
(the bot capability boundary). Process: [planning process](../../003-planning-process.md) §5.

Primary class: correctness and security boundary.

## 1. Objective

Make three things true at once for a bot run:

1. **Server-authored text is never evidence.** A wake brief is written by EggUI,
   stored as a `user` message, and currently read by the extraction worker as if
   the owner had typed it. It must never become a memory, a quote, a
   contradiction, or a supersession.
2. **The snapshot is the prompt.** A bot run's `runs.memory_snapshot_json` must be
   the exact memory block the composition carried, so the "Used N memories"
   disclosure and the use counters describe what the model actually saw.
3. **Extraction is accounted.** The extraction provider call is made on the bot's
   behalf and must be charged once to the bot's ledger, or recorded as an
   explicit unmetered call — never silently outside the token budget.

Why the existing tests missed it: extraction tests use ordinary owner chats;
composition tests assert the rendered block but never the persisted snapshot;
budget tests cover run-originated calls only. No test crossed the bot-wake,
extraction and ledger boundaries together.

## 2. Readiness and dependencies

HARD: Memory M006 (evidence roles, verbatim quotes, taint), Bots M004 (the bot's
hidden folder is its memory scope), Bots M008 (the composed `chat`/`wake`
profiles). Bots M011 is closed and unaffected.

INTERFACE: `bots::context::build_bot_context`, `ComposedBotContext`,
`MemoryComposition` (`crates/eggui-server/src/bots/context.rs`); `memory::prepare`
and `PreparedMemory` (`crates/eggui-server/src/memory.rs`); `MemorySnapshot`,
`set_run_memory_snapshot`, `record_memory_sources` (the run-completion path in
`crates/eggui-store/src/lib.rs`); `memory_worker::transcript_segments`,
`resolve_quote`, `memory_message_taint`; `charge_bot_call` and `bot_usage_calls`
(`crates/eggui-store/migrations/0027_bot_budget.sql`); the bot budget route and
`BotBudgetEditor.svelte`.

OPERATIONAL: a bot with memory enabled and a model binding; a fixture provider
for Rust and browser gates; no live model call is required for acceptance.

## 3. Inspected current-state evidence

- A wake is stored as a `user` message: `begin_run` receives `user_content: brief`
  (`crates/eggui-server/src/bots/wakes.rs:606`, `:612`). `wake_provider_content`
  later reads the latest user message and comments that "the brief is already
  stored" (`crates/eggui-server/src/main.rs:11055`).
- `transcript_segments` maps every `user` message to `SegmentRole::Owner` with no
  marker check (`crates/eggui-server/src/memory_worker.rs:374-386`). The context
  tail and compaction both skip `[bot-wake-brief]`
  (`crates/eggui-server/src/bots/context.rs:409`,
  `crates/eggui-server/src/bots/compaction.rs:151`), so extraction is the odd one
  out.
- `memory::prepare` runs for every non-deep run (`crates/eggui-server/src/main.rs:11105`)
  with `latest_user_prompt`, which is the first 1,000 characters of the latest
  user message — for a wake, the brief's identity and instructions. It persists
  the snapshot (`crates/eggui-server/src/memory.rs:485`, `:502`).
- A bot run's provider messages come from `bot_owner_messages_for_provider` or
  `wake_provider_messages`, not from the prepared block
  (`crates/eggui-server/src/main.rs:11609-11639`). The composition builds its own
  memory block and persists no snapshot.
- Run completion writes a `memory_sources` part from
  `runs.memory_snapshot_json` and increments `use_count` for every item in
  `snapshot.item_ids` (`crates/eggui-store/src/lib.rs:11874-11920`). For a bot
  run those ids are the redundant retrieval's, not the prompt's.
- `memory_tool_allowed` derives from `prepared_memory`
  (`crates/eggui-server/src/main.rs:11122`), so `memory_search` availability for a
  bot is coupled to the same redundant retrieval.
- `memory_message_taint` marks an assistant message tainted when its run has
  `run_evidence` rows or a persisted `tool_activity` event
  (`crates/eggui-store/src/lib.rs:3664-3727`). A wake that makes no tool call is
  "clean", so its own prose can be stored as assistant evidence at confidence
  `<= 0.6`.
- `bot_usage_calls` is keyed `(run_id, call_index)` and has `usage_source`
  (`provider|none`) from M007 (`crates/eggui-store/migrations/0027_bot_budget.sql`,
  `0030_bot_usage_source.sql`). `charge_bot_call` rejects a non-positive index
  (`crates/eggui-store/src/lib.rs:4726-4735`).
- `memory_worker.rs` contains no `bot_id`, `usage` or `BotUsageSink` reference:
  the extraction call is not charged and is not counted as unmetered.

## 4. Invariants and non-goals

Invariants:

- A stored message whose text starts with `[bot-wake-brief]` is **never** a
  transcript segment, a quote target, a contradiction-window row, or evidence. A
  candidate whose only verbatim match is a brief is rejected, not downgraded.
- A bot run's `runs.memory_snapshot_json` equals the memory block the provider
  received: same item ids, same order, same rendered bytes (within the existing
  64 KiB snapshot cap).
- The "Used N memories" part lists exactly the snapshot items; no item is
  disclosed that was not in the prompt.
- `use_count` counts citations when the final text cites `[mem:n]`; when it cites
  nothing, the legacy all-injected increment is preserved and documented.
  `last_used_at_ms` continues to record exposure.
- A wake's assistant output is never owner evidence. A wake that uses no tool is
  still self-generated and is tainted for extraction purposes; durable facts from
  a wake go through the M013 proposal path.
- Every provider call made on a bot's behalf is charged exactly once, including
  extraction; a response without usage is recorded as `usage_source='none'` and
  counted as unmetered.
- No memory row is hard-deleted. `evidence_role` keeps its four existing values;
  this plan adds no new role and no memory-table migration.
- Scope isolation and fail-open are unchanged: a snapshot or accounting failure
  never fails the chat, and no bot can read another bot's or project's memory.

Non-goals:

- Model-writable memory. The dream's correction path is Memory/Bots M013
  (owner-applied proposals), not this plan.
- Extracting durable facts from wake assistant output. This plan closes the
  loophole; M013 opens the audited path.
- Semantic retrieval (Memory M004 remains unauthorized).
- Changing the memory block size, ranking weights, retrieval version or the
  summary drift guard.
- A new memory UI. Only the budget diagnostics and the existing disclosure are
  touched.

## 5. Expected changes

### 5.1 Server-authored segment exclusion

- Add one shared predicate, e.g. `bots::brief::is_wake_brief(text)`, and use it in
  `transcript_segments` before the role match. The segment is skipped, so a
  candidate cannot resolve to it; `resolve_quote` therefore cannot attribute an
  owner role to it.
- Do not store a `server` evidence role. The row never exists; a new enum value
  would force a table rebuild for no audit gain. Record a bounded log line and,
  if the job diagnostics already carry counters, a `rejected_server` count; no
  schema change.
- The contradiction window is built from `Transcript::tail()`, so excluding the
  brief also removes it from the window. Add a test that a brief-only token is
  never offered as an existing memory.

### 5.2 Wake taint

- In the extraction worker, determine whether `job.run_id` is a bot wake
  (`bot_wakes.run_id = job.run_id`) and, if so, mark every assistant segment in
  that run's turn tainted regardless of tool use. Reuse the existing taint map;
  the rule is `tainted = existing || wake_run`.
- This keeps the current rejection behavior (assistant-only candidates from
  tainted turns are dropped) and removes the "clean wake prose" path. The
  proposal path in M013 is the only way a wake's discovery becomes durable.

### 5.3 Authoritative bot snapshot

- `memory_block` keeps the `Vec<MemoryScore>` it already receives and returns a
  `MemorySnapshot` built from the same items: `status='ok'`, `policy` naming the
  bot scope, `scope='project'`, `inherited_global`, `retrieval_version`,
  `item_ids`, `items`, `scores`, `weights`, `components`, `rendered_bytes`,
  `rendered`, `conversation_summary_version`.
- `ComposedBotContext` gains `memory_snapshot: MemorySnapshot` (or
  `Option<MemorySnapshot>` with a typed `unavailable` status when memory is
  omitted). `memory_items` stays for the inspector, derived from the snapshot.
- For a wake, `build_bot_brief` returns the `ComposedBotContext` (or its
  snapshot) alongside the brief; `start_wake` persists the snapshot with
  `set_run_memory_snapshot` immediately after `begin_run` returns the run id and
  before `spawn_dispatch_run`. For an owner turn,
  `bot_owner_messages_for_provider` persists it before returning the provider
  messages. A failure records `unavailable` and continues without a disclosure.
- `memory::prepare` is skipped only for the bot-composition paths
  (`bot.is_some() && scheduled_context.is_none()` and not deep research). A
  scheduled-task run inside a bot conversation keeps the ordinary prepared block
  and the ordinary snapshot. `memory_tool_allowed` for a wake or an owner turn
  uses a small policy helper (`bot_memory_eligible`) that checks the global
  pause, the conversation's `memory_enabled`, and the folder mode — the same
  three checks `memory_block` already performs; a scheduled-task run keeps the
  prepared result.
- The context preview already calls the composition; it gains no write. Its
  `memory_items` are the snapshot's items.

### 5.4 Disclosure and citation-based reinforcement

- The completion path reads the bot snapshot (already persisted) and writes the
  `memory_sources` part from `snapshot.items`; the store's existing cap (16 items
  / 16 KiB) stays.
- Add `cited_memory_item_ids(final_text, snapshot)`: parse `[mem:<n>]` tokens,
  map 1-based positions to `snapshot.item_ids`, ignore out-of-range positions,
  dedupe. If at least one resolves, increment `use_count` only for those ids;
  otherwise increment all injected ids (legacy). `last_used_at_ms` updates for
  all injected ids either way.
- Document the changed meaning of `use_count` ("times cited, or times injected
  when the model cites nothing") in `architecture/memory.md`; the ranking weight
  is unchanged.

### 5.5 Extraction accounting (migration 0034)

- Rebuild `bot_usage_calls` with a `work_source TEXT NOT NULL DEFAULT 'run'
  CHECK(work_source IN ('run','extraction','maintenance'))` column and primary key
  `(run_id, work_source, call_index)`. Existing rows become `run`; no row is lost.
  Keep `usage_source` (provider/none) as the separate M007 concept.
- `charge_bot_call` gains `work_source`; `charge_usage_event` passes `run`.
- The extraction worker resolves the bot from `job.conversation_id`
  (`bot_for_conversation`), reads the provider usage from the extraction
  response, and charges `(job.run_id, 'extraction', attempt)` where `attempt` is
  the job's attempt counter (1-based). A response without usage charges zero with
  `usage_source='none'` and increments the unmetered count. A job that never
  reaches the provider charges nothing.
- `GET /api/v1/bots/{id}` (or the budget route) returns a per-`work_source`
  breakdown for today; `BotBudgetEditor.svelte` shows "memory work" tokens and
  calls beside the existing usage/unmetered lines. A bot with no memory work
  shows nothing new.

## 6. Ordered work packages

- WP1 — Shared `is_wake_brief` predicate; exclusion in `transcript_segments`;
  wake-run taint; focused extraction tests. No migration.
- WP2 — `MemorySnapshot` from `memory_block`; `ComposedBotContext` field;
  persistence at both seams (the wake brief builder and the owner-turn provider
  messages); skip `prepare` only for the bot-composition paths;
  `bot_memory_eligible`; tool-gate tests.
- WP3 — Disclosure from the bot snapshot; citation parser; use-counter split;
  store tests.
- WP4 — Migration 0034 (ledger rebuild), `charge_bot_call` signature, extraction
  charging, budget breakdown route and panel, upgrade test.
- WP5 — Docs (`architecture/memory.md`, `architecture/bots.md`), roadmap,
  registry, closure record.

## 7. Crash, cancel, error and concurrency semantics

- Snapshot persistence is an idempotent `UPDATE runs ... WHERE id=?`; a retry
  rewrites the same bytes. A crash before the first provider call leaves no
  message and no disclosure.
- A snapshot write failure is fail-open: the run continues with no memory
  disclosure and records `unavailable` in the snapshot status; it never fails the
  chat.
- Extraction charging is idempotent by `(run_id, work_source, call_index)`. A
  retry with a new attempt charges once per attempt. A crash after the provider
  call and before the charge loses at most that one charge and logs
  `extraction_charge_lost`, the same bounded loss M007 accepted for a crash
  between the terminal event and the accounting write.
- Two extraction jobs cannot run for the same conversation at once (existing
  coalescing); the charge key still distinguishes attempts, so a replayed job
  cannot double-charge.
- A brief is immutable once stored; the exclusion reads the stored text, so a
  later edit cannot retroactively turn a brief into evidence.
- Deleting a bot cascades `bot_usage_calls` and `memory_jobs` as today; a queued
  extraction job for a deleted bot is skipped by the existing project-removed
  path.

## 8. Migration and compatibility

Migration `0034` rebuilds `bot_usage_calls` to add `work_source` and change the
primary key. It is additive in content: every existing row becomes `run`, the
indexes `bot_usage_calls_bot_day` and `bot_usage_calls_bot_source` are recreated,
and the day aggregate is unchanged. The rebuild follows the SQLite
create-copy-drop-rename pattern inside one transaction, with the foreign key to
`bots` preserved.

No memory-table migration. `evidence_role` stays
`owner|assistant|mixed|unknown`; the brief is excluded before role assignment.
An older web build ignores the new budget fields. A bot with memory disabled, a
paused bot, or a bot with no memory behaves exactly as today. The new
`memory_search` gating is behavior-preserving for eligible bots and more accurate
for ineligible ones.

## 9. Focused tests

- Extraction: a wake brief containing a unique token (e.g. `ZQX-BRIEF-TOKEN`) is
  absent from the transcript; a candidate quoting it is rejected; the token never
  appears in a stored memory or the contradiction window.
- Taint: a wake assistant message from a run with no tool calls is tainted; a
  clean owner-chat assistant message is still storable at `<= 0.6`; a tainted
  candidate cannot supersede a non-assistant item.
- Snapshot: for a bot wake and an owner turn, the persisted snapshot's
  `rendered` equals the composition's memory section body; `item_ids` order
  matches the `[mem:n]` numbering; `memory_sources` lists exactly those ids.
- Use counters: a final text citing `[mem:2]` increments only item 2; no
  citation increments all injected; an out-of-range citation is ignored; a
  citation to an item not in the snapshot is ignored.
- Tool gate: `memory_search` is absent when memory is paused, the conversation is
  incognito, or the folder mode is `off`; present when eligible; the bot run
  never calls `memory::prepare` (a test double asserts zero retrievals).
- Accounting: one extraction call charges once; a retry charges once per
  attempt; a response without usage increments the unmetered count and charges
  zero; a non-bot conversation charges nothing; the budget breakdown reports
  extraction tokens separately.
- Migration: schema 33→34 upgrade on a populated ledger preserves every row and
  the day totals; a downgrade is refused as today.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`npm --prefix web run check`; `npm --prefix web run test`; `npm --prefix web run
build`. Browser gate: a bot with memory enabled receives a wake whose brief
carries a planted token; the bot's Memory panel and the "Used N memories"
disclosure contain no such memory; the Context panel's memory items equal the
disclosure; the budget panel shows memory-work tokens after a fixture extraction.
Restart evidence: a run interrupted after snapshot persistence resumes with the
same snapshot; an interrupted extraction job recovers and charges at most once
per attempt.

## 11. Documentation

`architecture/memory.md` gains the server-authored exclusion, the wake-run taint
rule, snapshot ownership for bot runs, the citation-based use-counter meaning,
and the extraction accounting. `architecture/bots.md` gains the bot snapshot and
the budget breakdown. `plans/001-terminology-and-domain-model.md` gains
**server-authored text** only if the term is used in the UI; otherwise no new
term. The memory roadmap and registry are updated; the closure record records the
planted-token, snapshot-equality and ledger-reconciliation evidence.

## 12. Acceptance criteria

- No wake-brief text can become a memory, a quote, a contradiction or a
  supersession; a wake's clean prose is tainted; a planted token never appears.
- A bot run's snapshot equals the prompt's memory block, and the disclosure and
  use counters follow it; `memory_search` eligibility follows the bot policy, not
  a redundant retrieval.
- Extraction is charged exactly once per attempt, or explicitly unmetered, and
  the bot budget shows memory work.
- The ledger migration preserves every row and the day totals.
- All gates pass.

## 13. Stop conditions

Stop for: a brief quote stored as a memory; a wake's clean assistant prose stored;
a snapshot that differs from the prompt; a disclosure that lists an item not in
the prompt; a double charge or a vanished extraction call; a ledger migration
that loses a row or a day total; memory injected twice into a bot prompt; a
`memory_search` tool advertised while the bot's memory is off.

## 14. Closure and handoff

Closure requires `plans/closure/memory/009-status.md` with a
requirements-to-evidence matrix, exact commands and results, the planted-token
transcript test, the snapshot-equality test, a ledger reconciliation (sum of
charges equals the provider usage for a fixture run, including extraction), the
migration upgrade evidence, a browser capture of the disclosure and the budget
breakdown, and known risks (citation parsing is heuristic; a provider that omits
usage makes the charge approximate and is recorded as unmetered). Then update the
memory roadmap, the registry and the architecture, and inspect Memory M010 for
readiness.
