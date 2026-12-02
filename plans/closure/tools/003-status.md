# Tools M003 — Concurrent read-only tool execution: closure record

Status: **closed**, with the live three-fetch timing comparison not run and the
plan's §11 execution-class section absent from `architecture/tools.md`; both are
stated below. Implemented in the uncommitted working tree on 2026-12-02; commit
pending. No schema.

Plan: [003-concurrent-tool-execution](../../implementation/tools/003-concurrent-tool-execution.md).
Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md).
Decisions: [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog this
extends), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(the run budget whose semantics are unchanged), [ADR-0023](../../adrs/ADR-0023-general-mcp-client.md)
and [ADR-0022](../../adrs/ADR-0022-browser-automation-boundary.md) (MCP and browser
handlers stay exclusive).

Baseline: the plan records `e11d6f7`, schema 60. The work sits on branch
`feat/reconcile-agent-web-memory-20261122` in the uncommitted working tree; no
commit hash exists for it yet. M003 adds no migration; the untracked
`0061_memory_episode_fts.sql` in the same tree belongs to the concurrent memory
work, not to this milestone.

## Implementation scope

- **Catalog types.** `ToolExecution` at `crates/eggui-server/src/tools/catalog.rs:324`
  with `#[default] Exclusive` and `ConcurrentRead`; `ToolBudgetClass` at
  `:334` with `Calls`, `Searches`, `Fetches`, `MemorySearches` and `None`.
  Both are fields on `ToolSpec` (`:360` and `:362`) and are re-exported from
  `crates/eggui-server/src/tools/mod.rs:25-26`.
- **Family resolution.** `family_for` (`catalog.rs:1185`) maps a plugin, MCP or
  browser tool name to its family entry, so the registry lookup also covers
  dynamically named tools.
- **Handler registry.** `TOOL_HANDLER_REGISTRY` (`main.rs:13807`) is a closed
  `&[(&str, ToolHandler)]` keyed by catalog id. `tool_handler_for`
  (`main.rs:13863`) resolves a call name through `family_for` and then the table.
  The old `if name == ...` chain is now the body of
  `execute_tool_calls_sequential` (`main.rs:13940`), which keeps the existing
  per-call guard, wake pacing and budget checks.
- **Dispatcher.** `execute_tool_calls` (`main.rs:13870`) walks the calls and
  splits maximal runs of `ConcurrentRead` entries from single `Exclusive`
  entries. A lone concurrent-class call runs through the sequential path; a run
  of two or more goes to `execute_concurrent_read_batch` (`main.rs:13576`). An
  exclusive call is a barrier: the next batch cannot start until it returns.
- **Reservation.** `ConcurrentToolReservation` (`main.rs:13539`) and
  `concurrent_read_budget_preflight` (`main.rs:13552`) reserve each call's
  search, memory-search or attachment slot synchronously, in call order, before
  any future is polled. A call without headroom keeps the existing refusal path
  and does not join the batch.
- **Polling and merge.** The batch is polled with
  `futures_util::stream::iter(...).buffered(MAX_CONCURRENT_READ_TOOLS)`
  (`main.rs:13673`), where `MAX_CONCURRENT_READ_TOOLS = 4` (`main.rs:176`).
  Buffered preserves input order; the collection and merge loop immediately after
  it appends messages, counters and buffered activity events in call order, and a
  cancellation stops collecting and drops the remaining futures.

### Final classification

| Tool | Execution | Budget class | Catalog entry |
|---|---|---|---|
| `web_search` | `ConcurrentRead` | `Searches` | `catalog.rs:405`, `:415` |
| `knowledge_brief` | `ConcurrentRead` | `Searches` | `catalog.rs:433`, `:443` |
| `memory_search` | `ConcurrentRead` | `MemorySearches` | `catalog.rs:461`, `:471` |
| `list_attachments` | `ConcurrentRead` | `Calls` | `catalog.rs:533`, `:545` |
| `web_fetch` | `Exclusive` | `Fetches` | `catalog.rs:419`, `:429` |
| `bot_check` | `Exclusive` | `None` | `catalog.rs:749`, `:759` |
| `search_attachments` | `Exclusive` | `Calls` | `catalog.rs:549`, `:561` |
| `read_attachment` | `Exclusive` | `Calls` | `catalog.rs:565`, `:577` |
| `workspace_list` | `Exclusive` | `Calls` | `catalog.rs:623`, `:633` |
| `workspace_read` | `Exclusive` | `Calls` | `catalog.rs:637`, `:647` |
| `workspace_search` | `Exclusive` | `Calls` | `catalog.rs:679`, `:689` |

Every other catalog entry is `Exclusive`, which is the type's default.

## Requirements to evidence

Plan §12, all seven items.

| # | Acceptance | Status | Evidence |
|---|---|---|---|
| 1 | A maximal run of concurrent-safe calls executes with a wall clock well below the serial sum, and the bound is never exceeded. | PARTIAL | The bound half is asserted by `concurrent_searches_overlap_with_a_strict_four_call_bound` (`main.rs:42294`), which drives more than four searches and checks the observed in-flight count never exceeds `MAX_CONCURRENT_READ_TOOLS`. The timing half was NOT measured: no live three-fetch wall-clock comparison was run. |
| 2 | Messages, counters, gaps and activity events are identical to the sequential path for a fixed scenario. | PASS | `mixed_concurrent_dispatch_matches_sequential_execution` (`main.rs:42618`) drives the same six-call mixed scenario (three briefs, two memory searches, one memory write) through `execute_tool_calls` and `execute_tool_calls_sequential` and compares messages, every `tool_call_id`, nine counters, and each event's version, sequence and full payload. Only `run_id` is excluded, because the two paths use separate runs. |
| 3 | A mutating call is never overlapped, and a call after it observes its effect. | PASS | `exclusive_memory_write_is_a_barrier_between_reads_and_visible_afterward` (`main.rs:42500`): read, write, read. The events are sequences 1, 2, 3; the write's activity is sequence 2; the second read returns the new row. |
| 4 | Budget reservation makes a batch's accept/refuse decision deterministic and equal to the serial decision. | PASS | `concurrent_search_reservations_preserve_the_one_slot_budget_order` (`main.rs:42796`) sets `tools.budget.searches = 1` and asserts the first call in call order is accepted and the second is refused with the existing budget message. |
| 5 | Cancellation and deadline behaviour are unchanged. | PARTIAL | Cancellation: `cancellation_drops_pending_concurrent_effects_and_events` (`main.rs:42376`) asserts collected messages survive and no effect or event is merged for a dropped call. Deadline: no focused concurrent-deadline test was added; each batched call still runs through `execute_tool_calls_sequential`, whose `clock.expired()` check is unchanged, but that path is not directly asserted by a new test. |
| 6 | Every catalog entry has a handler and an execution class, asserted by test. | PASS | `tool_handler_registry_covers_catalog_and_concurrent_reads` (`main.rs:30457`) asserts exactly one handler per catalog entry, no handler outside the catalog, family-name resolution, and that every `ConcurrentRead` entry is one of the four approved handlers. `concurrent_read_allowlist_is_closed_and_budgeted` (`catalog.rs:1224`) asserts the closed allowlist and its budget classes. |
| 7 | The full gate set passes. | PASS | Every listed command is green (below). |

## Gates

Run by the parent on the final tree. The tree is uncommitted, so there is no
commit to name.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0. |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0. |
| `cargo test -p eggui-server -- --test-threads=1` | 1,023 passed, 0 failed, 6 ignored. |
The delivered tree, after this milestone's closure follow-up added its own test, reports
server 1,025 passed, 0 failed, 6 ignored against store 334.
| `cargo test -p eggui-store -- --test-threads=1` | 334 passed, 0 failed (run earlier in the same wave). |
| `cargo test -p eggui-server 'concurrent_'` | 9 passed, 0 failed. |

The two follow-up tests `exclusive_memory_write_is_a_barrier_between_reads_and_visible_afterward`
and `mixed_concurrent_dispatch_matches_sequential_execution` were also run
individually by the parent and passed. Ordered attachment-list results and
activity are covered by `concurrent_attachment_lists_keep_result_and_activity_order`
(`main.rs:42432`).

## Deviations recorded

1. **`bot_check` is `Exclusive`, not `ConcurrentRead` as §5 proposed.** Its
   schema is `action`-driven (create, update, pause, resume, delete, run_now) and
   it mutates schedule state, so it fails the plan's own definition.
2. **`web_fetch` is `Exclusive`.** It reads the run's `search_hits`, so a fetch
   batched with an earlier search in the same turn could not see that search's
   reserved hits. **The headline "several fetches in parallel" case is therefore
   not delivered.** What is delivered is concurrent search, knowledge-brief,
   memory-search and attachment-list batches; a multi-URL fetch still runs as one
   exclusive call and keeps its existing internal batching.
3. **`search_attachments` and `read_attachment` are `Exclusive`.** They share a
   cumulative attachment character budget, so overlapping them could change the
   budget outcome.
4. **`workspace_list`, `workspace_read` and `workspace_search` are `Exclusive`.**
   The coding supervisor touches workspace `last_used_at_ms` even on a read, which
   is owner-visible state.
5. **§13's stop condition was followed.** Each of the above was reclassified
   rather than having the definition of `ConcurrentRead` relaxed.
6. **The §11 execution-class documentation is missing.**
   `architecture/tools.md` has no "Execution classes" section and no mention of
   overlap, barriers, parallelism or `ConcurrentRead`; a case-insensitive search
   for those terms across `architecture/` returns no match. This is a
   documentation gap in the delivered work, not a behaviour defect, and it was
   not papered over in this record.

## Known limits

- **No live three-fetch wall-clock comparison.** The gate is the ordered
  equivalence test; the timing claim in §1/§12.1 is unmeasured.
- **The equivalence test uses two separate runs** and therefore excludes
  `run_id` from the event comparison; every other event field, including
  sequence and payload, is compared.
- **The concurrency bound is 4** and is a constant, not a setting. A single turn
  cannot open more than four concurrent read handlers.
- **Only batches of two or more overlap.** A lone `ConcurrentRead` call takes the
  sequential path, which is a deliberate simplification and is covered by the
  same ordered merge.
- **No concurrent deadline test.** Deadline expiry inside a batched call reuses
  the sequential handler's existing check; the focused suite asserts cancellation
  but not deadline expiry during a batch.
- **The `'concurrent_'` filter also matches tests outside this milestone's core
  naming** (for example the handler-registry test); the specific tests relied on
  are named in the matrix.

## Handoff

A future plan may expose the concurrency bound as a setting; this plan
deliberately does not, because one constant is easier to reason about than a knob
nobody has needed. The immediate follow-up is the §11 documentation: add the
execution-class section to `architecture/tools.md` (exclusive by default,
concurrent-read as a closed allowlist, the barrier rule, the bound of four and the
reservation rule). Recommendation: **closed** for code, tests and gates, with the
live timing comparison, the concurrent-deadline test and the §11 docs listed as
the remaining evidence and documentation gaps.
