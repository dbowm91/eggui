# A002 — Agents, groups and work items

Status: **implemented; closure recorded** (2026-11-19). Schema 40 delivered.
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md)
accepted 2026-11-19.
Primary class: capability.
Owner surface: Bots (root agent), Autonomy (agents, groups), Chat UX (tree).
Refs: [autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[spec](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md),
[roadmap](../../002-long-term-roadmap.md),
[bots architecture](../../../architecture/bots.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md).

## 1. Repository baseline

- Schema 39; the bot object owns one conversation, one hidden folder, a daily
  budget, wakes and an optional workspace. `folders.bot_id` is unique and the
  bot folder is hidden from project pickers.
- There is no agent hierarchy. A lead cannot exist; a subagent cannot exist; a
  group has no owner object.
- `runs.conversation_id` and `branch_id` are NOT NULL, so every agent that runs
  needs a conversation.
- The owner-facing sidebar shows bots; there is no tree, no group board and no
  internal message channel.
- `coding_workspaces` belongs to a conversation; there is no shared workspace
  for a tree.

## 2. Objective

Introduce the agent object the rest of the line builds on: a hierarchy node with
a kind, a parent, a lifetime, a state, a conversation, an optional memory folder,
a shared workspace link, a slot budget and a token budget. Add the group and
work-item objects an agent owns, the append-only event log, and a first
read-only tree.

This milestone ships **no delegation**. It proves the hierarchy, the slot
accounting and the visibility before an agent can spend a token.

## 3. Readiness and dependencies

- **Hard:** A001 (soft in practice; the root's external sense must be honest).
- **Interface:** `bots`, `folders`, `conversations`, `coding_workspaces`,
  `runs`, `app-state`, `routes.ts`, the sidebar.
- **Soft:** A003 (delegation) and A005 (agent memory) consume the folders.
- **Operational:** an existing bot to become the root agent.

## 4. Inspected current-state evidence

- `bots` has one conversation, one folder, a model pair, a daily budget and a
  wake cap; `folders.bot_id` is unique; the bot folder is the memory scope.
- The bot create route creates the bot, conversation, branch and folder in one
  transaction; a new agent needs the same atomicity.
- `conversations.selected_branch_id` is a deferred FK; a hidden conversation
  needs a branch before it is usable.
- The sidebar and search list conversations; an agent conversation must be
  excluded by its `agents` link, not by a title convention.
- No table represents a task, a work item, an agent message, a note or a
  blackboard.

## 5. Invariants

- A root agent has `kind='main'`, no parent, a `bot_id` and a persistent
  lifetime. The three-root cap matches the existing bot cap.
- A lead has `kind='lead'`, a parent, a persistent lifetime and a folder. A
  subagent has a parent and may be ephemeral or persistent. **There is no depth
  cap**; slots bound the tree.
- `slot_budget` is the maximum number of active descendants. A child consumes
  `child.slot_budget + 1` from its parent. The harness refuses a creation,
  activation or move that exceeds any ancestor's budget.
- Paused, retired, archived and deleted agents do not count against a slot
  budget. Pausing an agent pauses its descendants, so a paused subtree frees its
  slots.
- A persistent agent has a folder; an ephemeral agent has none and no continuity.
- Every agent has a hidden conversation; it never appears in Recents, Projects,
  search or the project picker.
- A group belongs to exactly one agent; an agent may own several groups over
  time.
- A group is not a memory scope. The agent's folder is.
- All agents under a root share the root's workspace; memory is never stored
  there.
- No child can hold a token budget, slot budget or tool its parent does not
  hold.
- Deleting a root cascades its subtree; deleting a lead requires reassigning or
  archiving its groups first.

## 6. Non-goals

- Delegation, agent runs, messages, question bridging or retention (A003).
- Slot accounting UI, notes, blackboard, move/transplant, lifecycle actions or
  verification (A004).
- Capability grants and MCP trust (A006).
- Memory content and retrieval (A005).
- The full owner console (A007).
- Peer-to-peer agents, A2A or remote agents.

## 7. Storage and protocol changes

### Migration 0040

```sql
CREATE TABLE agents (
  id TEXT PRIMARY KEY,
  bot_id TEXT UNIQUE REFERENCES bots(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN ('main','lead','subagent')),
  parent_agent_id TEXT REFERENCES agents(id) ON DELETE CASCADE,
  depth INTEGER NOT NULL DEFAULT 0,           -- display cache, no cap
  lifetime TEXT NOT NULL CHECK(lifetime IN ('ephemeral','persistent')),
  state TEXT NOT NULL CHECK(state IN
    ('provisioning','active','paused','blocked','retired','archived','deleted')),
  name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 60),
  instructions TEXT CHECK(instructions IS NULL OR length(instructions) <= 8000),
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  folder_id TEXT REFERENCES folders(id) ON DELETE SET NULL,
  workspace_id TEXT REFERENCES coding_workspaces(id) ON DELETE SET NULL,
  model_connection_id TEXT,
  model_id TEXT,
  slot_budget INTEGER NOT NULL DEFAULT 0 CHECK(slot_budget >= 0),
  daily_token_budget INTEGER NOT NULL DEFAULT 0 CHECK(daily_token_budget >= 0),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  retired_at_ms INTEGER,
  archived_at_ms INTEGER,
  superseded_by TEXT REFERENCES agents(id) ON DELETE SET NULL,
  CHECK((kind = 'main' AND bot_id IS NOT NULL AND parent_agent_id IS NULL
         AND lifetime = 'persistent')
     OR (kind = 'lead' AND bot_id IS NULL AND parent_agent_id IS NOT NULL
         AND lifetime = 'persistent' AND folder_id IS NOT NULL)
     OR (kind = 'subagent' AND bot_id IS NULL AND parent_agent_id IS NOT NULL))
);
CREATE UNIQUE INDEX agents_root_bot ON agents(bot_id) WHERE bot_id IS NOT NULL;
CREATE INDEX agents_parent ON agents(parent_agent_id);
CREATE INDEX agents_state ON agents(state);

CREATE TABLE task_groups (
  id TEXT PRIMARY KEY,
  lead_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  parent_group_id TEXT REFERENCES task_groups(id) ON DELETE CASCADE,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
  goal TEXT NOT NULL CHECK(length(goal) BETWEEN 1 AND 8000),
  state TEXT NOT NULL CHECK(state IN
    ('proposed','active','paused','blocked','review','done','archived','cancelled','failed')),
  priority INTEGER NOT NULL DEFAULT 3 CHECK(priority BETWEEN 1 AND 5),
  budget_tokens INTEGER NOT NULL DEFAULT 0 CHECK(budget_tokens >= 0),
  spent_tokens INTEGER NOT NULL DEFAULT 0 CHECK(spent_tokens >= 0),
  deadline_ms INTEGER,
  repurposed_from_group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX task_groups_lead ON task_groups(lead_agent_id, state);

CREATE TABLE task_items (
  id TEXT PRIMARY KEY,
  group_id TEXT NOT NULL REFERENCES task_groups(id) ON DELETE CASCADE,
  parent_item_id TEXT REFERENCES task_items(id) ON DELETE CASCADE,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
  goal TEXT NOT NULL CHECK(length(goal) BETWEEN 1 AND 8000),
  acceptance TEXT NOT NULL CHECK(length(acceptance) BETWEEN 1 AND 4000),
  state TEXT NOT NULL CHECK(state IN
    ('proposed','queued','running','blocked','review','done','cancelled','failed')),
  assignee_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  budget_tokens INTEGER NOT NULL DEFAULT 0 CHECK(budget_tokens >= 0),
  spent_tokens INTEGER NOT NULL DEFAULT 0 CHECK(spent_tokens >= 0),
  deadline_ms INTEGER,
  result_json TEXT CHECK(result_json IS NULL OR length(result_json) <= 32768),
  verification TEXT NOT NULL DEFAULT 'unverified'
    CHECK(verification IN ('unverified','verified','rejected')),
  verified_by_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  blocked_reason TEXT CHECK(blocked_reason IS NULL OR length(blocked_reason) <= 500),
  attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts >= 0),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX task_items_group ON task_items(group_id, state);

CREATE TABLE task_events (
  id TEXT PRIMARY KEY,
  group_id TEXT NOT NULL REFERENCES task_groups(id) ON DELETE CASCADE,
  item_id TEXT REFERENCES task_items(id) ON DELETE CASCADE,
  agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  kind TEXT NOT NULL CHECK(kind IN
    ('created','state','delegated','started','completed','failed','verified',
     'rejected','blocked','note','lifecycle','moved')),
  body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 4000),
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  created_at_ms INTEGER NOT NULL
);
```

### Root agent creation

The existing bot create transaction also inserts an `agents` row with
`kind='main'`, `bot_id`, persistent lifetime and the bot's workspace (if any).
The root's conversation and folder are resolved through `bots`; the agent row
keeps them null. Existing bots are backfilled in the migration in the same
transaction.

### Agent and group routes

| Method | Route | Purpose |
|---|---|---|
| GET | `/api/v1/agents?root=` | tree or descendants of one agent |
| GET | `/api/v1/agents/{id}` | agent, children, groups, slots, budget |
| PATCH | `/api/v1/agents/{id}` | name, instructions, model, slot/token budget |
| POST | `/api/v1/agents` | owner creates a lead (root agents use the bot route) |
| POST | `/api/v1/agents/{id}/pause` | pause the subtree |
| POST | `/api/v1/agents/{id}/resume` | resume if every ancestor has room |
| POST | `/api/v1/agents/{id}/archive` | archive read-only |
| POST | `/api/v1/task-groups` | create a group for an agent |
| GET | `/api/v1/task-groups?lead_agent_id=&state=` | list |
| GET | `/api/v1/task-groups/{id}` | group, items, events, rollup |
| PATCH | `/api/v1/task-groups/{id}` | title, goal, priority, budget, deadline |
| POST | `/api/v1/task-groups/{id}/pause|resume|cancel` | lifecycle |
| POST | `/api/v1/task-groups/{id}/items` | add an item |
| PATCH | `/api/v1/task-items/{id}` | edit or transition |
| GET | `/api/v1/task-groups/{id}/events?after=` | event page |

Every route follows the existing HOST/ORIGIN admission and the typed error
envelope. New codes: `agent_unknown`, `agent_limit_reached`,
`agent_cycle`, `slot_budget_exceeded`, `group_unknown`, `item_unknown`,
`state_invalid`.

### Hidden conversations, folders and workspace

- A root uses its bot conversation, folder and workspace.
- A lead gets one hidden conversation and one hidden folder (`Lead · <name>`)
  created in the same transaction; the folder is its memory scope.
- A persistent subagent gets the same; an ephemeral subagent gets a hidden
  conversation but no folder (A003 creates it).
- Every agent inherits the root's `workspace_id`; if the root has no workspace,
  the field is null and workspace tools are unavailable until one exists.
- All agent conversations and folders are excluded from Recents, Projects,
  search and the project picker by their `agents` link.

### Tree

`#/agents` renders the root's tree at any depth: root, leads, subagents, each
with state, active/paused, slots used and available, token budget, active group
and last activity. `#/agents/{id}` shows one agent's children and groups. The
root chat remains the primary interface.

## 8. Ordered work packages

**WP1 — Migration and store.** Schema 40, backfill of existing bots, the agent
tree queries, slot accounting, group/item/event CRUD and state transitions in
`agents.rs`.

**WP2 — Routes.** Agent and group routes, admission, slot refusals, cycle
checks, cascade and archive semantics.

**WP3 — Hidden conversations, folders and workspace.** Atomic creation for a
lead or persistent subagent; workspace inheritance; exclusion from every list and
search query.

**WP4 — Web API and tree.** Types in `api.ts`, `agents-state.svelte.ts`, the
read-only tree, slot display and group list.

**WP5 — Tests and docs.** Migration/backfill, tree, slots, exclusions, cascade,
archive, and the new `architecture/agents.md`.

## 9. Crash, cancel and concurrency

- Agent creation is one transaction: agent, conversation, branch and folder
  commit together or not at all.
- Group creation is one transaction; a duplicate idempotency key returns the
  existing group.
- Slot checks are conditional on the parent's active descendants; two concurrent
  activations cannot both take the last slot.
- Pause cascades in one transaction; resume re-checks every ancestor.
- Cancel and archive are conditional updates; a stale transition is a 409.
- Deleting a root cascades; deleting a lead is refused while it owns a live
  group, unless the group is archived or reassigned.

## 10. Migration and compatibility

- Additive migration 0040; existing bot rows are backfilled to root agents.
- The `bots` table is untouched; bot routes and bot-owned tables keep working.
- `agents.conversation_id` and `folder_id` are null for roots and resolved
  through `bots`.
- Export format 8 is A008; A002 itself does not change the portable bundle.
- Backup includes the new tables automatically.

## 11. Tests and verification commands

- Store: backfill, root cap, kind/parent checks, slot accounting, cycle
  refusal, group/item transitions, cascade, archive, tree query.
- Server: routes, admission, unknown ids, invalid transitions, slot refusals,
  hidden conversation exclusions.
- Web: tree rendering at depth, slot display, empty/error states, keyboard and
  axe.
- E2E: a root with a lead and a sub-lead; the tree shows three levels; a paused
  agent does not consume a slot; the lead's conversation never appears in
  Recents.
- Gates: `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test -p eggui-store`, `cargo test -p eggui-server`,
  `npm --prefix web run check`, `npm --prefix web run build`.

## 12. Docs

- New `architecture/agents.md`: kinds, depth, lifetime, states, slots, memory
  scope, shared workspace, hidden conversations and authority.
- Update `architecture/bots.md` with the root-agent relationship.
- Update `plans/001-terminology-and-domain-model.md` with agent, lead,
  subagent, slot budget, group and work item.

## 13. Acceptance

1. Every existing bot has a root agent row; bot behaviour is unchanged.
2. The owner can create a lead and a sub-lead; the tree shows arbitrary depth
   within slots.
3. A paused agent does not consume a slot; activating it requires room on every
   ancestor.
4. A lead has a hidden conversation and folder; neither appears in Recents,
   Projects or search.
5. An agent inherits the root's workspace; memory is not stored there.
6. A group with items and events works; states transition correctly.
7. Deleting a root removes the subtree; deleting a lead with a live group is
   refused.
8. No delegation, message, grant or memory retrieval is possible yet.
9. All gates pass; the migration and e2e evidence is captured.

## 14. Stop conditions

- Stop if backfilling a bot to a root agent changes a bot response or a wake.
- Stop if a hidden agent conversation cannot be excluded from every list and
  search query without a broad rewrite; add an explicit `visibility` column
  first.
- Stop if slot accounting can exceed a parent budget under concurrency.
- Re-scope if the lead folder cannot be made non-deletable through the generic
  folder routes.

## 15. Closure evidence and handoff notes

Closure evidence: a record under `plans/closure/autonomy/` with the commit, the
backfill matrix, the slot accounting matrix, the route and transition evidence,
the exclusion checks, the tree captures and the known risks.

This is the schema the rest of the line stands on. Keep the root's bot record
untouched and keep the hierarchy additive. Do not add delegation, notes or
grants here; A003, A004 and A006 own those.
