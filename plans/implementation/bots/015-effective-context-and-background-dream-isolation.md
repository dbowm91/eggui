# Bots M015 — Effective context, background wake transcripts and dream failure policy

Status: **closed**; see the [closure record](../../closure/bots/015-status.md).
[ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md)
is accepted (2026-11-29). Additive schema 55. Repository baseline `4451755`, schema 54.
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
Applicable decisions: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md),
[ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md),
[ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md).
Research: [2026-11-29 endless context and background dreams](../../research/2026-11-29-endless-context-and-background-dreams.md).
Primary class: corrective.

## 1. Objective

Make the owner-visible context measure match what a bot turn actually sends, move
wake and dream turns out of the owner's chat branch, and stop failed dreams from
retrying every five minutes and writing another brief. A bot conversation must
never show a false "over budget" warning, and a completed dream must never append
a visible answer to the owner's window.

## 2. Readiness and dependencies

HARD: ADR-0032 accepted. Do not start before acceptance; the storage and
accounting decisions it records are the ones this plan implements.

INTERFACE: the generated client contract from Client API M002 (ADR-0029); the bot
context composition in `crates/eggui-server/src/bots/context.rs`; the bot wake
queue and maintenance pass (Bots M003/M009); the dream triggers (Bots M009/M014).

SOFT: none. Bots M014 (continuity drift guard) is independent.

OPERATIONAL: the browser gate needs the test-fixtures server build and a clean
e2e data directory.

## 3. Inspected current-state evidence

- `web/src/lib/app-state.svelte.ts:726-748`: `contextBytes` JSON-serializes stored
  user and assistant messages and counts UTF-8 bytes; `contextLimitBytes` is
  `900 * 1024`; `contextTokenLimit` is `ceil(bytes / 4)` = 230,400. Hidden wake
  briefs are included.
- `web/src/lib/components/chat/Composer.svelte:334-336` shows the warning; the
  send button uses `app.canSend` (`:511`), which does not consult context.
- `crates/eggui-server/src/main.rs:91`: `MAX_CHAT_CONTEXT_BYTES = 900 * 1024`;
  `main.rs:15414-15431` applies it only when `bot.is_none()`, failing the run with
  `context_too_large`. Bot turns are skipped because their prompt is composed.
- `main.rs:7408-7495`: `bot_owner_messages_for_provider` composes the summary, the
  bounded tail, continuity and memory; it never sends the stored branch.
  `bots/context.rs:22-24, 134-135`: 68 KiB wake and 96 KiB chat caps.
- `web/src/lib/wake-brief.ts:21-33`: wake briefs are hidden in the chat by the
  `[bot-wake-brief]` marker; they are still stored and still counted.
- `crates/eggui-server/src/bots/dream.rs:112-120`: "A dream that actually ran and
  failed is still retried, because its trigger stays true until a dream completes."
  Only a completed dream advances `last_dream_at_ms`.
- Live data at schema 54: conversation `8b14f656` has 349 messages, 1,904,598
  bytes, 2 owner turns and 341 wake briefs. 344 dream wakes: 338 failed with
  `invalid_connection` at a five-minute cadence, 6 completed. The newest completed
  dream added 2 messages (brief plus visible answer). Summary version 18 is 789 B.

## 4. Invariants and non-goals

Invariants:

- No owner message is deleted or rewritten. The stored branch is unchanged by
  this plan.
- A bot owner turn keeps its composed prompt; its provider context stays bounded
  by the existing 96 KiB profile.
- The server remains the authority for any hard limit. The client never blocks a
  send on a heuristic.
- A wake or dream outcome remains visible somewhere the owner can reach; moving
  it out of the chat is not hiding it.
- The wake lease, one-open-wake rule, daily wake cap and budget accounting are
  unchanged.
- A dream that cannot start writes no transcript message and spends no wake.

Non-goals:

- Archiving or deleting messages (Bots M016).
- Model-assisted summaries (Bots M016).
- Ordinary-conversation continuity (Chat M010).
- Agent-level composition (Bots M017).
- A model context-window table.
- Changing dream memory proposals or the continuity note.

## 5. Expected changes

**Contract.** Extend the bot conversation/context DTO with an effective-context
measure: the composed bytes for this bot and the cap that applies
(`composed_bytes`, `composed_cap_bytes`, and `measure: "composed"`). Reuse the
existing `GET /api/v1/bots/{id}/context-preview` computation or persist the last
composed size on the conversation; do not invent a second composition. Regenerate
the schema and the TypeScript types.

**Server.** Store and expose the composed size used by the last bot turn. Wake and
dream runs target a dedicated background branch of the bot conversation instead
of the owner's selected branch; the chat loads only the selected branch. The
background branch is created idempotently per conversation. Dream scheduling gains
durable failure state and backoff.

**Store (schema 55, additive).** `bots.dream_consecutive_failures INTEGER NOT NULL
DEFAULT 0`, `bots.dream_paused_until_ms INTEGER`, `bots.dream_notice_at_ms
INTEGER`, with a check that the counter is non-negative. No backfill is needed.

**Web.** `contextBytes` excludes hidden wake briefs as an interim rule and, for a
bot conversation, the composer uses the composed measure instead of stored bytes.
The warning reads as an effective-context notice and never blocks. The Context
panel shows the measure, the cap and the last compaction state.

**Dream policy.** Backoff after consecutive failed dreams: 5 m, 15 m, 1 h, 6 h,
then 24 h. After five consecutive failures, pause dreams and write one owner
notice; resume when the model binding becomes valid or the owner clears the
failure state through the existing bot settings surface. A dream whose run cannot
start (invalid connection, no binding, no allowance) enqueues nothing and writes
nothing.

## 6. Ordered work packages

1. **Contract and composed measure.** Add the effective-context fields to the bot
   context DTO; persist or expose the composed size; regenerate types. Tests:
   DTO shape and a bot conversation returning the composed measure.
2. **Composer correctness.** Exclude wake briefs from the interim count; use the
   composed measure for bot conversations; remove the blocking-looking warning;
   unit tests for both measure paths; browser check that a large branch sends.
3. **Background branch.** Add the background branch, route wake and dream writes
   to it, keep the chat loader on the selected branch, and show background
   activity in the existing wake/proposal surface. Tests: a dream adds no message
   to the owner branch; the brief and answer exist on the background branch; the
   bot context still composes.
4. **Dream failure state and backoff.** Schema 55; update the counter and pause in
   the same transaction that settles the wake; no brief on a non-started run; one
   notice. Tests: invalid connection produces the 5 m/15 m/1 h schedule, a pause
   after five, and no transcript growth.
5. **Observability.** Show the background branch's last dream, the failure counter
   and the pause state in the bot panels. Tests: DTO and component.

## 7. Crash, cancel, error and concurrency semantics

- The dream failure counter and `last_dream_at_ms` update in the wake settlement
  transaction. A crash before commit leaves the attempt unrecorded; the wake lease
  prevents a duplicate settle.
- The background branch creation is `INSERT OR IGNORE` by a deterministic id, so
  two maintenance passes cannot create two branches.
- A cancelled dream leaves the counter unchanged only if it never started; a
  started-then-cancelled run counts as a failure attempt for backoff and writes no
  new chat message.
- The one-notice rule is guarded by `dream_notice_at_ms` and the existing
  notification dedupe.
- A model-binding change clears the pause on the next maintenance pass; it does
  not resurrect a failed wake row.

## 8. Migration and compatibility

- Schema 55 is additive with defaults; an existing database opens and behaves as
  before until a dream fails.
- Existing wake briefs and dream answers remain in their current branch. The
  chat already hides briefs; historical dream answers stay visible until Bots
  M016 archives the prefix. This is recorded as a known limit, not rewritten.
- The client contract adds fields; an older client keeps working against the
  server, but it does not get the corrected measure.
- Portable export is unchanged by this plan; the background branch is exported as
  a normal branch.

## 9. Tests and verification

Focused:

- Store: migration 55 applies, defaults are zero/null, counter checks hold.
- Store/server: backoff schedule, pause after five, one notice, no brief on a
  non-started run, background branch idempotency.
- Web: wake briefs excluded from the interim count; bot conversations use the
  composed measure; no warning blocks send.

Broad (the repository gate set):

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

Browser evidence: a bot conversation whose stored branch exceeds 1.9 MB shows an
effective context under 100 KiB and sends; a seeded dream leaves the chat
timeline unchanged and appears in the background surface; an invalid connection
produces the backoff sequence.

## 10. Docs

Update `architecture/bots.md` (background transcript, effective context, dream
failure policy), `architecture/memory.md` if compaction wording changes, and the
research note's evidence if the live numbers move.

## 11. Acceptance

1. A bot branch of at least 1.9 MB shows an effective measure at or below its
   96 KiB composed cap and produces no context warning; a turn sends.
2. A completed dream adds no message to the owner's chat branch; its brief and
   answer are reachable in the background surface.
3. An invalid connection produces at most five attempts on the 5 m/15 m/1 h/6 h
   schedule, then a pause and exactly one notice; no transcript message is written
   by a dream that could not start.
4. The wake lease, one-open-wake rule, daily cap and budget accounting tests stay
   green.
5. Core, store, server, Clippy, rustfmt, web check/build/test and the two browser
   specs pass.

## 12. Stop conditions

- If the composed measure cannot be produced without a second context build per
  turn, stop and record the cost; do not approximate it with stored bytes.
- If routing wakes to a background branch breaks the bot context composition, the
  summary watermark or the wake lease, stop and re-scope.
- If ADR-0032 is not accepted, do not start.
- If the backoff state cannot be written in the wake settlement transaction, stop;
  a best-effort counter is not acceptable.

## 13. Closure evidence and handoff

Closure record at `plans/closure/bots/015-status.md` with the migration number,
the requirement-to-evidence matrix, the commands and results, the browser
evidence, the live-data before/after numbers, and the known limit that historical
dream answers remain in old branches until Bots M016. Handoff: Bots M016 owns
prefix archiving and the commitment-preserving summary; Chat M010 reuses the
effective measure for ordinary conversations.
