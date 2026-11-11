# EggUI Dependency-Ordered Long-Term Roadmap

Status: active planning baseline

Authority: `plans/000-long-term-specification.md`; terminology: `plans/001-terminology-and-domain-model.md`; governance: `plans/003-planning-process.md`.

## Ordering principle

Prioritize real-world chat utility and interaction quality. Preserve a working local application at each release boundary. User-visible chat flows take precedence over tools, general plugin frameworks and enterprise controls.

## Phase 0 — Planning and decisions

Establish documented product boundary, one coherent planning registry, source architecture ADR, and independent milestone handoffs. **Planning is not runtime implementation.** Initial repository is empty apart from these documents.

## Phase 1 — Chat shell and local model connection

Foundation M001 creates a bootable Rust service with compiled Svelte frontend and a verified HTTP/SSE transport. Provider M001 implements a bounded OpenAI-compatible adapter and Eggpool-compatible model discovery/stream decoding. Persistence M001 establishes SQLite chat/run schema and restart recovery. Chat M001 produces a real, accessible, responsive, keyboard-usable chat through the entire path.

Phase exit: ordinary owner can select a model, chat with streaming, stop, restart, browse history, and see actionable errors. Testing covers malformed SSE, truncation, cancellation and reconnection.

## Phase 2 — Excellent everyday chat

Chat M002: edit, regenerate, branching/version navigation, Markdown/code/math, reasoning display and composer usability. Persistence M002: search, title/pin/folder/archive, backup/export/import baseline and draft management. Attachments M001: images and bounded files with a capability-aware provider path.

Phase exit: interactions match expectations from mature chat software, including keyboard/mobile use; no regression in run truthfulness or database durability.

## Phase 3 — Optional Eggstack improvements and shipping

Integration M001: optional Eggsearch web search/fetch, citations and explicit approval for external retrieval; failure must not block core chat. Local Ops M001: packaged UI/binary, private data dirs, reproducible backup/restore, CLI setup and shipping tests.

Phase exit: deployable local package with fault-tested upgrades and no mandatory sibling services.

## Modern workspace polish — closed

Chat M005 modernized the everyday chat workspace without changing the frontend/backend contract: readable type and contrast, a responsive shell and drawer, routed deep links, a componentized chat surface, accessible conversation and model controls, clearer feedback, and a settings/onboarding pass. Chat M004, Provider M003, and Integration M001–M006 are closed; Integration M006 and M007 are closed with known limits under ADR-0006/ADR-0007. The Provider M002 live Go smoke is still outstanding and does not block Chat M005.

## Sidebar and project workspaces — shipped

Chat M006 (closed at `41deeb3`) made the desktop sidebar resizable with a persisted width, three independently collapsible sections in the order Pinned, Projects, Recents, one undated Recents list with an 8/all toggle over the first 100 loaded conversations, and an icon-only pin on each chat row. No schema, API, or export change.

Chat M008 (closed at `ea69ca1`) densified the same surface: Recents is one global one-line list with no project filter, a project expands its last five chats inline, Project home pages a project's whole history with lazy loading and a composer, and a chat is persisted only after its first message. Chat M007 (closed at `41deeb3`; [ADR-0012](adrs/ADR-0012-project-identity-and-project-instructions.md)) made projects first-class: project pin, icon, and color; project rows with new chat, rename, settings, and delete; the existing project memory modes surfaced in settings; and bounded project instructions captured in a per-run snapshot. Schema 15 and export format 6 follow. Deleting a project keeps its chats. Chat-level icons, per-project model/tool defaults, project sharing, and conversation pagination remain out of scope.

## Phase 4 — Owner-controlled memory and incognito (M001–M003 closed)

Memory M001: local global/project memory items, manual/explicit capture, FTS retrieval, bounded profile/topic prompt injection, memory sources, run snapshots, Memory settings and export format 3. Memory M002: asynchronous extraction, ADD-only temporal supersession, conversation/project summaries, project memory modes, sensitive-category policy and a read-only memory-search tool. Memory M003: the per-conversation incognito switch, which turns memory off on a durable chat. The separate ephemeral incognito workspace shipped with M003 and was removed on 2026-11-08 under [ADR-0011](adrs/ADR-0011-incognito-means-memory-off.md).

Phase exit: the owner can teach, inspect, correct and delete global and project memory without cross-scope leakage; automatic capture is bounded and fail-open; project policy selects project-only, inherited-global or off; incognito keeps the chat durable while disabling memory reads and writes; and lexical retrieval quality is measured before any semantic extension is considered.

Follow-up line (Memory M005–M008, closed with recorded evidence): M005 ranked retrieval by relevance and bounded the prompt budget; M006 required verbatim evidence and truthful provenance for every automatic memory; M007 replaced the keyword-aligned corpus with a paraphrase corpus; M008 consolidated retrospective duplicates and guarded summaries against drift. M004 stays unauthorised because M007 measured `paraphrase_recall@5 = 0.955`, better than the gate.

## Adaptive web search (M009–M011 closed)

Regular web search was widened under ADR-0009 without merging it with deep research. M009 replaced the fixed 4/6/8 profile with a deadline/token/request budget: Standard by default, one automatic escalation to Thorough (including a coverage-based trigger after a worker fanout), quality-metadata filtering, package/code/reference resolvers, one-to-five-URL fetches, visible gaps, and robust finalization. M010 added a `research` provider tool and one bounded search worker per aspect, returning a cited evidence bundle that keeps raw pages out of the main context; bundles are stored in a derived local table and rendered as a compact message part. M011 added up to three parallel aspect workers per run and ten globally (Settings), the 10-minute Thorough tier, per-aspect progress and cost, and cancellation/failure evidence. Deep research remains the explicit, structurally deeper and more expensive mode under ADR-0006/ADR-0007/ADR-0013; its longer exhaustive tier is M008, authorized by ADR-0013 and planned with a 20-minute default wall clock, exhaustive evidence selection and a citation audit. Report export formats are planned as M012. Neither is implemented. Regular search does not require a clarification step; best effort with a stated assumption is the rule.

Phase exit: delivered. Ordinary chat search resolves multi-step targets without user-selected modes, filters irrelevant evidence before the main context, and ends with a committed answer plus visible gaps rather than a lost run. Live multi-aspect provider verification passed after restart and is recorded in the closure records.

## In-chat charts, widgets and local plugins (M001–M004 closed)

[ADR-0010](adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md) authorized a three-tier in-chat surface: a versioned chart spec rendered natively, an A2UI v1.0 subset for native widgets, and a loopback-only MCP Apps host for explicitly enabled plugins. All four milestones are closed with known limits. The chart line ships six types as hand-written SVG under the existing CSP, the widget line ships the 17-component `eggui.native/1` catalog with local-only state and confirmed actions, the data line ships a bounded attachment profile, a declarative `data.query` worker, and exported snapshots, and the plugin line ships `plugins.toml`, a hardened loopback MCP client, a second sandbox listener, and the `widget_ready`/`widget` contract. The application-shell CSP is unchanged except `frame-src` for the sandbox proxy.

Limits: live chart, query-chart, native-widget, and plugin-tool/widget smokes passed on 2026-11-08; browser gates are Chromium only; plugin fullscreen is a CSS overlay without a complete focus trap; an A2UI `Chart` computes but does not write a snapshot. This phase does not authorize arbitrary model HTML, a marketplace, remote/stdio plugins, OAuth, credentials, or general code execution. See the [roadmap](subsystems/in-chat-ui-roadmap.md) and the closure records [001](closure/ui/001-status.md), [002](closure/ui/002-status.md), [003](closure/ui/003-status.md), and [004](closure/ui/004-status.md).

## Local document attachments (M002 closed; M003–M004 sequenced)

[ADR-0014](adrs/ADR-0014-local-document-ingestion-and-file-tools.md) replaces the image-only attachment contract with a local document path. Attachments M002 fixes the upload surface: sniffed-kind classification, a 25 MiB per-file and 64 MiB per-request envelope, schema 18, Unicode filenames, correct `413/415/422` errors, parallel and abortable uploads, window drop and paste, attach-before-chat, attachment-only sends, stale-chip recovery, provider-metadata plus owner-override image capability without a curated model list, and storage quota/GC. Attachments M003 adds schema 21, bounded local extraction for text, Markdown, CSV/TSV, JSON, PDF text layers, DOCX and XLSX; page-anchored chunks; FTS5 BM25 retrieval with CJK normalization; a 12,000-character untrusted grounding block; and page citations. Attachments M004 adds read-only `list_attachments`, `search_attachments` and `read_attachment` tools, branch-scoped and budgeted inside the existing regular-chat tool loop.

The line deliberately excludes OCR, scanned-PDF recovery, PPTX extraction, embeddings or a vector store, cloud parsing, provider-native document blocks, deep-research attachments, and any write, network or code-execution capability. The M001 768 KiB cap and its “non-image files never enter prompts” limit are superseded by M002/M003; the M001 closure remains historical evidence and is not rewritten. M002 is closed at schema 18. Scheduled Tasks M001 (schema 19) and Library M001 (schema 20) precede M003 (schema 21) in the global migration order; M003 and M004 are closed at schema 21.

## Owner automation and local assets (planned)

[ADR-0015](adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md) authorizes Scheduled Tasks M001: durable owner-editable task definitions; `once`/`hourly`/`daily`/`weekdays`/`weekly`/`monthly` schedules in an IANA timezone with explicit DST gap/fold rules; a server-side scheduler with transactional claim, a one-hour minimum, ten active tasks, two concurrent runs, a ten-minute watchdog, five-failure auto-pause and a 24-hour coalesced catch-up; task conversations with a bounded provider context built from the task instructions and the last successful findings rather than the full thread; a `schedule_task` model tool; a task-only `notify_owner` tool with a per-task dedupe key; durable local notifications, an in-app bell and optional browser notifications while the page is open; a fully editable Scheduled page; and an in-chat task banner. Scheduled runs may use the regular `web_search`/`web_fetch` tools and memory but not the `research` subagent, attachments, file tools, plugins, charts/widgets or deep research. Tasks do not run while the EggUI server is stopped, and there is no email, mobile push or event-triggered task in this line.

[ADR-0016](adrs/ADR-0016-local-asset-library.md) authorizes Library M001: one `library_assets` row per existing attachment; automatic capture of files committed to messages and generated research PDFs; a Library page with search, kind/origin/favorite/trash filters, lazy image previews, download, source-chat links, storage usage, soft delete/restore/purge and empty-trash; "Add from library" and "Use in chat" without re-upload; and reference-safe deletion so a saved asset survives chat deletion, an asset deletion never breaks a message, and the attachment GC never removes saved bytes. Library metadata is local-only in M001; portable export/import, multi-file download, PDF preview, folders and chart/widget/image artifacts are future milestones. No cloud-drive connector, sharing or image generation is authorized.

## Phase 5 — Future, not pre-authorized

Separate planning is still required for remote or stdio MCP plugins, a general code-execution provider, compare-multiple-model UI, advanced token/context policies, optional semantic/embedding memory, graph memory, voice/TTS, a general multi-agent runtime, a native desktop shell, event-triggered scheduled tasks or webhooks, email/mobile push for task notifications, shared task links, cloud-drive Library connectors, Library sharing or public links, and generated-image capture. ADR-0009 authorizes one bounded regular-search worker per aspect (three per run, ten global) but not a recursive or general agent harness; it amends ADR-0002 for the three regular-search functions. ADR-0008 authorizes only the local read-only memory-search tool and does not authorize embeddings or external memory services. ADR-0010 authorizes only the loopback in-chat chart, widget, and MCP Apps surface delivered above; it does not widen the Eggsearch loop. ADR-0014 authorizes only the three read-only attachment file tools and local document extraction; it does not authorize OCR, embeddings, remote parsing, write access or deep-research attachments. ADR-0015 authorizes only the local scheduled-task scheduler, the `schedule_task`/`notify_owner` tools and local notifications; it does not authorize event triggers, email/push, shared tasks, task attachments/plugins/deep research or arbitrary code execution. ADR-0016 authorizes only the local library over existing attachments; it does not authorize cloud connectors, sharing, folders, OCR, image generation or portable export. Do not widen the Eggsearch, attachment, task or library surfaces beyond those ADRs while implementing an earlier slice.

## Cross-phase qualification

Every milestone should cover positive, negative, error, cancellation and restart cases pertinent to it; update architecture/API docs and frontend behavior tests; keep runtime offline-compatible; record verification as executed rather than planned. Memory milestones additionally require scope-isolation, prompt-injection, deletion/export and zero-trace evidence where applicable. Do not claim footprint targets without real measurements.
