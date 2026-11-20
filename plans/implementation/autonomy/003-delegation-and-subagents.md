# A003 — Delegation, ephemeral subagents and the question bridge

Status: **implemented; closure recorded** (2026-11-20). Schema 41 delivered.
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md)
accepted 2026-11-19.
Primary class: capability.
Owner surface: Autonomy (agents, messages), Tools (catalog), store.
Refs: [autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[A002](002-agents-groups-and-work-items.md),
[spec](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md),
[roadmap](../../002-long-term-roadmap.md),
[bots architecture](../../../architecture/bots.md),
[tools architecture](../../../architecture/tools.md),
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md).

## 1. Repository baseline

- Schema 40 after A002: agents, groups, items and events exist. A lead is a
  persistent agent with a conversation and a folder; a subagent is currently a depth-2
  agent (that is the starting shape, not a cap).
- `runs.conversation_id` and `branch_id` are NOT NULL. Every agent run needs a
  conversation.
- `bot_wakes` is the only wake queue; it is bot-scoped. A lead cannot be woken
  by it.
- `ask_question` parks a run and shows the owner a card. There is no internal
  question channel.
- `SurfaceMask` has four bits; a lead or subagent is neither a chat nor a bot.
- `run_tool_definitions` emits only through catalog entries.

## 2. Objective

Let an agent delegate one bounded piece of work to a child agent, and let the
child ask its parent rather than the owner. Support ephemeral children (one task,
no memory) and persistent children (memory, follow-up work). Give every agent
run a budget, a deadline, a tool set and a structured result, and wake the parent
when the child asks, reports or fails.

## 3. Readiness and dependencies

- **Hard:** A002 closed.
- **Interface:** agents, groups, items, runs, the cancellation map, the
  scheduler tick, the tool catalog, the question registry.
- **Soft:** A004 (budgets, lifecycle, verification) and A005 (persistent agent
  memory).
- **Operational:** a root agent with a model binding; a fixture provider.

## 4. Inspected current-state evidence

- `bot_wakes` has a lease, heartbeat, productive flag and a five-minute pass;
  a second queue for non-root agents can reuse the same pattern.
- `ask_question` holds a process-local pending set and wakes the run; the same
  pattern works for a parent answer, with a durable message row.
- `runs` has no agent column; a child run would be indistinguishable from the
  parent's.
- `task_items.assignee_agent_id` exists but no run can be attributed to it.
- The catalog completeness test fails on a definition without an entry, so the
  new tools must be registered together.

## 5. Invariants

- A child's token budget, slot budget and tool set are always a subset of its
  parent's. A delegation that would exceed them is refused.
- Any agent with a free slot may delegate. The harness enforces the slot budget,
  cycle freedom and the total tree cap, not a depth constant.
- An ephemeral child has no folder, no continuity and no follow-up work; it is
  archived after it reports.
- A persistent child keeps its folder and can be woken for another item.
- A child never calls `ask_question`; it calls `ask_parent`. The owner only sees
  questions from a root agent.
- A question parks the child and wakes the parent; an answer resumes the child
  exactly once.
- One live run per agent. A second claim waits.
- A result is bounded and structured; an unparsable result is a failure.
- Cancelling a parent cancels its live children; a cancelled child cannot settle
  afterwards.

## 6. Non-goals

- Capability grants and MCP trust (A006).
- Lifecycle operations, budget allocation and verification (A004).
- Memory content and retrieval (A005).
- A child that talks to the owner.
- Move/transplant, notes and the blackboard (A004).
- A depth constant; slots bound the tree.

## 7. Storage and protocol changes

### Migration 0041

```sql
ALTER TABLE runs ADD COLUMN agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL;
ALTER TABLE runs ADD COLUMN task_item_id TEXT REFERENCES task_items(id) ON DELETE SET NULL;
CREATE INDEX runs_agent ON runs(agent_id) WHERE agent_id IS NOT NULL;
CREATE INDEX runs_task_item ON runs(task_item_id) WHERE task_item_id IS NOT NULL;

CREATE TABLE agent_messages (
  id TEXT PRIMARY KEY,
  from_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  to_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  group_id TEXT REFERENCES task_groups(id) ON DELETE CASCADE,
  item_id TEXT REFERENCES task_items(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN
    ('question','answer','report','request','decision','note')),
  body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 16000),
  status TEXT NOT NULL DEFAULT 'open'
    CHECK(status IN ('open','answered','closed')),
  created_at_ms INTEGER NOT NULL,
  read_at_ms INTEGER,
  answered_at_ms INTEGER
);
CREATE INDEX agent_messages_to ON agent_messages(to_agent_id, status, created_at_ms);
CREATE INDEX agent_messages_from ON agent_messages(from_agent_id, created_at_ms);

CREATE TABLE agent_wakes (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  trigger TEXT NOT NULL CHECK(trigger IN
    ('task','question','report','request','timer','owner','manual')),
  reason TEXT NOT NULL CHECK(length(reason) BETWEEN 1 AND 2000),
  state TEXT NOT NULL CHECK(state IN
    ('queued','claimed','running','completed','failed','cancelled','skipped')),
  scheduled_for_ms INTEGER NOT NULL,
  claimed_at_ms INTEGER,
  started_at_ms INTEGER,
  finished_at_ms INTEGER,
  attempts INTEGER NOT NULL DEFAULT 0,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  error_code TEXT,
  error_message TEXT,
  heartbeat_at_ms INTEGER,
  lease_token INTEGER NOT NULL DEFAULT 0,
  productive INTEGER NOT NULL DEFAULT 0,
  created_at_ms INTEGER NOT NULL
);
CREATE UNIQUE INDEX agent_wakes_one_open ON agent_wakes(agent_id)
  WHERE state IN ('queued','claimed','running');
CREATE INDEX agent_wakes_due ON agent_wakes(state, scheduled_for_ms);
```

### Surface and tools

- Add `SurfaceMask::AGENT = 1 << 4`; `ALL = 0b11111`. A root run is
  `CHAT|BOT|AGENT`; a lead or subagent run is `AGENT`.
- Add `ToolAvailability.agent_identity` and `agent_depth`.
- New catalog entries:
  - `delegate_agent` — `BOT|AGENT`, requirement `DelegationAllowed`, write.
  - `ask_parent` — `AGENT`, requirement `AgentIdentity`, write.
  - `answer_agent` — `BOT|AGENT`, requirement `AgentIdentity`, write.
  - `report_parent` — `AGENT`, requirement `AgentIdentity`, write.
  - `request_capability` / `request_budget` — `AGENT`, requirement
    `AgentIdentity`, write.
- Agent-eligible existing tools: `web_search`, `web_fetch`, `research`,
  `memory_search` (persistent only), `write_document`, `edit_document`,
  `build_software`, `workspace_*`. Owner tools and `ask_question` are absent.

### Delegation

`delegate_agent { kind, lifetime, title, goal, acceptance, tools, slot_budget,
budget_tokens, deadline_ms, group_id, item_id, idempotency_key }`.

- Validate cycle: the parent cannot be a descendant of the child.
- Validate slots: `child.slot_budget + 1` fits in every ancestor's remaining
  slot budget; the total tree stays under the safety cap.
- Validate budget: child token budget ≤ parent's remaining allowance.
- Validate tools: requested set ⊆ parent's effective set (A006 enforces grants).
- Create the child agent, its hidden conversation (and folder if persistent),
  the item assignment and a `delegated` event in one transaction.
- Return `{ agent_id, item_id, state }`. The scheduler claims it.

### Agent context

`agents/context.rs` composes: parent name and instructions, the group goal, the
item goal and acceptance, the parent's bounded brief, the group memory block
(persistent children only), the tool allowlist, budget, slot and deadline, the
shared workspace path, and the result schema. No owner transcript, no other
child's result. Every cut is marked `[truncated]`.

Agents have internet access by default and the MCP tools their parent designates.
The shared VM is the root's workspace; memory is host-side and is reached only
through the harness API, never as a mounted file.

### Question bridge

- `ask_parent { question, options?, context }` inserts a `question` message,
  parks the child run on a watch channel keyed by the message id, and wakes the
  parent through `bot_wakes` (root) or `agent_wakes` (lead).
- The parent answers with `answer_agent { message_id, answer }`; the answer is
  stored, the message is `answered`, and the parked run resumes once.
- If the process restarted and the child is no longer parked, the answer stays
  durable; the next child run receives it as context and the message closes.
- A parent may escalate by sending its own `ask_parent` to its parent. Only the
  root may call `ask_question`.
- A question older than 30 minutes is closed with `timeout`; the child fails
  with `question_timeout` and the item returns to the parent.

### Result and wake

- `report_parent { summary, artifacts, evidence, claims, open_questions, cost }`
  validates the structure, stores `task_items.result_json`, moves the item to
  `review`, appends `completed`, and wakes the parent.
- A failed run moves the item to `failed` and wakes the parent with the error.
- An ephemeral child is archived after its report; its conversation is retained
  for `agent_transcript_retention_days` (default 7) and then pruned. The result,
  evidence and events stay with the item.
- A persistent child stays `active` for another item.

### Retention

- A new typed setting `agent_transcript_retention_days` (default 7) governs
  ephemeral transcripts. The five-minute pass prunes an archived ephemeral
  agent's conversation and messages after the window.
- A persistent agent keeps its transcript until archived or deleted.
- Pruning never removes the item result, its evidence or the task events.

## 8. Ordered work packages

**WP1 — Schema and store.** Migration 0041, agent messages, agent wakes, run
attribution, delegation transaction, claim/lease.

**WP2 — Surface and tools.** AGENT bit, the six tools, completeness and dispatch
guards, tool-set attenuation.

**WP3 — Context and run.** `agents/context.rs`, the claim pass, run creation,
budget and deadline enforcement.

**WP4 — Question bridge.** Park, wake, answer, resume, timeout, restart.

**WP5 — Result, wake and cancel.** Report, parent wake, ephemeral archive,
cascade cancellation, watchdog.

## 9. Crash, cancel and concurrency

- A crash after claim leaves a stale lease; the pass reclaims it once, then
  fails it.
- A crash after a report but before the parent wake leaves a `review` item; the
  pass enqueues the missing wake idempotently.
- A duplicate `delegate_agent` with the same idempotency key returns the
  existing child.
- A question parked at crash is re-delivered on restart; an answer is consumed
  once.
- Cancelling a group or agent cancels every live child before marking it.
- The root keeps `bot_wakes`; non-root agents use `agent_wakes`; the same
  five-minute pass claims both.

## 10. Migration and compatibility

- Migration 0041 is additive; `runs.agent_id` is null for existing runs.
- The AGENT surface is additive; existing runs' tool sets are unchanged.
- `agent_wakes` is separate from `bot_wakes`; a later ADR may unify them.
- Export format 8 is A008; A003 does not change the bundle.

## 11. Tests and verification commands

- Store: delegation validation, slot accounting, cycle refusal, token budget,
  idempotency, message states, wake claim, cascade, retention.
- Server: root delegates a lead; lead delegates an ephemeral child; child asks,
  parent answers, child resumes; child reports, parent wakes; timeout; cancel.
- Tools: AGENT surface, no owner tools, no `ask_question` for children.
- Web: message log and child state on the agent tree.
- E2E: a three-level delegation with one question, one report and a paused
  specialist.
- Gates: the full workspace commands.

## 12. Docs

- `architecture/agents.md` gains delegation, messages, wakes, budgets and the
  question bridge.
- `architecture/tools.md` gains the AGENT surface and the six tools.
- `architecture/bots.md` gains the root/child relationship.

## 13. Acceptance

1. A root delegates a lead; the lead delegates an ephemeral child.
2. The child asks its parent and resumes with the answer; the owner never sees
   the question.
3. The child reports a structured result; the parent is woken.
4. A child cannot exceed its budget, allowance or tool set.
5. Any agent with a free slot can delegate; a child cannot call `ask_question`.
6. Cancelling the parent cancels the child; an ephemeral child is archived.
7. All gates pass; the e2e evidence is captured.

## 14. Stop conditions

- Stop if a child run cannot be attributed to an agent without generalizing
  `runs`; add the column first.
- Stop if the question bridge can resume a run twice; the answer must be
  consumed once.
- Stop if `agent_wakes` and `bot_wakes` can claim the same agent; one queue per
  agent kind.
- Stop if a slot check can be bypassed by concurrent delegation; make the
  parent's remaining slots conditional in one transaction.
- Re-scope if a child needs the owner question card; that breaks the owner-only
  channel.

## 15. Closure evidence and handoff notes

Closure evidence: a record under `plans/closure/autonomy/` with the delegation
matrix, the question/resume proof, the wake and cancel evidence, the budget
refusal cases and the known risks.

This is the communication backbone. Keep questions internal and keep the owner
channel root-only. Any depth is allowed while slots last; do not reintroduce a
depth constant. Do not add notes, moves or lifecycle here; A004 owns those.
