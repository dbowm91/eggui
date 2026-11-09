# In-chat UI Milestone 006 — Widget host lifecycle and trust

Status: **proposed — not authorized** (2026-11-09). This document plans the work; it does not authorize implementation. No implementation has begun.

Repository baseline: `f068987` on `main` (2026-11-09), schema 14, export format 5.

Source roadmap: [`plans/subsystems/in-chat-ui-roadmap.md`](../../subsystems/in-chat-ui-roadmap.md)

Long-term requirements: [`plans/000-long-term-specification.md`](../../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../../002-long-term-roadmap.md), governance [`plans/003-planning-process.md`](../../003-planning-process.md).

Applicable ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md) authorizes the loopback MCP Apps host and its consent rule; [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) governs the loopback runtime; [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) governs the CSP and primitives. No new ADR is required: this plan keeps the one-origin/two-frame model, the same routes, and the same capability. If `ui/update-model-context` is later pursued, it requires a separate ADR because it changes what a widget can contribute to model context.

Primary class: correctness / infrastructure

Companion plans: M005 is a soft predecessor that edits the same components; land M005 first to avoid conflicts. M007 is a soft successor for computed-data feedback and snapshots; it assumes the session and mount behavior defined here.

## 1. Objective

Make the MCP Apps host behave correctly in the situations an owner actually reaches: a long conversation with many widgets, a plugin that updates its UI, a widget that finishes and asks to close, a widget that opens links, and a server log that currently cannot explain a failure. Concretely: opening a history does not create one iframe per widget ever sent; a widget mounts once, not twice, per run; a session slot is never the reason a widget silently disappears; a resource update is not masked by a stale cache; a plugin closing its widget is not reported as a failure; and a denied or deferred action is explicit rather than guessed from a name.

This is a lifecycle and trust pass. It adds no widget capability and changes no schema, event, part, export, or CSP.

## 2. Readiness and dependencies

HARD: In-chat UI M004 is closed. ADR-0010 is accepted. The sandbox listener, the `widget_ready` event, the `widget` part, the fixture plugin, and the hostile fixture all exist.

INTERFACE: the sandbox session descriptor and proxy; the `AppBridge` handlers; the `plugins.toml` discovery structs; the `PluginWidget` phases; the conversation refresh path.

SOFT: M005 (chrome and fullscreen refactor) and M007 (snapshot and worker changes). Neither is a hard dependency, but all three touch `PluginWidget.svelte` and `MessageList.svelte`; sequence them to keep diffs reviewable.

OPERATIONAL: Chromium required. The lazy-mount work is also the practical baseline for a future Firefox/Safari run; this plan does not claim those browsers. No new dependency is planned.

## 3. Current implementation evidence

Inspected at `f068987`.

- Every message renders eagerly (`web/src/lib/components/chat/MessageList.svelte:41`), and every `PluginWidget` starts its session in `onMount` (`web/src/lib/components/chat/PluginWidget.svelte:336-360`, `:179-277`). `SandboxSessions` refuses the 33rd concurrent session (`crates/eggui-server/src/sandbox.rs:39`, `:88-104`); the failure surfaces as "The widget sandbox is not available." (`crates/eggui-server/src/plugins.rs:149`).
- A live widget is rendered inside the `isGenerating` article (`MessageList.svelte:70-76`). On completion the article unmounts, the stored message mounts a new `PluginWidget` (`web/src/lib/components/chat/MessageItem.svelte:75-77`), and the iframe, session, and local widget state are recreated. `liveWidgets` is populated at `web/src/lib/app-state.svelte.ts:2020` and the conversation is refreshed at `:2054`.
- The UI-resource cache is an LRU of 16 with no TTL (`plugins.rs:61`, `:1714-1790`, eviction at `:1775`). It is not invalidated on `patch`, reconnect, or delete.
- The client HTML cache is declared in the instance script (`PluginWidget.svelte:31`), so each widget instance fetches the resource again.
- The proxy URL is always `http://127.0.0.1:<app+1>` (`plugins.rs:1896`). Opening EggUI from another device or a non-loopback bind leaves the iframe pointing at that device's loopback.
- `onrequestteardown` maps to `onTeardown`, which is wired to `fallback('The plugin closed this widget.')` (`web/src/lib/plugin-bridge.ts:211`, `PluginWidget.svelte:174`). A normal close is rendered as "Widget unavailable".
- Consent is name-based (`web/src/lib/plugins.ts:36-38`), approvals are keyed by conversation+plugin+tool and cleared on conversation switch (`web/src/lib/app-state.svelte.ts:1175-1177`), and the dialog does not state the scope.
- `ui/open-link` opens any http(s) URL with no confirmation or throttle (`plugin-bridge.ts:190-202`). `ui/update-model-context` always throws (`:204-206`). `ui/logging` keeps only the level (`:207-210`).
- A tool whose `_meta.ui.resourceUri` is not present in `resources/list` silently degrades to a text-only tool (`plugins.rs:1040-1055`).
- Tool calls are traced with duration and outcome (`plugins.rs:1687-1703`); session create/claim/release/reject and client fallback reasons are not logged.

## 4. Invariants that must not regress

- The app origin still executes no plugin HTML; the proxy is still a separate loopback origin; the inner frame is still opaque (`allow-scripts` only). No CSP change.
- Sessions stay bound to one iframe. No session is reused by two widgets, and an active session is never evicted.
- Plugin HTML is still MIME-checked, size-capped, cached only in memory, and never persisted or exported.
- A widget failure, a busy sandbox, or a missing plugin does not fail the run and does not hide the answer.
- Consent still precedes every widget-initiated tool call. A destructive tool still always asks. A denial is explicit.
- `ui/update-model-context` remains rejected until a separate ADR; this plan must not silently accept it.
- `structuredContent`/`_meta` remain widget-only and never enter provider context.
- The owner can always tell why a widget is not rendering: disabled, missing, busy, closed, or failed, with a next action.
- No new network surface: no new route, no telemetry endpoint, no remote request.

## 5. Scope

IN:

- Lazy mount for plugin iframes and query-backed charts; a bounded mounted-widget set.
- Session budget, eviction of unclaimed sessions, and a typed busy error with a retry.
- Resource-cache TTL and invalidation; one shared client HTML cache.
- A distinct "closed by plugin" state with reopen.
- One mount per widget per run: defer the interactive iframe until the run is terminal.
- Consent from MCP tool annotations and an explicit once/chat scope.
- Link-origin throttling and visible attribution.
- Widget log retention and host-side session/cache tracing.
- Tool-declared resources that are not in `resources/list`.
- A clear loopback-only message for non-local access.

OUT:

- Computed-data summaries for the model, A2UI chart snapshots, worker parse caching, snapshot retry, and catalog/prompt parity (M007).
- `ui/update-model-context` support (requires a new ADR; keep the clear rejection).
- A general plugin marketplace, remote/stdio plugins, OAuth, or credentials.
- A second browser matrix, a CPU-loop watchdog, or a plugin process supervisor.
- Any CSP, schema, event, part, or export change.
- Persistent "always allow" consent across restarts.

## 6. Required production changes

### 6.1 Lazy mount for widgets and query charts

- Add one small `LazyMount` wrapper (or a Svelte action) that renders a fixed-height placeholder and mounts its child when the placeholder is within 400px of the viewport. It must be usable in `MessageList` and `MessageItem`.
- Apply it to every `PluginWidget` and to `ChartView` instances that carry `data.query` (the expensive path: worker parse, snapshot write). Inline-value charts may mount immediately; they are cheap and their layout is already bounded.
- The placeholder reserves the expected height (chart: the 280px plot plus caption chrome; widget: the current `DEFAULT_WIDGET_HEIGHT`) so scrolling does not jump when the real content mounts.
- Mark the placeholder `aria-busy="true"` and give it a short label; once mounted, the real component carries its own semantics. Do not put a focusable control in the placeholder.
- Track mounted plugin widgets in a module-level registry with a `lastVisibleAt` timestamp. Cap mounted widget iframes at 24. When a new widget would exceed the cap, unmount the least recently visible widget that is currently off-screen, release its sandbox session, and replace it with a placeholder that says "Widget unloaded to save memory" and offers Reload. Do not evict a widget that is intersecting the viewport.
- Keep computed chart results in memory after the first run; do not evict charts. A chart that scrolls away remains rendered.
- The cap is a client policy, independent of the server cap in 6.2.

Gate: a conversation with 40 stored widgets creates sessions only for the widgets near the viewport, never more than 24 mounted, and scrolling mounts the next widget without a layout jump. A 40-widget conversation opens without the "sandbox is not available" state.

### 6.2 Session budget and typed busy state

- Raise `MAX_SESSIONS` from 32 to 64. Sessions remain in-memory, five minutes, one iframe.
- On create, purge expired sessions as today. If still at the cap, evict the oldest session in `Awaiting` state **only if it is older than 30 seconds** (a likely abandoned create); never evict a recent `Awaiting` load in flight, and never evict `Active`.
- If no `Awaiting` session exists, return a new typed `PluginError::SandboxBusy` with HTTP 429 and a `retry_after_ms` value (2,000). The UI shows "The widget sandbox is busy. Retry in a moment." with a Retry button; it does not show the generic unavailable card.
- The client retries once automatically after `retry_after_ms` for a busy response, then leaves the manual Retry.
- Record the reason on the tracing span (6.9): `created`, `evicted_awaiting`, `busy`.
- Keep the release path: unmount sends `release_ui_session` and removes the iframe.

Gate: 64 active sessions then a 65th returns busy; an expired session is purged first; an abandoned `Awaiting` session older than 30 seconds is evicted; a recent `Awaiting` session and every `Active` session are never selected for eviction; the client renders the retry state and succeeds on the next attempt.

### 6.3 Resource-cache TTL and invalidation

- Add `RESOURCE_CACHE_TTL_MS = 10 * 60 * 1000`. `read_ui_resource` treats an entry older than the TTL as a miss, refetches, and replaces it. The LRU limit of 16 stays.
- Invalidate every entry for a plugin on `patch` (including enable/disable), `test`/reconnect, and `delete`. The cache key remains `(plugin_id, resource_id)`.
- Keep the URI equality check (`cached.uri == resource_uri`) as the guard against a re-discovered resource reusing an id.
- Do not cache a failed read.

Gate: a resource read twice within the TTL hits the cache; after the TTL it refetches; a `patch` or `test` forces a refetch on the next read; a disabled plugin cannot serve from cache.

### 6.4 One shared client HTML cache

- Move `htmlCache` out of the component instance into a module-level cache keyed by `pluginId:resourceId`, with a 10-minute TTL, a 16-entry LRU, and a `clearWidgetHtmlCache()` export for tests.
- Keep the same fetch path (`app.pluginWidgetHtml`), abort behavior, and 512 KiB server cap.
- Do not cache a failed fetch.

Gate: two widgets from the same plugin in one conversation make one HTML request; a reload within the TTL serves from memory; an expired entry refetches; the hostile-resource cap still applies.

### 6.5 Teardown is a closed state, not a failure

- Add `phase: 'closed'` to `PluginWidget`. `onrequestteardown` calls a new `close()` that tears down the bridge/iframe, releases the session, and sets `phase = 'closed'`; it never sets `failure` and never renders `PluginWidgetFallback`'s error title.
- Render a compact closed card with the plugin name, the widget's `content_text` (bounded), the structured fallback table when available, and a "Reopen" button that calls `setup()` with a fresh session. Announce the close with `role="status"`.
- Add a Reload icon control to the plugin header in the ready and fallback states. Reload tears down the bridge/iframe, releases the session, and calls `setup()` with a fresh session; it does not force a server resource refresh (the 10-minute cache TTL in 6.3 governs staleness) and it does not re-run the tool. Reopen and Reload share the setup path but differ in copy and in the state they start from.
- Keep the widget part in the message; reopening or reloading must not re-run the tool.
- The "Live" badge and prop are removed as part of 6.6; a closed widget is never live.

Gate: a fixture that requests teardown shows "Widget closed" (not "unavailable"), the answer stays readable, and Reopen renders the widget again without a new tool call; Reload creates a fresh session and iframe without a tool call and leaves the message part unchanged.

### 6.6 One mount per widget per run

The current live widget is destroyed and recreated when the assistant message commits, which resets the iframe and doubles the session and HTML cost. Reparenting an iframe resets it, and a fixed overlay host adds layout and accessibility risk disproportionate to the benefit.

Decision: mount the interactive iframe only when the widget is in its final container.

- While `isGenerating`, render a `WidgetReadyCard` for each `widget_ready` part: plugin name, `content_text` (bounded, two lines), and "Interactive widget will appear when the answer finishes." It is not interactive and creates no sandbox session.
- On `completed`, the stored message renders the widget exactly once.
- On `cancelled` or `interrupted`, the terminal partial article renders the widget once from `liveWidgets`; it is the final container for that run.
- A `failed` run may have committed a partial assistant message (the store commits on some failure codes). In that case the stored message is the final container; the partial article must not render a second copy of the same widget. Guard the partial article on "no committed message for this run" or filter the widget ids already present in the stored message.
- Remove the `live` prop and badge from `PluginWidget`; remove the `live` branch usage in the streaming article.
- Keep the `widget_ready` event, part, replay, and export semantics unchanged. The card is a client presentation of the same event.
- Document the tradeoff: a widget is not interactive for the remaining seconds of the run. This is preferred to losing form state and paying a second session at commit.

Gate: a fixture run that emits `widget_ready` before completion creates zero sessions while streaming and exactly one after completion; the widget's local input survives an unrelated conversation refresh; a cancelled run still renders the widget from its live parts.

### 6.7 Consent from tool annotations and explicit scope

- Parse MCP tool `annotations` from the discovery response: `readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint` (all optional booleans). Expose them on the public tool summary and the client `PluginTool` type.
- `isDestructiveTool(name, description, annotations)`:
  - `annotations.destructiveHint === true` → destructive.
  - `annotations.readOnlyHint === true` → not destructive.
  - Otherwise fall back to the existing name/description heuristic.
- The consent dialog shows the tool name, the redacted/truncated argument preview, the plugin name, the declared domains, and the annotation badge ("Read-only" or "Consequential").
- Change `confirmCall` from a boolean to a scope result: `'once' | 'chat' | 'deny'`.
  - "Allow once" runs the call without storing an approval.
  - "Allow in this chat" stores the key in the existing per-conversation set; the set is still cleared on conversation switch.
  - "Deny" throws the existing error.
  - A destructive call always asks and offers only "Allow once" and "Deny"; it is never granted for the chat.
- Add `readOnlyHint` tool calls to the same flow; the first call in a chat still asks.
- Update the dialog copy so the scope is visible before the click.

Gate: a tool annotated read-only takes the non-destructive path; a tool annotated destructive always asks even after a chat approval; "Allow once" does not persist; "Allow in this chat" persists for the next call and is cleared by switching conversations.

### 6.8 Link attribution and throttle

- Keep the http(s)-only rule and `noopener,noreferrer`.
- Track opens per widget and origin in memory. Allow at most 5 opens per 60 seconds per widget; the sixth returns a JSON-RPC error that the widget can display ("Too many links opened; wait a moment.").
- Show a host toast on the first open per plugin in a conversation: "Plugin “<name>” opened <origin>." The toast is informational; no async confirmation is added because awaiting a dialog breaks the browser's user-gesture requirement for `window.open`, and pre-opening a blank tab is worse.
- Record the origin (scheme + host + port, no path/query) in the widget's bounded log line.
- If `window.open` returns `null` (popup blocked), throw a JSON-RPC error with a clear message instead of reporting success.

Gate: five opens succeed, the sixth is refused with an error; the toast shows the origin; a blocked popup returns an error; `javascript:` and non-http schemes are still rejected.

### 6.9 Widget log retention and host observability

- `ui/logging`: keep the level and a bounded message (200 chars) in a per-widget ring buffer of 50 entries. Never print a raw message to the server log.
- Show the last three entries in the closed/fallback card behind a "Widget log" `<details>`, and `console.debug` them only when a dev flag is set (`import.meta.env.DEV`).
- Server tracing, fields only (no HTML, arguments, or secrets):
  - `sandbox session` events: `created`, `evicted_awaiting`, `busy`, `claimed`, `released`, `expired`, `rejected`, with `plugin_id` and, where useful, `age_ms`.
  - `ui resource` events: `hit`, `miss`, `expired`, `invalidated`, with `plugin_id`.
  - Plugin-down and resource-read failures keep their existing typed error class.
- No new route or metrics endpoint; tracing is the local operator's diagnostic surface.

Gate: a widget log line appears in the card and not in the server log; a busy session emits one tracing event with a reason; a cache expiry emits `expired`.

### 6.10 Tool-declared resources that are not listed

- In `parse_tool_ui`, when the `resourceUri` is valid but absent from `resources/list`, keep the UI metadata with a synthetic id `uri:<first 16 hex of sha256(uri)>` and mark it declared-only. Do not drop the tool's app visibility.
- In `read_ui_resource` and `create_ui_session`, resolve a synthetic id by URI, read it through the plugin's MCP session, validate the MCP Apps MIME and 512 KiB cap, and cache it under the synthetic id.
- The opaque id in `/api/v1/plugins/{id}/ui/{resource}` remains URL-safe; the client does not see the raw URI unless the tool metadata already exposed it.
- Only URIs declared by an enabled tool's `_meta.ui.resourceUri` are accepted; a client-supplied arbitrary URI is still rejected.

Gate: a fixture tool points at a resource that is not in `resources/list`; the widget renders; an undeclared `ui://` URI requested directly is rejected with the existing not-found class.

### 6.11 Loopback-only access is explained

- Add `isLoopbackHost(hostname)` for `127.0.0.1`, `::1`, `localhost`, and `[::1]`.
- In `PluginWidget.setup`, when the page is not on a loopback host, render a closed/fallback state that says "Plugin widgets require opening EggUI at localhost." and do not call the session API. This replaces an opaque sandbox error in the common LAN case.
- Document the limitation in local operations; do not attempt to derive the widget origin from the request host in this milestone.

Gate: a non-loopback host renders the explanation without a network request; localhost is unaffected.

## 7. Ordered work packages

### Work package A — mount and sessions

Changes: 6.1, 6.2.

Evidence: 40-widget fixture conversation; session count stays under the mounted cap; busy retry; eviction of awaiting sessions; no layout jump on scroll.

### Work package B — caches

Changes: 6.3, 6.4.

Evidence: TTL hit/miss; invalidation on patch/test/delete; two widgets share one client fetch; disabled plugin cannot serve from cache.

### Work package C — state semantics

Changes: 6.5, 6.6.

Evidence: teardown shows closed and reopens; one session per run; cancelled run renders the widget; no "Live" badge remains.

### Work package D — trust UX

Changes: 6.7, 6.8, 6.9.

Evidence: annotation precedence; once/chat/deny; destructive always asks; link throttle and toast; log retention and tracing.

### Work package E — compatibility and docs

Changes: 6.10, 6.11, docs, fixtures, gates.

Evidence: unlisted resource fixture renders; undeclared URI rejected; non-loopback explanation; full command set.

## 8. Failure, cancellation, restart, and contention semantics

- Sandbox busy: typed 429; automatic retry once, then a visible Retry. The message and other widgets are unaffected.
- Session expiry while mounted: the iframe stays loaded; a remount after eviction or reload creates a new session. An expired token on a fresh load returns the existing 410 and shows the retry state.
- Plugin disabled or removed while a widget is visible: the existing behavior stays; the iframe is torn down on the next navigation, and the stored part falls back. The cache is invalidated immediately.
- Plugin closes a widget: closed state, reopen available, no tool re-run.
- Run cancelled or failed: the terminal partial article renders the widget once from live parts. If the run never emitted a widget part, nothing is shown.
- Two widgets from one plugin: separate sessions, separate iframes, sequential tool calls. The shared HTML cache reduces fetches but never shares a session.
- Navigation or conversation switch: mounted widgets unmount, sessions release, approvals clear, logs are dropped.
- Restart mid-run: existing interrupted semantics. No session survives the process; the stored part renders after reload with a fresh session.
- A second tab: the server cap is global. The client cap is per tab. A busy response is possible and is handled.
- Opening a link: throttle and attribution only; a blocked popup is an error, not a silent success.

## 9. Compatibility and migration

- No database migration, export-format change, event/part change, route addition, or CSP change.
- `MAX_SESSIONS` is runtime policy, not persisted.
- The synthetic resource id is internal and derived; older stored widget parts reference the URI and resolve through the plugin as today.
- The consent result type and annotations are client/server additive; older stored parts carry no annotations.
- The live-widget presentation change is documented; it does not change the event, part, replay, or export.
- The loopback check is presentation-only.
- A plugin that relies on `document.write` or `allow-same-origin` is still out of scope.

## 10. Required tests

Focused:

- Lazy mount: 40 widgets; IntersectionObserver thresholds; placeholder height; mounted cap; LRU eviction and reload; no session for an off-screen widget.
- Sessions: cap, purge, abandoned-awaiting eviction (older than 30 s), recent-awaiting protection, busy error, retry, active never evicted, release on unmount.
- Cache: TTL, invalidation on patch/test/delete, URI guard, LRU, shared client fetch, failure not cached.
- Teardown: closed state, reopen, no tool call, log visibility.
- Mount continuity: zero sessions while streaming, one after completion; cancelled and failed partial messages; no duplicate iframe; input survives an unrelated refresh.
- Consent: annotation precedence; once/chat/deny; destructive always; clear on conversation switch; dialog copy.
- Links: five open, sixth refused, blocked popup error, scheme rejection, toast origin.
- Logging: ring buffer cap, fallback display, no server log body.
- Unlisted resource: fixture render, undeclared URI rejection, MIME/size.
- Loopback: non-local explanation, no request.

Broad:

- Rust: existing suite plus session/cache/annotation tests and the fixture plugin modes.
- Web: `svelte-check`, Vitest, build.
- Playwright: the existing plugin, hostile, chart, and memory specs, with the new lifecycle fixture, 390px, dark, axe.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
EGGUI_E2E_PORT=4177 npm --prefix web run test:e2e
```

Run a single spec from `web/` with `npx playwright test e2e/<spec>.ts --reporter=line`.

## 12. Documentation updates

- `architecture/in-chat-ui.md`: session cap/eviction/busy (§2.3, §7), lazy mount and the mounted cap (§3.3), one mount per run (§3.3), resource cache TTL (§7), teardown state (§3.2/§7), consent annotations and scope (§7), link throttle (§7), logging and tracing (§7), unlisted resources (§7), and the localhost limitation.
- `architecture/runtime-and-http.md`: session lifecycle and tracing fields; no new route.
- `docs/local-operations.md`: loopback-only widget access and what to do when opening EggUI from another device.
- New closure evidence at implementation; do not edit closed M001–M004 records.

## 13. Acceptance criteria

A conversation with 40 widgets opens without a sandbox failure, mounts only what is near the viewport, and mounts the rest on scroll without layout jumps. A session is never silently unavailable; a busy sandbox is a retryable state. A plugin update is visible without a server restart. One `widget_ready` produces one iframe and one session per run. A plugin that closes its widget shows "closed" and can be reopened. The first widget tool call asks with a visible once/chat scope; a destructive call always asks; a read-only annotation avoids the warning. A widget cannot flood the browser with tabs. A widget log line is available in the UI and absent from the server log. A tool-declared resource renders even when it is not in `resources/list`. Opening EggUI from another device explains the localhost requirement.

No schema, event, part, route, export, or CSP change. The hostile fixture and the existing consent, chart, memory, and incognito regressions stay green.

## 14. Stop conditions

- Lazy mounting cannot reserve stable height and causes scroll jumps; stop and add explicit per-widget height estimates before shipping.
- The LRU would evict a widget the owner is interacting with, or cannot tell intersecting from off-screen reliably; stop and reduce the policy to "never evict", accepting a higher memory bound.
- A busy error cannot be returned without changing the existing plugin route contract or exposing sandbox internals; stop and keep the cap warning client-side.
- Consent scope cannot be represented without persisting an approval across restarts; stop at once/chat and record the limit.
- `ui/open-link` throttling cannot return an error the widget can observe; stop and document that links are unthrottled rather than shipping a silent drop.
- The unlisted-resource path would require accepting an arbitrary client URI or skipping the MIME check; stop.
- Any change requires a schema, event, part, export, or CSP change; stop and split it.

## 15. Closure evidence required

`plans/closure/ui/006-status.md` with: the exact commit; a requirements-to-evidence matrix for 6.1–6.11; a 40-widget conversation trace showing mount and session counts; the busy retry; cache hit/miss/invalidation logs; teardown and reopen; the one-session-per-run evidence; consent once/chat/destructive and link throttle; the unlisted-resource fixture; the non-loopback message; the hostile fixture; the standard command set and counts; and a note on what remains untested.

Recommendation `closed` requires the mount/session, one-mount, teardown, cache-invalidation, consent, and hostile gates.

## 16. Handoff notes

This is the plan that makes the host survivable in a long conversation. Do not expand it into a plugin manager or a second sandbox origin. The riskiest change is 6.6: it changes when a widget becomes interactive, so confirm the tradeoff with the owner before implementation and update the architecture doc in the same commit.

If M005 has not landed, the chrome edits in this plan are limited to the badge removal and the closed/ready cards; do not duplicate M005's header redesign.
