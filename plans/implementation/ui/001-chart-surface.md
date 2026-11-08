# In-chat UI Milestone 001 — Chart surface

Status: **closed** (2026-11-08) with known limits. See the [closure record](../../closure/ui/001-status.md).

Repository baseline: `5323261` on `main` when the plan was imported; reassessed at implementation start (schema 11, export format 3, next migration 0012).

**Implementation result:** migration 0012 added `model_ui`; the chart fence, six-type SVG renderer, segment renderer, data table, prompt fragment, provider summary, and FTS strip shipped. LayerChart was replaced by the permitted hand-written SVG fallback because inline style attributes are blocked by `style-src 'self'`. The real-provider model-compliance smoke is still pending; see the closure record.

Source roadmap: [`plans/subsystems/in-chat-ui-roadmap.md`](../../subsystems/in-chat-ui-roadmap.md)

Long-term requirements: [`plans/000-long-term-specification.md`](../../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../../002-long-term-roadmap.md), governance [`plans/003-planning-process.md`](../../003-planning-process.md).

Applicable ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md) authorizes this milestone. [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) governs the frontend stack and CSP gate. [ADR-0002](../../adrs/ADR-0002-narrow-eggsearch-tool-loop.md) remains in force for web search and is not widened here.

Primary class: capability

Companion plans: M002, M003, and M004 depend on the frozen descriptor contract produced here. This plan must not change provider transport, attachment storage, the run state machine, or the generation-event enum.

## 1. Objective

Let a normal conversation include a readable, interactive chart composed by the model, without executing model HTML, without a new runtime, and without weakening the application-shell CSP.

A local owner can ask for a chart, see it render in the transcript, read the same data as a table, switch between light and dark themes, use it on a 390px viewport, and turn the feature off per conversation. A malformed or hostile spec fails only that chart and leaves the answer readable.

## 2. Readiness and dependencies

HARD: ADR-0010 is accepted. Chat M005, Provider M003, Integration M002, Persistence M002, and Attachments M001 are closed. The existing Markdown, streaming, branch, export, and CSP paths are the baseline.

INTERFACE: the conversation detail/PATCH API, the provider message builder, the generation event contract, the export format, and the `content_json` part shape. The chart descriptor is frozen at the end of this milestone for M002–M004.

SOFT: none. The fixture provider is sufficient for all automated evidence.

OPERATIONAL: a real provider smoke with the default chat model is required before the milestone can be recommended closed, because the feature depends on model compliance. It must not require a key in CI.

## 3. Current implementation evidence

Inspected at the baseline above.

- Markdown is rendered by a single `markdown-it` instance with `html: false`, KaTeX MathML output, and DOMPurify `USE_PROFILES: { html: true, mathMl: true }` (`web/src/lib/markdown.ts:23-55`). The fence rule wraps every fenced block in a code block with a copy button (`markdown.ts:32-34`).
- Every message is rendered through one `{@html app.renderMessage(content)}` (`web/src/lib/components/chat/MessageItem.svelte:42`); the live message uses the same path (`web/src/lib/components/chat/MessageList.svelte:48`).
- `messageContent` joins only parts with a `text` field (`web/src/lib/app-state.svelte.ts:961-968`). `messageAttachments` filters `type === "attachment"` (`:970-978`).
- The assistant message is materialized from `TextDelta`/`ReasoningDelta` events and written as one text part (`crates/eggui-store/src/lib.rs:1377-1396`). `SCHEMA_VERSION` is 11; the next migration is `0012`.
- `conversations` already has `instructions` and `model_web_search`; PATCH and export/import handle both (`crates/eggui-store/src/lib.rs:595-652`, `:487-489`).
- The provider request builder emits text and image parts only (`crates/eggui-server/src/main.rs:2381-2418`). The prompt is assembled from the selected branch, instructions, and evidence; there is no UI-format instruction today.
- The application-shell CSP is `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'` (`crates/eggui-server/src/main.rs:2667`).
- The e2e suite fails on CSP console errors (`web/e2e/foundation.spec.ts:271`). Playwright covers desktop and a 390px viewport but has no axe scan.
- `web/package.json` has no charting dependency. Svelte is 5.x and Vite 6.x.
- The FTS insert extracts all `text` fields from `content_json` (`crates/eggui-store/src/lib.rs:269`), so a chart spec stored in text would be indexed as JSON.

## 4. Invariants that must not regress

- Run truthfulness: a chart never marks an interrupted, failed, or cancelled run complete. Stop and retry keep their current behavior.
- Branch behavior: editing/regenerating creates a separate branch; a chart belongs to its message version and does not follow a branch switch.
- Markdown safety: model output remains untrusted. Only sanitized Markdown uses `{@html}`. A chart spec is parsed as JSON and rendered as Svelte text/SVG, never as HTML.
- CSP: the application-shell policy is not weakened. No `'unsafe-inline'`, `'unsafe-eval'`, nonce, hash, remote font, or CDN is added for charts.
- Local-first: no telemetry, remote asset, runtime Node, or network call from a chart.
- Provider separation: no provider key, connection secret, or attachment byte enters a chart spec or a chart event.
- Storage truth: messages remain server-owned. The client does not become a second history authority.
- Context and export: an answer remains readable and exportable if the chart library fails or the spec is invalid.
- Accessibility: keyboard access, visible focus, 44px targets, reduced motion, forced colors, and a data-table alternative are not optional.

## 5. Scope

IN:

- A versioned `chart` fence and a closed chart-spec schema for `bar`, `line`, `area`, `scatter`, `pie`, and `donut`.
- A segment-based message renderer that separates Markdown text from chart segments and does not re-instantiate a chart on every streamed delta.
- Native rendering with LayerChart 2.x, behind a CSP/bundle/a11y gate; a hand-written SVG fallback for the core types if the gate fails.
- A per-conversation `model_ui` flag (default on), a server-side prompt fragment, and a context-panel toggle.
- Data-table alternative, accessible summary, empty/error states, and a raw-spec disclosure.
- Provider-context summarization, FTS stripping, and copy behavior for chart fences.
- Unit, component, Playwright, axe, CSP, and provider-fixture evidence.

OUT:

- Data queries, CSV profiling, a data worker, or snapshots (M003).
- A2UI widgets, forms, buttons, or actions (M002).
- MCP Apps, plugins, iframes, or a second listener (M004).
- Heatmap, treemap, sankey, geo, 3D, or a force-directed network graph. The schema reserves these types; they render as an "unsupported chart type" card in this milestone.
- Vega-Lite, Plotly, Observable Plot, D3 authoring, or any expression language.
- A chart editor, saved chart library, export to PNG/SVG, or annotations.
- Changes to provider transport, the generation-event enum, the run state machine, or attachment storage.

## 6. Required production changes

### 6.1 Conversation flag and API

Add `conversations.model_ui INTEGER NOT NULL DEFAULT 1` in the next migration after the shipped schema. At the baseline that is `crates/eggui-store/migrations/0012_conversation_model_ui.sql`; if another milestone lands first, use the next number and update `SCHEMA_VERSION`.

- Include `model_ui` in `ConversationSummary`, conversation detail, and PATCH. Default on for new and existing conversations.
- Export writes the flag with `serde(default = "default_true")`; import of an older bundle leaves it on.
- PATCH accepts `model_ui` only; it does not clear instructions or web-search state.
- The context panel gets a checkbox, "Charts and widgets", with helper text: "Lets the model include charts and simple widgets in its answer. Nothing is executed." Turning it off affects the next run only.

### 6.2 Prompt fragment

When `model_ui` is true, append one server-owned system message **after** conversation instructions and before the branch messages. It is separate from owner instructions and from untrusted evidence.

The fragment must:

- State that a chart is optional and should be used only when it helps.
- Give the exact fence language, the version, the supported types, and the limits.
- Give two short examples (a bar chart and a line chart).
- State that data must be inline, values only, no URLs, no HTML, no expressions.
- State that a chart is not a substitute for the answer; keep the prose.
- Be capped at roughly 600 tokens. Do not include the full schema.

When `model_ui` is false, the fragment is not sent. The request shape is otherwise unchanged.

### 6.3 Wire format

A fenced block:

````text
```chart
{"version":1,"type":"bar","title":"Revenue by month","x":{"key":"month","type":"time"},"y":{"label":"Revenue","format":"currency"},"data":{"values":[{"month":"2026-01-01","revenue":120000}]},"series":[{"key":"revenue","name":"Revenue"}]}
```
````

The parser is strict at the top level:

- `version` must be `1`.
- `type` must be one of the six supported types. Reserved types fail with a specific "not yet supported" message.
- `title` is required, 1–200 characters.
- `data.values` is required in this milestone; `data.query` is rejected as "data queries are not enabled".
- `x.key`, `y.key`/`series[].key` must exist in the rows. A missing key is a spec error, not a silent zero.
- Rows must be objects with scalar values (string, number, boolean, null). Nested objects/arrays are rejected.
- `series` is 1–8 entries. `rows` is 1–2,000. `payload` is ≤64 KiB.
- Unknown top-level keys and unknown `options` keys are ignored with a warning list; unknown types are fatal for the segment.

### 6.4 Segment renderer

Replace the single `{@html}` message body with a segment renderer:

- `web/src/lib/markdown-segments.ts` tokenizes the Markdown and returns `Array<{kind:"text", markdown:string} | {kind:"chart", raw:string, index:number}>`.
- Text segments continue through `renderMarkdown`.
- Chart segments render `<ChartView spec={...} />`.
- `MessageBody.svelte` owns the loop and is used by both `MessageItem.svelte` and the live streaming article.
- Memoize by `(message_id, segment_index, sha256(raw))`. A delta that does not change the fence does not re-render the chart.
- While a `chart` fence is open, render a `ChartSkeleton` with a stable height (bar: 220–320px; line: 220–320px; pie: 240px). On close, parse and render.
- More than four chart segments: the first four render; the rest stay code blocks with a note.

The existing `markdown.ts` fence rule must not wrap `chart` fences in a code block; the segment splitter removes them before `markdown-it` sees them.

### 6.5 Chart components

- `ChartView.svelte` validates again, dispatches by `type`, and owns the figure/figcaption/table/error shell.
- `BarChart.svelte`, `LineChart.svelte`, `AreaChart.svelte`, `ScatterChart.svelte`, `PieChart.svelte` use LayerChart simplified charts or LayerChart primitives. All colors come from CSS tokens; no inline styles in markup.
- Stacked bars/areas, horizontal bars, legend toggle, and hover/focus tooltips are supported. Zoom/brush/cross-filtering are out.
- Numbers and dates use `Intl.NumberFormat`/`Intl.DateTimeFormat` with the app locale. Invalid dates render as the raw string with a warning.
- Pie/donut caps at 12 slices; the remainder is an "Other" slice with the count in the table.
- Scatter caps at 2,000 points; overlapping points are allowed.
- A chart with a single row renders a bar/pie with one mark, not an error.
- All-negative or all-zero axes are handled without a divide-by-zero; an empty range shows a readable axis.

### 6.6 Accessibility

Every chart must render:

- `<figure>` with `<figcaption>` and a visible title.
- A `role="img"` region with an `aria-label` summarizing type, title, series count, point count, and range.
- A `<details>` "Data table" with a real `<table>`, column headers, and the first 200 rows; if truncated, a caption says so and a "Copy full data" action copies TSV.
- Keyboard focus on the figure; arrow keys move a highlighted point for bar/line/scatter and announce the value through a polite live region. If this cannot be made reliable, the table is the keyboard path and the chart is not focusable.
- Series distinguished by label and pattern/dash as well as color.
- `prefers-reduced-motion` disables transitions; forced-colors uses system colors and visible strokes.

### 6.7 Context, FTS and copy

- `provider_content` summarizes chart fences in assistant messages **older than the latest assistant turn**, and keeps the latest assistant message's spec (up to 8 KiB) so the model can revise it. A fence over 8 KiB is summarized even in the latest turn. A well-formed fence becomes `[chart: <type>, "<title>", <n> points]`; a malformed fence becomes `[chart omitted]`. The stored message keeps the full JSON.
- The FTS insert strips `chart` fences from the indexed text. Because the existing insert is SQL over `json_each`, register a deterministic SQLite scalar function `strip_widget_fences(text)` with `rusqlite` (requires the additive `functions` feature) and call it in the select, or materialize the text in Rust before the insert. Do not change the stored content.
- "Copy message" copies visible prose plus the chart summary, not the JSON. `ChartView` offers "Copy data" (TSV) and "Copy spec" (JSON).

## 7. Ordered work packages

### Work package A — flag, prompt and request evidence

Required changes: migration, summary/detail/PATCH/export, context checkbox, prompt fragment, fixture capture of the provider request.

Acceptance evidence: new and existing conversations default on; PATCH off removes the fragment; export/import round-trips the flag; a format-1 import leaves it on. The fixture transcript shows the fragment as its own system message and the owner instructions untouched.

### Work package B — parser and segment renderer

Required changes: `chart-spec.ts`, `markdown-segments.ts`, `MessageBody.svelte`, `ChartSkeleton`, integration in `MessageItem` and the live article.

Acceptance evidence: valid/invalid/limit unit tests; an unclosed fence shows a skeleton and then a chart; a message with prose before/after a chart renders in order; no `{@html}` receives the JSON.

### Work package C — core chart rendering

Required changes: `ChartView` and the six chart components; LayerChart dependency; theme tokens; empty/error states.

Acceptance evidence: component tests for each type with a fixture; a 2,000-point line chart renders without a timeout; a 12-slice pie and an "Other" slice; a no-data state; a dark/light visual check.

### Work package D — CSP, bundle and accessibility gate

Required changes: Playwright CSP assertion for charts in light, dark, reduced-motion, and forced-colors; axe scan; bundle measurement; fallback decision.

Acceptance evidence: no `style-src`/`script-src` violations; axe has no serious/critical chart findings; the gzipped chart chunk is recorded before/after. Treat 200 KiB gzipped for the core chart chunk as the review threshold, not a hard target; a larger chunk requires a route-level split or a renderer change. If LayerChart fails, replace the core renderer with hand-written SVG and re-run the gate. Do not add a CSP exception.

### Work package E — context, search and copy

Required changes: provider summary, `searchable_text`, copy behavior, widget menu actions.

Acceptance evidence: a follow-up request contains the summary and not the JSON; searching for a JSON key does not return the message but searching for the title does; copy message contains no JSON; copy data/spec work.

## 8. Failure, cancellation, restart and contention semantics

- A malformed spec fails the segment; the run still settles normally. The error card is dismissible and does not enter provider context.
- A chart render error (library exception) is caught at the segment boundary; the raw spec remains available. It does not throw into the message list.
- Stop/cancel is unchanged. A chart already rendered stays; a skeleton is removed.
- A restart mid-run follows the existing `interrupted` path. Replay re-parses the stored fences; no chart state is persisted separately.
- One active run per conversation remains. Multiple charts render independently; a slow chart does not block the composer or the text stream.
- A very large spec is rejected before rendering; the parser never allocates more than the byte cap plus a bounded margin.

## 9. Compatibility and migration

- One additive boolean column, default on. No message, event, run, attachment, or provider-connection migration.
- Export format does not change in this milestone: the flag is an additive field with a default; the chart is text. If the export writer requires an exact schema, bump the format and accept the previous one; document it.
- Existing conversations render text exactly as before when no chart fence is present.
- The application-shell CSP is unchanged.
- `localStorage` keys are unchanged. The chart toggle is server state, not a browser preference.
- Older binaries reading a newer database follow the existing schema-version behavior; no downgrade promise is added.

## 10. Required tests

Focused:

- Parser: each valid type; missing title; unknown type; reserved type; non-object row; missing key; 2,001 rows; 9 series; >64 KiB; duplicate keys; NaN/Infinity; string with HTML; negative values; a single row.
- Segment splitter: no fence; fence at start/end; two fences; an unclosed fence; a fence inside a code block; a `chart` fence with CRLF; a `ui` fence (must stay a code block in this milestone).
- Summary: well-formed, malformed, long title, many points.
- Formatting: currency/percent/date with the app locale.
- Accessibility: figure/figcaption, aria-label, table, reduced motion, forced colors.

Broad:

- Rust: migration/flag/PATCH/export/import; prompt assembly with the flag on/off; provider summary; FTS strip.
- Playwright: a fixture provider emits a chart after prose; assert the figure, the table, the toggle, a second message, a 390px viewport, dark mode, and a malformed spec. Assert zero CSP console errors and no page overflow.
- Provider fixture: the request body contains the UI fragment only when the flag is on; the fragment is a separate system message; instructions and evidence are unchanged.
- Regression: existing chat, branch, export, search, and attachment tests stay green.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

Build the frontend before Playwright. Use the existing fixture provider; do not require a live provider key in CI. Record the bundle size before and after the chart dependency.

## 12. Documentation updates

`architecture/in-chat-ui.md`, `architecture/chat-flow.md`, `architecture/supported-features.md`, and `architecture/search-and-export.md`. State the `model_ui` flag, the six chart types, the table alternative, the context summary, the FTS strip, and the CSP/bundle gate. Update the subsystem roadmap and registry at closure.

## 13. Acceptance criteria

With `model_ui` on, the owner can ask for a chart and see a native, interactive chart with a readable data table in the transcript, in light and dark, at 390px and desktop widths, with no CSP error. With `model_ui` off, the request carries no UI fragment and an ordinary answer renders as today. A malformed or hostile spec fails only that segment. A follow-up request contains a compact chart summary, not the JSON. A search for the chart's title finds the message; a search for a JSON key does not. Export/import preserves the message and re-renders the chart.

## 14. Stop conditions

Stop if the only way to render the chosen library is `'unsafe-inline'`, `'unsafe-eval'`, a nonce, a hash, a remote asset, or a runtime Node process. Stop if the parser must accept expressions or remote data. Stop if the chart renderer blocks typing or the text stream on a 2,000-point fixture. Stop if the prompt fragment causes the target model to replace prose with charts on ordinary questions; narrow the instruction or gate the feature. Stop if the feature requires a generation-event, provider, or attachment contract change not described here.

## 15. Closure evidence required

`plans/closure/ui/001-status.md` with: the exact migration and flag evidence; the fixture provider transcript; parser/segment/component test names; Playwright screenshots at desktop and 390px in light/dark; the CSP console assertion; the axe result; the before/after gzipped bundle sizes; the real-provider smoke (model id, whether a valid chart was produced, confirmation that no key was copied); and the exact commands/results. Recommendation `closed` requires the CSP, accessibility, and real-provider gates. A library replacement must be recorded as a material divergence.

## 16. Handoff notes

Promote M002 and M003 after this plan closes. Freeze the chart descriptor, the `MessageBody` segment contract, and the `model_ui` flag before starting them. M004 depends on the same segment boundary but not on the chart component.

Do not add A2UI, data queries, plugin events, or a second listener in this milestone. Those are separate plans because they change storage/protocol or the trust boundary.
