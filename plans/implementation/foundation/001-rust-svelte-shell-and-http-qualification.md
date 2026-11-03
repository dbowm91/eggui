# Foundation Milestone 001 — Rust/Svelte shell and HTTP qualification

Status: closed

Repository baseline: `fc5e5a9627e8ee591f0709adc93d44ec7c62b302` (planning-only bootstrap; **no EggUI runtime code** at implementation start). The handoff's `9fffbe2a3e5b815922e7ce3356abb98d2ef80c7b` did not match the repository's local HEAD.

Source roadmap: `plans/subsystems/foundation-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

Primary class: infrastructure

## 1. Objective

Deliver one runnable Rust service that serves a compiled Svelte 5/TypeScript app on loopback, plus a tested JSON API and streaming HTTP transport. Qualify the published Eggserve H1 + Tower/Axum public adapter; do not claim Eggserve compatibility on API documentation alone.

## 2. Why this milestone is ready / dependencies

No hard dependencies. The repository is a planning-only bootstrap; this milestone creates the first production files.

## 3. Current implementation evidence

The fresh repo contains only plans. Eggserve advertises embeddable eggserve-server/eggserve-core service and Tower adapters, but Eggserve does not own application routing and ordinary Tower extensions do not carry native tunnel acceptance. Existing Eggfetch/Eggpool integration is deliberately outside this milestone.

## 4. Invariants that must not regress

Loopback-only by default AND rejection of non-loopback binds; default-deny CORS; Host and Origin admission on browser API; no unauthenticated LAN mode; bounded body/headers; no provider secrets in frontend asset; startup succeeds offline; no server-side rendering service or Node runtime at deploy; no native HTTP reimplementation.

## 5. Scope

IN: Cargo workspace, Svelte/Vite build, static SPA routing, TypeScript API client skeleton, CLI serve/health/config path, single frontend dev workflow, H1 JSON/SSE fixture, graceful shutdown, diagnostics and architecture diagram. OUT: inference, messages, user accounts, database schema, WebSockets, H2/H3 and network-exposed service.

## 6. Required production changes

Create minimal crates (e.g. eggui-core and eggui-server), web/ with Svelte and Vite, typed API error envelope, /api/v1/healthz, root SPA and deep-link fallback, explicit /api/* 404 instead of HTML fallback. Server validates bind, Host and Origin, prohibits wildcard Access-Control-Allow-Origin. Use the current published Eggserve server with Tower bridge only after verifying request body, response streaming, close cancellation and static-serving against real end-to-end tests. Freeze resolved crate versions in Cargo.lock; if the bridge cannot meet invariants, document exact fixture failures and select ordinary Axum transport via a superseding ADR. Keep an integration adapter boundary so application routes do not depend on the HTTP kernel.

## 7. Ordered work packages

### Work package A — workspace and app shell

Required changes: Create Rust workspace, project lint/test commands, Svelte/Vite, error/health DTO, shared versioned API types (generated bindings or validated fixtures), development proxy. Render deliberate loading/offline/error screens rather than placeholder fake chats.

Acceptance evidence: cargo build and frontend check/build pass; static app loads from the Rust process with JavaScript disabled error handled intentionally.

### Work package B — HTTP substrate qualification

Required changes: Mount a real Axum/Tower router on Eggserve H1 as documented, or invoke ADR fallback on proof of incompatibility; prove JSON body limits, a test-only SSE endpoint streaming fragmented chunks, cancellation on client disconnect, bounded response buffers, graceful shutdown, 404 routing and SPA history fallback.

Acceptance evidence: Fixture sends real SSE incrementally to a browser test client; stream does not buffer until EOF; abort cancels producer and shuts down cleanly.

### Work package C — local exposure guard

Required changes: Implement strict bind validation, Host/Origin checks for state-changing routes, JSON content-type checks, no CORS for unrelated origins, file-path confinement and secure config/data dir selection; document same-host untrusted-local-user caveat.

Acceptance evidence: Negative tests reject 0.0.0.0, non-loopback addresses, DNS rebinding Host headers, forged Origin, cross-site unsafe requests, traversal and oversized requests.

## 8. Failure, cancellation, restart and contention semantics

A disappearing browser stream must terminate only its fixture producer; process-level stop drains/aborts all tasks with bounded deadline. No user content is yet durable. A transport after-headers failure closes the stream without emitting a synthetic success event. Avoid sleeps as synchronization in tests; use observable channels.

## 9. Compatibility and migration

Fresh repo; no migrations. Routes under /api/v1/ are a versioned development contract; no commitments to Open WebUI API parity. Do not create production-only fixture endpoints. Config defaults to localhost and an OS-specific local data dir.

## 10. Required tests

Rust unit tests for config/bind/Host/Origin; integration tests for H1 response limits, SSE split frames, cancellation and shutdown, static asset MIME/HEAD, SPA deep-link/404, path confinement. Frontend build/typecheck, Playwright or equivalent browser smoke at desktop/mobile width. API contract snapshot test.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run. Run the focused suites as the workspace introduces them, then the broad gate; document environment exceptions.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
# then documented browser smoke and server integration fixture
```

## 12. Documentation updates

README quickstart, architecture/runtime-and-http.md, supported feature matrix and config sample, frontend development instructions, host security notes, update registry and closure evidence.

## 13. Acceptance criteria

`eggui serve` (or documented equivalent) opens a bundled app at 127.0.0.1; deep routes reload; JSON health endpoint and realistic streaming endpoint work from browser; same binary refuses public binds; no Node runtime; no fake completion/content is presented as real chat.

## 14. Stop conditions

If Eggserve streaming/cancellation cannot be qualified from public interfaces, stop the integration rather than patching internals; record mismatch and implement a reviewed Axum fallback. Do not accidentally introduce remote auth or user registration.

## 15. Closure evidence required

Commit ID and exact dependency versions; transport decision and failing/passing fixtures; browser snapshots at two widths; security negative cases; tests with commands and results; bounded shutdown evidence; remaining known transport limitations.

## 16. Handoff notes

Server transport is only a substrate. Keep implementation limited enough for Provider and Persistence to build on the stable API; never claim runnable chat at Foundation closure.

Closed in the current worktree. See `plans/closure/foundation/001-status.md`; provider and persistence are promoted after freezing `architecture/generation-event-v1.md`.
