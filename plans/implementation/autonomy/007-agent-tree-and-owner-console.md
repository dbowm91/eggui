# A007 — Agent tree and owner console

Status: **implemented; closure recorded with partially proven acceptance** (2026-11-20). No schema change.
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md)
and [ADR-0026](../../adrs/ADR-0026-permissive-access-and-mcp-trust.md) accepted
2026-11-19.
Primary class: UX.
Owner surface: web `#/agents`, `#/agents/{id}`, `#/groups/{id}`; sidebar.
Refs: [autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[A004](004-lead-verification-and-owner-queue.md),
[A006](006-autonomous-writes-and-mcp-trust.md),
[spec](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md),
[roadmap](../../002-long-term-roadmap.md),
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md),
[ADR-0026](../../adrs/ADR-0026-permissive-access-and-mcp-trust.md).

## 1. Repository baseline

- Schema 44 after A006; the agent tree, groups, messages, budgets, lifecycle,
  grants and the owner queue exist as routes.
- The root chat is the only owner-facing surface; there is no tree, no group
  board, no message log and no lifecycle control.
- The sidebar shows root bots; leads and subagents are hidden.
- The board from A002 is read-only and group-centric.

## 2. Objective

Give the owner one console to see and control the whole tree: who exists, what
they are doing, what they cost, what they are saying, which specialists are
paused with retained memory, what needs a decision, and what can be activated,
moved, paused, archived, repurposed or deleted. The root chat remains the primary
interface; the console is for visibility and authority.

## 3. Readiness and dependencies

- **Hard:** A004 and A006 closed.
- **Interface:** the agent, group, message, budget, lifecycle and queue routes;
  `app-state`, `routes.ts`, the sidebar.
- **Soft:** A005 (memory oversight) and A008 (export cards).
- **Operational:** a root with at least one lead.

## 4. Inspected current-state evidence

- `routes.ts` has no `agents` or `groups` route; unknown routes fall back to
  chat.
- The sidebar has one row per bot; a tree needs a new entry and a nested view.
- The existing context panel is per-conversation; the console needs a
  cross-agent view.
- The owner queue route returns root questions, blocked items, MCP approvals and
  memory proposals; nothing renders it.

## 5. Invariants

- The root chat is never replaced by the console; a link from a chat message
  opens the relevant group or agent.
- The console is read-only for transcripts and memory; the only writes are the
  explicit lifecycle, budget, grant and queue actions.
- The owner sees every agent in the tree, including archived and superseded
  nodes.
- A child's internal question is visible in the console but never appears as an
  owner question card.
- Every destructive action asks for confirmation and states what is retained.
- The console is keyboard navigable and passes axe with zero violations.
- No polling storm: refresh on focus, after a mutation, and on a bounded
  interval while the page is visible.

## 6. Non-goals

- A second chat surface for leads or subagents.
- Editing a transcript or a memory item in place.
- A graph visualization or a free-form canvas.
- Mobile-first redesign.
- Live token-by-token streaming for every agent.

## 7. Screens and routes

| Route | Screen | Content |
|---|---|---|
| `#/agents` | Tree | root, leads, subagents at any depth; state, active/paused, slots used/free, token spend, active group, unread, blockers |
| `#/agents/{id}` | Agent detail | identity, slots/token, grants, lifecycle, messages, notes, groups, memory link |
| `#/groups/{id}` | Group board | items, states, verification, events, cost, assignee, blackboard |
| `#/queue` | Owner queue | root questions, review/blocked items, MCP server reviews, memory proposals |

The sidebar gains one "Agents" entry with the live count of agents needing
attention. Root bots keep their existing rows.

## 8. Components and state

- `AgentsPage.svelte` — tree and filters (state, kind, attention).
- `AgentTree.svelte` — nested rows at any depth, keyboard expand/collapse, status badges, active/paused.
- `AgentDetail.svelte` — identity, slots, token budget, grants, lifecycle.
- `AgentMessages.svelte` — question/answer/report/request log, read-only.
- `AgentSlots.svelte` — active vs paused, used/free, activate/pause.
- `AgentNotes.svelte` — the lead's notes, author-visible, subject-hidden.
- `BlackboardPanel.svelte` — group entries by kind, read-only with filters.
- `MoveAgentDialog.svelte` — destination parent/group, slot check, cycle check.
- `AgentBudget.svelte` — allocated vs spent, child sum, raise/lower.
- `AgentLifecycle.svelte` — pause/activate/archive/repurpose/supersede/move/delete.
- `GroupBoard.svelte` — items, verification, events, cost, blackboard.
- `OwnerQueue.svelte` — one row per decision; answer, waive, review, approve.
- `agents-state.svelte.ts` — load, refresh, optimistic lifecycle with rollback.
- `owner-queue-state.svelte.ts` — queue load and resolve.

## 9. Ordered work packages

**WP1 — Routes and state.** `routes.ts`, API types, `agents-state`, refresh and
error handling.

**WP2 — Tree and detail.** Nested rows, active/paused, slots, token budget,
grants, lifecycle controls, notes.

**WP3 — Messages and board.** Message log, group board, verification, events,
blackboard, move dialog.

**WP4 — Owner queue.** One decision per row, resolve actions, notification
dedupe.

**WP5 — Accessibility and tests.** Keyboard, focus, axe, empty/error states.

## 10. Crash, cancel and concurrency

- A lifecycle action is optimistic with rollback on a 409.
- Two tabs are last-write-wins; the page refetches on focus.
- A destructive action requires a typed confirmation naming the agent and what
  is retained.
- A refresh in flight does not clear the current selection.
- The console never starts a run; it only calls lifecycle and queue routes.

## 11. Migration and compatibility

- No migration.
- `#/agents` is additive; an older client ignores it.
- The root bot rows and chat routes are unchanged.

## 12. Tests and verification commands

- Unit: tree ordering, status badges, budget arithmetic, queue dedupe,
  optimistic rollback.
- E2E: a root with two leads and a subagent; the tree shows them and the slot
  counts; pause a specialist and activate another; open its messages and notes;
  read the group blackboard; move the subagent to another lead; answer a root
  question from the queue; repurpose a lead and see the new group.
- Accessibility: axe zero violations on all four screens.
- Gates: `npm --prefix web run check`, `npm --prefix web run test`,
  `npm --prefix web run build`, and the e2e suite.

## 13. Docs

- `architecture/agents.md` gains the console surfaces.
- `architecture/in-chat-ui.md` or `chat-flow.md` gains the queue link.

## 14. Acceptance

1. The owner sees the whole tree at any depth, including paused, archived and
   superseded agents.
2. The tree shows slots used and free; an activation is disabled with a reason
   when every ancestor is full.
3. A lead's detail shows slots, token budget, grants, lifecycle, messages and
   notes.
4. The group board shows items, verification, cost and the blackboard.
5. The move dialog refuses a cycle or a full destination before submitting.
6. The owner queue resolves a root question, a blocked item, an MCP server
   review and a memory proposal.
7. A destructive action names what is retained.
8. The root chat remains the primary interface; no second chat is introduced.
9. Axe zero; keyboard complete; all gates pass.

## 15. Stop conditions

- Stop if the console needs a second chat surface; it is a control plane, not a
  chat.
- Stop if a child question can appear as an owner question card.
- Stop if a destructive action can run without confirmation.
- Stop if the console can activate an agent without a free slot on every
  ancestor, or move one into a cycle.
- Stop if a note is visible to its subject or the blackboard is editable by a
  read-only viewer.
- Re-scope if the tree needs a graph library; a nested list is enough.

## 16. Closure evidence and handoff notes

Closure evidence: a record under `plans/closure/autonomy/` with the browser
captures, keyboard and axe evidence, the queue resolution proof and the known
risks.

The console is where the owner's authority becomes usable. Keep it read-only for
content and explicit for actions.
