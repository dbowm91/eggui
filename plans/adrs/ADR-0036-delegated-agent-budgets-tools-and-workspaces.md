# ADR-0036 — Delegated-agent budgets, tool access and workspaces

Status: **accepted**, 2026-11-30. Accepted by owner direction on 2026-11-30. Drafted from the [2026-11-30 delegation path review](../research/2026-11-30-delegation-path-and-delegation-defaults.md) with plans [A009](../implementation/autonomy/009-delegation-budgets.md), [A010](../implementation/autonomy/010-tool-access-and-capability-escalation.md), [A011](../implementation/autonomy/011-agent-workspaces.md), [Bots M022](../implementation/bots/022-orchestrator-steering.md) and [Bots M023](../implementation/bots/023-wake-supervision-and-failure-legibility.md). It authorizes those five and nothing else: it does not authorize host filesystem access beyond an agent workspace, a new agent kind, a change to the VM sandbox or the network mode, a widening of MCP beyond owner-approved metadata, or any widening of what a non-root agent may say to the owner. The decision is durable and touches canonical agent storage, tool dispatch and workspace allocation.

## Context

The autonomy line (A001–A008) built an agent tree with slot budgets, token budgets, delegated work items, capability grants and a shared coding workspace. The 2026-11-30 live review of the `twentyracoons` bot found that the tree is structurally present and practically unused: 84% of the run token spend (684,702 of 817,675) happened in the root agent, six of eight delegated children died on their token budget, and the bot went dormant after one failed wake.

The defects that matter to this decision are all in the delegation contract, not in the tree:

- **Budget is an absolute guess typed by the model.** `delegate_agent` requires `budget_tokens`, and the model guessed 5,000 / 10,000 / 15,000 / 20,000. `remaining_agent_allowance` (`crates/eggui-store/src/agents.rs:3459-3497`) already computes what a parent can commit, but the caller has no way to express "a share of what is left", and no floor stops an absurdly small value.
- **A child cannot get more.** `request_budget` only stores a message and wakes the parent (`crates/eggui-server/src/agents.rs:3135-3239`); nothing in the request path raises a budget. The only write is `raise_agent_budget` (`crates/eggui-store/src/agents.rs:3591`), reached from the owner action path (`crates/eggui-server/src/agents.rs:4012`); `ManageSubagentInput` has no budget field at all (`agents.rs:2551-2561`). So a lead cannot answer its own child, and exhaustion is a dead end: the run is failed with `budget_exhausted`, one report message goes to the parent (`agents.rs:4139-4152`), and the line stops there.
- **Tool access is an opt-in list that the model has to remember to fill.** Dispatch enforces `agents.tools_json` through `ToolSet::restrict_to` (`crates/eggui-server/src/main.rs:15284-15306`), forcing only `web_search`, `web_fetch` and `research` back in. A child delegated with `tools: []` therefore loses `build_software`, every `workspace_*` tool and the document tools, and `build_agent_context` prints that same list back to it as "Allowed tools" (`agents.rs:2336-2346`), so the child is told it cannot work.
- **Capability grants cannot widen tools.** `tool:<id>` is a valid grant capability (`crates/eggui-store/src/agent_grants.rs:344`) but nothing consults it at dispatch; the only grants that change behaviour are MCP and memory.
- **Work surfaces are closed to agents.** Attachments are chat-only (`catalog.rs`, `list_attachments`/`search_attachments`/`read_attachment` carry `SurfaceMask::CHAT`), and all nine browser tools are chat-only and default-off. A subagent researching on the web cannot open a page or read a supplied document.
- **Workspaces are keyed to the conversation, not the agent.** `workspace_present` is the run conversation live workspace (`main.rs:15139-15153`); `agents.workspace_id` and the `agents_inherit_root_workspace` trigger are not read by dispatch. A child starts with no workspace, and a child that does create one gets it only by calling `build_software`.

A second class of defect is in the bot layer and is covered by Bots M022/M023: the bot has no delegation instruction, its Team section renders only in the wake profile, an owner message cancels the pending wake that carries the work, and a failed wake never reschedules.

## Decision

**D1 — A delegated budget is a share of the parent remaining allowance.** `delegate_agent` and the management tools accept `budget_percent` (1–100) and an optional absolute `budget_tokens`. When neither is supplied the store resolves an equal share of the parent remaining allowance across the parent free slots plus one share reserved for the parent. The resolved absolute is stored on `agents.daily_token_budget` and on the work item `budget_tokens`, together with the percent that produced it. A floor (default 250,000 tokens) applies; when the parent cannot fund the floor the delegation is refused with a message that names the shortfall, instead of creating a child that will die.

**D2 — Every agent knows its own budget and can ask upward.** The agent context states the daily budget, the amount spent and the remaining amount, and names `request_budget`. A request wakes the immediate parent. Any parent, root or lead, may raise a descendant budget up to its own remaining allowance; a lead that cannot fund the request escalates it with its own `request_budget` call. This is the existing chain-of-ownership rule applied to tokens.

**D3 — Exhaustion blocks work instead of failing it.** When a child run would cross its budget, the item moves to `blocked` with `blocked_reason = budget_exhausted`, a `request` message carrying the spent and requested amounts is sent to the parent, and the parent is woken. The parent may top up (which resumes the item), reassign the item, or report the partial result. A budget stop is not a task failure.

**D4 — Tool access inherits by default and attenuates only on request.** The `tools` argument becomes optional. Omitted means inherit: the child receives its parent effective set, filtered only by the child own surface and hard requirements. An explicit list means restrict to that list. The harness never adds a tool the parent lacks. Ambient internet tools stay force-included. `agents.tools_mode` records `inherit` or `restricted`, and the context line reports the effective set rather than the requested one. A root agent has no parent and already runs the full resolved catalog, because dispatch applies the stored list only when `parent_agent_id` is set (`crates/eggui-server/src/main.rs:15283-15306`); this decision preserves that and only makes the reported set truthful. Unrestricted here means the full catalog on the existing surfaces, never host filesystem access beyond the workspace the agent already has.

**D5 — Capability grants are the escalation channel for tools.** `tool:<id>` grants become effective at dispatch for the agent that holds them. A child effective set is already the intersection of its ancestors, so restoring one tool needs the grant on the requesting agent and on its immediate parent, written together in one transaction when the parent approves. The existing every-level rule in `has_effective_capability` stays as it is for MCP and memory, where it is already the contract; applying it literally to tools would require a grant row on every ancestor for a tool they already hold by inheritance, which would make escalation unimplementable. A parent may grant only a tool it holds itself; otherwise it escalates. The owner withdrawal list still wins over every grant.

**D6 — Work surfaces widen; owner-facing surfaces do not.** The attachment read tools and the browser tools join the bot and agent surfaces. The browser keeps its existing readiness gate and URL policy, and its catalog default flips from off to on for that reason: the owner master switch and an installed browser, not a per-tool default, are what keep it away from an owner who never opted in. Leaving the default off would make the surface widening decorative, because an inherited set could never contain a browser tool. `ask_question`, `notify_owner`, `memory_manage` and every `set_bot_*` tool stay owner-facing: a child speaks through `ask_parent` and `report_parent`, never to the owner. This preserves the invariant that the root is the only agent that talks to the owner.

**D7 — Workspaces are per-agent by default.** A delegated agent gets its own conversation-bound `coding_workspaces` row, allocated by the harness at delegation when the parent holds the workspace capability. A parent may override: `own` (default), `share` (bind the child conversation to the parent workspace) or `none`. Dispatch resolves the agent declared workspace first, then the conversation workspace, so an override is a rebinding rather than a copied identifier. This changes which tree an agent works in; it does not change the VM sandbox, the network mode or the runtime version, and it grants no path outside a workspace.

**D8 — Nothing here widens what the owner has not approved.** MCP stays behind owner-approved metadata hashes and the kill switch. A child never gains a capability the root lacks. Budget shares never exceed the parent remaining allowance, and the existing token and slot tree validators remain the final authority.

## Alternatives considered

- **Keep absolute model-chosen budgets and only raise the prompt guidance.** Cheapest, but it leaves the failure mode: the model has no visibility into the parent remaining allowance and will keep guessing, and a rejected guess produces no useful signal.
- **Give every child the full catalog with no attenuation.** Simple, but it removes the only mechanism that lets a parent contain a misbehaving branch and it makes `request_capability` meaningless. Inheritance plus explicit restriction keeps both.
- **Keep workspaces root-only and hand the root workspace to every child.** Matches today, but concurrent children would write into one tree with no isolation, which is exactly the failure the review saw when two harness runners raced on the same build.
- **Capability-class ceilings (network / write / egress) instead of per-tool access.** Coarser and harder to explain to the model; the catalog already carries classes for the settings page, so a class ceiling can be added later without changing this decision.

## Consequences

- Delegation becomes affordable to use: the default share is large enough for a real task and scales down as slots fill.
- A lead becomes a real manager: it can fund, defund and reassign the work it owns.
- The root is still the only owner-facing agent, so the owner experience does not change.
- The tool contract becomes predictable: inherit unless asked otherwise, and the context states what is actually in force.
- More agents can do more, so the supervision work in Bots M022/M023 is a prerequisite for shipping this as a default: unattended agents with real budgets need stall detection and failure notices.

## Compatibility

- Existing `agents` rows keep `tools_mode = restricted` through the migration default, so no live child silently gains tools. New delegations write `inherit`.
- Existing absolute budgets are preserved; `budget_percent` stays null for them.
- No message, run or evidence storage changes. No deletion path is added.
- The portable export gains the new agent fields; an older export imports with the historical defaults.

## Affected subsystems

Autonomy (A003 delegation, A004 lead autonomy, A006 grants), Bots (budgets, wakes, context), Coding (workspaces), Tools (catalog surfaces, dispatch), Memory (grant checks).

## Revisit conditions

Revisit if an inherited tool set causes an unrecoverable or unsafe action in a live run; if budget shares cannot keep a long task alive across many runs; if per-agent workspaces exhaust host memory or disk; or if the owner-facing invariant has to change for a child to report directly.