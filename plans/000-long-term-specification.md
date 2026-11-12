# EggUI Long-Term Specification

Status: canonical planning baseline

Companions: `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, `plans/003-planning-process.md`. The terms MUST/SHOULD/MAY are normative.

## Product definition

EggUI is a fast, comfortable, self-hostable **single-person** AI chat application with a Rust backend and a compiled web frontend. The primary metric of success is daily chat usability, not Open WebUI feature parity. It MUST support external local/remote model servers, persist conversations locally, and work without an Eggstack installation. Eggpool, Eggsearch, Eggserve and Eggfetch are preferred reusable components, not unconditional product dependencies.

## Non-regressing invariants

1. **Chat first.** Every milestone delivers a coherent consumer-facing slice; no backend-only framework presented as user-facing completion.
2. **Local owner and data.** Single owner, no accounts or signup in v1; conversation, runs, preferences, and attachments persist in a predictable local data directory. No telemetry/analytics egress by default.
3. **Secure local default.** Bind only to a configurable loopback address; Host/Origin verification, safe mutation admission, default-deny CORS, bounded request bodies and filename confinement. Reject non-loopback binds until a separately reviewed authenticated exposure mode exists; neither LAN nor reverse proxy is implicitly safe. Loopback-only is not a security boundary against other local users; document this.
4. **Independent operation.** App starts and opens existing offline chat history without Eggpool/Eggsearch connectivity. Missing providers appear as explicit degraded states rather than blocking startup.
5. **Provider separation.** EggUI owns chat history, model choices and generation state; upstreams own inference. Eggpool is a preferred OpenAI-compatible gateway, never the conversation store or authorization surrogate. A direct OpenAI-compatible backend is available.
6. **Finite resource budgets.** Bound model request sizes, ingress, uploads, event buffers, concurrency, fetches, timers, and persisted partial-output cadence. Cancellation/connection loss never synthesizes a completed answer.
7. **Durable state semantics.** Every generation has a stable run ID, explicit terminal outcome and idempotent persistence. Editing/regenerating creates versioned branches, never silently deletes prior answers.
8. **Secret separation.** Provider keys remain backend-side (private config/OS secret reference), never in browser storage, exported chats, logs, source control, or diagnostics.
9. **Trust boundaries.** Model output, tool calls, files, search results and URLs are untrusted. Rendered Markdown/HTML is sanitized; local files and URLs never become unrestricted capabilities.
10. **Deployable footprint.** Rust server serves compiled static UI; Node and Python are build/test-time only. SQLite is canonical for standalone storage; vector DBs, hosted services and Python runtimes are not required.
11. **Explicit compat.** Persisted schemas and event formats are versioned. Upstream-specific reasoning, tool, or multimodal semantics are capability-negotiated, not silently discarded or falsely displayed.
12. **Controlled scope.** Do not modify sibling Eggstack repos merely to accommodate an EggUI implementation preference; document evidence and open a separate upstream task if a hard incompatibility is demonstrated.
13. **Owner-controlled memory.** Long-term memory is local, inspectable, correctable and deletable. Global and project scopes are isolated; project memory cannot leak into global chats or other projects. Incognito is the per-conversation memory-off state: it never reads or creates memory and remains an ordinary durable transcript. Memory is reference data, never an instruction channel, and memory writes must not be sourced from untrusted web/tool content without explicit owner intent.

## Initial end-user capabilities

- Local startup and a visually coherent desktop/mobile chat.
- Connect/configure an OpenAI-compatible local endpoint or Eggpool, enumerate/select models, select settings safely.
- Token streaming, stop/retry, partial response/error display, reload/reconnect behavior, selectable message content, Markdown/code/math, model and reasoning metadata when available.
- Durable conversations and history; search, titles, pins/folders, import/export, drafts; edit/regenerate/branch with retained history.
- Basic image/file attachments with verified modality support and constrained local file management.
- Optional Eggsearch-backed web search with source citations.
- Optional owner-controlled long-term memory, scoped globally or per project, with owner-visible sources, inspectable/editable/deleteable items, bounded automatic capture and a per-conversation incognito switch that neither reads nor creates memory.
- Owner-scheduled durable tasks: a model-created or owner-created task with a bounded recurrence and IANA timezone, a fully editable Scheduled page, background runs that use bounded prior-run findings, and local notifications with per-event deduplication. Tasks run only while the EggUI server is running; they are not a general agent harness.
- A local asset library: files committed to chats and generated research documents are saved automatically, can be searched, filtered, favorited, downloaded, reused in another chat, soft-deleted and restored, and survive deletion of their source conversation. Asset bytes remain in the existing local attachment store; there is no cloud connector.

## Ownership boundaries

- `crates/eggui-core/`: conversation domain, typed generation/events, capability negotiation, provider/search traits; no server-specific request types.
- `crates/eggui-store/`: SQLite and file-store schema/migrations, transactional state, consistency and backup mechanics.
- `crates/eggui-server/`: HTTP lifecycle, request validation, auth/exposure policy and SSE endpoints; Eggserve/Axum interop lives here.
- `crates/eggui-integrations/`: direct OpenAI-compatible/Eggpool/Eggsearch/Eggfetch adapters.
- `web/`: Svelte/TypeScript single-page UI, accessible components, static assets; never holds provider secrets.
- `tests/` or per-crate tests: protocol fixtures, fault/restart coverage; `architecture/`: current module/data-flow design updated with code.

Names are suggested ownership boundaries, not a command to split into more crates than the first vertical slice needs.

## Non-goals

No multi-tenant SaaS, mandatory account system, OAuth/SSO, team collaboration, distributed deployment, mandatory vector RAG, built-in inference engine, arbitrary shell execution, broad agent harness, public tool marketplace, cloud sync, cross-instance memory sync, team memory or exact Open WebUI parity. No event-triggered tasks or webhooks, email/SMS/mobile push for task notifications, shared task links, cloud-drive Library connectors, Library sharing/public links, or image generation is authorized by the scheduled-task and library lines; each requires separate planning and, where credentials or remote delivery are involved, a new ADR. A local, explicitly enabled in-chat widget and MCP Apps plugin host is scoped by ADR-0010; it is not a marketplace and does not authorize remote/stdio plugins or general code execution. [ADR-0017](adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md) and [ADR-0018](adrs/ADR-0018-own-vm-runtime-helper.md) authorize one bounded exception: the `build_software` delegation tool running CodeGG inside a per-workspace Linux VM owned by EggUI's `eggui-vm` helper. That is not arbitrary shell execution in chat, a broad agent harness, a general tool marketplace, host execution or a remote runner; it is limited to the coding workspace contract and its ADRs. Advanced tools, document RAG, voice, and model comparisons are future separate tracks. Optional memory may use lexical search first; semantic embeddings, graph memory and a vector store are separate decisions and never mandatory. No copying Open WebUI branded assets or current licensed implementation.

## Completion standard

A local user can install, configure a model, converse with streaming feedback, recover reliably from provider failure, organize/search/export history, inspect and control any long-term memory, and update the binary without losing data or secrets. Every claimed capability needs human-relevant browser acceptance and deterministic protocol/storage verification; a successful build is not completion.
