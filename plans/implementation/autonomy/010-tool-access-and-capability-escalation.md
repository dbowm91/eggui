# A010 — Tool access: inheritance, attenuation and capability escalation

Status: **blocked on A009** (2026-11-30). SQL migration 58, additive.
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md) is
**accepted** on 2026-11-30 by owner direction; [A009](009-delegation-budgets.md)
precedes this plan and is not yet implemented, because the context line and the
delegation input are edited once, not twice.
Primary class: autonomy, tools.
Owner surface: Autonomy (agent tool access), Tools (catalog and settings), Bots
(what an autonomous bot may do unattended).
Refs: [autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[A003](003-delegation-and-subagents.md),
[A006](006-autonomous-writes-and-mcp-trust.md),
[Tools M001](../tools/001-tool-catalog-and-settings.md),
[Integration M014](../integration/014-accessibility-first-browser-tool.md),
[Integration M015](../integration/015-general-mcp-client.md),
[ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md),
[ADR-0022](../../adrs/ADR-0022-browser-automation-boundary.md),
[ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md),
[ADR-0026](../../adrs/ADR-0026-permissive-access-and-mcp-trust.md),
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md).

## 1. Repository baseline

- HEAD 84c945d, schema 56, clean tree.
- One code-defined catalog governs every provider-facing tool:
  `ToolAvailability` with `surfaces`, `default_enabled`, `requirements` and
  `hard_refusal` (`crates/eggui-server/src/tools/catalog.rs:217-361`).
- `CHAT_OR_LATER` is `CHAT | SCHEDULED | BOT | AGENT`
  (`crates/eggui-server/src/tools/catalog.rs:358-361`). The work tools are in it:
  `research`, `memory_search`, the document tools, `build_software` and every
  `workspace_*` tool.
- Attachments are `SurfaceMask::CHAT` only. All nine `browser_*` tools are
  `CHAT` only **and** `default_enabled: false`
  (`crates/eggui-server/src/tools/catalog.rs:859-967`).
- `ask_question` is `CHAT | BOT`;
  `notify_owner` is `SCHEDULED | BOT`; `memory_manage` and `schedule_task` are `CHAT`
  only, and a bot schedules through its own `bot_schedule_wake`.
- Dispatch resolves the surface set with `ToolSet::resolve`
  (`crates/eggui-server/src/tools/mod.rs:124-153`), then enforces the stored agent
  list with `ToolSet::restrict_to` (`:192-205`) at
  `crates/eggui-server/src/main.rs:15284-15306`, and force-adds `web_search`,
  `web_fetch` and `research` back in (plus `mcp` when a server is active). An
  ephemeral child loses `memory_search` at admission.
- That enforcement is scoped to an agent **with a parent**: the `restrict_to` call
  sits inside `filter(|agent| agent.parent_agent_id.is_some())`
  (`crates/eggui-server/src/main.rs:15283-15306`). A root agent therefore already
  runs the full resolved catalog, which is what the owner wants for the main bot.
- The context does not reflect that. `build_agent_context` prints `Allowed tools:`
  from `agent_tools` for every agent including a root, and the only live root has
  `tools_json = '[]'`, so the bot was shown an empty allowed-tools list while
  dispatch was giving it the full catalog. The misleading line is a steering defect
  as much as a reporting one, and it is why A010 must print the effective set.
- `delegate_agent` validates that every requested tool is already in the parent
  set (`crates/eggui-store/src/agents.rs:727`), so attenuation is enforced at
  write time and inheritance has never been expressible.
- The `delegate_agent` tool definition is at
  `crates/eggui-server/src/agents.rs:2379-2384` and its handler at `:2770-2847`;
  the catalog entry is `crates/eggui-server/src/tools/catalog.rs:680`.
- `build_agent_context` prints `Allowed tools:` from `agent_tools`
  (`crates/eggui-server/src/agents.rs:2336-2346`), i.e. the requested list, not
  the effective set.
- Capability vocabulary includes `tool:<id>`, `workspace`, `memory:*`,
  `network:*`, `mcp_server:` and `mcp_tool:`
  (`crates/eggui-store/src/agent_grants.rs:332-348`), and
  `has_effective_capability` requires the grant at every chain level
  (`:302-326`). A `tool:` grant is accepted and stored, and nothing consults it at
  dispatch.
- Live consequence from the 2026-11-30 review: children delegated with
  `tools: []` reached dispatch with only the three forced internet tools, so they
  could search but not read a page, open an attachment or build anything, and the
  context told them so.

## 2. Objective

Make a delegated agent as capable as its parent by default, and make a
restriction a deliberate parent act rather than an omission. The effective set is
computed once, stated truthfully to the agent, enforced at dispatch, and
escalatable: a `tool:` grant from every level of the chain restores one tool that
a parent withheld.

## 3. Readiness and dependencies

- **Hard:** ADR-0036 acceptance, met on 2026-11-30.
- **Hard:** A009 closed, because both plans edit the delegation input and the
  agent context line. This is the remaining blocker.
- **Interface:** `ToolSet`, `ToolAvailability`, the catalog surfaces, the
  `agents.tools_json` column and accessor, the dispatch resolution block, the
  grant vocabulary and `has_effective_capability`.
- **Soft:** [A011](011-agent-workspaces.md) depends on this plan because the
  workspace tools are part of the set it inherits.
- **Operational:** a browser readiness check for the widened browser surface, and
  one live bot run that delegates a task needing a workspace tool.

## 4. Inspected current-state evidence

- `restrict_to` is a pure intersection applied after surface resolution, so a
  mode-aware resolver can replace it without touching any tool implementation.
- Surface filtering and default-enabled filtering already happen in
  `ToolSet::resolve`, so widening a surface is a catalog edit plus a settings
  default, not a dispatch edit.
- The parent tool list is already passed into the store write
  (`crates/eggui-store/src/agents.rs:706`, `parent_tools`), so an inherit mode has
  the parent set available at the exact place the subset check runs today.
- `agent_tools` is the only accessor; the column itself is `tools_json`.
- Grants are checked per chain level by walking parents, which is exactly the
  shape a per-tool restore needs.
- The browser readiness gate and URL policy are independent of the surface mask,
  so widening the surface does not widen the network policy.

## 5. Invariants

- A child never receives a tool its parent does not hold. Inheritance is bounded
  by the parent effective set, not by the catalog. A root has no parent, so its
  effective set is the full resolved catalog, and that does not change here.
- The harness never silently adds a tool to a child. The only additions are the
  ambient internet tools that dispatch already force-includes.
- Owner-facing tools stay root-only regardless of mode: `ask_question`,
  `notify_owner`, `memory_manage` and `set_bot_*` are never inherited by a lead or
  a subagent.
- An explicit `tools` list always means restrict, in every mode.
- A `tool:` grant restores a tool only when the grant exists at every level from
  the child to the root, and never restores an owner-facing tool or a surface the
  agent does not otherwise have.
- The owner withdrawal list and the per-tool setting still win over inheritance
  and over a grant.
- MCP remains behind owner-approved metadata, the per-server allowlist and the
  kill switch; inheritance never widens it.

## 6. Non-goals

- No new tool implementations.
- No change to the browser URL policy, the action budget or the screenshot
  budget.
- No capability classes or coarse ceilings; per-tool access stays the unit.
- No bypass of the MCP consent or metadata pin.
- No inheritance for a conversation-only surface beyond the two widened groups
  named in ADR-0036 (attachment reads and the browser tools).

## 7. Expected changes

**Storage.** Migration 58 adds `agents.tools_mode TEXT NOT NULL DEFAULT
'restricted' CHECK(tools_mode IN ('inherit','restricted'))`, so every historical
row keeps its current meaning and no live child gains a tool by migrating.

**Store.** `DelegateAgent.tools` becomes optional; an omitted list with mode
`inherit` stores the parent set resolved against the child surface. A new
`effective_agent_tools` read returns the set in force with the reason for each
removal. The management inputs gain `tools_mode` and `tools`.

**Server dispatch.** Replace the unconditional `restrict_to` with a mode-aware
resolution: inherit means the parent set intersected with the child surface and
requirements; restricted means today's behaviour. Apply `tool:` grants after
attenuation and before the forced internet additions.

**Catalog.** Move the three attachment read tools and the nine `browser_*` tools
to `CHAT | BOT | AGENT`, keeping browser `default_enabled: false` and its
readiness requirement. `set_bot_*` and the owner-facing group are untouched.

**Context.** Report the effective set and, when it differs from the parent, the
fact that a grant can be requested and which ancestor can give it. Never report the
requested list as if it were in force, and never report an empty list for a root
that is running the full catalog.

**Protocol.** `delegate_agent`, `manage_agent` and `manage_subagent` accept
`tools_mode`; their results report the effective count and the removed ids.

## 8. Work packages

**WP1 — Schema 58 and the mode accessor.** Add the column with the restricted
default, extend the row mapper and add the accessor. *Verifiable when:* a
migration test shows every pre-existing row at `restricted` and a new delegation
at `inherit`.

**WP2 — Optional tools and inherit resolution at delegation.** Make the input
optional, resolve the inherited set against the child surface and requirements at
write time, and keep the subset check for the explicit case. *Verifiable when:* a
test delegates with no `tools` and receives exactly the parent set minus surface
and owner-facing removals.

**WP3 — Dispatch resolution.** Implement the mode-aware resolver and the grant
application in `crates/eggui-server/src/main.rs` where `restrict_to` runs today.
*Verifiable when:* a dispatch test shows an inherited child holding a workspace
tool and a restricted child not holding it.

**WP4 — Catalog surface widening.** Move the attachment reads and the browser
tools to the bot and agent surfaces, and change the nine browser entries from
`default_enabled: false` to `true`. This does not put a browser in front of an
unwilling owner: the `BrowserReady` requirement already needs both the owner master
switch (`browser_enabled`) and an installed browser (`crates/eggui-server/src/main.rs:15247-15250`),
so the tools stay absent until the owner opts in globally. Without that flip an
inherited set could never contain a browser tool, and a research child still could
not open a page. *Verifiable when:* a catalog test asserts the new surfaces and the
true default, a bot surface resolution test excludes browser with the master switch
off, and includes it with the switch on and a browser installed.

**WP5 — Owner-facing exclusion.** Encode the root-only group once, in the
resolver, with a named predicate rather than a scattered list. *Verifiable when:* a
test asserts a lead and a subagent never receive `ask_question`, `notify_owner`,
`memory_manage` or any `set_bot_` tool, under inheritance and under an explicit
list.

**WP6 — Grant-driven escalation, upward.** Make `tool:<id>` effective at dispatch
and write the grant on the requesting agent and its immediate parent in one
transaction, per ADR-0036 D5. Extend the request handler so a request for a tool the
immediate parent holds is granted by that parent, and a request for a tool it does
not hold is escalated upward as the parent own `request_capability`, exactly as A009
WP5 does for budget. The root answers through `grant_autonomous_capability`
(`crates/eggui-store/src/agent_grants.rs:713-780`), which accepts any capability
string but grants to the root alone, so the handler must also write the granted
tool for the requesting chain rather than assume the root grant unblocks the child.
*Verifiable when:* a test shows a withheld tool restored after the grant on the child
and its parent, a lead grants one it holds, a lead escalates one it does not, and the
root answer materially changes the child effective set.

**WP7 — Truthful context.** Report the effective set, its count and the removable
reason. *Verifiable when:* a context snapshot test diffs requested against
effective and asserts the effective text.

**WP8 — Web and export.** Add a tools block to the agent detail, which has none
  today (`AgentDetail.svelte` composes slots, budget, grants, lifecycle, messages and
  notes only), showing the mode, the effective set and the removals; carry
  `tools_mode` in the portable export agent section. *Verifiable when:* a web test
  renders the block and an export round trip preserves the mode.

## 9. Crash, cancel, error and concurrency semantics

- Inherited resolution happens inside the delegation transaction, so a crash
  leaves no child and a retry returns the original assignment.
- A parent restriction applied after a child was created does not retroactively
  change the child stored set; the child keeps what it was granted until the
  parent calls the management tool. This is deliberate: a long task must not lose
  its tools mid-run.
- A grant written while a run is in flight takes effect at the next tool call of
  that run, because dispatch resolves per call.
- A revoked grant takes effect at the next tool call, and an in-flight tool call
  finishes rather than being aborted.
- A catalog edit that removes a surface from a tool makes an inherited set lose
  the tool at the next resolution; the removal is reported in the effective set
  reason rather than as an error.

## 10. Migration and compatibility

- Migration 58 is additive with a non-null default, so it rewrites no row and an
  older binary reading the table is unaffected.
- Historical children stay `restricted` with their stored list; nothing widens on
  upgrade.
- An older export imports as `restricted`; a newer export carries the mode and an
  older importer ignores the extra field.
- A client that omits `tools_mode` gets `restrict` behaviour for compatibility on
  the management route and `inherit` only for a new delegation, which is stated in
  the tool description.

## 11. Tests

*Focused.* Inheritance with and without a surface-removed tool; explicit
restriction; owner-facing exclusion at both depths; grant escalation at three
levels and its refusal; dispatch resolution per mode; catalog surfaces for the
widened groups; the migration default; the context snapshot.

*Broad.* The whole `eggui-server` tool suite, the catalog and settings tests, the
browser readiness tests, the MCP consent tests (unchanged behaviour is the point),
and the web agent-detail suite.

## 12. Verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
cargo test -p eggui-server tools:: -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
```

Plus one live bot run that delegates a task needing a workspace tool and reaches
it without an escalation, recorded in the closure evidence.

## 13. Docs

The tools architecture page gains the inheritance rule and the root-only group;
the autonomy roadmap gains the milestone row; the registry row is updated; the
agent context documentation states that the reported set is the effective set.

## 14. Acceptance

1. A delegation that omits `tools` gives the child the parent effective set minus
   surface and owner-facing removals.
2. A delegation with an explicit list still restricts, in both modes.
3. No lead or subagent ever receives `ask_question`, `notify_owner`,
   `memory_manage` or a `set_bot_` tool.
4. A `tool:` grant restores a withheld tool only with the grant at every level.
5. A request for a tool the parent does not hold is refused with a reason that
   names the level that can grant it.
6. The context states the effective set, not the requested one, for a root as well
   as for a child; no agent is shown an empty list while it holds tools.
7. The browser and attachment tools are reachable from the bot and agent surfaces;
   browser availability follows the owner master switch and an installed browser,
   and both are absent while the switch is off.
8. The full gate set is green and migration 58 leaves every historical row at
   `restricted`.

## 15. Stop conditions

- A009 is not closed, or ADR-0036 is amended in a way that contradicts a work
  package here.
- Inheritance cannot be expressed without a second write path beside the existing
  subset check.
- Any work package would give a child a tool its parent lacks, or would let a
  grant bypass the owner withdrawal list.
- Widening the browser surface would change the URL policy or the action budget.
- A live run shows an inherited tool causing an unrecoverable action, which is the
  ADR revisit condition.

## 16. Closure evidence and handoff

The closure record gives the implementation commits, a requirements-to-evidence
matrix for the eight items, the effective-set diffs for a real parent and child, a
grant escalation transcript, the catalog surface assertions, the migration result
on a database copy, and the live delegated run. Handoff:
[A011](011-agent-workspaces.md) follows and relies on the workspace tools being
present in the inherited set.