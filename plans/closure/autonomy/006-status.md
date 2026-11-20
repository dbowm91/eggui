# A006 — Permissive access and MCP trust: closure record

Status: **implemented; Rust package gates pass; live E2E not run** (2026-11-20).
Plan: [A006 — Autonomous writes and MCP trust](../../implementation/autonomy/006-autonomous-writes-and-mcp-trust.md).
Architecture: [Agents](../../../architecture/agents.md), [MCP](../../../architecture/mcp.md).
Decisions: [ADR-0026](../../adrs/ADR-0026-permissive-access-and-mcp-trust.md), [ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md).

Implementation commit: **none**. The root checkout remains uncommitted; no server process was started.

## Delivered scope

- **Schema 44** adds attenuated agent grants and access audit, widens memory origin/status for autonomous quarantine, adds proposal expiry/target-hash/stale fields, and records deduplicated expiry notices (crates/eggui-store/migrations/0044_agent_grants_and_quarantine.sql). The rebuild regression preserves two existing memories, both entities, both FTS rows, matching FTS content and all five triggers (crates/eggui-store/src/agent_grants.rs:795).
- **Grants and requests** are bounded by owner configuration and the complete ancestor chain. Dispatch rechecks the chain, server state, current approved metadata, global switch and per-root switch. Requests enter the owner queue and can be resolved by the owner; the direct flow is covered by root_capability_request_reaches_owner_queue_and_grant_resolves_it (crates/eggui-server/src/main.rs:33937). The store attenuation/expiry/revocation test is grant_chain_attenuates_rechecks_expiry_revocation_and_audits (crates/eggui-store/src/agent_grants.rs:908).
- **Agent MCP dispatch** is included in the MCP catalog’s AGENT surface while deep research and scheduled surfaces remain excluded (crates/eggui-server/src/tools/catalog.rs:935). The fake-server test proves a granted agent call executes without chat consent or owner approval, is audited without argument text, fails closed when metadata changes, and is refused after revocation (crates/eggui-server/src/main.rs:34466). The MCP server remains the authentication/policy boundary; no account credential store was added.
- **Memory quarantine** accepts only stored task evidence, writes origin=autonomous and status=quarantined, and supplies a separate labelled segment. The store test rejects invented evidence and checks the two-item/2 KiB retrieval bound (crates/eggui-store/src/agent_grants.rs:1021). The server context test stores a real quarantined note and verifies it is absent from the trusted memory portion and present only in the unverified segment (crates/eggui-server/src/agents.rs:3625).
- **Proposal lifecycle** captures target hashes, uses typed stale/expired errors, preserves stale proposals for review, and notifies through the existing owner queue. Notice claiming is deduplicated (crates/eggui-store/src/agent_grants.rs:1138); the queue projection test asserts an expiring proposal is visible as memory_proposal_expiring (crates/eggui-store/src/agents.rs:4179). The HTTP apply regression returns a typed conflict for a changed target and leaves the proposal pending (crates/eggui-server/src/main.rs:32483, assertion at :32731). No second generic notification channel was added.
- **Local backup** scrubs agent_grants and writes every root’s agent-MCP switch disabled into the snapshot. The backup regression restores a previously enabled/granted root and verifies that its grant is absent and switch paused (crates/eggui-server/src/local_ops.rs:168, test at :1251).
- The A006 capability sections are documented in architecture/agents.md:57 and architecture/mcp.md:293.

## Attenuation matrix

| Grant/dispatch boundary | Effective bound | Evidence |
|---|---|---|
| Owner → root | Only capabilities within the owner-configured outer bound; MCP requires a configured server and currently approved tool metadata. | Owner grant/request handlers validate MCP configuration (crates/eggui-server/src/agents.rs:181, :246). |
| Root → lead | A root may designate capabilities in its effective set; grants carry scope and optional expiry. | grant_chain_attenuates_rechecks_expiry_revocation_and_audits (crates/eggui-store/src/agent_grants.rs:908). |
| Lead → descendant | Capability and scope must be subsets of the grantor’s effective set; a child cannot widen a server grant into a broader capability. | Store test attempts a wider child grant and is refused; dispatch rechecks the chain. |
| Any agent MCP call | Global switch, root switch, enabled server, current metadata hash and effective grant must all still hold at dispatch. | Agent fake-server test covers success, changed hash and revocation (crates/eggui-server/src/main.rs:34466). |
| Backup/restore | No agent grant survives; each restored root’s MCP switch is off until owner action. | backup_scrubs_mcp_tool_metadata_and_restore_starts_quarantined (crates/eggui-server/src/local_ops.rs:1251). |

## Acceptance evidence and classification

| Criterion | Result |
|---|---|
| Internet tools remain available to agents without a per-agent grant. | The common chat-or-later catalog surface includes agents; no grant gate was added to that path. Full server suite passed. No live internet call was made. |
| Configured MCP can be designated to the tree and attenuated down descendants. | Store grant-chain test passes; server owner-resolution path passes. |
| Agent MCP executes without a per-call owner prompt and is audited. | Fake-server dispatch passes with conversation consent false; audit contains success metadata and no argument values. |
| Unconfigured/widening capability requests fail closed. | Owner routes validate MCP configuration; grant-chain test refuses widening. |
| Revocation, metadata change and kill switches stop a subsequent call. | Agent test covers revocation and hash change; existing MCP suite covers the global kill switch and tool quarantine. Root switch is checked again at dispatch. |
| Autonomous memory is evidence-backed, quarantined, and kept out of trusted memory. | Store evidence rejection and real server-context quarantine assertions pass. |
| Retrieval is at most two notes and 2 KiB. | Store assertion passes with three notes, including two 800-byte notes. |
| Proposal expiry has a reason and visible notice; stale apply is reviewable. | Deduplicated notice, owner-queue visibility and typed HTTP target-change assertions pass. |
| Memory is not mounted in the shared VM. | No memory-to-VM mount or tool was added; host-side separation remains by construction. This was not exercised with a running VM. |
| Required gates / E2E evidence. | Store and server Rust suites pass. Browser/web E2E and a live server/MCP environment were not run under the no-server and frontend-scope constraints. |

## Verification

| Command/check | Result |
|---|---|
| EGGUI_DATA_DIR=target/a006-final-store-data EGGUI_CONFIG_DIR=target/a006-final-store-config CARGO_TARGET_DIR=target/a006-cargo cargo test -p eggui-store | **240 passed, 0 failed.** |
| EGGUI_DATA_DIR=target/a006-final-server-data EGGUI_CONFIG_DIR=target/a006-final-server-config CARGO_TARGET_DIR=target/a006-cargo cargo test -p eggui-server | **875 passed, 0 failed, 4 ignored.** |
| Targeted agent MCP dispatch test | **1 passed**; fake-server test includes metadata-change quarantine and revocation. |
| git diff --check on A006-owned changed paths | **Pass.** |
| Rust formatting check / full-workspace gates | Not run. Existing shared-file formatting drift was left untouched; package tests compile the changed Rust. |

## Exclusions, assumptions and remaining risks

- This pass did not edit web/**, architecture/memory.md, plans/registry.md, the autonomy roadmap, or portable export/import implementation. Existing work in those paths was left untouched. The A005 memory architecture document remains outside this ownership scope.
- Backup testing covers an enabled root grant and root switch; code removes all agent_grants rows and disables every root. A separate multi-level backup fixture was not added.
- MCP integration uses an in-process fake server. Live account authentication, third-party server policy, real credentials and transport behavior were not exercised; credentials remain the MCP server’s responsibility.
- No browser E2E, live server, shared-VM runtime, or full-workspace gate was run. Those remain the only material unverified integration gates; no hard code blocker remains in the assigned Rust scope.
- **Closed by `web/e2e/mcp-agent.spec.ts`.** The browser now proves the agent MCP trust path against a REAL MCP server process (the stdio fixture `web/e2e/fixture-mcp-server.mjs`): the owner registers the server, reviews and approves its `search_notes` tool, grants the root agent the attenuated capability `mcp_server:a006fixture`, and the agent calls the tool. The scenario asserts that the tool result reached the agent, that the access-audit row names the tool and carries no argument values, and that no review, approval or capability-request row was opened — the owner is not prompted per call. A negative control with the grant removed fails at the same assertion, so the proof has teeth. The MCP fixture's own server is still a local fixture: third-party server policy and real credentials remain out of scope and are not exercised.

## Final line gates

The whole A001–A008 line was gated together after this milestone landed. The
current numbers are in the roadmap's
[final line gates](../../subsystems/autonomy-roadmap.md#final-line-gates); the
table above is this milestone's own point-in-time measurement.
