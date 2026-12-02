# A012 — Delegated handoff legibility

Status: **closed** (2026-12-02), implemented in the uncommitted working tree; commit pending; closure record at [plans/closure/autonomy/012-status.md](../../closure/autonomy/012-status.md). No schema.
Repository baseline `e11d6f7`, schema 60. Companion research:
[2026-12-01 audit](../../research/2026-12-01-bot-memory-delegation-and-tool-use-audit.md) (F1, F2, F9).
Primary class: corrective, delegation.

Source roadmap: [autonomy-roadmap](../../subsystems/autonomy-roadmap.md) and
[bots-roadmap](../../subsystems/bots-roadmap.md).
Applicable decisions: [ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md)
(hierarchy and delegation), [ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md)
(delegated budgets and tools), [ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md)
(agent memory), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (the
root's wake path). Corrects [Bots M017](../bots/017-agent-context-continuity.md)
and extends the handoff contract of [Bots M022](../bots/022-orchestrator-steering.md).
Process: [planning process](../../003-planning-process.md) §5 (corrective work).

## 1. Objective

A parent can see what a delegated child actually did, and a child receives what it was
asked to do. Concretely:

1. The assembled agent context never drops the child's instructions or its open messages;
   every section has its own bound and every omission is named.
2. A parent can read a child's structured result after the wake, without first recording a
   verification decision, within the same tree-scoped authorization that already governs
   the item.

## 2. Readiness and dependencies

- **Hard:** none. Bots M017 is closed; this plan is its corrective.
- **Interface:** `build_agent_context` (`crates/eggui-server/src/agents.rs:2284`),
  `render_agent_memory_block` (`:2202`), `handle_report_parent` (`:3274`),
  `wake_reason` (`:2792`), `agent_in_subtree` (`:4620`), the agent tool dispatch
  (`:2832`), `report_agent_item` and `verify_task_item`
  (`crates/eggui-store/src/agents.rs:1498`, `:6219`), the catalog
  (`crates/eggui-server/src/tools/catalog.rs`), and the `agent_messages` row shape.
- **Soft:** [Tools M002](../tools/002-tool-result-integrity.md) supplies the bounded-payload helper
  for `read_task_result`; until it lands, the handler applies its own bound.
- **Operational:** a scratch data directory and a two-level delegation fixture; no live
  provider run is required for the acceptance gate.

## 3. Inspected current-state evidence

- `build_agent_context` pushes, in order: agent identity, parent and its instructions, the
  current item (goal, acceptance, budget, deadline), the group and its blackboard (3,650
  bytes), candidate notes, agent memory (up to 8 KiB through `MEMORY_BLOCK_BYTES`,
  `agents.rs:2209`), playbooks, the child's own `Instructions:`, the effective tool list
  and removals, the daily-budget line, the memory-write instruction, and up to 20 open
  internal messages.
- It then joins the sections and, when the text exceeds 16 KiB, keeps the **first** 15,900
  characters and appends `[truncated]` (`:2485-2491`). The dropped tail is exactly the
  instructions, the budget line, the memory-write instruction and the messages.
- The optional sections can consume the whole budget before the tail: a delegated goal may
  be 8,000 characters (the `delegate_agent` schema), acceptance 4,000, the blackboard
  3,650 and memory 8,192.
- `report_agent_item` stores the structured result (up to 32 KiB) on the item and inserts a
  report message whose body is the `summary` field, cut to 16,000 characters
  (`crates/eggui-store/src/agents.rs:1521-1525`).
- `handle_report_parent` wakes the parent with `wake_reason`, which is that body cut to
  2,000 characters (`crates/eggui-server/src/agents.rs:2792-2805`), then calls
  `close_agent_message(..., "closed")` in the same handler (`:3274-3352`).
- `build_agent_context` renders only `status = "open"` messages, so a closed report never
  appears in a later parent context. The only model-facing path to the full result is the
  response to `task_verify` (`crates/eggui-store/src/agents.rs:6219-6272`), which returns
  the item **after** the decision.
- The owner surfaces can read `result_json`: the task-group export renders it, and the
  console shows the item. The model has no equivalent.
- Bots M017 §4 asserted "handoff caps stay" and its tests measured reports and wake
  reasons; no test asserted that a maximal optional context leaves the required sections
  intact. That is the gap this corrective closes.
- `build_agent_context` calls `agent_spent_today` twice in one format expression and
  `active_agent_wake_reason` twice while building the retrieval query and the procedure
  query.

## 4. Invariants and non-goals

Invariants:

- A child's `Instructions:`, its budget line and its open messages are **required**
  sections. They are never dropped; if they cannot fit, the writer refuses with a named
  error instead of cutting them.
- Every section has its own byte cap and its omission is named in the context ("N more
  playbook lines omitted", not a bare `[truncated]`).
- The assembled context is deterministic and bounded; the total is asserted in a test.
- Scope isolation is unchanged: a parent sees only its own messages, and a result read is
  permitted only inside the actor's own subtree.
- `task_verify` keeps its rule that the assignee cannot verify its own item, and keeps
  returning the item it updated.
- The report message stays a single delivery. This plan does not introduce repeated
  re-injection of a closed message.
- No provider call is added to either path.

Non-goals:

- Reading a child's transcript, run events or raw tool output. Only the structured result
  the child chose to report.
- Sibling results, cross-tree results, or an owner-wide search over results.
- Changing what `report_parent` accepts or how it is bounded.
- A synchronous wait or join for delegation (see the audit's "deliberately not proposed").
- Editing or re-reporting a result; a rejected item is re-run, which writes a new result.
- Changing slot, budget, deadline or tool attenuation.

## 5. Expected changes

### 5.1 Sectioned context

Replace the join-and-cut with a section list:

| Section | Class | Cap |
|---|---|---|
| Identity | required | 512 B |
| Parent and parent instructions | required | 1,024 B |
| Current item: title, goal, acceptance, budget, deadline | required | 24 KiB aggregate |
| Child instructions | required | 4 KiB |
| Effective tools, removals, daily budget, memory-write mode | required | 2 KiB |
| Open internal messages (newest first) | required | 6 KiB |
| Agent memory | optional | 4 KiB |
| Group blackboard | optional | 2 KiB |
| Candidate notes | optional | 1 KiB |
| Playbooks | optional | 1 KiB |

The required aggregate is capped at 24 KiB and the optional aggregate at 8 KiB, so the
total is 32 KiB. Optional sections take their sub-cap from whatever the required sections
left, and any unused optional budget flows to the next optional section in the table order.
A section that is shortened gains one marker line naming the section and what was omitted.

The total rises from 16 KiB to 32 KiB deliberately: a maximal delegated goal, acceptance,
instructions and message set cannot fit in 16 KiB without cutting one of them. The cost is
provider prompt bytes on an agent run, which is already the smallest of the three composed
contexts (bot wake 68 KiB, bot chat 96 KiB). A subagent and a lead share the same rule.

### 5.2 Result legibility

Add one agent-surface tool, `read_task_result`:

- Parameters: `item_id` (required).
- Returns a bounded projection of the stored `result_json`: `summary`, `claims`,
  `artifacts`, `evidence`, `open_questions`, the item state and verification state, and a
  count of anything the projection omitted. Total at most 12 KiB.
- Authorization: the actor must be the item's assignee or an ancestor of it, checked with
  the existing `agent_in_subtree(actor, assignee, include_root = true)`. A sibling, an
  unrelated agent and a non-agent run are refused with a tool message.
- Only an item in `review`, `done` or `failed` with a stored result is readable; a running
  item has no result yet.
- The tool does not change the item state and does not mark anything read.

`handle_report_parent` also enriches the wake line within its existing 2,000-character
bound: after the summary it states the result's shape ("3 claims, 2 artifacts, 1 open
question") and names `read_task_result` with the item id, so a parent knows there is more
to read before it decides.

The report message still closes immediately. Keeping it open until read was rejected:
`build_agent_context` would then re-inject the same 2,000-character body on every
subsequent run of the parent until it closed, and the message is already delivered once by
the wake.

### 5.3 Duplicate reads

`build_agent_context` computes spend once and the wake reason once, and reuses both for the
budget line, the memory query and the procedure query.

## 6. Ordered work packages

- **WP1 — Sectioned writer.** Introduce the section table and a `push_agent_section`
  helper modelled on `bots/context.rs::push_section`; render required sections first,
  optional sections from the remainder, and record bytes, cap and omitted amount per
  section. Delete the join-and-cut. *Verifiable when:* a maximal context keeps the
  instructions, the budget line and the newest messages, and the total is ≤ 32 KiB.
- **WP2 — Refusal path.** If the required aggregate cannot fit, return a named
  `agent_context_too_large` refusal and do not start the run. *Verifiable when:* a
  synthetic over-cap item is refused with the section named and no run row is created.
- **WP3 — `read_task_result`.** Catalog entry, definition, dispatch, handler, projection
  and authorization. *Verifiable when:* the authorization matrix and the projection bounds
  pass.
- **WP4 — Wake enrichment.** Compute the result shape in `handle_report_parent` and append
  it within the 2,000-character bound. *Verifiable when:* a report with many claims names
  the counts and the tool, and a minimal report does not.
- **WP5 — Duplicate reads.** One spend read and one wake-reason read per composition.
- **WP6 — Docs and registry.** `architecture/agents.md` (the section table and the read
  path), `architecture/tools.md` (the new entry), `architecture/bots.md` if it restates
  the handoff, and the roadmaps and registry.

## 7. Crash, cancel, error and concurrency semantics

- The context writer is pure; a crash mid-composition writes nothing.
- A refused over-cap context fails the run before its first provider call, with the section
  named; the item stays `running` and the failure path owned by Bots M023 settles it.
- `read_task_result` is a read. Two parents reading the same item concurrently see the same
  bytes; no lock is taken beyond the existing store call.
- A result that is overwritten by a re-run is read as the current value; there is no
  versioned history in this plan.
- A cancelled run that was composing loses the context and writes nothing.
- The wake enrichment reads the result inside the existing report transaction's result, so
  it cannot describe a result that was not stored.

## 8. Migration and compatibility

No schema. `agent_messages` and `task_items.result_json` are unchanged. The context text
shape changes, so a test that asserted the old `[truncated]` tail must be replaced
deliberately, not relaxed. Existing stored results become readable through the new tool
without a backfill. The new catalog entry is additive; an older client does not know it and
ignores it.

## 9. Focused tests

- Context: a maximal goal, acceptance, blackboard, memory, playbook and 20 long messages
  produce ≤ 32 KiB, keep `Instructions:`, the budget line and the newest messages, and name
  every omission.
- Refusal: a synthetic item whose required sections exceed 24 KiB is refused by name and
  starts no run.
- Section budgets: each section never exceeds its cap; unused optional budget flows in
  order.
- `read_task_result`: self reads its own result; an ancestor reads a descendant's; the root
  reads any item in its tree; a sibling, an unrelated agent and a plain chat run are
  refused; a running item is refused; the projection honours 12 KiB and reports omitted
  counts.
- Wake: a report with many claims names the counts and the tool within 2,000 characters; a
  minimal report does not name the tool.
- Verification: the assignee still cannot verify its own item; a parent's verification
  decision is unchanged.
- Duplicate reads: a composition performs one spend query and one wake-reason query (assert
  via the store call counter used by existing tests, or a test double).

## 10. Broad tests and verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Browser evidence: the existing autonomy browser spec for the verification cycle must still
pass; the agent detail and the group board are unchanged, so no new browser flow is
required. If the agent panel renders the context, capture the new section list.

## 11. Docs

`architecture/agents.md`: the section table, the required/optional rule, the 32 KiB total,
the refusal, and `read_task_result` with its authorization. `architecture/tools.md`: the
catalog row. `architecture/bots.md`: one line if it states the agent handoff bounds.
`plans/subsystems/autonomy-roadmap.md` and `plans/registry.md`: A012.

## 12. Acceptance

1. A maximal agent context keeps the child's instructions, its budget line and its newest
   open messages, and is at most 32 KiB.
2. Every omission is named by section; no bare `[truncated]` remains.
3. A parent can read a child's structured result after the wake without recording a
   verification decision, bounded to 12 KiB, and only inside its own subtree.
4. The report wake line states the result shape and names the tool within 2,000 characters.
5. `task_verify` semantics, including the self-verification refusal, are unchanged.
6. A composition performs one spend read and one wake-reason read.
7. The full gate set passes and the existing autonomy browser spec stays green.

## 13. Stop conditions

- The required aggregate cannot be bounded without cutting the delegated goal; stop and
  present the owner with the trade-off rather than silently lowering the goal.
- A result read would need to cross a tree boundary to be useful; that is an authorization
  change and needs its own plan.
- The 32 KiB total cannot be met without changing what `report_parent` accepts.
- Any change would let a child read a sibling's result or a parent's transcript.
- The wake enrichment cannot fit in 2,000 characters without dropping the summary.

## 14. Closure evidence and handoff

Closure record at `plans/closure/autonomy/012-status.md` with a requirements-to-evidence
matrix for the seven acceptance items, the exact commands and results, the maximal-context
fixture with its byte counts, the authorization matrix, and the report wake line before and
after. Handoff: a future plan may add a versioned result history or a cross-tree owner
search; this plan deliberately adds neither.
