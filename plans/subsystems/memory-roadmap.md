# Memory and Privacy Roadmap

Status: M001–M003 conditionally closed (all acceptance gates pass; implementation commit pending owner action). Optional semantic retrieval (M004) is not authorized.
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, ADR-0008.

## Purpose / owner

Own durable owner and project memory: memory item lifecycle, scope policy, extraction, consolidation, retrieval, prompt injection, transparency, management UI, export semantics and incognito boundaries. Storage mechanics are implemented in `eggui-store` under the Persistence subsystem's migration and durability invariants. Prompt assembly and background work are owned by `eggui-server`; memory controls and source displays are owned by `web/`.

This subsystem does not own conversation branching, provider transport, search indexing of ordinary messages, attachments or general prompt engineering.

## Non-regression properties

- A global chat cannot see project memory; a project cannot see another project's memory.
- Project chats write project memory only. Global chats write global memory only.
- Memory-off and incognito chats never read, write, summarize or enqueue memory.
- Incognito leaves no local conversation, message, run, event, draft, attachment, FTS, memory, summary, export or backup trace.
- Chat continues when memory retrieval or extraction fails.
- Memory is bounded, provenance-backed, user-editable and deletable.
- Memory never silently rewrites instructions or becomes an instruction channel.
- Existing chat, search, export/import, attachments and deep research behavior remain unchanged outside the new controls.

## State / dependencies

- **M001 — Scoped memory foundation and explicit memories** (capability; conditionally closed). Hard: ADR-0008 accepted, Persistence M002 and Chat M005 closed. Closure: `plans/closure/memory/001-status.md`.
- **M002 — Automatic extraction, summaries and project memory policy** (capability; conditionally closed). Hard: M001 closed. Interface: the M001 memory item, run-snapshot and source contracts. Closure: `plans/closure/memory/002-status.md`.
- **M003 — Memory-off chats and true incognito** (capability/privacy; conditionally closed). Hard: M001 closed. Interface: M002 extraction-job skip contract. Closure: `plans/closure/memory/003-status.md`.
- **M004 — Optional hybrid semantic retrieval and quality tuning** (not authorized). Requires a new ADR/plan after M002 evaluation demonstrates a lexical recall gap and the owner accepts embedding egress or local model cost.

## Milestones

- **M001 — Scoped memory foundation and explicit memories.** Migration 0009; global/project memory items; FTS retrieval; profile/pinned injection; manual add/edit/delete/clear and "Remember this"; memory settings; run snapshots and memory sources; export format version 3. No automatic extraction, summaries, project mode UI, memory search tool or incognito.
- **M002 — Automatic extraction, summaries and project memory policy.** Background extraction worker and debounce; ADD-only temporal supersession; conversation/project summaries; sensitive-category policy; project `project_only | inherit_global | off`; project memory settings; model-facing read-only memory search; evaluation corpus. No embeddings, incognito or automatic instruction rewriting.
- **M003 — Memory-off chats and true incognito.** Per-conversation memory-off for saved chats; ephemeral text-only incognito sessions that bypass SQLite and browser storage; no memory reads/writes; no tools/attachments/deep research in the first incognito release; zero-trace verification.
- **M004 — Optional semantic retrieval.** Gated. Add optional embeddings, hybrid fusion and reranking only if M002 evaluation shows a material lexical recall gap and a separate decision approves the provider/local-model path.

## User-visible exit / risks

An owner can teach EggUI durable facts, inspect and correct them, use project-specific memory without leakage, and choose memory-off or incognito for sensitive conversations. Browser QA must cover global and project chats, mode changes, deletion, source visibility, keyboard/accessibility, empty/error states and incognito discard.

Primary risks are false or stale memories, prompt-injection persistence, project leakage, extraction cost/latency, unbounded growth, branch duplicate extraction, and accidental local persistence in incognito. The plans treat retrieval and scope isolation as first-class gates rather than quality polish.
