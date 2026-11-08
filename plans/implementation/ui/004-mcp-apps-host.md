# In-chat UI Milestone 004 — MCP Apps host

Status: **closed** (2026-11-08) with known limits. See the [closure record](../../closure/ui/004-status.md).

Repository baseline: `5323261` on `main` when the plan was imported; reassessed at implementation start (schema 11, export format 3, next migration 0012).

**Implementation result:** `plugins.toml`, a thin hardened MCP Streamable HTTP client, plugin routes, the second sandbox listener, one-iframe sessions, per-session CSP, the `widget_ready` event and `widget` part, plugin settings, consent, and export format 5 shipped. `rmcp` was not adopted; the plan's fixed four-provider-request budget was replaced by the shipped adaptive budget plus the two-plugin-call cap. Browser gates are Chromium only; the live provider called a plugin tool and materialized a `widget` part on 2026-11-08; see the closure record.

Source roadmap: [`plans/subsystems/in-chat-ui-roadmap.md`](../../subsystems/in-chat-ui-roadmap.md)

Long-term requirements: [`plans/000-long-term-specification.md`](../../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../../002-long-term-roadmap.md), governance [`plans/003-planning-process.md`](../../003-planning-process.md).

Applicable ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md) authorizes a loopback-only, explicitly enabled MCP Apps host. [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) governs the local-first/loopback runtime. [ADR-0002](../../adrs/ADR-0002-narrow-eggsearch-tool-loop.md) remains in force for web search; this plan adds a separate plugin surface, not a widening of the Eggsearch loop. [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) governs the CSP and component rules.

Primary class: capability

Companion plans: M001 is a hard dependency for the renderer boundary and the `model_ui` pattern. M003 is independent. This plan adds one conversation column, one non-terminal event, one message part, a second loopback listener, and an export-format bump.

## 1. Objective

Let the owner add a local MCP Apps server, enable it for a conversation, and see a plugin-provided interactive widget render inline from a model-invoked tool — without the plugin reading the EggUI app origin, reaching the network, or executing a consequential action without consent.

The first release is deliberately narrow: loopback HTTP plugins only, no stdio, no remote HTTPS, no OAuth, no marketplace. A first-party fixture plugin qualifies the bridge and the sandbox before any third-party plugin is enabled.

## 2. Readiness and dependencies

HARD: In-chat UI M001 closed. ADR-0010 accepted. Provider M003 and Integration M002 closed (tool-call decoding and the bounded loop pattern exist). Persistence M001/M002 closed.

INTERFACE: the M001 `MessageBody` segment renderer; the conversation detail/PATCH API; the run journal and `commit_assistant_message`; the export/import format.

SOFT: M003's snapshot table, if it lands first. The plugin widget does not use snapshots; it stores `structuredContent` in the message part.

OPERATIONAL: the second listener, the proxy session, and the sandbox self-test must pass on macOS and the Linux CI image. The resolved `rmcp`/transitive crates must build on the pinned Rust 1.89.0; do not bump the toolchain in this milestone without a separate decision. Record the release binary-size delta. Windows remains unsupported and unclaimed.

## 3. Current implementation evidence

Inspected at the baseline above.

- The provider adapter decodes `tool_calls` and emits `ToolCallsReady` after a `[DONE]` with `finish_reason: tool_calls` (`crates/eggui-core/src/lib.rs:54-57`, `crates/eggui-integrations/src/openai.rs:424-431`). `GenerationEventKind` has `ToolActivity` but no widget event (`eggui-core/src/lib.rs:43-74`).
- The bounded loop is `execute_tool_calls` (`crates/eggui-server/src/main.rs:1836`) and the dispatch loop (`:2316-2355`). It advertises exactly two tools (`:1546-1565`), caps a run at 2 searches, 2 fetches, and 4 provider requests, and omits tools on the last request.
- `commit_assistant_message` reads `TextDelta`/`ReasoningDelta` and writes one text part (`crates/eggui-store/src/lib.rs:1377-1396`). There is no widget part and no read path for non-text events at materialization.
- `with_security_headers` applies `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, and `frame-ancestors 'none'` to every response (`crates/eggui-server/src/main.rs:2657-2669`).
- The Host check requires the request host to match the listener (`main.rs:2595-2601`); non-GET requests require the exact app origin (`main.rs:2603-2619`). A second listener needs its own `allowed_host` and must not reuse the app's API router.
- The app CSP is `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'` (`main.rs:2667`). `frame-src` currently falls back to `default-src 'self'`.
- `Cargo.toml` has `reqwest` (rustls, json), `url`, `toml`, `serde_json`, and `tokio`. It has no `rmcp` or MCP client. `crates/eggui-integrations` already has a hardened provider HTTP pattern (redirects disabled, decompression disabled, bounded bodies).
- `web/package.json` has no `@modelcontextprotocol/ext-apps`. Svelte 5 and Vite 6 are the frontend baseline.
- `plugins.toml` does not exist. `providers.toml` is the precedent for a private config file (0600) kept out of exports.
- Export format is 3 at the baseline (`crates/eggui-store/src/lib.rs:400-413`); M003 makes it 4. This plan adds a new event and part, so it needs the next format after the shipped one (5).

## 4. Invariants that must not regress

- The application origin never executes plugin HTML/JS. The proxy origin is separate and has no app API, cookies, storage, or session.
- The application-shell CSP is not weakened. The only addition is `frame-src` for the loopback proxy origin. No `'unsafe-inline'`, `'unsafe-eval'`, nonce, hash, or remote asset on the app origin.
- Plugin HTML is untrusted. It is MIME-checked, size-capped, CSP-scoped, sandboxed without `allow-same-origin` by default, and never persisted in an export.
- The server owns the MCP connection. The browser never receives a plugin credential and never talks to a plugin URL directly.
- Plugin tools are advertised only when the conversation opts in and the plugin is enabled. Tool names cannot collide with `web_search`/`web_fetch` or each other.
- A plugin tool call is not executable from prose, a replayed event, a partial stream, or a widget action without consent.
- `structuredContent`/`_meta` are widget-only and never enter provider context. Only the tool's `content` text is returned to the model.
- A plugin failure does not fail ordinary chat. A widget failure does not hide the answer. A run is not marked complete because a widget rendered.
- Stop, cancel, restart, and the one-active-run rule keep their existing semantics.
- No plugin config, credential, widget payload, or attachment byte enters logs, screenshots, or exports beyond the declared metadata.

## 5. Scope

IN:

- `plugins.toml` with loopback HTTP URLs, enable/disable, and a hardened connection test.
- A server-owned MCP client with the MCP Apps extension capability (`io.modelcontextprotocol/ui`, `text/html;profile=mcp-app`).
- Tool discovery, namespacing, model-visible/app-only visibility, per-run caps, and consent.
- `widget_ready` event, `widget` message part, materialization, replay, and export/import.
- A second loopback listener for the sandbox proxy, a server-issued session (host origin + CSP), a static proxy page, and an inner iframe.
- `AppBridge`/`PostMessageTransport` in Svelte/TypeScript, `tool-input`, `tool-result`, `tool-cancelled`, size change, theme, display mode, `ui/open-link`, `ui/message`, and consent.
- Plugin management UI and a per-conversation `model_plugins` toggle.
- A first-party fixture plugin and a hostile fixture plugin in the e2e harness.
- CSP, sandbox, consent, axe, export, and restart evidence.

OUT:

- Remote HTTPS plugins, stdio/child-process plugins, OAuth, credentials in v1, a marketplace, plugin signing, or auto-update.
- Generic MCP tool discovery without an enabled plugin; a plugin's tools are never advertised globally.
- Arbitrary model HTML; the model can call a plugin tool but cannot author a widget.
- `ui/update-model-context` as an automatic model input (v2; v1 rejects it with a clear error).
- `ui/request-display-mode` `pip` (inline/fullscreen only), nested frames, downloads, modals, or camera/microphone/geolocation permissions.
- A JS/Python code runtime, a shell, or filesystem access for widgets.
- Changes to provider transport, the Eggsearch loop, attachment storage, or the run state machine.

## 6. Required production changes

### 6.1 Plugin configuration

`plugins.toml` under the configured local settings directory, mode `0600` on Unix:

```toml
[[plugin]]
id = "local-weather"
name = "Local weather"
url = "http://127.0.0.1:8765/mcp"
enabled = true
```

Validation:

- `id`: lowercase ASCII, 1–64 characters, `[a-z0-9_-]`, unique.
- `name`: 1–80 characters, no control characters.
- `url`: `http` only, loopback host (`127.0.0.1`, `::1`, or `localhost` resolving to loopback), explicit port, no userinfo/query/fragment, path allowed. Reject redirects and non-loopback resolution.
- No credentials in v1. If a later plugin needs one, it is an environment-variable reference stored write-only and excluded from API responses, exports, logs, and screenshots.
- The config is separate from `providers.toml`; removing a plugin never deletes conversations or widgets already rendered (they fall back).
- A plugin may be enabled but not connected; the UI shows the last error class, not a stack trace.

### 6.2 MCP client and extension capability

Add a client in `crates/eggui-integrations` (or a new `mcp.rs` module) with:

- MCP `initialize` advertising `io.modelcontextprotocol/ui` with `mimeTypes: ["text/html;profile=mcp-app"]`.
- Streamable HTTP transport. Prefer `rmcp` 3.x with the client and Streamable HTTP features. **Readiness gate:** verify on the published crate that the transport accepts a preconfigured `reqwest::Client` with redirects disabled, decompression disabled, a 10-second timeout, and a response-body cap. If it does not, implement a thin transport implementing `rmcp`'s `Transport` trait with the existing hardened `reqwest` pattern; do not inherit an unbounded transport.
- `tools/list`, `resources/list`, `resources/read`, `tools/call`, and `notifications/tools/list_changed` (the last may be ignored in v1).
- Parse `_meta.ui.resourceUri`, `_meta.ui.visibility`, `_meta.ui.csp`, `_meta.ui.permissions`, `_meta.ui.prefersBorder`, and `_meta.ui.domain` from the untyped `meta` maps. Validate `ui://` URIs, MIME, and CSP domains before use.
- Store the connection in an in-memory registry keyed by plugin id; reconnect on test or on a dropped connection. Do not hold a connection open when the plugin is disabled.
- Bound: 64 tools per plugin, 32 resources, 128 KiB tool schema JSON, 512 KiB UI resource, 64 KiB tool `content`, 256 KiB `structuredContent` + `_meta`.
- Never log tool arguments or results; log plugin id, tool name, duration, and outcome class.

### 6.3 Server routes

All routes are same-origin and inherit the existing Host/Origin checks.

| Route | Purpose |
|---|---|
| `GET /api/v1/plugins` | Configured plugins, enabled state, connection status, tool count |
| `POST /api/v1/plugins` | Add and test a plugin; returns discovery summary |
| `PATCH /api/v1/plugins/{id}` | Enable/disable or rename |
| `DELETE /api/v1/plugins/{id}` | Remove configuration; widgets fall back |
| `POST /api/v1/plugins/{id}/test` | Reconnect, list tools/resources, return a sanitized summary |
| `GET /api/v1/plugins/{id}/tools` | Sanitized model-visible and app-only tools with UI metadata |
| `GET /api/v1/plugins/{id}/ui/{resource}` | Fetch one `ui://` resource as `text/plain`, MIME-checked and capped |
| `POST /api/v1/plugins/{id}/call` | Proxy `tools/call` for the model-run path or a consented widget path |
| `POST /api/v1/plugins/{id}/ui-session` | Create a short-lived sandbox session (host origin, CSP, resource URI) |

- The UI resource route returns the HTML string to the app, not a navigable page. `Content-Type: text/plain; charset=utf-8`, `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`, 512 KiB cap, one resource per request.
- `{resource}` is an opaque, server-issued id resolved from the discovered resource list, not the raw `ui://` URI. Reject traversal, unknown ids, and non-`ui://` origins before reading.
- `ui-session` returns `{token, proxy_url, csp, permissions, resource_uri, expires_at_ms}` and stores the descriptor in memory for 5 minutes, bound to one iframe. The proxy page reads the descriptor from its own server by token; that same-origin read does not consume the session. A second iframe load with the same token is rejected while the first is active. The proxy does **not** rely on `document.referrer` (EggUI sends `Referrer-Policy: no-referrer`).
- The call route accepts `{tool, arguments, source: "model"|"widget", run_id?}`. It enforces the plugin/tool visibility, the run budget, argument size, and result caps. It never accepts a URL, a command, or a filesystem path.
- Route bodies are bounded to 256 KiB. Errors use the existing `ApiError` shape and do not include plugin HTML or credentials.

### 6.4 Tool advertisement and loop

- Add `conversations.model_plugins INTEGER NOT NULL DEFAULT 0` in `crates/eggui-store/migrations/0014_conversation_model_plugins.sql`, the next migration after M003. Default off. Include it in the summary/detail/PATCH and export with `serde(default)`.
- With the flag off, the request contains no plugin tools and no plugin is contacted for tool execution. Historical widget parts still render read-only from an enabled plugin, or fall back if it is absent. The flag governs new-run tool advertisement, not the display of stored widgets.
- With the flag on, advertise only tools from enabled, connected plugins whose `_meta.ui.visibility` includes `model` (or is absent, which defaults to model+app). Namespace as `plugin__<id>__<tool>`; reject a name collision or a name longer than 128 characters.
- Tool descriptions are capped at 2,048 characters and stripped of control characters. Parameter schemas are passed through only if they are a JSON object and under 128 KiB; otherwise the tool is not advertised and the UI shows why.
- The run budget becomes: 2 `web_search`, 2 `web_fetch`, 2 plugin calls, 4 provider requests total. The last provider request omits all tools. A call after a budget is a tool error, not a run failure.
- A plugin tool error returns a short `role: tool` message to the model. A connection failure returns a tool error and does not fail the run by itself.
- `content` text is the only part sent to the model; if it is empty, send `"Tool completed; the result is displayed in the interface."` Do not stringify `structuredContent` into the model.
- App-only tools (`visibility: ["app"]`) are never advertised to the model. A widget may call them through `POST /api/v1/plugins/{id}/call` with `source: "widget"`; the server rejects a model-only tool for that source.

### 6.5 Widget event, part and materialization

Add a non-terminal `GenerationEventKind::WidgetReady`:

```json
{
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
```

- `widget_id` is the tool call id; it is unique within a run and stable for replay.
- Cap the serialized event at 256 KiB. Reject an oversized result before persisting; return a tool error to the model instead.
- `input`, `content_text`, `structured_content`, and `meta` are JSON/text values, not strings of JSON. `content_text` is the joined text blocks from the tool result, capped at 64 KiB, used only for the text fallback. `ui_meta` contains only the sanitized `prefers_border`/`domain`/CSP summary needed by the renderer; the HTML is not in the event.
- The event is non-terminal and is never interpreted as assistant text.
- `commit_assistant_message` collects `WidgetReady` events for the run and appends one `{type:"widget", ...}` part per event after the text part. The part uses the same fields. This makes history, branch switching, replay, and export work without re-calling the plugin.
- The client renders a live widget when it sees `widget_ready` during a run, and a historical widget from the message part on load. It does not re-run the tool.
- The widget HTML is fetched by the app from `GET /api/v1/plugins/{id}/ui/{resource}` only when the widget is visible. It is cached in memory for the session; it is not stored in the database.

### 6.6 Sandbox listener, session and proxy

Start a second loopback listener (default `127.0.0.1:<app-port + 1>`, configurable via `--widget-port`). It serves only:

- `GET /sandbox.html?session=<token>` — the proxy page (static shell plus a server-rendered session meta)
- `GET /sandbox.js`
- `GET /healthz`

It must not mount the app router, static SPA, attachments, provider routes, or plugin API. It uses its own header builder (not `with_security_headers`) so it can set `frame-ancestors http://127.0.0.1:<app-port>` and a per-session CSP.

Session creation flow:

1. The app calls `POST /api/v1/plugins/{id}/ui-session` with the resource URI.
2. The server validates the plugin/resource, builds a CSP descriptor from `_meta.ui.csp`, stores `{token, host_origin, csp, permissions, resource_uri, expires_at_ms}`, and returns it.
3. The app embeds `<iframe src="http://127.0.0.1:<widget-port>/sandbox.html?session=<token>" sandbox="allow-scripts allow-same-origin allow-forms" title="Plugin widget: <name>">`.
4. The proxy page loads with a CSP header built from the session descriptor and a server-rendered, HTML-escaped session descriptor (a `data-` attribute or meta tag), not query text or `document.referrer`.
5. The proxy reads `{hostOrigin, csp, permissions}` from the meta tag; no network fetch. It rejects if the token is missing/expired, if `window.self === window.top`, or if `window.top` is accessible. This keeps `connect-src 'none'` on the proxy and the widget.
6. The proxy creates the inner iframe with `sandbox="allow-scripts"` (no `allow-same-origin`, forms, popups, modals, top-navigation, downloads). It uses `srcdoc` with a `<meta http-equiv="Content-Security-Policy">` injected into `<head>` before any script (if the widget has no `<head>`, prepend a minimal one; if it is not a full document, wrap it). The meta can only tighten the proxy header; both are applied. The opaque inner origin means the proxy validates the inner frame by `event.source === inner.contentWindow`, not by origin. For a plugin that cannot run without `allow-same-origin`/`document.write`, the host may opt in per plugin with a visible warning; the default is opaque.
7. The proxy posts `ui/notifications/sandbox-proxy-ready` to the app origin, validates every host message by `event.source === window.parent` and `event.origin === hostOrigin`, and relays JSON-RPC to the inner frame. It validates every inner message by `event.source === inner.contentWindow` (its origin is `null`) and relays it to the app with `postMessage(data, hostOrigin)`.
8. On teardown, the app sends `ui/resource-teardown`, then removes the iframe and expires the session.

Proxy CSP:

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

`'unsafe-inline'` is scoped to the proxy origin. It is not added to the app origin. Domain values are validated as `https`/`http` origins (or `wss` for connect) with no paths, credentials, wildcards beyond a leading `*.` label, or `*`.

App CSP change: add `frame-src http://127.0.0.1:<widget-port>` to the existing header. If the widget port is configurable, build the header from the configured value at startup, not a wildcard.

Gate: verify in Chromium, Firefox, and Safari that the per-widget `frame-src` permits the inner `srcdoc` frame. If a browser blocks it, use the reference host's no-`src` + `document.write` pattern inside the proxy and keep the opaque-origin requirement, or require a per-plugin `allow-same-origin` opt-in with a warning. Do not relax `frame-src` to `*`.

The second listener has no cookies and no session state beyond the in-memory sandbox sessions. It must pass a loopback-only bind check and the same invalid-Host rejection.

### 6.7 Client bridge and rendering

- Add `@modelcontextprotocol/ext-apps` (MIT; pin the 2.x version resolved at implementation) and its `@modelcontextprotocol/client`/`zod` peers. Import `AppBridge`, `PostMessageTransport`, `getToolUiResourceUri`, `RESOURCE_MIME_TYPE`, and `buildAllowAttribute` from `@modelcontextprotocol/ext-apps/app-bridge`.
- `PluginWidget.svelte` owns the iframe, the session, the bridge, the loading/error/fallback states, and the "Widget by <plugin>" label.
- Create `AppBridge(null, {name:"EggUI", version}, {openLinks:{}, serverTools:{}, logging:{}}, {hostContext:{theme, platform:"web", displayMode:"inline", availableDisplayModes:["inline","fullscreen"], containerDimensions:{width, maxHeight:1200}, styles:{variables: egguiHostVariables}, locale, timeZone}})`.
- `oninitialized`: send `tool-input` and `tool-result` from the message part. If the run is still streaming, wait for the result.
- Lifecycle: wait for `sandbox-proxy-ready`, then `await bridge.connect(new PostMessageTransport(proxyWindow, proxyWindow))`, then `await bridge.sendSandboxResourceReady({html, csp, permissions})`, then wait for `oninitialized` before sending input/result. The transport target/source is the proxy window, not the inner widget.
- `oncalltool`: show consent (first call per conversation, destructive always), then `POST /api/v1/plugins/{id}/call` with `source:"widget"`; return the MCP `CallToolResult` or a JSON-RPC error.
- `onmessage`: show a "Send to chat" card with editable text; on confirm, use the existing composer/send path. Never auto-send.
- `onopenlink`: `http`/`https` only; open with `noopener noreferrer`.
- `onsizechange`: set iframe height between 120 and 1200px; debounce; do not animate under reduced motion.
- `onrequestdisplaymode`: inline/fullscreen only; return the actual mode; fullscreen uses the existing dialog/sheet primitive.
- `onupdatemodelcontext`: reject with a clear "not supported" error in v1.
- `onloggingmessage`: record plugin id + level only, never the message body.
- On theme change: `sendHostContextChange({theme})`. On container resize: `sendHostContextChange({containerDimensions:{width, maxHeight:1200}})`.
- `PostMessageTransport` sends with `"*"` and validates only `event.source`; the proxy/host must also validate `event.origin` for host messages and use source validation for the opaque inner frame. Do not assume the transport checks origin.
- Fallback: if the plugin is disabled/missing, the resource fails MIME/size, or the bridge fails, render a text/table fallback from `structuredContent` and a "Widget unavailable" note. The answer remains readable.

### 6.8 Plugin management and consent UI

- Add a Plugins section under Settings (or a dedicated route) with: add (name + loopback URL), test/discover, enable/disable, remove, tool count, CSP domain summary, last error class.
- Add a per-conversation checkbox, "Let the model use plugins", in the context panel. It lists the enabled plugins and their tool counts. Default off. Turning it on does not connect a disabled plugin.
- Consent dialogs:
  - **Add plugin:** name, URL, tool count, declared network domains, "plugin code runs in a sandbox".
  - **Widget tool call:** tool name, a JSON argument preview (redacted/truncated), plugin name; remember for the run only.
  - **Destructive tool:** always confirm, even if remembered.
  - **Send to chat:** editable text, conversation, model; confirm sends through the existing path.
- Removal does not delete messages; widgets fall back.
- No plugin can add another plugin, change its own permissions, or open a settings route.

### 6.9 Caps and limits

| Limit | Value |
|---|---|
| Plugins configured | 8 |
| Tools per plugin | 64 |
| Tool schema JSON | 128 KiB |
| Tool arguments | 64 KiB |
| Tool `content` to model | 64 KiB |
| `structuredContent` + `meta` | 256 KiB |
| UI resource HTML | 512 KiB |
| Plugin calls per run | 2 |
| Provider requests per run | 4 total |
| Sandbox session lifetime | 5 minutes, one iframe |
| Widgets per message | 4 |
| Iframe height | 120–1200 px |
| Connection/read timeout | 10 s |

### 6.10 Export, import and replay

- Export format becomes 5 after M003. Include `widget_ready` events and `widget` parts. The importer accepts every earlier format and leaves widget data absent.
- Do not export plugin config, credentials, or widget HTML.
- Import validates plugin ids, resource URIs, part sizes, and event sequences; unknown plugins render the fallback. A malformed widget part is dropped with a counted warning, not a hard failure.
- Replay never re-calls a plugin. The stored `widget_ready` event and part are the only sources for rendering.
- If a plugin is removed and re-added with the same id, an old widget may render again; the UI labels it with the plugin name. It does not execute a tool on load.

## 7. Ordered work packages

### Work package A — config, client and discovery

Required changes: `plugins.toml`, validation, MCP client, extension capability, `test`/`tools` routes, in-memory registry.

Gate: confirm the resolved `rmcp`/transitive crates build on Rust 1.89.0 and record the release binary-size delta before adopting the client. If the MSRV is higher, pin an older compatible version or stop; do not bump the workspace toolchain.

Acceptance evidence: a loopback fixture server is discovered; a non-loopback URL is rejected; a redirect is not followed; an oversized tool schema is skipped; the client advertises `io.modelcontextprotocol/ui`; a plugin-down test returns a typed error.

### Work package B — tool loop, event and part

Required changes: `model_plugins` column, namespacing, visibility, budget, `WidgetReady`, `widget` part, materialization.

Acceptance evidence: with the flag off no plugin tool is advertised; with it on the model can call one; the event is persisted before the run terminal; a restart materializes the same part; a third plugin call is a tool error; `structuredContent` is absent from the follow-up provider request.

### Work package C — sandbox listener and proxy

Required changes: second listener, session route, static proxy, CSP header, self-tests, app `frame-src`.

Acceptance evidence: the proxy loads in an iframe; the session token is bound to one iframe and a second load is rejected; an expired token is rejected; `window.top` is inaccessible; a rogue origin cannot post to the proxy; the app CSP has only the new `frame-src`; the proxy origin has no API route; the inner `srcdoc` frame is created in Chromium, Firefox, and Safari or the recorded fallback is used.

### Work package D — bridge and widget rendering

Required changes: `PluginWidget`, `AppBridge`, `PostMessageTransport`, tool input/result, size/theme/display mode, `ui/open-link`, `ui/message`, fallback.

Acceptance evidence: a benign fixture widget renders, receives input/result, resizes, and opens a link; a denied `ui/message` does not send; a missing result shows a loading/error state; a missing plugin shows the fallback.

### Work package E — management and consent UI

Required changes: Plugins settings, add/test/enable/remove, per-conversation toggle, consent dialogs, destructive handling.

Acceptance evidence: a plugin can be added, tested, enabled, disabled, and removed; the toggle is off by default; the first widget call asks for consent; a destructive call always asks; removal leaves the message readable.

### Work package F — hostile fixtures, export and accessibility

Required changes: benign + hostile fixture plugins, e2e, export/import, axe, 390px, dark.

Hostile fixture attempts:

- `fetch("http://127.0.0.1:<app-port>/api/v1/conversations")` → blocked by `connect-src 'none'`.
- `window.top.document` / `parent.document` → blocked by the opaque origin.
- `parent.postMessage({jsonrpc:"2.0",method:"ui/message",...},"*")` → rejected by the proxy's host-origin/source checks.
- `window.open("javascript:alert(1)")` → rejected by `ui/open-link` and sandbox.
- A 2 MiB resource → rejected by the size cap.
- A tool call to a model-only tool from the widget → rejected by visibility.
- A second destructive call → forced consent.
- A 10 s CPU loop → iframe removed; the app stays responsive.

Acceptance evidence: all blocked; no CSP console error; axe has no serious/critical findings; export/import renders the fallback or the widget with the plugin configured; no secret/HTML in the export.

## 8. Failure, cancellation, restart and contention semantics

- Plugin down during discovery: typed error, no partial tool list. Existing chat works.
- Plugin down during a run: the call returns a tool error; the model may continue; the run can complete.
- Widget resource failure: widget error; the message part remains; a later load retries the resource.
- Proxy failure: widget error; the app and other messages are unaffected.
- Stop/cancel: the run cancels; an in-flight plugin call is aborted if the transport supports it; the widget is removed or left in a terminal state; no consent is remembered beyond the run.
- Restart mid-run: existing `interrupted` semantics. `widget_ready` events before the crash replay; no plugin call is retried.
- A second send while active: existing rejection.
- Plugin call budget exhausted: tool error; the last provider request omits tools; the run may complete.
- Two widgets for the same plugin: separate sessions, separate iframes, sequential tool calls.
- Removing a plugin while a widget is visible: the iframe is torn down on the next navigation; the stored part remains and falls back.
- The second listener failing to bind: startup fails with a clear error; ordinary chat without plugins is not silently degraded. (Alternatively, start lazily on first plugin enable; choose one and document it. This plan chooses startup failure only when plugins are enabled, and lazy start otherwise.)

## 9. Compatibility and migration

- One additive boolean column (`model_plugins`, default off).
- One new non-terminal event variant and one new message part type; export format bump. Older binaries reject newer journals/exports, consistent with the existing format rule.
- `plugins.toml` is new and separate from `providers.toml`. Removing it does not affect conversations.
- The app CSP changes only by `frame-src` for the loopback proxy origin. The proxy origin is new and serves no app data.
- No provider, Eggsearch, attachment, or run-state change.
- Platform: the second listener is loopback-only on macOS/Linux. Windows remains unclaimed.

## 10. Required tests

Focused:

- Config: valid/invalid ids, duplicate ids, non-loopback hosts, IPv6 loopback, userinfo/query/fragment, missing port, redirect, timeout.
- Discovery: tools with/without `_meta.ui`, app-only, unknown MIME, oversized resource, oversized schema, duplicate names, 65 tools.
- Extension: initialize contains `io.modelcontextprotocol/ui`; a server without it still works text-only.
- Loop: flag off no tools; flag on namespaced tools; visibility; budget; third call; flag off mid-run? (a run snapshot keeps the admitted tools); tool error continues; `content` only to model; `structuredContent` to widget.
- Event/part: serialization, cap, replay, materialization, branch switch, restart, export/import, malformed part.
- Sandbox: session binding/expiry, origin/source validation, `window.top` self-test, CSP header, MIME/size, `frame-ancestors`, no API route, rogue page.
- Widget: input/result, size, theme, fullscreen, open link, message confirm/deny, tool consent, destructive, teardown.
- Security: the hostile fixture list; `javascript:`; a tool name collision; a prototype-polluting argument; a 10 MB body; a 2 MB resource; a model-only tool from a widget.
- Accessibility: iframe title, focus, loading/error, dialog focus trap, 390px, reduced motion.

Broad:

- Rust: existing suite plus plugin routes, loop, event/part, export/import.
- Playwright: fixture plugin end-to-end, hostile fixture, plugin down, restart, export/import, 390px, dark, axe, CSP.
- Regression: M001–M003, chat, branches, attachments, search, Eggsearch.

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

The e2e harness starts the fixture MCP Apps server on loopback and sets the widget port. No live third-party plugin is contacted in CI. Record the exact `rmcp` version and features resolved.

## 12. Documentation updates

`architecture/in-chat-ui.md` (plugin flow, sandbox, CSP, consent, caps), `architecture/runtime-and-http.md` (second listener), `architecture/generation-event-v1.md` (the new variant; keep the envelope `version: 1`, follow the Integration M002 precedent, and document that older binaries cannot read newer journals), `architecture/search-and-export.md` (format bump), `architecture/supported-features.md`, `docs/local-operations.md` (plugin configuration, ports, troubleshooting), and the subsystem roadmap/registry at closure. State the loopback-only limit, the no-stdio/no-remote limit, and the sandbox default.

## 13. Acceptance criteria

The owner can add a loopback MCP Apps plugin, test it, enable it for a conversation, ask a question, and see a sandboxed widget render from a model-invoked tool. The widget cannot read the app origin, reach an undeclared network, or call a model-only tool. A widget-initiated message requires confirmation. A plugin failure leaves chat usable. The widget survives reload, branch switch, and export/import through the stored event/part, without re-calling the plugin. The application-shell CSP is unchanged except `frame-src`. No secret or HTML is exported.

## 14. Stop conditions

Stop if the app origin must allow `'unsafe-inline'`/`'unsafe-eval'` or a sandbox escape. Stop if the proxy cannot be isolated on a different origin or cannot validate the host through a server-issued session (EggUI sends `no-referrer`). Stop if `rmcp` cannot enforce redirects/timeouts/body caps/extension capability and a minimal transport would exceed the milestone. Stop if a plugin requires remote HTTPS, stdio, OAuth, or camera/microphone/geolocation in v1; defer it. Stop if the event/part requires mutating an existing message or re-calling a plugin on replay. Stop if consent can be bypassed by the widget or the browser.

## 15. Closure evidence required

`plans/closure/ui/004-status.md` with: the `rmcp` version/features and the transport decision; config/discovery fixtures; a model→tool→widget transcript; the persisted event/part; reload/branch/replay evidence; sandbox origin/CSP headers; the hostile fixture results; consent allow/deny/destructive evidence; export/import with a missing plugin; 390px/dark screenshots; axe/CSP results; restart and plugin-down evidence; the exact commands/results. Recommendation `closed` requires the hostile-fixture, CSP, consent, and replay gates.

## 16. Handoff notes

This milestone is the trust-boundary gate for third-party UI. Do not extend it with remote/stdio plugins, `ui/update-model-context`, or a marketplace in the same pass. Those are separate ADRs.

If the `rmcp` gate fails, keep the milestone blocked rather than shipping an unbounded transport. A minimal Streamable HTTP client in `eggui-integrations` is acceptable only if it reuses the existing hardened `reqwest` builder and is covered by the same refusal tests.
