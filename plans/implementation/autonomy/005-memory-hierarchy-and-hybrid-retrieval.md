# A005 — Memory for persistent agents

Status: **implemented; the lexical half is closed and the dense channel is deferred behind the M004 gate** (2026-11-20). Schema 43 delivered.
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md)
accepted 2026-11-19.
Primary class: quality.
Owner surface: Memory (store, retrieval, extraction), Autonomy (agent scopes).
Refs: [autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[A002](002-agents-groups-and-work-items.md),
[A004](004-lead-verification-and-owner-queue.md),
[spec](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md),
[roadmap](../../002-long-term-roadmap.md),
[memory architecture](../../../architecture/memory.md),
[Memory M010](../memory/010-bot-memory-evaluation-at-scale.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md).

## 1. Repository baseline

- Schema 42 after A004: agents have `folder_id` for persistent agents;
  ephemeral agents have none; groups are tasks, not memory scopes.
- `MEMORY_RETRIEVAL_VERSION = 4`; memory is lexical FTS5 with BM25 and a weighted
  score. There is no embedding model or vector index.
- `conversation_summaries` is one 4 KiB digest per branch; bot compaction is
  deterministic and drift-guarded.
- The root's memory block is 8 KiB (`MEMORY_BLOCK_BYTES`); a lead's context is
  new and has no memory block yet.

## 2. Objective

Give every persistent agent its own durable memory — root, lead and persistent
subagent — and give an ephemeral agent none. A lead's memory outlives its group,
so a repurposed lead starts the next task with what it learned. Moving an agent
to another parent carries its memory, which is what makes a specialist
transplantable. Add an episodic layer, a summary tree and an optional dense
channel behind the existing gate.

## 3. Readiness and dependencies

- **Hard:** A002 and A004 closed.
- **Interface:** `agents.folder_id`, `memories`, `memory_entities`, `memory_fts`,
  retrieval scoring, `conversation_summaries`, the compaction job, the agent
  context builder.
- **Soft:** A003 (episodes from child results) and A006 (quarantined writes).
- **Operational:** an embedding provider if hybrid is enabled; otherwise the
  lexical half ships alone.

## 4. Inspected current-state evidence

- Large-corpus paraphrase recall is 0.864 against a 0.80 gate; the margin is
  0.064 and falls with scale.
- The live store has 20 memory items, 19 active, 0 project summaries and no
  installed summary for the bot conversation.
- Compaction writes a deterministic digest, never a model abstraction; it cannot
  summarise an episode at a higher level.
- There is no record of "what happened on this date" other than messages, run
  events and the eight-line wake outcomes.

## 5. Invariants

- Memory scope is the **agent folder**, not the group. A lead's memory survives
  repurpose; an archived or superseded agent keeps it read-only.
- Moving an agent keeps its memory. The destination parent can read it for
  oversight; the subject still cannot edit a superior's memory.
- Memory is host-side and is never mounted in the shared VM. An agent reaches it
  only through the harness API, scoped to itself.
- Agent notes (A004) are delegation aids, not memory; they are not stored in
  `memories` and never enter retrieval.
- An ephemeral agent has no folder, no memory block and no extraction job.
- A persistent subagent reads and writes only its own folder; it never reads its
  parent's or a sibling's.
- The root may read a descendant's memory for oversight through the owner API;
  it does not silently inject another agent's memory into its own prompt.
- Promotion from a lead to the root is an explicit proposal, not an automatic
  copy.
- The M004 gate stays authoritative; a retrieval change ships behind a setting
  and becomes the default only after the gate passes.
- Scope isolation, owner-evidence ranking, the bounded block and fail-open
  behaviour are unchanged.
- No model call is added to the retrieval hot path.

## 6. Non-goals

- A shared team memory or cross-agent retrieval.
- External vector or graph databases.
- Model-written memory (A006 owns the write path).
- Memory for ephemeral agents.
- Notes or blackboard entries as memory; they are A004 objects.
- Memory in deep research.
- Changing the M004 gate thresholds to fit a result.

## 7. Storage and protocol changes

### Migration 0043

```sql
CREATE TABLE memory_episodes (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  scope TEXT NOT NULL CHECK(scope IN ('global','project')),
  folder_id TEXT REFERENCES folders(id) ON DELETE CASCADE,
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 200),
  summary TEXT NOT NULL CHECK(length(summary) BETWEEN 1 AND 4096),
  source TEXT NOT NULL CHECK(source IN ('task','wake','chat','import')),
  started_at_ms INTEGER NOT NULL,
  ended_at_ms INTEGER NOT NULL,
  through_message_id TEXT,
  created_at_ms INTEGER NOT NULL,
  CHECK((scope = 'global' AND folder_id IS NULL)
     OR (scope = 'project' AND folder_id IS NOT NULL))
);
CREATE INDEX memory_episodes_agent ON memory_episodes(agent_id, ended_at_ms DESC);

CREATE TABLE memory_summary_nodes (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  scope TEXT NOT NULL CHECK(scope IN ('global','project')),
  folder_id TEXT REFERENCES folders(id) ON DELETE CASCADE,
  parent_id TEXT REFERENCES memory_summary_nodes(id) ON DELETE CASCADE,
  level INTEGER NOT NULL CHECK(level BETWEEN 0 AND 3),
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 200),
  summary TEXT NOT NULL CHECK(length(summary) BETWEEN 1 AND 4096),
  through_message_id TEXT,
  version INTEGER NOT NULL CHECK(version > 0),
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX memory_summary_agent ON memory_summary_nodes(agent_id, level, updated_at_ms DESC);

CREATE TABLE memory_embeddings (
  kind TEXT NOT NULL CHECK(kind IN ('memory','episode','summary')),
  ref_id TEXT NOT NULL,
  model TEXT NOT NULL CHECK(length(model) BETWEEN 1 AND 120),
  dim INTEGER NOT NULL CHECK(dim BETWEEN 8 AND 8192),
  vector BLOB NOT NULL CHECK(length(vector) = dim * 4),
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY (kind, ref_id, model)
);
```

New typed settings: `memory_hybrid_enabled = 0`,
`memory_embedding_model = ''`, `memory_second_pass_enabled = 1`.

### Shared workspace and isolation

- All agents under a root share the root's workspace VM. Files are shared; memory
  is not. The memory database, folders and FTS index live on the host and are
  never mounted into the VM.
- An agent reads and writes only its own memory through the harness API. The
  root can read a descendant's memory read-only for oversight; a subagent cannot
  read a sibling's or a superior's memory.
- Moving an agent updates its parent link but not its folder; the memory travels
  with the agent and the new parent's oversight scope extends to it.

### Agent memory policy

- A persistent agent's folder is created with the agent (A002). Its
  `memory_mode` is `project_only`; it inherits global memory only if the owner
  sets it to `inherit_global`.
- The root's memory is its existing bot folder.
- A lead's folder is its own; a group never gets a folder.
- An ephemeral agent has no folder, no extraction job and no memory block.
- A repurposed lead keeps the folder; a superseded or archived agent keeps it
  read-only and stops extraction.

### Episodes and summary tree

- Episodes are deterministic: a task item settling, a wake settling, or a chat
  run crossing a size threshold writes a bounded summary from events and the
  result, labelled with its source. No new provider call.
- Compaction writes a level-1 node for the span it compacted, in the same
  transaction as the installed summary; the project summary becomes a level-2
  node. Every node keeps the 4 KiB cap and the drift guard.
- The installed summary stays authoritative for the agent's context; nodes are
  additional retrieval material.

### Hybrid retrieval

- Candidates: FTS top 64 plus, when enabled, dense top 64 from
  `memory_embeddings`.
- Merge by `(kind, ref_id)`, score
  `0.55 * lexical_normalized + 0.45 * cosine`, then the existing weighted
  components. The weights are a candidate; the eval matrix selects the final
  pair.
- `MEMORY_RETRIEVAL_VERSION` becomes 5 only after the gate passes; until then it
  stays 4 and hybrid is off.
- The embedding adapter lives in `crates/eggui-integrations/src/embeddings.rs`
  and is configured by an optional `[embeddings]` block in `providers.toml`.
  Absent or failing, hybrid falls back to lexical with a recorded reason.
- Vectors are computed by a bounded background job; a missing vector ranks on
  lexical only.

### Root oversight

- `GET /api/v1/agents/{id}/memory` returns a descendant's items, episodes and
  nodes read-only to the root and the owner.
- The root's own prompt never includes a descendant's memory; it can quote an
  item only through an explicit proposal or an owner action.

## 8. Ordered work packages

**WP1 — Migration and episode writer.** Schema 43, the episode writer on task,
wake and chat settle, store tests.

**WP2 — Summary tree.** Compaction writes a node, project aggregation, drift
guard reuse, tests for versioning and caps.

**WP3 — Embedding adapter and job.** Optional config, capability probe, bounded
job, fallback, no-vector path.

**WP4 — Hybrid retrieval.** Candidate merge, scoring matrix, version gate,
second pass and entity expansion.

**WP5 — Agent scopes and oversight.** Folder policy per agent kind, read-only
oversight route, repurpose/supersede memory behaviour, eval extension.

## 9. Crash, cancel and concurrency

- An episode is written in the same transaction as the state transition it
  describes; a crash leaves both or neither.
- A summary node and the installed summary commit together.
- The embedding job is idempotent per `(kind, ref_id, model)`; a crash resumes.
- Retrieval never waits on the embedding job; a missing vector degrades to
  lexical.
- Deleting an agent cascades its episodes, nodes and vectors; archiving keeps
  them read-only; moving keeps them and only changes the oversight path.

## 10. Migration and compatibility

- Migration 0043 is additive.
- Retrieval version 4 is the default; a version-5 run records its version in the
  snapshot.
- Export format 9 adds episodes and nodes; embeddings are rebuilt on import.
- The realistic loader remains opt-in and reads owner-supplied data only.

## 11. Tests and verification commands

- Store: migration, agent scope, cascade, episode idempotency, node versioning,
  move keeps memory, VM isolation.
- Retrieval: lexical baseline, hybrid on/off, no-vector fallback, second pass,
  scope leaks, p95.
- Eval: Standard and Large unchanged; new episode and long-horizon slices;
  realistic loader if a dataset is supplied.
- Web: memory panel shows agent scopes, episodes and nodes.
- Gates: `cargo test -p eggui-server --locked memory_eval`, the workspace
  commands and the web checks.

## 12. Docs

- `architecture/memory.md` gains agent scopes, episodes, the summary tree, the
  embedding adapter and the version-5 gate.
- `architecture/agents.md` gains the memory-per-kind rule.
- The eval section records the ablation and the gate decision.

## 13. Acceptance

1. A lead and a persistent subagent each have their own memory; an ephemeral
   subagent has none.
2. A task and a wake produce one bounded episode per persistent agent.
3. A repurposed lead keeps its memory; a superseded lead keeps it read-only; a
   moved specialist keeps it and the destination parent can read it for
   oversight.
4. The root can read a descendant's memory through the API but never injects it
   silently.
5. With no embedding provider, retrieval behaves exactly as version 4.
6. With a provider, the hybrid matrix is measured and the gate decision is
   recorded; the default changes only if the gate passes.
7. Memory is never present in the shared VM, and an agent cannot read a
   superior's or sibling's memory through the API.
8. All gates pass; the eval output is captured.

## 14. Stop conditions

- Stop if a group folder is reintroduced as a memory scope; memory is
  agent-scoped.
- Stop if an ephemeral agent can write memory.
- Stop if memory is mounted in the shared VM or an agent can read a superior's
  memory without an explicit oversight grant.
- Stop if a move loses memory or changes the folder.
- Stop if the root's prompt can include a descendant's memory without an
  explicit action.
- Stop if the embedding adapter requires a new external service the owner has
  not configured; the lexical half must ship alone.

## 15. Closure evidence and handoff notes

Closure evidence: a record under `plans/closure/autonomy/` with the eval matrix,
the agent-scope proof, the repurpose/supersede evidence, the gate decision and
the known risks.

Keep the deterministic episode writer: it is cheap, auditable and cannot
hallucinate. The dense channel is optional and gated; do not let it become a
prerequisite for the hierarchy.
