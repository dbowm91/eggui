# Generation event contract v1

The provider and persistence milestones share `eggui_core::GenerationEvent`. Its JSON envelope is:

```json
{
  "version": 1,
  "run_id": "opaque-run-id",
  "sequence": 1,
  "event": { "type": "text_delta", "text": "hello" }
}
```

`sequence` starts at one and is monotonic within a run. The store's idempotency key is `(run_id, sequence)`. Replaying the same event does not append it twice. Consumers reject unsupported versions and do not interpret unknown event types as assistant text.

Supported payloads are `text_delta`, `reasoning_delta`, `usage`, `tool_calls_ready`, `tool_activity`, and one terminal event: `completed`, `cancelled`, `failed`, or `interrupted`. A `completed` event may additionally carry optional `final_text`, `research_paper`, and `gaps` fields. `final_text` replaces the streamed draft when server post-processing verifies a deep-research report; `research_paper` identifies the generated PDF attachment; `gaps` lists visible evidence gaps. All three fields are omitted when unused, so existing event rows remain compatible. A `tool_activity` event may carry an optional `aspect_id` string that groups parallel research-worker progress by aspect; it is omitted for ordinary steps. Both additions use serde defaults and are ignored by readers that do not know them. Usage token counts are optional independently. A transport EOF is not a terminal success event; the run settles as `interrupted` unless the provider emitted an explicit completed terminal. Browser disconnection does not set cancellation; the explicit stop action does.

Assistant message content is a JSON array of parts. Three search-related parts are portable, bounded, and rendered from stored content:

- `gaps` with `items`, at most eight unique strings of 300 characters each.
- `generation_incomplete` with `code` and `message`, each at most 300 characters, committed with partial text when a run fails or is interrupted.
- `research_bundle`, a projected evidence bundle with `bundle_id`, `question`, `aspect`, `tier`, `summary`, `claims` (text, source IDs, confidence, conflicts), `sources` (ID, title, URL, role, authority, confidence), `coverage`, `gaps`, `source_count`, and `elapsed_ms`. The part is capped at 8,000 characters, and claim source IDs are reconciled so the part never cites a source it does not carry. Up to four bundle parts render per message.

Schema version 11 adds the `research_bundles` table for durable worker bundles. It is derived local data: it is not exported in export format 3, while the `research_bundle` message part is portable. An imported conversation therefore keeps the readable bundle card, claims, and sources even when the local table has no corresponding row; citation resolution remains subject to the same local-evidence limits as other imported search citations. No new terminal run status is introduced: `completed` plus gaps is the normal partial outcome, and provider failure remains `failed` with committed partial text.

The DTO is transport independent. HTTP/SSE wraps the JSON envelope in one SSE `data:` field, with SSE `id` set to the decimal sequence. Event versions are separate from the `/api/v1` route version. Additive payload changes require compatibility review; incompatible semantics require a new event version.
