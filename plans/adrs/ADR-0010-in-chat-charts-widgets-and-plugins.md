# ADR-0010 — In-chat charts, native widgets, and MCP Apps plugins

Status: accepted as a planning decision (2026-11-08). This authorizes the In-chat UI subsystem and milestones M001–M004. It does **not** authorize arbitrary model-authored HTML, a public plugin marketplace, remote or stdio plugin execution, general code execution, a shell, or a weakening of the application-shell Content-Security-Policy. ADR-0002 remains in force for ordinary chat and the two-function Eggsearch loop; this ADR authorizes a separate, explicitly enabled plugin surface. The decision was drafted as ADR-0004 and renumbered to ADR-0010 on merge into `main`, where ADR-0004 is the web-search-default-on decision.

Related: [`plans/000-long-term-specification.md`](../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../002-long-term-roadmap.md), [`plans/003-planning-process.md`](../003-planning-process.md), [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0002](ADR-0002-narrow-eggsearch-tool-loop.md), [ADR-0003](ADR-0003-frontend-design-system-and-accessible-primitives.md), [`architecture/in-chat-ui.md`](../../architecture/in-chat-ui.md), [`plans/subsystems/in-chat-ui-roadmap.md`](../subsystems/in-chat-ui-roadmap.md).

## Context

ChatGPT now exposes two related but different capabilities. **Intelligent UI** (GPT-6, October 2026) lets the model compose an answer from a native, streamable component library — text, charts, buttons, forms, checklists, and small task tools — with a compiler that renders the interface as tokens arrive. It is proprietary and has no public API. **Apps/widgets** are built on **MCP Apps**, the first official MCP extension, stable at `2026-01-26`: a tool declares `_meta.ui.resourceUri`, the host fetches a `ui://` HTML resource, renders it in a sandboxed iframe, and communicates with it through JSON-RPC over `postMessage`. ChatGPT, Claude, VS Code/Copilot, Microsoft 365 Copilot, Goose, Postman, MCPJam, and others render MCP Apps. OpenAI's Apps SDK is now documented as "MCP Apps first" with `window.openai` as a ChatGPT-specific compatibility layer. MCP-UI has been folded into the same standard.

EggUI is a different product with different constraints:

- The server is loopback-only, the SPA is compiled and embedded, and there is no runtime Node or Python requirement.
- The application shell runs under `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'` (`crates/eggui-server/src/main.rs:2667`). Inline scripts, inline style attributes, remote fonts, and a CDN are not acceptable. ADR-0003 makes the CSP a hard compatibility gate.
- Messages are server-owned immutable content-part arrays. Assistant messages are materialized from persisted run events; `commit_assistant_message` currently writes one text part (`crates/eggui-store/src/lib.rs:1377`).
- Chat supports sanitized Markdown, KaTeX MathML, code copy, branches, replay, and checksummed export. Raw model HTML is never executed (`web/src/lib/markdown.ts`).
- Non-image attachments are stored but **not** sent to the model: `provider_content` emits only text and image parts (`crates/eggui-server/src/main.rs:2381`). A "chart my CSV" flow therefore needs a data step that does not exist today.
- ADR-0002 authorizes only `web_search` and `web_fetch` through Eggsearch and explicitly rejects a generic MCP or plugin runtime. The long-term specification lists a public tool marketplace as a non-goal and the roadmap defers generic MCP to separate planning.
- The product direction is now: **both** better in-chat answers and an open plugin ecosystem, with native first-party widgets for EggUI's own standard use cases and third-party plugins through the open standard. General code execution is a later, separate track.

Three research findings shape the decision:

1. **Local-scheme documents inherit the embedder's CSP.** `about:srcdoc`, `blob:`, and `data:` documents inherit the creator's policy container; a `<meta>` CSP can only tighten it. A model-authored widget with an inline `<script>` cannot run in a `srcdoc` iframe under the current `script-src 'self'`. Widgets must be a normal HTTP document with their own CSP, or go through a separate-origin sandbox proxy.
2. **A dedicated worker's CSP comes from the worker script response, not the app document** (MDN CSP in workers). A pure-JS data worker needs no CSP change; a future WebAssembly worker can add `'wasm-unsafe-eval'` on the worker route only, without touching the shell.
3. **Pyodide and DuckDB-WASM are not "the simplest" first step here.** Pyodide is roughly a 6.4 MB first load and 4–5 seconds to initialize, and requires `'wasm-unsafe-eval'` (plus `'unsafe-eval'` on older Safari). DuckDB-WASM is several megabytes (roughly 3–8 MB gzipped depending on build and extensions) and also requires WebAssembly evaluation. A pure-JS worker is smaller, has no new CSP source, and can interpret a declarative query without executing model-written code. Claude's original analysis tool used exactly this model: JavaScript in a locked-down Web Worker with `fs.readFile` and PapaParse, not a native Python process.

## Alternatives

1. **Server-rendered chart images only.** Smallest security surface and works everywhere, but loses interactivity, tooltips, and the in-chat quality that motivated the work. Retained only as an export/fallback path.
2. **Copy ChatGPT's native component library.** Not possible: the library and compiler are proprietary. The pattern — a pre-approved catalog plus a streaming renderer — is implementable.
3. **Accept full Vega-Lite JSON.** Powerful and familiar to models, but expressions are JavaScript-like, the grammar is large, and Vega has a CVE history (CVE-2025-27793, CVE-2025-59840). SVG output can also emit inline style attributes under a strict `style-src`. Rejected for inline rendering; usable only inside a sandbox with an interpreter.
4. **Declarative native widgets only, no plugins.** Safest, but the product decision is both. Rejected as the end state; adopted as the first two tiers.
5. **MCP Apps for everything, including model-composed output.** MCP Apps templates are predeclared, not authored per message, and the MVP content type is arbitrary HTML. Using it for every answer would mean executing model-written HTML. Rejected.
6. **Arbitrary model HTML in the app origin.** Rejected outright. It defeats the CSP, the sanitizer, and the local-first trust model.
7. **Python sidecar first.** A bundled Python runtime solves general code execution, but it adds tens of megabytes per platform, a second process lifecycle, IPC, OS-specific sandboxing, and a runtime requirement the packaged app does not have today. The packaged smoke test explicitly checks a build without Python. Rejected for v1; kept as a future execution provider behind the same request contract.
8. **A2UI v1.0 as the native wire format.** Chosen. It is Apache-2.0, declarative, JSONL-streaming, catalog-based, framework-neutral, and has no code execution. `json-render` (Apache-2.0, Svelte 5 renderer) and OpenUI Lang (MIT, line-oriented, Svelte runtime) are credible alternatives, but A2UI is the most neutral, spec-first option and fits EggUI's narrow, auditable surface.

## Decision

### 1. Three tiers, one renderer boundary

- **Tier 1 — charts.** The model emits a versioned chart spec. A native Svelte renderer draws it. No HTML, no network, no iframe.
- **Tier 2 — native widgets.** The model emits A2UI v1.0 messages constrained to an EggUI catalog. The client renders the catalog with native Svelte components. No code execution.
- **Tier 3 — plugin widgets.** MCP Apps servers provide predeclared HTML/JS. The client renders them in a sandboxed iframe through the standard `AppBridge` and a separate-origin sandbox proxy. Third-party plugins are explicit opt-in and loopback-only in the first release.

All three feed the same **message-part and widget-registry** boundary. The renderer never learns where a spec came from.

### 2. Tier 1 wire format and chart spec

- A fenced block tagged `chart` in assistant text contains one JSON object. The spec is versioned (`"version": 1`) and has a small closed vocabulary: `bar`, `line`, `area`, `scatter`, `pie`, `donut`, and later `heatmap`, `treemap`, `sankey`, `graph`.
- Required fields are minimal: `version`, `type`, `title`, and either `data.values` or `data.query`. Axes, series names, units, formatting, stacking, and legend visibility are optional typed fields.
- Unknown types are rejected; unknown option keys are ignored with a visible note. Numbers and dates are formatted with `Intl`. No expressions, transforms, or remote URLs are accepted.
- The renderer is **LayerChart 2.x** (MIT, Svelte 5) for the core types, behind a CSP and bundle gate. If it cannot pass `style-src 'self'`, the fallback is hand-written SVG for the core types, not a CSP exception. Advanced chart types may use a lazy-loaded ECharts 6 renderer later.
- Caps: 64 KiB per spec, 2,000 points, 8 series, 4 widgets per message. Every chart has a text/data-table fallback.

### 3. Tier 2 native widgets

- A fenced block tagged `ui` contains A2UI v1.0 JSONL: `createSurface`, `updateComponents`, `updateDataModel`, and `deleteSurface`. `callRendererFunction` and `agentFunctionResponse` are rejected in v1.
- The catalog id is EggUI-owned (for example `eggui.native/1`). The first catalog contains: `Chart` (the Tier 1 spec as a component), `Table`, `Card`, `Text`, `Row`, `Column`, `List`, `Metric`, `Callout`, `Divider`, `Button`, `TextField`, `CheckBox`, `ChoicePicker`, `Slider`, `Tabs`, and `Progress`.
- Data binding supports `{"@path": "/..."}` and `updateDataModel` JSON Pointer updates. `sendDataModel` is false in v1.
- Actions are **requests**, not executions. A `Button.action` event may insert text into the composer or open a confirmation to send a user message. It never starts a run or calls a tool on its own.
- Unknown components render a bounded "Unsupported widget" fallback; a malformed message fails that surface only. Caps: 300 components, depth 12, 128 KiB total, 8 KiB per text field.

### 4. Tier 3 MCP Apps host

- The Rust server owns the MCP connection. It connects to explicitly configured MCP servers, lists tools, reads `ui://` resources, and proxies `tools/call`. The browser never holds plugin credentials and never talks to a plugin server directly.
- v1 supports **loopback HTTP** MCP servers only. Remote HTTPS, stdio process spawning, OAuth, and a marketplace are later, separately reviewed milestones.
- Tool advertisement is per-conversation and opt-in. Tool names are namespaced (`plugin__<id>__<tool>`), only tools visible to the model are advertised, and the existing cap of four provider requests per run is unchanged, with at most two plugin calls added. Results are capped at 256 KiB.
- A tool with `_meta.ui.resourceUri` produces a widget. The server emits a non-terminal `widget_ready` event carrying the tool input, `structuredContent` (widget-only), `_meta` (widget-only), and the UI metadata. The assistant message gets a `{type:"widget"}` part so history, export, and replay work without re-calling the plugin.
- Rendering uses `@modelcontextprotocol/ext-apps/app-bridge` (`AppBridge`, `PostMessageTransport`) in vanilla TypeScript/Svelte, not React.
- The view runs behind a **double-iframe sandbox with a different origin**: the app embeds a static proxy page served by a second loopback listener; the proxy validates the host origin, relays JSON-RPC, creates the inner iframe with `sandbox="allow-scripts"` (no `allow-same-origin` by default), and enforces the resource's declared CSP. The app shell CSP gains only `frame-src` for the proxy origin; no `unsafe-inline`, nonce, or hash is added to the app origin.
- Widget-initiated calls are consent-gated. `ui/message` produces a "Send to chat" confirmation; `ui/open-link` allows only `http`/`https`; `ui/update-model-context` is rejected in v1. A later version may accept it as a visible, user-kept context chip.
- The host is qualified with a test-only fixture plugin before any user plugin is enabled; first-party native widgets (Tiers 1/2) are the default experience and do not depend on a plugin.

### 5. Data execution

- Tier 1/2 charts with inline values need no data engine.
- For attachments, v1 adds:
  1. a bounded, clearly labelled **tabular profile** of text-like attachments (columns, types, row count, a small sample) to the provider context, so the model can write a query;
  2. a **declarative transform spec** in `data.query` (filter, derive, group, aggregate, bin, date truncate, sort, limit), not model-written code;
  3. a pure-JS **data worker** that parses CSV/TSV/JSON and applies the transform, with `connect-src 'none'` and no `eval`/`new Function`/WASM in v1;
  4. a **snapshot** of the computed rows stored against the message so exports and deleted attachments do not lose the chart.
- The transform spec is the stable seam. A future execution provider (Pyodide, DuckDB-WASM, a sandboxed Python sidecar, or a JS REPL) may interpret it differently, but the model-facing contract and the renderer do not change.
- General code execution is **out of scope** for these milestones. A future ADR must define its sandbox, resource limits, network policy, packaging, and CSP changes. If WASM is adopted, only the worker route gains `'wasm-unsafe-eval'`.

### 6. Security model

- Model output is untrusted. Declarative specs are validated against closed schemas; strings are rendered as text, never as HTML; URLs are `http`/`https` only; no remote data or images.
- The app origin never executes model HTML or plugin JS. The widget executes with no app cookies, storage, DOM access, or network by default.
- The sandbox proxy has no privileged API. It serves a static page plus a same-origin session descriptor and relays messages; it must pass a self-test that `window.top` is inaccessible.
- Every widget resource is capped and its MIME type must be `text/html;profile=mcp-app`. CSP domains are validated and rendered into a response header; undeclared origins are blocked.
- Widget-initiated tool calls require explicit consent and are audited. Destructive tool annotations force a confirmation. No widget can approve its own consequential action.
- No plugin credential or widget HTML enters logs, screenshots, or exports. The exported widget part is limited to the plugin id, resource URI, tool name, input, `structuredContent`, and UI metadata; it never contains HTML.

### 7. Persistence, context, and export

- Tier 1/2 specs live in the assistant text, so existing storage, branching, regeneration, replay, and export work unchanged. Widget fences are summarized (not re-sent verbatim) when building provider context and are stripped from the FTS index to keep search clean.
- Tier 3 adds a `widget` message part and a `widget_ready` run event. Export format bumps; the part contains only metadata and `structuredContent`, never credentials or HTML. Widget HTML is fetched at render time from the configured plugin; if the plugin is absent, the message shows a text/table fallback.
- Attachments are still not included in exports. Query-backed charts therefore rely on the row snapshot; Tier 3 widgets rely on their stored part and metadata.

### 8. Explicitly out of scope

No public marketplace, no remote plugin execution, no stdio plugin spawning, no OAuth, no general Python/JS execution, no shell, no filesystem access for widgets, no arbitrary model HTML in the app origin, no CSP weakening of the app shell, and no change to provider secrets handling.

## Consequences

Positive: Tiers 1/2 ship without a new runtime or a new trust boundary; the model-facing formats are open and versioned; the plugin path uses the industry standard and can later consume real MCP Apps; the sandbox is contained on a separate origin; export and replay remain deterministic; the data seam can evolve to stronger execution without changing the UI contract.

Negative: Tier 1/2 are a subset of what ChatGPT can compose; LayerChart/ECharts add bundle weight; the data worker duplicates some parsing logic; the plugin host is a second listener and a new trust surface; MCP Apps plugins can be visually inconsistent and expensive to review; the snapshot table and widget part are schema/protocol additions.

The decision is reversible. Tiers 1/2 can ship without Tier 3. Removing the plugin host leaves stored conversations readable with a fallback. The chart/widget specs are versioned and can be superseded without changing provider or storage contracts beyond the additive parts described here.

## Compatibility and migrations

- Tier 1/2: one additive conversation column (`model_ui`, default on), no message or event change.
- Tier 3: one additive conversation column (`model_plugins`, default off), one new non-terminal run event, one new message part type, and an export-format bump. Older binaries do not read newer journals; restore requires a matching or newer binary. Import accepts the previous format and leaves plugin/widget data absent.
- The app-shell CSP changes only by adding `frame-src` for the sandbox proxy origin. The proxy origin has its own policy and no API.
- No provider secret, plugin credential, or model key crosses the new boundaries.

## Relationship to existing decisions

ADR-0002 remains the authorization for the two-function Eggsearch loop and its caps. This ADR does not widen that loop. It authorizes a separate plugin surface behind a per-conversation opt-in, which is the "separate planning" the roadmap required. The long-term specification's public-tool-marketplace non-goal is narrowed: a local, explicit plugin host is in scope; a marketplace, remote execution, and arbitrary model HTML are not.

## Supersession

This ADR may be superseded for the plugin transport (remote HTTPS, stdio), the widget content type (non-HTML), or the data execution provider (WASM/Python). A superseding ADR must repeat the CSP, sandbox, consent, packaging, and privacy analysis. Do not add `'unsafe-inline'` or `'unsafe-eval'` to the application-shell CSP under this decision.
