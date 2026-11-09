# In-chat UI M006 Closure — Widget host lifecycle and trust

Status: **closed with known limits** (2026-11-09)

Plan: [In-chat UI M006](../../implementation/ui/006-widget-host-lifecycle.md)

ADR: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md); [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) governs the CSP and accessible primitives. `ui/update-model-context` is not authorized by either ADR.

Roadmap: [in-chat UI roadmap](../../subsystems/in-chat-ui-roadmap.md)

Implementation state: committed at `859fe47` (`feat(ui): in-chat widget surface polish, host lifecycle, and data feedback`) on `feat/in-chat-ui-m005-m007`. The documentation and Playwright coverage referenced here are uncommitted working-tree changes at closure; no commit or merge was performed for this documentation pass.

Baseline: In-chat UI M001–M004 closed with known limits; M005 landed earlier in the same implementation commit; schema 14; export format 5 when widget data exists.

## Scope

M006 makes the MCP Apps host survivable in a long conversation and honest about trust. It adds no route, stored field, or export change. Delivered:

- `LazyMount.svelte`: a fixed-height, `aria-busy` placeholder that mounts its child within 400 px of the viewport; applied to every `PluginWidget` and to closed `ChartView` segments that carry `data.query` (inline-value charts stay eager).
- `widget-mount-registry.ts`: a module-level registry with `lastVisibleAt`, a `MAX_MOUNTED_WIDGETS = 24` cap, eviction of the least recently visible off-screen widget, a "Widget unloaded to save memory" card with Reload, and a release path. Charts are never evicted.
- Session policy: `MAX_SESSIONS` raised to 64, `ABANDONED_AWAITING_MS = 30_000`, purge of expired sessions before the cap, eviction of only an abandoned `Awaiting` session, and a typed `PluginError::SandboxBusy` with HTTP 429 and `retry_after_ms: 2000` when nothing is eligible. `Active` sessions are never evicted.
- Resource-cache TTL: `RESOURCE_CACHE_TTL_MS = 10 minutes` with refetch and replacement on expiry, the existing 16-entry LRU and URI guard, invalidation on patch/test/reconnect/delete, and no caching of a failed read.
- One shared client HTML cache keyed by `pluginId:resourceId` with a 10-minute TTL, a 16-entry LRU, in-flight sharing, and `clearWidgetHtmlCache()`.
- A closed state: `phase = 'closed'`, a compact closed card with bounded `content_text`, the structured fallback table, `role="status"`, Reopen, and a header Reload control. Neither re-runs the tool.
- One mount per widget per run: a non-interactive `WidgetReadyCard` while the answer streams, exactly one iframe after completion, and the terminal partial article as the single container for cancelled/interrupted/failed runs. The `live` prop and badge are removed.
- Tool-annotation consent: `ToolAnnotations` parsed and published, `destructiveHint`/`readOnlyHint` precedence over the name heuristic, a once/chat/deny scope, and a destructive call that always asks and never offers chat scope.
- Link attribution and throttle: five opens per 60 seconds per widget, a first-open toast naming the plugin and origin, and a JSON-RPC error for a refused or blocked open.
- Widget log retention: 50 entries at 200 characters per widget, the newest three in the closed/fallback card, and no server-side logging of the message body.
- Tool-declared resources that `resources/list` omits, resolved through a synthetic `uri:<16 hex>` id; and a loopback-only explanation that avoids an opaque sandbox error on a LAN host name.

**Material divergences:**

- **`ui/open-link` does not use the literal `noopener,noreferrer` feature string.** Both features make `window.open` return `null` even on success, which would misreport every successful link as a blocked popup. `PluginWidget.openExternalLink` opens the URL directly with `window.open(url, '_blank')`, nulls `opened.opener` synchronously, and relies on the app document's existing `Referrer-Policy: no-referrer` (`with_security_headers` in `crates/eggui-server/src/main.rs`). The `null` return therefore still means "blocked", so the blocked-popup error remains meaningful, and the cross-origin `opener` assignment is tolerated if the WindowProxy refuses it.
- **The `MAX_SESSIONS` cap is runtime policy, not persisted state.** Sessions remain in memory, last five minutes, and die with the process; no database column, migration, or export field records them. A second tab shares the same server budget while the mounted cap is per tab.
- **The 40-widget conversation trace is component evidence, not a browser trace.** The plan's §15 asked for a 40-widget conversation trace with mount and session counts. The shipped evidence is `lazy-mount.test.ts` (placeholder height, near-viewport mount, unloaded card), `widget-mount-registry.test.ts` (cap, LRU eviction, intersecting widgets never evicted, release), and `plugin-widget.test.ts` "lazy-mounts a stored widget only when it nears the viewport". No browser fixture renders 40 widgets.
- **Browser evidence is Chromium only, at 1280×720 light.** The plan's broad browser expectation included the new lifecycle fixture at 390 px and in dark theme with an axe scan. The shipped milestone tests run at the default desktop viewport in light theme and do not run axe; the existing plugin and hostile specs (which do include a dark/390 px pass and an axe scan on the ordinary widget card) still pass.

**No cross-cutting contract changed.** No schema migration, export-format bump, event or part change, route addition, CSP change, or provider-context change was made. `ui/update-model-context` remains rejected pending a new ADR.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| 6.1 Lazy mount for widgets and query charts, reserved height, bounded mounted set, eviction with reload, charts never evicted | `web/src/lib/components/chat/LazyMount.svelte`; `web/src/lib/widget-mount-registry.ts` (`MAX_MOUNTED_WIDGETS = 24`, `lastVisibleAt`); `MessageBody.svelte` marks only closed `data.query` chart segments lazy and `MessageItem`/`MessageList` wrap widgets; `lazy-mount.test.ts` "reserves a fixed height and withholds the child until it is near the viewport", "mounts immediately when IntersectionObserver is unavailable", "shows the unloaded card when the mounted cap evicts an off-screen widget"; `widget-mount-registry.test.ts` all five tests; `plugin-widget.test.ts` "lazy-mounts a stored widget only when it nears the viewport" |
| 6.2 Session budget and typed busy state: 64 sessions, purge first, evict only abandoned `Awaiting`, 429 with `retry_after_ms`, client retry then manual Retry | `MAX_SESSIONS`, `ABANDONED_AWAITING_MS`, `SANDBOX_BUSY_RETRY_AFTER_MS` in `crates/eggui-server/src/sandbox.rs`; `PluginError::SandboxBusy` carries 429 and `retry_after_ms` in `plugins.rs`; `sessions_are_bounded`, `expired_sessions_are_purged_before_the_cap_is_applied`, `abandoned_awaiting_sessions_are_evicted_at_the_cap`, `recent_awaiting_loads_are_never_evicted`, `active_sessions_are_never_selected_for_eviction`, `a_full_session_budget_returns_a_typed_429_with_retry_after`; `plugin-widget.test.ts` "retries once automatically after retry_after_ms, then shows Retry" and "succeeds on the automatic retry after a busy response" |
| 6.3 Resource-cache TTL and invalidation, URI guard, LRU, failed reads not cached | `RESOURCE_CACHE_TTL_MS` and the cache in `plugins.rs`; `resource_cache_serves_hits_expires_and_guards_the_uri`, `resource_cache_lru_keeps_the_most_recently_used_entry`, `ui_resource_ttl_refetches_after_expiry`, `patch_test_and_delete_invalidate_cached_resources`, `a_failed_resource_read_is_not_cached` |
| 6.4 One shared client HTML cache with TTL, LRU, in-flight sharing, no failure caching | `web/src/lib/widget-html-cache.ts`; `widget-html-cache.test.ts` all five tests; `plugin-widget.test.ts` "shares one HTML request across two widgets from one plugin" and "does not cache a failed widget HTML fetch" |
| 6.5 Teardown is a closed state, not a failure; Reopen and Reload with a fresh session and no tool call | `close()`/`setup()`/closed card in `PluginWidget.svelte`; `plugin-widget.test.ts` "shows a closed card instead of the unavailable card when the plugin requests teardown", "announces the closed state with role=\"status\"", "reopens with a fresh session without calling a tool", "offers Reload in the fallback state", "reloads with a fresh session without a tool call or a part change". Browser test "a plugin-requested teardown shows a closed state and reopens without a tool call" keeps the fixture's control call count at 1 across close and reopen and asserts no `plugin-widget-fallback` |
| 6.6 One mount per widget per run: ready card while streaming, one iframe after completion, partial article once, Live badge removed | `WidgetReadyCard.svelte`; `MessageList.svelte` filters live widgets already present in committed messages; `message-list.test.ts` "renders a non-interactive ready card while streaming and creates no session", "mounts the widget exactly once after completion", "renders the widget once from live parts for a cancelled run", "does not duplicate the widget when a failed run committed a partial message", "keeps the mounted widget and its local input across an unrelated conversation refresh"; browser test "a widget-ready part shows a non-interactive card while streaming and one iframe after completion" |
| 6.7 Consent from tool annotations and explicit once/chat scope | `ToolAnnotations` and `parse_tool_annotations` in `plugins.rs`; `tool_annotations_are_parsed_and_malformed_values_are_none`, `public_tool_annotations_serialize_as_mcp_camel_case`, `annotation_precedence_inputs_survive_discovery`; `plugins.ts` precedence and consent copy tests ("treats consequential tool names as destructive", "gives destructiveHint precedence over the name heuristic", "lets readOnlyHint override a destructive-looking name", "lets destructiveHint win when both hints are declared", "labels the effective consent class", "composes bounded multi-line consent copy with the scope visible"); `ConsentDecision` (`'once'`, `'chat'`, or `'deny'`) in `plugin-bridge.ts`; `plugin-widget.test.ts` consent block. Browser test "the first widget tool call asks with a scope and a destructive call always asks" verifies the dialog contents, chat-scope persistence, and that a destructive call offers no chat scope |
| 6.8 Link attribution and throttle: five per 60 s per widget, sixth refused, blocked popup is an error, toast names the origin, scheme rejection kept | `web/src/lib/link-throttle.ts` (`LINK_OPEN_LIMIT = 5`, `LINK_OPEN_WINDOW_MS = 60_000`); `link-throttle.test.ts` all five tests; `openExternalLink` in `PluginWidget.svelte`; `plugin-widget.test.ts` "announces a first open with the plugin name and origin", "returns null when the browser blocks the popup", "opens the target directly and drops the opener"; browser test "the sixth link from one widget within a minute is refused and displayed" |
| 6.9 Widget log retention and host observability: 50-entry ring, 200-char bound, newest three in the card, no server log body, tracing fields | `web/src/lib/widget-log.ts`; `WidgetLogDetails.svelte`; `widget-log.test.ts` all five tests (including "never writes to the console itself, so nothing reaches the server log"); `plugin-widget.test.ts` log visibility in the closed and fallback cards. `sandbox.rs` emits `sandbox session` with `action` `created`/`evicted_awaiting`/`busy`/`claimed`/`released`/`expired`/`rejected` plus `plugin_id` and `age_ms`; `plugins.rs` emits `ui resource` `hit`/`miss`/`expired`/`invalidated`. No test captures the tracing output; the calls and fields were inspected in code |
| 6.10 Tool-declared resources that `resources/list` omits, synthetic `uri:<16 hex>` id, MIME and size checks, arbitrary URIs rejected | `synthetic_resource_id` and `parse_tool_ui` in `plugins.rs`; resolution in `read_ui_resource` and `create_ui_session`; `a_tool_pointing_at_an_unlisted_resource_keeps_a_synthetic_id`, `read_ui_resource_resolves_a_declared_unlisted_uri`, `declared_unlisted_resources_enforce_mime_and_size_before_caching`, `an_undeclared_ui_uri_is_rejected_with_not_found`, `a_declared_unlisted_resource_keeps_app_visibility_and_a_synthetic_id`; browser test "a tool-declared resource that resources/list omits renders a widget" also asserts exactly one tool call |
| 6.11 Loopback-only access explained without a network request | `isLoopbackHost` in `web/src/lib/plugins.ts`; `PluginWidget.setup` guard; `plugins.test.ts` "accepts only the four loopback host forms"; `plugin-widget.test.ts` "explains the localhost requirement off loopback and makes no request" and "proceeds normally from localhost"; `docs/local-operations.md` "Widgets require localhost" and the troubleshooting entry |

## Verification

One gate run covered all three M005–M007 records. Run on the working tree at closure:

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  319 passed (eggui-core 11, eggui-integrations 25, eggui-server 221,
  eggui-store 62); 0 failed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  33 files, 399 tests passed

npm --prefix web run build
  passed; main JS 1,395.93 kB / 425.91 kB gzip, app-bridge 240.41 kB /
  62.35 kB gzip, CSS 126.77 kB / 22.91 kB gzip

cd web && EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
  48 tests: 48 passed in 1.6 minutes
  aaa-setup 1/1, foundation 27/27, memory 3/3, plugins 3/3,
  ui-milestones 14/14 (M005 5/5, M006 5/5, M007 4/4)
```

The M006 browser tests are "a plugin-requested teardown shows a closed state and reopens without a tool call", "the first widget tool call asks with a scope and a destructive call always asks", "the sixth link from one widget within a minute is refused and displayed", "a tool-declared resource that resources/list omits renders a widget", and "a widget-ready part shows a non-interactive card while streaming and one iframe after completion"; all five passed.

The first closure run failed one assertion outside these plans: `foundation.spec.ts` asserted the literal `19 models found` while the e2e mock provider now serves 25 models after the six fixtures this coverage line added. The assertion now derives the count from the fixture's `/v1/models` response, so a future fixture cannot break it, and the rerun above is clean.

No separate filtered Rust run was performed for this record.

## Browser evidence

Screenshots are under `plans/closure/ui/006/screenshots`, all 1280×720 full-page Chromium shots from the run above:

- `widget-ready-card-streaming.png` — the non-interactive ready card with no iframe while the answer streams.
- `widget-after-completion.png` — the same widget mounted once after completion.
- `widget-closed.png` — the closed card after a plugin-requested teardown, with the answer still readable.
- `widget-reopened.png` — the reopened widget with a fresh session and no second tool call.
- `consent-dialog.png` — the first tool call with tool name, preview, plugin, domain, scope, and read-only badge.
- `link-throttle-refused.png` — the sixth link refused with the visible error and the count held at five.
- `unlisted-widget.png` — a widget whose resource is absent from `resources/list`.

No browser screenshot exists for the 40-widget conversation, the busy-retry state, or the non-loopback explanation; those are component-tested.

## Focused test summary

The passing suites include lazy mount and the 24-widget cap with LRU eviction and release, all session-cap and eviction cases plus the typed 429, resource-cache hit/expiry/invalidation/LRU/failure, the shared HTML cache, the closed/reopen/reload path, one-mount-per-run including the failed-run duplicate guard, annotation precedence and the once/chat/deny dialog, link throttle and blocked-popup handling, log retention, synthetic unlisted resources and undeclared-URI rejection, and the loopback guard. Tracing fields and the 40-widget browser trace are not asserted (see Known limits).

## Known limits

- **Chromium only, desktop light, no axe on the new views.** No Firefox or Safari run; the new lifecycle screens are 1280×720 light. The plan's 390 px, dark-theme, and axe expectations for the new lifecycle fixture were not covered. The pre-existing `plugins.spec.ts` dark/390 px and axe coverage of the ordinary widget card still passes.
- **No 40-widget conversation trace.** The plan's §15 trace is replaced by unit and component tests: the placeholder height, the near-viewport threshold, the cap of 24, eviction of only off-screen widgets, and the unloaded card with Reload. No frame or session count was recorded from a browser with 40 widgets.
- **Tracing is not test-asserted.** `sandbox session` and `ui resource` events exist with the documented `action`/`plugin_id`/`age_ms` fields, but no test captures a subscriber and asserts "one event with a reason" or `expired`. Observability is inspected at the call sites, not proven by a test.
- **The busy retry has component evidence only.** The 429 and `retry_after_ms` are Rust-tested, and the automatic retry plus manual Retry are `plugin-widget.test.ts` cases; no browser test exhausts 64 sessions.
- **The non-loopback message is component-tested.** A Playwright page always loads on loopback, so the "Plugin widgets require opening EggUI at localhost." state is asserted in `plugin-widget.test.ts` with no session request, not in the browser suite.
- **Session cap and caches are in-memory.** No restart persistence, and a second tab shares the server session budget while the mounted cap is per tab.
- **Cache TTLs are not time-travel-tested end to end.** `ui_resource_ttl_refetches_after_expiry` backdates the entry, and the client cache tests inject a clock; no browser test waits ten minutes.
- **The plan's `ui/update-model-context` exclusion holds.** The bridge still rejects the request; no test claims otherwise.
- Windows remains unsupported and unclaimed.

## Recommendation

**Closed with known limits.** The mount/session, one-mount, teardown, cache-invalidation, consent, unlisted-resource, loopback, and hostile-fixture gates are met: the teardown, consent, link-throttle, unlisted-resource, and one-iframe browser tests pass, the session and cache behavior is Rust-tested, and the hostile plugin spec still passes. The direct `window.open` with synchronous `opener` nulling is a recorded divergence required to keep the blocked-popup error meaningful. The missing 40-widget browser trace, the untested tracing assertions, the component-only busy/non-loopback evidence, and Chromium-only coverage remain the outstanding limits.
