# Bots M029 — Capability policy modes over the shipped grant surface: closure record

Status: **closed**, 2026-12-07, at schema 67. One additive migration. Seven of the eight acceptance
items are met as written; item 3 is met in the stronger form that the plan allows, and the reason is
recorded below. A bot may now hold a `block`, `ask` or `allow` mode per capability. A blocked call is
refused before an approval row exists, so a blocked capability never leaves a pending approval behind,
and the refusal is audited with the argument hash only.

Plan: [029-capability-policy-modes](../../implementation/bots/029-capability-policy-modes.md).
Source roadmap: [bots roadmap](../../subsystems/bots-roadmap.md).
Authority: [ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md). No new ADR: the plan adds a
policy over the shipped grant surface and changes no durable decision.

Baseline: `7c58094` plus the committed Integration M019 tree (`aa21f0f`).

## What changed

| Area | Change |
|---|---|
| Schema | `crates/eggui-store/migrations/0067_bot_capability_policy.sql`: one `bot_capability_policy` table keyed by `(bot_id, capability)`. Schema 66 → 67. |
| Store | `crates/eggui-store/src/bot_mcp.rs`: `list_bot_capability_policy`, `get_bot_capability_policy_mode`, `set_bot_capability_policy_mode` and `record_bot_capability_policy_audit`. The mode write and the invalidation of the capability's pending approvals share one immediate transaction; an audit failure rolls the whole write back. |
| Server | `crates/eggui-server/src/bots/policy.rs`: the policy route handlers and `enforce_capability_policy`, extracted out of `bots/mcp.rs` so the rule is directly testable. The dispatcher calls it before an approval row is created. |
| Contract | `GET|PATCH /api/v1/bots/{id}/capability-policy`; DTOs `CapabilityPolicyEntry`, `CapabilityPolicy` and `SetCapabilityPolicyRequest`; schema and generated client regenerated. |
| Web | `web/src/lib/bot-capability-policy.ts` (the pure mode logic), `components/bots/BotCapabilityPolicyPanel.svelte` embedded in `BotMcpCapabilities.svelte`. |

## Requirements-to-evidence matrix

### Plan §10 acceptance

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | An absent policy row leaves every existing bot behaving exactly as today | **met** — `get_bot_capability_policy_mode` answers `ask` for a granted capability with no row, and the table's absence is handled as well. Store test: `capability_policy_absent_rows_keep_legacy_defaults_for_existing_bots`. |
| 2 | `block` refuses the call, creates no approval and writes an audit denial | **met** — `enforce_capability_policy` runs before the approval row is written, so a blocked call creates none; the denial is audited with the argument hash and no argument value. Server acceptance test: the block refuses before an approval row exists and audits the denial. |
| 3 | `allow` skips the card only for the executor's low-risk read allowlist; a third-leg call under `allow` still requires the single-use approval | **met, in the stronger form** — the MCP dispatch layer has no trusted read-only classification, so there is no low-risk read allowlist to honour. The API therefore refuses `mode=allow` with `policy_not_allowed`, the panel disables the allow button and says why, and a third-leg call under an `allow` row still requires the single-use approval. The executor's behaviour is proved by an acceptance test that seeds an `allow` row directly: the call still produces the ordinary approval. The plan's stop condition — the UI must not imply that `allow` means "never ask" for a mutation — holds. |
| 4 | An ungranted capability stays blocked under every mode | **met** — `get_bot_capability_policy_mode` answers `block` for an ungranted capability before it looks at the stored mode. |
| 5 | A mode change takes effect on the next call and invalidates pending approvals for that capability | **met** — the mode is read on every dispatch, and `set_bot_capability_policy_mode` invalidates the capability's pending approvals in the same transaction. Store test: `capability_policy_round_trip_and_block_invalidate_pending_approval`. |
| 6 | The panel shows the class and explains a disabled `allow` | **met** — `BotCapabilityPolicyPanel` shows the capability class and the plain reason the allow control is unavailable. |
| 7 | Policy changes and blocked attempts appear in the audit | **met** — `record_bot_capability_policy_audit` records changes, denials and skips, and carries only the argument hash. Store test: `capability_policy_audit_records_changes_denials_skips_and_only_argument_hashes`; a failed audit rolls the mode write back (`capability_policy_audit_failure_rolls_back_mode_and_approval_invalidation`). |
| 8 | All gates pass | **met** — `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, the store and server suites, `npm run check`, `npm run test`, `npm run build` and the 55-spec Playwright suite. |

## Known limits

- The policy covers the shipped MCP-invocation capability surface. The broader ADR-0020 capability
  settings remain open, and a delegated agent cannot hold a looser policy than its root because the
  policy is read for the bot that owns the run.
- The `allow` mode is refused for MCP capabilities only. A capability class the executor can prove is
  read-only would be the precondition for letting `allow` skip the card.
