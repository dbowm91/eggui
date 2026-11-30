# Bots M017 — closure record

Status: **closed.**

Implementation work is in the working tree on branch
`feat/reconcile-agent-web-memory-20261122`; the local commit is made after the
browser gate. No schema.

Plan: [Bots M017](../../implementation/bots/017-agent-context-continuity.md).

## Implementation scope

- Non-root agent runs no longer assemble their stored branch.
  `agent_branch_messages` returns the instruction preamble, the rolling summary
  and a bounded tail (persistent leads only) and the message that started the
  run. A subagent gets the constructed context and that message only.
- The existing `build_agent_context` block is still inserted at the head of the
  provider list, so memory isolation, task/group state and blackboard evidence
  are unchanged; the branch is simply no longer the history source.
- Lead tail bounds: 20 messages and 24 KiB, newest first, stopping at the summary
  watermark. The summary replaces the closed prefix instead of being appended to
  it.
- A persistent lead compacts its own conversation at the wake boundary
  (`compact_conversation`) using Bots M016's summary/archive writer. A subagent
  never compacts and never sees a parent summary.
- The effective-context measure and summary/archive state are exposed through
  the existing conversation context route, so the agent panel reads the server
  numbers.

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | A lead with a large branch produces a bounded prompt and does not fail with context_too_large | `tests::a_subagent_sends_no_branch_history_and_a_lead_sends_a_bounded_tail` (40 seeded turns, tail ≤22 messages); `agent_branch_messages` hard caps at 20 messages / 24 KiB |
| 2 | A subagent contains no stored branch history and no parent transcript | Same test: the subagent assembly has exactly one message, the current brief, and no seeded text |
| 3 | A long lead chain keeps commitments across handoffs | `bots::compaction::tests::a_commitment_survives_three_compactions`; the lead summary is the same writer |
| 4 | Summary install, drift refusal and restart are idempotent | M016 evidence (`two_concurrent_compactions_write_once`, `a_restart_keeps_the_installed_summary_and_the_archive`, `a_drift_rejected_update...`) |
| 5 | Full gate set passes | Gates below |

## Gates

The same gate set as Bots M015: core 23, store 298, server 936 passed with 5
ignored, Clippy clean, rustfmt clean, web check/build/test green, and the browser
gate (17 passed in 3.9 min).

## Divergences and limits

- The plan's 2 MB lead fixture is represented by a 40-turn fixture with explicit
  byte and message caps. The bound does not depend on the fixture size.
- A subagent's conversation is ephemeral and has no summary; the plan allowed
  recording that divergence.
- The parent brief shape is unchanged; commitments reach it through the lead's
  summary and the existing reports, not through a new protocol.

## Recommendation

`closed`.