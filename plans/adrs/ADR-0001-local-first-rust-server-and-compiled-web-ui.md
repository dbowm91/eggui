# ADR-0001 — Single-user Rust application with compiled web UI

Status: accepted as initial planning architecture (2026-11-03). This is a reversible implementation choice, **not** a claim that the owner explicitly approved every dependency or framework version. Record any material change with a superseding ADR.

Superseded in part by [ADR-0029](ADR-0029-local-frontend-client-contract.md) (2026-11-21): the local `/api/v1` JSON and SSE surface is the stable client contract for frontends on this machine. The sentence below that an externally compatible API is not promised no longer applies to that local surface. Remote and non-loopback exposure remain unpromised and closed.

Related: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, subsystem roadmaps.

## Context / decision drivers

The user wants an individual self-hosted AI chat application with excellent user experience, not an Open WebUI clone or all-Rust frontend. Runtime should remain small, local, independently usable, and leverage existing Eggstack infrastructure where useful. Empty repository permits selecting stable boundaries without compatibility migration.

## Considered choices

1. Rust + Leptos web UI: single-language ideal, but adds WASM/UI ecosystem and component friction.
2. Rust + Svelte/TypeScript compiled SPA: mature rich chat ecosystem, no Node process at runtime, separate build toolchain.
3. Rust + server-side HTML only: small but less suited to interactive chat.
4. Mandatory Eggpool/Eggsearch and custom Eggserve application framework: reuse, but couples startup and creates avoidable protocol risks.
5. Axum-first with optional Eggserve: predictable application API, but may bypass hardened Eggserve deployment advantages.

## Decision

Use a Rust/Tokio application with a Svelte 5/TypeScript/Vite built frontend, statically served by Rust. Use SQLite WAL for local authoritative storage and scoped file storage for attachments. Start with typed OpenAI Chat Completions and SSE as an interoperability baseline. Eggpool is an optional OpenAI-compatible connection; Eggsearch is optional later; external inference is required for generation. Use Eggfetch for outbound transport if its public API passes streaming/error qualification.

Prefer Eggserve's H1 runtime and Tower/Axum adapter, but **gate it behind Foundation M001 transport proof**. If streaming, request-body lifetime, cancellation or routing cannot be demonstrated without invasive work, use a standard Axum server behind the same app API and record an evidence-backed follow-up ADR. No custom HTTP transport rewrite and no speculative sibling-repo edits.

Default bind is loopback only; no built-in remote login in v1. Non-loopback binding fails closed until a separate security ADR and implementation exists. All provider keys remain server-owned. Frontend build tools are not runtime dependencies.

## Consequences

Positive: chat UX can use modern browser tooling; app is self-contained at runtime; Eggstack composition remains optional; transport ownership is testable. Negative: mixed-language repository and frontend asset build process; SQLite is single-instance; Eggserve/Tower interop needs validation; no remote exposure or multi-user in the initial product.

## Compatibility and migrations

Fresh repository, no historical data. Any later storage or API change requires versioned migrations and tests. An externally compatible API is optional, not promised. Accepted planning decision may be superseded if proof-of-concept shows a lower-risk alternative.
