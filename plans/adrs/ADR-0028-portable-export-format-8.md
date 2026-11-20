# ADR-0028 — Portable export format 8

Status: **accepted**, 2026-11-19 (owner direction). Authorizes
[A008](../implementation/autonomy/008-portable-export-and-archive.md).

Related: [ADR-0025](ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md)
(agents), [ADR-0027](ADR-0027-agent-memory-retention-and-autonomous-writes.md)
(memory), [ADR-0023](ADR-0023-general-mcp-client.md) (MCP security state).

## Context

Portable export is format 7: conversations, branches, messages, runs, events,
folders, folder assignments, memories and widget snapshots. Import accepts 1–7
with merge and replace modes. Bots are **not** in the bundle, and a folder has no
bot, agent or group link.

The agent hierarchy makes that gap a real data-loss risk. A root agent owns a
tree of leads and subagents; groups, items, messages, notes, blackboard entries
and memory all hang off it. If only conversations travel, the hierarchy, the
work state and the coordination record are lost. The owner explicitly wants the
data exportable.

At the same time, some state must not travel: capability grants, MCP approvals,
usage rows, wakes, checks and audit are local security or operational state. A
restored agent must not start running or spending on its own.

## Decision

1. **Format 8 carries the owner-visible agent system.** It adds root bot
   identity, agents at any depth (kind, parent, lifetime, state, slot and token
   budgets, continuity), groups, items, events, agent messages, notes, blackboard
   entries and memory (items, episodes, summary nodes, quarantine status).

2. **It excludes local security and operational state.** No capability grants,
   MCP approvals, audit rows, usage ledger, wakes, checks, embeddings, workspace
   files or pending questions. Embeddings are rebuilt on import; a workspace is
   reattached locally, not carried.

3. **Every imported agent restores paused.** A root, lead or subagent imports with
   `state='paused'` and `pause_reason='imported'`; nothing runs until the owner
   resumes it. An ephemeral agent imports `archived` and cannot run.

4. **Roots match by bot id; descendants remap.** An existing root is reused; a
   missing root is created paused. Leads and subagents get new ids while keeping
   their parent links. Kind, cycle freedom and slot budgets are re-validated; an
   overflowing tree imports paused with the overflow archived, never silently
   activated.

5. **Replace keeps local roots.** Replace mode clears conversations, folders,
   memories, tasks and messages as today, but it never deletes a local root bot.
   A full machine migration is a separate explicit action. An imported group
   whose owner is absent is `blocked` with `owner_missing`.

6. **The bundle is the import source; the archive is for reading.** A per-group
   `GET /api/v1/task-groups/{id}/export?format=md|json` returns the group, items,
   events, messages, notes, blackboard, results, evidence, verification and cost.
   Markdown and JSON archives are not re-importable.

7. **Backup includes the tables and scrubs security state.** SQLite backup keeps
   agents, groups, messages, notes, blackboard and memory; it removes grants,
   approvals and pending approvals. A restore leaves every agent paused.

## Consequences

- No SQL migration. The database schema is unchanged; the portable format moves
  to 8.
- New portable types (`PortableBot`, `PortableAgent`, `PortableAgentMessage`,
  `PortableAgentNote`, `PortableBlackboardEntry`) and task records; the import
  preview gains bot, agent, lead, subagent, message, note, blackboard, group and
  unowned counts.
- Formats 1–7 still import; an older build refuses format 8 with the existing
  error.
- The archive gives the owner a human-readable artifact without a second export
  format.
- A restored tree is inert until resumed; the owner sees what was paused.

## Affected subsystems

Local Ops (export/import, backup), Autonomy (agents, groups, messages, notes,
blackboard), Memory (items, episodes, nodes, quarantine), Bots (root identity).

## Alternatives considered

1. **Keep bots and agents local-only.** Rejected: the hierarchy and work state
   would be lost, which defeats the owner's portability requirement.
2. **Export everything, including grants and usage.** Rejected: security state
   must not travel; a restored grant would widen access silently.
3. **A separate archive only.** Rejected: it is not re-importable; the owner
   wants a portable bundle, not just a readable report.
4. **A full database copy as the only export.** Rejected: not mergeable, not
   portable across schema versions, and it carries secrets.
5. **Activate imported agents.** Rejected: an import must never start spending
   or acting on its own.

## Compatibility

Format 8 is additive and serde-defaulted; old bundles and clients stay
compatible. Existing roots are matched by bot id. Existing limits stay; the new
sections get their own. A restore of a pre-8 backup leaves agents paused as
today's MCP restore does.

## Residual risks

- **Large bundles.** Agents, messages and notes can grow; the limits and the
  archive split bound the size.
- **Untrusted content.** Messages and notes are agent-authored; the import treats
  them as data, never instructions.
- **Paused-restore surprise.** An owner may expect an imported tree to run; the
  preview and the paused banner must say it will not.
- **Partial compatibility.** An older build cannot read format 8; the error is
  explicit and the bundle remains intact.
