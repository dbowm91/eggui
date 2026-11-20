# A006 — Permissive access and MCP trust

Status: **implemented; closure recorded** (2026-11-20). Schema 44 delivered.
[ADR-0026](../../adrs/ADR-0026-permissive-access-and-mcp-trust.md) and
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md)
accepted 2026-11-19.
Primary class: capability and security.
Owner surface: Autonomy (grants), Integration (MCP), Memory (write path).
Refs: [autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[A004](004-lead-verification-and-owner-queue.md),
[A005](005-memory-hierarchy-and-hybrid-retrieval.md),
[spec](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md),
[roadmap](../../002-long-term-roadmap.md),
[mcp architecture](../../../architecture/mcp.md),
[memory architecture](../../../architecture/memory.md),
[ADR-0023](../../adrs/ADR-0023-general-mcp-client.md),
[ADR-0026](../../adrs/ADR-0026-permissive-access-and-mcp-trust.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md).

## 1. Repository baseline

- Schema 43 after A005: agents, slots, messages, notes, blackboard, agent memory.
- The only grant model is the bot MCP slice: a per-tool, metadata-hash-bound
  grant plus a per-call owner approval. That is too slow for an agent tree.
- `mcp.toml` does not exist; there are zero MCP servers, grants or approvals.
- `memories.origin` allows `manual|explicit|import|inferred`; `status` allows
  `active|superseded`.
- `memory_proposals` is the only model-facing write path; it has no expiry and
  its status is `pending|applied|rejected|expired`.
- Live: 11 proposals, all expired, none applied.

## 2. Objective

Give the tree broad, auditable access instead of brittle tool withholding. The
root designates the internet and the MCP servers/tools its tree may use; a lead
sub-delegates a subset. The **MCP server** owns authentication for sensitive
accounts; the harness owns attenuation, audit, budgets, metadata pinning and a
kill switch. There is no per-call owner approval for an agent's MCP read or
write. At the same time, let a persistent agent remember its own work in
quarantine without impersonating the owner.

The design principle is explicit: a capable agent denied a tool may build a
workaround that the harness cannot see. Broad access that is logged is safer
than narrow access that is bypassed.

## 3. Readiness and dependencies

- **Hard:** A004 closed; A005 for memory scope.
- **Interface:** the agent tree, the tool catalog, `mcp.toml`,
  `mcp_tool_metadata`, the memory store, the owner queue.
- **Soft:** A007 (console controls) and A008 (export).
- **Operational:** an MCP server the owner has configured; otherwise the memory
  half ships alone.

## 4. Inspected current-state evidence

- A bot grant is one tool and one metadata hash; a server with ten read tools
  needs ten grants and ten approvals per run.
- `mcp_tool_metadata` has no read-only flag; the review card is the only
  classification.
- Proposal expiry is silent: the five-minute pass marks a proposal expired when
  its target disappears, and the owner is not told. Eleven live proposals
  reached that state.
- A wake's prose is always tainted; a wake cannot write memory directly.
- The catalog's capability class is documentation, not enforcement; grants must
  be enforced at dispatch.

## 5. Invariants

- A child's grant is always a subset of its parent's. A grant that would widen
  the set is refused at grant time and at dispatch.
- The owner configures which MCP servers exist and approves each tool's metadata
  once. The root may designate any configured server/tool to its tree; it cannot
  grant a server the owner never added.
- There is **no per-call owner approval** for an agent's MCP call. The server's
  authentication and policy govern the call; the harness audits it, charges it
  and can kill it.
- Internet access is the default for every agent; the root's global search
  setting applies. Search tools do not need a per-agent grant.
- Every grant, revocation, denial, escalation and MCP call is an audit row; the
  owner can see the whole tree's access and activity.
- A revoked grant, a disabled server or the kill switch stops the next call.
- A metadata change re-quarantines the tool until the owner approves the new
  hash; a grant bound to the old hash is invalid.
- An autonomous memory write is `origin='autonomous'`,
  `evidence_role='assistant'`, confidence at most 0.5, and
  `status='quarantined'`. It never supersedes owner evidence and never enters
  the profile, pinned or summary segments.
- An autonomous write cites stored evidence — a task result's evidence field or
  a stored tool result — never the agent's own prose.
- Retrieval includes at most two quarantined items and 2 KiB, labelled
  `[unverified]`.
- A proposal never disappears silently; expiry is notified and explained.
- Memory is host-side and never mounted in the shared VM; a grant to the
  workspace does not grant memory.

## 6. Non-goals

- A harness credential store for email or accounts; that is the MCP server's job.
- Bypassing an MCP server's authentication or policy.
- Auto-applying memory proposals.
- Cross-agent or shared memory.
- Model-authored tool definitions or server registration.
- Removing the kill switch or the audit.

## 7. Storage and protocol changes

### Migration 0044

```sql
CREATE TABLE agent_grants (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  capability TEXT NOT NULL CHECK(length(capability) BETWEEN 1 AND 200),
  scope_json TEXT NOT NULL DEFAULT '{}'
    CHECK(length(scope_json) <= 4000),
  granted_by_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  granted_at_ms INTEGER NOT NULL,
  expires_at_ms INTEGER,
  revoked_at_ms INTEGER
);
CREATE INDEX agent_grants_agent ON agent_grants(agent_id, revoked_at_ms);

-- Widen the memory CHECKs; SQLite requires a rebuild. Preserve FTS triggers.
CREATE TABLE memories_new ( ... origin CHECK(origin IN
  ('manual','explicit','import','inferred','autonomous')),
  status CHECK(status IN ('active','superseded','quarantined')) ... );
INSERT INTO memories_new SELECT ... FROM memories;
DROP TABLE memories;
ALTER TABLE memories_new RENAME TO memories;
-- Recreate memory_entities, memory_fts and every trigger.

ALTER TABLE memory_proposals ADD COLUMN expires_at_ms INTEGER;
ALTER TABLE memory_proposals ADD COLUMN target_hash TEXT;
ALTER TABLE memory_proposals ADD COLUMN stale_reason TEXT
  CHECK(stale_reason IS NULL OR length(stale_reason) <= 300);

ALTER TABLE mcp_tool_metadata ADD COLUMN read_only INTEGER NOT NULL DEFAULT 0
  CHECK(read_only IN (0,1));
```

### Capability model

- Capability strings: `tool:<id>`, `mcp_server:<id>`, `mcp_tool:<server>:<tool>`,
  `workspace`, `memory:<agent_id>`, `network:<class>`.
- The owner's configuration (which servers exist, which tools are approved) is
  the outer bound. A root grant has `granted_by_agent_id NULL` for owner-granted
  capabilities or the root's id for delegated ones.
- At grant time, compute the parent's effective set and refuse a capability it
  does not hold. At dispatch, re-check the grant and the parent chain.
- A grant may expire; an expired grant is ignored and audited.
- Read-only is an audit/UI label, not a gate: a write tool is allowed if the
  server and tool are designated and the server authorizes the call.

### Tools

- `grant_capability { agent_id, capability, scope?, expires_at? }` — root or
  lead, subject to attenuation.
- `revoke_capability { grant_id }` — the grantor or an ancestor.
- `request_capability { capability, reason }` — any agent; creates a `request`
  message; the parent grants, denies or escalates.
- `memory_remember { item_id, title, content, kind, quote, rationale, entities }`
  — persistent agents only; the quote must resolve to stored evidence, never the
  agent's prose.
- `memory_propose` stays for owner-applied proposals; a proposal is not
  evidence.

### Internet and MCP dispatch

- `web_search`, `web_fetch` and `research` are advertised to every agent; the
  root's global `web_search_enabled` and readiness apply. No grant is required.
- An MCP server is advertised to an agent only when the agent holds a grant for
  the server or a specific tool, the server is enabled, and the tool's current
  metadata hash is approved by the owner.
- A call checks: grant chain → server enabled → metadata hash approved → per-run
  MCP budget → transport. It never asks the owner mid-run.
- A write tool is allowed under the same chain; the server's policy is the
  authorization boundary. The call is audited with server, tool, agent, group
  and outcome; argument values are not stored.
- The global kill switch and a per-root kill switch stop the next call. A
  revoked grant or a disabled server stops it immediately.
- The per-run MCP call budget and the per-agent token budget still apply.

### Memory quarantine

- A quarantined item is retrievable only in the labelled segment; it is never in
  the profile, pinned or summary segments.
- The owner queue gains a quarantine audit row: promote, edit or reject, with
  bulk actions.
- A promotion is a conditional update; a stale promotion is a 409.
- `use_count` counts a citation like any other item.

### Proposal lifecycle

- `expires_at_ms` defaults to 14 days; the five-minute pass notifies the owner
  24 hours before expiry and marks the proposal `expired` with a
  `stale_reason` instead of silently discarding it.
- Applying re-resolves the target and the quote; a stale target fails with a
  typed reason and stays reviewable.
- Bulk apply/reject is one transaction; a protected target still asks.

## 8. Ordered work packages

**WP1 — Migration and grants.** Schema 44, the grant table, attenuation
evaluation, the owner-configured outer bound, audit.

**WP2 — Grant tools and requests.** Grant/revoke/request, deny, escalate,
expiry, dispatch re-check.

**WP3 — Internet and MCP dispatch.** Default search tools, server/tool
advertisement, hash check, no per-call owner approval, kill switches, audit.

**WP4 — Memory quarantine.** The memories rebuild, `memory_remember`, stored
evidence, labelled retrieval, audit queue.

**WP5 — Proposal lifecycle.** Expiry, notice, stale reason, re-resolution, bulk
actions.

## 9. Crash, cancel and concurrency

- A grant is one transaction; a crash leaves it or nothing.
- Attenuation is evaluated at grant time and again at dispatch; a revoked parent
  grant invalidates the child's next call.
- A quarantine write is one transaction; a crash leaves the item or nothing.
- A promotion is a conditional update; a stale promotion is a 409.
- The expiry pass is idempotent; a notification is deduplicated by proposal id.
- A kill switch or a revocation between discovery and call fails closed.

## 10. Migration and compatibility

- Migration 0044 rebuilds `memories`; every row, entity and FTS entry is
  preserved and tested.
- Existing proposals get no expiry and are reviewable as today.
- Existing MCP servers stay enabled; no grant is widened. The old per-call
  approval path is removed for agent runs, not for the owner's own chat.
- Export format 10 carries `origin`/`status`; grants, approvals and audit stay
  local.
- Backup scrubs grants and approvals and restores agents with capabilities
  paused.

## 11. Tests and verification commands

- Store: grant attenuation, owner-configured bound, expiry, revocation, memories
  rebuild, quarantine visibility.
- Server: grant/revoke/request/deny/escalate, dispatch refusal, default search,
  MCP call without owner approval, hash change fails closed, kill switch,
  budget.
- Web: grant tree, quarantine queue, MCP server/tool designations.
- E2E: a root grants a lead a server; the lead grants a subagent a read tool;
  the subagent calls it without an owner prompt; the audit shows the call; a
  revoked grant stops the next call; a wake writes a quarantined note; the owner
  promotes it.
- Gates: the full workspace commands.

## 12. Docs

- `architecture/agents.md` gains capabilities, attenuation and the permissive
  access model.
- `architecture/mcp.md` gains per-agent grants, server-side auth and the removal
  of per-call approval for agents.
- `architecture/memory.md` gains autonomous writes, quarantine and the label.

## 13. Acceptance

1. Every agent has internet access by default; the root's global switch applies.
2. A root can grant a lead any configured MCP server/tool without asking the
   owner; a lead can grant a subset to a subagent.
3. An agent's MCP call runs without a per-call owner prompt and is audited.
4. A grant outside the configured set is refused or escalated.
5. A revoked grant, disabled server or kill switch stops the next call.
6. A metadata change re-quarantines the tool until the owner approves it.
7. An agent writes a quarantined memory with a quote from stored evidence; it
   never appears as owner evidence.
8. Retrieval includes at most two labelled unverified notes.
9. A proposal expires with a reason and a prior notification, never silently.
10. Memory is never mounted in the shared VM.
11. All gates pass; the e2e evidence is captured.

## 14. Stop conditions

- Stop if a child grant can exceed its parent's at dispatch.
- Stop if the harness starts storing account credentials instead of delegating
  auth to the MCP server.
- Stop if a quarantined item can enter the profile, pinned or summary segments.
- Stop if memory is reachable through the shared VM.
- Stop if the memories rebuild cannot preserve every row and FTS entry.
- Re-scope if a server needs a new transport; that is an Integration milestone,
  not a grant model.

## 15. Closure evidence and handoff notes

Closure evidence: a record under `plans/closure/autonomy/` with the attenuation
matrix, the permissive-access proof, the MCP no-prompt call evidence, the
quarantine evidence and the known risks.

This is the access boundary. The harness does not try to be the only lock: it
gives the tree broad, logged access, lets the MCP server own authentication, and
keeps the kill switch. Do not reintroduce per-call owner approvals for agents;
do not move credentials into the harness.
