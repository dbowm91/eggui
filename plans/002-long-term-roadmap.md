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

Chat M005 modernized the everyday chat workspace without changing the frontend/backend contract: readable type and contrast, a responsive shell and drawer, routed deep links, a componentized chat surface, accessible conversation and model controls, clearer feedback, and a settings/onboarding pass. Chat M004, Provider M003, and Integration M002 are closed. The Provider M002 live Go smoke is still outstanding and does not block Chat M005. No next chat implementation plan is currently selected; future work requires new planning.

## Phase 3.5 — In-chat charts, widgets and local plugins — planned

[ADR-0004](adrs/ADR-0004-in-chat-charts-widgets-and-plugins.md) authorizes a three-tier in-chat surface: a versioned chart spec rendered natively, an A2UI v1.0 subset for native widgets, and a loopback-only MCP Apps host for explicitly enabled plugins. In-chat UI M001 is ready; M002–M004 are blocked on M001. The application-shell CSP is unchanged except `frame-src` for the sandbox proxy. This phase does not authorize arbitrary model HTML, a marketplace, remote/stdio plugins, OAuth, or general code execution.

## Phase 4 — Future, not pre-authorized

Separate planning is still required for remote or stdio MCP plugins, a general code-execution provider, compare-multiple-model UI, advanced token/context policies, local semantic RAG, voice/TTS, subagents, or a native desktop shell. ADR-0002 still authorizes only the two-function Eggsearch loop; do not widen it while implementing the in-chat UI phase. ADR-0004 authorizes only the loopback plugin surface described above.

## Cross-phase qualification

Every milestone should cover positive, negative, error, cancellation and restart cases pertinent to it; update architecture/API docs and frontend behavior tests; keep runtime offline-compatible; record verification as executed rather than planned. Do not claim footprint targets without real measurements.
