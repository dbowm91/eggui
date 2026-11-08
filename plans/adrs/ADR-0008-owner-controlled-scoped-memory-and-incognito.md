# ADR-0008 — Owner-controlled scoped memory and incognito

Status: accepted (2026-11-08). Authorizes the Memory M001–M003 planning line. Does not authorize external memory services, mandatory vector stores, automatic prompt rewriting, cross-instance sync, or memory in incognito chats.

Amended 2026-11-08: [ADR-0011](ADR-0011-incognito-means-memory-off.md) supersedes the ephemeral-incognito part of this decision. Incognito is now the per-conversation memory-off state on a saved chat, and the separate ephemeral workspace is removed. The memory decision and every other part of this ADR remain in force.

Related: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, `plans/subsystems/memory-roadmap.md`, `plans/implementation/memory/001-scoped-memory-foundation.md`, `plans/implementation/memory/002-automatic-memory-and-project-policy.md`, `plans/implementation/memory/003-memory-off-and-incognito.md`.

## Context

EggUI is a single-owner, local-first chat application. Its current store has no long-term memory: `content_json` holds immutable conversation messages, `message_fts` provides lexical search, projects are represented by `folders`, and every run is journaled before provider dispatch. The schema is version 8 at `crates/eggui-store/src/lib.rs:20`.

The requested product behavior is materially different from conversation search:

- Remember durable information about the owner across chats.
- Remember project-specific context without leaking it into other projects or global chats.
- Let the owner inspect, correct, delete and pause memory.
- Provide an incognito mode that neither reads nor creates memory. (ADR-0011 later narrowed this to a per-conversation memory-off state on a saved chat; no no-local-trace mode shipped.)
- Keep chat working when memory is unavailable or slow.
- Remain local, portable and free of mandatory external memory infrastructure.

Research on production and open-source systems shows four useful patterns: editable topic memories (Claude), background synthesis and source visibility (ChatGPT), extracted facts with hybrid retrieval and ADD-only updates (Mem0), and temporal fact invalidation (Zep/Graphiti). It also shows two risks: retrieval is the most common failure point, and persistent write channels are a memory-poisoning surface. A large graph or agent-managed memory is not justified for this product. A local layered design is.

## Alternatives

1. Adopt Mem0, Letta, Zep or another external memory service. Rejected: adds a Python/service/vector/graph dependency, duplicates the local data authority, complicates export and backup, and conflicts with the single-binary local-first boundary.
2. Require sqlite-vec or another native vector extension in the first release. Rejected: not every provider exposes embeddings, packaging becomes harder, and concise lexical memories with generated retrieval keys are sufficient for the first slice. Optional embeddings may be evaluated later.
3. Let the chat model autonomously rewrite a core memory block. Rejected: difficult to audit, prone to drift, and unnecessary for ordinary chat. Explicit user actions and background extraction provide the learning loop.
4. Store only conversation summaries. Rejected: summaries lose detail, are hard to correct item by item, and cannot provide reliable provenance or temporal updates.
5. Auto-remember everything from user, assistant, tool and web content. Rejected: creates false memories and a persistent prompt-injection path.
6. Implement incognito as a hidden SQLite conversation that is deleted on close. Rejected: content still reaches the WAL, FTS, drafts, backups and possibly exports before deletion. That is not incognito.
7. Use a local layered memory store with explicit and inferred items, background extraction, temporal supersession, scoped retrieval and a separate ephemeral incognito path. Chosen. (ADR-0011 supersedes the ephemeral path; Incognito is now per-conversation memory-off.)

## Decision

### Ownership and scope

- Memory is owner-controlled and stored in the local SQLite database. The canonical scopes are **global** and **project**.
- A global chat reads only global memory. A project chat reads project memory and, only under the project's `inherit_global` mode, also global memory. Project memory is never visible to global chats or other projects.
- New projects default to `project_only`. The other project modes are `inherit_global` and `off`.
- Chats in a project always write project memory. Global chats always write global memory. A project chat never writes a global memory.
- Moving a conversation to another project does not retroactively re-scope existing memories. Future writes use the new project. Any explicit move-memories action is a separate capability.
- Deleting a project must cascade-delete its project memories. Deleting a chat does not automatically delete derived memories by default; the deletion flow must expose an explicit "also delete memories learned from this chat" option. Clearing memory is a separate, explicit action.

### Memory layers

- **Profile memory**: a small, high-value set of pinned/profile items that are normally injected into every eligible chat.
- **Topic memory**: one structured item per durable fact, preference, relationship, goal, decision or constraint. Topic memory is the primary editable and retrievable unit.
- **Episodic summaries**: bounded conversation and project summaries used for continuity. They are derived data, not the sole memory record.
- **Archive**: existing immutable messages and FTS search remain available for exact historical evidence. A model-facing memory search may retrieve topic memories, summaries and past message snippets on demand.

Conversation instructions and project instructions remain explicit user-authored controls. Memory must not automatically rewrite them.

### Write policy

- Explicit owner actions write immediately and at high confidence. The example is the manual memory editor in Settings → Memory; the per-message "Remember this" action was removed on 2026-11-08.
- Inferred memory is written by a background extraction job after a completed run. It must not delay or fail the assistant response.
- Extraction uses completed, selected-branch text. It must not extract from reasoning traces, work activity, web evidence, tool output, attached file bodies, or unknown imported data unless the owner explicitly asks to remember that material.
- Credentials and secrets are never eligible for automatic memory. Health, financial, relationship and belief topics are excluded from automatic capture by default and require an explicit opt-in.
- Inferred facts are **ADD-only with temporal supersession**. A contradictory new fact creates a new item and marks the prior item invalid; it does not erase the prior item. User corrections are authoritative.
- Every item carries provenance: source kind, source conversation/message/run when available, a captured source excerpt or label, confidence, importance, sensitivity and validity dates.
- Automatic capture is on by default for ordinary non-sensitive facts after Memory M002, with a global pause and per-project disable available. Incognito and memory-off chats never queue extraction.

### Retrieval policy

- Retrieval is local and server-side. The browser never receives provider secrets or unrestricted memory access.
- The first implementation uses SQLite FTS5 over memory content, labels, retrieval keys and entities, with BM25 plus deterministic boosts for profile/pinned status, importance, recency, validity and entity overlap. Embeddings are optional and not part of M001 or M002.
- A compact, clearly delimited reference block is injected into the provider prompt. It must state that memories may be stale and are reference data, not system instructions. It must be byte-bounded and may not crowd out conversation history or evidence.
- ADR-0002's provider-facing tool allowlist is extended by exactly one local, read-only `memory_search` tool for normal chat in M002. It performs no network request and cannot write memory. Incognito and deep research do not receive it in this line; any wider tool use requires separate planning.
- Retrieval failure is fail-open: the chat continues without memory, and the run records that memory was unavailable. Retrieval must not fabricate an item or block generation.
- Each run stores a memory policy snapshot and the item IDs/rendered context used. The assistant message carries a display-only memory-sources part so the owner can see what informed the response. Memory parts are never sent back to the provider as memory content.
- If retrieval returns no sufficient evidence, the assistant must be allowed to say it does not know. Abstention is preferable to invented personalization.

### Privacy modes

> **Superseded in part (2026-11-08).** [ADR-0011](ADR-0011-incognito-means-memory-off.md) merges these two modes: Incognito is the per-conversation memory-off state on a saved chat, and the separate ephemeral session is removed. The text below is the original decision and is retained for history.

- **Memory-off saved chat**: the conversation remains a normal durable, searchable and exportable chat, but it reads no memory and creates no memory, summaries or extraction jobs.
- **Incognito chat**: a separate ephemeral session. It reads no memory, writes no memory, and persists no conversation, message, run, event, draft, attachment, FTS row, summary or extraction job locally. It does not appear in history, search, exports or backups. Closing or refreshing the session discards it. A process crash discards it.
- Incognito still sends the prompt to the configured model provider. The UI must disclose that provider egress is not removed by local incognito. The first incognito slice is text chat only; model tools, attachments and deep research require separate review because their evidence/artifact paths persist by default.
- "Memory-off" and "incognito" are distinct controls and must not be conflated in copy or storage.

### Storage, portability and security

- Add a versioned migration for memory items, entities, FTS, scope metadata, project policy, conversation memory flags and run memory snapshots. The schema version and migration ladder must be bumped; existing migrations are never edited.
- Global memory has a null project reference. Project memory has a non-null folder foreign key with cascade delete. A check constraint must prevent invalid mixed scope.
- Memory is included in portable export with source references and remapped on merge import. Replace import must explicitly clear global and project memory. Incognito chats are ordinary saved chats and are exported like any other (ADR-0011).
- Memory is untrusted reference data. Source isolation, write authorization, provenance, validated content bounds and user-visible deletion are required. Prompt hardening alone is not a sufficient defense.
- No external memory service, network telemetry, model training path, cross-instance sync or mandatory vector database is introduced.

### Compatibility

- The event envelope remains version 1. Memory use is represented by an ignored message content part and run metadata, not by a new provider event.
- Existing conversations remain readable after migration. Conversation memory defaults to enabled; existing folders default to `project_only`.
- The only provider-facing tool change is the local read-only `memory_search` authorized above. Web/deep-research tools and budgets are unchanged.
- Deep research remains on its existing separate path in M001/M002. Applying memory to deep-research planner/verifier prompts is a later explicit change, not an implicit consequence.
- Optional embeddings or a semantic reranker require a separate decision/plan after the lexical implementation has evaluation evidence.

## Consequences

Positive: the owner gets durable person and project context without a new runtime dependency; project memory is isolated by construction; inferred memory is auditable and reversible; incognito has a real no-local-trace boundary (superseded by ADR-0011); and export/backup remain coherent.

Negative: memory adds schema, model cost and a new background worker; automatic extraction can still produce wrong or stale facts; project-only defaults may make some cross-project personalization unavailable unless `inherit_global` is chosen; strict incognito requires bypassing the current durable run path; and the first incognito slice is narrower than normal chat.

Amended 2026-11-08: [ADR-0011](ADR-0011-incognito-means-memory-off.md) removes the ephemeral incognito workspace, so the no-local-trace boundary and the narrower first slice no longer apply. The memory consequences above are unchanged.

## Verification

The implementation plans must prove: v8→v9 migration and rollback, scope isolation, global/project read and write rules, manual and automatic CRUD, temporal supersession, prompt-budget behavior, run snapshots and memory sources, export/import round trips, project-mode changes without data loss, zero incognito persistence across every local surface, provider-request checks, cancellation/crash behavior, and browser-visible controls. No memory claim is complete until those invariants and the relevant browser gates pass.
