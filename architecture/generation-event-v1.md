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

Supported payloads are `text_delta`, `reasoning_delta`, `usage`, and one terminal event: `completed`, `cancelled`, `failed`, or `interrupted`. Usage token counts are optional independently. A transport EOF is not a terminal success event; the run settles as `interrupted` unless the provider emitted an explicit completed terminal. Browser disconnection does not set cancellation; the explicit stop action does.

The DTO is transport independent. HTTP/SSE wraps the JSON envelope in one SSE `data:` field, with SSE `id` set to the decimal sequence. Event versions are separate from the `/api/v1` route version. Additive payload changes require compatibility review; incompatible semantics require a new event version.
