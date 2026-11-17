# The accessibility-first browser

EggUI can drive a real, owner-installed Chrome-family browser through nine
tools. The model navigates one page, reads its accessibility tree, clicks by
ref, types into a non-password field, presses a key, waits, takes a screenshot,
uploads an attachment and captures a download. It never authors JavaScript, and
it never touches the owner's own browser profile.

Authority: [ADR-0022](../plans/adrs/ADR-0022-browser-automation-boundary.md)
(accepted 2026-11-17). Milestone: Integration M014. The tools are catalog
entries ([tools](tools.md)) and follow
[ADR-0014](../plans/adrs/ADR-0014-local-document-ingestion-and-file-tools.md)'s
untrusted-content rule.

## Launch contract

The module is `crates/eggui-server/src/browser/`:

| File | Responsibility |
|---|---|
| `launch.rs` | discovery, spawn, port read, teardown |
| `cdp.rs` | websocket framing, request ids, timeouts, bounded frames |
| `url_policy.rs` | scheme, credentials, address class, allowlist |
| `snapshot.rs` | accessibility tree → bounded text with refs |
| `session.rs` | one live browser, one tab, actions and budgets |
| `deliver.rs` | screenshot and download → attachment → Library |
| `tools.rs` | the nine definitions and their handlers |

Discovery prefers `Google Chrome`, then `Chromium`, `Microsoft Edge` and
`Brave`, looking in `/Applications` and on `PATH`. `EGGUI_BROWSER_BINARY`
overrides the path for a non-standard install. There is no bundled browser, no
Playwright sidecar and no Node runtime; the CDP subset is ours and is maintained
in-tree.

One launch is exactly:

```
<binary> --headless=new                 (omitted when browser_headed is on)
         --remote-debugging-port=0
         --user-data-dir=<data>/browser/profile
         --no-first-run --no-default-browser-check
         --disable-extensions --disable-component-update --disable-sync
         --disk-cache-dir=<data>/browser/runs/<run-id>-<uuid>/cache
         about:blank
```

The real port is read from `DevToolsActivePort` in the profile directory: line
one is the port, line two the browser websocket path. No port is ever scanned.
Chrome's `/json/version` omits the port when the debugging port is 0, so the
file — not an HTTP probe — is the source of truth.

## The dedicated profile

`<data>/browser/profile` is created on first use with mode `0700`, owned by
EggUI and never the owner's default profile. It keeps cookies, local storage and
logins between runs, which is why Settings offers **Reset browser profile**: a
reset is refused with `browser_busy` while a run holds the profile and is a
no-op when nothing exists. The profile is excluded from export and backup by
living outside the store; the server never returns its path.

`browser_attach_live` (default off) reuses a browser the owner started on that
same profile when a live `DevToolsActivePort` answers; otherwise the run starts
its own. It never reads the default profile and turning it off takes effect on
the next run. A browser the run started is killed at teardown; an attached one
is only detached (its tab is closed, the owner's process stays).

## URL policy

Every navigation passes `UrlPolicy::check` twice: before `Page.navigate`, and in
the request interceptor for every top-level document request. The second check
is what covers a redirect chain and a top-level navigation started by page
script, because `Fetch.requestPaused` fires for each hop.

Refused outright:

- every scheme other than `http` and `https`, including `file:`, `chrome:`,
  `devtools:`, `view-source:`, `javascript:` and `data:`;
- a URL with a username or password;
- a host with no resolvable address;
- loopback, RFC1918 private, link-local, unique-local, unspecified, multicast,
  carrier-grade NAT and benchmarking addresses — unless the host is allowlisted.

The host is resolved and the **resolved address** is checked, so a public name
that points at a private address is refused. The owner allowlist is a Settings
list of `host` or `host:port` entries, default empty; a port-less entry allows
every port on that host. A refusal is `browser_url_blocked` and the page never
loads. After a blocked document Chrome shows its error page; the session
detects `chrome-error://` and reports the refusal rather than a successful
navigation.

This is a navigation gate, not a network sandbox: a page that loads from a
permitted host can still fetch what its own origin policy allows.

## Tool vocabulary

| Tool | Arguments | Result |
|---|---|---|
| `browser_navigate` | `url` | final URL, title, status, snapshot |
| `browser_back` | — | final URL, title, snapshot |
| `browser_snapshot` | `query?`, `max_chars?` | AX text with refs, `truncated` |
| `browser_click` | `ref`, `button?`, `click_count?` | post-action snapshot |
| `browser_type` | `ref`, `text`, `submit?` | post-action snapshot |
| `browser_press` | `key`, `ref?` | post-action snapshot |
| `browser_wait` | `condition`, `value?`, `timeout_ms?` | matched state, snapshot |
| `browser_screenshot` | `full_page?` | attachment id, bytes, media type |
| `browser_upload` | `ref`, `attachment_id` | file name, bytes |

Snapshot lines are `#e12 button "Sign in" [enabled] @120,340 88x32`. A ref is
opaque, numbered in tree order, and valid only for the snapshot that produced
it; anything else is `browser_stale_ref` with the current snapshot id. Refs are
issued only for actionable roles. A snapshot is capped at 64 KiB and reports
`truncated`; a `query` filters by role, name or literal text and keeps matching
subtrees plus ancestors.

The nine tools are ordinary-chat only. Deep research, scheduled runs and bots
never receive them, and a per-tool setting cannot widen the surface.

## Budgets

Per run: 40 actions, 4 screenshots, 64 KiB per snapshot, 1 MiB of snapshot text,
10 minutes of wall clock. A snapshot does not spend an action; every other tool
does. Exhaustion is `budget_exhausted` in the tool result, never a run failure.
The 1 MiB text cap clips the delivered text with an explicit marker.

## Untrusted content

Page text, console output, network bodies and downloaded files are data. Every
tool result is one JSON object under `"untrusted": true`; names are stripped of
control characters and bounded before they reach an activity label. A page
cannot forge an activity row or a tool result.

## Lifecycle

A session is acquired per run on first use, behind one process-wide lease: a
second conversation gets `browser_busy` until the first run ends. The session
lives in the run state, so run end, cancellation and a failed run all drop it.
Teardown asks `Browser.close`, waits a grace period, kills the child, reaps it
and removes the run directory (cache, downloads, staged uploads). The durable
profile is kept. `kill_on_drop` is a second guarantee if the runtime is already
shutting down.

A crashed browser makes the next call `browser_unavailable`; the session is torn
down and the profile is left intact. A browser that fails to launch returns
`browser_unavailable` with the expected browser named and never falls back to
`web_fetch`.

## Settings

| Key | Default | Effect |
|---|---|---|
| `browser_enabled` | off | the master switch; `BrowserReady` needs it and an installed browser |
| `browser_headed` | off | show a window instead of headless |
| `browser_attach_live` | off | reuse a running dedicated-profile browser |
| `browser_allowed_hosts` | empty | `host` or `host:port` entries, one per line |

All four are `app_settings` rows; there is no schema change. The nine catalog
entries stay default off and are individually disableable on Settings → Tools.
