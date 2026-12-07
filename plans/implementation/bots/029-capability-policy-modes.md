# Bots M029 — Capability policy modes over the shipped grant surface

Status: **closed** (2026-12-07). Implemented with one additive migration at
schema 67. Closure record: [closure record](../../closure/bots/029-status.md).

Source roadmap: [bots roadmap](../../subsystems/bots-roadmap.md).
Decisions: [ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md)
(the Rule of Two and parameter-bound approvals), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).
Related: [Bots M005](005-mcp-invocation-grants.md) (the shipped MCP-invocation
slice), [Hosting H003](../hosting/003-roles-permissions-audit-and-admin-console.md)
(shares the permission vocabulary, not the storage).

Primary class: owner-facing policy over an existing authorization executor.

## 1. Objective

Give the owner a readable policy per bot capability — **allow**, **ask** or
**block** — over the MCP-invocation grants that already ship, so routine
read-only calls do not require a card and third-leg actions still do. This is a
policy surface, not a new capability: broader ADR-0020 capabilities (settings
writes, plugin installs, skill authoring, external send) remain open and are
not delivered here.

## 2. Readiness and dependencies

- **Hard:** none. Bots M005's MCP-invocation slice is implemented at schema 39.
- **Interface:** the grant, approval and audit tables; the capability routes
  under `/api/v1/bots/{id}`; the bot capability panel in the web app.
- **Operational:** a browser gate for the policy panel and an executor test
  matrix that proves no third-leg action bypasses approval.

## 3. Inspected current-state evidence

- Bots hold per-capability grants bound to tool metadata
  (`crates/eggui-store/src/bot_mcp.rs`); approvals are exact-argument,
  single-use and consumed conditionally.
- The executor already distinguishes a low-risk read allowlist from every write,
  install, registration or send; unknown capability or tool fails closed.
- Two kill switches exist (per-bot and global), and a 20-action local-day limit
  bounds mutations.
- There is no policy mode: a granted capability is either on the low-risk path
  or produces an approval card. The owner has no way to say "never ask me for
  this read" or "never allow this class at all" beyond revoking the grant.
- The bot settings surface lists grants but has no per-class policy control.
- ADR-0020 §5 requires unattended wakes to propose rather than act; a naive
  "always allow" mode would violate it.

## 4. Invariants and non-goals

- **`allow` never authorizes a third-leg action on its own.** It can skip the
  card only for capabilities the executor already classifies as low-risk
  read-only. Every write, install, registration or send still requires the
  existing single-use approval, even under `allow`.
- `block` refuses before an approval row is created, and invalidates pending
  approvals for that capability.
- An ungranted capability is blocked regardless of mode; a mode never creates a
  grant.
- The policy is per bot and applies to the bot's runs and wakes; delegated
  agents inherit the stricter of their own grant and the root policy.
- Policy changes are audited and take effect on the next call.
- **Non-goals:** new capabilities, per-argument policy expressions, standing
  approvals for third-leg actions, a model-editable policy, and per-agent
  policy independent of the root.

## 5. Expected changes

**Storage:** one additive table (next schema number), e.g.
`bot_capability_policy(bot_id, capability, mode, updated_at_ms)` with
`mode IN ('allow','ask','block')`. An absent row means `ask` for a granted
capability and `block` for an ungranted one. Builtin defaults preserve today's
behaviour exactly.

**Executor:** resolve `(bot, capability, tool)` to a mode before the approval
path. `block` returns `capability_blocked` and writes an audit denial.
`allow` consults the existing low-risk allowlist; if the capability is not on
it, the result is the ordinary approval flow. `ask` is today's behaviour. A
mode change to `block` expires pending approvals for that capability in the
same transaction.

**Routes:** `GET /api/v1/bots/{id}/capability-policy` and
`PATCH /api/v1/bots/{id}/capability-policy` (owner only), returning the
capability class, grant state, mode and whether `allow` is available for it.
The response says plainly when `allow` is disabled because the capability is
third-leg.

**UI:** a Policy section in the bot capability panel: one row per capability
with grant state, mode segmented control and a short explanation. `allow` is
disabled with a reason on third-leg classes. Changing a mode shows what will
still require approval. The Settings Bots subsection links to the same panel.

**Audit:** policy changes, blocked attempts and skipped cards are recorded with
bot, capability, mode, decision and run id; the audit never stores arguments
beyond the existing argument hash.

## 6. Work packages

1. **Policy storage and defaults.** The additive table, backfill semantics
   (absent = ask/block), and a store test that no existing bot changes behaviour
   on upgrade.
2. **Executor resolution.** Mode lookup before the approval path, the low-risk
   test, blocked refusal, pending-approval invalidation, and audit entries.
3. **Contract.** The two routes, the capability-class field, stable error codes
   (`capability_blocked`, `policy_not_allowed`) and the generated client.
4. **UI.** The policy rows, disabled `allow` explanation, optimistic update with
   rollback on error, and the Settings link.
5. **Tests.** A matrix over granted/ungranted × allow/ask/block × low-risk/
   third-leg × tainted/untainted run; a browser test that a third-leg call still
   shows the approval card under `allow`; an audit test.

## 7. Crash, cancel and concurrency semantics

A mode change is one transaction with the pending-approval invalidation; a crash
leaves either the old mode and approvals or the new mode with none. Two owners
(one account, one admin? no — bot owner is the account) are not a case in v1.
An in-flight call keeps the decision it started with and settles; the next call
uses the new mode. `block` does not cancel an already-approved execution; it
prevents the next one.

## 8. Migration and compatibility

Additive, with defaults that reproduce today's behaviour. An older binary
ignores the table. No export change; policy is server-local like grants. The
portable bundle continues to exclude grants and usage.

## 9. Tests and verification

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=4 capability_policy
cargo test -p eggui-server --bin eggui -- --test-threads=4 capability_policy
export PATH=/opt/homebrew/opt/node@22/bin:\$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

## 10. Acceptance

1. An absent policy row leaves every existing bot behaving exactly as today.
2. `block` refuses the call, creates no approval and writes an audit denial.
3. `allow` skips the card only for the executor's low-risk read allowlist; a
   third-leg call under `allow` still requires the single-use approval.
4. An ungranted capability stays blocked under every mode.
5. A mode change takes effect on the next call and invalidates pending
   approvals for that capability.
6. The panel shows the class and explains a disabled `allow`.
7. Policy changes and blocked attempts appear in the audit.
8. All gates pass, including the browser and executor-matrix tests.

## 11. Stop conditions

Stop and re-scope if: any third-leg action can execute without approval; a mode
can create or widen a grant; a delegated agent can use a looser policy than its
root; the policy needs model-editable storage; or the UI implies `allow` means
"never ask" for a mutation.

## 12. Closure evidence and handoff

The closure record must include the matrix results, the third-leg-under-allow
browser evidence, the audit sample and the migration default test. It must state
that the broader ADR-0020 capabilities remain open and that this plan is policy
only. Hosting H003's permission catalogue is a separate model and is not a
dependency.
