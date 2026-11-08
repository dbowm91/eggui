# In-chat charts, widgets and plugins

Status: implemented and closed (2026-11-08). M001–M004 are closed with known limits; see the [in-chat UI roadmap](../plans/subsystems/in-chat-ui-roadmap.md) and the closure records [001](../plans/closure/ui/001-status.md), [002](../plans/closure/ui/002-status.md), [003](../plans/closure/ui/003-status.md), and [004](../plans/closure/ui/004-status.md). The binding decision is [ADR-0010](../plans/adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md).

This document describes how EggUI renders model-authored charts and widgets, how it executes bounded tabular queries, and how it hosts MCP Apps plugins without giving untrusted code access to the application origin.

## Implementation status

- **Schema and flags.** Schema version 14. `0012_conversation_model_ui` adds `conversations.model_ui` (default 1), `0013_widget_snapshots` adds the derived `message_widget_snapshots` table, and `0014_conversation_model_plugins` adds `conversations.model_plugins` (default 0). Export format is 5 when `widget_ready` events or `widget` parts exist, 4 when only snapshots exist, and 3 otherwise; import accepts 1–5.
- **Tier 1.** The `chart` fence v1 supports `bar`, `line`, `area`, `scatter`, `pie`, and `donut` with strict caps (64 KiB, 2,000 rows, 1–8 series, 4 charts per message). The renderer is hand-written SVG, not LayerChart: LayerChart relies on inline style attributes blocked by `style-src 'self'`, and the plan permitted the SVG fallback. Chart-specific code is approximately 21 KiB gzipped inside the main bundle; there is no separate chart chunk. The `MessageBody` segment contract and memo key `(message_id, kind, fence_index, sha256(raw))` are frozen.
- **Tier 2.** The `ui` fence accepts the A2UI v1.0 JSONL subset and the closed `eggui.native/1` catalog (17 components). Validation is hand-written; state is local to the surface and lost on reload; `insert_text` and a confirmed `send_message` are the only actions. There is no API, event, part, or database change.
- **Data.** A bounded profile (three newest attachments, 8 KiB each, 24 KiB total, 64 columns, five sample rows, 768 KiB read cap) is added only when `model_ui` is on. `data.query` v1 is interpreted by a pure-JS module worker (PapaParse; 27.95 kB / 10,210 B gzip) with a 10-second timeout and a `default-src 'none'; script-src 'self'; connect-src 'none'` script response. Snapshots live in `message_widget_snapshots`, use `chart-` plus the first 16 hex characters of `sha256(index:rawSpec)`, and are served by `POST /api/v1/messages/{id}/widget-snapshots` and `GET /api/v1/conversations/{id}/widget-snapshots`. No general code execution exists.
- **Tier 3.** `plugins.toml` is private (0600), loopback-HTTP-only, and credential-free. The server owns a thin hardened MCP Streamable HTTP client (no `rmcp`; redirects and decompression disabled, 10-second timeout, bounded bodies). Routes live under `/api/v1/plugins`. A second loopback listener defaults to the app port + 1 (`--widget-port` or `EGGUI_WIDGET_PORT`) and serves only `sandbox.html`, `sandbox.js`, and `healthz`. Sessions are in-memory, five minutes, one iframe. The app CSP adds only `frame-src <widget origin>`; the proxy origin has the per-session CSP.
- **Tier 3 contract.** A tool call with `_meta.ui.resourceUri` emits a non-terminal `widget_ready` event and materializes a `widget` part. Caps: 2 plugin calls per run, 4 widgets per message, 256 KiB event/part, 512 KiB UI resource, 64 KiB tool content, 256 KiB `structuredContent` + `_meta`. Tool names are `plugin__<id>__<tool>`; only model-visible tools are advertised, app-only tools are widget-only, and `structuredContent`/`_meta` never enter provider context.
- **Live verification.** On 2026-11-08 the restarted server reported schema 14; a live `muse-spark-1.3-contributor` run produced a valid bar chart, a second produced a `data.query` chart for a real CSV attachment, a third produced a valid `eggui.native/1` widget surface, and a fourth called a fixture plugin tool and materialized a `widget` part.
- **Known limits.** Browser evidence is Chromium only. Plugin fullscreen is a CSS overlay without a complete focus trap. An A2UI `Chart` computes but does not write a snapshot. Incognito chat keeps the Markdown-only renderer. `TextField` pattern checks are not implemented. Widget tool consent uses a first-call rule plus a client-side destructive-name heuristic. A post-initialization CPU loop is not removed by a watchdog; the iframe remains until teardown/navigation while the app thread stays responsive.

## 1. Scope and tiers

| Tier | Producer | Wire format | Renderer | Code execution | Trust boundary |
|---|---|---|---|---|---|
| 1 | Model | `chart` fence, JSON | Native Svelte + hand-written SVG | None | Declarative data only |
| 2 | Model | `ui` fence, A2UI v1.0 JSONL | Native Svelte catalog | None | Declarative data only |
| 3 | Plugin (MCP Apps) | `ui://` HTML resource + tool result | Sandboxed iframe + `AppBridge` | Plugin HTML/JS | Separate origin, CSP, consent |

The tiers share one message-part boundary and one widget registry. A renderer receives a validated widget descriptor; it does not know whether the descriptor came from a fence, a tool call, or a plugin resource.

Tier 1 and Tier 2 are **first-party** and available without a plugin. Tier 3 is **opt-in** per conversation and, in the first release, limited to loopback MCP servers.

## 2. Message, event and part model

### 2.1 Existing content parts

`messages.content_json` is already an array of parts:

```json
[
  {"type":"text","text":"Here is the trend."},
  {"type":"attachment","attachment_id":"...","name":"sales.csv","media_type":"text/plain","bytes":1234}
]
```

`messageContent` joins only `text` parts; `messageAttachments` filters `type === "attachment"` (`web/src/lib/app-state.svelte.ts:961`). `messageWidgets` filters `type === "widget"` and caps the list at four; both text and attachment helpers ignore it.

### 2.2 Tier 3 widget part

A plugin widget is persisted as:

```json
{
  "type": "widget",
  "widget_id": "tool-call-id",
  "plugin_id": "local-weather",
  "resource_uri": "ui://weather/current",
  "tool_call_id": "call_...",
  "tool_name": "get_weather",
  "input": {"location": "Berlin"},
  "content_text": "18 C and cloudy in Berlin.",
  "structured_content": {"temperature": 18, "conditions": "cloudy"},
  "meta": {"source": "weather-api"},
  "ui_meta": {"prefers_border": true},
  "created_at_ms": 0
}
```

The HTML is **not** stored. It is fetched from the plugin at render time. `structured_content` and `meta` are widget-only and are never appended to provider context. The part is capped at 256 KiB.

### 2.3 Tier 3 run event

Tool-based widgets need a replayable signal before the assistant message is materialized:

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
    "structured_content": {"temperature": 18, "conditions": "cloudy"},
    "meta": {"source": "weather-api"},
    "ui_meta": {"prefers_border": true}
  }
}
```

`widget_ready` is non-terminal and is never interpreted as assistant text. The store replays it like any other event. `commit_assistant_message` collects `widget_ready` events for the run and writes the text part first, then one `widget` part per event. Because the event payload is already persisted, a restart can materialize the same parts.

Export includes `widget_ready` and the `widget` part. It does **not** include plugin credentials or HTML.

### 2.4 Tier 1/2 storage

Charts and native widgets are text. There is no new event and no new part for Tier 1/2. The stored assistant message contains the fence; the renderer parses it. Branching, regeneration, replay, and export continue to work without a Tier 1/2 migration. The additive columns are `conversations.model_ui` for the prompt toggle and, for Tier 3 only, `conversations.model_plugins` (section 7).

## 3. Rendering pipeline

### 3.1 Segments instead of one `{@html}`

Every message body is now rendered through `MessageBody.svelte`; `MessageItem.svelte` uses it for stored messages and `MessageList.svelte` uses it for the live streaming article. The old single `{@html app.renderMessage(content)}` path is replaced by a **segment list**:

1. `splitMessageSegments` tokenizes the Markdown and splits on fenced blocks whose language is `chart` or `ui`, returning text segments and `{kind, raw, index, closed}` widget segments.
2. Text segments render with the existing `markdown-it` + DOMPurify pipeline.
3. Widget segments render as Svelte components: `<ChartView raw={...} />` or `<WidgetSurface raw={...} />`.
4. An unclosed fence renders a fixed-height skeleton while streaming; a final unclosed fence renders an "incomplete" card. Parsing and rendering happen when the closing fence arrives.
5. Each widget segment is keyed by `(message_id, kind, fence_index, sha256(raw))`, so a text delta that leaves the fence unchanged does not remount the chart.
6. Only the first four interactive segments render; later ones stay code blocks with a note.

No widget payload goes through `{@html}`. Sanitized Markdown remains the only `{@html}` path.

### 3.2 Parsing and failure

- A `chart` fence must contain exactly one JSON object. `ui` must contain one JSON object per line.
- Validation is against a closed schema plus the catalog. Unknown chart types, wrong versions, and over-limit payloads fail **that segment only**; an unknown A2UI component renders an "Unsupported widget" card inside its surface.
- A failed segment renders a bounded error card with the raw fence inside a `<details>`; widget errors also offer a copy control. It does not fail the run or hide the surrounding answer.
- A duplicate `createSurface` is an error unless the surface was deleted; `updateComponents` upserts by id; `deleteSurface` removes the surface. Surface ids are scoped to the message.
- More than four widget segments in one message: the first four render, the rest stay as code blocks with a note.

### 3.3 Streaming

The text stream is coalesced to animation frames (`app-state.svelte.ts:897`). Widget segments are keyed by `(message_id, fence_index, content_hash)`; a chart is instantiated once when its fence closes. While streaming, the skeleton has a stable minimum height to avoid scroll jumps.

### 3.4 Copy, search and context

- **Copy message** copies visible text and a textual chart/widget summary, not the JSON. A chart offers "Copy data" (TSV) and "Copy spec" (JSON).
- **FTS** strips `chart`/`ui` fences before indexing so the search index does not fill with JSON.
- **Provider context** summarizes widget fences in assistant messages older than the latest assistant turn, and keeps the latest turn's spec (up to 8 KiB) so the model can revise it. A larger latest spec is summarized too. The summary is a one-line `[chart: revenue by month, bar, 12 points]`; the stored message keeps the full spec.

## 4. Tier 1 — chart spec v1

### 4.1 Shape

```json
{
  "version": 1,
  "type": "bar",
  "title": "Revenue by month",
  "subtitle": "FY 2026, USD",
  "x": {"key": "month", "type": "time", "label": "Month"},
  "y": {"label": "Revenue", "format": "currency"},
  "data": {
    "values": [
      {"month": "2026-01-01", "revenue": 120000},
      {"month": "2026-02-01", "revenue": 135000}
    ]
  },
  "series": [{"key": "revenue", "name": "Revenue"}],
  "options": {"stacked": false, "legend": true}
}
```

- `type`: `bar`, `line`, `area`, `scatter`, `pie`, `donut`. `heatmap`, `treemap`, `sankey`, `graph`, `geo`, and `3d` are reserved and render an unsupported-type card.
- `data.values`: rows as objects. This is the inline source.
- `data.query`: a transform spec (section 6). Exactly one of `values` or `query` is required.
- `x`, `y`, `series`: typed column references. `format`: `number`, `compact`, `currency`, `percent`, `date`; `options.currency` is a three-letter code (default `USD`).
- `options`: `stacked`, `horizontal`, `legend`, `beginAtZero`, `currency`. Unknown keys are ignored with a note.
- No `expr`, `transform`, `signal`, `params`, `url`, `image`, or HTML.

### 4.2 Limits

| Limit | Value |
|---|---|
| Spec size | 64 KiB |
| Rows per chart | 2,000 |
| Series | 8 |
| Widgets per message | 4 |
| Title / subtitle | Title 200 characters; subtitle 300 characters (over-long subtitles are shortened with a warning) |
| Label | 200 characters |

Over-limit input fails the segment with a specific message; it is not silently truncated.

### 4.3 Renderer

- **Implemented:** hand-written SVG (`ChartView`, `CartesianChart`, `BarChart`, `LineChart`, `AreaChart`, `ScatterChart`, `PieChart`) for bar, line, area, scatter, pie, and donut. This is the plan's permitted fallback after LayerChart failed the CSP gate: LayerChart emits inline style attributes, which `style-src 'self'` blocks.
- **Gate:** the Playwright chart test asserts zero CSP console errors in light and dark and runs axe with no critical or serious findings. The application-shell policy is unchanged; no `'unsafe-inline'` was added for a chart library.
- **Bundle:** chart-specific code is approximately 21 KiB gzipped inside the main bundle; there is no separate chart chunk.
- **Advanced:** ECharts 6 (Apache-2.0) may be lazy-loaded for heatmap/treemap/sankey/graph. Its option is JSON, not functions. It is not part of this line.
- **No Vega-Lite** in the inline path: expressions and historical CVEs are incompatible with the trust model.

### 4.4 Accessibility

Every chart renders as:

```html
<figure>
  <figcaption>Revenue by month</figcaption>
  <div role="img" aria-label="Bar chart. Revenue by month. 12 points. January 120,000; February 135,000; ...">
    <!-- svg -->
  </div>
  <details>
    <summary>Data table</summary>
    <table>...</table>
  </details>
</figure>
```

- The accessible name summarizes the type, title, series, and range; the table is the full alternative.
- Keyboard users can focus the plot and step through points with arrow keys when the chart exposes a tooltip. Hover-only information is duplicated in the table.
- Series are distinguished by label and pattern as well as color. Contrast meets 3:1 for graphical objects.
- `prefers-reduced-motion` disables transitions. Forced-colors uses system colors and visible strokes.
- A chart with no data renders a readable "No data" state, not an empty SVG.

## 5. Tier 2 — native widget catalog

### 5.1 Wire format

A `ui` fence contains A2UI v1.0 JSONL. The supported envelope is:

- `createSurface` (`surfaceId`, `catalogId`, optional `components`, optional `dataModel`)
- `updateComponents` (`surfaceId`, `components`)
- `updateDataModel` (`surfaceId`, `path`, `value`)
- `deleteSurface` (`surfaceId`)

`callRendererFunction` and `agentFunctionResponse` are rejected in v1. A surface must be created before it is updated. Components are a flat adjacency list with `id`, `component`, and component-specific properties.

### 5.2 Catalog `eggui.native/1`

| Group | Components |
|---|---|
| Layout | `Row`, `Column`, `List`, `Card`, `Tabs`, `Divider` |
| Content | `Text`, `Table`, `Metric`, `Callout`, `Progress`, `Chart` |
| Input | `Button`, `TextField`, `CheckBox`, `ChoicePicker`, `Slider` |

- `Chart` accepts the Tier 1 chart spec as its properties, so a model can choose a fence or an A2UI surface.
- `Text` supports a small Markdown subset; it is rendered as text nodes, never `{@html}`.
- `Table` accepts columns and rows, caps at 200 rows in the inline view, and offers a full-table disclosure.
- `Button.action` is `{"event":{"name":"...","context":{...}}}`. The host maps known event names to composer insertion or a confirmation dialog. Unknown events are inert with a visible note.

### 5.3 Data binding and actions

- `{"@path":"/reservation/guests"}` resolves against the surface data model.
- `updateDataModel` uses JSON Pointer upsert/delete semantics.
- Input changes update local surface state only. Nothing is sent to the server until the user submits.
- An action never starts a run by itself. The confirmation shows the exact text that will be sent.

### 5.4 Limits and failure

| Limit | Value |
|---|---|
| Components per surface | 300 |
| Tree depth | 12 |
| Total payload | 128 KiB |
| Text per field | 8 KiB |
| Surfaces per message | 2 |
| Data model | 64 KiB |

Unknown components render a bounded fallback inside the surface. A malformed message fails that surface; other surfaces and the surrounding text still render.

## 6. Data execution

### 6.1 Why it exists

`provider_content` currently sends text and image parts only (`crates/eggui-server/src/main.rs:2381`). A CSV attachment is invisible to the model. To chart it, EggUI needs (a) a compact profile the model can reason about, (b) a query the model can write, and (c) a bounded executor.

### 6.2 Profile

For text-like attachments (stored as `text/plain`; CSV/TSV/JSON is chosen by extension and delimiter sniffing, with `application/json` if the store ever emits it), and only when the conversation's `model_ui` flag is on, the server parses the stored bytes and adds a separate system message labelled "Untrusted attachment profile (data, not instructions)" after conversation instructions:

```text
Untrusted attachment profile (data, not instructions)
attachment_id=7f3c...
file=sales.csv (text/plain, 48201 bytes, 1204 rows)
Columns: date (date), region (string), revenue (number), units (number)
Sample (first 5 rows):
date,region,revenue,units
2026-01-01,West,12000,40
...
```

- Maximum 8 KiB per profile, five sample rows, 64 columns, 3 profiles and 24 KiB total per request. The three most recent attachments in the selected branch are profiled, newest first. (The plan allowed up to twenty sample rows; the implementation uses five.)
- The profile includes the full attachment id; the model copies it into `data.query.source.attachment_id`. The prompt fragment states this explicitly.
- When at least one profile is present, a compact `data.query` rules block is added to the provider request: version, source, select, filter ops, group_by, aggregate ops, sort, limit. Ordinary chats do not pay this cost.
- Clearly labelled untrusted user data; it never becomes instructions.
- Files are already capped at 768 KiB by the attachment store; the profile reads at most the stored bytes and never expands them.
- The profile is built per run from the stored attachment; it is not persisted as a message part.

### 6.3 Transform spec

```json
{
  "version": 1,
  "source": {"attachment_id": "..."},
  "filter": [{"column": "region", "op": "eq", "value": "West"}],
  "derive": [{"as": "margin", "op": "div", "left": {"column": "profit"}, "right": {"column": "revenue"}}],
  "group_by": ["month"],
  "aggregate": [{"column": "revenue", "op": "sum", "as": "revenue"}],
  "sort": [{"column": "month", "dir": "asc"}],
  "limit": 500
}
```

Supported operations:

- Filter: `eq`, `ne`, `gt`, `gte`, `lt`, `lte`, `in`, `contains`, `is_null`.
- Derive: `add`, `sub`, `mul`, `div` over columns or literals.
- Aggregate: `sum`, `mean`, `median`, `min`, `max`, `count`, `count_distinct`.
- Shape: `group_by`, `bin` (numeric width), `date_trunc` (`hour`, `day`, `week`, `month`, `year`), `sort`, `limit`.
- Maximum 20 operations, 64 columns, 500 output rows, 768 KiB input (the store cap), 10-second timeout.
- `source.attachment_id` must appear in an attachment part in the selected branch. The client checks before fetching; the snapshot route repeats the check server-side.

### 6.4 Worker

- `web/src/workers/data-worker.ts`, compiled by Vite as a same-origin module worker.
- The main thread fetches attachment bytes through the existing `GET /api/v1/attachments/{id}` route and transfers an `ArrayBuffer` to the worker. The worker does not fetch; its script response also sets `connect-src 'none'` as defense-in-depth.
- The worker parses CSV/TSV/JSON, applies the transform, and returns `{columns, rows, row_count, truncated, warnings}`. It does not render and does not touch the DOM.
- No `eval`, `new Function`, dynamic `import()` of model-provided code, or remote script. A future WebAssembly provider needs `'wasm-unsafe-eval'` on the **worker script response only**; the app shell stays unchanged.
- One worker instance, sequential requests, terminate-and-recreate on timeout or crash. The UI shows a bounded error and the surrounding answer stays readable.

### 6.5 Snapshots

A query chart's result is derived from an attachment that exports do not contain. To keep history and export honest, the client posts the computed result to:

```text
POST /api/v1/messages/{message_id}/widget-snapshots
```

Body: `widget_id`, `spec_sha256`, `columns`, `rows`, `row_count`, `truncated`. The server re-derives the widget id and spec hash from the stored message's chart fences, verifies the source attachment is referenced by the message's branch, and enforces the caps (256 KiB, 2,000 rows, 64 columns). A snapshot is derived data, never provider context and never indexed for search. The renderer prefers a snapshot; if it is missing, it recomputes from the attachment; if both are missing, it renders a table/text fallback.

Table: `message_widget_snapshots(message_id, widget_id, spec_sha256, columns_json, rows_json, row_count, truncated, computed_at_ms)` with a primary key on `(message_id, widget_id)`. The widget id is `chart-` plus the first 16 hex characters of `sha256(fence_index + ":" + raw_spec)`, matching the Rust derivation and stable across reloads.

### 6.6 Future execution providers

The stable seam is the transform spec, not the executor. A later provider may be:

1. **Pyodide / DuckDB-WASM** in the same worker, for richer analysis. Cost: Pyodide is roughly 6.4 MB; DuckDB-WASM is roughly 3–8 MB gzipped depending on build/extensions; both need `'wasm-unsafe-eval'` on the worker route.
2. **A sandboxed Python sidecar** for general code. Cost: per-platform runtime packaging, IPC, OS sandbox, and a new ADR.
3. **A JS REPL** in the worker, similar to Claude's original analysis tool. Cost: `eval`/`new Function` on the worker route and a much larger trust review.

None of these is authorized by ADR-0010. The model-facing spec and the renderer remain compatible.

## 7. Tier 3 — MCP Apps host

### 7.1 Components

```text
EggUI server (127.0.0.1:4173)                 Sandbox origin (127.0.0.1:4174)
┌─────────────────────────────┐              ┌──────────────────────────────┐
│ /api/v1/conversations/...   │              │ /sandbox.html (static)       │
│ /api/v1/plugins/...         │              │ /sandbox.js   (static)       │
│ hardened MCP client ────────┼── loopback ──▶ plugin MCP server             │
└──────────┬──────────────────┘              └──────────┬───────────────────┘
           │ same-origin fetch                          │ iframe (sandbox)
           ▼                                            ▼
     Svelte app  ────── postMessage ──────▶  proxy  ────── postMessage ──────▶ widget
                 AppBridge + PostMessageTransport          inner iframe (srcdoc)
```

- The **server** owns the MCP connection and is the only component that talks to a plugin.
- The **app** renders the proxy iframe, runs `AppBridge` with `null` MCP client, and proxies `tools/call` to the server.
- The **proxy** is a static, different-origin page. It validates the host, relays JSON-RPC, and creates the inner iframe.
- The **widget** is untrusted HTML/JS from the plugin. It has no app origin, cookies, storage, or network by default.

### 7.2 Plugin configuration

`plugins.toml` under the configured config directory, mode `0600`:

```toml
[[plugin]]
id = "local-weather"
name = "Local weather"
url = "http://127.0.0.1:8765/mcp"
enabled = true
```

- v1 accepts loopback `http` URLs only. URLs with user info, query strings, fragments, or non-loopback hosts are rejected. Redirects are disabled.
- No credentials in v1. If a later plugin needs a key, it is an environment-variable reference stored write-only, excluded from API responses, exports, logs, and screenshots.
- `plugins.toml` is separate from `providers.toml`; plugin configuration is not a provider credential.

### 7.3 Server API

All routes are same-origin and inherit the existing Host/Origin checks.

| Route | Purpose |
|---|---|
| `GET /api/v1/plugins` | List configured plugins, status, tool counts |
| `POST /api/v1/plugins` | Add a plugin and test the connection |
| `PATCH /api/v1/plugins/{id}` | Enable/disable or rename |
| `DELETE /api/v1/plugins/{id}` | Remove configuration |
| `POST /api/v1/plugins/{id}/test` | Reconnect and discover tools/resources |
| `GET /api/v1/plugins/{id}/tools` | Sanitized tool list with `_meta.ui` |
| `GET /api/v1/plugins/{id}/ui/{resource}` | Fetch one `ui://` resource as text, MIME-checked and capped |
| `POST /api/v1/plugins/{id}/call` | Proxy `tools/call` with the run/consent policy |
| `POST /api/v1/plugins/{id}/ui-session` | Create a short-lived sandbox session token and CSP descriptor |

The UI resource route returns `text/plain` to the app (the app needs the HTML string, not a navigable page). It sets `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`, and a 512 KiB cap.

### 7.4 Tool advertisement and caps

- A conversation has `model_plugins` (default off) and an enabled plugin set. With it off, no plugin tools are advertised for new runs. Historical widget parts still render read-only from an enabled plugin, or fall back if it is absent.
- Tool names are `plugin__<plugin_id>__<tool_name>`. Names and descriptions are capped and sanitized. Only tools visible to the model are advertised (`_meta.ui.visibility` includes `model`, or is absent, which defaults to model + app); app-only tools are never in the model's list.
- The run uses the shipped ADR-0005 adaptive Standard/Thorough provider-request budget and adds a cap of two plugin calls per run. A third plugin call, or a call after the provider budget, is a tool error and does not fail the run by itself. (The M004 plan's fixed four-provider-request budget predates M009–M011.)
- Tool `content` (text) is capped at 64 KiB and is the only part sent back to the model. `structuredContent` and `_meta` go to the widget only. This prevents UI-only data from bloating or manipulating the model context.
- A tool error is returned to the model as a tool message. A plugin connection failure does not fail ordinary chat.

### 7.5 Widget flow

1. The model calls a tool with `_meta.ui.resourceUri`.
2. The server executes the call, caps the result, and stores a `widget_ready` event with the input, `content_text`, `structuredContent`, `_meta`, and the resource metadata. `content_text` is the joined text blocks (64 KiB cap) used only for the fallback.
3. The server fetches and caches the `ui://` resource (MIME must be `text/html;profile=mcp-app`, 512 KiB cap). The HTML is stored in a short-lived in-memory cache, not in the database or export.
4. The client renders a widget placeholder, creates a sandbox session (`POST .../ui-session`), and embeds the proxy with `sandbox="allow-scripts allow-same-origin allow-forms"`.
5. The proxy reports ready. The app connects `AppBridge` to the proxy window and sends `sandbox-resource-ready` with the HTML, CSP, and permissions.
6. The proxy creates the inner iframe with `sandbox="allow-scripts"` (no `allow-same-origin` by default), writes the HTML with a meta CSP injected before any script, and validates the host origin.
7. The app sends `tool-input` and `tool-result`; the widget renders.
8. On teardown, the app sends `ui/resource-teardown` and removes the iframe.

The server caches the resource by `(plugin_id, uri, sha256)` for the session. The app origin never serves the HTML as a navigable document; the resource route returns it to the app as `text/plain`, and the proxy origin renders it only inside the sandboxed inner frame.

### 7.6 Sandbox proxy

The proxy is a separate loopback listener (default `127.0.0.1:<app-port + 1>`, configurable). It serves exactly:

- `GET /sandbox.html?session=<opaque>` — the proxy page (static shell plus a server-rendered session meta), with a `Content-Security-Policy` header built from the server-side session's CSP descriptor, not from arbitrary query text.
- `GET /sandbox.js` — a static same-origin script.
- `GET /healthz` — optional liveness.

It serves no app API, no SPA, no attachments, and no provider routes.

Proxy CSP (per widget, header-based):

```text
default-src 'none';
script-src 'self' 'unsafe-inline' <resourceDomains>;
style-src 'self' 'unsafe-inline' <resourceDomains>;
img-src 'self' data: <resourceDomains>;
font-src 'self' <resourceDomains>;
media-src 'self' data: <resourceDomains>;
connect-src 'none' <connectDomains>;
frame-src <frameDomains or 'none'>;
object-src 'none';
base-uri 'self';
form-action 'none';
frame-ancestors http://127.0.0.1:<app-port>
```

`'unsafe-inline'` is deliberate and scoped to the sandbox origin. It is what allows a plugin's bundled HTML/JS to run. It is not added to the app origin.

The Chromium Playwright suite verifies that the per-widget `frame-src` permits the inner `srcdoc` frame and that the hostile fixture cannot reach the app origin or the top window. Firefox and Safari were not run; this is a known limit. If a browser blocks the inner frame, use the reference host's no-`src` + `document.write` pattern inside the proxy and keep the opaque-origin requirement, or require a per-plugin `allow-same-origin` opt-in with a warning. Do not relax `frame-src` to `*`.

The proxy:

- Reads the expected host origin and CSP descriptor from the server-rendered session meta, not from a fetch and not from `document.referrer` (EggUI sends `Referrer-Policy: no-referrer`), and rejects any other sender. This keeps `connect-src 'none'` on the proxy and the widget.
- Rejects if `window.self === window.top`.
- Self-tests that `window.top.alert` throws; if not, it refuses to render.
- Relays only JSON-RPC messages between the host and the inner iframe. It never synthesizes requests.
- Intercepts `ui/notifications/sandbox-proxy-ready` and `sandbox-resource-ready`; it does not forward them to the widget.
- Validates host messages by `event.source === window.parent` plus the session's host origin. Validates inner messages by `event.source === inner.contentWindow`; the opaque inner origin reports `null`, so it is not an origin check.
- Has no cookies, no privileged endpoint, and no app data. A widget that escapes into the proxy origin still cannot reach the app.

Inner iframe default: `sandbox="allow-scripts"` with no `allow-same-origin`, `allow-forms`, `allow-popups`, `allow-modals`, `allow-top-navigation`, or `allow-downloads`. Because the inner origin is opaque, the proxy validates its messages by `event.source`, not `event.origin`. A plugin that needs `allow-same-origin` (some canvas/map libraries use `document.write`) is a per-plugin opt-in with a visible warning and a separate review. The default remains the opaque origin.

### 7.7 Consent

| Action | Consent |
|---|---|
| Add/enable a plugin | Explicit dialog listing URL, tools, CSP domains, and network access |
| Turn on `model_plugins` for a conversation | Per-conversation toggle; default off |
| Model calls a plugin tool | Covered by the conversation opt-in; no per-call dialog |
| Widget calls a tool | First call per conversation confirms name + arguments; destructive-looking tools always confirm |
| Widget sends `ui/message` | "Send to chat" confirmation with editable text |
| Widget opens a link | `http`/`https` only; opens in the system browser/new tab with `noopener noreferrer` |
| Widget updates model context | Rejected in v1. A later version may accept a visible, user-kept context chip. |

Denials return a JSON-RPC error to the widget. The app logs the tool name and decision, not the arguments or result.

## 8. Security model

| Threat | Mitigation |
|---|---|
| Model writes HTML/JS to escape the app | No model HTML path; only declarative specs rendered as Svelte text/SVG |
| Spec injection via labels, titles, table cells | Text nodes and attributes, never `{@html}`; length caps; URL scheme checks |
| Huge spec/data causes a freeze | Byte/row/series/node caps, 10 s worker timeout, segment-level failure |
| Chart renderer injects styles or evals | Hand-written SVG under `style-src 'self'`; no Vega-Lite expressions; no `'unsafe-inline'` on the app origin |
| Plugin HTML reads app DOM/cookies/storage | Separate origin, sandboxed iframe, no `allow-same-origin` by default |
| Plugin exfiltrates via fetch/img/WebSocket | Per-resource CSP; `connect-src 'none'` by default; undeclared origins blocked |
| Plugin calls arbitrary tools or the shell | Server-owned MCP client, tool namespacing, per-run caps, app-only visibility rules |
| Widget approves its own destructive action | Host consent; `destructiveHint` forces confirmation |
| Malicious local page embeds the proxy | Server-issued session token, host origin/source validation, `window.top` self-test, `frame-ancestors` |
| Message spoofing on `postMessage` | `event.source` in the transport; host messages also by `event.origin`; inner messages by source because the opaque origin is `null` |
| Data exfil from a chart | No network from declarative charts; attachment bytes stay local; snapshots are local |
| Secret leakage | No plugin/provider credentials in browser, events, exports, logs, or screenshots |

The application-shell CSP is unchanged except for `frame-src` on the proxy origin. `frame-ancestors 'none'` stays on the app origin.

## 9. Accessibility and interaction

- Charts: `figure`/`figcaption`, `role="img"` with a generated summary, keyboard-reachable data table, non-color series encoding, reduced-motion and forced-colors support.
- Widgets: native components use the existing tokens and Bits UI primitives where interaction needs focus management. Inputs have labels, help text, and error text. Buttons have 44px targets.
- Plugin iframes: a visible `title`, a loading state, a focus ring on the container, and a "Widget by <plugin>" label. The iframe is not an aggressive live region; status changes are announced once. Fullscreen is a CSS overlay with dialog semantics and Escape handling; it does not yet implement a complete focus trap.
- Actions: confirmations use the existing dialog primitive and focus trap. No widget can steal focus on load.
- Error states: a widget failure is scoped and dismissible; the surrounding answer and composer remain usable.
- Mobile: charts reflow to the container width; the data table is horizontally scrollable within its own region, not the page.

## 10. Persistence, export, search and context

| Data | Stored | Exported | Notes |
|---|---|---|---|
| Tier 1/2 fence | In `messages.content_json` text | Yes | Re-renders on import |
| Chart/widget snapshot | `message_widget_snapshots` | Yes | Derived data; no attachment bytes; format 4+ |
| Tier 3 `widget_ready` | `run_events` | Yes | Non-terminal event; format 5 |
| Tier 3 `widget` part | `messages.content_json` | Yes | Metadata + `structuredContent`; no HTML/credentials; format 5 |
| Plugin config | `plugins.toml` | No | Like provider config; 0600 |
| Widget HTML | In-memory cache | No | Fetched from the plugin at render time |
| Attachment bytes | Attachment store | No | Existing behavior |

- **Export format:** 5 when a `widget_ready` event or `widget` part exists, 4 when only `message_widget_snapshots` exist, and 3 otherwise. Import accepts formats 1–5. Below format 4, snapshots are rejected; below format 5, widget parts are dropped with a counted warning and widget events are dropped with a counted warning. A snapshot whose message is absent is dropped with a counted warning rather than failing the import. Plugin config, credentials, and widget HTML are never exported.
- **Search:** FTS strips `chart` fences to a title summary and removes `ui` fences; `widget` parts are ignored. A user searching for "revenue" finds the prose, not the JSON keys.
- **Context:** provider context summarizes widget fences and never includes `structuredContent`, `_meta`, or plugin HTML. The latest assistant turn keeps its fence up to 8 KiB so the model can revise it.
- **Copy:** visible text plus a chart/widget summary; "Copy data" and "Copy spec" are separate widget actions.
- **Import:** snapshots and widget metadata are validated and capped (snapshots: 256 KiB, 2,000 rows, 64 columns; widget parts/events: 256 KiB). A missing plugin renders the fallback; the message is not dropped.
- **Branching/regeneration:** a regenerated answer creates a new message with its own fences/parts. Old widgets remain on the old branch.

## 11. Failure, cancellation, restart and concurrency

| Situation | Behavior |
|---|---|
| Invalid chart/widget spec | Segment error card; run completes; raw spec in a disclosure |
| Transform parse/execute error | Chart error; surrounding text unaffected |
| Worker timeout/crash | Terminate, recreate, show bounded error; no page freeze |
| Attachment missing | Snapshot renders if present; otherwise a data-unavailable note |
| Plugin unreachable | Tool error to the model; run can still finish; widget not rendered |
| Plugin resource > cap or wrong MIME | Widget error; no HTML executed |
| Widget-initiated call denied | JSON-RPC error; widget shows its own error |
| Stop during a run | Existing cancel path; in-flight chart recompute is abandoned; widgets already emitted stay |
| Server restart mid-run | Existing `interrupted` semantics; `widget_ready` events before the crash replay; no plugin call is retried |
| Second send while active | Existing one-active-run rejection |
| Multiple charts | Up to 4; worker requests are serialized, rendering is independent |
| Plugin call budget exhausted | Tool error; the run may complete |

## 12. Standards and prior art

- MCP Apps specification, `2026-01-26`: <https://github.com/modelcontextprotocol/ext-apps/blob/main/specification/2026-01-26/apps.mdx>
- MCP Apps overview and host guidance: <https://modelcontextprotocol.io/extensions/apps/overview>
- MCP Apps launch and client support: <https://blog.modelcontextprotocol.io/posts/2026-01-26-mcp-apps/>
- `@modelcontextprotocol/ext-apps` (MIT): <https://github.com/modelcontextprotocol/ext-apps>
- OpenAI Apps SDK / ChatGPT UI guidance: <https://developers.openai.com/plugins/build/chatgpt-ui>
- OpenAI "15 lessons building ChatGPT Apps" (double-nested iframe, CSP domains): <https://developers.openai.com/blog/15-lessons-building-chatgpt-apps>
- A2UI v1.0: <https://a2ui.org/specification/v1.0-a2ui/>
- A2UI message reference: <https://a2ui.org/reference/messages/>
- json-render (alternative): <https://github.com/vercel-labs/json-render>
- OpenUI Lang (alternative): <https://www.openui.com/docs/openui-lang>
- Vega expression interpreter and CVE context: <https://vega.github.io/vega/usage/interpreter/>
- CSP inheritance for local schemes (CSP3 section 7.8): <https://www.w3.org/TR/CSP3/>
- CSP in workers: <https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy#csp_in_workers>
- `wasm-unsafe-eval`: <https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy/script-src>
- Pyodide size/startup: <https://pyodide.org/en/stable/project/roadmap.html>
- DuckDB-WASM size: <https://www.npmjs.com/package/@duckdb/duckdb-wasm>
