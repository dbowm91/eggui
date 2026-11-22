# Local frontend client contract — research note

Date: 2026-11-21. Evidence gathered before planning. This note proposes plans; it is not a plan and has no status.

## Question

Can EggUI expose one stable API that covers the current web UI, so a later TUI, desktop GUI, or phone client would not need its own protocol? Should the web UI move onto that API as the proof? Loopback is sufficient for now.

## What was inspected

- [ADR-0001](../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) chooses a Rust server and a compiled Svelte UI, qualifies JSON and SSE, and says an externally compatible API is optional and not promised. Non-loopback binds fail closed.
- [The long-term spec](../000-long-term-specification.md) requires loopback, Host and Origin admission, and default-deny CORS. Remote exposure waits for a separate authenticated-access review.
- Foundation M001 is closed. Its roadmap owns HTTP transport, not domain types. WebSockets were excluded.
- `fn app` in `crates/eggui-server/src/main.rs` (plugin routes at line 913, router at line 938, merge at line 1431) is the production `/api/v1` table. The web client is the hand-written `web/src/lib/api.ts` (about 2,200 lines). There is no OpenAPI, schemars, or utoipa dependency. `eggui-core` depends only on serde and serde_json.
- `eggui-core` already owns `API_VERSION`, `ApiError`, `HealthResponse`, and `GenerationEvent`. Most resource DTOs are private server structs plus a second TypeScript declaration.
- Two drifts were observed. `ApiError` in core has `version`, `code`, and `message` only; `plugins.rs` already emits optional `retry_after_ms` on sandbox-busy errors, and the TypeScript client reads it. The core stream includes a `coding_artifact` event; the hand-written `GenerationEvent` union in `api.ts` does not. The stream parser casts parsed JSON onto that union.
- A message is `content_json: string`. The stored form is a JSON array of typed objects. Writers and parsers already use `text`, `attachment`, `document`, `widget`, `research_bundle`, `research_paper`, `coding_artifact`, `coding_result`, `gaps`, `generation_incomplete`, `tool`, `attachment_usage`, and `work`. Charts and native widgets are fenced markdown inside text, rendered by the web host. The column is not a typed contract.
- Realtime is two SSE feeds. Run replay is `GET /api/v1/runs/{id}/events?after=`. Workspace freshness is `GET /api/v1/notifications/events`, an invalidation event with a scope; the client refetches. There is no application WebSocket.
- `admission` (`main.rs` line 16610) requires `Host` to match the listener. Mutations also require `Origin: http://{bind}` and, when a body is declared, `application/json`, except raw `POST /api/v1/attachments` and `POST /api/v1/pets`. No CORS headers are set. `parse_bind` (`main.rs` line 16808) rejects non-loopback addresses.
- Host-shaped routes sit in the same table: favicon and image proxies, plugin UI resources and UI sessions, coding-artifact preview grants, and pet sprite sheets. Attachment and library bytes are product data, not host rendering.
- `architecture/runtime-and-http.md` and `architecture/generation-event-v1.md` already describe the transport and the event envelope. They do not inventory routes or content parts.
- Playwright (`web/playwright.config.ts`) binds 4173–4176, runs one worker, and defaults data and config to `target/e2e-data` and `target/e2e-config`.

## Recommendation

Do not add a second protocol, and do not move the web UI onto one. `/api/v1` JSON plus SSE is already the frontend API. The proof is to make that surface a generated contract and keep the web UI as its reference client.

Remote access, a phone client, a TUI, and a desktop shell are out of this pass. A same-machine client can send the existing `Host` and `Origin` headers. Changing admission, adding tokens, or opening a non-loopback bind would be a different security ADR.

## Proposed plans

[ADR-0029](../adrs/ADR-0029-local-frontend-client-contract.md) records the decision. [Client API M001](../implementation/client-api/001-shared-contract-and-schema.md) freezes the contract. [Client API M002](../implementation/client-api/002-web-ui-generated-client.md) is the proof: the web UI consumes the generated types, and one offline non-browser client performs the same local calls.
