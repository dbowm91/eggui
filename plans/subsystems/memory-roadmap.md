# Memory and Privacy Roadmap

Status: M001–M003 closed at implementation commit `293ec07`. All acceptance gates pass. [ADR-0011](../adrs/ADR-0011-incognito-means-memory-off.md) supersedes the ephemeral-incognito half: Incognito is the per-conversation memory-off state on a saved chat, and the separate ephemeral workspace is removed. Optional semantic retrieval (M004) is not authorized.
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, ADR-0008, ADR-0011.

## Purpose / owner

Own durable owner and project memory: memory item lifecycle, scope policy, extraction, consolidation, retrieval, prompt injection, transparency, management UI, export semantics and incognito boundaries. Storage mechanics are implemented in `eggui-store` under the Persistence subsystem's migration and durability invariants. Prompt assembly and background work are owned by `eggui-server`; memory controls and source displays are owned by `web/`.

This subsystem does not own conversation branching, provider transport, search indexing of ordinary messages, attachments or general prompt engineering.

## Non-regression properties

- A global chat cannot see project memory; a project cannot see another project's memory.
- Project chats write project memory only. Global chats write global memory only.
- Incognito (memory-off) chats never read, write, summarize or enqueue memory.
- Incognito chats keep an ordinary durable, searchable and exportable transcript; there is no zero-trace chat mode.
- Chat continues when memory retrieval or extraction fails.
- Memory is bounded, provenance-backed, user-editable and deletable.
- Memory never silently rewrites instructions or becomes an instruction channel.
- Existing chat, search, export/import, attachments and deep research behavior remain unchanged outside the new controls.

## State / dependencies

- **M001 — Scoped memory foundation and explicit memories** (capability; closed). Hard: ADR-0008 accepted, Persistence M002 and Chat M005 closed. Closure: `plans/closure/memory/001-status.md`.
- **M002 — Automatic extraction, summaries and project memory policy** (capability; closed). Hard: M001 closed. Interface: the M001 memory item, run-snapshot and source contracts. Closure: `plans/closure/memory/002-status.md`.
- **M003 — Incognito (memory-off) chats** (capability/privacy; closed). Hard: M001 closed. Interface: M002 extraction-job skip contract. Closure: `plans/closure/memory/003-status.md`; the ephemeral-incognito half was superseded by ADR-0011.
- **M004 — Optional hybrid semantic retrieval and quality tuning** (not authorized). Requires a new ADR/plan after M002 evaluation demonstrates a lexical recall gap and the owner accepts embedding egress or local model cost.

## Milestones

- **M001 — Scoped memory foundation and explicit memories.** Migration 0009; global/project memory items; FTS retrieval; profile/pinned injection; manual add/edit/delete/clear; memory settings; run snapshots and memory sources; export format version 3. No automatic extraction, summaries, project mode UI, memory search tool or incognito.
- **M002 — Automatic extraction, summaries and project memory policy.** Background extraction worker and debounce; ADD-only temporal supersession; conversation/project summaries; sensitive-category policy; project `project_only | inherit_global | off`; project memory settings; model-facing read-only memory search; evaluation corpus. No embeddings, incognito or automatic instruction rewriting.
- **M003 — Incognito (memory-off) chats.** Per-conversation incognito switch for saved chats; no memory reads, writes, sources, memory search or extraction/summary scheduling for future runs; every other capability keeps its normal policy. The ephemeral text-only workspace from the original M003 was removed by ADR-0011; no zero-trace mode remains.
- **M004 — Optional semantic retrieval.** Gated. Add optional embeddings, hybrid fusion and reranking only if M002 evaluation shows a material lexical recall gap and a separate decision approves the provider/local-model path.

## User-visible exit / risks

An owner can teach EggUI durable facts, inspect and correct them, use project-specific memory without leakage, and switch a saved conversation to incognito (memory off) for sensitive chats. Browser QA must cover global and project chats, mode changes, deletion, source visibility, keyboard/accessibility, empty/error states and incognito toggling.

Primary risks are false or stale memories, prompt-injection persistence, project leakage, extraction cost/latency, unbounded growth, branch duplicate extraction, and memory reads or writes leaking into an incognito chat. The plans treat retrieval and scope isolation as first-class gates rather than quality polish.
