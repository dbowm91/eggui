# ADR-0029 — Local frontend client contract

Status: **accepted**, 2026-11-21 (owner directive). Authorizes the Client API line: [M001](../implementation/client-api/001-shared-contract-and-schema.md) and [M002](../implementation/client-api/002-web-ui-generated-client.md). Supersedes only the sentence in [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md) that an externally compatible API is optional and not promised, and only for the local `/api/v1` surface. Remote and non-loopback exposure remain unpromised and closed.

Related: [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md) (transport and loopback), [the long-term spec](../000-long-term-specification.md) item 3 (secure local default), [architecture/runtime-and-http.md](../../architecture/runtime-and-http.md), [architecture/generation-event-v1.md](../../architecture/generation-event-v1.md). Evidence: [research note](../research/2026-11-21-local-frontend-client-contract.md).

## Context

The web UI already speaks `/api/v1` JSON and SSE through a hand-written client, `web/src/lib/api.ts`. `eggui-core` owns only a slice of that contract: health, errors, and generation events. The rest is a private Rust struct on one side and a TypeScript type on the other. Message bodies are an untyped `content_json` string. There is no generated schema.

That is enough for one browser. It is not a surface another frontend can implement without reading Svelte code. The owner wants one stable API that covers what the web UI needs, generalized enough that a later TUI, desktop GUI, or phone client would not need its own protocol. The web UI stays canonical. No new frontend is being built. Loopback is enough for now.

A new wire protocol would not close the gap. The missing piece is a contract for the API the canonical client already calls.

## Considered choices

1. **Leave the hand-written client as the spec.** No work now. Every future frontend re-derives the API from `api.ts` and the Svelte parsers. The drifts already visible — `retry_after_ms` on the wire but not on `ApiError`, `coding_artifact` in the core event enum but not in the TypeScript union — would keep growing.
2. **Add a second protocol** (JSON-RPC, gRPC, or GraphQL) and move the web UI onto it. This proves the new protocol, not that the existing product surface is complete. It fights the qualified JSON/SSE transport and makes the canonical UI carry two contracts during the move.
3. **Open the bind** so a phone can call the current routes. Rejected. Spec item 3 and ADR-0001 require a separate authenticated-exposure review. An open port is not a stable API.
4. **Freeze `/api/v1` as the local client contract** and generate the web client's types from it. The web UI remains the reference consumer. Other frontends are not built here.

## Decision

1. **`/api/v1` JSON plus SSE is the local client contract.** Paths, methods, and JSON shapes stay as they are. `API_VERSION` stays 1. There is no `/api/v2` in this line, and no second application protocol. JSON-RPC remains the MCP and ACP peer protocol only.
2. **The contract has two route classes.** A domain operation reads or changes product state; a full local client implements it. A host capability is rendering or a browser sandbox; the web host implements all of them, and another host may ignore them. Attachment and library bytes are domain data. Favicon proxies, image proxies, plugin UI sessions, coding preview grants, and sprite sheets are host capabilities. The embedded SPA is not part of the contract. `/api/*` continues to return JSON or a typed error, never the SPA.
3. **The wire types live in `eggui-core`.** The server and the web client both consume them. Axum types, store-only rows, and UI framework types do not. Where a route's JSON differs from a store row, the contract type is the JSON.
4. **Message `content_json` stays a JSON array of content parts.** The stored column stays a string. No migration adds a version field to existing rows. A client preserves a part whose `type` it does not recognize. Charts and A2UI fences stay inside text; rendering them is a host capability.
5. **Stability is additive.** New fields are optional. New event kinds and content-part types are ignorable. A breaking change requires a later ADR and a new version. This line does not make one.
6. **Access policy is unchanged.** Loopback only. Mutations still require `Host` and `Origin: http://{bind}`. A same-machine non-browser client sends those headers. This ADR does not add tokens, CORS, a missing-Origin exemption, or a non-loopback bind.
7. **The web UI is the reference client, not a new one.** M002 switches it to generated types without changing behavior. A TUI, desktop shell, or phone app is not authorized by this ADR.
8. **A new `/api/v1` route is not done until it is classified and represented in the schema.** That rule binds later milestones. It does not invite a route rewrite now.

## Consequences

Positive: one local contract covers the canonical UI; a later frontend generates a client instead of inventing a protocol; host rendering is explicit rather than implied. Negative: `eggui-core` grows a large DTO surface; a schema generator becomes a build-time dependency after its public API is qualified; later route additions have a classification step.

The web UI does not move to a new API. Remote access stays closed. Loopback remains not a security boundary against other local users.

## Compatibility and migrations

No SQLite migration. No path, method, status, or body change. Existing rows remain valid because unknown content parts round-trip. `GenerationEvent` stays version 1. The optional `retry_after_ms` field is already on some error bodies; adding it to the shared error type records the wire, it does not start emitting it from handlers that do not emit it today.

## Affected subsystems

Foundation owns the unchanged transport. Client API owns the contract, the schema, the generated web binding, and the offline non-browser proof. Every subsystem that later adds a `/api/v1` route registers it on this contract. Chat, agents, bots, memory, library, tools, and the other product surfaces keep their route behavior.
