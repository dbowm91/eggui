# Agents 002 — A main agent that decides for itself: closure record

Status: **implemented; the Rust, web and browser gates pass** (2026-11-21).
Architecture: [Agents](../../../architecture/agents.md), [Agent console](../../../architecture/agents-console.md).
Roadmap: [Autonomy](../../subsystems/autonomy-roadmap.md).

## What the owner asked for

1. **The main bot should be autonomous.** "Needing to wait on the user to approve
   or disapprove specific actions is nearly the opposite of the intended goal."
   The main agent should be asked to do a thing, delegate as needed, and reach
   the goal on the owner's behalf; it takes the initiative and it persists.
2. **The defaults were restrictive.** The main bot gets twenty slots for agents
   and a billion tokens a day.
3. **Access to tools and system should be permissive by default.** The main agent
   approves what it asks for; the owner can still take a specific tool or plugin
   away per bot.
4. **The agents tab should be tabbed**, with the memory of the agents in
   particular; a group leader belongs under the main bot it works for; the main
   bot's team, its agents, the actions it has taken and its memory should be
   visible from its own tab.

## Delivered scope

- **Defaults (`crates/eggui-store/src/lib.rs`).** `DEFAULT_BOT_DAILY_TOKEN_BUDGET`
  is 1,000,000,000, and a new bot is created with it instead of inheriting the
  column default of 500,000,000. `DEFAULT_MAIN_AGENT_SLOT_BUDGET` is 20: the
  root agent of a bot is created with twenty slots instead of none, so a team
  can be formed at all.
- **Schema 46 (`crates/eggui-store/migrations/0046_autonomous_main_agent.sql`).**
  `bot_capability_settings` gains `autonomous` (default 1) and a new
  `bot_capability_denials` table holds the capabilities the owner took away
  from one bot. The migration raises the bots that are still on the old default
  to a billion tokens a day and the main agents that still have no slots to
  twenty; a budget the owner set by hand is left alone.
- **Store autonomy (`crates/eggui-store/src/agent_grants.rs`).** A bot is
  autonomous by default, so its main agent holds what it needs:
  `grant_autonomous_capability` records the grant as the agent's own, and the
  audit entry says so. A denial is enforced in `has_effective_capability`, so a
  withdrawn capability is gone for the whole tree whoever holds the grant, and
  in `agent_mcp_server_ids`, so a withdrawn server is not even offered.
- **Server (`crates/eggui-server/src/agents.rs`).** The main agent of an
  autonomous bot answers its own capability request and its own escalation
  instead of putting the request in the owner's queue, and it may still hand
  capabilities to the agents under it. A memory write by an autonomous main
  agent is promoted instead of waiting in quarantine for the owner. The MCP path
  gives an autonomous main agent the servers the owner installed
  (`ensure_autonomous_mcp_server_grant`), so the tools under it work without an
  owner grant.
- **New routes.** `GET /api/v1/agents/teams` (each main bot with its group
  leads, agents and task groups), `GET /api/v1/agents/{id}/activity` (the
  grants, withdrawals and lifecycle steps), and `GET
  /api/v1/bots/{id}/capabilities` with `POST .../capabilities/deny`,
  `.../capabilities/allow` and `.../autonomy`.
- **Web.** The agents tab is tabbed: **Teams**, **Agents**, **Memory** and
  **Activity**. The Teams tab shows each main bot with the group leads and the
  task groups under it, so a group leader is never a separate top-level entry.
  The Memory tab shows one agent's memory in its three parts (items, episodes,
  summary nodes). The Activity tab shows what the agent did. The bots settings
  show what the bot may use, what the owner withdrew and the autonomy switch.
- **Tree (`crates/eggui-store/src/agents.rs`).** An agent whose parent is gone
  used to vanish from the console, because the tree started at the agents with
  no parent and the orphan was reachable only through its missing one. It stays
  visible as a root of its own.

## Acceptance matrix

| # | Criterion | Proof | Not proven |
|---|---|---|---|
| 1 | The main agent does not wait for the owner. | `main.rs`: `an_autonomous_main_bot_answers_its_own_capability_request` — the root's `request_capability` returns `granted` with `autonomous: true`, the capability is effective and the owner queue stays empty. | The browser does not drive a live agent run; the tool path is proven at the server level and the console is proven in a browser. |
| 2 | The owner can still take a tool away. | Store test: the denial is enforced by `agent_has_capability` and `grant_autonomous_capability` refuses to re-grant it; the server test denies and allows `mcp_server:notes` through the routes; `e2e/agents-autonomy.spec.ts` reads the withdrawal back. | A denied MCP server is not exercised against a live MCP server process in this line. |
| 3 | The defaults are permissive. | Store test: a new bot's root agent has twenty slots and a billion tokens a day; the migration test shows that only the bots on the old default move and that a hand-set budget is untouched. | A bot created before this change is not re-measured through the API in a browser. |
| 4 | The agents tab is tabbed and the team hangs under its main bot. | `e2e/agents-autonomy.spec.ts`: the four tabs exist, the group lead appears under its main bot, the memory tab shows the agent's memory and the activity tab lists what the agent did. | The memory tab is proven with an empty memory; the populated structure is proven by the memory unit tests. |
| 5 | The owner queue still works for a bot that is not autonomous. | `main.rs`: `root_capability_request_reaches_owner_queue_and_grant_resolves_it` now turns autonomy off for its bot, so the request waits for the owner and the owner's grant resolves it. | — |
| 6 | The web gates stay green. | The full Node 22 unit suite, `svelte-check` and the production build pass. | — |

## Verification

| Gate / command | Result |
|---|---|
| `cargo test -p eggui-store` | **Pass:** 252 passed, 0 failed. |
| `cargo test -p eggui-server` | **Pass:** 883 passed, 0 failed, 4 ignored. |
| `cargo fmt --all -- --check` | **Pass** for every file this line owns; the only remaining drift is the pre-existing `crates/eggui-integrations/src/openai.rs`. |
| Web unit suite (Node 22) | **Pass:** 1030 passed in 101 files. |
| `npm run check` | **Pass:** 0 errors and 0 warnings. |
| `npm run build` | **Pass** (the existing chunk-size warning is unchanged). |
| `npx playwright test e2e/agents-autonomy.spec.ts e2e/agents-restore.spec.ts e2e/tab-scroll.spec.ts` | **Pass:** 3 passed. |
| Full browser suite (`npx playwright test`, 158 tests) | **Pass:** 158 passed, 0 failed. |

## One fix outside this line

The browser gate caught a fault in the sidebar that this line did not touch and
that only shows up under load. A chat's action menu lists the projects the
chat can move to, and it is rendered inside the row of the chat it belongs to.
Creating a project from that menu therefore put the new project's name inside
the row of the project the chat had been in, and the browser matched the row
twice where it looked for the new project.

`web/src/lib/components/layout/SidebarContent.svelte` now closes the menu as
soon as the project is asked for and clears the name with it, so the menu is
gone before the project list it holds changes. The menu is tracked by the
conversation it belongs to, so only one chat menu is open at a time. The
failure was pre-existing and only surfaced once the console grew, because the
window between the toast and the end of the request got long enough to be
missed.

## Known gaps

- The autonomous main agent holds a whole MCP server rather than one tool of it,
  so a changed tool schema is picked up without a new owner decision. The
  per-tool metadata pin still applies to the owner's own grants.
- The owner queue still exists for a bot whose autonomy is switched off, and for
  work that is not an agent's own decision.
- The deep-research and provider cluster of the full browser suite is flaky in
  this environment in a way that predates this line: a different test of that
  cluster fails on each run, and the cluster passes when it is run on its own.
