# A008 — Portable export format 8

Status: **implemented; closure recorded with three schema-bound acceptance items open** (2026-11-20). No SQL migration; portable export formats 8, 9 and 10.
[ADR-0028](../../adrs/ADR-0028-portable-export-format-8.md) accepted
2026-11-19.
Primary class: portability.
Owner surface: Local operations (export/import), Autonomy (agents, groups,
messages), Memory.
Refs: [autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[A002](002-agents-groups-and-work-items.md),
[A003](003-delegation-and-subagents.md),
[A004](004-lead-verification-and-owner-queue.md),
[A005](005-memory-hierarchy-and-hybrid-retrieval.md),
[A006](006-autonomous-writes-and-mcp-trust.md),
[search and export architecture](../../../architecture/search-and-export.md),
[ADR-0028](../../adrs/ADR-0028-portable-export-format-8.md).

## 1. Repository baseline

- Portable export is format 7: conversations, branches, messages, runs, events,
  folders, folder assignments, memories and widget snapshots. Import accepts
  1–7 with merge and replace modes.
- **Bots and agents are not in the bundle.** `ExportData` has no bot record and
  `FolderRecord` carries no bot, agent or group link.
- A root agent is linked to a bot; leads and subagents have their own
  conversations, folders, budgets, messages and grants.
- Task groups reference a lead agent; items reference an assignee agent;
  messages reference both ends.
- The export route is `GET /api/v1/export`; import is `POST /api/v1/import`
  with a dry-run preview.

## 2. Objective

Make the whole owner-visible agent system leave the machine in a form that can
be re-imported: root bots, the agent tree, groups, items, events, internal
messages and memory. Restore every imported agent **paused** so an import never
starts spending. Add a human-readable archive per group.

## 3. Readiness and dependencies

- **Hard:** A006 closed (the tree, messages and memory exist).
- **Interface:** `ExportData`, `ExportBundle`, `ImportPreview`, `FolderRecord`,
  `PortableConversation`, the import route and the backup path.
- **Soft:** A007 (console export cards).
- **Operational:** a round trip on a scratch data directory.

## 4. Inspected current-state evidence

- `ExportData` is a flat JSON object; the format version is selected by the
  highest feature present (7 for memories).
- `FolderRecord` has no bot, agent or group link, so a root, lead or subagent
  folder cannot be reconstructed.
- `PortableConversation` has no agent or group link.
- Merge import remaps conversation, folder and memory ids; replace import
  deletes conversations, folders and memories first.
- The three-root cap, the total tree cap and the slot budgets are product
  invariants; an import must not bypass them.

## 5. Invariants

- An imported root, lead or subagent is `paused` with
  `pause_reason='imported'`; nothing runs until the owner resumes it.
- Root agents match by bot id; leads and subagents remap by id and keep their
  parent link. A missing parent makes the subtree unowned and blocked.
- Kind, parent and cycles are re-validated on import; a parentless lead, a
  cycle or a slot overflow is refused, not silently flattened. There is no depth
  constant (ADR-0025).
- The bundle never contains capability grants, usage rows, wakes, approvals,
  audit rows or embeddings.
- Replace mode never deletes a local root bot; a full machine migration is a
  separate explicit action.
- The checksum covers every new section; a tampered bundle fails before a write.
- The human-readable archive is derived and read-only; it is not an import
  source.

## 6. Non-goals

- Exporting grants, usage, wakes, approvals or audit.
- Exporting embeddings (rebuilt on import).
- Exporting live run state or pending questions; they are transient.
- A cloud sync or a cross-machine protocol.
- Replacing the SQLite backup.

## 7. Protocol changes

### Format 8 additions

```rust
pub struct PortableBot { /* existing root identity: id, name, icon, color,
    instructions, role, conversation_id, folder_id, model binding, budget,
    continuity, created_at_ms */ }

pub struct PortableAgent {
    pub id: String,
    pub bot_id: Option<String>,        // root only
    pub kind: String,                  // main | lead | subagent
    pub parent_agent_id: Option<String>,
    pub depth: i64,                   // display cache; recomputed on import
    pub lifetime: String,              // ephemeral | persistent
    pub state: String,
    pub name: String,
    pub instructions: Option<String>,
    pub conversation_id: Option<String>,
    pub folder_id: Option<String>,
    pub model_connection_id: Option<String>,
    pub model_id: Option<String>,
    pub daily_token_budget: i64,
    pub slot_budget: i64,
    pub continuity: Option<String>,    // persistent only
    pub continuity_version: i64,
    pub created_at_ms: i64,
}

pub struct PortableAgentMessage {
    pub id: String,
    pub from_agent_id: String,
    pub to_agent_id: String,
    pub group_id: Option<String>,
    pub item_id: Option<String>,
    pub kind: String,
    pub body: String,
    pub status: String,
    pub created_at_ms: i64,
    pub answered_at_ms: Option<i64>,
}

pub struct PortableAgentNote {
    pub id: String,
    pub author_agent_id: String,
    pub subject_agent_id: String,
    pub body: String,
    pub tags: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

pub struct PortableBlackboardEntry {
    pub id: String,
    pub group_id: String,
    pub author_agent_id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub tags: String,
    pub status: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}
```

- `ExportData` gains `bots`, `agents`, `agent_messages`, `agent_notes`,
  `blackboard_entries`, `task_groups`, `task_items`, `task_events`.
- `FolderRecord` gains serde-defaulted `bot_id`, `agent_id`, `group_id`.
- `PortableConversation` gains serde-defaulted `agent_id`, `group_id`.
- `ImportPreview` gains `bots`, `agents`, `leads`, `subagents`,
  `agent_messages`, `agent_notes`, `blackboard_entries`, `task_groups`,
  `task_items`, `unowned_agents`, `archived_ephemeral`.
- Format 8 is selected when any bot, agent, task or agent message is present;
  9 and 10 are reserved for A005 and A006 extensions.

### What travels

| Travels | Stays local |
|---|---|
| Root bot identity, model binding, budget, continuity | Wakes, usage ledger, checks |
| Agent identity, kind, parent, lifetime, state, slot and token budgets | Capability grants, approvals, audit |
| Persistent agent continuity and memory | Embeddings (rebuilt) |
| Task groups, items, events, results, verification | Pending questions, live runs |
| Agent messages (question/answer/report/request) | Notifications |
| Agent notes and blackboard entries | Workspace files and VM state |
| Memory items, episodes, summary nodes | Memory proposals |

### Import algorithm

1. Validate format, checksum and limits (10 roots, 500 agents, 10k groups,
   100k items, 1M messages, 200k notes and blackboard entries).
2. **Roots:** match by bot id; reuse an existing root; otherwise insert a paused
   root. If the root cap is exceeded, import the extra roots as `retired`.
3. **Agents:** remap ids; validate kind, parent, cycle freedom and slot budgets;
   recompute depth; insert paused. An ephemeral agent imports `archived` and
   cannot run. A tree that overflows a slot budget is imported paused with the
   overflow nodes `archived`, and the preview counts them.
4. **Conversations and folders:** import as today, then apply the agent, bot and
   group links from the records.
5. **Groups and items:** remap ids; attach to the remapped lead and assignee;
   preserve states, results and verification. A group whose lead is missing is
   `blocked` with `owner_missing`.
6. **Messages, notes and blackboard:** remap both ends, the group and the author;
   preserve kind, status and timestamps; an open question imports closed with
   `imported`.
7. **Replace mode:** clear task, message and memory tables as today, keep every
   local root bot; imported roots are upserted paused.
8. **Merge mode:** the same upsert, with id remapping for agents and tasks.

### Human-readable archive

- `GET /api/v1/task-groups/{id}/export?format=md|json` returns the group, items,
  events, messages, notes, blackboard entries, results, evidence, verification
  and cost.
- Markdown is for reading; JSON is for machines. Neither is an import source.
- A full `GET /api/v1/export` remains the only importable bundle.

### Backup

- SQLite backup includes the new tables automatically.
- The scrubber removes capability grants, MCP approvals and pending approvals;
  it keeps agents, groups, messages, notes, blackboard and memory.
- A restore leaves every agent paused.

## 8. Ordered work packages

**WP1 — Types and export.** `PortableBot`, `PortableAgent`,
`PortableAgentMessage`, `PortableAgentNote`, `PortableBlackboardEntry`, task
records, folder/conversation links, checksum.

**WP2 — Import merge.** Root match, agent remap, parent and cycle validation,
paused restore, ephemeral archive, unowned subtree, preview counts.

**WP3 — Import replace.** Keep local roots, clear task/message/memory tables,
attach or block, rollback.

**WP4 — Archive.** Markdown and JSON group export, download card.

**WP5 — UI and docs.** Preview counts, export card, what-travels copy.

## 9. Crash, cancel and concurrency

- Import is one transaction per bundle; a failure rolls back every section.
- The preview is read-only and computes the same counts as the import.
- A concurrent export is a consistent SQLite snapshot.
- A cancelled import leaves the previous state.
- A root upsert is conditional on the bot id; two imports cannot create two
  roots for one bot.

## 10. Migration and compatibility

- No SQL migration. The database schema is unchanged.
- Formats 1–7 import unchanged; an older build refuses format 8 with the
  existing error.
- New fields are serde-defaulted; old bundles and clients stay compatible.
- Existing limits stay; the new sections get their own.

## 11. Tests and verification commands

- Store: round trip for a root, a lead, a subagent, a group, items, messages,
  notes, blackboard and memory; paused restore; cycle and slot validation;
  unowned subtree; replace keeps local roots; checksum failure; formats 1–7.
- Server: preview counts, import modes, archive route.
- Web: preview, export card, archive rendering.
- E2E: export a tree at three levels, import into a scratch data dir, see every
  agent paused, the notes and blackboard readable, and a slot overflow archived
  rather than activated.
- Gates: the full workspace commands.

## 12. Docs

- `architecture/search-and-export.md` gains format 8, the agent sections and the
  paused-restore rule.
- `architecture/agents.md` gains export/restore.
- `architecture/tasks.md` gains the archive route.

## 13. Acceptance

> **Descope (owner decision, 2026-11-20).** Three items here are descoped rather
> than left open, under the re-scope condition in section 14: the
> conversation/folder group link in criterion 1, the ownerless subtree in
> criterion 3, and non-root agent continuity (section 7, "What travels").
> Schema 44 stores no group id on a conversation or folder, no ownerless agent
> state, and no continuity on a non-root agent, so those cannot round-trip from
> the local schema. The accepted behaviour is that an imported tree is either
> faithful or refused; it is never silently reshaped. ADR-0028 stands as
> accepted ("no SQL migration"), so no schema 45 is added to carry them.

1. A bundle with a root, a lead, a subagent, a group, items, messages, notes,
   blackboard entries and memory re-imports with the same hierarchy and states.
2. Every imported agent is paused; an ephemeral agent is archived.
3. Replace mode keeps every local root bot and marks an ownerless subtree
   unowned.
4. Kind, cycle freedom and slot budgets are re-validated; an overflowing tree
   imports paused with the overflow archived, never silently activated.
5. Formats 1–7 still import; format 8 fails cleanly on an older build.
6. The archive renders the group, items, messages, notes, blackboard, results
   and cost.
7. No grant, usage row, wake, approval, embedding or workspace file appears in
   the bundle.
8. All gates pass; the round-trip evidence is captured.

## 14. Stop conditions

- Stop if agent identity cannot travel without grants or usage; the bundle must
  not carry security state.
- Stop if replace mode would delete a local root bot.
- Stop if an imported agent can run before the owner resumes it.
- Re-scope if parent and cycle validation cannot reject an invalid tree without
  flattening it; refuse the import.

## 15. Closure evidence and handoff notes

Closure evidence: a record under `plans/closure/autonomy/` with the round-trip
matrix, the paused-restore proof, the parent/cycle and unowned-subtree evidence, the
archive captures and the known risks.

This is the portability gate. Every later milestone that adds an object must
extend the bundle or mark it local-only.
