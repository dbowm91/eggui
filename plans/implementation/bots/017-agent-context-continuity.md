# Bots M017 — Agent context continuity for leads and subagents

Status: **closed**; see the [closure record](../../closure/bots/017-status.md).
Bots M015 and M016 are implemented in the same pass; M016's live/all reads and
summary contract are used. No schema. Repository baseline `4451755`, schema 54.
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md) and
[autonomy-roadmap](../../subsystems/autonomy-roadmap.md).
Applicable decisions: [ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md),
[ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md).
Research: [2026-11-29 endless context and background dreams](../../research/2026-11-29-endless-context-and-background-dreams.md).
Primary class: corrective.

## 1. Objective

Stop a lead or subagent run from failing because its stored branch grew. A
subagent receives its constructed context only. A lead receives its constructed
context plus a rolling summary and a bounded tail. Every handoff carries open
commitments rather than a transcript. No agent run may hit the non-bot
`context_too_large` wall.

## 2. Readiness and dependencies

HARD: Bots M015 closed (the effective measure and the background transcript
contract). Bots M016 is an INTERFACE dependency: the summary format and the
live/all read modes are reused if M016 lands first; until then, use the existing
`conversation_summaries` contract unchanged.

INTERFACE: `build_agent_context`; the agent dispatch path; `bot_wakes` and the
agent wake markers; `report_parent`; the task item/group brief.

SOFT: autonomy A004/A008 evidence; no new autonomy capability is added.

OPERATIONAL: a long-task browser or server fixture is needed to prove a chain of
handoffs.

## 3. Inspected current-state evidence

- `crates/eggui-server/src/agents.rs:2189-2357`: `build_agent_context` composes
  parent instructions, task/group state, blackboard evidence, notes, memory and
  playbooks, applies a nominal 16 KiB text cap, and includes at most 20 open
  internal messages.
- `crates/eggui-server/src/main.rs:7499-7627`: `branch_messages_for_provider`
  sends every stored user/assistant message for a non-bot run. Leads and
  subagents use this path for their own branch.
- `crates/eggui-server/src/main.rs:91, 15414-15431`: a non-bot run whose assembled
  messages exceed 900 KiB fails with `context_too_large` and no truncation.
- `crates/eggui-server/src/bots/compaction.rs:61-70`: compaction iterates bots
  only. No agent-level transcript compaction was found.
- Handoffs are bounded: reports and answers are capped (32 KiB and 16,000
  characters), wake reasons at 2,000 characters.
- Agent memory prompt reads are bounded and now policy-gated (Memory M015–M023
  work); no full sibling or global folder is read unless the folder mode allows
  it.

## 4. Invariants and non-goals

Invariants:

- Memory and conversation isolation between agents is unchanged. A lead still
  reads only its own folder plus the global inheritance its mode allows.
- A subagent's constructed context remains the authority; it does not inherit a
  parent transcript.
- Handoff caps stay; no unbounded report or transcript is introduced.
- Slot budgets, daily budgets, deadlines and metering are unchanged.
- Every agent run remains auditable; summarization does not delete its branch.
- The effective-context measure is the one from Bots M015.

Non-goals:

- Changing the agent hierarchy, kinds, lifetimes or permissions.
- Auto-promoting memory or enabling a new memory write path.
- A new scheduler or a new background process.
- Model-level self-modification.
- Compacting a bot's own conversation (Bots M016).

## 5. Expected changes

**Dispatch.** For a non-root agent, assemble provider messages from
`build_agent_context` plus, for a persistent lead, its rolling summary and a
bounded tail. Do not append the stored branch. For a subagent, use the constructed
context only. Keep the existing preambles (instructions, memory, attachment and
evidence rules) in their current roles.

**Lead summary.** Reuse `conversation_summaries` on the lead's conversation and
branch. Install a summary at wake or task boundaries when the lead's
unsummarized tail crosses a threshold, with the same watermark and drift guard.
The summary must list open commitments, owners, dates, decisions and unresolved
questions. If Bots M016 has landed, use its summary format and archive primitive;
otherwise store the summary only and leave the branch intact.

**Handoff.** Ensure the parent brief carries the latest reports, the open task
items and the commitments from the lead summary, not the raw chain. Keep the
existing report caps. A handoff that cannot fit is rejected at the writer, not
silently truncated.

**Contract and UI.** Expose the agent's effective context measure and summary
state in the existing agent/bot panels. The composer and the agent context panel
use the server measure.

## 6. Ordered work packages

1. **Composed agent history.** Add a provider assembly mode for non-bot agents
   that uses the constructed context and a bounded tail; keep the old path behind
   an explicit internal flag for one release if needed. Tests: a 2 MB agent branch
   sends a prompt under the cap; the constructed context still appears.
2. **Subagent isolation.** Prove a subagent never receives branch history and
   cannot inherit a lead summary. Tests: context bytes and content assertions.
3. **Lead summary.** Install and consume a rolling summary for persistent leads
   at wake/task boundaries. Tests: watermark, drift refusal, commitment lines,
   idempotency, restart.
4. **Handoff completeness.** Parent brief carries latest reports and commitments;
   caps enforced. Tests: a long chain preserves the open items.
5. **Observability.** Effective measure and summary state in the agent panel;
   tests.

## 7. Crash, cancel, error and concurrency semantics

- Summary install is transactional with its watermark; a crash leaves the
  previous summary and no new watermark.
- A lead wake that is cancelled before dispatch writes no summary.
- Two wakes cannot compact the same lead concurrently; reuse the existing wake
  lease or an immediate transaction.
- A summary that fails the drift check is refused; the run continues with the
  previous summary and the bounded tail.
- A run that still exceeds the provider cap fails as today; it must be impossible
  through normal use, and the failure is recorded rather than truncated.

## 8. Migration and compatibility

- No schema in this plan. Existing agent branches remain; they stop being sent.
- If Bots M016 lands first, its `archived_at_ms` and live/all modes apply; if not,
  the summary is installed without archiving and the branch stays live.
- Existing reports and task items are unchanged; the parent brief changes shape
  only additively.

## 9. Tests and verification

Focused:

- Dispatch selection for main/lead/subagent.
- A long lead branch stays under the cap and preserves commitments.
- A subagent context excludes any branch history.
- Summary drift refusal and restart idempotency.
- Handoff caps and parent brief content.

Broad gate set:

```sh
cargo test --offline -p eggui-core -- --test-threads=1
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui -- --test-threads=1
cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings
cargo fmt --all -- --check
npm --prefix web run check
npm --prefix web run build
npm --prefix web run test
```

Browser evidence: an agent panel shows the effective measure and the summary
state; a long fixture chain completes without `context_too_large`.

## 10. Docs

Update `architecture/agents.md` (composed agent context, lead summary, handoff)
and the autonomy/bots roadmaps. Record the divergence if subagent conversations
turn out to be ephemeral and need no summary.

## 11. Acceptance

1. A lead branch of at least 2 MB produces a provider prompt under the cap and
   does not fail with `context_too_large`.
2. A subagent run contains no stored branch history and no sibling or parent
   transcript.
3. A long lead chain preserves open commitments across at least three handoffs.
4. Summary install, drift refusal and restart are idempotent.
5. The full gate set passes.

## 12. Stop conditions

- If a lead cannot be given a bounded summary without losing a commitment it
  must keep, stop and redesign the summary; do not truncate commitments.
- If dispatch cannot distinguish main/lead/subagent reliably, stop.
- If the change breaks memory isolation or budget accounting, stop.
- If Bots M015 is not closed, do not start.

## 13. Closure evidence and handoff

Closure record at `plans/closure/bots/017-status.md` with the dispatch matrix, the
provider byte measurements, the long-chain fixture, the summary examples and the
isolation tests. Handoff: a future milestone may unify bot and lead summaries; do
not add a second summary format.
