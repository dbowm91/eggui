# Chat M010 — closure record

Status: **closed.**

Implementation commit `e287668` on branch
`feat/reconcile-agent-web-memory-20261122`. No schema of its own; it consumes Bots M016's `archived_at_ms`.

Plan: [Chat M010](../../implementation/chat/010-conversation-continuity.md).

## Implementation scope

- `branch_messages_for_provider` consumes an installed summary as one labeled
  system message and sends only the live messages after the watermark. Without a
  summary the assembled bytes are unchanged.
- Ordinary, lead and subagent conversations compact on the existing maintenance
  cadence. `branches_needing_compaction` selects only branches whose live tail
  crossed the byte or message threshold, so the pass never loads every
  transcript. The pass is deterministic and spends no owner tokens.
- Summary install plus prefix archive is one transaction (Bots M016). A refused
  summary leaves the branch live and records the refusal.
- Archived messages are not deleted: the chat shows a `N earlier turns summarized`
  marker and a read-only transcript, FTS keeps them searchable and export keeps
  them, and editing or regenerating one is refused.
- The composer uses the server measure and no longer shows the 230,400-token
  warning or blocks a send.

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | A ≥2 MB conversation sends a bounded prompt and does not fail with context_too_large | `tests::a_compacted_ordinary_conversation_assembles_a_bounded_prompt`: 2.7 MB stored, summary installed, assembled prompt under the 900 KiB guard |
| 2 | The prompt carries the summary plus the live tail; no archived row is sent | Same test: at most 8 full bodies and fewer than 20 messages |
| 3 | The archived transcript is inspectable, searchable and exportable; editing is refused | `bots::compaction::tests::archived_messages_stay_exportable_and_searchable_but_not_live`; archived-transcript route test; `edit_message` / `regenerate_message` guards |
| 4 | Compaction is deterministic, idempotent across restart and spends no owner tokens | M016 compaction tests; no provider call in the pass |
| 5 | Full gate set and browser evidence | Gates below |

## Gates

The same gate set as Bots M015: core 23, store 298, server 936 passed with 5
ignored, Clippy clean, rustfmt clean, web check/build/test green, and the browser
gate (17 passed in 3.9 min; `bots.spec.ts` includes the ordinary-chat and context
surface cases).

## Known limits

- The deterministic digest is the only ordinary-chat summary. A model-assisted
  summary remains an explicit future action, opt-in and metered.
- The exported archived distinction is local (M016's limit).
- The pass runs on the five-minute maintenance cadence, so a single message that
  alone exceeds 900 KiB still fails the non-bot guard. That is a pathological
  single turn, not accumulated history. Follow-up: the admission bound and the
  over-cap preflight are owned by [Bots M018](../../implementation/bots/018-visible-archive-boundary-and-admission.md);
  see [the remediation note](../../research/2026-11-30-known-limit-remediation.md).

## Recommendation

`closed`.