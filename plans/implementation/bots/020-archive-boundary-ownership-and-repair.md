# Bots M020 — Archive boundary ownership and repair

Status: **blocked** on [ADR-0034](../../adrs/ADR-0034-summary-watermark-owns-the-archive-boundary.md)
(**proposed, not accepted**). An ADR is not self-accepted, so this plan
authorizes no implementation until the owner accepts it. No schema.
Repository baseline `ab19bbb`, schema 56.
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
Applicable decisions: [ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md)
(accepted), [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md)
(additive contract changes only).
Research: [2026-11-30 summary watermark and archive boundary](../../research/2026-11-30-summary-watermark-archive-boundary-defect.md).
Primary class: corrective.

## 1. Objective

Make the summary watermark mean one thing — the archive boundary — and repair
the branches that already claim a boundary they never archived. After this
plan:

- exactly one writer moves the watermark, and it archives the prefix it claims
  in the same transaction;
- a non-archiving summary write can no longer leave a covered-but-unarchived
  prefix behind;
- the maintenance pass closes an already-covered prefix even when the tail
  threshold is not crossed, so a database upgraded from schema 54 is repaired
  by running the new binary;
- the live bot branch stops presenting 351 rows and 1.91 MB as live;
- no message is deleted or rewritten, and no schema changes.

## 2. Readiness and dependencies

HARD: ADR-0034 accepted. Bots M016 closed (the archive writer and the
closed-prefix rule); Bots M018 closed (the visible keep-tail, 8 visible turns
and 64 KiB); Bots M019 closed (the metered model candidate and the drift
guard).

INTERFACE: `apply_conversation_summary_archiving`,
`apply_conversation_summary`, `upsert_conversation_summary`,
`archive_prefix` and `archive_branch_through` in
`crates/eggui-store/src/lib.rs`; `compact_branch_inner`,
`visible_keep_tail_start` and `threshold_crossed` in
`crates/eggui-server/src/bots/compaction.rs`; the memory extraction
worker's summary write in
`crates/eggui-server/src/memory_worker.rs:893`; the generated client
contract.

SOFT: none.

OPERATIONAL: the repair is observed on the migrated live database, so the
binary must be rebuilt and the maintenance pass must run against the live
data directory; a browser gate is needed only if the context inspector's
wording changes.

ADR: [ADR-0034](../../adrs/ADR-0034-summary-watermark-owns-the-archive-boundary.md).
No other ADR is needed: no route, field, error code or export format changes,
and the store's write rule is an internal invariant under ADR-0032's
bounded-prompt decision. If the review treats "the summary row no longer
carries a coverage watermark" as a contract change, amend ADR-0029 before WP2
rather than shipping it silently.

## 3. Inspected current-state evidence

- Live database (read-only, schema 56): **0** messages carry
  `archived_at_ms`; all 7 summary rows claim coverage over messages that
  are not archived (392 messages); the largest post-watermark window on any
  branch is 12 messages / 55,068 bytes against thresholds of 200 messages and
  98,304 bytes, so `threshold_crossed` is false everywhere and the
  maintenance pass compacts nothing.
- `crates/eggui-server/src/bots/compaction.rs:172-179`: the compaction's
  window is `detail.messages[start..]`, where `start` is the position after
  the watermark. The covered prefix is structurally unreachable.
- `crates/eggui-store/src/lib.rs:8154` (`upsert_conversation_summary`)
  moves the watermark and the version, does not rotate `previous_summary` and
  does not archive. `lib.rs:8268` (`apply_conversation_summary_inner`) moves
  the watermark whenever `archive = false`.
- `crates/eggui-server/src/memory_worker.rs:893`: the only production caller
  of the non-archiving writer. It passes `job.through_message_id`, which is
  the branch tip at enqueue time
  (`crates/eggui-server/src/main.rs:14445-14457` →
  `Store::branch_tip_message`, `crates/eggui-store/src/lib.rs:7992`).
  In the live database, 5 of the 7 watermarks are byte-identical to a
  `memory_jobs.through_message_id`, and 4 of those 5 sit exactly on the
  branch tip.
- `crates/eggui-store/src/lib.rs:8311` (`archive_prefix`) walks backwards
  from the watermark through the parent chain and archives exactly the covered
  ancestors — correct, but reachable only through the archiving writer.
- `crates/eggui-store/src/lib.rs:8345` (`archive_branch_through`): the only
  public API that can close a prefix without writing a summary, and it has no
  production caller. Its doc comment claims an owner-requested close that does
  not exist.
- `crates/eggui-store/migrations/0056_archived_message_prefix.sql: the
  migration adds the column and states that an existing database "behaves
  exactly as before until a compaction archives a prefix" — an assumption the
  compaction can no longer meet for these rows.
- `crates/eggui-server/src/bots/context.rs:869-876` and
  `crates/eggui-server/src/main.rs:7724,7806`: the coverage read of the
  watermark. Under this plan the coverage read and the archive boundary are
  the same fact, so these readers keep working unchanged.

## 4. Invariants and non-goals

Invariants:

- No owner message is deleted or rewritten. Closing is a visibility state.
- Archived messages remain exportable, searchable and inspectable.
- The summary watermark and the archived prefix agree, always. A refusal
  archives nothing and moves nothing.
- The archive writer is the only component that changes `archived_at_ms`.
- Only the archive writer moves the watermark.
- The newest visible owner/assistant turn stays live.
- The M018 admission bound and the dispatch preflight are untouched.
- The context budget caps are untouched; this plan does not raise the 96 KiB
  or 900 KiB budgets.

Non-goals:

- Resolving the conflict where the memory worker and the compaction write
  summary text to the same row. That conflict predates this plan and is owned
  by [Bots M021](021-summary-writer-ownership.md), which is blocked on
  [ADR-0035](../../adrs/ADR-0035-summary-writer-ownership.md). This plan only
  stops the extraction from moving the boundary; it does not stop it from
  writing text.
- Giving the memory worker's summary a coverage watermark of its own. ADR-0034
  alternative B (a second column, schema 57) is the shape for that, and it is
  deferred.
- Eager model summaries for ordinary chats, leads, subagents or background
  branches.
- Any change to portable format 11, the generated client contract, the
  provider assembly or the context inspector's fields.
- Backfilling the archive in SQL or in a migration.

## 5. Expected changes

Code:

- the store's summary writers — the archiving writer keeps its behaviour; the
  two non-archiving writers may install summary text but may not create or
  move a watermark, and may not lower one;
- the compaction pass — it closes an already-covered-but-unarchived prefix
  independently of the tail threshold, applying the M018 keep-tail policy;
- the memory extraction worker — its summary write no longer claims a
  boundary.

Storage: none. No migration, no `SCHEMA_VERSION` change, no column, no
index, no row rewrite.

Protocol: none. No route, request, response, error code or generated type
changes.

Security: none. The repair sets a timestamp on stored rows the product already
shows; no row is deleted, no content is rewritten, and nothing new leaves the
device.

## 6. Work packages

**WP1 — one writer owns the boundary (store).**
Change the two non-archiving summary writers so that they cannot move the
watermark, and make the store's rule explicit at the write site rather than by
convention. An existing watermark is left exactly as it is; a missing watermark
is not created by a non-archiving write; a non-archiving write may not lower
one. A non-archiving write may still install summary text and may still
increment `version`; what it may not do is move, create or lower the
watermark. Two store surfaces are settled in the same pass:
`upsert_conversation_summary` (which also skips the `previous_summary`
rotation, so `summary` and `previous_summary` can be identical) is brought
under the same rule or retired, and the doc comment on
`archive_branch_through` — which claims an owner-requested close that does not
exist — is corrected to match its one caller, a test.
Independently verifiable: a store test asserts that a non-archiving
write leaves `through_message_id` and `previous_summary` untouched, that a
write to a row without a watermark does not create one, and that a write to a
row with a watermark is refused.

**WP2 — close an already-covered prefix (compaction).**
Extend `compact_branch_inner` so that a branch whose watermark covers
messages that are not archived is closed even when the post-watermark window
is below both thresholds. The close must apply the same keep-tail policy as a
normal compaction (8 visible turns / 64 KiB), so the owner's own turns stay
live, and it must reuse the existing per-branch lock and the atomic
summary/archive writer. It must not write a new summary when there is nothing
new to summarize — the repair closes a prefix, it does not re-summarize it.
The prefix to close is computed exactly: the live rows at or before the
watermark's position in the branch, minus the keep-tail. A watermark that is
not on the branch is skipped and logged, one bad row does not stall the pass,
and the repair is idempotent — a second pass archives nothing.
Closing up to the current watermark never archives a turn the installed
summary does not represent. Both writers install the text and the watermark in
the same transaction — the compaction digests exactly the prefix it closes and
sets the watermark to that prefix's last message, and the extraction's note
covers the conversation up to the watermark it sets — so the installed text
always covers at least up to the installed watermark, in every writer and in
every row. That alignment is a property of the write site, not something a
per-row repair can check, so it is held by tests rather than by a per-row
rule.
Independently verifiable: a server test reproduces the live shape (a watermark
moved by a non-archiving writer, then a maintenance pass) and asserts the
covered prefix is archived, the live read drops to the keep-tail, and no
summary text changed.

**WP3 — the memory worker's write follows the new rule.**
Remove the boundary claim from the extraction worker's summary write and
confirm the extraction still records what it produced. Independently
verifiable: the memory-worker tests assert that a completed extraction leaves
the branch's watermark untouched.

**WP4 — a regression test that fails without WP1 and WP2.**
One test that states the invariant end to end: after any sequence of summary
writers, the watermark and the archived prefix agree. It must fail on the
pre-WP1 tree and pass after WP1 and WP2.

**WP5 — live repair and verification.**
Rebuild the server, run the maintenance pass against the live data directory,
and record the outcome: the archived count, the live bytes per repaired
branch, the live read on the `twentyracoons` branch, and a format-11 export
that carries the summary and the archived markers together. This is an
operational step, not a code change, and it is reversible by restoring the
pre-repair backup.

The packages are ordered and independent; WP1 and WP2 do not touch the same
file.

## 7. Crash, cancel, error and concurrency semantics

- The repair writes through the existing atomic summary/archive writer, so a
  crash mid-repair leaves the summary and the archived prefix as they were:
  the transaction rolls back, and the next maintenance pass retries. There is
  no partial prefix.
- The repair reuses the per-branch compaction lock, so a repair and a
  concurrent compaction cannot both close the same branch, and a repair cannot
  run while a wake holds the branch.
- A drift-guard refusal during a repair leaves both texts intact, moves no
  watermark and archives nothing.
- A branch whose watermark is not a message of its branch is refused by
  `archive_prefix` and logged; the repair skips it and continues with the
  other branches, so one bad row cannot stall the pass.
- A branch with no visible turn in its tail stays a no-op, exactly as M018
  records: the all-brief case must not advance anything.
- The repair is idempotent: running it twice archives nothing the second time.

## 8. Migration and compatibility

No schema change and no `SCHEMA_VERSION` change, so no migration and no
migration stamp. The repair runs in the application on the next maintenance
pass, which means an upgraded database needs no second backup before the
upgrade and no restore after it. The pre-repair backup stays available as the
rollback path: restoring it returns the database to its unrepaired state, and
the repair is re-runnable.

Portable bundles are unaffected in shape: format 11 already carries the
summary and the archived markers together, so a repaired branch exports as a
compacted branch and imports as one. Formats 1–10 keep importing whole.

## 9. Tests

Focused:

- store: a non-archiving write does not move the watermark, does not create
  one, does not lower one, and does not rotate `previous_summary` on a row
  it did not write;
- store: the archiving writer still moves the watermark and archives the
  covered prefix in one transaction, and a refusal archives nothing;
- server: the compaction closes an already-covered prefix below the threshold,
  keeps the keep-tail live, and does not rewrite the summary text;
- server: the all-brief branch is still a no-op;
- server: the memory worker's extraction leaves the watermark untouched;
- server: the end-to-end invariant test of WP4.

Broad:

`bash
cargo test --offline -p eggui-core -- --test-threads=1
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui -- --test-threads=1
cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings
cargo fmt --all -- --check
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run check
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run build
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run test
`

The web gate is a regression gate only: this plan changes no client behaviour.
A browser gate is required only if the context inspector's wording changes, and
then only for the inspector surface.

## 10. Docs

- the closure record for this plan, with the requirements-to-evidence matrix,
  the exact commands and results, the live repair evidence and the
  recommendation;
- the bots roadmap and the registry, on closure;
- a line in the architecture notes on the watermark's single meaning, replacing
  any wording that describes it as both a coverage marker and an archive
  boundary;
- a correction to §8 of
  [the 2026-11-30 known-limit remediation note](../../research/2026-11-30-known-limit-remediation.md),
  which currently records the archive invariant as needing a test and "no
  product change".

## 11. Acceptance

- The store refuses to move the watermark from a non-archiving writer, and a
  test proves it.
- A maintenance pass closes a covered-but-unarchived prefix without crossing
  either threshold, and a test proves it.
- The summary text is not rewritten by the repair.
- The live database shows a non-zero archived count, and the `twentyracoons`
  live read is bounded by the keep-tail rather than 351 rows / 1.91 MB.
- Every archived message is still present, still exportable and still
  searchable; the format-11 export carries the summary and the markers
  together.
- No owner message is deleted or rewritten; the row count is unchanged.
- The full gate set is green, and the closure record states the exact
  commands and results.

## 12. Stop conditions

Stop and re-scope if:

- the repair would delete or rewrite an owner message;
- the repair would archive a visible owner turn that the M018 keep-tail
  requires to stay live;
- enforcing the write rule turns out to need a schema change — stop and
  amend ADR-0034 rather than shipping an unreviewed schema change;
- a non-compaction component turns out to depend on moving the watermark —
  stop and record the dependency rather than weakening the rule;
- the live repair cannot be shown to be idempotent, since the rollback path
  is restore-only.

## 13. Closure evidence and handoff

On close, write `plans/closure/bots/020-status.md` with: the implementation
commits; a requirements-to-evidence matrix; the exact commands and their
results; the live repair evidence (archived count, live bytes, export shape)
and the backup that was the rollback path; the migration impact (none); the
known risks (the memory worker and the compaction still share one summary row;
the coverage read of the watermark now tracks the archive boundary exactly);
and a recommendation of `closed | conditionally closed | blocked | corrective
pass required`. Update the bots roadmap and the registry on closure, and
inspect the dependent plans for promotion.

Handoff notes: the repair belongs to the compaction module because only it
knows the keep-tail policy; the store rule belongs in the store because it is
the only place that can refuse the write; and the live repair is an
operational step that must be recorded with the backup that precedes it.
