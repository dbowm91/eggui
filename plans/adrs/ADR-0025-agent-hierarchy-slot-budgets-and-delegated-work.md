# ADR-0025 — Agent hierarchy, slot budgets and delegated work

Status: **accepted**, 2026-11-19 (owner direction). Authorizes
[A002](../implementation/autonomy/002-agents-groups-and-work-items.md),
[A003](../implementation/autonomy/003-delegation-and-subagents.md),
[A004](../implementation/autonomy/004-lead-verification-and-owner-queue.md) and
[A007](../implementation/autonomy/007-agent-tree-and-owner-console.md); sets the
agent model that A005–A008 build on.

Related: [ADR-0019](ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (bots),
[ADR-0020](ADR-0020-owner-bot-capability-grants.md) (grants),
[ADR-0026](ADR-0026-permissive-access-and-mcp-trust.md) (access),
[ADR-0027](ADR-0027-agent-memory-retention-and-autonomous-writes.md) (memory),
[ADR-0028](ADR-0028-portable-export-format-8.md) (export).

## Context

A bot is a first-class owner object: one conversation, one hidden memory folder,
one workspace, one daily token budget and a wake queue. That model is excellent
for a single always-on assistant and wrong for an operator that coordinates a
large amount of work across topics.

The owner's direction is explicit:

- The top-level bot delegates a group to a lead. The lead owns the long-horizon
  task, may ask the top-level bot clarifying questions, and reports back to it —
  not to the owner.
- A lead may delegate to subagents, which may be ephemeral (one task, no memory)
  or persistent (own memory, follow-up work).
- There is no fixed depth. A lead given 20 slots may create two sub-leads with 10
  each; each sub-lead counts itself, leaving 9 for its own children. The tree can
  take whatever shape fits the budget.
- Only **active** agents count against slots. A lead may keep many more agents
  paused, with their memory and expertise, and activate the right specialist when
  a slot frees.
- A lead may move a specialist to another sub-group; the specialist's memory
  travels with it. That is how niche expertise is transplanted.
- Leads keep notes on agents and a group blackboard to coordinate work.
- The top-level bot has final authority: it can pause, archive, delete, repurpose
  or supersede a lead and read the group's workings.

The existing bot object cannot express this: it has no parent, no kind, no slot
budget, no task object and no internal message channel. Adding a second agent
system beside it would duplicate identity, budget, conversation and memory. The
decision is therefore about the canonical shape of the agent object, not just a
new table.

## Decision

1. **`agents` is the canonical hierarchy table.** The existing bot remains the
   root agent's owner-facing record; `agents.bot_id` links the root node to it.
   Leads and subagents have no bot row: their conversation, folder, model, budget
   and slots live on `agents`. Bot routes, wakes, usage and MCP tables are
   untouched.

2. **Three kinds, arbitrary depth.** `main` (root), `lead` and `subagent`.
   There is no depth constant. A parent link must not create a cycle, and a root
   tree is capped at a safety limit (500 agents) in addition to its slots.

3. **Slots bound active headcount.** `slot_budget` is the maximum number of
   active **descendants**. A child consumes `child.slot_budget + 1` from its
   parent. Paused, retired, archived and deleted agents do not count; pausing an
   agent pauses its subtree. The harness refuses a creation, activation or move
   that overflows any ancestor. The model cannot overrun a slot budget.

4. **Token budgets are separate.** `daily_token_budget` is spend, not headcount.
   The root's budget is the existing bot budget; a lead's is set by its parent.
   Both attenuate and both roll up. A parent may raise a child only within its own
   remaining allowance.

5. **Groups and work items are the work objects.** A group belongs to one agent,
   usually a lead. An item belongs to a group and has an assignee, acceptance
   criteria, a budget, a deadline, a result and a verification state. Events are
   append-only. A group is **not** a memory scope; the agent's memory outlives it.

6. **Ephemeral and persistent agents.** An ephemeral agent has a hidden
   conversation, no folder and no continuity; it settles one item, reports and is
   archived. Its transcript is retained for seven days (configurable), then
   pruned; the result, evidence and events stay. A persistent agent keeps its
   folder and transcript until archived or deleted.

7. **Shared VM, host-side memory.** All agents under a root share the root's
   coding workspace. Memory lives in the host database and is reached only
   through the harness API; it is never mounted in the VM. An agent cannot edit a
   superior's memory through the filesystem.

8. **Move and transplant.** `move_agent` changes the parent (and optionally the
   group) after a cycle check, a destination slot check and a grant attenuation
   check. Memory and notes travel with the agent. A lead may move within its
   subtree; the root may move across roots.

9. **Notes and blackboard.** A lead keeps `agent_notes` about its specialists
   (skills, reliability, history), visible to the author and its ancestors, not
   the subject. A group has a `blackboard` of findings, claims, decisions,
   questions, artifacts and status. Notes and blackboard entries are coordination
   aids, not memory, and are never instructions.

10. **Authority is hierarchical but the root is absolute.** A lead may create,
    pause, activate, move, retire and re-route its descendants within its slots
    and grants. The root may do all of that to any agent, reassign a group,
    repurpose a lead, supersede it or delete the subtree. The owner may override
    the root. The owner talks only to the root; every other question is an
    internal message.

## Consequences

- Schema 40 adds `agents`, `task_groups`, `task_items` and `task_events`;
  schema 41 adds agent runs, messages and `agent_wakes`; schema 42 adds the
  agent ledger, lifecycle events, notes, blackboard and the notification links.
- New routes for the tree, groups, items, messages, notes, blackboard, move and
  lifecycle; new tools `delegate_agent`, `ask_parent`, `answer_agent`,
  `report_parent`, `manage_agent`, `manage_subagent`, `task_verify`.
- The scheduler gains an `agent_wakes` queue beside `bot_wakes`; the root keeps
  the existing bot queue.
- The root's context gains a bounded Team section; the owner console becomes the
  control plane.
- A lead is a real long-lived agent with its own memory, budget and slot
  allocation; the root is no longer the only place where work can live.

## Affected subsystems

Bots (root identity, wakes, budget), Autonomy (agents, groups, messages, notes,
blackboard), Memory (agent scopes), Coding (shared workspace), Tools (AGENT
surface), Chat UX (tree, console), Local Ops (export/backup).

## Alternatives considered

1. **Full bot→agent rebuild.** Cleaner long-term, but it would rebuild
   `bot_wakes`, `bot_usage_calls`, `bot_checks` and `bot_mcp_*` in the same
   migration. Rejected for now; the root link keeps the blast radius small.
2. **Fixed depth two.** Rejected: the owner explicitly wants arbitrary shape
   within a slot budget.
3. **Direct-child allowance.** Rejected: it cannot express the 20 → 10 + 10 → 9
   shape the owner described.
4. **A separate task-run entity.** Rejected: it duplicates streaming, events,
   cancellation and usage; an ordinary run in a hidden conversation reuses them.
5. **Group-scoped memory.** Rejected: a repurposed lead must keep its expertise,
   so memory belongs to the agent.
6. **Peer-to-peer agents.** Out of scope: the hierarchy and the root's veto are
   the product.

## Compatibility

Additive. Existing bots are backfilled to root agents; bot routes and tables are
unchanged. No existing conversation, run or memory changes shape. The three-bot
cap remains a three-root cap. Export format 8 is ADR-0028.

## Residual risks

- **Slot races.** Two concurrent activations must not take the last slot; the
  allocation is a conditional update and the check runs in one transaction.
- **Tree sprawl.** Paused specialists can accumulate; the total cap, the owner
  console and per-root storage limits bound it.
- **Shared VM cross-contamination.** Agents can read each other's files; memory
  is isolated, but secrets must not be placed in the workspace.
- **Lead drift.** A long-lived lead can accumulate stale notes or memory; A004's
  verification and A005's memory hygiene bound it, and the root can supersede it.
