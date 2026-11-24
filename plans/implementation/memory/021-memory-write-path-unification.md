# Memory M021 — Memory write-path unification (corrective)

Status: **ready**. [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
accepted 2026-11-23. Repository baseline `264a15c`, schema 46. No schema.
Source roadmap: [bot-memory-roadmap](../../subsystems/bot-memory-roadmap.md).
Related: [ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[M015](015-owner-context-and-bot-memory-primacy.md).
Research: [2026-11-23 long-running bot memory](../../research/2026-11-23-long-running-bot-memory-and-self-improving-harness.md).
Primary class: correctness.

## 1. Objective

Give each run exactly one memory-write path with one meaning, and make the wake
brief, the tool catalog, the tool description and the handler agree. Under an
autonomous bot, the bot and its persistent agents write their **own** memory
active, with no owner approval. The owner can inspect, edit, revert or delete
any row. Quarantine and owner review remain only for a non-autonomous bot and
for a write that would affect another scope or the owner's memory, which is
refused. The existing ambiguity — a root bot can see both `memory_propose` and
`memory_remember`, the brief says "propose", the catalog says "quarantine", and
the handler can write active — must end.

## 2. Readiness and dependencies

HARD: ADR-0031 accepted (it authorizes the line and the autonomous write rule).

INTERFACE: the tool catalog surfaces, `ToolAvailability`, the bot brief, the
agent tool definitions, the memory proposal and quarantine stores, the bot
autonomy flag (`bot_capability_settings.autonomous`), and the owner memory
routes.

SOFT: M015 changes the composition; M021 changes the write path. They can run in
parallel, but both must land before M019 evaluates the autonomous loop.

OPERATIONAL: the catalog and tool-set tests, the brief tests, the server write
tests and the owner memory-management browser gate.

## 3. Inspected current-state evidence

- `memory_propose` is `BOT` surface, default on, `BotIdentity` requirement
  (`crates/eggui-server/src/tools/catalog.rs:656`).
- `memory_remember` is `AGENT` surface, default on, `AgentIdentity` requirement
  (`crates/eggui-server/src/tools/catalog.rs:764`).
- A root bot run has `bot_identity = true` and `agent_identity = true`, so its
  surface set is `chat + bot + agent`; both tools resolve
  (`crates/eggui-server/src/tools/catalog.rs:246`).
- The wake brief says "propose it with memory_propose"
  (`crates/eggui-server/src/bots/brief.rs:42`).
- The `memory_remember` catalog description says "Store a bounded evidence-backed
  note in agent quarantine" (`crates/eggui-server/src/tools/catalog.rs:766`).
- The handler promotes the item to active only when the agent is an autonomous
  **main** agent (`crates/eggui-server/src/agents.rs:3469`). A lead still
  quarantines, even under an autonomous bot.
- The Agents 002 closure record states the main-agent promotion as intended
  behavior (`plans/closure/agents/002-status.md`).
- An ephemeral agent is filtered out of `memory_search` and `memory_remember`
  (`crates/eggui-server/src/main.rs:14808`).
- The bot autonomy flag is stored in `bot_capability_settings.autonomous`
  (schema 46) and is the existing switch the owner uses to make a bot decide for
  itself.

## 4. Invariants and non-goals

Invariants:

- One run sees at most one memory-write tool.
- The tool's name, description and behavior agree.
- Under an autonomous bot, the main agent and every persistent agent in its
  tree write **active** memory in their own folder, with an evidence quote and
  provenance. No owner approval is required.
- Under a non-autonomous bot, the main agent proposes and a persistent agent
  quarantines; the owner reviews. The owner's autonomy switch is the boundary.
- The owner can inspect, edit, revert or delete any memory row. Active is not
  irreversible.
- An ephemeral agent has no memory-write tool.
- The brief names the tool the run actually has and says whether the write is
  active or reviewed.
- No run gains a write scope it did not have. A bot still cannot write global
  memory; an agent still cannot write another agent's memory.
- A write that would affect another scope or the owner's memory is refused, not
  queued.
- The evidence quote, credential rejection, sensitivity opt-in and provenance
  rules are unchanged.
- No schema change; no new memory kind; no new write tool.

Non-goals:

- A new memory table or a new evidence role.
- Letting a non-autonomous bot write active memory without review.
- Letting any agent write the owner's global memory.
- Changing the evidence quote, credential or sensitivity rules.
- A new model-facing write tool.
- Auto-approving a cross-scope write.

## 5. Expected changes

### Tool selection

The rule is by run identity and the bot's autonomy flag:

| Run | Write tool | Behavior |
|---|---|---|
| autonomous main agent of a bot | `memory_remember` | active, evidence-backed, audited |
| persistent agent under an autonomous bot | `memory_remember` | active in its own folder, evidence-backed, audited |
| non-autonomous bot | `memory_propose` | owner-applied proposal |
| persistent agent under a non-autonomous bot | `memory_remember` | quarantined; owner review |
| ephemeral agent | none | no memory |

Implementation:

- Extract one predicate `memory_write_mode(state, agent)` returning
  `Active`, `Proposal`, `Quarantine` or `None`. It reads the bot's autonomy
  flag and the agent kind/lifetime. The tool filter, the brief and the handler
  use it, so selection and behavior cannot drift.
- A run-level filter after `ToolSet::resolve` removes the non-applicable write
  tool. A root bot gets `memory_remember` under autonomy, not
  `memory_propose`; a non-autonomous bot gets `memory_propose`.
- A persistent agent under an autonomous bot gets `memory_remember` in its
  effective set unless its parent explicitly removes it. The handler writes
  active to the agent's own folder; it does not touch the root's folder or
  global memory.
- An ephemeral agent gets neither tool.

### Descriptions and brief

- `memory_remember`'s description becomes identity-aware: "Store one
  evidence-backed memory in your own scope. Under an autonomous bot the note is
  active; under a non-autonomous bot it waits in quarantine." If the catalog
  cannot carry a dynamic description, use two entries with the same handler and
  distinct descriptions.
- The wake brief names the tool and the outcome: "If this wake learned a durable
  fact, use memory_remember; it is active in your own memory" for an autonomous
  bot; "propose it with memory_propose" for a non-autonomous bot. The brief
  builder reads the same predicate.
- The tool result says what happened: "Stored active", "Queued for owner
  review" or "Stored in quarantine"; it never claims a review that did not
  happen.

### Owner control and audit

- The owner's memory manager lists active and reviewed rows with the write path
  and provenance. The owner can edit, revert (supersede/delete) or delete.
- The owner can turn the bot's autonomy off; the next run uses the reviewed
  path. The existing rows stay; nothing is reclassified retroactively.
- Every active write records the agent, run, message, quote, role and status in
  the existing provenance fields; a memory tool activity event records the
  path.
- A cross-scope write is refused with a typed error and is not queued.

## 6. Ordered work packages

1. **Predicate.** Implement `memory_write_mode` over the bot autonomy flag and
   agent identity; unit-test the full matrix.
2. **Filter.** Remove the non-applicable write tool after `ToolSet::resolve`.
   Tests for all five rows.
3. **Handler.** Use the predicate to write active or quarantine; keep the
   evidence, credential and scope checks; return a truthful status.
4. **Descriptions and brief.** Identity-aware text; no claim of a review that
   did not happen.
5. **Owner control.** Confirm the manager can edit/revert/delete an active row
   and that autonomy-off changes the next run only.
6. **Docs.** Update `architecture/memory.md` and `architecture/bots.md`; add a
   terminology note for the write path.

## 7. Crash, cancel, error and concurrency semantics

The predicate is a read. A write is one immediate transaction in the existing
store. A crash leaves no partial row. A retry is idempotent by the existing
proposal or memory key. A tool result is written only after the store commits.
No provider call is added. A concurrent autonomy change affects the next run,
not the one in flight.

## 8. Migration and compatibility

No schema. Existing proposals, quarantined notes and active rows are unchanged.
A bot that was advertised both tools now sees one; the other is absent, not
disabled. A rollback restores the previous catalog and brief; no row is
rewritten. An owner who wants the old review behavior turns autonomy off; the
next run uses the reviewed path.

## 9. Focused tests

- Autonomous main: only `memory_remember`; a write is active; the result says
  active.
- Autonomous persistent lead: only `memory_remember`; a write is active in its
  own folder; the result says active.
- Non-autonomous bot: only `memory_propose`; a write is pending; the result
  says owner review.
- Persistent agent under a non-autonomous bot: `memory_remember`; a write is
  quarantined; the result says quarantine.
- Ephemeral: neither tool.
- The brief names the same tool the set contains and the correct outcome.
- The description matches the behavior for each identity.
- A bot cannot write global memory; a lead cannot write another agent's folder;
  a cross-scope write is refused.
- The owner can edit, revert or delete an active row; autonomy-off changes the
  next run only.
- The existing owner memory-management surface still works.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-server --bin eggui tools -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui bots::brief -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui agents -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory -- --test-threads=1
npm --prefix web run check
npm --prefix web run build
npm --prefix web test
```

The browser gate covers the owner memory manager with an active row and a
reviewed row, and the autonomy toggle changing the next run's write path.

## 11. Documentation

`architecture/memory.md` states the one-write-path rule by identity and the
autonomy boundary. `architecture/bots.md` replaces the "propose" sentence with
the resolved tool and outcome. `plans/001-terminology-and-domain-model.md` adds
**memory write path** (the one model-facing write tool a run has: active,
proposal or quarantine) and **autonomous memory write** (an active write in the
agent's own folder under an autonomous bot, with provenance and owner
rollback).

## 12. Acceptance criteria

1. Each run has at most one memory-write tool.
2. The tool name, description, brief and result agree.
3. Under an autonomous bot, the main agent and persistent agents write active in
   their own folders; no owner approval is required.
4. Under a non-autonomous bot, the main agent proposes and a persistent agent
   quarantines; the owner reviews.
5. An ephemeral agent has none; a cross-scope write is refused.
6. The owner can inspect, edit, revert or delete an active row; autonomy-off
   changes the next run only.
7. No scope or evidence rule changes; no schema; no new write tool.
8. The full server/web gates pass; the browser gate covers both paths.

## 13. Stop conditions

Stop if the filter cannot be shared with the handler, so selection and behavior
could drift. Stop if the change needs a new memory kind, a schema change or a
new review surface. Stop if a non-autonomous bot can write active memory. Stop
if a cross-scope write is queued instead of refused. Do not make the description
claim a review that the handler does not perform.

## 14. Closure and handoff

Closure record: `plans/closure/memory/021-status.md` with the identity matrix,
the autonomy-on/off evidence, the tool-set evidence, the brief evidence and the
owner manager browser gate. Handoff: M019 relies on one write path; a future
self-improvement loop must not add a second.
