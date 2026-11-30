# A009 — Delegation budgets: shares, awareness and upward requests

Status: **ready** (2026-11-30). SQL migration 57, additive.
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md) is
**accepted** on 2026-11-30 by owner direction, and this plan has no other hard
dependency, so it is ready to implement. Nothing in it has been implemented yet.
Primary class: autonomy, metering.
Owner surface: Autonomy (agent tree and budgets), Bots (daily budget, wakes).
Refs: [autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[A002](002-agents-groups-and-work-items.md),
[A003](003-delegation-and-subagents.md),
[A004](004-lead-verification-and-owner-queue.md),
[A006](006-autonomous-writes-and-mcp-trust.md),
[Bots M002](../bots/002-bot-token-budget-and-pause-controls.md),
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md),
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md).

## 1. Repository baseline

- HEAD 84c945d, schema 56, clean tree. Local commits only, never pushed.
- A root agent is bound to a bot and carries the bot daily budget; leads and
  subagents carry their own `daily_token_budget`.
- `delegate_agent` (`crates/eggui-store/src/agents.rs:706-840`) requires an
  absolute `budget_tokens` on every call and refuses the delegation when
  `budget_tokens` exceeds `remaining_agent_allowance` (refusal at
  `crates/eggui-store/src/agents.rs:778-780`).
- `remaining_agent_allowance` (`crates/eggui-store/src/agents.rs:3459-3497`)
  already computes the honest headroom: the parent daily budget minus tree spend
  today, minus bot spend today, minus the committed budgets of live siblings.
  It is the only correct source for a share and it is not exposed to the model.
- `validate_token_tree` (`crates/eggui-store/src/agents.rs:466`) and the lifecycle
  budget check (`:3604`) are the final authority over the tree.
- `build_agent_context` (`crates/eggui-server/src/agents.rs:2221-2346`) prints the
  item goal and acceptance, a `Daily token budget` line, a delegation slot count
  and an `Allowed tools` line. It prints no spend, no remaining amount and no
  instruction that a budget can be raised.
- `request_budget` stores a `request` message and wakes the parent
  (`crates/eggui-server/src/agents.rs:3135-3239`) and nothing in that path raises a
  budget. The only write is `raise_agent_budget`
  (`crates/eggui-store/src/agents.rs:3591`, allowance check at `:3604`), reached from
  the owner action path (`crates/eggui-server/src/agents.rs:4012`).
  `ManageSubagentInput` has no budget field (`:2551-2561`), so a lead holds no tool
  that can fund its own child. The root of an autonomous bot does auto-answer its own
  `request_capability` (`:3166-3198`), which is the precedent for self-resolution.
- Exhaustion fails the run instead of blocking the item. Dispatch checks
  `item.spent_tokens >= item.budget_tokens` and the agent daily budget before a
  provider call (`crates/eggui-server/src/main.rs:15866-15897`, `:15931`), calls
  `notify_budget_exhausted` (`crates/eggui-server/src/agents.rs:4139-4152`) which
  sends one report and wakes the parent, then fails the run with `budget_exhausted`
  and stops. The parent is told but has no way to act, so the line stalls.
- `task_items.state` already admits `blocked` and `task_items.blocked_reason`
  already exists with a 500-character bound, so a budget stop needs no state
  change.
- Live evidence from the 2026-11-30 review: root 684,702 tokens over 13 runs
  against 132,973 tokens over 9 runs for 9 descendants (84% in the root), six of
  eight children ended `budget_exhausted` after one run each, and the model-chosen
  child budgets were 5,000 / 10,000 / 15,000 / 20,000 tokens.

## 2. Objective

Make delegation affordable by default and survivable when it runs out. A parent
states a share of what it actually has rather than guessing an absolute; every
agent can see its own budget, spend and remaining amount; a child that runs out
asks upward and is answered by the nearest ancestor able to fund it, instead of
dying with a dead work item.

## 3. Readiness and dependencies

- **Hard:** ADR-0036 acceptance, met on 2026-11-30 by owner direction, which is
  what gives the share formula, the floor and the exhaustion semantics their
  authority.
- **Hard:** none technical beyond the baseline above; this plan touches no other
  in-flight migration.
- **Interface:** `DelegateAgent`, `ManageAgentInput`, `ManageSubagentInput`,
  `remaining_agent_allowance`, the `agents` and `task_items` row shapes, the agent
  context builder, the run metering rows, and the portable export agent section
  (format 11).
- **Soft:** [A010](010-tool-access-and-capability-escalation.md) documents the
  inherited tool set in the same context section; [Bots M022](../bots/022-orchestrator-steering.md)
  prints budget state in the Team section. Neither blocks this plan.
- **Operational:** a scratch data directory for the migration rehearsal, and one
  live observation window long enough to see a child exhaust and recover.

## 4. Inspected current-state evidence

- `delegate_agent` validates `input.budget_tokens < 0` and the parent allowance
  inside one immediate transaction (`crates/eggui-store/src/agents.rs:706-840`),
  so a correct share can be resolved in the same transaction without a new
  race window.
- The allowance function excludes the child being edited through
  `excluded_child_id`, which is what a share recomputation needs when a parent
  reallocates.
- `task_items.budget_tokens` and `agents.daily_token_budget` are separate numbers
  today and are written from the same input; a share must keep them consistent.
- The agent context line is a single formatted string; adding spend and remaining
  amounts does not change its shape for the model.
- `handle_agent_request` already persists a `request` message, wakes the parent
  and records an event; the missing half is a parent-side handler that can raise
  a descendant budget.
- The agent detail already renders `AgentBudget` with Allocated, Spent today and
  Allocated to children (`web/src/lib/components/agents/AgentBudget.svelte:42-49`),
  and it already offers raise and lower. It shows no remaining amount and no
  percent, so the web work here is additive rather than new.

## 5. Invariants

- A resolved child budget never exceeds `remaining_agent_allowance` at the moment
  of the write. `validate_token_tree` stays the final authority and is not
  bypassed by the share path.
- A percentage resolves exactly once, into a stored absolute, at delegation or
  management time. Later spend by anyone never retroactively shrinks a committed
  absolute; only a new management call changes it.
- No agent raises its own budget. A request always travels to an ancestor, and
  the granting write is attributed to that ancestor.
- An owner withdrawal, a bot pause or a provider kill switch still wins over any
  share.
- A budget stop is not a failure: the item becomes `blocked`, the agent stays
  usable, and the parent is told.
- The sum of live sibling budgets plus the parent own remaining reserve never
  exceeds the parent allowance.

## 6. Non-goals

- No cross-day banking, borrowing or negative budgets.
- No automatic redistribution of an idle sibling budget without a parent call.
- No change to provider context-window accounting or to the run admission bound.
- No new scheduler: the parent notification reuses the existing wake path owned
  by Bots M003 and Bots M023.
- No aggregate budget for a whole group; a group is not an agent.

## 7. Expected changes

**Storage.** Migration 57 adds `agents.budget_percent` and
`task_items.budget_percent`, both nullable integers with a `1..100` check, so an
absolute-only budget stays representable and historical rows keep null. It also adds
`agent_delegation_events(id, parent_agent_id, requested_kind, requested_title,
budget_percent, resolved_budget, reason_code, detail, created_at_ms)` with an index on
`(parent_agent_id, created_at_ms)`. That table exists because a refused delegation
currently leaves no trace at all: the review saw seven calls produce four children
and could not recover why the other three failed. The lifecycle table cannot hold it,
because its `action` check enumerates the lifecycle vocabulary and has no refusal
member.

**Store.** A share resolver next to `remaining_agent_allowance`, an optional
`budget_percent` on the delegation input, percent acceptance on the management
inputs, a descendant-budget write that a non-root ancestor may call,
and an exhaustion path that blocks an item instead of failing it.

**Server.** `handle_delegate_agent` passes the share through; `build_agent_context`
gains spend, remaining and an upward-request instruction; `handle_agent_request`
gains a budget resolution branch that the requesting agent cannot satisfy itself.

**Protocol.** `delegate_agent`, `manage_agent` and `manage_subagent` accept
`budget_percent`; their results report the resolved absolute and the percent that
produced it.

**Security.** A budget grant is written as an ordinary agent lifecycle mutation
with an audit event naming the granter, the grantee, the previous value and the
new value.

## 8. Work packages

**WP1 — Schema 57 and store fields.** Add the two nullable percent columns, extend
`AGENT_COLUMNS` and the row mapper, extend the `task_items` row mapper, and keep
the existing constraints. *Verifiable when:* the store test suite green and a
migrated copy reports schema 57 with no row rewritten.

**WP2 — Share resolution.** Add a resolver that takes a parent id, an optional
percent, an optional absolute and an excluded child id, and returns the resolved
absolute. Default share is the parent allowance divided by the number of free
slots plus one reserve share for the parent, floored at the configured minimum.
*Verifiable when:* unit tests cover a default share, an explicit percent, an
explicit absolute, an over-request, and a parent with one free slot.

**WP3 — Floor and refusal.** Configure the floor (default 250,000 tokens) and
refuse a delegation that cannot reach it, with a message naming the shortfall and
the parent allowance, and write one `agent_delegation_events` row carrying the
requested share, the resolved budget and the reason code. *Verifiable when:* a
refusal test asserts the error code, that no agent, item or conversation row was
created, and that exactly one refusal row names the shortfall.

**WP4 — Budget awareness in the context.** Extend the single context line to
report budget, spent, remaining and the fact that a raise can be requested, and
name `request_budget`. *Verifiable when:* a context snapshot test asserts the four
facts and that the text appears for main, lead and subagent.

**WP5 — Upward requests.** Extend `handle_agent_request` so a budget request is
answered by the immediate parent, which may grant up to its own remaining
allowance, or escalate with its own request when it cannot. Granting writes the
descendant budget, the percent, an audit event and a reply message.
*Verifiable when:* a three-level test shows a grandchild request funded by a lead,
and a second shows a lead that escalates to the root and the root funding it.

**WP6 — Exhaustion blocks, it does not fail.** Replace the two dispatch checks
(`crates/eggui-server/src/main.rs:15866-15897` and `:15931`) that currently call
`append_run_failed` with a block: `task_items.state = blocked`,
`blocked_reason = budget_exhausted`, a `request` message carrying the spent and
requested amounts, and a parent wake. Keep `notify_budget_exhausted` as the report
path so the parent still receives one message. A top-up resumes the item.
*Verifiable when:* an exhaustion test asserts the blocked state, the reason, the
message and the wake, that the run is not marked failed, and that a top-up returns
the item to `queued`.

**WP7 — Management surface.** Accept `budget_percent` on both management inputs,
allow a non-root ancestor to change a direct child budget, and report the resolved
absolute back. *Verifiable when:* a test grants from a lead and from the root and
asserts both audit rows.

**WP8 — Web and export.** Add the remaining amount and the percent to the existing
agent budget facts without disturbing the three already there, and accept a percent
in the adjust control; carry `budget_percent` in the portable export agent section
so a round trip keeps the provenance. *Verifiable when:* the extended web test
renders all five facts and an export round trip preserves the percent.

## 9. Crash, cancel, error and concurrency semantics

- Resolution and the write happen inside the existing delegation transaction, so
  a crash before commit creates nothing and a retry with the same idempotency key
  returns the original assignment.
- Two concurrent delegations from one parent serialize on the immediate
  transaction; the second sees the first committed budget in
  `remaining_agent_allowance` and cannot over-commit.
- A top-up that races an exhaustion notification is harmless: the item resumes
  from the durable state, and the notification carries the amounts observed at
  block time.
- Cancelling a parent cancels its subtree budget accounting through the existing
  cascade; no separate budget cleanup is added.
- A request that no ancestor can fund returns a refusal message to the requester
  and leaves the item blocked; it does not loop.

## 10. Migration and compatibility

- Migration 57 is additive: nullable columns with a `1..100` check, so existing
  rows get null percent and keep their absolute budget, plus one new table that no
  existing code path reads until this plan wires it up.
- An older export imports with null percent and its stored absolute.
- An older client that sends only `budget_tokens` keeps working; the share path is
  used only when the percent is present or the absolute is omitted.
- Rollback is a schema downgrade: the columns are ignored by the previous binary
  and the absolute budget it already understood still applies, and the new table is
  simply unread.

## 11. Tests

*Focused.* Share resolution and its refusal; the floor; the three-level request
chain; exhaustion to blocked and back to queued; the management audit rows; the
context snapshot; the migration from a schema-56 fixture.

*Broad.* `cargo test -p eggui-store`, `cargo test -p eggui-server`, the web suite
and the existing autonomy fixtures for A002, A003 and A004, which assert the
previous absolute-budget behaviour and must be updated deliberately rather than
deleted.

## 12. Verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
```

Then, on a copy of the live database and never on the live file:

```sh
cp ~/.local/share/eggui/eggui.sqlite3 /tmp/a009-rehearsal.sqlite3
cargo run -p eggui-server -- doctor --db /tmp/a009-rehearsal.sqlite3
```

## 13. Docs

Update the autonomy roadmap milestone table and narrative, the Bots roadmap budget
paragraph, the registry status row, and the agent context documentation that
describes the budget line. ADR-0036 is not modified; its status changes only by
owner direction.

## 14. Acceptance

1. A delegation with no budget argument succeeds and stores a resolved absolute
   at or above the floor, with the percent that produced it.
2. A delegation that cannot reach the floor is refused with a shortfall message,
   creates no agent, item or conversation row, and leaves exactly one refusal
   record naming the shortfall.
3. An agent that exhausts its budget leaves a `blocked` item with
   `budget_exhausted` and a request message to its parent.
4. A lead funds a grandchild request within its own remaining allowance.
5. A lead that cannot fund a request escalates and the root funds it.
6. Every agent context states budget, spent and remaining.
7. The token-tree validator still rejects an over-commit that the share path
   could not have produced.
8. The full gate set is green and the migration rehearsal reports schema 57.

## 15. Stop conditions

- ADR-0036 is superseded, or amended in a way that contradicts a work package
  here.
- The share resolver cannot be expressed inside the existing delegation
  transaction without a second write path.
- A live rehearsal on a database copy shows a stored budget above the parent
  allowance, or a row rewritten by the migration.
- Any change would let an agent raise its own budget.
- The portable export would have to break format 11 to carry the new fields.

## 16. Closure evidence and handoff

The closure record states the implementation commits, a requirements-to-evidence
matrix for the eight acceptance items, the exact commands and their results, the
migration impact on a database copy, and the live observation window with real
spend numbers. It reports plainly any acceptance item that only ran against a
fixture. Handoff: [A010](010-tool-access-and-capability-escalation.md) follows this
plan and documents the inherited tool set in the same context section;
[Bots M022](../bots/022-orchestrator-steering.md) prints the budget state to the
bot and may start in parallel once ADR-0036 is accepted.