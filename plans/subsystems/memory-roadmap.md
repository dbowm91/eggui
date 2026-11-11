# Memory and Privacy Roadmap

Status: M001–M003 closed at implementation commit `293ec07`. All acceptance gates pass. [ADR-0011](../adrs/ADR-0011-incognito-means-memory-off.md) supersedes the ephemeral-incognito half: Incognito is the per-conversation memory-off state on a saved chat, and the separate ephemeral workspace is removed. A retrieval-quality and lifecycle follow-up line (M005–M008) is delivered in the working tree, uncommitted: all four are closed with recorded evidence, including the M005 corrective pass that Memory M007's temporal slice forced. Optional semantic retrieval (M004) is not authorized: M007's paraphrase slice measured `paraphrase_recall@5 = 0.955` and `paraphrase_miss_rate = 0.045`, so the lexical gap the gate requires was not demonstrated.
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
- **M004 — Optional hybrid semantic retrieval and quality tuning** (not authorized). M007's paraphrase slice at `MEMORY_RETRIEVAL_VERSION = 4` measured `paraphrase_recall@5 = 0.955` and `paraphrase_miss_rate = 0.045`, both better than the gate (`< 0.80` or `>= 0.15`). Reopening requires new evidence of a material lexical recall gap, a new ADR authorizing an embedding or local-model path, and the owner accepting egress or local model cost.
- **M005 — Retrieval ranking and prompt-budget allocation** (closed). Hard: M001–M003 closed. No migration. Closure: `plans/closure/memory/005-status.md`. A post-M007 corrective pass set the `superseded` weight to `0.0` and moved the retrieval version to `4`; the temporal slice measured `0.000` before it.
- **M006 — Evidence-grounded writes and provenance integrity** (closed). Hard: M005 closed. Migration 0016. Closure: `plans/closure/memory/006-status.md`.
- **M007 — Evaluation corpus and lexical-gap evidence** (closed). Hard: M005 closed; interface dependency on M006. No migration. Closure: `plans/closure/memory/007-status.md`. Measured `159` scenarios, `606` stored items, paraphrase gate not met.
- **M008 — Consolidation and summary drift control** (closed). Hard: M006 and M007 closed. Migration 0017. Closure: `plans/closure/memory/008-status.md`. Automated pruning and owner-facing restore remain future work.

## Milestones

- **M001 — Scoped memory foundation and explicit memories.** Migration 0009; global/project memory items; FTS retrieval; profile/pinned injection; manual add/edit/delete/clear; memory settings; run snapshots and memory sources; export format version 3. No automatic extraction, summaries, project mode UI, memory search tool or incognito.
- **M002 — Automatic extraction, summaries and project memory policy.** Background extraction worker and debounce; ADD-only temporal supersession; conversation/project summaries; sensitive-category policy; project `project_only | inherit_global | off`; project memory settings; model-facing read-only memory search; evaluation corpus. No embeddings, incognito or automatic instruction rewriting.
- **M003 — Incognito (memory-off) chats.** Per-conversation incognito switch for saved chats; no memory reads, writes, sources, memory search or extraction/summary scheduling for future runs; every other capability keeps its normal policy. The ephemeral text-only workspace from the original M003 was removed by ADR-0011; no zero-trace mode remains.
- **M004 — Optional semantic retrieval.** Gated. Add optional embeddings, hybrid fusion and reranking only if M007's paraphrase slice shows a material lexical recall gap and a separate decision approves the provider/local-model path.
- **M005 — Retrieval ranking and prompt-budget allocation.** Fold FTS relevance, confidence, usage and last-access recency into a weighted deterministic score; bound profile and pinned items as explicit budget segments; reserve item budget before summaries; replace the first-item-that-fits packing loop; add a short technical-token allowlist and a bidirectional-safe temporal cue set. No schema change.
- **M006 — Evidence-grounded writes and provenance integrity.** Require a verbatim quote per extracted candidate, store it as the source excerpt, attribute evidence to an owner or assistant turn, reject assistant-only candidates from web/tool-derived windows, add near-duplicate supersession at write time, and widen the contradiction window to the memories nearest the conversation. Migration 0016 also moves the FTS tokenizer to Porter.
- **M007 — Evaluation corpus and lexical-gap evidence.** Replace the keyword-aligned corpus with at least 120 scenarios, a 200-item distractor population, a machine-checked paraphrase slice, per-ability reporting shaped like LongMemEval, and a numeric restatement of the M004 gate.
- **M008 — Consolidation and summary drift control.** Retrospective duplicate consolidation by token-set similarity, bounded and idempotent, retiring by supersession only; previous-summary history with a drift guard that rejects replacements which drop known names or numbers. Automated pruning and reversible restore remain future work.

## User-visible exit / risks

An owner can teach EggUI durable facts, inspect and correct them, use project-specific memory without leakage, and switch a saved conversation to incognito (memory off) for sensitive chats. Browser QA must cover global and project chats, mode changes, deletion, source visibility, keyboard/accessibility, empty/error states and incognito toggling.

Primary risks are false or stale memories, prompt-injection persistence, project leakage, extraction cost/latency, unbounded growth, branch duplicate extraction, and memory reads or writes leaking into an incognito chat. The plans treat retrieval and scope isolation as first-class gates rather than quality polish.

The M005–M008 line adds three risks the earlier milestones did not measure: a ranking that computes relevance and then discards it, provenance that displays a plausible string instead of the sentence a memory came from, and summaries that silently drift across rewrites. Each plan states the measured evidence that would show the risk was not real. M007 closed the first risk with a discriminating corpus — the relevance-free diagnostic drops paraphrase recall from `0.955` to `0.273` — and exposed a fourth that only a corpus could find: renormalising the score while keeping the historical `-80` superseded penalty made history unreachable, which the corrective pass records and fixes. Remaining measured limits are a ~16 ms p95 for a query matching all 5,000 stored rows, outlier-sensitive relevance normalisation, and always-on pinned/profile items that make strict abstention unsatisfiable by construction. Automated pruning is deliberately not planned: reversible retirement needs an owner-facing restore action and its own audit rule.
