# Integration M015 — General MCP client

Status: **closed**, 2026-11-17, at schema 37. [ADR-0023](../../adrs/ADR-0023-general-mcp-client.md)
accepted 2026-11-16. Implemented on `52b41af` with the Attachments M005, Coding
M009 and Tools M001 work in the same tree. Owns migration `0037` (see
[the closure record](../../closure/integration/015-status.md)); `0037` was free
and no renumbering was needed. The client is a bounded direct implementation of
the JSON-RPC subset on `reqwest` and `tokio::process`, not `rmcp`; the closure
record explains why and what that changes.

Repository baseline: `e13c093` (schema 36); implemented on `52b41af` with the
M005/M009/M001 work uncommitted. Preserve the widget
plugin host (`plugin__`, `plugins.toml`, loopback-only, two calls per run), the
ADR-0009 search allowlist and every existing tool.

Source roadmap: [integration-roadmap](../../subsystems/integration-roadmap.md).
Applicable ADRs: [ADR-0023](../../adrs/ADR-0023-general-mcp-client.md) (this
line), [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md)
(the existing plugin host), [ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md)
(bot grants and approvals), [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md)
(untrusted content). Process: [planning process](../../003-planning-process.md) §2.

Primary class: capability + security boundary.

## 1. Objective

The harness can use owner-configured MCP servers over stdio and Streamable HTTP,
with pinned tool metadata, a per-server allowlist, per-run budgets and bot access
only through ADR-0020 grants.

Today the only MCP support is the widget plugin host: loopback HTTP, two calls
per run, `plugin__` names, and a module comment that says it is not a general
transport (`plugins.rs:14`, `:48`). Email, calendar, issue trackers and local
tools have no path.

The hard part is not the transport — `rmcp` 1.2 implements MCP `2026-07-28` — it
is trust: tool poisoning, cross-server shadowing and rug pulls are documented,
and a stdio server is local code execution by configuration. The plan's first
work package is the security review; the transport ships after it.

## 2. Readiness and dependencies

HARD: [ADR-0023](../../adrs/ADR-0023-general-mcp-client.md) accepted; Integration
M001–M004 closed (tool loop, budgets, consent patterns).

INTERFACE: `run_tool_definitions` and `ToolAvailability`
(`crates/eggui-server/src/main.rs:5289`, `:5246`), `execute_tool_calls`
(`main.rs:9949`), `plugin_tool_definitions` (`main.rs:5624`),
`plugins.rs` config and consent patterns, `ToolActivity`
(`crates/eggui-core/src/lib.rs:87`), the Settings payload in
`web/src/lib/api.ts`.

SOFT: Bots M005 (the grant executor that makes `mcp.invoke` real); Attachments
M004 (attachment ids in arguments); Library M001 (files a server returns); Tools
M001 (the Settings → Tools page that mounts the server manager; this plan ships
the section component and its routes, and the page hosts it).

OPERATIONAL: at least one fixture MCP server (stdio and HTTP) behind
`test-fixtures`; a browser gate; no network for the default test path.

## 3. Inspected current-state evidence

- `plugins.rs` is a bounded loopback client: redirects and decompression
  disabled, loopback pinning, no SSE worker, no long-lived connection, four calls
  (`plugins.rs:1-30`), `MAX_PLUGIN_CALLS_PER_RUN = 2` (`:48`), tool prefix
  `plugin__` (`:76`).
- `PluginsFile { plugin: Vec<PluginEntry { id, name, url, enabled }> }`
  (`plugins.rs:196-212`) is a 0600 TOML file; there is no transport field, no
  command, no env, no allowlist and no metadata hash.
- `plugin_tool_definitions` (`main.rs:5624`) turns discovered plugin tools into
  provider functions; the same shape is the seam for `mcp__` tools.
- `rmcp` is not a dependency (a grep over the workspace Cargo files returns
  nothing); the server has `reqwest` with rustls and `tokio` with `process`.
- `ToolAvailability` (`main.rs:5246`) has one boolean per surface; a new
  `mcp_allowed` flag follows the existing pattern.
- ADR-0020 already names `mcp.register` and `mcp.invoke` as bot capabilities and
  specifies parameter-bound single-use approvals; no MCP code exists to enforce
  them yet.
- `ToolActivity` carries a bounded `label` (`core/lib.rs:87-99`); no new event is
  needed for an MCP call.

## 4. Invariants and non-goals

Invariants:

- The widget plugin host is unchanged: `plugin__` names, `plugins.toml`, loopback
  only, two calls per run, `ui://` handling.
- A server's tools are advertised only after the owner approves the server and
  the specific tool; a new tool is quarantined.
- A tool's metadata hash (name + description + input schema) is stored at
  approval; a changed hash disables that tool until reviewed. A changed
  description is never sent to the model before approval.
- Secrets (env values, headers) are write-only: accepted on save, never returned
  by a route, never logged, never exported, never placed in a tool result.
- Per run: at most 12 MCP calls, 2 concurrent per server, 30 s per call, 64 KiB
  per result, 10 minutes wall clock. Exhaustion is a typed tool error.
- A stdio server runs in its own process group with a scrubbed environment
  (configured values plus `PATH`, `HOME`, `LANG`), is reaped on drop, run end,
  cancellation and crash, and is restarted at most once with backoff.
- A result is untrusted data with server and tool provenance; it never enters a
  system instruction and never grants authority.
- Bots: no `mcp.register`/`mcp.invoke` grant, no tool. An unattended wake
  proposes; the owner approves; the executor consumes the approval atomically.
- Deep research never receives MCP tools in this milestone.

Non-goals:

- Auto-install, registry browsing, marketplace, OAuth, or remote server discovery.
- Replacing or widening the widget plugin host.
- A general sandbox for stdio servers (they run as the owner; approval is the
  control).
- Server-side prompts or resources beyond tool listing and calling; `ui://`
  resources remain the plugin host's job.
- Per-tool network policy, egress proxying or a content filter.
- Scheduled-run MCP access in the first pass (it can follow once bot grants land).

## 5. Expected changes

### 5.1 Security review and configuration

- `mcp.toml` (0600) beside `plugins.toml`:

```toml
[[server]]
id = "local-notes"
name = "Local notes"
transport = "stdio"
command = "uvx"
args = ["mcp-server-notes"]
env = { NOTES_DIR = "/Users/me/notes" }
enabled = true

[[server]]
id = "issues"
name = "Issue tracker"
transport = "http"
url = "https://mcp.example.com/mcp"
headers = { Authorization = "Bearer ..." }
enabled = false
```

- Validation: id `[a-z0-9_-]{1,64}`, unique; command is a single executable path;
  args are an array of strings; env keys are `[A-Z_][A-Z0-9_]*`; url is `https`
  or loopback `http`; at most 8 servers and 64 tools per server.
- Secrets are redacted in every route response and log; a `has_env`/`has_headers`
  boolean replaces the values.

### 5.2 Migration 0037 and metadata

```sql
CREATE TABLE mcp_tool_metadata (
  server_id TEXT NOT NULL,
  tool_name TEXT NOT NULL,
  metadata_hash TEXT NOT NULL,
  approved_at_ms INTEGER,
  disabled_at_ms INTEGER,
  PRIMARY KEY (server_id, tool_name)
);
```

- The hash is SHA-256 over a canonical JSON of `{name, description, inputSchema}`.
- A row with `approved_at_ms IS NULL` is quarantined; `disabled_at_ms` records a
  change that needs review.
- Definitions stay in `mcp.toml`; the table stores only observed metadata and
  approval state.

### 5.3 Client

- `crates/eggui-server/src/mcp/`:
  - `config.rs` — parse/validate `mcp.toml`, redaction, atomic write.
  - `client.rs` — `rmcp` client per server: `TokioChildProcess` for stdio,
    `StreamableHttpClientTransport` for HTTP; `list_tools` and `call_tool`; a
    30 s timeout and a 64 KiB result cap. *(Implementation note 2026-11-17:
    shipped as a bounded direct JSON-RPC client over `reqwest`/`tokio::process`,
    not `rmcp`; see the [ADR-0023 amendment](../../adrs/ADR-0023-general-mcp-client.md).)*
  - `registry.rs` — one client per server, lazy connect, a 2-permit semaphore per
    server, status (`disconnected|connecting|ready|failed`), last error class.
  - `metadata.rs` — canonical hash, approval/quarantine transitions.
- A crashed client is marked `failed`, reaped and reconnected at most once on the
  next call.

### 5.4 Tool surface and budgets

- `mcp__<server>__<tool>` definitions built from approved tools only, gated by
  `ToolAvailability.mcp_allowed`.
- Arguments are the tool's own JSON schema, bounded to 64 KiB; a schema the
  client cannot parse disables the tool.
- Results are `tool`-role JSON: `{server, tool, content_text, structured,
  truncated, elapsed_ms}` with untrusted provenance.
- A per-run counter enforces 12 calls; a call to a quarantined tool is refused
  with `mcp_tool_quarantined`.

### 5.5 Consent, bots and settings

- First connect shows the server and its tools; approval is per tool. The card
  shows the description verbatim and the endpoint or command.
- A metadata change shows a review card and disables the tool until approved.
- Ordinary chat: a first-use consent per server per conversation, reusing the
  plugin consent pattern.
- Bots: gated by ADR-0020's `mcp.invoke`; a wake that wants a call proposes it.
  Until Bots M005 lands, the tools are ordinary-chat only.
- Settings → Tools: `McpServersSection.svelte` is a self-contained component with
  the server list, status, enable/disable, add/edit, tool review, delete and a
  kill switch that disables every MCP tool immediately. Tools M001 mounts it on
  the Tools page; until that page exists, the component is reachable from the
  existing Settings surface. This plan owns the component and its routes; it does
  not own the page shell.

### 5.6 Activity and errors

- `ToolActivity` label `mcp issues search_issues "flaky test"`, bounded and
  stripped of control characters.
- Typed errors: `mcp_unavailable`, `mcp_server_failed`, `mcp_tool_quarantined`,
  `mcp_tool_unknown`, `mcp_timeout`, `mcp_result_too_large`, `mcp_not_approved`,
  `budget_exhausted`.

## 6. Ordered work packages

- WP1 — Security review: threat model, redaction rules, process hygiene, the
  metadata/quarantine state machine and the bypass tests. No transport yet.
- WP2 — `mcp.toml` parse/validate/redact/atomic-write, config tests.
- WP3 — Migration 0037, metadata hashing and approval/quarantine store methods.
- WP4 — stdio client via `rmcp`, lifecycle, process group, reaping, restart,
  fixture-server tests.
- WP5 — Streamable HTTP client, auth headers, TLS, fixture-listener tests.
- WP6 — Tool advertisement, dispatch, budgets, untrusted wrapping, consent,
  definition/dispatch tests.
- WP7 — `McpServersSection.svelte`, the server/tool review routes, the kill
  switch and web tests. The section is self-contained; Tools M001 mounts it.
- WP8 — Docs, roadmap, registry, closure.

## 7. Crash, cancel, error and concurrency semantics

- A stdio server that exits is reaped; the next call reconnects once, then
  returns `mcp_server_failed` with a bounded diagnostic.
- Cancellation kills the process group within a grace period and removes the
  in-flight call; no orphan child.
- A server restart does not lose approvals; metadata rows persist.
- Two calls to one server run under the 2-permit semaphore; a third waits up to
  the call timeout, then `mcp_timeout`.
- A malformed or oversized result is truncated with a marker and recorded; it
  never fails the run.
- A crash between a call and its result records nothing; the next run starts from
  the persisted configuration and metadata.

## 8. Migration and compatibility

Migration `0037` is additive: one table, no change to existing tables. A missing
`mcp.toml` is an empty configuration and no tools. `plugins.toml` and the plugin
host are untouched. An older web build ignores the new settings block and the new
activity labels. `mcp.toml` and `mcp_tool_metadata` are local configuration state,
not conversation data: they stay on the machine and are excluded from portable
export and backup, exactly like `plugins.toml` and `providers.toml`.

## 9. Focused tests

- Config: valid stdio and HTTP servers; a duplicate id; an invalid id; a missing
  command; an `http` non-loopback URL; an env key with a bad shape; more than 8
  servers; secrets are redacted in a serialized response.
- Metadata: first sight is quarantined; approval enables; a changed description
  disables; an unchanged hash stays approved; a new tool is quarantined.
- stdio: list and call against the fixture server; a crash and reconnect; process
  group reaping; a scrubbed environment (a server that prints `env` sees only the
  allowed keys); a 64 KiB result cap.
- HTTP: list and call against the fixture listener; an auth header is sent and
  never logged; a 500 is `mcp_server_failed`; a redirect is refused.
- Dispatch: an approved tool is advertised; a quarantined tool is not; a call to
  a quarantined tool is refused; a 13th call is `budget_exhausted`; a result is
  wrapped with provenance and never enters a system message.
- Consent: owner-created ordinary chats start consented and can opt out in the
  context panel; the creation route persists the choice. Existing/internal chats
  with no stored key remain fail-closed. Bots still require ADR-0020 grants.
- Bots: without a grant the tools are absent; with a grant and no approval the
  call is refused; the kill switch disables every tool.
- Definitions: `mcp__` tools never collide with `plugin__`; deep research never
  sees them.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`npm --prefix web run check`; `npm --prefix web run test`; `npm --prefix web run
build`. Browser gate: add the fixture server in Settings, review and approve two
tools, call one in chat, see the result and the activity label; change the
fixture's description, reload, and confirm the review card and the disabled tool;
delete the server and confirm the tools disappear. Restart evidence: approvals
survive a restart; a crashed server reconnects once; no child process remains.

## 11. Documentation

`architecture/mcp.md` is new: configuration, transports, the metadata/quarantine
state machine, budgets, consent, bot grants and process hygiene.
`architecture/in-chat-ui.md` gains one line that the widget host is unchanged and
separate. The integration roadmap and registry are updated; the closure record
records the fixture-server evidence, the orphan-process check and the redaction
tests.

## 12. Acceptance criteria

- Owner-configured stdio and HTTP servers work; the widget host is unchanged.
- Tool metadata is pinned; a change is quarantined and reviewed before use.
- Secrets never appear in a response, log, export or tool result.
- Budgets, consent and the kill switch behave; bots are gated by ADR-0020.
- No orphan process survives a crash, cancel or run end.
- All gates pass.

## 13. Stop conditions

Stop for: a secret in a log, response, export or tool result; an unapproved tool
advertised; a metadata change that reaches the model before review; an orphan
child process; an unbounded call or result; a change to `plugins.toml` or the
widget host; a stdio server started without the scrubbed environment; MCP tools
in deep research; a bot call without a grant and an approval.

## 14. Closure and handoff

Closure requires `plans/closure/integration/015-status.md` with a
requirements-to-evidence matrix, exact commands and results, the fixture-server
transcripts, the metadata-change quarantine capture, the orphan-process check,
the redaction tests and known risks (approval is consent, not sandboxing; a
behavior change without a schema change is not detected; secrets are 0600 on
disk, not in the keychain). Then update the integration roadmap and registry, and
inspect Bots M005 for the grant executor that makes `mcp.invoke` real.
