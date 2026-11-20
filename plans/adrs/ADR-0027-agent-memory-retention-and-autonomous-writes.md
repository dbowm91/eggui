# ADR-0027 — Agent memory, retention and autonomous writes

Status: **accepted**, 2026-11-19 (owner direction). Authorizes
[A005](../implementation/autonomy/005-memory-hierarchy-and-hybrid-retrieval.md)
and the memory half of
[A006](../implementation/autonomy/006-autonomous-writes-and-mcp-trust.md).

Related: [ADR-0008](ADR-0008-owner-controlled-scoped-memory-and-incognito.md)
(scoped memory), [ADR-0011](ADR-0011-incognito-means-memory-off.md) (incognito),
[ADR-0025](ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md) (agents),
[ADR-0026](ADR-0026-permissive-access-and-mcp-trust.md) (access).

## Context

Memory today is lexical, owner-controlled and folder-scoped. A bot's hidden
folder is its memory scope; retrieval is FTS5 plus a weighted score; extraction
is evidence-grounded; consolidation archives duplicates; compaction writes a
deterministic 4 KiB digest. The evaluation gate at 4,436 items shows paraphrase
recall 0.864 against a 0.80 threshold, so semantic retrieval remains
unauthorized.

The agent model changes the requirements:

- A lead may run for weeks. Its memory must outlive a group and travel with the
  agent when it is moved or repurposed.
- An ephemeral subagent needs no memory at all; giving it one would be noise.
- A persistent subagent may accumulate deep niche expertise, which is exactly why
  a lead would transplant it into another role.
- Agents share the root's VM. If memory were stored there, an agent could edit a
  superior's memory to circumvent a decision. Memory must stay host-side and be
  reachable only through a scoped API.
- The current proposal-only write path produced 11 proposals, all expired, none
  applied. It is not a learning path in practice.
- The owner wants agent data to be exportable, including memory.

## Decision

1. **Memory is agent-scoped, not group-scoped.** A persistent agent's hidden
   folder is its memory scope. A group is a task and has no memory. A repurposed
   lead keeps its memory; a superseded or archived agent keeps it read-only.

2. **Only persistent agents have memory.** A lead is always persistent. A
   subagent may be ephemeral (no folder, no continuity, no extraction) or
   persistent (own folder and memory). An ephemeral agent's transcript is
   retained for seven days, then pruned; its result and evidence stay.

3. **Memory is host-side.** The database, folders and FTS index are never mounted
   in the shared VM. An agent reads and writes only its own memory through the
   harness API. The root may read a descendant's memory read-only for oversight;
   a subagent cannot read a sibling's or a superior's memory.

4. **Moving an agent keeps its memory.** `move_agent` changes the parent link and
   the oversight path, not the folder. The destination parent can read the
   agent's memory for oversight; the subject still cannot edit a superior's.

5. **Episodes and a summary tree.** A task, wake or chat settle writes a bounded,
   deterministic episode from events and the result, labelled with its source. A
   compaction writes a level-1 summary node; a project summary aggregates it.
   Every node keeps the 4 KiB cap and the drift guard. No model call is added to
   the write or retrieval hot path.

6. **Hybrid retrieval stays behind the gate.** A dense channel is optional and
   configured by an owner-supplied embedding provider. It ships off by default.
   `MEMORY_RETRIEVAL_VERSION` becomes 5 only after the existing gate passes on a
   realistic corpus; until then it stays 4. Vectors are derived and rebuilt on
   import; they are never exported.

7. **Autonomous writes are quarantined.** A persistent agent may write a memory
   item with `origin='autonomous'`, `evidence_role='assistant'`, confidence at
   most 0.5 and `status='quarantined'`. The quote must resolve to stored
   evidence — a task result's evidence field or a stored tool result — never the
   agent's own prose. Retrieval includes at most two such items and 2 KiB, in a
   labelled `[unverified]` segment. They never enter the profile, pinned or
   summary segments and never supersede owner evidence.

8. **The owner audits.** A quarantine queue lets the owner promote, edit or
   reject; bulk actions are one transaction. A promotion is conditional and
   auditable.

9. **Proposals do not disappear silently.** A proposal expires after 14 days with
   a 24-hour notice, a `stale_reason` and a re-resolution at apply time. Bulk
   review is supported. No proposal is auto-applied.

10. **Notes and blackboard are not memory.** `agent_notes` and
    `blackboard_entries` are coordination aids (ADR-0025); they are not stored
    in `memories`, never enter retrieval and never become evidence.

## Consequences

- Schema 43 adds `memory_episodes`, `memory_summary_nodes` and
  `memory_embeddings`; schema 44 widens `memories.origin`/`status` and the
  proposal lifecycle.
- The memory block becomes a per-agent section; the root's context gains a
  descendant-memory oversight route, not descendant memory text.
- Extraction runs per persistent agent; an ephemeral agent creates no job.
- The owner gets a quarantine queue and a proposal lifecycle that does not
  silently drop work.
- Export format 9 carries episodes and nodes; format 10 carries quarantine
  origin/status.

## Affected subsystems

Memory (store, retrieval, extraction, evaluation), Autonomy (agent scopes,
retention, notes/blackboard separation), Bots (root memory), Local Ops (export,
backup), Coding (host-side isolation from the shared VM).

## Alternatives considered

1. **Group-scoped memory.** Rejected: a repurposed lead would lose its expertise,
   which is the asset the owner wants to transplant.
2. **Shared team memory.** Rejected for now: cross-agent contamination and
   unclear ownership; explicit promotion is safer.
3. **Auto-apply autonomous writes.** Rejected: the agent's own prose could become
   a fact and poison the owner's memory.
4. **Proposal-only writes.** Rejected in practice: 11 proposals, all expired,
   none applied; the agent could not learn.
5. **Embeddings on by default.** Rejected until the gate passes; the lexical
   system is still inside its threshold, and provider-backed embeddings add an
   egress path.
6. **An external vector database.** Rejected: a derived table in the existing
   SQLite file is enough and keeps the local-first property.

## Compatibility

Existing memories, entities and FTS entries are preserved by the rebuild.
Existing global and project scopes are unchanged. The retrieval version stays 4
until the gate. An older export imports without episodes, nodes or quarantine.
The realistic loader remains opt-in.

## Residual risks

- **Quarantine contamination.** A labelled segment still reaches the prompt;
  caps, labels and the audit queue bound the risk.
- **Gate margin.** Paraphrase recall is 0.864 at 4,436 items; a larger store may
  fall below 0.80. The eval is the trigger for hybrid, not a guess.
- **Embedding egress.** A provider-backed embedder sends memory text off the
  machine; the owner must configure it explicitly.
- **Memory sprawl.** Episodes and nodes grow with time; retention, consolidation
  and per-agent budgets are required.
