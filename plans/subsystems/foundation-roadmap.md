# Foundation Roadmap

Status: M001 closed; next foundation milestones require separate planning.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

## Purpose / owner

Own process startup, CLI configuration, startup/shutdown and HTTP/static frontend transport boundaries. Backend domain types, provider transport and store logic are not owned here.

## Invariants and non-goals

Loopback-only default and fail-closed non-loopback binds; no secrets in browser bundle; offline app shell loads; request limits and lifecycle cancellation are bounded. No model provider implementations, conversations, tools, RAG, enterprise auth, unqualified H2/H3 or production WebSocket assumptions.

## Current state and dependency graph

Initial repository has no application code or tests. M001 has no hard dependencies. Provider M001 and Persistence M001 need its bootable workspace and API contract (interface dependency while being prototyped). Chat M001 hard-depends on its runtime closure.

## Milestones

- **M001 — Rust/Svelte skeleton and HTTP transport qualification** (infrastructure; closed). Eggserve H1 + Tower/Axum + SSE, cancellation, request body/security, static SPA fallback, and loopback config are qualified. See `plans/closure/foundation/001-status.md`.

## Cross-cutting / exit

Document module map and CLI config; server tests must cover Host/Origin, loopback binding, body limits, termination and static asset path traversal. Gate completion on a real browser loading bundled UI and a real streamed local fixture end-to-end.

## Risks and deferred work

The local `/api/v1` client contract is a Client API milestone under ADR-0029, not a Foundation M002. Foundation keeps the transport; it does not own the wire DTOs. WebSocket handling needs independent qualification; do not build it for M001. If Eggserve integration fails, record exact failures and adopt evidence-backed Axum alternative. Release packaging belongs to local-ops.
