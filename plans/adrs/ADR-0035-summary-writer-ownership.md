# ADR-0035 — One owner per continuity slot: the compaction owns the conversation summary

Status: **accepted**, 2026-11-30. Accepted by owner direction on 2026-11-30; it
authorizes [Bots M021](../implementation/bots/021-summary-writer-ownership.md),
and only after [Bots M020](../implementation/bots/020-archive-boundary-ownership-and-repair.md)
closes. It does **not** authorize a schema change, a second summary slot, or
composing the extraction's note as a second prompt section. The decision is
durable and settles who owns a canonical continuity row.

Related: [ADR-0034](ADR-0034-summary-watermark-owns-the-archive-boundary.md)
(the archive boundary), [ADR-0027](ADR-0027-agent-memory-retention-and-autonomous-writes.md)
(agent memory writes), [ADR-0032](ADR-0032-autonomous-context-continuity-and-background-dreams.md)
(closed-prefix compaction), [Bots M016](../implementation/bots/016-closed-prefix-compaction.md),
[Bots M020](../implementation/bots/020-archive-boundary-ownership-and-repair.md),
[Bots M021](../implementation/bots/021-summary-writer-ownership.md).
Research: [2026-11-30 summary watermark and archive boundary](../research/2026-11-30-summary-watermark-archive-boundary-defect.md).

## Context

`conversation_summaries` has one row per (conversation, branch), and two
different components write it.

- The **compaction** writes it through the archiving variant. Its text is a
  rolling digest of the closed prefix, carrying open commitments, decisions and
  unresolved questions, and its watermark is the archive boundary.
- The **memory extraction worker** writes the same row through the
  non-archiving variant (`crates/eggui-server/src/memory_worker.rs:893`).
  Its text is a model-written note about the conversation up to the branch tip
  at extraction time.

Last writer wins. An extraction that lands after a compaction replaces the
compaction's digest with its own prose, and the commitment handoff — the
compaction's headline feature, with its own tests — is gone until the next
compaction rebuilds it from newly closed turns only.

The architecture assigns the row to the compaction: `architecture/bots.md`
describes "the installed rolling summary" and says "the compaction job uses
that drift guard". The extraction's write is an undocumented second writer.

Live evidence on the migrated database: 2 of the 7 summary rows hold the
compaction's digest, 4 hold the extraction's prose with a watermark that
matches a memory job, and 1 is unattributed. The `twentyracoons` branch has 6
extraction jobs and 18 compaction writes; the row shows whichever ran last.

The original tests missed this because every M016 fixture installed the summary
through the archiving writer — the extraction path was never exercised against
an existing compaction summary. M016's plan even recorded the live symptom and
did not carry it into the closure: "Live data: conversation `8b14f656` has
1,904,598 bytes in 349 messages; summary version 18 is 789 B with watermark
`64a7683f`. **The summary has no effect on the stored size or the load.**"

## The decision

Accept all four of the following, or reject the ADR. They are one decision
because each depends on the others.

1. **The compaction owns the row.** Only the archiving compaction writer
   installs the text of `conversation_summaries`. This is the same
   single-writer rule ADR-0034 applies to the watermark, applied to the text.

2. **The extraction seeds a branch; it never overwrites a compaction.** A
   non-archiving summary write may install text only on a row that no
   compaction has claimed — that is, a row with no watermark — and it may not
   create or move a watermark. The rule is *first writer of a compacted branch
   owns the slot*, not *last writer wins*. On a branch the compaction has
   claimed, the extraction's write is skipped and counted.

3. **The prompt keeps one summary section.** The extraction's note is not
   composed as a second section. The bot's context keeps the compaction's
   rolling summary, and no context budget, context-preview field or client
   contract changes.

4. **No schema change and no message is deleted or rewritten.** The row keeps
   its shape, the portable bundle is unchanged, and the extraction's
   memories — its primary output — are unaffected.

## Alternatives considered

**A. A separate slot for the extraction's note** — a new table, a new column,
or a second agent-memory node. Deferred, not rejected. It is the cleanest
end state if the extraction's note proves to carry information the compaction's
digest does not. It needs a schema change (57) and a decision about whether
the note is composed, and the note largely duplicates the closed prefix on
exactly the branches that are long enough to need it.

**B. The extraction stops writing a conversation summary entirely.**
Rejected. Below the compaction threshold — 200 messages or 96 KiB — the
extraction's note is the only continuity artifact on the branch, while the
prompt's tail is already truncated at 40 messages or 40 KiB. Removing it
opens a band where a conversation is too long for the tail and too short for
the compaction.

**C. Arbitration by recency.** Rejected: that is the status quo, and it
destroys the commitment handoff.

**D. Compose both, with the extraction note bounded at 2 KiB.** Deferred. It
duplicates the closed prefix inside the same context budget and needs a new
context-preview section. Defer until a measured case shows the compaction's
digest is not enough.

## Consequences

- The compaction's digest survives an extraction, so the commitment handoff
  reaches the prompt again.
- The extraction still seeds a branch the compaction has never compacted, and
  its seeded prose is carried into the compaction's first digest by the
  existing 2 KiB previous-summary carry, so seeding is not a dead end.
- On a branch the compaction has claimed, the extraction's later notes are
  dropped. Their content is either inside the closed prefix the digest covers
  or inside the recent tail the prompt carries, so the loss is bounded — but it
  is a loss, and it is recorded as one.
- The agent-memory node "Conversation summary" stops being overwritten by the
  extraction, so it becomes a faithful mirror of the compaction's rolling
  summary.
- The extraction's skip count becomes visible in its diagnostics, so a branch
  that keeps the compaction's summary is auditable rather than silent.

## Compatibility

- Stored data: no schema change and no row rewrite. Existing rows keep their
  text; after this ADR the extraction simply stops writing to the 7 live
  branches, because all of them carry a watermark.
- Older binaries: unaffected; they read the row as before.
- Portable bundles: unchanged. The row's shape and the format-11 bundle are
  the same, and the row is exported with its watermark as before.
- The live database needs no migration, no stamp and no second backup.

## Affected subsystems

- **Bots**: the compaction pass and the extraction worker's summary write.
- **Memory and privacy**: the extraction worker's write path.
- **Persistence**: the two summary writers and the agent-memory node mirror.
- **Client API**: unchanged.
