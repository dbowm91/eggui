# In-chat UI M004 Closure — MCP Apps host

Status: **closed with known limits** (2026-11-08)

Plan: [In-chat UI M004](../../implementation/ui/004-mcp-apps-host.md)

ADR: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md)

Roadmap: [in-chat UI roadmap](../../subsystems/in-chat-ui-roadmap.md)

Implementation state: uncommitted `feat/in-chat-ui-m001-m004` working tree at closure; no commit or merge was performed for this documentation pass.

Baseline: In-chat UI M001–M003 closed; schema 14; export format 5 when widget data exists.

## Scope

M004 added a loopback-only MCP Apps host behind a per-conversation opt-in. Delivered:

- `plugins.toml` under the config directory, mode `0600`, loopback `http` URLs only, no credentials, separate from `providers.toml`.
- Migration `0014_conversation_model_plugins.sql` adds `conversations.model_plugins` (default 0).
- A thin hardened MCP Streamable HTTP client in `crates/eggui-server/src/plugins.rs`: MCP `initialize` with the `io.modelcontextprotocol/ui` extension and `text/html;profile=mcp-app`, `tools/list`, `resources/list`, `resources/read`, `tools/call`, redirects disabled, decompression disabled, a 10 s request timeout, a 5 s connect timeout, explicit discovery/call body caps, and loopback pinning.
- Routes under `/api/v1/plugins` (list/add, patch/delete, test, tools, UI resource, call, `ui-session`), all same-origin and body-bounded.
- A second loopback listener defaulting to the app port + 1, configurable with `--widget-port` or `EGGUI_WIDGET_PORT`. It serves only `GET /sandbox.html?session=<token>`, `GET /sandbox.js`, and `GET /healthz`.
- One-iframe, five-minute in-memory sandbox sessions with a server-rendered, HTML-escaped descriptor and a per-session CSP.
- An app-shell CSP addition of exactly `frame-src <widget origin>`; no `'unsafe-inline'`, `'unsafe-eval'`, nonce, hash, or remote asset is added to the app origin.
- A non-terminal `widget_ready` generation event and a portable `widget` message part, materialized from the persisted event and replayed without re-calling the plugin.
- Model-visible/app-only tool visibility, namespacing as `plugin__<id>__<tool>`, a two-plugin-call run cap, and a four-widget-per-message cap.
- Plugin settings (add/test/enable/disable/remove), a per-conversation `model_plugins` toggle (default off), and widget consent dialogs.
- `structuredContent` and `_meta` stay widget-only; only the tool's `content` text returns to the model. Export format 5 carries the event and part but never plugin config or widget HTML.

**Material divergences:**

- **Thin hardened client instead of `rmcp`.** The plan permitted a minimal Streamable HTTP client in `eggui-integrations` only if it reused the hardened `reqwest` pattern and passed the same refusal tests. The implementation put the client in `eggui-server/src/plugins.rs` and reused the provider hardening pattern. It is not a general MCP transport: no SSE worker, no long-lived connection, and only the request subset this host needs. `rmcp` was not adopted.
- **Provider-request budget.** The plan's fixed four-provider-request budget predates M009–M011. The shipped run uses the ADR-0005 adaptive Standard/Thorough budget and adds the two-plugin-call cap; plugin calls are tool errors after the cap and do not fail the run.
- **Browser gates.** The plan asked for Chromium, Firefox, and Safari verification of the inner `srcdoc` frame. Only Chromium was run.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Private loopback-only `plugins.toml`, unique ids, no credentials | `plugins.rs` config load/save; `plugin_ids_and_urls_are_restricted_to_loopback_http`, `config_rejects_duplicates_non_loopback_and_missing_ports`, `config_is_private_validated_and_round_trips`, `at_most_eight_plugins_are_accepted` |
| Hardened transport: redirects, decompression, timeouts, body caps | `McpClient` builder in `plugins.rs`; `redirects_are_not_followed_and_report_a_typed_class`, `discovery_times_out_with_a_typed_class`, `a_down_plugin_returns_a_transport_class`, `sse_responses_are_parsed_and_filtered_by_request_id`; `oversized_and_hostile_resources_are_refused_before_caching` |
| MCP Apps extension capability | `initialize_params_carry_the_ui_extension_capability`; `UI_EXTENSION` and `UI_MIME` |
| Discovery, UI metadata, visibility, caps | `discovery_reads_tools_resources_and_ui_meta`, `discovery_without_ui_keeps_text_tools`, `unknown_resource_mime_is_not_discovered`, `oversized_tool_schema_is_not_advertised`, `tools_are_capped_at_sixty_four_and_duplicates_collapse`, `discovery_ignores_unknown_mime_and_app_only_visibility_is_preserved`, `a_tool_pointing_at_an_unlisted_resource_becomes_text_only` |
| `model_plugins` default off; tools advertised only when opted in | Migration `0014_conversation_model_plugins.sql`; `plugin_tools_are_advertised_only_when_the_flag_is_on`, `a_plugin_run_advertises_namespaced_tools_only_when_opted_in` |
| Two plugin calls per run; visibility and argument hostility are tool errors | `MAX_PLUGIN_CALLS_PER_RUN = 2`; `plugin_call_budget_visibility_and_argument_hostility_are_tool_errors` |
| `content` only to the model; `structuredContent`/`_meta` widget-only | `call_results_keep_structured_content_out_of_content_text`; the model tool message uses `content_text` only |
| `widget_ready` event, `widget` part, materialization and replay | `GenerationEventKind::WidgetReady` in `crates/eggui-core/src/lib.rs`; `widget_parts_for_run` in `crates/eggui-store/src/lib.rs`; `plugin_call_persists_widget_event_part_and_replays_without_the_plugin`; `widget_events_and_parts_export_at_format_five_and_round_trip` |
| Plugin failure returns a tool message and does not fail the run | `plugin_failure_returns_a_tool_message_and_does_not_fail_the_run`; `tool_errors_are_results_not_transport_failures` |
| Same-origin bounded routes; widget cannot call a model-only tool | `plugin_routes_bound_bodies_and_reject_a_widget_model_only_call`, `plugin_management_routes_add_patch_and_delete`, `widget_source_reaches_app_only_tools_and_model_source_does_not` |
| App CSP adds only `frame-src` for the exact widget origin | `app_csp`/`BASE_APP_CSP`; `app_csp_adds_only_frame_src_for_the_exact_widget_origin`, `app_csp_gains_only_the_widget_frame_src_when_configured` |
| Second listener default app + 1 and loopback-only | `parse_widget_bind`; `widget_bind_defaults_to_app_port_plus_one_and_stays_loopback`; `--widget-port` and `EGGUI_WIDGET_PORT` |
| Sandbox serves only three routes and rejects a foreign host | `sandbox_origin_serves_only_three_routes_and_rejects_a_foreign_host`; `sandbox.rs` |
| Session is bound to one iframe, expires after five minutes, and escapes descriptor fields | `session_is_bound_to_one_iframe_and_reports_missing_or_expired`, `page_escapes_every_descriptor_field`, `sandbox_page_is_one_session_with_the_session_csp` |
| Per-session CSP lists only validated domains plus the app origin | `proxy_csp_lists_only_validated_domains_and_the_app_origin`; `csp_domains_accept_origins_and_reject_paths_wildcards_and_credentials` |
| `ui-session` returns a bound proxy URL and requires a running sandbox | `ui_session_is_a_bound_proxy_url_with_the_widget_csp`, `ui_session_requires_a_running_sandbox` |
| Startup policy: enabled plugin requires the sandbox; otherwise chat still works | `start_sandbox` path in `main.rs`; `a_busy_widget_port_is_reported_to_startup` |
| Widget part parsing, four-widget cap and fallbacks | `web/src/lib/plugins.ts`; `plugins.test.ts` "parses bounded widget parts", "caps widgets per message", "builds a live widget from a widget_ready event"; `plugin-widget.test.ts` fallbacks and four-part cap |
| Bridge lifecycle, consent, messages, links, size/display mode, teardown | `web/src/lib/plugin-bridge.ts`; `plugin-bridge.test.ts` lifecycle, consent (once per ordinary tool, always for destructive-looking), message confirm/deny, `http`/`https` links, size clamp, display mode, `update-model-context` rejection, teardown |
| Plugin settings add/test/enable/disable/remove | `PluginSettings.svelte`; `plugin-settings.test.ts`; browser settings test |
| Export format 5, no HTML or credentials | `widget_events_and_parts_export_at_format_five_and_round_trip` asserts the part carries the resource URI and no `<html`; plugin config is not in `ExportData` |
| No environment proxy can reroute loopback plugin RPC | `McpClient` uses `.no_proxy()`; `proxy_environment_cannot_reroute_loopback_plugin_rpc` sets `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY` and still discovers the loopback fixture |
| App-only visibility survives a missing/unlisted UI resource | `parse_tool_visibility` is independent of resource resolution; `app_only_visibility_survives_a_missing_or_unlisted_ui_resource` |
| Sandbox sessions are released on teardown, not just expiry | `SandboxSessions::release`, `PluginHost::release_ui_session`, `DELETE /api/v1/plugins/{id}/ui-session/{token}`, `PluginWidget.teardown`; `released_sessions_free_their_slot_and_are_bound_to_the_plugin` |
| Interrupted runs replay persisted widgets without re-calling the plugin | `app.replayRunWidgets` uses the run journal; `replays widget_ready events from an interrupted run without a tool call`; the partial article renders when only widgets exist |

## Verification

Run on the working tree at closure:

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  295 passed (eggui-core 11, eggui-integrations 25, eggui-server 197,
  eggui-store 62); 0 failed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  25 files, 286 tests passed

npm --prefix web run build
  passed; main JS 1,402.21 kB / 425.09 kB gzip, lazy app-bridge
  240.41 kB / 62.35 kB gzip, CSS 123.84 kB / 22.52 kB gzip,
  data-worker 27.95 kB / 10,210 B gzip

EGGUI_E2E_PORT=4185 npm --prefix web run test:e2e
  35 tests passed in Chromium; the plugin spec passed 3/3:
  "fixture plugin renders a sandboxed widget, survives reload, and falls
  back after removal"
  "hostile widget cannot reach the app origin, top window, or model
  context"
  "settings add, test, enable, disable, and remove a loopback plugin"
```

The plugin browser suite started the fixture MCP Apps server on 4176 and the widget sandbox on 4175. The benign test asserted the nested sandbox frame, the tool `content` text, the widget `structuredContent`, tool input, reload from the stored part without a second plugin call, host-mediated resize and fullscreen, `http`/`https` link opening, an editable send-to-chat card followed by the existing confirmation dialog, a 390px dark viewport without overflow, and fallback after disabling and removing the plugin. The hostile test asserted a blocked app-origin fetch, blocked top-window access, rejected model-context update, no app-conversation requests from the widget, and a widget message that only opens the consent card. The settings test covered add, test, enable, disable, and remove with the review dialogs.

## Browser evidence

Screenshots are committed under `plans/closure/ui/004/screenshots`:

- `widget-desktop-light.png` (1280×720) — benign fixture widget with its tool result in light theme.
- `widget-mobile-dark.png` (390×844) — the same stored widget after reload at mobile width in dark theme.
- `hostile-blocked.png` (1280×720) — hostile fixture showing its blocked fetch/top-window/context probes.

No desktop-dark screenshot was captured for M004.

## Focused test summary

The passing suites include config validation and permissions, redirect/timeout/body-cap refusal, extension capability, discovery and visibility, the plugin-call budget, argument hostility, `structuredContent` exclusion, event/part materialization and replay, export format 5, route isolation, session binding and expiry, per-session CSP, page escaping, app `frame-src`, the bridge lifecycle and consent, widget fallbacks, and the settings lifecycle. No separate filtered Rust run was performed for this record.

## Known limits

- **Real-provider tool/widget smoke passed (2026-11-08).** The live `muse-spark-1.3-contributor` run `8c8627ff-e368-4b9e-b0d5-6c17f7ee719c` on conversation `672f5e3f-b94c-4359-b341-ddddac7c6356` called `plugin__fixture__weather` with `{location: "Berlin"}`, journaled `widget_ready` at sequence 5, and materialized one `widget` part with content, `structuredContent`, `_meta`, and `ui_meta`; the fixture recorded exactly one tool call. The browser render/e2e path is separately covered by the fixture and hostile specs.
- Browser evidence is Chromium only. The plan's Firefox and Safari `srcdoc`/`frame-src` gate was not run.
- Fullscreen is a CSS overlay with `role="dialog"` and `aria-modal="true"`; it moves focus into the container and closes on Escape, but it does not implement a complete focus trap.
- Widget tool calls are consent-gated for the first call per conversation, and destructive-looking calls always confirm. The destructive test is a client-side name/description heuristic (`delete|remove|destroy|write|send|update|create|drop|reset|execute|post|put|patch|run`), not a server-enforced annotation.
- The MCP client is a narrow request subset, not a general MCP transport. No SSE worker, long-lived connection, remote HTTPS, stdio, OAuth, credentials, marketplace, or plugin signing exists.
- Plugin configuration is not included in backups or exports; removing `plugins.toml` does not delete conversations, and stored widgets fall back.
- Branch switch and export/import with a missing plugin are store/component-tested; the browser suite covers reload and fallback after removal, not a full export/import round-trip.
- Restart and plugin-down behavior is unit-tested; no browser restart test was run.
- Windows remains unsupported and unclaimed. The second listener is loopback-only on macOS/Linux.
- No desktop-dark M004 screenshot was captured.
- A widget that enters a CPU loop after `ui/initialize` is not removed by a post-initialization watchdog. The app thread stays responsive because the widget is in its own frame/process, but the iframe remains until teardown or navigation. The plan's hostile CPU-loop fixture is therefore an accepted deviation, not a passing test.

## Recommendation

**Closed with known limits.** The loopback plugin config, hardened client, discovery and visibility rules, tool loop, `widget_ready`/`widget` contract, second listener, sandbox session and CSP, consent, fallbacks, settings lifecycle, hostile-fixture behavior, export format 5, and the live provider tool/widget smoke meet the plan. The thin client is the plan's permitted fallback and is recorded as a material divergence. The post-initialization CPU-loop watchdog and non-Chromium browser coverage remain the outstanding limits.
