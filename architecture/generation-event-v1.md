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

`sequence` starts at one and is monotonic within a run. The store's idempotency key is `(run_id, sequence)`. Replaying the same event does not append it twice. Consumers reject unsupported versions and do not interpret unknown event types as assistant text. A `text_delta` is a coalesced chunk, not necessarily one provider token; consumers must not assume token granularity.

Supported payloads are `text_delta`, `reasoning_delta`, `usage`, `tool_calls_ready`, `tool_activity`, `widget_ready`, `coding_artifact`, and one terminal event: `completed`, `cancelled`, `failed`, or `interrupted`. A `completed` event may additionally carry optional `final_text`, `research_paper`, and `gaps` fields. `final_text` replaces the streamed draft when server post-processing verifies a deep-research report; `research_paper` identifies the generated PDF attachment; `gaps` lists visible evidence gaps. All three fields are omitted when unused, so existing event rows remain compatible. A `tool_activity` event may carry an optional `aspect_id` string that groups parallel research-worker progress by aspect; it is omitted for ordinary steps. Both additions use serde defaults and are ignored by readers that do not know them. Usage token counts are optional independently. A transport EOF is not a terminal success event; the run settles as `interrupted` unless the provider emitted an explicit completed terminal. Browser disconnection does not set cancellation; the explicit stop action does.

Assistant message content is a JSON array of parts. The portable bounded parts are:

- `gaps` with `items`, at most eight unique strings of 300 characters each.
- `generation_incomplete` with `code` and `message`, each at most 300 characters, committed with partial text when a run fails or is interrupted.
- `research_bundle`, a projected evidence bundle with `bundle_id`, `question`, `aspect`, `tier`, `summary`, `claims` (text, source IDs, confidence, conflicts), `sources` (ID, title, URL, role, authority, confidence), `coverage`, `gaps`, `source_count`, and `elapsed_ms`. The part is capped at 8,000 characters, and claim source IDs are reconciled so the part never cites a source it does not carry. Up to four bundle parts render per message.
- `widget`, a portable MCP Apps widget projection with `widget_id`, `plugin_id`, `resource_uri`, `tool_call_id`, `tool_name`, `input`, `content_text`, `structured_content`, `meta`, `ui_meta`, and `created_at_ms`. The part is capped at 256 KiB and never contains widget HTML, a plugin credential, or an attachment byte. `structured_content` and `meta` are widget-only and never enter provider context.
- `coding_result` and `coding_artifact`, the Coding M003/M004 cards. Both are display metadata only and never carry a workspace path, an artifact path or file bytes. The artifact part carries its event fields plus `workspace_id`, `workspace_title` and `conversation_id` so a reloaded card can act without another lookup.

## `coding_artifact`

`coding_artifact` is an additive, non-terminal payload emitted once for each deliverable a completed `build_software` call captured (Coding M004):

```json
{
  "version": 1,
  "run_id": "...",
  "sequence": 14,
  "event": {
    "type": "coding_artifact",
    "artifact_id": "art_...",
    "attachment_id": "8f0c...",
    "library_asset_id": "lib_...",
    "title": "Pizza Flappy Bird",
    "kind": "html",
    "bytes": 12345,
    "entrypoint": true,
    "previewable": true
  }
}
```

The envelope stays version `1`; the variant is additive, and an unknown-kind client must ignore it rather than treat it as assistant text. `kind` is one of `html`, `image`, `pdf`, `file` or `archive`. `previewable` is true only for HTML. The event deliberately carries no relative path, host path, workspace title, provider key or raw CodeGG output; the card reads `workspace_id`, `workspace_title` and `conversation_id` from the persisted part instead.

The part is queued with the `coding_result` part and appended to the assistant message when the run commits, so a reload, branch switch or export renders the same card from storage. A failed, cancelled or interrupted turn emits no artifact event and writes no part; files already in the workspace stay there. Portable export format 7 is unchanged and does not carry workspace or artifact metadata, though the referenced attachments are included in a Local Ops backup.

## `widget_ready`

`widget_ready` is an additive, non-terminal payload that records the result of a model-invoked plugin tool whose `_meta.ui.resourceUri` points at a `ui://` resource:

```json
{
  "version": 1,
  "run_id": "...",
  "sequence": 12,
  "event": {
    "type": "widget_ready",
    "widget_id": "call_...",
    "plugin_id": "local-weather",
    "resource_uri": "ui://weather/current",
    "tool_call_id": "call_...",
    "tool_name": "get_weather",
    "input": {"location": "Berlin"},
    "content_text": "18 C and cloudy in Berlin.",
    "structured_content": {"temperature": 18},
    "meta": {"source": "weather-api"},
    "ui_meta": {"prefers_border": true}
  }
}
```

The envelope `version` stays `1`; the variant is additive like `ToolActivity.aspect_id` and `Completed.gaps`. The event is capped at 256 KiB. `content_text` is the joined text blocks (64 KiB cap) and is the only field used for the model-facing tool message; `structured_content` and `meta` go to the widget only. The event is never interpreted as assistant text and never marks a run complete.

`commit_assistant_message` reads the run journal and writes the text part first, then one `widget` part per `widget_ready` event in sequence order (up to four). History, branch switching, restart, and export therefore render the widget without re-calling the plugin. The widget HTML is fetched from the plugin at render time and is not stored in the event, the part, or the database. A replay never re-runs the tool.

Export format 5 carries the event and the part. Import below format 5 drops widget events and parts with counted warnings; an older binary that does not know the variant cannot read a newer journal, consistent with the existing event/format rule. The event version remains 1 because the envelope did not change; the new variant is the compatibility boundary.

Schema version 11 added the `research_bundles` table for durable worker bundles. It is derived local data: it is not exported, while the `research_bundle` message part is portable. Schema version 14 adds the derived `message_widget_snapshots` table and the `model_ui`/`model_plugins` conversation flags; snapshots are exported in format 4 and widget data in format 5. An imported conversation therefore keeps the readable bundle card, claims, sources, query-chart rows (snapshots are exported), and widget metadata even when the derived bundle table has no corresponding row; citation resolution remains subject to the same local-evidence limits as other imported search citations. No new terminal run status is introduced: `completed` plus gaps is the normal partial outcome, and provider failure remains `failed` with committed partial text.

The DTO is transport independent. HTTP/SSE wraps the JSON envelope in one SSE `data:` field, with SSE `id` set to the decimal sequence. Event versions are separate from the `/api/v1` route version. Additive payload changes require compatibility review; incompatible semantics require a new event version.
