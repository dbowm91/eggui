# Bots M022 — Orchestrator steering: delegate by default, supervise in view

Status: **blocked on A010** (2026-11-30). No SQL schema.
This plan is the bot-layer half of the delegation review and has no storage change:
it changes what the harness tells an autonomous bot to do and what the bot can
see while it does it.
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md) is
**accepted** on 2026-11-30 by owner direction. This plan hard-depends on
[A010](../autonomy/010-tool-access-and-capability-escalation.md) for the tool
model it documents and soft-depends on
[A009](../autonomy/009-delegation-budgets.md) for the budget lines it prints.
Primary class: bots, orchestration.
Owner surface: Bots (autonomous behaviour and the bots tab), Autonomy (the tree
the bot manages).
Refs: [bots roadmap](../../subsystems/bots-roadmap.md),
[autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[Bots M003](003-autonomous-wakes-and-continuation.md),
[Bots M008](008-endless-bot-chat-and-composed-context.md),
[Bots M015](015-effective-context-and-background-dream-isolation.md),
[Bots M017](017-agent-context-continuity.md),
[A003](../autonomy/003-delegation-and-subagents.md),
[A004](../autonomy/004-lead-verification-and-owner-queue.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md),
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md).

## 1. Repository baseline

- HEAD 84c945d, schema 56, clean tree.
- An autonomous bot composes its own context: `build_team_section`
  (`crates/eggui-server/src/bots/context.rs:683`) renders a `## Team` block, but the
  block is gated to `ContextProfile::Wake` (`crates/eggui-server/src/bots/context.rs:399-403`,
  section emitted at `:464`). An owner-turn reply therefore sees no team.
- The closing instruction of the brief is `BASE_RULE`, whose text is: do only what
  is due now (`crates/eggui-server/src/bots/brief.rs:48`). It says nothing about
  delegation, and a bot optimised against it does the smallest local thing.
- The substring `delegat` appears **zero** times in `crates/eggui-server/src/bots/mod.rs`
  and zero times in `crates/eggui-server/src/bots/context.rs`. Nothing in the bot
  composition layer mentions delegation at all.
- The only live root agent stores `tools_json = '[]'`, which dispatch ignores for a
  root but `build_agent_context` still prints, so the bot was told `Allowed tools:`
  with nothing after it while it actually held the full catalog.
- `bots.instructions` is the only per-bot steer and it is empty for the reviewed
  bot (`twentyracoons` stores a single newline), so the default behaviour is
  whatever the generic brief produces.
- The autonomy tools exist and are on the bot surface: `delegate_agent`,
  `manage_agent`, `manage_subagent`, `ask_parent`, `report_parent` and the group and
  item tools. A bot can delegate today; nothing asks it to.
- Observed behaviour on 2026-11-30, from the run and wake rows: the bot answered a
  plan request by streaming an intent and then failing; it answered a status
  question with `Yep — still going!` while no work was running; it did the third
  task inline in the root; and only after the owner said delegate did it issue
  seven `delegate_agent` calls in one turn, of which four created a child.
- Run spend followed the same shape: 684,702 root tokens over 13 runs against
  132,973 tokens over 9 runs for nine descendants, so 84% of the tree spend happened
  in the agent that was supposed to be managing.
- An owner message cancels the pending wake it preempts: wake `d098ffef` settled
  `cancelled` with `error_code=owner` seven seconds after it was scheduled. The
  existing test that pins this shape is `crates/eggui-server/src/bots/mod.rs:3529-3532`.
- `run_events` records `tool_activity` labels but not tool results, so a delegation
  refusal that happened inside a turn cannot be reconstructed afterwards.

## 2. Objective

Make delegation the bot default rather than an instruction the owner has to give.
An autonomous bot receives a task, hands it to a lead or subagent, answers the
owner with what it handed off, and then supervises. Its own context always shows
the lines of work it owns, including while it is answering the owner, so a second
task adds a line instead of displacing one.

## 3. Readiness and dependencies

- **Hard:** ADR-0036 acceptance, met on 2026-11-30. The steering text names the
  budget and tool contract those plans define, so the wording must not promise a
  behaviour that does not exist.
- **Hard:** A010 closed, because this plan prints the effective tool set and the
  escalation path. A009 is closed transitively through A010 and supplies the
  `agent_delegation_events` table that WP6 reads.
- **Interface:** `ContextProfile`, the composed context sections, `BASE_RULE`,
  `build_team_section`, the bot brief builder, the delegation handler result and the
  `agent_delegation_events` table that [A009](../autonomy/009-delegation-budgets.md)
  adds.
- **Soft:** [A009](../autonomy/009-delegation-budgets.md) supplies the budget line;
  [Bots M023](023-wake-supervision-and-failure-legibility.md) supplies the re-arm
  that keeps the first line alive when the owner interrupts.
- **Operational:** one scripted live bot scenario with three tasks, measured on
  spend share and on lines created.

## 4. Inspected current-state evidence

- The `## Team` gate is a single conditional on the profile, so removing the gate
  is a one-line change; what needs care is that the wake profile also carries the
  due-work list and the owner profile must not be told to run a wake.
- `BASE_RULE` is one constant; a delegation clause can be appended without
  rewriting the rule about doing only what is due now, because the two are
  compatible: handing work off is doing what is due now.
- The composed context has a stable section order, so adding a
  `## How this bot works` section is additive and does not perturb the pinned
  context tests beyond an expected snapshot.
- `agent_lifecycle_events` cannot carry a delegation outcome: its `action` column
  enumerates the lifecycle vocabulary (`created`, `paused`, `archived`, `moved`,
  `budget_changed` and the rest) and has no refusal member, and `agent_id` is a
  required foreign key to a row that a refused delegation never creates. That is why
  A009 adds a separate `agent_delegation_events` table and this plan writes no
  storage of its own.
- The delegation handler already distinguishes a refusal from a success; the
  refusal text simply never leaves the turn.
- `bots.instructions` is free text with no default, so a new bot can be seeded
  with a delegation brief by writing the same column.

## 5. Invariants

- A bot remains the only owner-facing agent. Delegation never routes an owner
  question to a child.
- Steering is text and visibility, never a hard block: a bot may still do a small
  thing inline when the task is genuinely one step.
- The bot never claims work is running when no child or item is live. A status
  answer is derived from stored state, not from the model's recollection.
- Adding a second task never cancels or pauses an existing line. A line ends only
  by completing, failing, being cancelled by the owner, or being superseded by an
  explicit owner instruction.
- The wake profile keeps its existing due-work semantics; the owner profile is not
  told to consume a wake.
- Nothing here changes message storage, run storage or the archive boundary.

## 6. Non-goals

- No hard cap on root tool calls, no forced delegation, no model-side router.
- No new agent kind, no new group semantics, no change to slot budgets.
- No new wake trigger.
- No change to the dream profile.
- No change to ordinary chats; the steering text is composed only for a bot.

## 7. Expected changes

**Context.** Remove the Wake-only gate on `## Team`, split it into a team block
that is safe for every profile and a due-work block that stays wake-only, and add a
`## How this bot works` section carrying the delegation contract.

**Brief.** Extend `BASE_RULE` with a delegation clause and a supervision clause;
keep the existing do-what-is-due sentence as the first sentence so the
continuation tests keep their meaning.

**Visibility.** Every line in the team block reports the item title, its state, its
lead, its budget remaining and whether a wake is pending for it.

**Accounting.** No new storage. The refusal records are A009's
`agent_delegation_events` rows, written inside the delegation transaction, and M022
is what makes them visible to the bot and the owner.

**Seeding.** A newly created bot receives a default delegation instruction instead
of an empty string.

## 8. Work packages

**WP1 — Split the team block.** Separate the team rendering from the due-work
rendering, render the team block for Owner and Wake, and keep due work wake-only.
*Verifiable when:* a context snapshot for Owner contains `## Team` and no due-work
list, and the Wake snapshot contains both.

**WP2 — The delegation contract.** Add the `## How this bot works` section: hand
work off, answer the owner with what was handed off and to whom, keep one line per
task, supervise rather than execute, and ask upward for budget or tools instead of
abandoning a line. *Verifiable when:* a snapshot test asserts the section for a
bot and its absence for an ordinary chat.

**WP3 — Brief wording.** Append the delegation and supervision clauses to
`BASE_RULE`. *Verifiable when:* the continuation and due-work tests still pass
unchanged in meaning.

**WP4 — Truthful status.** Require a status answer to be derived from live items
and wakes, and print in the team block the facts needed for it. *Verifiable when:*
a test with zero live items produces a context that cannot support a running claim,
and the brief states that no line is live.

**WP5 — Second task adds a line.** State the rule and make the team block show the
existing lines with their state, so the model can see that a second task has a
place to go. *Verifiable when:* a two-task scripted scenario ends with two live
items and neither paused.

**WP6 — Visible delegation outcome.** Read the `agent_delegation_events` rows A009
writes, report the most recent refusals in the wake brief and the agent detail with
their reason code and shortfall, and state in the contract that a refusal is to be
retried with a larger share or escalated rather than dropped. *Verifiable when:* a
refused delegation appears in the next brief and in the agent detail, and a fixture
with three refusals shows the three most recent.

**WP7 — Default instructions for a new bot.** Seed the delegation brief when a bot
is created without instructions, and leave an existing non-empty instruction
untouched. *Verifiable when:* a creation test asserts the default and an update
test asserts the existing text is preserved.

## 9. Crash, cancel, error and concurrency semantics

- A crash between the child creation and the owner reply leaves a live child and no
  reply; the next wake sees the line in the team block and reports it.
- A cancelled owner turn does not cancel a child already created; the child is a
  separate run.
- Two owner messages in quick succession each compose the current team block, so
  neither can re-create a line that already exists without the model choosing to.
- A delegation refused for budget or tools leaves the item queued and the refusal
  recorded, so the next turn can retry or escalate.
- The team block is bounded: at most the configured slot budget of lines, oldest
  first by due time, with a count of any remainder.

## 10. Migration and compatibility

- No SQL migration. No stored message, run or wake shape changes.
- The context composition change alters the pinned prompts, so those snapshots are
  updated deliberately in the same commit and the diff is recorded in the closure
  evidence.
- An existing bot with empty instructions gains the default on its next read
  through the composition path without a write; the write happens only on creation
  or on an explicit edit.
- No client contract change; the bots tab already renders the team and the wake
  panel.

## 11. Tests

*Focused.* Owner profile contains the team block and the contract; Wake profile
contains both blocks; ordinary chat contains neither; the due-work rule is intact;
a refused delegation writes an event and appears in the brief; a new bot gets the
default instruction and an existing one is preserved.

*Broad.* The whole bots suite, the context-composition suite, the continuation
tests, the autonomy delegation tests, and the web bots tab suite.

## 12. Verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server bots:: -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
```

Then one scripted live scenario on the dev instance: three tasks, each delegated,
with the tree spend share and the line count recorded.

## 13. Docs

The bots architecture page gains the delegation contract and the profile matrix for
the team block; the autonomy roadmap and the bots roadmap gain the milestone; the
registry row is added under blocked plans until ADR-0036 is accepted.

## 14. Acceptance

1. An owner-turn bot context contains the team block and the delegation contract.
2. A wake context contains the team block, the due-work list and the contract.
3. An ordinary chat contains none of them.
4. A bot with no live line cannot produce a context that asserts work is running.
5. A second task adds a second live item and pauses none.
6. A refused delegation is recoverable from `agent_delegation_events` and appears
   in the next brief.
7. On the scripted three-task scenario the root share of tree spend is below 50%,
   against the 84% measured before this plan.
8. The full gate set is green and no schema changed.

## 15. Stop conditions

- A010 is not closed, or ADR-0036 is amended in a way that contradicts a work
  package here.
- The steering text would promise a budget or tool behaviour the harness does not
  implement.
- Removing the Wake gate would leak a due-work instruction into an owner turn.
- The scripted scenario shows a second task still displacing the first after WP5.
- Any work package would need a message, run or wake storage change.

## 16. Closure evidence and handoff

The closure record gives the implementation commits, a requirements-to-evidence
matrix for the eight items, the before and after context snapshots, the scripted
scenario transcript with the spend share and the line counts, the refusal event
rows, and an explicit statement of what only ran as a fixture. Handoff:
[Bots M023](023-wake-supervision-and-failure-legibility.md) uses the same team block
to report a stalled line and re-arms the wake this plan assumes still exists.