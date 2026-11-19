# Bots M005 — Bot MCP invocation grants

Status: **implementation added; final validation and independent security review pending**. Schema 39, migration `0039_bot_mcp_capabilities.sql`. This is a scoped M005 implementation slice, not closure of every capability authorized by ADR-0020.

Roadmap: [Bots](../../subsystems/bots-roadmap.md). Decision: [ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md). Related MCP architecture: [General MCP client](../../../architecture/mcp.md).

## Objective and scope

Allow an owner to grant a bot access to a specific already owner-approved general MCP tool, while requiring fresh owner authorization for each exact call. Preserve default deny, keep bot grants independent from ordinary-chat MCP consent, and ensure unattended wakes can propose but cannot execute calls.

This slice implements **MCP invocation only**. It does not register MCP servers, add other bot capabilities, or implement settings/plugin/skill mutation or external communication. Those remain open work under the broader ADR-0020 milestone.

## Security contract

- A bot grant is scoped to one bot, server, tool and current full metadata hash. Changed MCP metadata invalidates the grant; ordinary MCP owner approval remains a prerequisite.
- Bot discovery exposes only currently approved MCP tools with a matching active bot grant. Missing, stale or revoked grants fail closed.
- Each proposed call stores canonical arguments, the arguments hash, metadata hash and requesting run. The owner sees the exact arguments before approving. Every invocation requires a new approval because arbitrary MCP tools cannot be reliably classified as read-only.
- An approval expires after 15 minutes, is single-use, and is atomically consumed against the same bot, tool metadata and argument hash. Execution uses the stored arguments directly and does not resume the model run. Replay, mismatch, expiry, revocation, metadata change or pause refuses execution.
- The per-bot pause and global MCP kill switch invalidate pending approvals and remain authoritative at execution. A separate per-bot limit permits at most 20 actions per local day.
- Audit records retain hashes and decisions, not argument values. Backup snapshots remove grants and pending approvals and restore bot MCP capabilities paused.
- Ordinary-chat consent remains a separate control and is neither read as bot consent nor changed by bot grants.

## Implementation surfaces

- Store and migration: `crates/eggui-store/src/bot_mcp.rs`, `crates/eggui-store/migrations/0039_bot_mcp_capabilities.sql`.
- Bot discovery, proposal dispatch and owner execution: `crates/eggui-server/src/bots/mcp.rs`, wired through the bot and MCP routes.
- Owner controls: `web/src/lib/components/bots/BotMcpCapabilities.svelte` and the bot settings/API integration.
- Backup scrubbing: `crates/eggui-server/src/local_ops.rs`.

## Acceptance and validation

The focused end-to-end test `bot_mcp_grants_propose_exact_calls_and_owner_approval_executes_once` covers no-consent bot grant behavior, proposal-only dispatch, one-time exact-argument execution, hash tampering, per-bot pause, denial, global-switch invalidation and argument-free audit. Backup coverage verifies grants and approvals are scrubbed and restored bots are paused. A store regression test verifies expiry scrubbing before the pending-approval limit; MCP-host tests verify kill-switch and per-bot gates serialize with invocation activity.

Required final gates: Rust formatting; the `eggui-store` and `eggui-server` tests; web type/Svelte checks; and independent security review. Results will be recorded when those gates finish.
