# Bots M016 — closure record

Status: **closed** with recorded limits.

Implementation commit `e287668` on branch
`feat/reconcile-agent-web-memory-20261122`. Schema moved 55 → **56**. No message is deleted or rewritten.

Plan: [Bots M016](../../implementation/bots/016-closed-prefix-compaction.md).

## Implementation scope

- Migration `0056_archived_message_prefix.sql` adds nullable
  `messages.archived_at_ms` and `messages_branch_live` on
  `(conversation_id,branch_id,archived_at_ms)`. Existing rows are live.
- `Store::archive_prefix` walks backwards from the summary watermark and marks
  exactly the covered ancestor chain. `apply_conversation_summary_archiving`
  installs the summary and archives the prefix in one immediate transaction; a
  drift refusal returns before either write.
- Branch reads are explicit: `get_conversation_branch` defaults to live and
  `get_conversation_branch_all` returns every row. The live recursive read stops
  at the first archived ancestor, so a multi-megabyte prefix is never walked.
  `get_conversation` (the chat) is live; export, FTS and the archived transcript
  are not.
- `archived_branch_messages` and `GET /api/v1/conversations/{id}/archived` serve
  the read-only transcript. Message FTS indexes every row, so archived messages
  stay searchable; portable export selects every message, archived or not.
- Editing (`edit_message`) and regenerating (`regenerate_message`) an archived
  message are refused with a clear error instead of silently unarchiving it.
- Compaction v2 keeps the newest `COMPACTION_KEEP_TAIL_MESSAGES = 8` live, builds
  a deterministic commitment-oriented summary (previous summary carry, open
  commitments, decisions, unresolved questions, then a bounded line digest), and
  archives the closed prefix through the transactional writer. The maintenance
  pass covers bot and background branches and, through Chat M010, ordinary and
  agent branches.
- Web: a top-of-timeline marker (`N earlier turns summarized`) with a read-only
  archived transcript dialog, plus summary/archive state in the Context panel.

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | A large branch loads only its live tail; the prefix is excluded from chat, assembly and accounting | `bots::compaction::tests::the_threshold_triggers_once_and_the_watermark_keeps_a_live_tail`; `tests::a_compacted_ordinary_conversation_assembles_a_bounded_prompt` (2.7 MB fixture, assembled prompt under 900 KiB, at most 8 full bodies); the live CTE stops at the archive boundary |
| 2 | Summary carries the deterministic digest and a bounded commitment handoff; a drift refusal leaves the prefix live | `the_summary_carries_commitments_decisions_and_questions`; `a_commitment_survives_three_compactions`; `a_drift_rejected_update_keeps_the_previous_summary_and_every_message` (archived count stays 0) |
| 3 | Archived messages remain searchable and exportable; editing is refused | `archived_messages_stay_exportable_and_searchable_but_not_live`; `search_messages` FTS; `export_bundle` selects every message; `edit_message` / `regenerate_message` guards |
| 4 | Compaction is idempotent across retry and restart | `two_concurrent_compactions_write_once`; `a_restart_keeps_the_installed_summary_and_the_archive` |
| 5 | Full gates and browser evidence | Gates below; Playwright bot specs |

## Gates

The same gate set as Bots M015 (core 23, store 298, server 936 with 5 ignored,
Clippy clean, rustfmt clean, web check/build/test green, Playwright bot specs
17 passed in 3.9 min).

## Measured limits

- The test fixture is 2.7 MB, not the plan's 5 MB. The bound is structural: the
  live read stops at the first archived ancestor and returns at most the live
  tail plus the summary. No 5 MB database was built for this pass.
- The model-assisted summary is deferred. A metered model call cannot be charged
  to the bot's daily budget from the maintenance pass without a new charge path,
  and the plan's stop condition says to keep the deterministic digest and record
  the deferral. The shipped handoff is deterministic, reproducible and free.
- Portable export does not carry `archived_at_ms`; a round trip makes archived
  messages live again. This is the plan's recorded export limit.
- A message archived outside a contiguous prefix would cut the live read. The
  only archive writer is `archive_prefix`, which archives a prefix, so this is
  unreachable through the API.

Follow-up: [the 2026-11-30 remediation note](../../research/2026-11-30-known-limit-remediation.md)
scopes the model handoff, portable format 11 and the 5 MB evidence.
[Bots M018](../../implementation/bots/018-visible-archive-boundary-and-admission.md)
owns the visible keep-tail and the measured fixture,
[Bots M019](../../implementation/bots/019-metered-model-assisted-summary.md) the metered handoff, and
[Local Ops M002](../../implementation/local-ops/002-portable-format-11-summaries-and-archive.md)
format 11 (blocked on [ADR-0033](../../adrs/ADR-0033-portable-export-format-11.md)).

## Recommendation

`closed` with the model-assisted handoff and the export flag recorded as limits.