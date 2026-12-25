# A007 — Agent tree and owner console

Status: The web owner console is implemented; no schema change. Its delivered scope and the limits of the current server/API contract are recorded in the [A007 closure record](../plans/closure/autonomy/007-status.md).
Plan: [A007 — Agent tree and owner console](../plans/implementation/autonomy/007-agent-tree-and-owner-console.md).
Related architecture: [Agents](agents.md), [Memory](memory.md), [MCP](mcp.md), [in-chat UI](in-chat-ui.md). Decisions: [ADR-0025](../plans/adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md), [ADR-0026](../plans/adrs/ADR-0026-permissive-access-and-mcp-trust.md).

## Screens and navigation

| Hash route | Screen | Owner-facing content |
|---|---|---|
| `#/agents` | Agent tree | Nested agents, state, slot availability, spend/attention summaries, and links to detail. |
| `#/agents/{id}` | Agent detail | Identity, budgets/slots, lifecycle controls, notes and memory panels, groups, and a read-only messages/reports panel. |
| `#/groups/{id}` | Group board | Group state and cost, work-item state/verification/cost, events, and a filtered read-only blackboard. |
| `#/queue` | Owner queue | Root-question and work/access decision rows, plus the separately loaded quarantined-memory review area. Work reviews link to the matching Work items row. |
| `#/tasks` | Work items | The full bounded, searchable work-item list across the agent tree with result projection, deliverables and the verify/waive/cancel actions. A review link carries group, state and item query parameters so the matching row is selected. |

The sidebar adds the Agents, Owner queue and Work items entries; the tree/detail/board/queue/work-items screens are a control plane, not another chat surface. Selecting an agent does not start a run. Lifecycle and queue mutations are explicit actions; transcript, notes, blackboard, and memory inspection do not edit their underlying content. Destructive lifecycle dialogs state what is retained. The Agents page links to the Owner queue and Work items rather than repeating their rows or actions.

The owner queue refreshes on focus/visibility and after queue mutations, with a bounded 60-second timer while visible. Group boards resolve the root viewer for the group blackboard and expose filters without write controls. The keyboard and axe evidence is limited to the checks recorded in the closure record, not a claim of a complete manual accessibility audit.

## Read and write boundaries

- **Tree/detail:** the nested tree is a projection of existing agent routes. Detail may expose lifecycle, budget, grant, note, memory, and message panels, but each API action still depends on a registered server route.
- **Messages:** the panel is read-only. In this checkout the client calls `GET /api/v1/agents/{id}/messages?viewer_agent_id=`, but that path is not registered in the server route table. A 404 is rendered as a non-blocking `status`; the panel does not claim to show message content until the route exists.
- **Group board:** group/item state, verification and token cost are display-only. Blackboard entries are read-only and filtered by kind.
- **Owner queue:** the client reads `GET /api/v1/owner-queue?root_agent_id=`. A review/blocked work item links to its matching Work items row instead of duplicating verify/waive/cancel actions; those actions live on `#/tasks`. A root-question row is answerable only when it contains a structured `question_id`; the UI will not reinterpret the row's message ID as a question-set ID. A row without that field is visibly read-only.
- **Memory/MCP queue:** memory-proposal review is an unavailable placeholder. A006 grant and quarantined-memory wrappers currently use paths different from those registered in the server route table (details below); their actions are not treated as verified.

## Current integration gaps (2026-11-20)

1. Store `owner_queue` projects an open root `agent_messages` question with the message ID as `id` and the message body as `reason`; it does not supply a structured question-set `question_id`. The separate M001 answer API expects a question-set ID. The A007 UI and test deliberately keep such a row read-only. See `crates/eggui-store/src/agents.rs:3568`, `web/src/lib/components/agents/OwnerQueue.svelte:133`, and `web/src/lib/api.ts:1337`.
2. The client requests `/api/v1/agents/{id}/messages`, absent from the routes around `crates/eggui-server/src/main.rs:1105-1140`. It shows an unavailable status rather than failing the detail screen.
3. The web grant wrapper uses `/api/v1/agent-grants` and `/api/v1/agent-grants/{id}` (`web/src/lib/api.ts:1400`); the current server registers per-agent grant routes under `/api/v1/agents/{id}/grants` and `/api/v1/agents/{id}/grants/{grant_id}` (`crates/eggui-server/src/main.rs:1116`).
4. The quarantine wrapper uses `/api/v1/memory/quarantine...` (`web/src/lib/api.ts:1410`), while the server registers `/api/v1/agent-memories/quarantined...` (`crates/eggui-server/src/main.rs:1129`). The queue may therefore show the unavailable state; promotion/edit/rejection are not proven against this server build.

These differences are recorded as contract questions, not silently papered over with client or Rust route changes. The closure record lists the smallest decisions needed to establish the owner-answer and A006 route contracts.

## Evidence

The screen inventory, exact gate results, queue-resolution proof, keyboard/axe scope, screenshots, and acceptance matrix are in [A007 closure](../plans/closure/autonomy/007-status.md). The console source is under `web/src/lib/components/agents/`; API wrappers are in `web/src/lib/api.ts` and route registration is in `crates/eggui-server/src/main.rs`.
