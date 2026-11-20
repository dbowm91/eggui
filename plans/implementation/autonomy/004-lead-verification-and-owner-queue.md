# A004 — Lead autonomy, slots, notes, blackboard and lifecycle

Status: **implemented; closure recorded** (2026-11-20). Schema 42 delivered.
The model-driven verification cycle, the review row and the owner waiver are
proven in a browser (web/e2e/agents-delegation-cycle.spec.ts) and the team
section's owner-need column is proven by a server test. The cut protocol remains
unproven; see the closure record.
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md)
accepted 2026-11-19.
Primary class: capability.
Owner surface: Autonomy (budgets, lifecycle), Bots (root authority), Chat UX
(owner queue, rollup).
Refs: [autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[A003](003-delegation-and-subagents.md),
[spec](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md),
[roadmap](../../002-long-term-roadmap.md),
[bots architecture](../../../architecture/bots.md),
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md).

## 1. Repository baseline

- Schema 41 after A003: agents, groups, items, messages, agent wakes, delegation
  and the question bridge exist.
- `agents` has `daily_token_budget` and `slot_budget`; neither is enforced yet.
- The bot ledger is `bot_usage_calls`/`bot_usage_days`; a lead or subagent has no
  ledger.
- `task_items.verification` is `unverified`; `verified_by_agent_id` exists.
- The root's context has no agent-tree rollup; the owner queue does not exist.
- `notifications` is bot/task-scoped; it has no agent or group link.

## 2. Objective

Make a lead a real autonomous operator: give it slot and token budgets, let it
create, pause, activate, move and retire agents within them, let it keep notes
and a group blackboard, let it re-route work when the root asks for a cut, and
let it verify results. Give the root the authority to
pause, archive, delete, repurpose or supersede any agent, and give the owner one
queue of things that actually need a human.

## 3. Readiness and dependencies

- **Hard:** A003 closed.
- **Interface:** the agent tree, agent wakes, messages, the bot budget and
  ledger, the context builder, notifications.
- **Soft:** A005 (agent memory) and A006 (capability grants).
- **Operational:** a root with a model binding and at least one lead.

## 4. Inspected current-state evidence

- The bot budget enforces before each provider call and charges
  `(run_id, work_source, call_index)`; a hierarchical budget needs an
  agent-scoped key and a parent rollup.
- `slot_budget` is a plain integer; nothing counts active descendants yet.
- There is no note, blackboard or move operation.
- A lead can be woken by `agent_wakes`; there is no cadence, no deadline check
  and no lifecycle action.
- `task_items.verification` has no writer and no independence rule.
- The root's context is bounded; a tree rollup must be a named, capped section.

## 5. Invariants

- A live child's token budget is at most the parent's remaining allowance. The
  sum of live child budgets never exceeds the parent's daily budget.
- A live subtree never exceeds any ancestor's `slot_budget`; paused agents do
  not count. The harness refuses an activation that would overflow, so a lead
  must pause another specialist first.
- An agent may keep many more paused specialists than its slot budget; their
  memory and notes persist.
- A move never creates a cycle and never exceeds the destination's slot budget;
  memory and notes travel with the agent.
- An agent note is visible to its author and the author's ancestors, not to the
  subject. A blackboard entry is visible to the group's agents, the lead and the
  root.
- Only the root (or the owner) can delete, archive, repurpose or supersede an
  agent. A lead may pause or retire its own subagents and must re-route their
  items.
- A lead cannot verify an item it produced; a separate verifier agent is
  required. The root may audit any result; the owner may waive one.
- A rejection retries once; a second rejection reaches the parent's review
  queue.
- A repurposed lead keeps its memory folder and gets a new group; the old group
  is archived.
- A superseded lead is paused; its group is reassigned; its memory is retained
  read-only for audit.
- The owner queue contains root questions, blocked or review items, MCP server
  reviews and memory proposals — never a child's internal question.
- The root's rollup is capped and carries state, not transcripts.

## 6. Non-goals

- Capability grants, MCP trust and autonomous memory writes (A006).
- Memory content and retrieval (A005).
- The full agent console (A007).
- A lead that deletes its own data or overrides the root.
- A second memory store for notes; notes are delegation aids, not memory.
- A depth constant; slots bound the tree.

## 7. Storage and protocol changes

### Migration 0042

```sql
CREATE TABLE agent_usage_calls (
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  root_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
  work_source TEXT NOT NULL CHECK(work_source IN
    ('run','subagent','lead','verification','extraction','maintenance')),
  call_index INTEGER NOT NULL,
  day TEXT NOT NULL,
  input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0,
  cached_tokens INTEGER NOT NULL DEFAULT 0,
  usage_source TEXT NOT NULL DEFAULT 'provider'
    CHECK(usage_source IN ('provider','none')),
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY (agent_id, work_source, call_index)
);
CREATE INDEX agent_usage_root_day ON agent_usage_calls(root_agent_id, day);

CREATE TABLE agent_lifecycle_events (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  actor_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  action TEXT NOT NULL CHECK(action IN
    ('created','paused','resumed','activated','archived','deleted','repurposed',
     'superseded','retired','moved','budget_changed','slot_changed')),
  from_state TEXT,
  to_state TEXT,
  body TEXT CHECK(body IS NULL OR length(body) <= 2000),
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX agent_lifecycle_agent ON agent_lifecycle_events(agent_id, created_at_ms);

CREATE TABLE agent_notes (
  id TEXT PRIMARY KEY,
  author_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  subject_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 4000),
  tags TEXT NOT NULL DEFAULT '' CHECK(length(tags) <= 400),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX agent_notes_subject ON agent_notes(subject_agent_id, updated_at_ms DESC);

CREATE TABLE blackboard_entries (
  id TEXT PRIMARY KEY,
  group_id TEXT NOT NULL REFERENCES task_groups(id) ON DELETE CASCADE,
  author_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN
    ('finding','claim','decision','question','artifact','status')),
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
  body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 8000),
  tags TEXT NOT NULL DEFAULT '' CHECK(length(tags) <= 400),
  status TEXT NOT NULL DEFAULT 'open'
    CHECK(status IN ('open','resolved','superseded')),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX blackboard_group ON blackboard_entries(group_id, created_at_ms DESC);

ALTER TABLE task_items ADD COLUMN verified_at_ms INTEGER;
ALTER TABLE task_items ADD COLUMN waived_by_owner INTEGER NOT NULL DEFAULT 0
  CHECK(waived_by_owner IN (0,1));

-- Rebuild notifications to add agent and group links.
CREATE TABLE notifications_new (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL CHECK(kind IN
    ('task','task_group','agent','failure','system')),
  task_id TEXT REFERENCES scheduled_tasks(id) ON DELETE CASCADE,
  task_run_id TEXT REFERENCES scheduled_task_runs(id) ON DELETE SET NULL,
  agent_id TEXT REFERENCES agents(id) ON DELETE CASCADE,
  group_id TEXT REFERENCES task_groups(id) ON DELETE CASCADE,
  item_id TEXT REFERENCES task_items(id) ON DELETE CASCADE,
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
  body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 2048),
  source_url TEXT,
  dedupe_key TEXT CHECK(dedupe_key IS NULL OR length(dedupe_key) <= 200),
  created_at_ms INTEGER NOT NULL,
  read_at_ms INTEGER
);
INSERT INTO notifications_new
  (seq, id, kind, task_id, task_run_id, conversation_id, run_id, title, body,
   source_url, dedupe_key, created_at_ms, read_at_ms)
SELECT seq, id, kind, task_id, task_run_id, conversation_id, run_id, title, body,
       source_url, dedupe_key, created_at_ms, read_at_ms FROM notifications;
DROP TABLE notifications;
ALTER TABLE notifications_new RENAME TO notifications;
CREATE INDEX notifications_agent ON notifications(agent_id) WHERE agent_id IS NOT NULL;
CREATE INDEX notifications_group ON notifications(group_id) WHERE group_id IS NOT NULL;
```

### Slot and token budgets

- `slot_budget` is the maximum number of active descendants. A child consumes
  `child.slot_budget + 1` from its parent. The harness computes the active
  subtree and refuses a creation, activation or move that overflows any
  ancestor. The total tree has a safety cap (for example 500 agents per root).
- Paused, retired, archived and deleted agents do not count. A lead can keep
  many more paused specialists than its slot budget; activating one requires a
  free slot on every ancestor, so it may pause another first.
- The root's slot budget is owner-set; the root allocates to leads; a lead
  allocates to its children. An allocation is a conditional update on the
  parent's remaining slots.
- The root's daily token budget is the existing bot budget; its spend stays in
  `bot_usage_calls` and rolls up with children. A lead's token budget is
  `agents.daily_token_budget`; a subagent's is set by its parent.
- Before each provider call: check the agent's remaining token budget and the
  root's remaining budget. At zero, terminate the run with `budget_exhausted`
  and notify the parent.
- Charge `agent_usage_calls` by `(agent_id, work_source, call_index)`; the root's
  total is its own bot ledger plus the sum of descendants.
- A parent may raise a child's token budget only within its own remaining
  allowance; a child may ask with `request_budget` or `request_slots`.

### Lifecycle

- Root tools: `manage_agent { agent_id, action, reason, new_goal?, budget?,
  slot_budget?, new_parent_agent_id?, new_group_id? }` with actions
  `pause|resume|activate|archive|delete|repurpose|supersede|move`.
- Lead tools: `manage_subagent { agent_id, action, reason, slot_budget?,
  new_parent_agent_id?, new_group_id? }` with actions
  `pause|activate|retire|reassign|move`.
- **Pause/activate**: pause frees the slot and cascades to descendants; activate
  re-checks every ancestor's slot budget and resumes the subtree.
- **Move/transplant**: validate a cycle, the destination's slot room and the new
  parent's grants. Memory and notes travel with the agent. The old parent
  re-routes its items and appends a `moved` event.
- Owner routes mirror both and can override any agent.
- **Repurpose**: create a new group for the same lead, archive the old group,
  keep the folder. The lead's memory is untouched.
- **Supersede**: pause the lead, reassign its group to a successor (a new lead or
  the root), keep the old lead's memory read-only. The root can force this; the
  lead can respond with a plan but cannot refuse.
- **Cut**: the root sends a `request` message asking to reduce live agents; the
  lead replies with a plan (which subagents, which items re-routed); the root
  approves or forces. Every step is a lifecycle event.
- **Delete**: root/owner only; a lead with a live group must be archived or
  reassigned first.

### Notes and blackboard

- A lead writes `agent_notes` about a subagent: skills, reliability,
  preferences, history. Notes are visible to the author and its ancestors, never
  to the subject. The lead's delegation context includes up to 2 KiB of notes
  for the candidate agent.
- A group has a blackboard: agents post `finding`, `claim`, `decision`,
  `question`, `artifact` and `status` entries; the lead reads a bounded 4 KiB
  view. A blackboard entry is untrusted agent text, never an instruction.
- The blackboard is not a memory scope. It is task coordination, and it is
  archived with the group.

### Verification

- `task_verify { item_id, decision: verified|rejected, notes }` for a lead, a
  verifier agent or the root.
- A lead cannot verify its own item; a separate verifier agent is created.
- `verified` moves the item to `done`, stamps `verified_at_ms` and appends
  `verified`.
- `rejected` increments `attempts`; at one, the item returns to `queued` with the
  notes; at two, it moves to `review` and the owner queue.
- The owner may waive an item; that is an explicit owner action, never a model
  one.

### Owner queue and root rollup

- `GET /api/v1/owner-queue?root_agent_id=` returns root questions, items in
  `review`, blocked items, pending MCP server reviews and pending memory proposals.
  One row per item, with the group and the reason.
- The root's wake brief gains a `Team` section (4 KiB): up to eight agents with
  state, active group, spend, unread messages and the one thing that needs the
  owner. The context preview exposes the same section.
- A child question never enters the owner queue; it is an `agent_messages` row
  for the parent.

## 8. Ordered work packages

**WP1 — Migration and ledger.** Schema 42, `agent_usage_calls`, lifecycle events,
notifications rebuild, verification columns.

**WP2 — Slot and token budgets.** Allocation, active-subtree accounting, paused
activation, pre-call enforcement, rollup, request and raise, exhaustion pause.

**WP3 — Lifecycle and move.** Pause, activate, archive, delete, repurpose,
supersede, move/transplant, cut protocol, re-route, cascade.

**WP4 — Notes and blackboard.** Notes visibility, delegation context, blackboard
entries, bounded read, group archive.

**WP5 — Verification and queue.** `task_verify`, independence, retry once,
owner waive, owner queue.

**WP6 — Root rollup and board.** Team section, context preview, agent tree
controls, lifecycle log, notes and blackboard views.

## 9. Crash, cancel and concurrency

- A lifecycle action is one transaction with its event; a crash leaves the old
  state or the new one.
- Repurpose creates the new group and archives the old in one transaction.
- Supersede reassigns the group and pauses the lead in one transaction; a crash
  cannot leave two active leads on one group.
- A slot allocation and an activation are conditional updates; two concurrent
  activations cannot take the last slot.
- A move is one transaction: parent link, depth cache, slot check, grant check
  and the `moved` event commit together.
- A budget charge is idempotent per call; a replay cannot double-charge.
- A cut plan is a message; the root's force is a lifecycle action that cancels
  the selected children.
- Cancelling a root cancels every descendant.

## 10. Migration and compatibility

- Migration 0042 is additive except the notifications rebuild; every row is
  copied.
- Existing bots keep their budget and ledger; the root rollup reads both.
- `agent_usage_calls` is new; no bot row changes.
- Export format 8 is A008; A004 does not change the bundle.

## 11. Tests and verification commands

- Store: slot accounting, paused activation, move/cycle refusal, token budget
  sum, ledger idempotency, lifecycle transitions, repurpose, supersede,
  verification independence, notes visibility, blackboard bounds.
- Server: budget exhaustion, request/raise, cut protocol, owner queue, root
  rollup.
- Web: team section, queue, lifecycle controls, verification badges.
- E2E: a lead with two subagents, one verified and one rejected twice; a paused
  specialist is activated after another is paused; a move carries memory and
  notes; the root repurposes the lead; the owner queue names the blocked item.
- Gates: the full workspace commands.

## 12. Docs

- `architecture/agents.md` gains budgets, lifecycle, verification and the cut
  protocol.
- `architecture/bots.md` gains root authority and the team section.
- `architecture/chat-flow.md` gains the owner queue path.

## 13. Acceptance

1. A lead can create agents up to its slot and token budgets; an activation
   that would overflow a slot budget is refused.
2. Every provider call is charged to the agent and rolls up to the root.
3. The root can pause, archive, delete, repurpose and supersede any agent.
4. A lead can re-route items when the root asks for a cut; the root can force.
5. A lead can move a specialist to another sub-group; memory and notes travel
   with it; a cycle or a full destination is refused.
6. A paused specialist does not count against a slot; activating it needs room.
7. A lead's notes are invisible to their subject; the blackboard is readable by
   the group.
8. A lead verifies a subagent's result; a rejected item retries once, then
   reaches the owner queue.
9. The root's team section names the one thing that needs the owner.
10. Child questions never reach the owner queue.
11. All gates pass; the e2e evidence is captured.

Criteria 8, 9 and 10 are proven: 8 by
web/e2e/agents-delegation-cycle.spec.ts (the full delegate → ask → report →
reject → retry → reject → review → owner-waive cycle, with both rejections
attributed to the lead and never to the producer) and by
`verification_is_independent_rejects_once_then_reviews_and_owner_can_waive` plus
`a_first_rejection_requeues_the_item_and_wakes_its_assignee` in the store;
9 by `the_team_section_names_the_one_thing_that_needs_the_owner`; 10 by
`owner_queue_collects_root_items_and_excludes_child_questions` and by the same
browser spec, which raises a real child question and then finds no
`root_question` row in the owner queue. Criterion 4 — the cut protocol — remains
unproven.

## 14. Stop conditions

- Stop if a child token budget can exceed the parent's remaining allowance.
- Stop if a paused agent counts against a slot, or an activation can overflow a
  slot budget under concurrency.
- Stop if a move can create a cycle or exceed the destination's slot budget.
- Stop if a note is visible to its subject or a blackboard entry is treated as
  an instruction.
- Stop if a supersede can leave two active leads on one group.
- Stop if a child question can reach the owner queue.
- Stop if a repurpose loses the lead's memory or the old group's history.
- Re-scope if the ledger needs a second daily table; aggregate from calls.

## 15. Closure evidence and handoff notes

Closure evidence: a record under `plans/closure/autonomy/` with the budget
matrix, the lifecycle state matrix, the supersede/repurpose proofs, the
verification independence test, the queue evidence and the known risks.

This is the authority milestone. Keep the root's veto absolute and the lead's
autonomy real within its slots. Paused specialists are an asset, not clutter:
keep their memory and notes. Do not let a lead delete data or grant a capability
the root does not hold; A006 owns grants.
