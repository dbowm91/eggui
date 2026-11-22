# Client API M001 — Shared contract and schema

Status: **closed with known limits**; see [closure record](../../closure/client-api/001-status.md). [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md) accepted 2026-11-21. No web UI or admission change.

Repository baseline: `4abd0c9ac33e9f5d2b68ab4d592b5b14bf1a6334`. The production route table and the hand-written client are the contract to freeze. Do not reformat unrelated files. `crates/eggui-integrations/src/openai.rs` has pre-existing formatting drift; leave it.

Source roadmap: [client-api roadmap](../../subsystems/client-api-roadmap.md). Applicable ADRs: [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md), [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md). Evidence: [research note](../../research/2026-11-21-local-frontend-client-contract.md). Process: [planning process](../../003-planning-process.md) §2.

Primary class: infrastructure.

## 1. Objective

Make the existing `/api/v1` JSON and SSE surface a shared, classified contract, without changing what it does.

Today the web UI is the spec. `web/src/lib/api.ts` redeclares types that `eggui-core` only partly owns, and a message body is an untyped string. This milestone puts the wire types and the content-part model in `eggui-core`, classifies every production route as a domain operation or a host capability, and checks in a JSON schema generated from those types. The Svelte app is not switched over here. That proof is M002.

## 2. Readiness and dependencies

HARD: [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md) accepted. Foundation M001 is closed; its HTTP/SSE transport is the substrate, not a type source.

INTERFACE: `fn app` (`crates/eggui-server/src/main.rs`, plugin routes at line 913, router at line 938, merge at line 1431), `admission` (line 16610), `parse_bind` (line 16808), `eggui_core::ApiError` and `GenerationEvent` (`crates/eggui-core/src/lib.rs`), `web/src/lib/api.ts`, and the content-part parsers under `web/src/lib/`. These are inspected, not waiting on another milestone.

SOFT: none. M002 cannot start until this milestone's schema is frozen, but this milestone does not wait for M002.

OPERATIONAL: none. No network, no browser, no schema migration.

## 3. Inspected current-state evidence

- Production routes live in `fn app`. A workspace grep for `.route(` in `main.rs` also counts test routers; those are not part of the contract. The inventory must be taken from `fn app` and the merged plugin router only.
- `eggui-core` (`Cargo.toml`) depends on serde and serde_json only. It has no schema crate. `API_VERSION` is 1. `ApiError` has `version`, `code`, and `message`. `GenerationEvent` is version 1 and already includes `CodingArtifact`.
- `plugins.rs` emits `retry_after_ms` on sandbox-busy errors (around line 2315). The TypeScript `ApiError` reads it. The core struct does not have the field, so a core decode drops it.
- The hand-written `GenerationEvent` union in `api.ts`, immediately above `health()` at line 1145, omits `coding_artifact`. The stream parser casts `JSON.parse` onto that union. `app-state.svelte.ts` does not branch on that kind; the persisted message part is the reload source. This milestone types the event. It does not add a UI branch.
- `Message.content_json` is a string (`api.ts` line 34). Server writers and web parsers already use `text`, `attachment`, `document`, `widget`, `research_bundle`, `research_paper`, `coding_artifact`, `coding_result`, `gaps`, `generation_incomplete`, `tool`, `attachment_usage`, and `work`. That list is evidence, not a closed inventory. Charts and A2UI are fenced markdown inside text (`web/src/lib/markdown-segments.ts`).
- Workspace SSE is invalidation only: `EventSource('/api/v1/notifications/events')` (`api.ts` line 1801) and a `changed` event whose data is a scope. Run SSE is `GET /api/v1/runs/{id}/events?after=`.
- `architecture/runtime-and-http.md` and `architecture/generation-event-v1.md` describe transport and events. They do not inventory routes or content parts.
- No `utoipa` or `schemars` use exists in the workspace.

## 4. Invariants and non-goals

Invariants:

- Paths, methods, status codes, and JSON bodies do not change. A golden comparison against current handler JSON is the proof.
- `API_VERSION` stays 1. `GENERATION_EVENT_VERSION` stays 1. No `/api/v2`.
- `content_json` remains a string column. No migration. No version field is written into stored rows.
- Decoding a content array preserves objects whose `type` is unknown, in order, so a later write-back cannot drop them.
- Unknown generation-event kinds are not assistant text. This milestone does not change the web handler.
- Loopback, Host, and Origin admission are unchanged. No tokens, no CORS, no missing-Origin exemption.
- `/api/*` still does not fall through to the SPA.
- `eggui-core` does not depend on Axum, the server, or the store. The contract type is the route JSON when that differs from a store row.
- Provider secrets stay out of the schema, examples, and docs.

Non-goals:

- Switching `api.ts` to generated types. That is M002.
- A non-browser smoke client. That is M002.
- Building a TUI, desktop GUI, or phone client.
- Opening the bind, adding authentication, or weakening admission.
- WebSockets, JSON-RPC, gRPC, GraphQL, or a route redesign.
- Retyping chart fences or A2UI into new content parts.
- Splitting `main.rs`, moving handlers, or reformatting unrelated crates.
- Changing which errors emit `retry_after_ms`.

## 5. Expected changes

Code:

- `crates/eggui-core`: wire DTOs for the responses and requests `api.ts` already uses; a content-part model; `ApiError.retry_after_ms` as `Option<u64>`, skipped when absent; a route-classification table the server test can compare with `fn app`.
- `crates/eggui-server`: handlers serialize the shared types where they currently build the same JSON. No path or status change.
- A checked-in JSON schema emitted from those types, plus a test that regenerating it produces the same file.
- No web changes. `api.ts` stays the hand-written client until M002.

Storage: none.

Protocol: documentation and types only. The optional error field records a field the wire already has.

Security: unchanged. The client profile documents the headers a local client must send. It does not add a bypass.

Dependency: a schema crate may be added only after its published API is qualified against the tagged enums already in `eggui-core`. `schemars` is the candidate because the source of truth is the serde types, not an OpenAPI annotation layer. If it cannot emit `GenerationEventKind` and the content-part enum without a custom serializer that would fork the wire, stop. Do not hand-write a second schema. Do not add `utoipa` unless schemars has failed that qualification and utoipa's published API has been qualified the same way. No runtime Node dependency.

## 6. Ordered work packages

### Work package A — Route inventory and classification

Walk `fn app` and the merged plugin router. Record every production route once: method, path, class, and whether the body is JSON, an SSE stream, or bytes. Exclude test routers.

Class rules:

- Domain: product reads and writes, including conversation and run routes, questions, connections, folders, search, memory, library metadata and bytes, attachment metadata and bytes, tools, MCP configuration, plugin registration and tool call, agents, bots, scheduled tasks, notifications, settings, export/import, and the coding workspace control plane.
- Host: favicon and remote-image proxies, plugin UI resource and UI-session routes, coding-artifact preview grants, and pet sprite-sheet bytes. Pet metadata is domain if the web client treats pets as product state; the sheet bytes stay host. Confirm against the web caller before classifying the metadata routes.
- The SPA fallback is outside the contract.

A unit test fails if `fn app` gains or loses a route that the table does not name. Commit the table next to the schema.

### Work package B — Shared wire types

Move or redefine the request and response shapes `api.ts` uses into `eggui-core`. Handlers adopt them only where the encoded JSON is identical. Where a handler's JSON is a view over a store row, add the view type; do not publish the row.

Add optional `retry_after_ms` to `ApiError`. Existing constructors keep omitting it. A decode test accepts both the three-field body and a body that includes the field.

Do not add event kinds. The schema must include every current `GenerationEventKind`, including `coding_artifact`.

### Work package C — Content parts

Add a content-part model that parses and re-encodes the existing array. Known types are those the server writes and those the web client branches on. Inventory both; the evidence list in §3 is the start, not the end. A test fails if a current writer literal or a current web branch is missing from the model.

Unknown objects round-trip in order, including fields the model does not name. Do not write a schema version into stored rows. A constant may name the model revision in code and in the schema document.

Chart and A2UI fences stay inside `text`. Document them as host rendering, not as new part types.

### Work package D — Schema snapshot

Qualify the chosen schema crate against `GenerationEvent` and one content-part fixture before adding it to the workspace. Emit one checked-in JSON schema. A test regenerates it and fails on drift. Examples in the schema use fake ids only.

### Work package E — Client profile

Add `architecture/client-api.md`. State the base URL, `Host`, `Origin`, the error envelope, SSE resume with `after`, the invalidation stream, blob routes, and the domain/host rule. Point `architecture/runtime-and-http.md` at it. Do not claim remote access. Update `architecture/generation-event-v1.md` only if the schema names a kind the doc omits; do not invent kinds.

## 7. Crash, cancel, error and concurrency semantics

Unchanged. This milestone does not start runs, cancel them, or write messages in a new shape. Content-part decode of a corrupt `content_json` string remains the caller's existing failure; the new model must not panic and must not silently turn a non-array into an empty message. Prefer the current web behavior: a non-array or invalid JSON yields no parts, and the raw string is left untouched unless the caller is explicitly re-encoding a successfully parsed array.

Schema generation is a test-time or build-time step. It must not run on the server request path.

## 8. Migration and compatibility

No migration. Old rows decode. A client that does not know a new part ignores or preserves it. `retry_after_ms` is optional and omitted when absent, so old error bodies still decode. Route paths are unchanged, so the current web client keeps working against a server that has adopted the shared types.

## 9. Focused tests

- Route table matches `fn app` exactly, including method and path, and every row has a class.
- `ApiError` round-trips with and without `retry_after_ms`. Handlers that do not emit it still do not emit it.
- Each known content-part type decodes. An unknown part survives a decode/encode round-trip in place. A non-array does not panic.
- `GenerationEvent` schema includes `coding_artifact` and the existing terminal kinds. Unsupported event versions still fail as they do today.
- Regenerating the schema produces no diff.
- A handler golden test for one route in each large group (conversations, runs, agents, bots, memory, library) shows the encoded JSON is unchanged. Where a golden file does not exist, add one from the current handler output before switching the type, and fail if the switch changes it.

## 10. Broad tests and verification commands

M001 does not touch the web UI, so Playwright is not a gate here.

```sh
cargo fmt --all -- --check
cargo test -p eggui-core -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
```

Run the server tests with fresh `EGGUI_DATA_DIR` and `EGGUI_CONFIG_DIR` under `target/`, never the owner's live data directory. If `cargo fmt --all -- --check` fails only in files this milestone did not change, record the pre-existing drift and do not reformat those files. Clippy on the touched crates is part of the gate: `cargo clippy -p eggui-core -p eggui-server --all-targets -- -D warnings`. A warning in an untouched function is not a reason to edit it.

## 11. Documentation

- `architecture/client-api.md` is the client profile.
- A short pointer from `architecture/runtime-and-http.md`.
- `architecture/generation-event-v1.md` if its kind list is short of the enum.
- This plan's closure record, then the roadmap and registry. Do not mark M002 ready in the closure; the registry update after closure does that.

## 12. Acceptance criteria

- Every production `/api/v1` route is classified, and a test locks the inventory to `fn app`.
- The wire types the current web client depends on live in `eggui-core`, and handler JSON for the golden set is unchanged.
- Content parts used by current writers and web branches decode, and unknown parts round-trip.
- A checked-in schema regenerates cleanly from those types.
- `architecture/client-api.md` states the local headers, the two streams, and the domain/host rule, and does not authorize remote access.
- The web UI is unmodified. Admission is unmodified.

## 13. Stop conditions

Stop if a shared type cannot encode today's JSON without a body change. Stop if the schema crate cannot represent the tagged enums without a forked serializer. Stop if classifying a route would require changing its path or auth. Stop if the work starts to split `main.rs`, redesign resources, or open the bind. A missing `schemars` or `utoipa` qualification is a stop, not permission to invent the crate's API.

## 14. Closure and handoff

Closure requires the commands in §10, the golden diffs, and a closure record. Handoff to M002 is the schema path, the classification table, and `architecture/client-api.md`. M002 must not regenerate the contract with a second source of truth. The accepted freeze is the final Rust-generated `schema/client-api.schema.json` snapshot (`848ddaecb5889147b4d15c7537cded0160720a925b2d4a9a2cb4b4971df3532a`); M002's generated TypeScript must derive from that exact file. The route manifest snapshot is `02c5eef116af9cff5df66261b7f0fac24cfbf85ae8d7c5c6ca9d2d736e88bfcb`. Known limit if the schema crate is qualified but a few server-only view structs remain private: list them in the closure record; do not leave an unclassified route.
