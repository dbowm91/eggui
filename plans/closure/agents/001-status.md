# Agents 001 — Un-retire a retired bot or agent, and scrollable tab pages: closure record

Status: **implemented; the Rust, web and browser gates pass** (2026-11-20).
Architecture: [Agents](../../../architecture/agents.md), [Agent console](../../../architecture/agents-console.md).
Roadmap: [Autonomy](../../subsystems/autonomy-roadmap.md).

The work is uncommitted in the repository root on `main`. No commit or push was made.

## What the owner asked for

1. **A retired bot or agent has to be bringable back from the agents tab.** Before
   this change the only way back was the bots settings screen (re-enlist), and an
   agent archived from the console had no way back at all: `update_agent` refuses
   a retired, archived or deleted agent, and `activate_agent` accepts only a
   paused one. Archiving was a one-way door.
2. **The tab pages could not be scrolled.** `.app-content` is a flex column with
   `overflow: hidden`, and only the settings and connections pages took the
   remaining height and scrolled inside it. Every other page was an unsized
   block, so its content ran past the bottom of the window and the owner could
   not reach it. The owner also asked for the stray `Agents` link at the top of
   the owner queue to go.

## Delivered scope

- **Store (`crates/eggui-store/src/agents.rs`).** `Store::restore_agent` brings
  an archived or retired agent back. The agent and the agents that were archived
  with it return active; their work items stay cancelled and their task groups
  stay archived, because restoring an agent brings the agent back and does not
  invent the work that was archived with it. A retired root is restored through
  the bot re-enlist path, so the bot cap and the name and folder uniqueness
  rules stay the ones the bots settings screen enforces. Every ancestor has to
  be live again; the refusal is `AGENT_RESTORE_REFUSED` ("A restored agent
  needs an active parent. Restore the parent agent first."), not the generic
  state error.
- **Server (`crates/eggui-server/src/agents.rs`).** The owner lifecycle route
  accepts `restore`. The bot errors it can now hit (`bot_limit_reached`,
  `bot_not_retired`) are mapped instead of falling through to a storage error.
- **Schema 45 (`crates/eggui-store/migrations/0045_agent_restore_event.sql`).**
  The audit trail has to say `restored`, and SQLite cannot widen a CHECK
  constraint in place: the `agent_lifecycle_events` table is rebuilt the same
  way migration 0044 rebuilt `memories`. The A008 decision that no schema 45
  was created was scoped to A008's descoped acceptance items; this is a
  different feature with its own audit action.
- **Web.** The agents tab has a **Retired agents** section that lists the top of
  every retired subtree with a Restore action, and the agent page offers
  `Restore agent` for a retired agent and hides the actions the server refuses
  for one (archive, repurpose, supersede, delete). `OwnerQueue.svelte` lost its
  stray `Agents` link.
- **Scrolling.** `.app-content` is already a flex column, so the page roots
  (agents, owner queue, library, scheduled, group board) now take the remaining
  height and scroll inside it, the same contract `.page-scroll` already had.

## Acceptance matrix

| # | Criterion | Proof | Not proven |
|---|---|---|---|
| 1 | A retired bot comes back from the agents tab. | `e2e/agents-restore.spec.ts`: the bot is retired through the bot route, the agents tab lists it under Retired agents, Restore is clicked, and the bot state is polled to `active`; the bot row returns to the sidebar. | The bot name was not reused while it was retired, so the re-enlist rename path is not exercised in a browser (the store test covers the rule). |
| 2 | An archived agent comes back from the agents tab. | The same spec archives a lead, restores it from the list, and polls the agent to `active`. The detail page shows `Restore agent` and no longer offers the actions the server refuses. | An archived subtree is restored through its top only; restoring a child under an archived parent is refused with `agent_restore_refused`, which is proven by the server test and not by a browser scenario. |
| 3 | A restore is honest about what it does not bring back. | Store test: the restored agents are active, their work items stay cancelled, and the `restored` lifecycle event records the state the owner acted on. | The archive-time cancellation of work items is not re-read through the API in a browser. |
| 4 | The tab pages scroll. | `e2e/tab-scroll.spec.ts`: for the agents, owner queue, library and scheduled tabs the page box is `overflow-y: auto`, holds more content than the box, scrolls, and the window itself does not scroll. | The group board tab scrolls by the same shared rule but is not seeded with content in the browser spec. |
| 5 | The owner queue has no stray link. | `OwnerQueue.test.ts` asserts there is no `Agents` link on the queue page. | — |
| 6 | The web gates stay green. | The full Node 22 unit suite, `svelte-check` and the production build pass. | — |

## Verification

| Gate / command | Result |
|---|---|
| `cargo test -p eggui-store` | **Pass:** 250 passed, 0 failed. |
| `cargo test -p eggui-server` | **Pass:** 881 passed, 0 failed, 4 ignored. |
| `cargo fmt --all -- --check` | **Pass** for every file this line owns; the only remaining drift is the pre-existing `crates/eggui-integrations/src/openai.rs`. |
| `cd web && PATH=/opt/homebrew/bin:$PATH npm exec --yes --package=node@22 -- node node_modules/vitest/vitest.mjs run src --pool=forks --maxWorkers=2` | **Pass:** 100 files, 1,025 tests. |
| `cd web && PATH=/opt/homebrew/bin:$PATH npm run check` | **Pass:** svelte-check, 0 errors and 0 warnings. |
| `cd web && PATH=/opt/homebrew/bin:$PATH npm run build` | **Pass** (the existing main-bundle size warning is unchanged). |
| `cd web && PATH=/opt/homebrew/bin:$PATH EGGUI_E2E_CONFIG_DIR=target/x-e2e-config EGGUI_E2E_DATA_DIR=target/x-e2e-data npx playwright test e2e/agents-restore.spec.ts e2e/tab-scroll.spec.ts --reporter=line --workers=1` | **Pass:** 2/2. |
| Browser captures | [Retired agents](001/screenshots/01-retired-agents.png), [restored agent](001/screenshots/02-restored-agent.png), [agents tab scroll](001/screenshots/03-agents-tab-scroll.png), [owner queue scroll](001/screenshots/04-owner-queue-scroll.png), [library scroll](001/screenshots/05-library-scroll.png), [scheduled scroll](001/screenshots/06-scheduled-scroll.png). |

## Known gaps / exact decisions

1. **The console is optimistic and the server is the authority.** The Restore
   button disappears before the server answers, because the console updates its
   own tree first. A refused restore puts the tree back and shows the server's
   message. The browser spec polls the server state for exactly this reason: an
   earlier version of the spec read the bots list straight after the click and
   raced the request.
2. **A restored bot keeps its agents paused.** Re-enlisting a bot is the bots
   path, and that path has always left the descendants paused. An agent that was
   archived with the root comes back active; an agent that was merely paused
   stays paused and the owner resumes it.
3. **Restoring never resurrects work.** The work items that were cancelled with
   the archive stay cancelled and the groups stay archived.
4. **The live instance was not restarted.** It still runs the build from before
   this change, and its database is still at schema 44. The next start
   migrates it to 45.
