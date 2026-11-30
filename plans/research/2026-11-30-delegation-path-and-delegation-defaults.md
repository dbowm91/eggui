# The delegation path and the delegation default (2026-11-30)

Status: research note. Feeds [ADR-0036](../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md)
(accepted 2026-11-30 by owner direction) and five plans: [A009](../implementation/autonomy/009-delegation-budgets.md),
[A010](../implementation/autonomy/010-tool-access-and-capability-escalation.md),
[A011](../implementation/autonomy/011-agent-workspaces.md),
[Bots M022](../implementation/bots/022-orchestrator-steering.md) and
[Bots M023](../implementation/bots/023-wake-supervision-and-failure-legibility.md).

## Why this was inspected

The owner reported that a running bot (`twentyracoons`) should have had several
delegated agent teams, that none of them appeared to have done anything, that the
bot delivered no results, that it delegated only after being told to, and that
asking it to delegate a second task appeared to pause the first. The question was
twofold: why the delegated work failed, and whether the harness steers an
autonomous bot toward delegating at all.

## Method

Read-only. The live database at `~/.local/share/eggui/eggui.sqlite3` was queried
with `sqlite3` for bots, agents, runs, run events, wakes, usage and task items, and
the source was read for the delegation store path, the tool dispatch path, the
agent context builder, the bot context composition and the wake settlement. No row
was written, no migration was run, and the dev server (PID 37734 on
127.0.0.1:4173) was left running.

## What the live data shows

**The bot.** `twentyracoons`, bot `176beab2-c8ef-42fd-bb42-bd1348e04cf0`,
conversation `b8e1cf31-61b3-4038-bf2f-3564fe9f499b`, model
`muse-spark-1.3-contributor`, state `active`, and `bots.instructions` holding a single
newline. There is no per-bot steering text and no default.

**The timeline.** All times are local, 2026-11-30.

| Time | What happened |
|---|---|
| 06:42:10 | owner asks for a plan; the run fails `provider_malformed_response` with 0 tokens after streaming a start-of-work sentence |
| 06:44 | a dream wake preempts the line |
| 06:46 | owner asks `still going?`; the bot answers `Yep — still going!` while nothing was running |
| 06:49 | a codegg task; the bot says it is pausing the harness test runs and does the work in the root agent |
| 06:57 | owner explicitly says to delegate; seven `delegate_agent` calls follow, four children are created |
| 07:08 | a third task is completed entirely in the root agent |
| 07:11:47 | a timer wake fails `invalid_connection` with 0 tokens and no successor wake is scheduled |

After 07:11:47 the bot is dormant for more than eleven hours: zero queued wakes,
`next_wake_at_ms` null, state still `active`.

**The spend.** Root agent 684,702 tokens over 13 runs; the nine descendants 132,973
tokens over 9 runs, one run each. The root therefore spent 84% of the tree total
(684,702 of 817,675).

**The children.** Six of eight delegated children failed: five `budget_exhausted`
and one `provider_malformed_response`. The model-chosen budgets were 5,000, 10,000,
15,000 and 20,000 tokens. Two items read as done only through an owner waiver
(`waived_by_owner = 1`, `verified_by_agent_id` null) while their own reports said
FAILED or partial.

**The preemption.** Wake `d098ffef` settled `cancelled` with `error_code = owner`
seven seconds after being scheduled, when the owner messaged. The shape is pinned by
the existing test at `crates/eggui-server/src/bots/mod.rs:3529-3532`.

**What is missing from the record.** `agent_lifecycle_events` is empty: the
auto-archive paths write no event (`crates/eggui-store/src/agents.rs:1051`, `:1078`)
although `archive_agent` does (`:3724-3727`). `run_events` stores `tool_activity`
labels but no tool results, so the reason for each delegation refusal inside those
turns cannot be reconstructed after the fact.

## Why delegated work did nothing

Each of these is a separate defect, and each is assigned to one plan.

1. **The budget was a model guess with no floor.** `delegate_agent` requires an
   absolute `budget_tokens` and checks it against `remaining_agent_allowance`
   (`crates/eggui-store/src/agents.rs:706-840`). The model cannot see the allowance,
   so it guessed four-figure budgets that a single research turn exhausts. A child
   that runs out has its run failed with `budget_exhausted` at the next dispatch
   check (`crates/eggui-server/src/main.rs:15866-15897`), and the line stops.
2. **A child could not get more.** `request_budget` stores a message and wakes the
   parent (`crates/eggui-server/src/agents.rs:3135-3239`), and nothing in that path
   raises a budget. The only write is `raise_agent_budget`
   (`crates/eggui-store/src/agents.rs:3591`, allowance checked at `:3604`), reached
   from the owner action path (`crates/eggui-server/src/agents.rs:4012`), and
   `ManageSubagentInput` has no budget field (`:2551-2561`). A lead therefore holds no
   tool that can fund its own child, so the chain of ownership breaks at the first
   non-root level. Exhaustion fails the run with `budget_exhausted`, sends one report
   and wakes the parent (`crates/eggui-server/src/agents.rs:4139-4152`); the parent is
   told but cannot act, so the line stalls rather than ending cleanly.
3. **Tool access was an opt-in list.** Dispatch enforces `agents.tools_json` through
   `ToolSet::restrict_to` (`crates/eggui-server/src/main.rs:15284-15306`) and forces
   back only `web_search`, `web_fetch` and `research`. A child delegated with
   `tools: []` lost `build_software`, every `workspace_*` tool and the document
   tools, and `build_agent_context` printed that list back as `Allowed tools`
   (`crates/eggui-server/src/agents.rs:2336-2346`). The child was told it could not
   work, and it was right.
4. **The work surfaces excluded agents.** The attachment read tools and all nine
   `browser_*` tools are chat-only, and the browser tools are also default-off
   (`crates/eggui-server/src/tools/catalog.rs:859-967`). A research child could
   search but not open a page or read a supplied document.
5. **A workspace was not allocated.** Workspace availability is resolved from the
   run conversation (`crates/eggui-server/src/main.rs:15139-15153`), and
   `agents.workspace_id` is not read by dispatch, so a child had nowhere to build
   anything and the build work fell back to the root.

These compound: a child with no tools, no workspace and 5,000 tokens fails in its
first turn, which is exactly what the usage rows show.

## Why the bot did not delegate

1. **Nothing in the composition layer says to delegate.** The substring `delegat`
   appears zero times in `crates/eggui-server/src/bots/mod.rs` and zero times in
   `crates/eggui-server/src/bots/context.rs`. The autonomy tools are on the bot
   surface; no text asks the bot to use them.
2. **The team view is hidden from the profile that talks to the owner.** The `## Team`
   section is gated to `ContextProfile::Wake`
   (`crates/eggui-server/src/bots/context.rs:399-403`, emitted at `:464`). A reply to
   the owner is composed without any view of the lines it owns.
3. **The closing rule pushes the other way.** `BASE_RULE` tells the bot to do only
   what is due now (`crates/eggui-server/src/bots/brief.rs:48`). A bot optimising
   against a single sentence does the smallest local thing rather than the
   orchestration thing.
4. **There is no per-bot steer by default.** `bots.instructions` is free text with no
   seeded default, and the reviewed bot had an empty one.
5. **A second task displaces the first.** An owner message settles the pending work
   wake as `cancelled` with `error_code = owner`, and nothing re-arms the work that
   wake carried. The bot then has no pending wake for the first line, which is the
   observed pause.
6. **The bot was told it had no tools.** The only live root agent stores
   `tools_json = '[]'`. Dispatch applies that list only to an agent **with** a
   parent (`crates/eggui-server/src/main.rs:15283-15306`), so the root was in fact
   running the full resolved catalog, but `build_agent_context` prints the stored
   list for every agent, so the bot own context read `Allowed tools:` with nothing
   after it. The bot was operating on a false statement about its own capabilities.
7. **A failure is silent.** `finish_for_run`
   (`crates/eggui-server/src/bots/wakes.rs:125-190`) settles a failed wake and
   schedules nothing. `next_wake_at_ms` is display-only (migration 0028). The dream
   path has backoff columns and an owner notice
   (`crates/eggui-store/migrations/0055_bot_dream_failure_and_context_measure.sql:12-15`);
   the generic wake path has neither, so one bad provider answer ends the line.

So the harness does not merely fail to steer toward delegation: it hides the team
from the owner-facing turn, tells the bot to do only what is due now, seeds no
delegation instruction, prints an empty allowed-tools list for a root that holds
every tool, cancels the wake that carried the work when the owner speaks, and never
retries a failed wake.

## What is not established

- **Why the provider failed.** `invalid_connection` is
  `ProviderError::InvalidProfile` (`crates/eggui-integrations/src/openai.rs:161`), a
  class raised by many client-side validations in one place (`:1009-1063`). It does
  not identify one cause, and the wake row does not record which validation fired.
  This note does not claim a specific cause.
- **How many delegation calls were refused.** Seven calls produced four children.
  Whether the other three were refused by the store, retried, or failed for another
  reason is not recoverable, because run events carry tool labels and not results.
- **Whether the owner waivers reflect real completion.** They do not: the two waived
  items had `verified_by_agent_id` null and their own reports said FAILED or partial.
- **How the bot would behave with a delegation instruction.** No live run was made
  with one; that is acceptance evidence for Bots M022, not a finding here.

## What the plans do with this

| Finding | Plan |
|---|---|
| absolute budget guesses, no floor, no upward funding | [A009](../implementation/autonomy/009-delegation-budgets.md) |
| opt-in tool lists, inert `tool:` grants, chat-only work surfaces | [A010](../implementation/autonomy/010-tool-access-and-capability-escalation.md) |
| no per-agent workspace and no dispatch preference | [A011](../implementation/autonomy/011-agent-workspaces.md) |
| the bot was shown an empty allowed-tools list while holding the full catalog | [A010](../implementation/autonomy/010-tool-access-and-capability-escalation.md), [Bots M022](../implementation/bots/022-orchestrator-steering.md) |
| no delegation instruction, team hidden from the owner turn, second task displaces the first | [Bots M022](../implementation/bots/022-orchestrator-steering.md) |
| failed wake never retried, no stall detection, no failure legibility | [Bots M023](../implementation/bots/023-wake-supervision-and-failure-legibility.md) |

ADR-0036 was accepted on 2026-11-30 by owner direction, which makes A009 and M023
ready; A010, A011 and M022 wait on their predecessors. This note is evidence, not an
authorization to implement.