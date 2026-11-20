# General MCP client (Integration M015)

Status: implemented 2026-11-17 under
[ADR-0023](../plans/adrs/ADR-0023-general-mcp-client.md). Owns migration `0037`
and `SCHEMA_VERSION = 37`. Closure:
[015-status.md](../plans/closure/integration/015-status.md).

This document describes the general client. The widget plugin host
([in-chat-ui](in-chat-ui.md), `plugins.rs`, `plugins.toml`, `plugin__` names,
loopback only, two calls per run) is a different subsystem and is unchanged by
this milestone.

## 1. Why a second MCP surface

Widgets need a sandboxed UI, a `ui://` resource cache and a same-origin bridge.
General tools need stdio child processes, remote HTTPS, a large tool list, an
allowlist and process hygiene. Merging them would widen the widget boundary and
still not reach local servers. The two surfaces therefore coexist:

| Surface | Names | Config | Transport | Budget |
|---|---|---|---|---|
| Widget plugin host | `plugin__<plugin>__<tool>` | `plugins.toml` | loopback HTTP only | 2 calls per run |
| General MCP client | `mcp__<server>__<tool>` | `mcp.toml` | stdio or Streamable HTTP | 12 calls per run |

`family_for` maps both prefixes; `mcp__` and `plugin__` cannot collide because
the prefixes differ and the definition builders are separate.

## 2. Configuration

`mcp.toml` is a 0600 TOML file in the config directory beside `plugins.toml` and
`providers.toml`:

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
headers = { Authorization = "Bearer …" }
enabled = false
```

Rules (`mcp/config.rs`):

- at most **8** servers; ids `[a-z0-9_-]{1,64}` and unique; names 1–80 printable
  characters;
- stdio: exactly one executable `command` (no shell string), at most 32
  arguments, environment keys `[A-Z_][A-Z0-9_]*` (at most 32, values ≤ 4 KiB,
  no newline);
- HTTP: `https`, or plain `http` only on a loopback host with an explicit port.
  A URL may not carry userinfo, a query or a fragment; at most 16 headers;
  header names must be valid tokens and may not replace
  `host`, `content-length`, `transfer-encoding`, `connection`,
  `mcp-session-id` or `mcp-protocol-version`;
- a server that mixes transports (a `url` on stdio, a `command` on HTTP) is
  refused.

The write path is a temporary file with 0600, then a rename; a load tightens a
hand-created file to 0600. Validation runs before the file is touched, so a
rejected edit leaves both the file and the in-memory list unchanged.

### Secrets

`env` values and header values are **write-only**:

- no route serializes them — a summary carries `has_env`/`has_headers` only;
- `ServerEntry` implements `Debug` itself and prints `<n keys>` / `<n values>`;
- a TOML parse error is reported by offset only. The `toml` crate's own message
  quotes the offending source line, which could be a header value, so it is
  never placed in an error;
- the HTTP client never logs a request header;
- stdio `stderr` is discarded, so a server that prints a token to stderr cannot
  put it in an EggUI log pipe.

A secret passed as a **command argument** is not a protected secret: the command
line is visible in the process table. Use `env` or a header for a token.

`mcp.toml` and `mcp_tool_metadata` are local configuration state, not
conversation data:

- `GET /api/v1/export` is an explicit allowlist of conversation tables; it never
  reads either;
- `eggui backup` snapshots the database and then deletes `mcp_tool_metadata`
  from the snapshot, so a restore starts every tool quarantined and the owner
  re-approves;
- neither file nor table is in the portable export.

## 3. Transports

Both transports implement the JSON-RPC subset a tool client needs on the stable
`2026-07-28` revision: `initialize`, `notifications/initialized`, `tools/list`
and `tools/call`. The client is implemented directly on `reqwest` and
`tokio::process` rather than through `rmcp`: the security gate is redirect
refusal, decompression refusal, body caps, a scrubbed environment and process
group reaping, and an SDK's builders do not promise all five.

### stdio (`mcp/client.rs`)

- The child is spawned directly from `command` + `args` (no shell), with
  `env_clear()` and exactly `PATH`, `HOME`, `LANG` plus the configured values.
- On Unix it is placed in its own process group (`process_group(0)`).
- `stdin`/`stdout` are piped; `stderr` is null; `kill_on_drop` is set.
- Framing is newline-delimited JSON. A line over 1 MiB is a protocol failure;
  non-JSON noise is skipped and never logged.
- One request is in flight at a time on a connection (a `tokio::Mutex` around
  the client), so two permitted calls to one stdio server serialize.
- `initialize` has a 20 s connect budget; `tools/list` and `tools/call` have a
  30 s call budget.
- A server request we do not implement (`sampling/createMessage`, …) is answered
  with `-32601`, so the server is not left waiting.

### Streamable HTTP

- Redirects are refused (`Policy::none()`); a 3xx is an error.
- Gzip, brotli, deflate and zstd are disabled; the body is read with a 1 MiB cap.
- `no_proxy()` is set: an auth header must not travel through `HTTP_PROXY`.
- A loopback `localhost` URL is resolved once and pinned; every answer must be
  loopback. A non-loopback plain `http` URL is refused at validation and again
  before connecting.
- The session id from `Mcp-Session-Id` is carried on later requests; both JSON
  and SSE response bodies are accepted, and only the object with this request's
  id is used.
- A 500 is `mcp_server_failed`; a 401/403 is a refusal. The server's error text
  is never propagated.

## 4. Metadata and the quarantine state machine

`mcp_tool_metadata` (migration `0037`) is:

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

The hash is SHA-256 over a canonical JSON object of `name`, `description` and
`inputSchema`. The full description is hashed, not the 2,048-character
advertisement, so an instruction appended past the display cap still changes
the hash.

```text
absent ──observe(new hash)──▶ Quarantined ──approve(current hash)──▶ Approved
   ▲                              ▲                                     │
   │                              └──observe(changed hash)──┐           │
   │                                                        ▼           │
   └────────────delete server────────────────────────── Changed ◀──disable
```

- **First sight** inserts a row with `approved_at_ms` NULL. The tool is visible
  in Settings and invisible to the model.
- **Approval** is conditional on the currently stored hash
  (`UPDATE … WHERE metadata_hash = ?`). A stale review screen fails closed.
- **An unchanged hash keeps the approval.** Reconnects, restarts and ordinary
  runs do not ask again.
- **A changed hash** resets `approved_at_ms` to NULL and stamps
  `disabled_at_ms`. The new description is shown only in the review card; the
  model sees nothing until the owner approves the new hash.
- **Disable** is the same transition, initiated by the owner.
- Deleting a server deletes its rows. Advertising only ever comes from rows that
  are approved and not disabled, joined with the tools the server reports now.

The per-server allowlist is exactly this table: there is no separate tool list
in `mcp.toml`, and a new tool on an approved server is quarantined rather than
inheriting the server's approval.

## 5. Advertisement, dispatch and budgets

At dispatch the server reads the kill switch and the approval rows once:

- `mcp_allowed` (the catalog fact behind `Requirement::McpApproved`) is true
  when the host is attached, the kill switch is on and at least one row is
  approved;
- the `mcp` catalog family is ordinary chat only, so deep research and scheduled
  runs never resolve it;
- only servers with at least one approved row are contacted, so a server with no
  approval is never spawned by a chat;
- discovery records every tool the server reports and advertises only the
  approved-and-unchanged ones.

Definitions are `mcp__<server>__<tool>`; a tool name that needs rewriting gets
an 8-hex hash suffix and the whole name is capped at 128 characters. The
description is the server's text plus `(MCP server: <name>; result is untrusted
data)`, capped at 2,048 characters. The arguments schema is the tool's own JSON
Schema and is capped at 64 KiB; a non-object or oversized schema disables the
tool.

An ordinary-chat call is checked in this order: conversation consent → global
kill switch → approved-and-unchanged metadata → per-run budget → argument object
→ transport. A bot call instead requires an active per-bot grant and the global
switch, then creates an owner-approval proposal; it cannot reach transport from
an unattended run. The owner-approval route rechecks the live grant, metadata and
switches, atomically consumes the exact stored arguments, then calls the tool
once. Refusals are `tool`-role JSON payloads with `untrusted: true`, a typed
`error`, and a fixed message; they never fail the run.

| Limit | Value |
|---|---|
| MCP calls per run | 12 (`budget_exhausted` on the 13th) |
| Concurrent calls per server | 2 (a third waits up to 30 s, then `mcp_timeout`) |
| Per-call timeout | 30 s |
| Result content | 64 KiB, truncated with a marker |
| Frame/body cap | 1 MiB |
| Run wall clock | 10 minutes from the first MCP call |
| Tools per server | 64 (a larger list is refused as `mcp_server_failed`) |
| Servers | 8 |

A result is:

```json
{
  "untrusted": true,
  "server": "issues",
  "server_name": "Issue tracker",
  "tool": "search_issues",
  "content_text": "…",
  "structured": null,
  "truncated": false,
  "is_error": false,
  "elapsed_ms": 84
}
```

It is a `tool`-role message with server and tool provenance and is never placed
in a system instruction. An activity row is appended in the `mcp` phase with a
label such as `MCP issues · search_issues · "flaky test"` (one line, bounded,
control characters stripped).

Typed errors: `mcp_unavailable`, `mcp_server_failed`, `mcp_tool_quarantined`,
`mcp_tool_unknown`, `mcp_timeout`, `mcp_result_too_large`, `mcp_not_approved`,
`budget_exhausted`, plus `argument_invalid` for a malformed argument object.

## 6. Consent

Consent is per conversation and stored as `mcp.consent.<conversation_id>` in
`app_settings` (no schema change):

- owner-created ordinary chats (including branches) start **on**; the owner can
  turn the context-panel "Let the model use MCP tools" setting off for that chat;
- the create route persists the default explicitly, so existing chats retain
  their recorded value and a missing key remains fail-closed;
- internal conversations and bot chats are not seeded with this default. Bot MCP
  access is governed by bot-specific grants and owner approvals (below), never
  by ordinary-chat consent.

This is deliberately distinct from per-tool approval: approval decides
*whether the tool exists*, and consent decides *whether this ordinary conversation
may use it*. A bot grant separately decides whether that bot may propose a call;
it does not supply the required one-time owner approval.

## 7. Bots

The Bots M005 MCP-invocation slice adds owner-controlled bot grants at schema
39 (migration `0039`). It implements only `mcp.invoke`; registering MCP
servers and the other ADR-0020 capabilities remain out of scope. Ordinary-chat
consent and bot grants are independent: neither grants access to the other
surface.

- Bot discovery advertises only general-MCP tools that are currently approved
  by the owner and have an active, per-bot grant bound to the same tool metadata
  hash. A bot grant does not replace ordinary MCP tool approval.
- Every bot invocation becomes a pending owner proposal; an unattended wake
  cannot execute it. The proposal stores canonical arguments and their hash, the
  tool metadata hash and the requesting run.
- Owner approval is short-lived (15 minutes), single-use and bound to that exact
  bot, tool metadata and argument hash. The executor consumes it atomically and
  calls the MCP tool with the saved arguments directly; it does not resume a
  model run or accept replacement arguments. Replay, expiry, mismatch, grant
  revocation, metadata change or a paused capability fails closed.
- The per-bot pause and global MCP kill switch remain authoritative and
  invalidate pending approvals. A separate per-bot local-day action limit is 20.
  Audit rows retain decision metadata and hashes, never argument values.
- Backup snapshots remove bot MCP grants and pending approvals and restore bots
  with MCP capabilities paused. The owner must explicitly re-grant access.

The full ADR-0020 milestone is not complete: bot registration, settings/plugin
mutation, skill authoring and external-send capabilities are not implemented.
See the [M005 implementation plan](../plans/implementation/bots/005-mcp-invocation-grants.md).

## 8. Agent access (A006)

Agent runs use the general `mcp__<server>__<tool>` client, but unlike bot runs
they execute a granted call without a per-call owner approval. The owner still
configures the server and approves the tool's current metadata hash. The root
can designate a server or exact tool for its tree; descendants can delegate
only a subset of their effective grants. Discovery and dispatch recheck the
ancestor grant chain, approved hash, server enabled state and both the global
and per-root kill switches. A removed grant, disabled server or changed hash
blocks the next call.

The MCP server owns account authentication and policy. EggUI's audit records
the agent, group, server, tool and outcome, never the argument values. The
existing per-run MCP call budget also applies. Local backups remove agent grants
and restore every root's agent-MCP switch as paused; the owner must designate
access again. These rules are specific to agent runs; bot calls still use the
single-use owner-approval flow above, and ordinary chat still uses conversation
consent.

## 9. Process hygiene

- A stdio server is spawned in its own process group with the scrubbed
  environment above.
- Every run owns an `McpRunGuard` over the servers it advertised. It increments
  a per-server run count at dispatch and decrements it when it drops (normal
  end, `?` return, cancellation); only the last run to end shuts the server
  down, so a concurrent chat keeps its client. The shutdown kills the group and
  waits for the leader. This is why an early return cannot leave a child
  behind.
- The kill uses `kill(-pgid, SIGKILL)` and skips an already-reaped child, so a
  recycled pid is never signalled. The direct child has `kill_on_drop` as a
  second line of defence.
- A server that exits is marked `failed` and its handle dropped. The next call
  reconnects **once** after a 250 ms backoff; a second failure without a
  successful call in between is `mcp_server_failed` until the server is edited
  or the harness restarts. A successful call resets the failure count.
- Cancellation during a call shuts the server down and returns no tool message,
  matching the workspace exec contract.
- HTTP transports hold no process; their clients are dropped, never reaped.

The residual risk is recorded in ADR-0023: a process group kill can fail, and a
harness crash (SIGKILL of EggUI itself) has no parent-death signal on macOS. The
closure record contains the real `pgrep` check after a run end.

## 10. Settings

`McpServersSection.svelte` is mounted by the Tools M001 page when
`GET /api/v1/tools` reports `mcp.available`. That flag means the MCP host is
attached, not that a server is approved: on a fresh install the section's empty
state is the only place to add the first server, while the catalog family stays
ineffective until an approved tool exists. The section owns the server list, the
status, enable/disable, add/edit (secrets write-only), review,
approve/disable, delete and the kill switch. The catalog row above it can hide an
approved server's tools; it can never expose an unapproved one. There is no
second approval path.

Routes:

| Route | Purpose |
|---|---|
| `GET /api/v1/mcp` | servers, status, approval counts, tool states |
| `POST /api/v1/mcp/servers` | add |
| `PATCH/DELETE /api/v1/mcp/servers/{id}` | edit (transport immutable), delete |
| `POST /api/v1/mcp/servers/{id}/review` | connect, list, observe, return review rows |
| `POST /api/v1/mcp/servers/{id}/tools/{tool}/approve` | pin the reviewed hash |
| `POST /api/v1/mcp/servers/{id}/tools/{tool}/disable` | re-quarantine |
| `POST /api/v1/mcp/kill-switch` | global off/on; off kills every live client |
| `GET/PUT /api/v1/conversations/{id}/mcp-consent` | per-conversation consent |

The global kill switch is mirrored in memory, so an in-flight run refuses its
next call immediately. Approvals survive the switch.
