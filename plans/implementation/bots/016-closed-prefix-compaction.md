# Bots M016 — Closed-prefix compaction and commitment-preserving summaries

Status: **closed**; see the [closure record](../../closure/bots/016-status.md).
[ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md)
is accepted (2026-11-29). Additive schema 56. Repository baseline `4451755`, schema 54.
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
Applicable decisions: [ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md),
[ADR-0028](../../adrs/ADR-0028-portable-export-format-8.md) (export compatibility),
[ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md).
Related: [Bots M004](004-bot-memory-context-and-dreaming.md),
[Bots M012](012-continuity-durability-and-wake-recall.md).
Research: [2026-11-29 endless context and background dreams](../../research/2026-11-29-endless-context-and-background-dreams.md).
Primary class: capability.

## 1. Objective

Bound what a bot conversation costs to load, display and count without deleting
anything. When compaction installs a summary, the messages it covers become an
archived prefix: retained for audit, export and search, but excluded from
ordinary branch loads, the chat timeline and effective-context accounting. The
summary that replaces them carries open commitments, not only a line digest.

## 2. Readiness and dependencies

HARD: ADR-0032 accepted; Bots M015 closed (the background branch and the
effective-context measure are its prerequisites).

INTERFACE: `conversation_summaries` and the drift guard; `get_conversation_branch`
and the provider assembly; portable export; the message FTS.

SOFT: Bots M017 may consume the archived-prefix contract; it does not block this
plan.

OPERATIONAL: browser evidence needs a branch of at least several megabytes, built
with the test-fixtures route or a seeded database.

## 3. Inspected current-state evidence

- `crates/eggui-server/src/bots/compaction.rs:14-18`: threshold is more than 200
  messages or 96 KiB since the installed watermark. `:61-70`: only active bots.
- `:22-26, 136-186`: the replacement is a deterministic digest, carries at most
  2 KiB of the previous summary, and is capped at 4 KiB. It never pretends to be
  a model summary and never deletes or rewrites a message.
- `:79-118`: the summary is installed through `apply_conversation_summary` with a
  `through_message_id` watermark and the store's drift guard.
- Bot composition consumes the summary plus a bounded tail
  (`crates/eggui-server/src/bots/context.rs:336-363, 413-425`). Ordinary history
  assembly does not use the summary (`crates/eggui-server/src/main.rs:7499-7627`).
- `get_conversation_branch` loads every message of the branch; the chat renders
  the branch and the composer counts stored text.
- Live data: conversation `8b14f656` has 1,904,598 bytes in 349 messages; summary
  version 18 is 789 B with watermark `64a7683f`. The summary has no effect on the
  stored size or the load.
- `conversation_summaries` schema: `(conversation_id, branch_id, through_message_id,
  summary, version, updated_at_ms, previous_summary, previous_updated_at_ms,
  rejected_updates)`.

## 4. Invariants and non-goals

Invariants:

- No message is deleted or rewritten. Archiving is a local visibility state.
- Archived messages remain exportable, searchable and inspectable by the owner.
- The summary watermark and the archived prefix agree: a message at or before
  `through_message_id` is archived; a later one is not.
- The drift guard still refuses a summary that drops distinctive tokens; a
  refusal leaves the prefix unarchived.
- The provider prompt stays bounded; this plan does not raise a cap.
- Compaction is idempotent and safe to retry after a crash.

Non-goals:

- Deleting data, vacuuming the branch, or replacing the message table.
- Changing ordinary human conversations (Chat M010).
- Changing the wake lease or the dream cadence.
- A per-model context window.
- Cross-device sync.

## 5. Expected changes

**Schema 56 (additive).** `messages.archived_at_ms INTEGER` and
`CREATE INDEX messages_branch_live ON messages(conversation_id, branch_id,
archived_at_ms)`. Existing rows are null (live). No backfill.

**Store.** Add `archive_branch_through(conversation_id, branch_id,
through_message_id, now)` that sets `archived_at_ms` for every live message up to
the watermark, in the same transaction as the summary update. Extend the branch
read API with an explicit mode: `live` (default for chat and provider assembly)
and `all` (export, history search, the archived transcript view). The default
must be live so a caller cannot accidentally load the prefix.

**Compaction.** Trigger when the unsummarized tail exceeds the effective-context
target or the existing message/byte thresholds, whichever comes first. Build a
summary with two parts: the deterministic digest (always, as fallback) and, for
bot conversations, a bounded model-assisted handoff generated with the bot's own
connection. The model input is the previous summary plus the closed segment,
truncated to a fixed budget; the output is capped at 4 KiB and validated for
distinctive tokens before install. A model failure or a drift refusal leaves the
prefix live and records the refusal.

**Provider assembly.** `branch_messages_for_provider` and the bot composition read
`live` only. The summary is already part of bot composition; ordinary assembly is
unchanged by this plan.

**Web.** The chat shows "N earlier turns summarized" at the top of a branch with
an archived prefix, with a read-only transcript view and search that includes
archived rows. The Context panel shows summary version, watermark, archived
count and the effective measure from Bots M015.

**Export.** Portable export includes every message, archived or not, without a
new flag; the archived distinction is local in M016. A future export format may
carry it. Record this as a known limit.

## 6. Ordered work packages

1. **Schema and store.** Migration 56, `archive_branch_through`, the two read
   modes, and index tests. Prove that a live-only read excludes exactly the
   prefix and that an all-read returns every row.
2. **Bounded loaders.** Switch the chat, provider assembly and accounting to live;
   keep export and history search on all. Tests: provider bytes drop after an
   archive; a message after the watermark still reaches the prompt.
3. **Compaction v2.** New trigger, deterministic digest plus bounded model
   handoff, distinctive-token validation, archive in the same transaction.
   Tests: idempotency, drift refusal leaves the prefix live, a model failure falls
   back, a crash between summary and archive is impossible.
4. **UI.** Summarized-prefix marker, archived transcript, search inclusion and
   the Context panel state. Tests: component and browser.
5. **Docs and export.** Record the local-only distinction, update the
   architecture and the export known-limited section.

## 7. Crash, cancel, error and concurrency semantics

- Summary install and prefix archive commit atomically; a crash leaves neither.
- A concurrent compaction pass loses the in-process lock and exits without
  writing.
- A refusal from the drift guard or the token check writes no archive and keeps
  the previous summary.
- A model summary that exceeds the cap or fails validation falls back to the
  deterministic digest; it never blocks the pass.
- The archived transcript is read-only; editing an archived message is refused
  with a clear error rather than unarchiving silently.

## 8. Migration and compatibility

- Migration 56 is additive; every existing message is live, so an existing
  database behaves as before until the next qualifying compaction.
- The first pass after migration may archive a large prefix; it is one
  transaction and is bounded by the existing bank of messages, not by a rewrite.
- Old clients that request the branch receive the live view; they lose the
  archived prefix from the timeline, which is the intended change.
- Portable export is unchanged and complete. A round trip makes archived
  messages live again; this is the recorded limit of M016.

## 9. Tests and verification

Focused:

- Migration and index presence; live/all reads; archive idempotency.
- Provider assembly excludes archived rows and still includes the tail.
- Summary install plus archive atomicity, drift refusal, model fallback.
- Archived transcript rendering, search inclusion, edit refusal.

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
cd web && PATH=/opt/homebrew/opt/node@22/bin:$PATH npx playwright test e2e/bots.spec.ts e2e/bot-memory-line.spec.ts
```

Browser evidence: a multi-megabyte bot branch displays the summarized marker, the
chat stays responsive, the archived transcript opens read-only, and the context
panel shows the watermark and archived count.

## 10. Docs

`architecture/bots.md` and `architecture/memory.md` gain the closed-prefix rule,
the summary contract and the export limit. The research note's option table is the
source.

## 11. Acceptance

1. A bot branch of at least 5 MB loads only its live tail; the archived prefix is
   excluded from the chat, provider assembly and accounting.
2. The installed summary carries the deterministic digest and a bounded
   commitment-oriented handoff; a drift refusal leaves the prefix live.
3. Archived messages remain searchable and exportable; editing one is refused
   without data loss.
4. Compaction is idempotent across a retry and a restart.
5. The full gate set and the browser evidence pass.

## 12. Stop conditions

- If archiving cannot be atomic with the summary, stop; a summary that covers
  unarchived messages leaves the branch unbounded.
- If the live/all mode cannot be made explicit without touching every caller,
  stop and re-scope; an implicit default that hides data is not acceptable.
- If the model handoff cannot be validated for distinctive tokens, do not ship
  it; keep the deterministic digest and record the deferral.
- If export loses messages, stop.

## 13. Closure evidence and handoff

Closure record at `plans/closure/bots/016-status.md` with the migration, the
before/after load and byte measurements, the summary examples, the refusal and
fallback evidence, and the export limit. Handoff: Chat M010 reuses the live/all
read modes and the summary contract for ordinary conversations; Bots M017 may
reuse the summary for lead handoffs.
