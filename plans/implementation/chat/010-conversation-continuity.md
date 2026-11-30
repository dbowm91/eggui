# Chat M010 — Conversation continuity for ordinary chats

Status: **closed**; see the [closure record](../../closure/chat/010-status.md).
Bots M016 and [ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md)
are accepted/implemented in the same pass. No schema. Repository baseline
`4451755`, schema 54.
Source roadmap: [chat-roadmap](../../subsystems/chat-roadmap.md).
Applicable decisions: [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md),
[ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md).
Related: [Chat M002](002-rich-chat-branching-and-composer.md),
[Bots M016](../bots/016-closed-prefix-compaction.md).
Research: [2026-11-29 endless context and background dreams](../../research/2026-11-29-endless-context-and-background-dreams.md).
Primary class: capability.

## 1. Objective

Let an ordinary conversation continue past the stored-byte wall without losing
its earlier commitments. When a branch crosses the effective-context threshold,
install a summary, archive the covered prefix, and send the summary plus the live
tail instead of the whole branch. The owner can inspect the archived transcript;
nothing is deleted.

## 2. Readiness and dependencies

HARD: Bots M016 closed (its live/all read modes, archive primitive and summary
contract); ADR-0032 accepted.

INTERFACE: `branch_messages_for_provider`; `conversation_summaries`; the message
FTS; the client contract for the effective measure.

SOFT: none.

OPERATIONAL: browser evidence needs a conversation of at least 2 MB, built with
the test-fixtures server or a seeded database.

## 3. Inspected current-state evidence

- `crates/eggui-server/src/main.rs:7499-7627`: ordinary provider assembly appends
  every stored user/assistant message. There is no summary substitution.
- `main.rs:91, 15414-15431`: a non-bot run whose assembled messages exceed 900 KiB
  fails with `context_too_large`; there is no truncation and no compaction.
- `web/src/lib/app-state.svelte.ts:726-748`: the client computes `contextBytes`
  from stored user/assistant text against a fixed 900 KiB and warns at 230,400
  "tokens". The warning does not disable send; the server failure does.
- `crates/eggui-server/src/memory_worker.rs:688-710, 852-900`: a per-branch
  summary with a watermark can already be written by the memory worker, but
  ordinary assembly does not consume it.
- `crates/eggui-server/src/bots/compaction.rs`: compaction is bot-only and
  deterministic; ordinary conversations have no compaction pass.
- No normal-branch summary or compact route exists.

## 4. Invariants and non-goals

Invariants:

- No message is deleted or rewritten; the archived prefix is retained,
  exportable and searchable.
- The provider prompt stays bounded; the summary plus tail replaces the prefix.
- The summary is derived from the owner's own conversation; it is presented as a
  labeled summary, not as an owner message.
- Editing or retrying an archived message is refused with a clear explanation,
  or operates on a new branch; it never silently unarchives.
- The branch and its alternatives remain intact; this plan does not collapse
  branches.
- An owner can always open the archived transcript.

Non-goals:

- A model-generated summary by default. Ordinary chats use the deterministic
  digest so a summary never spends owner tokens without consent. A model-assisted
  upgrade can be a later explicit action.
- Per-model context windows.
- Cross-device or cloud sync.
- Changing bot behavior (Bots M015–M017).

## 5. Expected changes

**Assembly.** When a branch has an installed summary watermark, build the
provider list as: preamble, a system message carrying the summary (marked as a
summary of earlier turns), then the live messages after the watermark. Without a
summary, behavior is unchanged.

**Compaction.** Generalize the bot compaction pass to ordinary conversations at
the maintenance cadence: threshold on the effective measure or the existing
message/byte thresholds; build the deterministic digest; install the summary and
archive the prefix through Bots M016's transactional API. No model call. A
refusal leaves the branch live and records the refusal.

**Client contract.** Expose the effective measure and the summary/archive state
for the conversation (reusing Bots M015/M016 fields). The composer uses the
server measure instead of stored bytes and no longer shows the 230,400 warning.
When a summary is installed, the chat shows "N earlier turns summarized".

**UI.** A summarized-prefix marker with a read-only archived transcript and
search. The Context panel shows summary version, watermark, archived count and
the effective measure.

**Editing.** Editing or regenerating from an archived message is refused with a
message that points to the archived transcript. The owner can start a new branch
from the current tail if they want to continue differently.

## 6. Ordered work packages

1. **Summary-aware assembly.** Consume an installed summary plus the live tail;
   tests: provider bytes drop after an archive, a post-watermark message still
   reaches the prompt, and a branch without a summary is byte-identical to today.
2. **Ordinary compaction pass.** Generalize the bot pass, deterministic only;
   tests: threshold, idempotency, drift refusal, crash safety.
3. **Contract and composer.** Effective measure and archive state; composer
   warning removal; tests.
4. **UI.** Summarized marker, archived transcript, search, edit refusal; tests
   and browser evidence.
5. **Docs and export.** Record the local-only archive distinction (same limit as
   Bots M016) and update the architecture.

## 7. Crash, cancel, error and concurrency semantics

- Summary install and archive are one transaction (Bots M016). A crash leaves
  neither.
- A run that starts while compaction is installing reads the previous summary or
  the new one, never a half state.
- A cancelled run does not alter the summary.
- A drift refusal leaves the previous summary and the full branch.
- Two compaction passes cannot run on the same branch concurrently.

## 8. Migration and compatibility

- No schema in this plan; it depends on Bots M016's `archived_at_ms`.
- Existing conversations have no summary; they keep full-history assembly until
  the first qualifying pass.
- The first pass may archive a large prefix; it is one transaction, not a rewrite.
- Export includes every message; the archived distinction is local, as in Bots
  M016.
- A client that does not know the new fields keeps working; it does not get the
  corrected measure.

## 9. Tests and verification

Focused:

- Assembly with and without a summary; watermark boundaries.
- Ordinary compaction threshold, refusal, idempotency.
- Composer measure and no-warning behavior.
- Archived transcript, search, edit refusal.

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
cd web && PATH=/opt/homebrew/opt/node@22/bin:$PATH npx playwright test e2e/bots.spec.ts
```

Browser evidence: a 2 MB conversation keeps sending, shows the summarized
marker, opens the archived transcript, and never displays the 230,400 warning.

## 10. Docs

`architecture/memory.md` and `architecture/agents.md` (or a new context section)
record ordinary-chat continuity, the deterministic summary rule and the archive
limit. Update the chat roadmap and the research note's plan list.

## 11. Acceptance

1. A conversation with at least 2 MB of stored text sends a bounded prompt and
   does not fail with `context_too_large`.
2. The provider prompt carries the summary plus the live tail; no archived
   message is sent.
3. The archived transcript is inspectable, searchable and exportable; editing an
   archived message is refused without data loss.
4. Compaction is deterministic, idempotent across restart and never spends owner
   tokens.
5. The full gate set and the browser evidence pass.

## 12. Stop conditions

- If summary-aware assembly changes the provider bytes of a conversation that has
  no summary, stop.
- If archiving cannot be atomic with the summary, stop.
- If an archived edit can silently unarchive, stop.
- If Bots M016 is not closed, do not start.

## 13. Closure evidence and handoff

Closure record at `plans/closure/chat/010-status.md` with before/after provider
bytes, the load measurements, the summary examples, the refusal and restart
evidence, and the export limit. Handoff: a later plan may add an explicit
model-assisted summary action for ordinary chats; it must remain opt-in and
metered.
