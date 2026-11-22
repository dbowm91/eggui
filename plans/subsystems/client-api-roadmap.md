# Client API Roadmap

Status: active, 2026-11-21. [ADR-0029](../adrs/ADR-0029-local-frontend-client-contract.md) is accepted and authorizes M001 and M002. M001 and M002 are closed with known limits; the accepted schema snapshot and both closure records are linked below. No SQL schema change and no remote exposure.

Refs: [spec](../000-long-term-specification.md) item 3, [terms](../001-terminology-and-domain-model.md), [ADR-0001](../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0029](../adrs/ADR-0029-local-frontend-client-contract.md), [research note](../research/2026-11-21-local-frontend-client-contract.md).

## Purpose / owner

Own the local `/api/v1` contract that every EggUI frontend uses: the wire types, the content-part model, the domain/host classification, the checked-in schema, and the proof that the canonical web UI consumes that schema.

This subsystem does not own route behavior, SQLite, provider transport, or Svelte presentation. Foundation keeps the HTTP runtime. Product subsystems keep their handlers. A new `/api/v1` route is not done until it is classified here and represented in the schema.

Invariants:

- One wire protocol: HTTP JSON plus SSE on the existing paths. No second application protocol and no `/api/v2` in this line.
- Loopback only. Host and Origin admission stay as they are. No tokens, no CORS, no non-loopback bind.
- The web UI remains the reference client. This line does not build a TUI, desktop shell, or phone client.
- Domain operations are required for a full local client. Host capabilities may be ignored. The SPA is not part of the contract.
- Additive changes only. Unknown content parts and unknown event kinds are preserved or ignored, never treated as assistant text and never dropped on write-back.
- `/api/*` returns JSON or a versioned error, never HTML.

## State and milestones

**M001 — Shared contract and schema** (infrastructure; **closed with known limits**). Lifted the wire types into `eggui-core`, typed the existing content-part array without a migration, classified every production route, and checked in the JSON schema plus the client profile. No web UI change. See [the M001 plan](../implementation/client-api/001-shared-contract-and-schema.md) and [closure record](../closure/client-api/001-status.md).

**M002 — Web UI generated client** (infrastructure; **closed with known limits**). Generated TypeScript from the final Rust schema snapshot, switched `api.ts` without changing its relative-URL default or event tolerance, and proved one offline non-browser client can perform local health, matching-Origin mutation, missing-Origin rejection, and SSE replay. See [the M002 plan](../implementation/client-api/002-web-ui-generated-client.md) and [closure record](../closure/client-api/002-status.md).

The line is not a user-visible capability. Closure means the canonical UI still fits the contract and a non-browser local client can speak it. It does not announce a new frontend.

**Future (not authorized).** A TUI, a native desktop shell, a phone client, authenticated remote exposure, CORS, a missing-Origin exemption, WebSockets, `/api/v2`, and a route redesign. Each needs its own plan and, where the bind or authentication changes, a new ADR.
