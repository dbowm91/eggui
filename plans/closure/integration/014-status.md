# Integration M014 — Accessibility-first browser tool: closure record

Status: **closed**, 2026-11-17, at schema 37 with no migration. Nine
`browser_*` tools drive a real, owner-installed Chrome-family browser in
ordinary chat: navigate, back, snapshot, click, type, press, wait, screenshot
and upload. A dedicated profile under the data directory owns cookies and
logins; a URL policy refuses non-web schemes, credentials in the URL and
private, link-local and unique-local addresses on every navigation and every
redirect hop; no tool types into a password field; no model-authored JavaScript
exists; and no browser process outlives its run.

Plan: [014-accessibility-first-browser-tool](../../implementation/integration/014-accessibility-first-browser-tool.md).
Source roadmap: [integration-roadmap](../../subsystems/integration-roadmap.md).
Authority: [ADR-0022](../../adrs/ADR-0022-browser-automation-boundary.md)
(accepted 2026-11-17), with [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(search budgets), [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md)
(untrusted content), [ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md)
(bot grants), [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog)
and [ADR-0023](../../adrs/ADR-0023-general-mcp-client.md) (the family entry
that M014 replaces).

Baseline: `b357b2f`, schema 37, clean tree. The M014 diff is additive on top of
the four preceding work-tool milestones; the Attachments M005 documents, Coding
M009 workspace tools, Tools M001 catalog and Integration M015 MCP client are
preserved. No migration, no schema change, no route removed.

## The WP1 spike

Run against the installed Google Chrome **157.0.8103.40** on macOS 26.6.2
(arm64), before any implementation code:

```
"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
  --headless=new --remote-debugging-port=0 \
  --user-data-dir=<scratch>/profile --no-first-run --no-default-browser-check \
  --disable-extensions --disk-cache-dir=<scratch>/cache about:blank
```

Proven in that order: the port and browser path from `DevToolsActivePort`,
a raw websocket handshake and CDP request/response with ids, `Page.navigate` to
a local fixture, `Accessibility.getFullAXTree` (17 nodes), a click by
`backendDOMNodeId` through `DOM.getBoxModel` + `Input.dispatchMouseEvent`, text
entry through `Input.insertText` after clicking the field, and the fixture's own
script reporting `Submitted widgets`. Three behaviours the plan depends on were
proven in the same spike:

- A password input has AX role `textbox` with no password flag; `type=password`
  is only visible through `DOM.getAttributes`, and a click-focused password
  field is refused before any input event.
- `Fetch.enable` pauses the first document request *and* the 302 hop; failing
  the hop with `BlockedByClient` stops the private load and leaves
  `chrome-error://chromewebdata/` as the committed URL.
- `Page.setDownloadBehavior` captures a `download`-attribute click into a
  directory, and `Page.captureScreenshot` returns a PNG.

Chrome's `/json/version` returns a port-less `webSocketDebuggerUrl` when the
debugging port is 0, so the port is always read from `DevToolsActivePort` and
never from the HTTP endpoint or a port scan.

Killing the spike process left no helper running (`pgrep -f user-data-dir=…`
returned nothing), which became the lifecycle assertion in the tests.

## What changed

| Area | Change |
|---|---|
| Module | `crates/eggui-server/src/browser/` (new): `mod.rs` (budgets, typed refusals, the profile lease), `cdp.rs`, `launch.rs`, `url_policy.rs`, `snapshot.rs`, `session.rs`, `deliver.rs`, `tools.rs`. |
| CDP | Hand-rolled websocket framing (masking, fragmentation, ping/pong, 8 MiB frame and 16 MiB message ceilings), request ids, 30 s call timeout, a bounded event channel and a reader task. No `tungstenite`, no `chromiumoxide`, no Node. |
| Launch | Chrome/Chromium/Edge/Brave discovery in `/Applications` and `PATH`, `EGGUI_BROWSER_BINARY` override, `--remote-debugging-port=0` with `DevToolsActivePort`, a `0700` profile, a per-run cache directory, and `Browser.close` → grace → kill → reap → run-directory removal. |
| Policy | `url_policy.rs`: `http`/`https` only, no userinfo, a resolvable host, the resolved address classified (loopback, RFC1918, link-local, unique-local, unspecified, multicast, CGNAT, benchmarking, documentation) and an owner `host`/`host:port` allowlist. Applied before `Page.navigate` and on every paused document request, which covers redirects and script-initiated top-level navigations. |
| Snapshot | `snapshot.rs`: AX tree → bounded text (`#e12 role "name" [flags] @x,y WxH`), refs for actionable roles only, 64 KiB cap with a marker, `query` filter over role/name/text that keeps ancestors and the matched subtree, control-character stripping. |
| Actions | `session.rs`: navigate, back, click by ref, type (click-to-focus, password refusal), press (closed key set), wait (load/selector/text without page JS), screenshot, upload via `DOM.setFileInputFiles`, download capture. Page evaluation is one private enum (`document.title`, `location.href`, `document.readyState`). |
| Budgets | `BrowserRunState`: 40 actions, 4 screenshots, 64 KiB per snapshot, 1 MiB snapshot text per run, 10 minutes, one session per profile (`browser_busy` for a second conversation). |
| Catalog | `tools/catalog.rs`: the `browser` family entry is replaced by nine exact entries, all `default_enabled: false`, `surfaces: CHAT`, requirement `BrowserReady`; `BrowserReady` is `ToolAvailability.browser_ready` (master switch **and** an installed browser). |
| Settings | `app_settings`: `browser_enabled`, `browser_headed`, `browser_attach_live`, `browser_allowed_hosts` (all default off/empty), `GET /api/v1/settings` fields and `PATCH` validation, `POST /api/v1/browser/profile/reset`. |
| Web | `BrowserSettings.svelte` (new) mounted as its own Settings section; `api.ts` and `app-state.svelte.ts` fields, four setters and the reset; `browser-settings.test.ts` (8 tests). |
| Gate | `web/e2e/browser-m014.spec.ts` (5 tests) and fixture routes in `web/e2e/mock-provider.mjs`; the fixture site is served on the mock provider's origin so the gate stays inside the four assigned ports. |
| Docs | `architecture/browser.md` (new), `architecture/search-integration.md` (one line), the roadmap, the registry and this record. |

## Requirements-to-evidence matrix

| Requirement (plan §12/§9) | Evidence |
|---|---|
| Nine tools, closed surface, default off, ordinary chat only | `browser::tools::tests::the_surface_is_exactly_nine_named_tools`; `tests::browser_tools_appear_only_when_enabled_and_never_in_deep_research`; `tools::tests::browser_tools_need_the_master_switch_and_their_own_toggle`; `tools::tests::browser_tools_never_reach_another_surface` |
| Fixture flow: navigate, snapshot, click, type, submit, read, download | `browser::session::tests::a_fixture_flow_types_clicks_submits_and_captures_a_download` (real Chrome, assertion on `Thank you widgets` and the downloaded bytes); E2E `the fixture flow runs through real Chrome and reaches the library` |
| Every URL policy-checked; no private address loads without an allowlist | `browser::url_policy::tests::*` (8 tests: schemes, credentials, loopback/private/link-local/unique-local literals, `localhost` resolution, allowlist by host and host:port, address classification); E2E `a private address is refused before it loads` (direct `169.254.169.254` **and** a 302 to it) |
| No credential entry | `snapshot` marks `type=password` via `DOM.getAttributes`; `session.type_text` refuses with `browser_credential_field`; session test asserts the refusal; E2E `a password field is refused before any input event` |
| No model JS | `session::tests::only_server_authored_probes_exist`; `Probe` is a private enum and the only `Runtime.evaluate` call site |
| No bundled browser, no Node sidecar | `launch::installed()` only returns an installed path or `None`; `launch::tests::the_installed_browser_is_discovered_or_absent`; no new dependency in `Cargo.toml` |
| Session never outlives the run; second conversation refused | `BrowserManager` lease tests (`one_profile_has_one_lease`, `a_reset_is_refused_while_the_profile_is_in_use`); `launch::tests::a_launched_browser_is_reaped_at_teardown`; E2E orphan check |
| Budgets: 41st action, 5th screenshot, 64 KiB, 1 MiB, 10 min | `browser::tests::budgets_are_closed_at_the_documented_limits`, `snapshot_bytes_stop_at_one_mebibyte_without_failing`; `snapshot::tests::the_cap_truncates_with_a_marker`; `tools::tests::the_snapshot_budget_truncates_rather_than_failing` |
| Snapshot refs are per-snapshot and stale ones refused | `snapshot::tests::refs_are_numbered_in_tree_order_and_stable`; `session::tests::a_stale_ref_is_refused_without_a_snapshot`; the E2E run recorded `browser_stale_ref` with the current snapshot id during development, and the final run has none |
| CDP client: correlation, timeout, oversized frame, closed socket, malformed event | `cdp::tests::*` (5 tests with a fake websocket server) |
| Upload takes an attachment id and refuses one outside the branch | `tests::browser_upload_refuses_a_foreign_attachment_without_starting_a_browser`; `session.stage_upload` writes the server-chosen path |
| Settings default off, round-trip, invalid allowlist refused | `tests::browser_settings_default_off_and_round_trip`; E2E `an invalid allowlist entry is refused` and `the profile reset action reports whether it removed anything`; web `browser-settings.test.ts` |
| Untrusted content | Every result is one JSON object with `"untrusted": true`; names are control-stripped and bounded (`snapshot::tests::names_are_single_line_and_bounded`, `tools::tests::activity_labels_are_single_line_and_capped`) |
| Download captured to the Library; screenshot too | Session test asserts the downloaded bytes; E2E asserts both a `browser-fixture-report.txt` and an `image/png` Library asset |

## Gates

Run on 2026-11-17 from the repository root unless stated otherwise.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | pass, no diff |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass, no warning |
| `cargo test --workspace --all-targets -- --test-threads=1` | **1084 passed, 0 failed, 4 ignored** (core 14, integrations 27, server 841 with 4 ignored, store 202) |
| `npm --prefix web run check` | `svelte-check found 0 errors and 0 warnings` |
| `npm --prefix web run test` | **77 files, 900 tests passed** |
| `npm --prefix web run build` | `✓ built in 9.29s`; one chunk-size advisory, no error |
| Browser gate, from `web/` on ports 4283–4286 | **5 passed (46.5 s)** |

Browser gate command:

```
cd /Users/davidbowman/projects/eggui/web
EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 \
EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 \
npx playwright test browser-m014.spec.ts
```

Note on the web gate: the bots-settings test timed out twice while this
machine's data volume was full (Chrome and the trace writer were both failing
with `ENOSPC`); once space was reclaimed the suite passed 900/900 with no code
change for it. The M014 web test file is
`web/src/lib/components/settings/browser-settings.test.ts` (8 tests).

## Browser capture of the fixture flow

Screenshots written by the gate into `plans/closure/integration/014/`:

- `m014-fixture-flow.png` — the completed run: the work panel with
  `browser_navigate`, `browser_type`, `browser_click` and `browser_screenshot`
  rows, and the answer that quotes the page's own confirmation.
- `m014-private-address-blocked.png` — the private-address run.
- `m014-credential-refused.png` — the password-field refusal.

The E2E also reads the provider's recorded request and asserts the real tool
results: the navigate result carries
`url: http://127.0.0.1:<port>/browser-fixture/` and `title: Browser fixture`,
the clicked result's snapshot text contains `Thank you widgets`, and the
screenshot result carries a non-empty `attachment_id` and a `library_asset_id`.

## Private-address negatives

The gate runs two navigations from one conversation: `http://169.254.169.254/…`
and the fixture's `/browser-fixture/redirect-to-private`, which answers 302 to
the same link-local address. Both tool results are
`{"error": "browser_url_blocked", "untrusted": true}`; the second proves the
redirect hop is re-checked by the interceptor and not only the first URL. The
unit suite additionally refuses `file:`, `chrome:`, `devtools:`,
`view-source:`, `javascript:`, `data:`, `ftp:`, a userinfo URL, `127.0.0.1`,
`10/8`, `172.16/12`, `192.168/16`, `169.254/16`, `[::1]`, `[fe80::1]`,
`[fc00::1]`, `0.0.0.0`, `100.64/10` and an unresolvable host, and permits an
allowlisted host on the exact port.

## Lifecycle evidence

- `launch::tests::a_launched_browser_is_reaped_at_teardown` launches Chrome,
  closes it, asserts the run directory is gone, the profile remains and the
  debugging port no longer accepts a TCP connection.
- The gate's last step runs `pgrep -f user-data-dir=<data>/browser/profile`
  after a 20 × 250 ms window and asserts an empty result, so the run that used
  the browser leaves no process behind.
- `BrowserManager` refuses a second conversation with `browser_busy` while a
  lease is held, and a profile reset is refused for the same reason.
- A hard kill of the server skips `Drop`, so the launch path records the
  child's pid in `browser/profile/.eggui-browser-pid` and the next launch reaps
  that exact pid when `ps` shows it naming the dedicated profile. Nothing else
  is ever signalled, and a graceful close removes the record. Chrome's stderr
  is captured to a bounded per-run `chrome.log` so `browser_unavailable`
  carries a real diagnostic.

## Known risks

- **The profile is a durable credential.** `browser/profile` keeps cookies,
  local storage and logins between runs, exactly so a login survives. It is
  excluded from export and backup, never listed by the API, and deletable in
  Settings, but an owner who signs in has a credential on disk in the same
  class as the SQLite database.
- **The CDP subset is maintained in-tree.** There is no upstream client to
  track; a Chrome release that changes the websocket handshake, `Fetch`,
  `Accessibility` or `DOM.getBoxModel` semantics would need a code change. The
  fake-server tests pin the framing and correlation, not Chrome's schema.
- **The URL policy is not a network sandbox.** It gates navigations and
  document requests; a page that loads from a permitted host can still fetch
  whatever its own origin policy allows. DNS rebinding between resolution and
  request is not defended.
- Live attach reuses a browser the owner started on the dedicated profile; a
  stale `DevToolsActivePort` on a reused port is possible in principle, which
  is why the setting is off by default.
- A download is captured by polling the run's download directory after a link
  click; a very slow transfer that outlives the run is dropped with the run
  directory.

## Deviations from the plan

- §5.2 says the tools are gated by `ToolAvailability.browser_allowed`. Tools
  M001 landed a code-defined catalog after that sentence was written, so the
  gate is the catalog: nine exact entries with requirement `BrowserReady`,
  satisfied by a `browser_ready` hard fact (master switch and installed
  browser). There is no second exposure flag outside the catalog.
- The plan's `browser` family entry (`browser__*`) is replaced by nine exact
  ids; the surface is closed, so a prefix would only hide the per-tool toggles.
- §9 lists "select" among the action tests, but §5.2's vocabulary has no select
  tool and §12 fixes the surface at nine; a `<select>` is still usable through
  `browser_click` on the option refs, and no tenth tool was added.
- A navigation timeout returns `status: "timeout"` with the final URL and a
  fresh snapshot instead of a bare error, so the model keeps the evidence the
  plan asks for.
- `browser_attach_live` reuses a running dedicated-profile browser and falls
  back to launching one; the plan only forbade touching the owner's default
  profile.
