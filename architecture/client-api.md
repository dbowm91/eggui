# Local client API contract

The existing eggui-server surface is a version-1 local client contract: HTTP JSON and SSE on the existing paths.

Canonical inputs:

- [Shared wire JSON Schema](../schema/client-api.schema.json), generated from eggui-core with schemars.
- [Production route contract table](../schema/client-api-routes.json), one row per method and path, including response body kind and route class.
- [Generation event v1](generation-event-v1.md) for the event envelope and event semantics.

This contract freezes the current local /api/v1 surface. It does not add routes, change methods/statuses/bodies, open a listener, authorize remote access, or promise compatibility for non-loopback clients.

## Local authority and admission

Use the actual loopback listener authority as the base URL, for example http://127.0.0.1:4173 when the listener is bound there. The web UI keeps an empty API base and uses relative /api/v1/... paths on its own origin. A non-browser reference client uses the explicit listener origin and must send:

- Host exactly equal to the listener authority, including its port (example: 127.0.0.1:4173).
- Origin: http://127.0.0.1:4173 on every state-changing request.
- Accept: application/json when reading a JSON response; JSON request bodies use Content-Type: application/json. Attachment upload retains its existing upload encoding.

A GET needs the exact Host; a mutation also needs the matching Origin. Missing or mismatched admission headers remain errors. CORS is not enabled, no token is issued, and no missing-Origin exception exists. Loopback is not an authentication boundary between local users.

JSON errors use the versioned envelope:

~~~json
{
  "version": 1,
  "code": "sandbox_busy",
  "message": "The local resource is busy.",
  "retry_after_ms": 2000
}
~~~

retry_after_ms is optional and omitted when unavailable. Existing three-field errors remain valid. Do not place provider credentials, authorization headers, or secrets in this schema or in client examples.

## Streams and bytes

Run events are replayed with GET /api/v1/runs/{id}/events?after={last_sequence}. The SSE data JSON payload is a GenerationEvent version 1; after is the last sequence already consumed. A transport EOF is not a successful terminal event. Unknown event kinds must be ignored, never rendered as assistant text.

GET /api/v1/notifications/events is a separate invalidation-only SSE stream. A changed event carries a scope such as tasks or notifications; refetch the corresponding durable JSON list after reconnect. It is not a replay log.

The route table marks byte responses explicitly. GET /api/v1/attachments/{id} returns attachment bytes; attachment metadata is GET /api/v1/attachments/{id}/meta. Library asset routes return metadata JSON; the saved file bytes are read through the attachment route. Host-rendering byte capabilities include favicon/image proxies, plugin UI resources, and pet sprite sheets. GET /api/v1/export remains a JSON portable bundle, not a byte stream.

POST /api/v1/tts/speech is also a byte response: the session-gated (chat.use) request body is `{text}` with at most 4,096 characters, and the response is transient audio bytes with a sniffed audio Content-Type, `Cache-Control: no-store` and `X-Content-Type-Options: nosniff`. Errors use the versioned JSON envelope (`tts_text_empty`, `tts_text_too_long`, `tts_not_configured`, `tts_voice_required`, `tts_connection_not_found`, `tts_provider_error`, `tts_timeout`, `tts_invalid_audio`, `tts_response_too_large`). Nothing is persisted. Generated images reuse the attachment download route and add no HTTP route; their assistant-message part is the existing `attachment` type with optional `library_asset_id` and `title` fields.

## Domain operations and host capabilities

A domain operation reads or changes product state and belongs in a full local client. A host capability exists for rendering, infrastructure, or a browser sandbox and may be ignored by another host. The route table classifies each production method/path; /__test/* fixture routes and the SPA fallback are not part of it.

Explicit classifications:

- GET /api/v1/healthz is host: it is an infrastructure capability, not product state.
- GET /api/v1/favicons, GET /api/v1/images, and POST /api/v1/browser/profile/reset are host capabilities.
- GET /api/v1/plugins/{id}/ui/{resource}, POST /api/v1/plugins/{id}/ui-session, and DELETE /api/v1/plugins/{id}/ui-session/{token} are host sandbox/rendering capabilities. Plugin registration, configuration, tools, tests, and tool calls remain domain operations.
- POST /api/v1/coding/artifacts/{id}/preview is a host preview-grant capability; artifact metadata and deletion remain domain operations.
- Pet listing, creation, metadata, and deletion (/api/v1/pets and /api/v1/pets/{id}) are domain product state. Only GET /api/v1/pets/{id}/spritesheet is a host byte capability.
- Both widget-snapshot routes (POST /api/v1/messages/{message_id}/widget-snapshots and GET /api/v1/conversations/{id}/widget-snapshots) are host rendering data, not portable product state.
- Attachment and Library metadata and file bytes are domain data. Every other production route is domain unless listed above.

The server remains loopback-only. This profile does not authorize a LAN bind, remote client, CORS, or authentication redesign.

## Message content

content_json remains a string in storage. When it contains a valid JSON array, each element is a typed content part with an open discriminator. Current known type names are text, attachment, document, widget, research_bundle, research_paper, coding_artifact, coding_result, gaps, generation_incomplete, tool, attachment_usage, work, and memory_sources.

Preserve array order and every unmodeled field. A future type is not assistant text; preserve it on write-back. If the raw string is malformed or is not an array, leave it untouched rather than silently replacing it with an empty array. Chart and A2UI fences remain inside a text part; host rendering them does not create new content-part types.

Generation events and persisted content parts are separate surfaces. coding_artifact is present in the event schema even though the current web event handler has no visual branch for it; the persisted message part remains the reload source.
