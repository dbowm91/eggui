# Foundation Roadmap

Status: M001 closed; corrective plan 002 closed with known limits (2026-12-20); M003 bug-hunt corrective closed (2026-12-24); M004 harness hot-path performance closed (2026-12-24); further foundation capability milestones require separate planning.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

## Purpose / owner

Own process startup, CLI configuration, startup/shutdown and HTTP/static frontend transport boundaries. Backend domain types, provider transport and store logic are not owned here.

## Invariants and non-goals

Loopback-only default and fail-closed non-loopback binds; no secrets in browser bundle; offline app shell loads; request limits and lifecycle cancellation are bounded. No model provider implementations, conversations, tools, RAG, enterprise auth, unqualified H2/H3 or production WebSocket assumptions.

## Current state and dependency graph

Initial repository has no application code or tests. M001 has no hard dependencies. Provider M001 and Persistence M001 need its bootable workspace and API contract (interface dependency while being prototyped). Chat M001 hard-depends on its runtime closure.

## Milestones

- **M001 — Rust/Svelte skeleton and HTTP transport qualification** (infrastructure; closed). Eggserve H1 + Tower/Axum + SSE, cancellation, request body/security, static SPA fallback, and loopback config are qualified. See `plans/closure/foundation/001-status.md`.
- **002 — Runtime reliability and observability** (corrective; closed with known limits, 2026-12-20). Bounded shutdown with tracked loops, default structured logging, a store-probing health route returning documented 503 unavailable on failure, batched SSE delivery with honest 404/503 error mapping, panic-safe mutex/worker slots and bounded coding progress. No schema change; the health failure status is the only wire addition. All plan-specific Rust/web evidence passes; the repo-wide Chromium suite was red at closure on pre-existing tests outside this diff (including two `foundation.spec.ts` expectations), recorded in the closure. The merged tree's full Chromium run is green (320 tests: 319 passed, 1 skipped, 0 failed), and both `foundation.spec.ts` expectations pass. See [plan](../implementation/foundation/002-runtime-reliability-and-observability.md) and [closure](../closure/foundation/002-status.md).

- **M003 — Bug-hunt corrective: client races, Eggsearch response cap, and stale browser gates** (corrective; closed, 2026-12-24). Fixes RUST-01, WB-01–WB-06, E2E-01–E2E-06 and DOC-01: streamed bounded Eggsearch RPC reads, a synchronous submit latch with owner snapshots and draft-cleanup resilience, a reachable SSE retry limit, conversation-scoped evidence and history-search tokens, six stale browser expectations and README's `web/dist` build order. No schema/API change. See [the M003 plan](../implementation/foundation/003-bug-hunt-corrective.md), [closure](../closure/foundation/003-status.md) and [bugs.md](../../bugs.md).
- **M004 — Harness hot-path performance: single context serialization, typed SSE frames, and lazy chat chunk** (optimization; closed, 2026-12-24). Implements HP-01 (provider context serialized once per round and shared by accounting and budget), HP-06 (borrowed typed tolerant SSE frame parsing with explicit fallback), and HP-09 (lazy `ChatWorkspace` route chunk). The production build emits a separate 84.19 kB (26.44 kB gzip) ChatWorkspace chunk; entry plus chat chunk is below the pre-work baseline, with the caveat that same-day UI work contributes to the total delta. A dedicated `m004-lazy-chat` fault-injection spec verifies failed-chunk error/retry (abort and HTTP 503) and non-eager chat loading on Chromium, Firefox and WebKit; WebKit's failed-module cache is handled by refreshing failed same-origin route assets before retry reload. HP-02/03/04/05/07/08 remain gated research. No schema/API/dependency change. See [the M004 plan](../implementation/foundation/004-harness-performance.md) and [closure](../closure/foundation/004-status.md).

## Cross-cutting / exit

Document module map and CLI config; server tests must cover Host/Origin, loopback binding, body limits, termination and static asset path traversal. Gate completion on a real browser loading bundled UI and a real streamed local fixture end-to-end.

## Risks and deferred work

The local `/api/v1` client contract is a Client API milestone under ADR-0029, not a Foundation M002. Foundation keeps the transport; it does not own the wire DTOs. WebSocket handling needs independent qualification; do not build it for M001. If Eggserve integration fails, record exact failures and adopt evidence-backed Axum alternative. M003 leaves no schema/API follow-up; M004 defers HP-02/03/04/05/07/08 until their runtime, query-plan or browser measurements justify separate plans, and the bundle delta caveat is recorded in its closure. Release packaging belongs to local-ops.
