# EggUI Planning System

EggUI is a self-hosted, single-user, local-first AI chat application: **excellent chat usability is the product**. The Rust backend and a pragmatic TypeScript/Svelte frontend serve that outcome. Open WebUI is a feature reference, not a code or parity target.

This directory adopts EggPool's two-horizon planning convention, adapted for a fresh repository and bounded milestones. Read `plans/003-planning-process.md` before implementation; `plans/registry.md` is the current handoff index.

## Canonical planning authority

1. [Long-term specification](000-long-term-specification.md): product scope, invariants, ownership, non-goals.
2. [Terminology and domain model](001-terminology-and-domain-model.md): conversation/message/run/branch terms and statuses.
3. [Long-term roadmap](002-long-term-roadmap.md): dependency-ordered capabilities.
4. [Planning process](003-planning-process.md): registration, milestone sizing, verification, closure.

Authority: canonical spec and terminology > accepted ADRs > subsystem roadmaps > milestone handoffs > baseline evidence. A plan is not proof of shipped functionality.

## Directory layout

- `adrs/ADR-NNNN-*.md`: consequential architectural decisions, with alternatives and migration implications.
- `subsystems/*-roadmap.md`: stable responsibility boundaries and ordered milestones.
- `implementation/<subsystem>/NNN-*.md`: scoped agent handoffs; local numbering per subsystem.
- `closure/<subsystem>/NNN-status.md`: acceptance evidence, not merely a commit reference; create after implementation.
- `archive/`: superseded/completed interim plans retained when no longer active.
- `registry.md`: links, statuses, typed dependencies, blockers. Update atomically with plan/closure changes.

## Initial handoff order

1. Foundation M001: executable Rust/Svelte shell and validated Eggserve/Axum interop.
2. Provider M001 + Persistence M001: streaming model backend; durable conversation/run state. Interfaces may be prototyped in parallel, integrated after Foundation.
3. Chat M001: usable browser chat with streamed responses, graceful errors, sidebar, responsive composer.
4. Chat M002, Persistence M002, Attachments M001: branch/edit/regenerate, organization, multimodal attachments; independently releasable once prior contracts hold.
5. Integration M001 and Local Ops M001: Eggsearch web search/citations, single-host packaging/backup.
6. Later proposals: a generic MCP tool executor beyond the loopback MCP Apps host, side-by-side model comparison, document RAG, voice; deliberately excluded from the initial implementation contract.
7. Provider M002: conditionally closed. One OpenCode Go chat-completions shape is fixture-proven. The live smoke is still outstanding and is not a new milestone.
8. Chat M003: closed. The app opens on a chat workspace and keeps explicit Eggsearch inside it.
9. Chat M004 and Provider M003: closed. Conversation instructions and tool-call decoding with no execution.
10. Integration M002 is closed: ADR-0002 allows only model-invoked `web_search` and `web_fetch`. Integration M003 is closed: default loopback Eggsearch discovery, live readiness, clean 0.4.4 response normalization, and real-shape tool-loop coverage. Integration M004 is closed: model web search is on by default with a persisted global Settings opt-out and per-chat toggle (ADR-0004). Integration M005 is closed: at that time the standard budget was 4 searches/6 fetches/8 rounds, `@deepresearch` ran a server-orchestrated multi-source pass through `research_search` and `batch_fetch`, and `+`/`@` exposed a tools registry with attachments as a listed tool (ADR-0005). ADR-0009 later replaced the regular-search budget and amends ADR-0002 for regular search; arbitrary MCP/search backends remain new planning.
11. Chat M005: closed. The modern responsive workspace, routed navigation, accessible controls, themes, and settings pass the browser and accessibility gates.
12. Integration M006: closed with known limits. Deep research uses one bounded planner, 4–6 perspective searches with four concurrent independent MCP sessions, 16 initial reads plus up to four gap-fill reads, 24–32 evidence cards, and card-only provider context (ADR-0006). Known limits: live planner validity 18/20, full-preparation p95 23.8s, median 13 unique cited sources. M008 exhaustive mode is authorized by ADR-0013 and planned.
13. Integration M007: closed with known limits at `c3fd708`. Deep research becomes an academic report mode with six perspectives, a larger bounded discovery/read budget, a post-draft verification pass, server-built academic references, and a locally rendered PDF download card instead of an inline report (ADR-0007). Ordinary web search citations stay unchanged.
14. Memory M001–M003: closed under ADR-0008 at `293ec07`. Scoped global/project memory, manual and asynchronous capture, lexical retrieval, bounded prompt injection, memory sources, project modes, derived summaries, read-only memory search and the per-conversation incognito (memory-off) switch. ADR-0011 removed the separate ephemeral incognito workspace on 2026-11-08; there is no zero-trace chat mode. Optional embeddings/graph memory remain future planning. A retrieval-quality and lifecycle line is delivered: Memory M005–M008 are closed with recorded evidence, and M004 remains unauthorized because M007 measured `paraphrase_recall@5 = 0.955`; see `plans/subsystems/memory-roadmap.md`.
15. Integration M009–M011: closed under ADR-0009. M009 replaced the fixed regular-search budget with Standard/Thorough deadline-and-token budgets, quality filtering, package/code/reference resolvers, one-to-five-URL fetches, visible gaps, and robust finalization. M010 added a `research` provider tool and one bounded search worker per aspect with cited evidence bundles and a new `research_bundles` table. M011 added parallel aspects, the 10-minute Thorough tier, coverage-based escalation, and Settings-controlled concurrency (default three per run, ten global). Deep research remains the explicit, structurally heavier mode. Live verification passed after restart and is recorded in the closure records.
16. In-chat UI M001–M004: closed with known limits under ADR-0010. M001 added the `chart` fence, six hand-written SVG chart types, the `model_ui` flag, prompt fragment, data table, and FTS/provider summaries. M002 added the A2UI v1.0 subset, `eggui.native/1` catalog, local widget state, and confirmed actions. M003 added the bounded attachment profile, `data.query` worker, `message_widget_snapshots`, and export format 4. M004 added `plugins.toml`, a hardened loopback MCP client, a second sandbox listener, `widget_ready`/`widget`, consent, and export format 5. Live chart, query-chart, and plugin-tool/widget smokes passed on 2026-11-08; Firefox/Safari and the CPU-loop watchdog remain outstanding; see `plans/closure/ui/001-status.md` through `004-status.md`.
17. Attachments M002–M004: authorized by ADR-0014. M002 is closed at schema 18 ([closure](closure/attachments/002-status.md)); M003 is closed at schema 21 ([closure](closure/attachments/003-status.md)) and M004 is closed ([closure](closure/attachments/004-status.md)), completing the line. M002 fixes the upload contract — sniffed kinds, 25 MiB per file and 64 MiB per request, schema 18, Unicode names, real 413/415/422 mapping, parallel/paste/window-drop uploads, attach-before-chat, provider-metadata plus owner-override image capability with no curated model list, and quota/GC. M003 adds schema 21 and bounded local extraction for text, Markdown, CSV/TSV, JSON, PDF text layers, DOCX and XLSX, with page-anchored FTS5 BM25 grounding, CJK normalization and page citations; it follows Scheduled Tasks M001 and Library M001 in the global migration order. M004 adds read-only `list_attachments`, `search_attachments` and `read_attachment` tools in ordinary chat only. OCR, embeddings, cloud parsing, provider-native files and deep-research attachments remain out of scope.
18. Scheduled Tasks M001: authorized by [ADR-0015](adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md), closed at schema 19 ([closure](closure/scheduled-tasks/001-status.md)). Durable owner-editable tasks with `once`/`hourly`/`daily`/`weekdays`/`weekly`/`monthly` schedules in an IANA timezone, DST gap/fold policy, a server-side scheduler with transactional claim, a one-hour minimum, ten active tasks, two concurrent runs, a ten-minute watchdog, five-failure pause and coalesced catch-up; task conversations with bounded scheduled-run context built from the task instructions and the last successful findings; a `schedule_task` model tool; a task-only `notify_owner` tool with per-task dedupe; durable local notifications, an in-app bell and optional browser notifications while the page is open; a fully editable Scheduled page and in-chat task banner. Scheduled runs may use web search and memory but not attachments, file tools, plugins, charts/widgets or deep research. Tasks run only while the server runs; no email, mobile push, event triggers or shared tasks.
19. Library M001: authorized by [ADR-0016](adrs/ADR-0016-local-asset-library.md), closed at schema 20 ([closure](closure/library/001-status.md)). One `library_assets` row per existing attachment; automatic capture of files committed to messages and generated research PDFs; browse/search/filter/favorite/trash with image thumbnails and download; "Add from library" and "Use in chat" without re-upload; storage accounting; soft delete/restore/purge; and reference-safe deletion so a saved asset survives chat deletion, an asset deletion never breaks a message, and the attachment GC never removes saved bytes. Library metadata is local-only in M001; portable export/import, multi-file download, PDF preview, folders, cloud-drive connectors, sharing and image generation are future or out of scope.
20. Integration M008: authorized by [ADR-0013](adrs/ADR-0013-exhaustive-deep-research.md), implemented but **closing — scorecard shortfall**: the live 10-task scorecard measured citation precision 81.0% and uncited factual paragraphs 10.5%, both below the plan's targets, so it is not closed; see [the record](closure/integration/008-status.md).
21. Integration M013: closed. Corrective pass for the two audit defects M008 exposed — hex citation IDs were read as numeric evidence (4,436 false mismatches) and subsection headings dropped their factual ancestor — plus a 120-second repair budget inside the verification reserve; see [the record](closure/integration/013-status.md). The M008 gates were not lowered.
22. Integration M012: closed under ADR-0007. The report card now exports the same verified report as PDF or citation-numbered Markdown from one server-side preparation pass, with both attachments registered, referenced, and import/delete-protected; see [the record](closure/integration/012-status.md).

## Operating principles

- Loopback-only and no authentication by default; any non-loopback bind requires a separate explicit security design and must fail closed until supported.
- No Python/Node process required at runtime. A frontend build-time toolchain is acceptable.
- No embedded model inference; use local or remote OpenAI-compatible endpoints directly or through optional Eggpool.
- Eggserve and Eggfetch are preferred where their public contracts work; do not force integration by duplicating HTTP state machines.
- Eggsearch is optional and must not make ordinary chat or offline use fail.
- SQLite is the local data authority; avoid mandatory PostgreSQL, Redis, or vector stores.
- Long-term memory is local, scoped and owner-controlled. Global/project isolation, provenance, deletion and incognito memory-off behavior are invariants, not polish. No external memory service or mandatory embeddings.
- No claims that a milestone is closed without direct tests and user-visible evidence.
- No unrelated changes to sibling Eggstack repositories without concrete incompatibility evidence and independent planning.
