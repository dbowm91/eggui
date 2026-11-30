# ADR-0034 — The summary watermark owns the archive boundary

Status: **accepted**, 2026-11-30. Accepted by owner direction on 2026-11-30; it
authorizes [Bots M020](../implementation/bots/020-archive-boundary-ownership-and-repair.md).
It does **not** authorize deleting or rewriting a message, changing the SQL
schema, or adding a second summary column. The decision is durable and touches
canonical message storage: the archive marker is part of the stored state of a
message, and the watermark is the field that decides which stored messages the
product shows.

Related: [ADR-0032](ADR-0032-autonomous-context-continuity-and-background-dreams.md)
(closed-prefix compaction), [ADR-0027](ADR-0027-agent-memory-retention-and-autonomous-writes.md)
(agent memory writes), [ADR-0029](ADR-0029-local-frontend-client-contract.md)
(the client contract), [Bots M016](../implementation/bots/016-closed-prefix-compaction.md),
[Bots M018](../implementation/bots/018-visible-archive-boundary-and-admission.md),
[Bots M020](../implementation/bots/020-archive-boundary-ownership-and-repair.md).
Research: [2026-11-30 summary watermark and archive boundary](../research/2026-11-30-summary-watermark-archive-boundary-defect.md).

## Context

Bots M016 gave a compacted branch a closed prefix: the summary is installed and
the covered prefix is archived in one transaction, the archived rows stay
stored, exportable, searchable and inspectable, and they leave the ordinary
branch load, the chat timeline and accounting. M018 corrected the keep-tail so
hidden wake briefs cannot displace the owner's own turns.

That design made `conversation_summaries.through_message_id` the archive
boundary. The field, however, predates M016 and already meant something else:
it is the watermark the summary covers, and the composition reads it to decide
which recent turns to keep (`recent_tail` in
`crates/eggui-server/src/bots/context.rs:869-876`, provider assembly in
`crates/eggui-server/src/main.rs:7724,7806`). One field, two meanings.

M016 added the archiving writer and made it the only writer of
`archived_at_ms`, but it left the other two writers of the watermark alone:

- `Store::upsert_conversation_summary`
  (`crates/eggui-store/src/lib.rs:8138`) moves the watermark and the version
  without rotating `previous_summary` and without archiving.
- `Store::apply_conversation_summary`
  (`crates/eggui-store/src/lib.rs:8171`) is the non-archiving variant of the
  writer; it moves the watermark (`lib.rs:8268`) whenever
  `archive = false`.

The production caller of the second one is the memory extraction worker
(`crates/eggui-server/src/memory_worker.rs:893`). The watermark it passes is
`job.through_message_id`, which is the branch tip at enqueue time
(`crates/eggui-server/src/main.rs:14445-14457`). So every extraction moves
the boundary to the end of the branch.

The consequence is a loop that cannot close itself. The compaction measures
only the messages **after** the watermark
(`crates/eggui-server/src/bots/compaction.rs:172-179`), and it only compacts
when that window crosses 200 messages or 96 KiB. A watermark at the branch tip
leaves an empty window, so the compaction never runs, so the prefix it would
have archived never closes. On the migrated live database this is the state of
all seven summary rows: **zero** archived messages, 392 messages covered by a
watermark and still live, and a largest pending window of 12 messages /
55,068 bytes — below both thresholds on every branch.

## The decision

Accept all four of the following, or reject the ADR. They are one decision
because each depends on the others.

1. **The archiving compaction writer is the only writer of the boundary.**
   `through_message_id` means "everything up to here is archived", and only
   the writer that archives may move it. The store enforces this at the write
   site, not by convention: a non-archiving write may install summary text but
   may not create or move a watermark, and it may not lower one.

2. **Coverage is carried by the summary text, not by the boundary.** A writer
   that is not the compaction may still write summary text for a branch. It
   describes turns; it does not claim a boundary. The boundary stays where the
   compaction put it, so the live read and the context slice agree by
   construction.

3. **The compaction closes an already-covered prefix, independent of the tail
   threshold.** A branch whose watermark covers messages that are not archived
   has a prefix to close, and the maintenance pass closes it — applying the
   M018 keep-tail policy (8 visible turns / 64 KiB) so the owner's own turns
   stay live. This is what repairs an existing database on the next
   maintenance pass, and it is the only way the covered prefix becomes
   reachable at all.

4. **No message is deleted or rewritten, and no schema changes.** Archiving
   remains a timestamp on a stored row. Archived messages stay exportable,
   searchable and inspectable, and portable format 11 continues to carry the
   summary and the archive markers together.

## Alternatives considered

**A. Keep one field with two meanings; add only the repair pass.** Rejected.
It repairs the data but leaves the invariant unenforced, so the next
non-archiving writer puts the defect back — and the defect is silent, because
no test asserts that a watermark and the archived prefix agree.

**B. Split the coverage watermark from the archive boundary into two columns
(schema 57).** Deferred, not rejected. It is the cleanest end state, but it
changes the canonical summary shape, the portable bundle and the client
contract for a defect that a write-site rule plus a repair pass fixes. If the
memory worker's conversation summary proves worth keeping as coverage in its
own right, B becomes the right shape and this ADR should be amended rather
than rewritten.

**C. Drop the memory worker's conversation summary entirely.** Rejected. The
extraction model already produces a bounded conversation summary; discarding it
loses work the owner paid for. Under this ADR it keeps writing summary text,
it simply stops moving the boundary.

**D. Backfill the archive in SQL inside the migration.** Rejected. A SQL
migration cannot walk the parent chain, cannot apply the keep-tail policy, and
cannot know which turns the summary actually covers. A backfill that closed
everything up to the watermark would archive the live tail as well — the
behaviour M018 explicitly ruled out.

**E. Accept the inconsistency and document it.** Rejected. The field already
has a second meaning; documenting that two meanings coexist leaves the
decision implicit in every future writer.

## Consequences

- The store gains an explicit rule at the write site, so a non-archiving
  summary write can no longer produce a covered-but-unarchived prefix.
- A database upgraded from schema 54 is repaired by running the new binary:
  the next maintenance pass closes the covered prefix and the live branch read
  drops to the keep-tail. On the live database that means the `twentyracoons`
  branch stops presenting 351 rows and 1.91 MB as live.
- The memory worker's conversation summary keeps its value and loses its
  boundary claim. The two summary writers still share one row per branch, so
  the rotation between them remains a known conflict; this ADR does not
  resolve it and does not widen the scope to it.
- The context inspector shows a watermark that now always corresponds to an
  archived prefix, so "the summary covers N turns" and "N turns are archived"
  become one fact instead of two.
- The client contract does not change: no route, field or error code is added
  or removed.

## Compatibility

- Stored data: no schema change, no row rewrite, no deletion. A repaired
  database differs from an unrepaired one only by `archived_at_ms` values.
- Older binaries: an older binary reads a schema-56 database's watermark the
  old way, as a coverage marker, which stays correct — it is the archive
  marker that is new to it, and the older binary ignores it.
- Portable bundles: format 11 already carries the summary and the archived
  markers together and already refuses a marker without a matching summary.
  A repaired branch therefore exports and imports as a compacted branch, which
  is the intended behaviour; formats 1–10 keep importing whole.
- The live upgrade path is unchanged: the repair happens in the application,
  not in a migration, so it needs no schema stamp and no second backup.

## Affected subsystems

- **Bots**: the compaction pass, the memory extraction worker, the bot
  context composition. [Bots M020](../implementation/bots/020-archive-boundary-ownership-and-repair.md)
  implements this ADR.
- **Persistence**: the three summary writers and the archive prefix writer.
- **Memory and privacy**: the extraction worker's summary write.
- **Local operations**: portable format 11 export and import, unchanged in
  shape but now carrying repaired branches.
- **Client API**: unchanged; the generated contract and the schema are not
  touched.
