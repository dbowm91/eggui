# ADR-0026 — Permissive access and MCP trust

Status: **accepted**, 2026-11-19 (owner direction). Authorizes
[A006](../implementation/autonomy/006-autonomous-writes-and-mcp-trust.md) and
amends the bot MCP slice of
[ADR-0020](ADR-0020-owner-bot-capability-grants.md) for agent runs.

Related: [ADR-0023](ADR-0023-general-mcp-client.md) (MCP client),
[ADR-0020](ADR-0020-owner-bot-capability-grants.md) (bot grants),
[ADR-0025](ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md) (agents),
[ADR-0027](ADR-0027-agent-memory-retention-and-autonomous-writes.md) (memory).

## Context

The current MCP model is deliberately conservative: a bot grant is bound to one
tool's metadata hash, and every invocation needs a fresh, single-use owner
approval. That is appropriate for a supervised assistant and unusable for a tree
of agents doing long-horizon work.

The owner's direction is more permissive:

- Agents should have internet access and whichever MCP tools the root designates;
  a lead gives a subset to its subagents.
- Sensitive applications (email, accounts) will be reached through an MCP server.
  Authentication and authorization rest on that server, not on the agent or the
  harness.
- Withholding a tool does not stop a capable agent; it encourages an unauditable
  workaround. Broad access that is logged is safer than narrow access that is
  bypassed.
- Agents share the root's VM; memory is host-side, so an agent cannot adjust a
  superior's memory to circumvent a decision.

The decision is therefore about where the lock lives: the harness should own
attenuation, audit, budgets, metadata pinning and a kill switch, while the MCP
server owns account authentication.

## Decision

1. **Internet is default.** `web_search`, `web_fetch` and `research` are
   advertised to every agent; the root's global search switch and readiness
   apply. No per-agent grant is required.

2. **The owner configures servers; the root designates them.** The owner adds an
   MCP server and approves each tool's metadata once. The root may grant any
   configured server or tool to its tree; a lead may grant a subset to its
   children. A grant never exceeds its parent's set, and no grant can name a
   server the owner never added.

3. **No per-call owner approval for agents.** An agent's MCP call checks the
   grant chain, the server's enabled state, the current metadata hash, the
   per-run MCP budget and the transport. It does not ask the owner mid-run. The
   server's authentication and policy govern the call.

4. **Attenuation is the harness boundary.** `agent_grants` records capability,
   scope, grantor, expiry and revocation. A child's effective set is the
   intersection of its grants and its parent's; dispatch re-checks the chain. A
   revoked grant, a disabled server or a metadata change fails closed.

5. **Audit, budget and kill switch.** Every grant, revocation, denial, escalation
   and MCP call is audited with agent, group, server, tool and outcome; argument
   values are not stored. Per-run call and token budgets still apply. A global
   kill switch and a per-root switch stop the next call.

6. **The server owns credentials.** The harness does not store account passwords
   or OAuth tokens for email or other services. An MCP server's own configuration
   (including its write-only headers or env) is the credential boundary. Agents
   never see a server's secrets.

7. **Read-only is a label, not a gate.** The review card records whether a tool is
   read-only for display and audit. A write tool is allowed under the same grant
   chain; the server decides whether the call is authorized.

8. **Shared VM, host-side memory.** A workspace grant does not grant memory. The
   memory database and folders are never mounted in the VM. An agent reads only
   its own memory through the API; the root can read descendants for oversight.

9. **The owner's own chat keeps its consent.** Per-conversation MCP consent for
   an ordinary chat is unchanged. This ADR removes per-call approval for **agent
   runs**, not for the owner's direct chat.

## Consequences

- Schema 44 adds `agent_grants`; the memory rebuild in the same migration is
  ADR-0027's.
- The bot MCP proposal path is no longer used by agent runs. The tables and audit
  remain for history; a later cleanup can retire them.
- MCP definitions are advertised per agent, not per chat. A server with ten tools
  is one grant, not ten approvals.
- The audit becomes the primary detective control; the kill switch is the
  preventive one.
- The owner console shows the tree's access and activity; a broad grant is
  visible, not silent.

## Affected subsystems

Integration (MCP client and Settings), Autonomy (grants, agent dispatch), Memory
(host-side isolation), Coding (shared workspace), Local Ops (backup scrubs
grants).

## Alternatives considered

1. **Keep per-call approval for agents.** Rejected: it makes long-horizon
   autonomy impossible and pushes agents toward workarounds.
2. **Withhold tools to shape behavior.** Rejected: unauditable and brittle.
3. **Harness credential store for accounts.** Rejected: duplicates the MCP
   server's auth, expands the blast radius and stores secrets the harness should
   not own.
4. **Full trust with no audit.** Rejected: the audit and kill switch are the
   price of permissiveness.
5. **Per-server trust levels.** Partially retained as the owner's configuration;
   the grant chain, not a per-call prompt, is the enforcement.

## Compatibility

Existing MCP servers and metadata are unchanged; existing bot grants remain
valid for the root. Ordinary-chat consent is unchanged. A server that was
disabled stays disabled. Export format 10 carries memory origin/status; grants,
approvals and audit stay local.

## Residual risks

- **A compromised MCP server** can act within its own authority; the server is
  the trust boundary by design. The kill switch and revocation limit the window.
- **Broad grants** can reach sensitive data; attenuation, audit and the owner
  console are the controls.
- **Audit volume** grows with the tree; bounded retention and summaries are
  required.
- **A write tool** can act externally without a prompt; the server's policy must
  be the real authorization, and the owner must understand that when configuring
  it.
