# ADR-0031 — Long-running bot memory and autonomous harness development

Status: **accepted**, 2026-11-23 (owner direction). Authorizes the Memory
M015–M021 planning line in [the bot-memory roadmap](../subsystems/bot-memory-roadmap.md).
It authorizes **autonomous, default-on development of the bot's own memory
harness** within a bounded configuration space, with automatic rollback. It does
**not** authorize code-level self-modification, an external memory service, a
shared team memory, a schema or permission change by the model, or deletion of
owner data.

Related: [ADR-0008](ADR-0008-owner-controlled-scoped-memory-and-incognito.md)
(scoped memory), [ADR-0011](ADR-0011-incognito-means-memory-off.md) (incognito),
[ADR-0019](ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (bots),
[ADR-0025](ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md) (agents),
[ADR-0027](ADR-0027-agent-memory-retention-and-autonomous-writes.md) (agent
memory and quarantine), [ADR-0030](ADR-0030-harness-local-embedding-runtime.md)
(local embeddings, still gated). Research:
[2026-11-23 long-running bot memory](../research/2026-11-23-long-running-bot-memory-and-self-improving-harness.md).

## Context

The current tree has a working scoped-memory system. A bot owns one hidden
project folder; a root agent resolves through it; a lead and a persistent
subagent own their own folders; an ephemeral subagent has none; a task group is
never a memory scope. Bot and agent isolation tests pass. A bot folder is
created `inherit_global`, so the main bot reads its own project memory plus the
owner's global memory in one ranked block. The project scope weight is 5.0, so
the bot's own items normally lead.

Four things are not aligned with the owner's direction:

1. **The block is framed as the owner's memory.** The header says "Owner memory
   below is reference data..." for every item, including the bot's own project
   rows. The bot is not told which memory is its own experience and which is
   the owner's context.
2. **Bot wakes have no episodic record.** `finish_bot_wake` writes no episode;
   only `agent_wakes` do. The root has a continuity note and eight wake
   outcomes, not a durable "what I did and what happened" stream.
3. **There is no lifecycle bound.** Memories have a 180-day eligibility rule,
   but episodes and summary nodes have no quota, retention class or prune path.
   A bot that runs for a year grows without a bound.
4. **There is no procedural memory or harness profile.** The bot cannot keep a
   versioned playbook for a repeated workflow, and retrieval weights, segment
   budgets, extraction prompts and cadence are code constants. There is
   nothing to tune per bot and nothing to roll back.

The external research is promising but not a product mandate. SIM (arXiv
2611.18856) shows that an optimizer with a structured improvement memory beats
harness-only continuation by 2.36 points in coding (p = 0.003) across four
domains, but the memory is for the **optimizer**, not the task agent, and the
work is lab-stage. Harness² (arXiv 2610.14224) shows two-level recursion with a
cross-task experience library, but its authors state that a behavioural
difference does not guarantee correctness. EvolveMem (arXiv 2605.13941) is the
closest safe analogue: evolve retrieval configuration from failure logs, with
revert-on-regression. Anchor (arXiv 2611.10382) shows that replay admission
retains fewer, better memories. DecentMem (arXiv 2605.22721) supports the
per-agent isolation already chosen.

The owner has now directed a stronger position than the first draft of this ADR:

- self-improvement is **enabled by default**;
- the bot does **not** need owner approval for a change it makes to its own
  memory system;
- the subsystem runs autonomously, with safe rollback, evaluation, proposed
  changes and predicted effects;
- the bot can see the engineering decisions at each step, so it can learn what
  works and what does not;
- the active harness is **tied to the model identity**;
- the existing task groups and agents manage the improvement work;
- the owner can **disable** the subsystem (reverting the bot to the default
  memory system) or **pause** development (keeping the harness it has already
  developed active).

## Decision

1. **Bot memory is primary; owner context is a separate read-only channel.**
   A bot's own project memory is rendered first, in its own section. Owner global
   memory is rendered second, in a section explicitly labelled as the owner's
   context, read-only, may be stale, and not the bot's own experience. The
   channel is capped independently and can be turned off per bot. The bot never
   writes global memory.

2. **A bot starts fresh.** Its own folder is empty at creation. Owner memory is
   not copied into it. Onboarding writes to the bot's folder. A promotion from
   bot memory to owner memory, or the reverse, is an explicit owner action, not
   an automatic copy.

3. **Long-horizon lifecycle, not unbounded append.** A completed bot wake writes
   a deterministic episode. A daily or weekly rollup may summarize episodes.
   Per-bot quotas and retention classes bound memories, episodes and summary
   nodes. Demotion changes retrieval eligibility only; nothing is silently
   deleted. The owner can still list, export and restore every row.

4. **Procedural memory is a first-class memory type.** A playbook has a goal,
   preconditions, steps, evidence, a version, a status and a success/failure
   history. It is written only from verified experience, retrieved by task
   similarity, scoped to its agent, and admitted only after a replay or an
   equivalent outcome check. Promotion to a parent or the owner is an explicit
   proposal.

5. **The memory harness is versioned and model-keyed.** An immutable default
   profile is shipped with the app and is model-agnostic. A per-bot overlay is a
   bounded, validated configuration diff: retrieval weights, candidate limits,
   block and segment budgets, owner-context cap, query-expansion flags,
   consolidation thresholds, extraction cadence and episode cadence. Every
   overlay carries a `model_key` (the connection and model it was developed
   under). An overlay applies only when the bot's active model key matches; a
   model change falls back to the default and starts a new development line. The
   default profile is always available.

6. **Self-improvement is autonomous and enabled by default.** A bot has
   `memory_harness_development = 1` and `memory_harness_development_paused = 0`
   unless the owner changes them. The subsystem observes failure logs, proposes
   bounded configuration changes, predicts their effect, evaluates them in
   shadow mode on a held-out window, applies a passing candidate automatically,
   monitors a canary window, and reverts automatically on regression. It does
   **not** ask the owner to approve a change. The owner can inspect the
   decisions, pause development (the current active harness stays in use),
   disable development (the bot reverts to the default harness), or roll back to
   the previous profile or the default.

7. **The improvement work is managed through the existing groups.** The bot
   creates a standing task group for memory-harness development, with a
   persistent lead and one work item per experiment. The lead observes,
   proposes, evaluates and reports; the root applies the change because it owns
   the bot's harness. No new scheduler, no new wake trigger and no separate
   queue are added. The group is coordination state, not a memory scope.

8. **The bot can see the engineering decisions.** A bounded `## Harness
   development` section in the bot's wake/chat context shows the most recent
   decisions: problem, change, predicted effect, observed effect, status and
   model key. A read-only `memory_harness_log` tool exposes a larger bounded
   view. The full optimizer record remains available to the owner. The section
   is reference data, not an instruction channel, and is capped so it cannot
   crowd out memory, the tail or the current task.

9. **A bot's own memory writes are active under autonomy.** An autonomous bot's
   main agent writes active, evidence-backed memory with provenance; a
   persistent agent under an autonomous bot writes active memory in its own
   folder, with the same evidence and credential rules. The owner can inspect,
   edit, revert or delete any row. Quarantine and owner approval remain for a
   non-autonomous bot and for a write that would affect another scope or the
   owner's memory, which is refused. This supersedes ADR-0027's quarantine for
   the agent's own memory **only** where the bot is autonomous.

10. **The trust boundary does not move.** Memory stays host-side and is never
    mounted in the shared VM. The model cannot change schema, permissions, tool
    grants, network egress, memory scope or another agent's memory. Memory is
    reference data, never an instruction channel. Credential rejection, sensitive
    opt-in, evidence quotes and provenance remain mandatory. A harness profile
    contains configuration, not memory content, and is local-only. Auto-apply is
    limited to the bounded config space and the bot's own memory writes; it
    cannot change code, schema, tools, permissions or scope.

## Alternatives

1. **Keep one block and rely on the 5.0 project boost.** Rejected: the header
   still calls the bot's own rows the owner's memory, and a pinned owner item
   can still lead. Ranking is not framing.
2. **Copy owner memory into the bot folder at creation.** Rejected: it defeats
   "start fresh", duplicates rows, and makes the bot's store stale on the first
   owner edit.
3. **Make every bot `project_only` and drop owner access.** Rejected: the owner
   wants access by default. A separate read-only channel satisfies both.
4. **A shared team memory or a single pool for all agents.** Rejected: DecentMem
   shows homogenization and privacy costs; EggUI's isolation model is deliberate.
5. **Owner approval for every harness change.** Rejected by owner direction: it
   defeats continuous autonomous improvement. The owner keeps disable, pause and
   rollback, which are stronger controls than a per-change approval queue.
6. **Auto-apply without evaluation or a canary.** Rejected: a bad profile could
   degrade every future run. Shadow evaluation, a canary window and automatic
   rollback are mandatory.
7. **Let the bot edit its own harness code.** Rejected for now: no established
   safety case, no evaluation harness for code, and a supply-chain and audit
   surface that dwarfs the benefit. SIM and Harness² are lab results, and
   Harness² itself warns that behavioural difference is not correctness.
8. **Adopt Mem0, Zep, Letta or another external memory service.** Rejected:
   local-first, export and single-binary constraints; the useful patterns are
   borrowed, not the service.
9. **Auto-transfer a harness across models.** Rejected as the default: the
   profile is model-keyed. A cross-model transfer is a separate evaluated
   experiment, not an automatic apply.
10. **A new scheduler or a separate improvement service.** Rejected: the
    existing groups, agents, wakes and maintenance pass are sufficient.

## Consequences

- Schema 47–51 are additive: a per-bot owner-context flag, a bot memory policy,
  model-keyed harness profiles and runs, harness edits and candidates, and
  playbooks.
- The bot prompt gains two labelled memory sections and a bounded harness
  development section; the snapshot records all three. The "Used N memories"
  disclosure shows the bot/owner split.
- A completed bot wake writes one bounded episode; a maintenance pass rolls up
  and demotes old episodes. Quotas trigger consolidation and demotion, never
  deletion.
- The owner gets a Harness section in the bot Memory tab: enabled/paused,
  current and previous profiles, model key, decisions, predicted vs observed,
  canary status, rollback, and the full evaluation report. There is no approval
  queue.
- A standing task group and a persistent lead manage the experiments. The lead's
  work items are the audit trail; the root applies.
- The bot sees a bounded decision log, so it can reason about what has worked.
- The cost of evaluation and development is bounded and off the wake path.

## Compatibility

- Existing bot folders stay `inherit_global`; the owner-context channel is
  derived from that policy and a new per-bot flag. No memory row is re-scoped.
- Existing memories, episodes and nodes are unchanged. New columns are nullable
  or defaulted. No table rebuild is required for M015 or M016.
- The migration enables harness development for existing bots (default 1). An
  owner who wants the old behavior disables it, which reverts to the default
  harness.
- Existing exports remain importable. New memory fields travel in a later
  format; harness profiles, decisions and evaluation runs are local-only and do
  not travel.
- A model change falls back to the default harness; the old profiles remain for
  audit. A rollback disables the overlay and returns to the default; memory data
  is untouched. A rollback of M015 returns to the single block without losing
  rows.

## Affected subsystems

Memory (store, retrieval, extraction, consolidation, evaluation), Bots (root
memory, wake episodes, context composition, settings), Autonomy (agent scopes,
groups, procedural memory, oversight), Web (Memory tab, Harness section, owner
context toggle), Local Ops (export/backup boundaries), Persistence (migrations).

## Verification

The implementation plans must prove: two labelled sections and the per-bot
toggle; no cross-bot or cross-agent leak; owner context cannot be written by a
bot; bot-wake episodes are idempotent and bounded; quotas demote without
deleting; a harness overlay falls back to the default on every invalid path; a
candidate is evaluated on a held-out window, auto-applied with a canary, and
auto-reverted on regression; disabling reverts to the default and pausing keeps
the active harness; a model change falls back to the default; the bot sees a
bounded decision log; the group and work items exist; an autonomous bot's own
memory writes are active with provenance, while a non-autonomous bot still
quarantines; no memory is mounted in the VM; and the default profile remains
unchanged when no overlay exists.

## Residual risks

- **Auto-apply can degrade a bot before the canary catches it.** The canary,
  hard-metric regression rule, previous-profile pointer and automatic revert are
  mandatory; they reduce but do not eliminate the window.
- **Framing is not a guarantee.** A model can still treat owner context as its
  own. The section labels, caps and snapshot are mitigations, not a proof.
- **Model-keyed resets.** A model change discards the active harness and starts
  a new line; that is safe but loses accumulated tuning until a new profile is
  validated.
- **Group overhead.** A standing lead and work items add tokens and coordination.
  The group must be bounded and paused with development.
- **Metric gaming.** The optimizer may improve the metric, not the work. Outcome
  metrics, canary checks and owner audit are required.
- **Memory poisoning.** Active own-memory writes can store a wrong fact. The
  evidence quote, provenance, audit and owner rollback are the mitigations.
- **Complexity.** A model-keyed profile registry, an evaluator, a canary and a
  standing group are new surfaces. Start with the smallest action space that
  answers the question.
