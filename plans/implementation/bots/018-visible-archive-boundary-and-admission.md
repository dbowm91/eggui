# Bots M018 — Visible archive boundary and message admission corrections

Status: **closed**; see the [closure record](../../closure/bots/018-status.md).
No schema. Repository baseline `546f1d4`, schema 56.
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
Applicable decisions: [ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md)
(accepted), [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md)
(additive contract changes only).
Research: [2026-11-30 known-limit remediation](../../research/2026-11-30-known-limit-remediation.md).
Primary class: corrective.

## 1. Objective

Close the two ways a bounded-context conversation can still lose its visible
history or block: a compaction keep-tail that counts hidden wake briefs, and a
single stored message that is larger than the assembly budget. After this plan:

- the newest visible owner/assistant turns stay live, and hidden wake briefs
  never consume the keep-tail;
- a new owner message is refused at admission with a typed error when it is too
  large to ever be sent, instead of being stored and blocking the branch;
- an ordinary or agent run whose inherited live tail still exceeds the cap
  closes that tail before its own pending message once and continues, without
  rewriting or deleting anything;
- the 5 MB live-tail bound has measured evidence, not only a structural
  argument.

## 2. Readiness and dependencies

HARD: Bots M015 and M016 closed (the effective measure, the background branch,
the archive writer and the live/all reads); Chat M010 closed (summary-aware
assembly). ADR-0032 accepted.

INTERFACE: `ConversationContext` and the conversation context route (Bots M015);
`compact_branch`, `archive_prefix` and `apply_conversation_summary_archiving`
(Bots M016); the send and edit routes; the generated client contract.

SOFT: none.

OPERATIONAL: the browser gate needs the test-fixtures server build and a clean
e2e data directory. The 5 MB fixture is opt-in if it pushes the normal suite
over its time budget.

ADR: no new ADR. The route shapes and the generated schema remain additive (one
new field and one new error code), and the admission bound is a documented
server policy under ADR-0032's bounded-prompt decision. If the contract review
treats a smaller admission bound as a protocol change, amend ADR-0029 before
WP2 rather than shipping it silently.

## 3. Inspected current-state evidence

- `crates/eggui-server/src/bots/compaction.rs:24,168-171`:
  `COMPACTION_KEEP_TAIL_MESSAGES = 8` counts **rows**, not visible turns. Briefs
  and dream answers therefore consume the live window.
- Live data (read-only, schema 54): `twentyracoons` has 349 messages / 1.9 MB in
  its selected branch, newest rows alternating dream answers and
  `[bot-wake-brief]`; `sweatpants` has 50 messages / 249 KB. A row-based
  keep-tail of eight can archive the owner's own turns while keeping hidden
  text.
- `crates/eggui-store/src/lib.rs:12100`: `begin_run` accepts user content up to
  1 MiB. `crates/eggui-server/src/main.rs:92`: a non-bot run fails when the
  assembled prompt exceeds 900 KiB. A message between those limits is storeable
  but unsendable, and if it stays in the keep-tail it can block the branch
  indefinitely.
- `crates/eggui-store/src/lib.rs` (`get_conversation_branch_mode`): the live read
  stops at the first archived ancestor, so the bound is structural; the missing
  evidence is a 5 MB fixture, not a code path.
- `crates/eggui-server/src/main.rs` provider assembly and
  `context_exceeds_budget`: the only recovery today is the durable failure;
  there is no on-demand close.
- `crates/eggui-server/src/bots/compaction.rs` `archive_prefix` walks backwards
  from a watermark and can only close a prefix; it is the only archive writer.
- `crates/eggui-store/src/lib.rs` (`conversation_message_counts`): the archived
  count is an index-only scan proportional to the branch; fine at 5 MB.

## 4. Invariants and non-goals

Invariants:

- No owner message is deleted or rewritten. Closing is a visibility state.
- Archived messages remain exportable, searchable and inspectable.
- The summary watermark and the archived prefix agree; a refusal archives
  nothing.
- The newest visible turn stays live unless an explicit forced close is needed
  and it is not the pending message of a running turn.
- A bot's composed context stays bounded; this plan does not raise the 96 KiB or
  900 KiB caps.
- Admission refusal happens before any row is written.
- The archive writer is the only component that changes `archived_at_ms`.

Non-goals:

- The model-assisted summary (Bots M019 candidate) and the portable format 11
  (separate protocol plan).
- Deleting or editing owner messages.
- A per-model context-window table.
- A new scheduler or a second server process.
- Changing the bot wake/dream cadence.

## 5. Expected changes

**Compaction (server).** Replace the row-based keep-tail with a visible,
byte-bounded rule:

- `COMPACTION_KEEP_VISIBLE_MESSAGES = 8` and `COMPACTION_KEEP_TAIL_BYTES = 64 *
  1024` (aligned with `CHAT_TAIL_MAX_BYTES`). Count only user/assistant messages
  that are not `[bot-wake-brief]`; accumulate their text bytes; always keep the
  newest visible message even when it alone exceeds the byte budget; briefs
  between the watermark and the tip stay live but do not count.
- The summary digest already skips briefs; only the boundary moves.
- Add `compact_before(conversation_id, branch_id, before_message_id)` for the
  dispatch preflight: close every live message before the pending message,
  install the summary with the same drift guard, and leave the pending message
  live. If the branch has no earlier live message, it is a no-op.

**Admission (server and contract).**

- One shared bound, `MAX_USER_MESSAGE_BYTES = 256 * 1024`, enforced by server
  pre-checks on the owner send and edit routes before `begin_run`, returning
  `413 message_too_large` with the limit. The store's 1 MiB backstop stays.
- `ConversationContext` gains `max_message_bytes` (additive, generated schema and
  TypeScript types regenerated) so the composer reads the server bound instead of
  duplicating a constant.

**Dispatch preflight (server).**

- In the non-bot provider assembly, if the assembled prompt exceeds
  `MAX_CHAT_CONTEXT_BYTES`, attempt one forced `compact_before` at the run's
  pending message, then reassemble once. If the prompt is still over, fail with
  `context_too_large` naming the blocking message id and that the archive could
  not close it.
- A bot run keeps its composed context and never runs the preflight.

**Web.**

- The composer refuses a draft over `max_message_bytes` with a clear hint; the
  send button stays enabled only below the bound (this is the one place a
  client-side refusal is correct, because the server would refuse it too).
- The chat marker and Context panel wording already exist; no new surface.

## 6. Ordered work packages

1. **Visible keep-tail.** Implement the visible/byte-bounded rule and the
   all-brief fixture. Tests: owner turns stay live; briefs do not count; the
   newest visible message is kept even when oversized; a branch of only briefs
   closes everything but the newest visible row if one exists, otherwise the
   marker alone.
2. **Admission bound.** Add `max_message_bytes` to the context DTO, regenerate
   the contract, pre-check send and edit, and implement the composer hint. Tests:
   a 300 KiB send stores nothing and returns `message_too_large`; an edit above
   the bound is refused; the contract and web types carry the field.
3. **Dispatch preflight.** Add `compact_before`, call it once when assembly is
   over the cap, reassemble once, and keep the specific failure. Tests: a 2 MB
   branch with a pre-existing oversized turn sends after the forced close; the
   pending message is never archived; a second over-cap result fails with the
   blocking id.
4. **5 MB and timing evidence.** A 5 MB fixture asserts live rows = the visible
   keep-tail, assembled bytes under the cap, at most the kept full bodies, and a
   live read whose time does not grow with the prefix (2 MB vs 5 MB). Record the
   numbers in the closure.
5. **Docs and contract.** Update `architecture/message-branches-and-context.md`
   (visible keep-tail, admission bound, preflight), `architecture/bots.md` (the
   bot chat branch and the 64 KiB tail), and the client-contract note for the
   additive field.

## 7. Crash, cancel, error and concurrency semantics

- The forced close uses the same immediate transaction as the maintenance pass:
  summary install and prefix archive commit together; a crash leaves the
  previous summary and no archive.
- The per-branch compaction lock is reused. If another pass holds it, the
  preflight does not wait; the run fails with the specific `context_too_large`
  message and the next pass can close the branch.
- A run cancelled before dispatch writes no summary; a cancelled run after the
  preflight keeps the compacted state, which is valid.
- The preflight happens at most once per run and only when the assembled prompt
  is over the cap. A normal turn never pays for a second assembly.
- Admission refusal is before insertion; a refused send leaves no message, no
  run and no title change.
- Two concurrent sends cannot both compact: the lock is per branch and the
  second run sees the installed summary.

## 8. Migration and compatibility

- No schema. Existing archived rows and summaries are unchanged.
- The first maintenance pass under this plan may archive more than the old
  row-based rule did (it closes rows up to the newest eight visible turns),
  which is the intended correction. No message is rewritten.
- Pre-existing messages larger than `MAX_USER_MESSAGE_BYTES` are not rejected
  retroactively; the dispatch preflight is their escape.
- The contract gains one additive field; a client that does not know it keeps
  working and the server still enforces the bound.
- Existing exports still import as whole conversations; the archive flag and
  summaries remain the separate protocol work.

## 9. Tests and verification

Focused:

- Compaction: visible keep-tail, all-brief branch, oversized newest visible
  message, byte budget, summary digest unchanged.
- Preflight: over-cap branch closes before the pending message and sends; the
  pending message is never archived; a still-over-cap result fails with the
  blocking id; the lock-held path fails cleanly.
- Admission: send and edit refusal, no stored row, the contract field.
- Web: composer refuses over the bound; the marker and context panel are
  unchanged.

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

Browser evidence: a branch whose newest rows are briefs still shows the owner's
turns; a compacted branch shows the marker and the archived transcript; an
over-bound draft is refused in the composer and by the server.

## 10. Docs

`architecture/message-branches-and-context.md` (visible keep-tail, 5 MB bound,
preflight), `architecture/bots.md` (bot chat tail), `plans/registry.md` and the
bots roadmap. The research note's recommendation is updated when the plan lands.

## 11. Acceptance

1. A branch whose newest eight rows are wake briefs keeps the newest eight
   visible owner/assistant turns live and archives nothing the owner still needs
   in the window.
2. A new user message above `max_message_bytes` is refused with
   `message_too_large` and stores nothing; a draft over the bound is refused in
   the composer.
3. An ordinary conversation with a pre-existing oversized live turn sends after
   one forced close, and the pending message is never archived.
4. A 5 MB compacted branch loads only its live tail; the assembled prompt is
   under the cap; the measured read time does not grow with the prefix.
5. The full gate set and the browser evidence pass.

## 12. Stop conditions

- If the visible keep-tail cannot be computed without loading the whole branch
  on every maintenance pass, stop and record the cost; the current pass already
  loads the branch, but the rule must not add a second load.
- If the dispatch preflight can archive the pending message or run before the
  run's message is inserted, stop.
- If the forced close can leave a summary that covers unarchived messages, stop.
- If the admission bound cannot be exposed through the contract without a
  breaking change, stop and use a server-only limit plus a documented constant.
- If the 5 MB fixture shows the live read is proportional to the prefix, stop
  and re-scope the read; do not claim the bound.

## 13. Closure evidence and handoff

Closure record at `plans/closure/bots/018-status.md` with the visible-tail and
5 MB measurements, the preflight before/after provider bytes, the admission
error evidence and the contract diff. Handoff: the metered model summary and
portable format 11 remain separate plans; this pass does not depend on either.