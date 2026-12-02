# Tools M003 — Concurrent read-only tool execution

Status: **closed** (2026-12-02): implemented in the uncommitted working tree on 2026-12-02; commit pending. See [closure record](../../closure/tools/003-status.md). No schema.
Repository baseline `e11d6f7`, schema 60. Companion research:
[2026-12-01 audit](../../research/2026-12-01-bot-memory-delegation-and-tool-use-audit.md) (F5, F7).
Primary class: performance, maintainability.

Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md).
Applicable decisions: [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog this
extends), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(the run budget whose semantics must not change), [ADR-0023](../../adrs/ADR-0023-general-mcp-client.md)
(MCP handlers stay exclusive), [ADR-0022](../../adrs/ADR-0022-browser-automation-boundary.md)
(browser handlers stay exclusive). Process: [planning process](../../003-planning-process.md) §2.

## 1. Objective

Independent read-only tool calls emitted in one assistant turn execute concurrently under a
small fixed bound, with their results and all counter effects applied in the model's call
order. A mutating call remains a barrier: nothing after it runs before it finishes. The
wall clock a run spends on several fetches or workspace reads falls from their sum to
roughly their maximum, without changing any budget outcome.

The same pass extracts the name-matching dispatch into one handler table, so a tool's
execution class and its budget class are declared once and the compiler-adjacent test can
prove every catalog entry has a handler.

## 2. Readiness and dependencies

- **Hard:** [Tools M002](002-tool-result-integrity.md) closed. Extracting handlers while a
  raw payload cut is still in place would spread the defect.
- **Interface:** `execute_tool_calls` (`crates/eggui-server/src/main.rs:13236`),
  `ToolSpec` and `ToolSet` (`crates/eggui-server/src/tools/catalog.rs`,
  `tools/mod.rs`), `ToolRunState`, `ToolCallReady`, `append_activity`,
  `next_event_sequence`, and the run loop's tool branch
  (`main.rs:16623-16690`).
- **Soft:** [Tools M002] shapes the payload helper the extracted handlers call.
- **Operational:** none. `futures-util = "0.3"` is already a dependency
  (`crates/eggui-server/Cargo.toml:28`), so no new crate is introduced.

## 3. Inspected current-state evidence

- `execute_tool_calls` iterates `for call in calls` and awaits each branch in turn
  (`main.rs:13236-13260`). There is no concurrency today.
- Every branch shares `&mut ToolRunState`: search and fetch counters, `search_hits`,
  `evidence_meta`, `gaps`, `attachment_tools.file_calls`, `memory_searches`,
  `memory_mutations`, `subagent_provider_requests`, `escalated`, `max_tier` and
  `pending_escalation`.
- The tool-call budget is charged before execution: `tool_calls_used` is incremented by
  `calls.len()` in the run loop (`main.rs:16624`), and `allows_tools` is checked before the
  next provider request (`web_search.rs:234-237`). Per-tool counters are checked and
  incremented inside the branches, for example `tools.search_count >= tools.budget.searches`
  and `tools.memory_searches >= 4`.
- `append_activity` writes a run event per call and `next_event_sequence` allocates a
  monotonic sequence, so concurrent emission would interleave the transcript.
- `web_fetch` already accepts a URL array and caps each body with `truncate_payload`
  (`main.rs:14406-14416`, `:8126`), which is why it is the least urgent read path and also
  the proof that batching is acceptable to the provider contract.
- Catalog: 52 entries (`tools/catalog.rs`); definitions are produced by
  `tool_definition_candidates` (`main.rs:6310-6357`) and `run_tool_definitions_with`
  (`:6362-6370`). Adding a tool currently edits the catalog, the definition map and the
  dispatch chain; the completeness test covers the first two.
- Handlers that hold external session state — `browser_*` (`browser/tools.rs`),
  `mcp__*` (`mcp`), `plugin__*` (`plugins.rs`), `build_software`
  (`coding/tools.rs`), `research` (`search_worker.rs`) — are not safe to overlap with
  themselves and stay exclusive.

## 4. Invariants and non-goals

Invariants:

- Call order is the model's order. Results are appended in that order whatever order the
  futures complete in.
- A mutating call is a barrier. Only a maximal run of consecutive concurrent-safe calls may
  overlap.
- No budget outcome changes. A batch reserves each call's budget class before any future is
  polled, so two searches cannot both pass a check that leaves one slot.
- `tool_calls_used` is still charged by `calls.len()` before execution.
- Activity events remain in call order and sequence-monotonic.
- Cancellation drops the remaining futures and returns the messages already collected, as
  today.
- The catalog stays the single source of truth; a tool declares its execution class and
  budget class there.

Non-goals:

- No concurrent mutation, no concurrent MCP, plugin, browser, coding or research worker.
- No new concurrency setting; the bound is a constant with a stated rationale.
- No streaming of partial tool results.
- No change to any tool's output, budget size or deadline.
- No automatic retry of a failed call inside a batch.
- No parallel provider requests; one assistant turn still yields one provider request.

## 5. Expected changes

**Catalog.** `ToolSpec` gains:

```rust
pub execution: ToolExecution, // Exclusive (default) | ConcurrentRead
pub budget: ToolBudgetClass,  // Calls | Searches | Fetches | MemorySearches | None
```

Family entries (`plugin`, `mcp`, `browser`) and `research`, `build_software`,
`workspace_write`, `workspace_edit`, `workspace_exec`, `write_document`,
`edit_document`, `schedule_task`, `notify_owner`, `ask_question`, every agent-surface
tool and every memory write are `Exclusive`. The read-only set is `web_search`,
`knowledge_brief`, `web_fetch`, `memory_search`, `list_attachments`,
`search_attachments`, `read_attachment`, `workspace_list`, `workspace_read`,
`workspace_search` and `bot_check`.

`ConcurrentRead` means: no mutation of agent, bot, conversation, tool-set or schedule
state; any database write is an independent row keyed by the call's own evidence or
attachment id; and the handler holds no external session. `web_search` and `web_fetch`
qualify because their evidence rows are keyed per call.

**Effect separation.** Each concurrent handler returns `(ChatMessage, ToolEffects)`.
`ToolEffects` carries the counter deltas, the `search_hits` and `evidence_meta` inserts, the
gap strings, the attachment call count and the activity labels. Merging is a pure function
applied in call order.

**Dispatcher.** `execute_tool_calls` becomes:

1. Walk `calls` and split into maximal runs of `ConcurrentRead` entries and single
   `Exclusive` entries.
2. For a concurrent run, reserve each call's budget class synchronously; a call without
   headroom becomes a refusal message in its own position and does not join the batch.
3. Emit one start activity per accepted call in call order.
4. Poll the accepted futures with `futures_util::stream::iter(...).buffered(MAX_CONCURRENT_READ_TOOLS)`,
   preserving order; collect `(index, message, effects)`.
5. Emit one result activity per call in call order and merge effects in call order.
6. Run an exclusive call exactly as today.

`MAX_CONCURRENT_READ_TOOLS = 4`, the same order of magnitude as the existing three-worker
search concurrency and low enough that a single turn cannot open a dozen sockets.

**Handler table.** The `if name == ...` chain becomes a lookup from catalog id to an
`async fn` pointer or a small `match` on a typed `ToolId` parsed once from the name. The
completeness test gains: every catalog entry with a definition has a handler; every handler
names a catalog entry; every `ConcurrentRead` entry is also `budget`-classified.

## 6. Ordered work packages

- **WP1 — Classification.** Add `ToolExecution` and `ToolBudgetClass` to `ToolSpec`, fill
  every entry, and add the completeness assertions. No behaviour change. *Verifiable when:*
  the catalog test fails if a new entry omits a class or a read-only entry names an
  exclusive-only handler.
- **WP2 — Effect extraction.** Move each concurrent branch out of `execute_tool_calls` into
  a handler returning `(ChatMessage, ToolEffects)`; the dispatcher runs them sequentially
  and merges in order. *Verifiable when:* every existing server test is green with no
  observable difference.
- **WP3 — Bulk extraction.** Move the remaining branches into the same table without
  changing them. *Verifiable when:* the old if-chain is gone and the handler-completeness
  test passes.
- **WP4 — Concurrent run.** Splitting, reservation, ordered polling, ordered activities and
  the merge. *Verifiable when:* the focused tests below pass and a three-fetch wall clock
  is close to one fetch rather than three.
- **WP5 — Docs and registry.** `architecture/tools.md` states the execution classes and the
  barrier rule; the roadmap and registry record the milestone.

## 7. Crash, cancel, error and concurrency semantics

- A panic in one handler is contained by the existing task boundary; do not add
  `catch_unwind` in the batch. A handler that returns an error message yields it in its own
  position.
- A cancel signal drops the remaining futures; messages already collected are returned and
  no counter is merged for a dropped call. This matches today's early return.
- A deadline expiry inside a handler produces its existing message; a sibling in the batch
  is unaffected.
- Two searches in one batch with one remaining search slot: the first in call order is
  accepted, the second is refused with the existing budget message. The reservation happens
  before any future is polled, so the outcome is deterministic.
- A batch never spans a mutating call. The sequence read, write, read runs the write alone.
- Activity sequence numbers are allocated in call order, so a reconnecting client sees the
  same order it would have seen serially.

## 8. Migration and compatibility

No schema, no route, no setting. A provider sees no change: the tool list, the results and
their order are identical. A client sees activity events in the same order, possibly
slightly later for a batch. Stored transcripts are unchanged. Rollback is deleting the
concurrency step: WP1–WP3 are behaviour-preserving and can stay.

## 9. Focused tests

- Order: three read-only calls with synthetic descending delays return messages in call
  order.
- Barrier: read, write, read never overlaps the write; the write's effect is visible to the
  second read.
- Reservation: two fetches with one fetch slot left produce one result and one budget
  refusal, in call order.
- Cancellation: a cancel during a batch returns the collected messages and merges no effect
  for a dropped call.
- Activities: start and result events are sequence-monotonic and in call order.
- Equivalence: a mixed scenario produces byte-identical messages and identical counters
  compared with the sequential path.
- Classification: every `ConcurrentRead` entry's handler is on the approved list; a new
  entry defaults to `Exclusive`.

## 10. Broad tests and verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server -- --test-threads=1
cargo test -p eggui-store -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Live check: with Eggsearch running, ask a question that requires three separate `web_fetch`
calls in one turn and compare the run's recorded wall clock against the pre-change build.
The number is evidence, not a gate; the gate is the ordered-equivalence test.

## 11. Docs

`architecture/tools.md` gains an "Execution classes" section: exclusive by default,
concurrent-read as an allowlist, the barrier rule, the bound and the reservation rule.
`architecture/search-integration.md` notes that a multi-fetch turn may overlap but keeps
its per-URL bound. The tools roadmap and the registry record M003.

## 12. Acceptance

1. A maximal run of concurrent-safe calls executes with a wall clock well below the serial
   sum, and the bound is never exceeded.
2. Messages, counters, gaps and activity events are identical to the sequential path for a
   fixed scenario.
3. A mutating call is never overlapped, and a call after it observes its effect.
4. Budget reservation makes a batch's accept/refuse decision deterministic and equal to the
   serial decision.
5. Cancellation and deadline behaviour are unchanged.
6. Every catalog entry has a handler and an execution class, asserted by test.
7. The full gate set passes.

## 13. Stop conditions

- A handler classified `ConcurrentRead` turns out to mutate owner-visible state or hold
  external session state; reclassify it, do not relax the definition.
- Effect extraction cannot be expressed without cloning `ToolRunState` in a way that loses
  a counter or an evidence map.
- A batch can change a budget outcome compared with serial execution.
- Concurrency makes a run exceed its deadline because the batch opens more work than the
  clock allows; lower the bound or keep the exclusive ordering.
- The handler table would require a dynamic dispatch the codebase's Clippy policy rejects.

## 14. Closure evidence and handoff

Closure record at `plans/closure/tools/003-status.md` with a requirements-to-evidence
matrix for the seven acceptance items, the exact commands and results, the ordered
equivalence test, the three-fetch timing comparison, and the classification table. Handoff:
a future plan may expose the concurrency bound as a setting; this plan deliberately does
not, because a single constant is easier to reason about than a knob nobody has needed.
