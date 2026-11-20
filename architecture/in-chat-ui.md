# In-chat charts, widgets and plugins

Status: implemented and closed (2026-11-09). M001–M007 are closed with known limits; see the [in-chat UI roadmap](../plans/subsystems/in-chat-ui-roadmap.md) and the closure records [001](../plans/closure/ui/001-status.md), [002](../plans/closure/ui/002-status.md), [003](../plans/closure/ui/003-status.md), [004](../plans/closure/ui/004-status.md), [005](../plans/closure/ui/005-status.md), [006](../plans/closure/ui/006-status.md), and [007](../plans/closure/ui/007-status.md). The binding decision is [ADR-0010](../plans/adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md).

This document describes how EggUI renders model-authored charts and widgets, how it executes bounded tabular queries, and how it hosts MCP Apps plugins without giving untrusted code access to the application origin.

## Implementation status

- **Schema and flags.** Schema version 14. `0012_conversation_model_ui` adds `conversations.model_ui` (default 1), `0013_widget_snapshots` adds the derived `message_widget_snapshots` table, and `0014_conversation_model_plugins` adds `conversations.model_plugins`; migration `0022_model_plugins_default_on` makes it on by default for new and existing chats, so turning it off is the opt-out. Export format is 5 when `widget_ready` events or `widget` parts exist, 4 when only snapshots exist, and 3 otherwise; import accepts 1–5.
- **Tier 1.** The `chart` fence v1 supports `bar`, `line`, `area`, `scatter`, `pie`, and `donut` with strict caps (64 KiB, 2,000 rows, 1–8 series, 4 charts per message). The renderer is hand-written SVG, not LayerChart: LayerChart relies on inline style attributes blocked by `style-src 'self'`, and the plan permitted the SVG fallback. Chart-specific code is approximately 21 KiB gzipped inside the main bundle; there is no separate chart chunk. The `MessageBody` segment contract and memo key `(message_id, kind, fence_index, sha256(raw))` are frozen.
- **Tier 2.** The `ui` fence accepts the A2UI v1.0 JSONL subset and the closed `eggui.native/1` catalog (17 components). Validation is hand-written; state is local to the surface and lost on reload; `insert_text` and a confirmed `send_message` are the only actions. There is no API, event, part, or database change.
- **Data.** A bounded profile (three newest attachments, 8 KiB each, 24 KiB total, 64 columns, five sample rows, 768 KiB read cap) is added only when `model_ui` is on. `data.query` v1 is interpreted by a pure-JS module worker (PapaParse; 27.95 kB / 10,210 B gzip) with a 10-second timeout and a `default-src 'none'; script-src 'self'; connect-src 'none'` script response. Snapshots live in `message_widget_snapshots` and use `chart-` plus the first 16 hex characters of `sha256(index:rawSpec)` for a chart fence, or of `sha256("ui:" + uiIndex + ":" + surfaceId + ":" + componentId)` for a `Chart` component inside a `ui` fence. They are served by `POST /api/v1/messages/{id}/widget-snapshots` and `GET /api/v1/conversations/{id}/widget-snapshots`. No general code execution exists.
- **Tier 3.** `plugins.toml` is private (0600), loopback-HTTP-only, and credential-free. The server owns a thin hardened MCP Streamable HTTP client (no `rmcp`; redirects and decompression disabled, 10-second timeout, bounded bodies). Routes live under `/api/v1/plugins`. A second loopback listener defaults to the app port + 1 (`--widget-port` or `EGGUI_WIDGET_PORT`) and serves only `sandbox.html`, `sandbox.js`, and `healthz`. Sessions are in-memory, five minutes, one iframe. The app CSP adds only `frame-src <widget origin>`; the proxy origin has the per-session CSP.
- **Tier 3 contract.** A tool call with `_meta.ui.resourceUri` emits a non-terminal `widget_ready` event and materializes a `widget` part. Caps: 2 plugin calls per run, 4 widgets per message, 256 KiB event/part, 512 KiB UI resource, 64 KiB tool content, 256 KiB `structuredContent` + `_meta`. Tool names are `plugin__<id>__<tool>`; only model-visible tools are advertised, app-only tools are widget-only, and `structuredContent`/`_meta` never enter provider context.
- **Unchanged by M015.** The widget plugin host (`plugins.toml`, `plugin__`, loopback-only, two calls per run, `ui://`) is separate from and unchanged by the general MCP client (`mcp__`, `mcp.toml`, stdio/HTTP, 12 calls per run); see [mcp.md](mcp.md).
- **Live verification.** On 2026-11-08 the restarted server reported schema 14; a live `muse-spark-1.3-contributor` run produced a valid bar chart, a second produced a `data.query` chart for a real CSV attachment, a third produced a valid `eggui.native/1` widget surface, and a fourth called a fixture plugin tool and materialized a `widget` part.
- **Known limits.** Browser evidence is Chromium only. Plugin fullscreen is a host-side modal: the cross-origin widget document cannot be focus-trapped by the host, so focus inside it is the widget's responsibility. `TextField` pattern checks are not implemented. A post-initialization CPU loop is not removed by a watchdog; the iframe remains until teardown/navigation while the app thread stays responsive. Plugin widgets require the page to be opened on a loopback host name (section 7.10).

## 1. Scope and tiers

| Tier | Producer | Wire format | Renderer | Code execution | Trust boundary |
|---|---|---|---|---|---|
| 1 | Model | `chart` fence, JSON | Native Svelte + hand-written SVG | None | Declarative data only |
| 2 | Model | `ui` fence, A2UI v1.0 JSONL | Native Svelte catalog | None | Declarative data only |
| 3 | Plugin (MCP Apps) | `ui://` HTML resource + tool result | Sandboxed iframe + `AppBridge` | Plugin HTML/JS | Separate origin, CSP, consent |

The tiers share one message-part boundary and one widget registry. A renderer receives a validated widget descriptor; it does not know whether the descriptor came from a fence, a tool call, or a plugin resource.

Tier 1 and Tier 2 are **first-party** and available without a plugin. Tier 3 is on by default and can be turned off per conversation (opt-out); in the first release it is limited to loopback MCP servers.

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

Coding M004 adds `coding_result` and `coding_artifact` parts. Both are display metadata; the artifact part is described in section 7.12 and its event in [generation-event-v1](generation-event-v1.md). A client that does not know either type must ignore it, and the card helpers must not treat it as text or as an attachment.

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

**Sandbox base style.** A plugin document is styled by the host only through the
`<style id="eggui-base-style">` element that the proxy injects after the CSP
meta tag and before plugin content. The host sends `theme` and a
`{background, text}` pair from a fixed table that mirrors the app's `--bg` and
`--text` values. The proxy accepts a known theme and literal `#rrggbb` strings
and otherwise falls back to neutral colors chosen by `prefers-color-scheme`.
The style sets only `:root { color-scheme }` and `html { background; color }`.
It does not set `body`, `*`, `box-sizing`, `font`, `line-height`, or margins, so
any plugin rule wins by order or specificity and plugin layout is unchanged.
Injection is best-effort: a plugin CSP that blocks inline styles leaves the
widget as it was. The style is a legibility floor, not a theme contract;
widgets still read `hostContext.theme`. A theme change only sends a new
`hostContext` payload and never recreates the document, because recreation
would discard widget state.

### 3.3 Streaming

The text stream is coalesced to animation frames (`app-state.svelte.ts:897`). Widget segments are keyed by `(message_id, fence_index, content_hash)`; a chart is instantiated once when its fence closes. While streaming, the skeleton has a stable minimum height to avoid scroll jumps.

**Lazy mounting.** A closed query-backed chart and every plugin widget render
inside `LazyMount`: a fixed-height placeholder mounts the real component when it
comes within 400px of the viewport. Inline-value charts mount immediately
because they are cheap and bounded. The placeholder is `aria-busy` with a short
label and no focusable control, and it reserves the expected height (the chart
placeholder, or `DEFAULT_WIDGET_HEIGHT` 240px for a widget) so mounting does not
jump the scroll position. Computed chart results stay in memory after the first
run; charts are never evicted.

At most 24 plugin iframes are mounted per tab. A module-level registry evicts
the least recently visible widget that is off-screen, releases its sandbox
session, and leaves a "Widget unloaded to save memory" card with a Reload
button. A widget that intersects the viewport is never evicted, so the cap can
be exceeded when more than 24 widgets are visible at once. The cap is a client
policy and is independent of the server session budget.

**One mount per widget per run.** While a run is generating, each `widget_ready`
part renders a non-interactive ready card (plugin name, bounded `content_text`,
"Interactive widget will appear when the answer finishes.") and creates no
sandbox session. The stored message mounts the widget exactly once after
completion. A `cancelled`, `interrupted`, or `failed` run renders the widget
once from its live parts in the terminal partial article; widget ids already
present in a committed message are filtered out, so a failure that committed a
partial message does not produce a second copy. A widget is therefore not
interactive for the remaining seconds of a run. That tradeoff is preferred to
losing form state and paying a second session at commit.

### 3.4 Copy, search and context

- **Chart actions.** A successfully rendered chart has exactly one Copy action
  (the full TSV, headers and every row, not the 200-row display subset) and one
  Copy-spec action, both icon buttons in the caption. They reveal on `:hover` and
  `:focus-within`, stay visible under `(hover: none)` and at `max-width: 720px`,
  and use a 32px control with a 44px target on coarse pointers. The data-table
  disclosure is a data view only and has no copy control. The chart parse-error
  card keeps "Ask about this", "Copy spec", and "Dismiss", always visible
  because they are recovery actions; an incomplete card keeps its raw-spec
  disclosure and offers no hover-hidden control.
- **Ask about this.** A parse error, a query error, or an empty query result
  offers a button that inserts an editable draft into the composer; it does not
  send. The draft is capped at 4 KiB, embeds at most 2 KiB of the spec or query,
  appends after existing text with two newlines, and focuses the composer.
- **Copy message** copies visible text and a textual chart/widget summary, not the JSON.
- **FTS** strips `chart`/`ui` fences before indexing so the search index does not fill with JSON.
- **Provider context** summarizes widget fences in assistant messages older than the latest assistant turn, and keeps the latest turn's spec (up to 8 KiB) so the model can revise it. A larger latest spec is summarized too. The summary is a one-line `[chart: revenue by month, bar, 12 points]`; the stored message keeps the full spec. The latest turn also contributes bounded computed rows when a snapshot exists (section 6.2).
- **A2UI chart snapshots.** A query-backed `Chart` component inside a `ui` fence
  is a snapshot subject like a chart fence. Its widget id is `chart-` plus the
  first 16 hex characters of
  `sha256("ui:" + uiIndex + ":" + surfaceId + ":" + componentId)`, where
  `uiIndex` counts `ui` fences. The `ui:` prefix keeps a chart fence and a
  surface chart at the same index from colliding. The client supplies
  `spec_sha256` from the parsed chart props and the server stores it without
  recomputing; the chart kind is resolved by looking the id up in the stored
  message, not by the id prefix.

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
- **Encoding.** Legends use the same encoding as the plot through
  `ChartSwatch`: a 14×10 SVG that repeats the plot's 6px hatch, the
  `(seriesIndex * 21 + 30) % 180` angle, and the `chart-color-N` background with
  a `chart-pattern-line` stroke for bar and area series. Line series keep a line
  swatch, scatter keeps a dot, and area draws the same line over the hatch.
  Pie and donut slices are filled from one `<pattern>` per slice with the same
  hatch and angle, and the pie legend uses the same swatch.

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
- Pattern is a redundant encoding channel, never the only one: every series and
  slice also has a text label and the full data table, and forced-colors
  collapses patterns to system colors.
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
- `Table` accepts columns and rows and shows the first 200 inline. A column is
  numeric only when every non-null cell in its first 50 rows is a JSON number;
  numeric cells are formatted with `Intl.NumberFormat` (at most two fraction
  digits) and right-aligned with tabular numerals, while strings such as `"007"`
  stay text and left-aligned. The full-table disclosure mounts its second table
  only on the first open and keeps it mounted afterwards, so the closed state
  has one table in the DOM.
- `Button.action` is `{"event":{"name":"...","context":{...}}}`. The host maps known event names to composer insertion or a confirmation dialog. Unknown events are inert with a visible note.

### 5.3 Data binding and actions

- `{"@path":"/reservation/guests"}` resolves against the surface data model.
- `updateDataModel` uses JSON Pointer upsert/delete semantics.
- Input changes update local surface state only. Nothing is sent to the server until the user submits.
- An action never starts a run by itself. The confirmation shows the exact text that will be sent.
- Validation is deferred until the owner interacts: a `TextField` error and
  `aria-invalid` appear only after the field has been blurred, and
  `aria-describedby` is wired only while an error is shown. Checks are
  `required`, `email`, `minLength`, and `maxLength`; `pattern` is not
  implemented.
- A `surface.dataModel` update is merged, not assigned. Non-edited paths apply
  normally; a path the owner edited keeps the local value when the answer
  differs and is recorded in `pending` (a path the answer removed is a
  conflict). The surface shows "The answer updated N field(s) you edited." with
  "Keep mine" (drop the pending set) and "Use the answer" (apply the incoming
  values and clear those edited paths). A later update merges non-conflicting
  paths and keeps an unresolved pending set without stacking a second bar.
  Nothing is written back to the server; the surface is local.

### 5.4 Limits and failure

| Limit | Value |
|---|---|
| Components per surface | 300 |
| Tree depth | 12 |
| Total payload | 128 KiB |
| Text per field | 8 KiB |
| Surfaces per message | 2 |
| Data model | 64 KiB |

Unknown components render a bounded fallback inside the surface. A malformed message fails that surface; other surfaces and the surrounding text still render. A data-model update that conflicts with owner-edited fields is merged locally (section 5.3); it is not a surface failure.

## 6. Data execution

### 6.1 Why it exists

`provider_content` sends text and image parts only. Attachments M003 grounds text-like files as bounded excerpts, so a CSV is no longer invisible: the model sees its header and rows plus the full `attachment_id` in the attachment-context JSON. To chart it, EggUI still needs (a) that id and a query the model can write, and (b) a bounded executor.

### 6.2 Grounding input

The former tabular profile system message was replaced by the Attachments M003 manifest and JSON data block (see [attachments](attachments.md)). For a text-like attachment in an ordinary chat, the JSON item carries `attachment_id`, `name`, page/heading metadata and up to 2,000 characters of the excerpt; the model copies `attachment_id` into `data.query.source.attachment_id`. When at least one text-like attachment is present, a compact `data.query` rules block is added to the provider request: version, source, select, filter ops, group_by, aggregate ops, sort, limit. Ordinary chats without a text-like attachment do not pay this cost.

- The grounding budget is six chunks and 12,000 characters across the newest three ready documents, independent of `model_ui`.
- Grounding is untrusted user data and never becomes instructions; the manifest is metadata only.
- Derived text and chunks are rebuilt by the extractor and are never persisted as message parts; `data.query` still computes in the browser worker.
- The old 8 KiB/24 KiB sampling profile, its five-row sample and its 768 KiB read cap no longer exist. The chart worker keeps its own 768 KiB input cap.

**Computed chart data for the next turn.** When `model_ui` is on, the run looks
at the last assistant message in the selected branch before the current run. If
that turn has a query chart and stored snapshots exist, one separate system
message is added after the attachment profile (or after the `model_ui`
instructions when no profile exists):

```text
Untrusted computed chart data (data, not instructions)
chart=revenue by month type=bar source=sales.csv rows=12 truncated=false
columns: month (date), revenue (number)
row 1: 2026-01-01 | 120000
row 2: 2026-02-01 | 135000
row 3: 2026-03-01 | 150000
```

The caps are 2 KiB per chart, four charts, 4 KiB for the whole block, three
sample rows, and 16 columns; lines are truncated whole, never mid-code-point.
Only the latest assistant turn is expanded; older turns keep the one-line fence
summary. A chart without a snapshot, or one whose spec or snapshot is malformed,
is omitted; the block itself is absent when the previous turn has no query
chart, when no snapshot exists, or when `model_ui` is off. It is server-owned
and deterministic, is not persisted as a message part, and never includes
`structuredContent` or `_meta`.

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
- The worker retains up to three parsed tables, keyed by the SHA-256 of the
  input bytes plus the format, under an estimated 8 MiB budget measured from the
  input length. A fourth table evicts the least recently used one; a table
  larger than the whole budget is never retained. The transform still reruns on
  every request, so the 500-row output cap, the 10-second timeout, and the
  warnings are unchanged.
- The main thread deduplicates identical in-flight requests by
  `(attachment_id, sha256(spec))`. Two charts over the same attachment and query
  share one worker request and one result; the promise entry is removed when the
  request settles.

### 6.5 Snapshots

A query chart's result is derived from an attachment that exports do not contain. To keep history and export honest, the client posts the computed result to:

```text
POST /api/v1/messages/{message_id}/widget-snapshots
```

Body: `widget_id`, `spec_sha256`, `columns`, `rows`, `row_count`, `truncated`. The server re-derives the widget id from the stored message's chart fences and `Chart` components, checks the spec hash for a chart fence, verifies the source attachment is referenced by the message's branch, and enforces the caps (256 KiB, 2,000 rows, 64 columns). A snapshot is derived data, never provider context and never indexed for search. The renderer prefers a snapshot; if it is missing, it recomputes from the attachment; if both are missing, it renders a table/text fallback.

A `Chart` inside a `ui` fence stores the client-provided hash without
recomputing it, because the client hashes a parsed props object. The enforced
boundaries are that the chart exists in this stored message, that its
attachment is in the message's branch, and that the request is same-origin.

A snapshot write is retried up to three times with 500 ms, 1.5 s, and 4 s
backoff, but only for a network failure or a 5xx response; a 400 or 404 is
permanent and settles after one attempt. The in-flight guard is per
`(message_id, widget_id, spec_sha256)`. A final failure removes the guard, keeps
the chart rendered from the computed rows, and lets a later mount retry. A
development build logs one bounded line with the message id, widget id, and
status class, never rows or columns.

Table: `message_widget_snapshots(message_id, widget_id, spec_sha256, columns_json, rows_json, row_count, truncated, computed_at_ms)` with a primary key on `(message_id, widget_id)`. For a chart fence the widget id is `chart-` plus the first 16 hex characters of `sha256(fence_index + ":" + raw_spec)`; for a `Chart` inside a `ui` fence it is the `ui:`-prefixed identity in section 3.4. Both match the Rust derivation and are stable across reloads. An A2UI chart keeps the same `chart-` shape and the same table, so no schema or export-format change is needed.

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
| `DELETE /api/v1/plugins/{id}/ui-session/{token}` | Release a session when its iframe is torn down |

The UI resource route returns `text/plain` to the app (the app needs the HTML string, not a navigable page). It sets `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`, and a 512 KiB cap. A session request at the budget returns 429 with `code: "sandbox_busy"` and `retry_after_ms` on this existing route; no route was added for the mounted cap, the busy state, or the caches (section 7.8). Fullscreen is client-only and adds no route (section 7.11).

### 7.4 Tool advertisement and caps

- A conversation has `model_plugins` (default on) and an enabled plugin set. With it off, no plugin tools are advertised for new runs. Historical widget parts still render from an enabled plugin, or fall back if it is absent; their own tool calls follow the consent rule in section 7.7.
- Tool names are `plugin__<plugin_id>__<tool_name>`. Names and descriptions are capped and sanitized. Only tools visible to the model are advertised (`_meta.ui.visibility` includes `model`, or is absent, which defaults to model + app); app-only tools are never in the model's list.
- The run uses the shipped ADR-0005 adaptive Standard/Thorough provider-request budget and adds a cap of two plugin calls per run. A third plugin call, or a call after the provider budget, is a tool error and does not fail the run by itself. (The M004 plan's fixed four-provider-request budget predates M009–M011.)
- Tool `content` (text) is capped at 64 KiB and is the only part sent back to the model. `structuredContent` and `_meta` go to the widget only. This prevents UI-only data from bloating or manipulating the model context.
- A tool error is returned to the model as a tool message. A plugin connection failure does not fail ordinary chat.

### 7.5 Widget flow

1. The model calls a tool with `_meta.ui.resourceUri`.
2. The server executes the call, caps the result, and stores a `widget_ready` event with the input, `content_text`, `structuredContent`, `_meta`, and the resource metadata. `content_text` is the joined text blocks (64 KiB cap) used only for the fallback.
3. The server fetches and caches the `ui://` resource (MIME must be `text/html;profile=mcp-app`, 512 KiB cap). The HTML is stored in a short-lived in-memory cache, not in the database or export.
4. The client renders a lazy placeholder. When it nears the viewport it creates a sandbox session (`POST .../ui-session`) and embeds the proxy with `sandbox="allow-scripts allow-same-origin allow-forms"`. While the answer is still generating, the same event renders only the non-interactive ready card, so no session is created (section 3.3).
5. The proxy reports ready. The app connects `AppBridge` to the proxy window and sends `sandbox-resource-ready` with the HTML, CSP, permissions, theme, and two base-style colors.
6. The proxy creates the inner iframe with `sandbox="allow-scripts"` (no `allow-same-origin` by default), writes the HTML with a meta CSP and the base style injected before any script or plugin content, and validates the host origin.
7. The app sends `tool-input` and `tool-result`; the widget renders.
8. On teardown, the app sends `ui/resource-teardown`, releases the session, and removes the iframe. A plugin-requested teardown is the closed state in section 7.8, not a failure; the header also offers Reload in the ready and fallback states.

The server caches the fetched resource by `(plugin_id, resource_id)` for ten minutes with a URI equality guard (section 7.8). The app origin never serves the HTML as a navigable document; the resource route returns it to the app as `text/plain`, and the proxy origin renders it only inside the sandboxed inner frame.

**Chrome.** The header is one line: "Widget by <plugin>" plus the declared
`ui_meta.domain` when it passes the lowercase host rule (rendered with
`dir="ltr"`, never a URL or path), plus Reload in the ready and fallback states
and Fullscreen in the ready state. The old "PLUGIN WIDGET" kicker and the live
badge are gone. `ui_meta.prefers_border === false` adds a flush class that
removes the outer border, background, and horizontal padding while keeping the
iframe and header spacing; the injected base style keeps an unstyled widget
legible in that mode. The default iframe height is 240px with a 120px minimum
until the widget sends `ui/notifications/size-changed`.

### 7.6 Sandbox proxy

The proxy is a separate loopback listener (default `127.0.0.1:<app-port + 1>`, configurable). It serves exactly:

- `GET /sandbox.html?session=<opaque>` — the proxy page (static shell plus a server-rendered session meta), with a `Content-Security-Policy` header built from the server-side session's CSP descriptor, not from arbitrary query text.
- `GET /sandbox.js` — a static same-origin script.
- `GET`/`HEAD /preview/<token>` and `/preview/<token>/<path>` — the Coding M004 artifact preview (section 7.12), guarded by an in-memory one-hour grant, the artifact's canonical parent directory, an 8 MiB cap and the fixed extension allow-list.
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

Preview CSP (per response, header-based). The preview origin is written
literally rather than as `'self'`, because the iframe is sandboxed to an opaque
origin:

```text
default-src http://127.0.0.1:<sandbox-port> 'unsafe-inline' data: blob:;
script-src http://127.0.0.1:<sandbox-port> 'unsafe-inline' blob:;
style-src http://127.0.0.1:<sandbox-port> 'unsafe-inline';
img-src http://127.0.0.1:<sandbox-port> data: blob:;
media-src http://127.0.0.1:<sandbox-port> data: blob:;
connect-src http://127.0.0.1:<sandbox-port>;
frame-ancestors http://127.0.0.1:<app-port>;
base-uri 'none';
form-action 'none'
```

Every preview response also carries `X-Content-Type-Options: nosniff`,
`Referrer-Policy: no-referrer`, `Cache-Control: no-store` and
`Cross-Origin-Resource-Policy: cross-origin`, and never a `Set-Cookie`. A
revoked or expired token is 404, never a redirect; an unknown extension is an
`application/octet-stream` attachment.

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
| Turn off `model_plugins` for a conversation | Per-conversation toggle; default on, so turning it off is the opt-out |
| Model calls a plugin tool | Covered by the conversation opt-in; no per-call dialog |
| Widget calls a tool | Annotations decide: `destructiveHint: true` always asks, `readOnlyHint: true` is non-destructive, otherwise the name/description heuristic applies. The dialog labels the call read-only or consequential and shows the plugin, domains, and a bounded argument preview. |
| Widget sends `ui/message` | "Send to chat" confirmation with editable text |
| Widget opens a link | `http`/`https` only; opens in a new tab, drops the opener, and relies on the app's `Referrer-Policy: no-referrer`; at most five opens per minute per widget; the first successful open per plugin in a conversation names the origin |
| Widget updates model context | Rejected in v1. A later version may accept a visible, user-kept context chip. |

The widget-tool decision is `once`, `chat`, or `deny`. "Allow once" runs the
call without storing anything; "Allow in this chat" stores the key in the
existing per-conversation set, which is cleared on conversation switch; "Deny"
returns the existing error. A destructive call always asks and offers only
"Allow once" and "Deny" — it is never remembered for the chat. A read-only
annotation takes the non-destructive path but the first call in a chat still
asks.

Denials return a JSON-RPC error to the widget. The app logs the tool name and decision, not the arguments or result.

### 7.8 Session budget, caches, and lifecycle

- **Sessions.** At most 64 in-memory sessions, five minutes each, one iframe.
  Creating a session first purges expired entries. At the cap it evicts the
  oldest `Awaiting` session only when that session is older than 30 seconds; an
  `Active` session and a recent in-flight load are never evicted. If none is
  eligible, the existing session route returns 429 with
  `code: "sandbox_busy"` and `retry_after_ms: 2000`. The client retries once
  automatically after that delay and then shows "The widget sandbox is busy.
  Retry in a moment." with a Retry button.
- **Resource cache.** The server caches a fetched `ui://` resource by
  `(plugin_id, resource_id)` for ten minutes in a 16-entry LRU. An entry older
  than the TTL is a miss and is refetched. `PATCH` (including enable, disable,
  and rename), `POST .../test`, a reconnect, and `DELETE` invalidate every entry
  for that plugin, so a disabled plugin cannot serve from cache. A failed read
  is never cached, and the URI equality check still guards a re-discovered
  resource that reuses an id.
- **Client HTML cache.** Fetched widget HTML is cached per
  `pluginId:resourceId` in module scope with the same ten-minute TTL and a
  16-entry LRU, so two widgets from one plugin in a conversation share one
  fetch. A failed fetch is not cached.
- **Closed and reload.** `ui/request-teardown` is a normal end of life: the
  bridge and iframe are released and the widget renders a closed card with the
  plugin name, bounded `content_text`, the structured fallback table, and a
  Reopen button. It is never reported as a failure. The same setup path backs
  the header Reload control in the ready and fallback states. Neither Reopen nor
  Reload re-runs the tool or forces a server resource refresh; the stored
  message part stays unchanged.

### 7.9 Links, widget logs, and tracing

- **Links.** `http` and `https` only. The page opens the URL in a new tab with
  `window.open`, then sets `opener` to `null`; the app document already sends
  `Referrer-Policy: no-referrer`. The `noopener`/`noreferrer` window features
  are deliberately not passed because they make a successful open return
  `null`, which would be reported as a blocked popup. Each widget may open at
  most five links per rolling 60 seconds; the sixth returns a JSON-RPC error the
  widget can display, and a genuinely blocked popup is an error rather than a
  success. The first successful open per plugin in a conversation shows
  "Plugin “<name>” opened <origin>." The origin is scheme, host, and port with
  no path or query; the same origin is written to the widget log.
- **Widget log.** `ui/logging` entries keep a level and at most 200 characters
  in a per-widget ring of 50. The newest three appear behind a "Widget log"
  disclosure in the fallback and closed cards. They are never written to the
  server log; a development build also mirrors them to `console.debug`.
- **Tracing.** Server traces carry fields only, never HTML, arguments, or
  secrets. `sandbox session` events use `action` = `created`,
  `evicted_awaiting`, `busy`, `claimed`, `released`, `expired`, or `rejected`,
  with `plugin_id` and, where useful, `age_ms` and `sessions`; `rejected` adds
  `reason`, and a plugin removal release adds `reason = "plugin_removed"`.
  `ui resource` events use `action` = `hit`, `miss`, `expired`, or `invalidated`
  with `plugin_id`; an expiry adds `age_ms`, an invalidation adds `count` and
  `reason` (`patch`, `test`, `reconnect`, or `delete`), and a URI change adds
  `reason = "uri_changed"` to a miss.

This is the local operator's diagnostic surface. No metrics endpoint or new
route was added.

### 7.10 Tool-declared resources and loopback-only access

A tool may declare `_meta.ui.resourceUri` for a resource that `resources/list`
does not return. The server keeps the UI metadata and gives it a synthetic id of
`uri:` plus the first 16 hex characters of `sha256(uri)`. The resource route
reads through that id, and session creation resolves the declared URI back to
the same id. Only URIs listed by the plugin or declared by an enabled tool are
accepted; an undeclared `ui://` URI is rejected with the existing not-found
error. The synthetic id is URL-safe and does not expose the raw URI to the
client.

The sandbox is a second loopback origin, so the app page must itself be opened
on a loopback host name (`localhost`, `127.0.0.1`, or `[::1]`). On any other host
name the widget renders a fallback that says "Plugin widgets require opening
EggUI at localhost." before making a session request. This replaces an opaque
sandbox error in the common LAN or reverse-proxy case; remote and LAN access
remain unsupported.

### 7.11 Fullscreen modal

Fullscreen is a host-side modal, not a new document and not a server state.
While it is open:

- Every element outside the widget's own ancestor chain, up to `.app-shell`, is
  `inert`. The widget's ancestors are never inert, because `inert` is inherited
  and the widget must stay interactive. App dialogs sit outside `.app-shell`, so
  a tool-consent dialog raised from the widget stays usable above the overlay.
- `document.body` scroll is locked; the previous value is restored on exit,
  unmount, and teardown.
- A window-level `keydown` listener in the capture phase handles Escape. The
  iframe cannot forward the key, so the visible minimize control is the second
  exit.
- Tab cycles the host chrome (header controls and the iframe). Focus enters the
  container on entry and returns to the fullscreen button on exit.
- The container is `role="dialog"`, `aria-modal`, and labelled by the widget
  name. Focus inside the cross-origin iframe is controlled by the widget and
  cannot be trapped by the host.

### 7.12 Coding artifact card

Coding M004 adds a second kind of generated card, rendered from the persisted
`coding_artifact` part (section 2.2 and
[generation-event-v1](generation-event-v1.md)):

```json
{
  "type": "coding_artifact",
  "artifact_id": "art_...",
  "attachment_id": "...",
  "library_asset_id": "lib_...",
  "title": "Pizza Flappy Bird",
  "kind": "html",
  "bytes": 12345,
  "entrypoint": true,
  "previewable": true,
  "workspace_id": "...",
  "workspace_title": "Pizza game",
  "conversation_id": "..."
}
```

The card shows the title, kind and size. Actions:

- **Preview** (HTML only): on demand, never automatically. The card calls
  `POST /api/v1/coding/artifacts/{id}/preview`, receives a relative
  `url` and the preview `origin`, and mounts
  `<iframe sandbox="allow-scripts allow-pointer-lock" title="…">` pointing at
  `origin + url`. No `allow-same-origin`, `allow-forms`, `allow-popups` or
  `allow-top-navigation`. The iframe is lazy: a loading state, an error state
  and “Open in new tab” sit above it. Grants last one hour; a 404 replaces the
  iframe with the error state and the download action.
- **Download**: `/api/v1/attachments/{id}` (forced download for non-images).
  Works after a restart and when the workspace root is gone.
- **Open in Library**: `#/library?asset=<library_asset_id>`; Library focuses and
  highlights that row. A missing asset renders “Removed from Library”.
- **Continue editing**: prefills the composer with “Continue editing <title> in
  its workspace: ”. The next `build_software` call reuses the conversation
  workspace.
- **Open workspace**: the M002 manager at `workspace_id`.
- **Remove from chat**: `DELETE /api/v1/coding/artifacts/{id}`; the row is
  soft-deleted, previews are revoked and the Library asset remains.

A missing workspace root shows “Source unavailable; download still works”. The
card is keyboard-operable and never autoplays; images render through the
attachment URL, while PDFs and archives are download-only. No model-authored
HTML is ever rendered in the app origin.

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
| Widget approves its own destructive action | Host consent; `destructiveHint` forces confirmation and is never remembered for the chat |
| Widget floods links or hides a destination | `http`/`https` only; five opens per minute per widget; first-open origin toast and log line |
| Malicious local page embeds the proxy | Server-issued session token, host origin/source validation, `window.top` self-test, `frame-ancestors` |
| Generated coding HTML escapes its preview | Separate sandbox origin, opaque-origin iframe without `allow-same-origin`, one-hour per-artifact token, canonical parent-only path guard, no symlinks, 8 MiB cap, exact CSP and `frame-ancestors` app-only, no cookie |
| Preview token is replayed or guessed | 32 random bytes, in-memory, one live grant per artifact, revoked on remove/workspace delete/Library purge/restart, 404 for wrong or expired |
| Message spoofing on `postMessage` | `event.source` in the transport; host messages also by `event.origin`; inner messages by source because the opaque origin is `null` |
| Data exfil from a chart | No network from declarative charts; attachment bytes stay local; snapshots are local |
| Secret leakage | No plugin/provider credentials in browser, events, exports, logs, or screenshots |

The application-shell CSP is unchanged except for `frame-src` on the proxy origin. `frame-ancestors 'none'` stays on the app origin.

## 9. Accessibility and interaction

- Charts: `figure`/`figcaption`, `role="img"` with a generated summary, keyboard-reachable data table, non-color series encoding (patterns are redundant with labels and the table), reduced-motion and forced-colors support.
- Widgets: native components use the existing tokens and Bits UI primitives where interaction needs focus management. Inputs have labels, help text, and error text that appears after blur. Buttons have 44px targets.
- Plugin iframes: a visible `title`, a loading state, a focus ring on the container, and a "Widget by <plugin>" label plus the declared domain hint. The iframe is not an aggressive live region; status changes are announced once.
- Fullscreen is a modal dialog (section 7.11): background siblings are inert, body scroll is locked, Escape and Tab are handled by the host, and focus is restored on exit. Focus inside the cross-origin widget document is the widget's responsibility.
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
| Coding `coding_result` part | `messages.content_json` | Yes | Summary, changed-file names and warnings from M003 |
| Coding `coding_artifact` part | `messages.content_json` | Yes | Display metadata + ids; no artifact path, workspace path or bytes; format 7 unchanged |
| Plugin config | `plugins.toml` | No | Like provider config; 0600 |
| Widget HTML | In-memory cache | No | Fetched from the plugin at render time |
| Attachment bytes | Attachment store | No | Existing behavior |

- **Export format:** 5 when a `widget_ready` event or `widget` part exists, 4 when only `message_widget_snapshots` exist, and 3 otherwise. Import accepts formats 1–5. Below format 4, snapshots are rejected; below format 5, widget parts are dropped with a counted warning and widget events are dropped with a counted warning. A snapshot whose message is absent is dropped with a counted warning rather than failing the import. Plugin config, credentials, and widget HTML are never exported.
- **Search:** FTS strips `chart` fences to a title summary and removes `ui` fences; `widget` parts are ignored. A user searching for "revenue" finds the prose, not the JSON keys.
- **Context:** provider context summarizes widget fences and never includes `structuredContent`, `_meta`, or plugin HTML. The latest assistant turn keeps its fence up to 8 KiB so the model can revise it, and it contributes the bounded computed-chart block when a query-chart snapshot exists (section 6.2).
- **Copy:** visible text plus a chart/widget summary; a chart has one Copy (full TSV) and one Copy-spec action, and the data table has no copy control.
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
| Multiple charts | Up to 4; worker requests are serialized, rendering is independent; a parsed table is reused for up to three inputs |
| Plugin call budget exhausted | Tool error; the run may complete |
| Sandbox session budget full | 429 `sandbox_busy` with `retry_after_ms`; one automatic client retry, then a Retry control |
| Plugin requests widget teardown | Closed card with Reopen; not a failure and no tool re-run |
| Snapshot write fails | Retried on network/5xx only; the chart still renders and a later mount may retry |
| Page opened on a non-loopback host | Loopback explanation in the widget card; no session request |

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


## 13. A007 — Agent console and owner queue

The owner queue is a cross-agent control surface, not an inline chat or a second conversation UI. A007 exposes `#/agents`, agent detail, `#/groups/{id}` and `#/queue`; the root chat remains the primary conversational interface. The queue reads `GET /api/v1/owner-queue?root_agent_id=`, can waive a review item, and answers a root question only when a structured `question_id` is available. A root-message row with only a message ID remains read-only; the client never sends that ID to the unrelated structured question endpoint. The current server contract does not yet demonstrate root-message resolution. See [Agent console architecture](agents-console.md) and the [A007 closure record](../plans/closure/autonomy/007-status.md) for the route gaps, evidence matrix and screenshots.
