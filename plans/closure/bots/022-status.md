# Bots M022 — closure record

Status: **closed**, with the scripted three-task live scenario not run. The agent-detail
half of WP6, originally deferred to integration, landed in `d2ee0a0` once A011 merged.
Both are stated below rather than waived.

Implementation commits `8fc13b5` (the plan), `67798f5` (the two integration
fixtures the parent owns) and `d2ee0a0` (the agent-detail refusal surface), merged
into `f111a77` on branch `feat/reconcile-agent-web-memory-20261122`. **No SQL schema
change** and no change to the schema version, which stays at 60. Local commits only,
nothing pushed.

Plan: [Bots M022](../../implementation/bots/022-orchestrator-steering.md). Decision:
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md),
accepted 2026-11-30 by owner direction. Follows [A009](../autonomy/009-status.md)
and [A010](../autonomy/010-status.md), whose contracts the steering text now states.

## Implementation scope

- The team block is no longer Wake-only. `build_team_section` takes the profile and
  always returns a summary, and the section is pushed for both profiles
  (`crates/eggui-server/src/bots/context.rs:398-470`).
- The block lists **live task items**, not agent rows: title, state, lead, budget
  remaining, whether a wake is pending for the assignee, and any owner need, sorted
  by deadline then creation and bounded by the root slot budget with a count of what
  was omitted (`:678-830`). With no live item it says so explicitly —
  "No live work items are stored. Do not infer running work from history."
  (`:810`) — which is what makes a running claim impossible to ground.
- `## How this bot works` carries `BOT_ORCHESTRATION_CONTRACT` for both profiles
  (`:841`). Its wording was checked line by line against what A009, A010 and M023
  actually implement: the 250,000-token floor and parent reserve, a budget stop that
  blocks the item and cancels the run rather than failing it, omission-of-tools
  inheriting and an explicit list restricting, and a `tool:` grant needing the agent
  and its immediate parent. It deliberately does **not** say "at every level", which
  is stale wording in the plan's own acceptance item 4 that ADR-0036 D5 contradicts.
- `## Due work` and `## Recent delegation refusals` stay Wake-only
  (`:843`, `:868`), so an owner turn is never told to consume a wake.
- `BASE_RULE` gains the delegation, owner-contact, supervision and escalation
  clauses while keeping "Do only what is due now." as its first sentence, so the
  continuation and due-work tests keep their meaning
  (`crates/eggui-server/src/bots/brief.rs:48`).
- A new bounded read, `recent_agent_delegation_refusals`
  (`crates/eggui-store/src/agent_delegation_events.rs:21`), walks the root's subtree,
  admits only `budget_floor` and `budget_over_allowance`, and returns the newest
  three. The brief strips the `request_key` tail of the detail and truncates title
  and detail, so an idempotency key cannot reach the model
  (`crates/eggui-server/src/bots/context.rs:874-891`).
- A newly created bot is seeded with `DEFAULT_BOT_INSTRUCTIONS`
  (`crates/eggui-store/src/lib.rs:4847`); an existing bot's stored instructions are
  never written by this change.
- Titles and queue notes are labelled as untrusted data inside the block, so a task
  title cannot arrive as an instruction.

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | An owner-turn bot context contains the team block and the delegation contract. | `owner_chat_context_has_team_contract_without_wake_only_sections` (`crates/eggui-server/src/bots/context.rs:1854`). |
| 2 | A wake context contains the team block, the due-work list and the contract. | `wake_context_includes_a_bounded_team_section` (`:1829`), which asserts both the team block and the wake-only section, and that the overall cap truncates explicitly (`the_overall_cap_truncates_explicitly`, `:1794`). |
| 3 | An ordinary chat contains none of them. | Structural rather than tested: `build_bot_context_with` is only entered for a bot conversation, so an ordinary chat never reaches this composer. `ContextProfile::Chat` is the bot's owner turn, not an ordinary chat. No dedicated ordinary-chat integration test was added, and that is stated rather than implied. |
| 4 | A bot with no live line cannot produce a context asserting work is running. | The empty-state line (`:810`) plus the contract clause "supervise from stored state"; asserted by `owner_chat_context_has_team_contract_without_wake_only_sections` (`:1869`). |
| 5 | A second task adds a second live item and pauses none. | `team_context_keeps_both_live_task_lines_visible` (`:1876`) builds two live items, asserts both render, that they are deadline-sorted, and that neither is paused. Fixture only — the live scripted scenario was not run. |
| 6 | A refused delegation is recoverable from `agent_delegation_events` and appears in the next brief. | `reads_the_three_newest_budget_refusals_for_the_bot_tree` (`crates/eggui-store/src/agent_delegation_events.rs:61`) covers ordering, the three-row bound and isolation from another bot's tree; `wake_brief_shows_recent_budget_refusal_and_shortfall` (`crates/eggui-server/src/bots/brief.rs:479`) renders the refusal with its reason and shortfall and asserts the request key is absent. The "and in the agent detail" half of WP6 landed after A011 merged — see deviations. |
| 7 | A newly created bot receives the delegation default and an existing instruction is preserved. | `new_bots_get_the_delegation_default_and_unpatched_instructions_survive` (`crates/eggui-store/src/agent_delegation_events.rs:122`); the seeding is `crates/eggui-store/src/lib.rs:4847`. |
| 8 | The full gate set is green and no schema changed. | Gates table below; no migration file and `SCHEMA_VERSION` unchanged at 60. |

## Gates

Run by the parent on the M022 worktree at `67798f5`. Baseline before the plan, on
`e8ac61e`, was store 320, server 976 passed with 5 ignored, web 1,060 across 105
files.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Clean, 0 files would change. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Clean. |
| `cargo test -p eggui-store --lib -- --test-threads=1` | 322 passed, 0 failed on the worktree; 323 on the merged tree after A010's root guard. |
| `cargo test -p eggui-server bots:: -- --test-threads=1` | 178 passed, 0 failed (baseline 175). |
| `cargo test -p eggui-server -- --test-threads=1` | 979 passed, 5 ignored, 0 failed. |
| `npm --prefix web run test` (Node 22) | 105 files, 1,060 tests passed. |
| `npm --prefix web run check` | 0 errors, 0 warnings. |

Node 22 is required for the web suite on this machine: `jsdom@30` pulls
`undici@8`, which fails to load under the default Node 20 with
`Cannot read properties of undefined (reading 'bind')`. Pre-existing environment
fault, not a change from this plan.

## Deviations recorded

- **Half of WP6 was deferred, and has since landed.** The plan asks for recent refusals
  in "the wake brief and the agent detail". The wake brief shipped with this plan. The
  agent-detail surface needed a new field on `AgentDetail` in
  `crates/eggui-core/src/client_api_dtos.rs`, the web `AgentDetail.svelte` and the
  same wire golden A011 was editing in parallel, so it was held back to avoid a
  three-way collision on one struct and one test. A011 merged at `dbba8ab` and the
  surface landed in `d2ee0a0`: `AgentDetail.delegation_refusals` carries the newest
  three rows from `recent_agent_delegation_refusals` with their reason code and
  shortfall, the detail renders them with a line saying a refusal is to be retried with
  a larger share or escalated rather than dropped, and
  `shows recent delegation refusals with their reason code and shortfall`
  (`web/src/lib/components/agents/AgentsPage.test.ts`) asserts two refusals render in
  order with both fields. Both halves of WP6 are now done, and acceptance item 6 holds
  in full rather than by the recoverability-plus-brief reading.
- **Two integration fixtures were fixed by the parent at merge** (`67798f5`), both in
  `crates/eggui-server/src/main.rs`, which the worker did not own. Seeding a new
  bot's instructions made the bot wire golden and the agent-tree golden expect null
  where the value is now the seeded text; the owner-turn context preview gained the
  Team section, so its section count and index assertions moved. Both keep their
  meaning and no assertion was deleted — the goldens now read `bot.instructions` and
  `agent.agent.instructions` rather than repeating the text.
- **"An existing bot with empty instructions gains the default on its next read
  without a write"** is satisfied by the contract section rather than by substituting
  the `Instructions:` line: the stored column for an existing bot stays untouched and
  the steering is present in every bot context through `## How this bot works`.
- The team section's inspector metadata changed from "N agent rows" to "N live task
  item rows", because the block no longer lists agents.
- There is no separate dream context profile — `ContextProfile` has only `Wake` and
  `Chat`, and a dream runs as a wake. The plan's non-goal "no change to the dream
  profile" is therefore vacuous here, and a dream wake does carry the team block,
  which is the intended wake behaviour.

## Measured limits

- **The scripted three-task live scenario was not run** (acceptance item 7's spend
  share and line counts). The live database and the dev instance were left untouched,
  so the "second task adds a line" behaviour is proven by fixture only.
- Acceptance item 3 rests on the composition being bot-only, not on a test.
- The team block is bounded by the root slot budget. With `slot_budget` at 0 no item
  line renders and the omitted count carries every line, which is intended but is not
  separately tested.

## Recommendation

`closed`. Six of eight acceptance items have an executable test, the seventh is
structural and said so, and the eighth is the gate table above with no schema change.
What is left undone — the scripted three-task live scenario — is enumerated rather than
described as complete.
