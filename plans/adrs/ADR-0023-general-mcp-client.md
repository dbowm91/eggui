# ADR-0023 — General MCP client: local execution, pinning and metadata trust

Status: **accepted**, 2026-11-16 (owner directive: the owner must be able to add
their own MCP servers, and tool use must be more flexible). **Amended
2026-11-17**: the shipped transport is a bounded direct JSON-RPC client rather
than `rmcp`; decisions 1–11 are unchanged. See the amendment below. Authorizes
[Integration M015](../implementation/integration/015-general-mcp-client.md). The
server manager lives on the Tools page authorized by
[ADR-0024](ADR-0024-owner-tool-catalog.md). Amends the integration roadmap's
"later, not implementation-authorized" clause for generic MCP tool execution.

Related: [ADR-0010](ADR-0010-in-chat-charts-widgets-and-plugins.md) (the MCP Apps
plugin host), [ADR-0020](ADR-0020-owner-bot-capability-grants.md) (bot grants,
Rule of Two), [ADR-0002](ADR-0002-narrow-eggsearch-tool-loop.md) (the narrow tool
loop), [ADR-0014](ADR-0014-local-document-ingestion-and-file-tools.md) (untrusted
content).

## Context

EggUI already speaks a slice of MCP: `plugins.toml` lists explicitly enabled
loopback servers, and `plugins.rs` performs the four calls the MCP Apps widget
host needs — list tools, call a tool, read a `ui://` resource, list resources. It
is deliberately not a general client: loopback only, no SSE worker, no long-lived
connection, two calls per run, and a module comment that says so
(`plugins.rs:14`, `:48`).

The integration roadmap has carried "generic MCP tool execution" as *not
implementation-authorized* since M001. The work-tool research pass of 2026-11-16
makes the case to change that: MCP is the only practical way to reach email,
calendar, issue trackers, SaaS APIs and a long tail of local tools without
building and maintaining each integration. The official Rust SDK (`rmcp` 1.2)
now implements the stable `2026-07-28` revision with a child-process stdio client
and a Streamable HTTP client, so the transport is no longer the work. *(Amended
2026-11-17: that premise described the intent at authoring time. The shipped
client implements the four-method subset directly, because the security gate
needs five properties the SDK's builders do not promise; see the amendment.)*

The work is trust. Three documented attacks apply directly:

- **Tool poisoning** hides instructions in a tool description the owner never
  reads but the model does.
- **Cross-server shadowing** lets one server's description reference or override
  another's.
- **Rug pulls** change an approved server's tools after approval; the protocol
  allows the change through notifications.

Microsoft's guidance is to review metadata changes to production tools with the
same rigor as system prompts, and to apply "least agency, not just least
privilege". The MCP specification itself requires explicit user consent before
invoking a tool and says tool annotations are untrusted unless the server is
trusted. For bots, ADR-0020 already supplies the grant model (`mcp.register`,
`mcp.invoke`), parameter-bound approvals, taint tracking and a kill switch.

A general client that spawns owner-configured binaries is also, by definition,
local code execution. That is a durable architectural decision and belongs in an
ADR, not in a plan's work package.

## Decision

1. **A general MCP client is authorized, separate from the widget plugin host.**
   It uses a new `mcp__<server>__<tool>` namespace. The `plugin__` host, its
   loopback-only boundary, its two-call budget and its `ui://` handling are
   unchanged.
2. **Two transports: stdio child process and Streamable HTTP.** No legacy HTTP+SSE
   transport, no WebSocket variant, no in-process server.
3. **Owner-managed configuration only.** Server definitions live in a 0600
   `mcp.toml` beside `plugins.toml`. Secrets (env values, auth headers) are
   write-only: accepted on save, never returned, never logged, never exported.
   There is no auto-install, no registry browsing and no OAuth in this line.
4. **First connect requires an explicit owner approval of the server and its tool
   list.** Until approved, the server's tools are not advertised.
5. **Tool metadata is pinned and changes are quarantined.** For every approved
   tool the server stores a hash of name, description and input schema. A changed
   hash disables that tool and surfaces a review card; the model never sees the
   new description before the owner approves it. A server whose tools changed
   cannot be re-enabled in bulk.
6. **Per-server tool allowlist, default deny.** Approving a server approves the
   tools the owner selected, not every tool it later exposes. A new tool is
   quarantined until approved.
7. **Budgets are per run and per server.** At most 12 MCP calls per run, 2
   concurrent calls per server, a 30 s call timeout, a 64 KiB result cap and a
   10-minute per-run wall clock. Exhaustion returns a typed tool error and never
   fails the run.
8. **Results are untrusted data.** A tool result is wrapped as a `tool`-role
   payload, marked with server and tool provenance, and never placed in a system
   instruction. A result that looks like an instruction is still data.
9. **Bots act only through ADR-0020.** `mcp.register` and `mcp.invoke` are the
   grants; an unattended wake proposes, the owner approves, the executor consumes
   the approval. No grant, no tool. The global and per-bot kill switches apply.
10. **Egress is disclosed, not hidden.** An HTTP server is external
    communication by definition; the Settings → Tools row names the endpoint and whether
    the server can send. A stdio server inherits the host network, which is the
    strongest reason for decisions 4–6 and is stated in the UI.
11. **Process hygiene is part of the contract.** A stdio server is spawned in its
    own process group, with a scrubbed environment (only the configured values
    plus `PATH`, `HOME`, `LANG`), reaped on drop and on run end, and restarted at
    most once with backoff after a crash.

## Amendment — 2026-11-17: the transport is a direct JSON-RPC client

The Decision section is unchanged. Decisions 1–11 are the contract, and
Integration M015 implements all of them. This amendment corrects the two places
that described the transport *vehicle* rather than the boundary: the Context
premise that the SDK removes the transport work, and Alternatives option 5,
which named `rmcp`.

**What shipped.** `crates/eggui-server/src/mcp/client.rs` implements the
four-method subset a tool client needs — `initialize`,
`notifications/initialized`, `tools/list` and `tools/call` — directly over
`reqwest` and `tokio::process`, at the stable `2026-07-28` revision. The stdio
transport spawns the server directly (never through a shell) with
`env_clear()` plus exactly `PATH`, `HOME`, `LANG` and the owner's configured
values, in its own process group, and kills the group on drop. The HTTP
transport refuses redirects, disables every decompression codec, bypasses
`HTTP_PROXY` so an auth header cannot travel through a proxy, and caps the
response body.

**Why.** The plan's first work package is a security review, and its gate is
five properties: redirect refusal, decompression refusal, a bounded body, a
scrubbed environment and process-group reaping. An SDK's builders do not promise
all five, and the ones that cannot be configured have to be wrapped anyway. The
project already set this precedent in
[UI M004](../implementation/ui/004-mcp-apps-host.md): adopt the SDK only if the
transport accepts a preconfigured hardened client; otherwise a thin transport is
acceptable when the same refusal tests cover it. This client follows that rule.

**What this does not change.** The `mcp__<server>__<tool>` namespace, the two
transports, the 0600 `mcp.toml`, write-only secrets, first-connect approval,
metadata pinning and quarantine, the per-server allowlist, the per-run budgets,
untrusted result wrapping, ADR-0020 bot grants, egress disclosure and process
hygiene are exactly as decided. Migration `0037` is unchanged.

**What it costs.** The app owns the protocol subset and must track the stable
revision by hand. Adopting `rmcp` later is a refactor behind the same boundary,
not a new decision — but only if the then-current release can be configured to
all five properties; otherwise the wrappers would remain and the SDK would be
additional surface. The version named above is also stale: this ADR records
`rmcp` 1.2, while the M015 closure records the current published line as 3.10.0.

## Consequences

- The harness gains the breadth of the MCP ecosystem without a new integration
  per service.
- The owner gains a server manager and a review surface; the plan's first work
  packages are the security review, not the transport.
- The threat model widens: an owner-configured server runs with the owner's
  privileges. Pinning, allowlists, metadata review and process hygiene reduce the
  blast radius; they do not make a malicious server safe.
- The two MCP surfaces now coexist. That is intentional: widgets need a sandboxed
  UI host; tools need a general client.

## Affected subsystems

Integration (client, transport, budgets), Settings (server manager, approvals,
kill switches), Bots (grants and approvals per ADR-0020), Chat (tool
advertisement, activity, consent), Library (files a server returns), and the
export rules (configuration and secrets are never exported).

## Alternatives considered

1. **Extend `plugins.toml` and the loopback host.** Rejected: the widget host is
   coupled to `ui://` resources, a sandbox origin and a two-call budget; widening
   it would weaken the widget boundary and still not reach stdio servers.
2. **Run an external MCP gateway.** Rejected: another daemon to install, another
   trust boundary, and it does not remove the need for a tool allowlist.
3. **Remote-only MCP (HTTP).** Rejected: the local-first value is in stdio
   servers that touch local files and services.
4. **No general client; build each integration natively.** Rejected: unbounded
   maintenance for a single-owner app.
5. **`rmcp` client with pinning, allowlists and ADR-0020 grants (chosen).** The
   smallest design that is honest about the trust boundary. *(Amended 2026-11-17:
   the boundary is unchanged; the shipped transport is a direct JSON-RPC client.
   See the amendment below.)*

## Compatibility

No schema is fixed here; M015 will add `mcp_tool_metadata` for observed tool
metadata and approval state, while definitions and secrets stay in `mcp.toml`. No
existing route changes shape. A user with no `mcp.toml` sees no MCP tools and no
new UI beyond a disabled Settings → Tools section. `plugin__` tools and the widget host
are unchanged. An older web build ignores the new settings block.

## Residual risks

- A server the owner approves can do anything the owner can. Approval is consent,
  not sandboxing.
- A description that is benign at approval and malicious later is caught only if
  the metadata hash changes; a server that keeps its schema and changes behavior
  is not caught.
- A stdio server can outlive a crash if the process group kill fails; the plan
  must test orphan reaping.
- Secrets in `mcp.toml` are on disk with 0600 permissions; they are not in the OS
  keychain. That matches `providers.toml` and `plugins.toml` and is recorded.
