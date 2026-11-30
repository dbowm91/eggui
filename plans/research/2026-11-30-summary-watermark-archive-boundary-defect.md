# Summary watermark and archive boundary: why the maintenance pass does not archive

Status: **research only**, 2026-11-30. No code, schema or data changed. The
question was whether "the maintenance pass does not archive" is a migration
problem or an implementation problem.

Question asked: the live database was migrated to schema 56 on 2026-11-30 and
the first maintenance pass on the migrated copy archived nothing. Is that the
migration's fault or the implementation's?

**Verdict: both, and the implementation is what keeps it broken.** The
migration attached the archive meaning to an existing field without a backfill
and on a repair assumption that turned out to be false; the implementation is
why the consequence cannot heal itself. Two things went wrong, and they have to
be stated together.

- **The migration.** `0056` gave `conversation_summaries.through_message_id` a
  second meaning — the archive boundary — and left every existing row's
  watermark standing. It did not backfill, and its own comment says an
  existing database "behaves exactly as before until a compaction archives a
  prefix". For these rows that repair never arrives.
- **The implementation.** Only one of the three writers that move the
  watermark actually archives; the other two move it without archiving, and
  the compaction that owns the boundary measures only the tail *after* the
  watermark, so it can neither close the gap nor notice it.

So the migration is where the second meaning was attached, and the
implementation is why the consequence is permanent. The corrective is
therefore an implementation change rather than a data backfill: one writer
owns the boundary, and the compaction closes an already-covered prefix
independently of the tail threshold.

Recorded as [ADR-0034](../adrs/ADR-0034-summary-watermark-owns-the-archive-boundary.md)
(proposed, **not accepted**) and
[Bots M020](../implementation/bots/020-archive-boundary-ownership-and-repair.md)
(**blocked** on that ADR).

---

## 1. What the live database shows

Read-only queries against `~/.local/share/eggui/eggui.sqlite3`, schema 56,
694 messages / 146 conversations / 148 branches / 7 summaries.

- **Zero** messages carry `archived_at_ms`. `SELECT COUNT(*) FROM messages
  WHERE archived_at_ms IS NOT NULL` returns `0`.
- All **7** summary rows claim coverage over messages that are not archived:
  **392** messages in total are covered by a watermark and still live.

| conversation | branch | ver | watermark pos | msgs | covered & unarchived | archived | pending msgs | pending bytes | live bytes |
|---|---|---|---|---|---|---|---|---|---|
| `8b14f656` (twentyracoons) | `1e0eea6d` | 18 | 339 / 351 | 351 | **339** | 0 | 12 | 48,803 | **1,912,355** |
| `a2634c05` (sweatpants) | `563fdeb5` | 1 | 38 / 50 | 50 | **38** | 0 | 12 | 55,068 | 249,513 |
| `08703e90` | `80197497` | 1 | 4 / 6 | 6 | **4** | 0 | 2 | 4,333 | 11,164 |
| `d77c40fd` | `004dbc59` | 1 | 5 / 5 | 5 | **5** | 0 | 0 | 0 | 6,108 |
| `4b3ff935` | `f4ec9e68` | 1 | 2 / 2 | 2 | **2** | 0 | 0 | 0 | 34,365 |
| `4a47b9eb` | `80c27b49` | 1 | 2 / 2 | 2 | **2** | 0 | 0 | 0 | 8,879 |
| `fab7f352` | `de1e2842` | 1 | 2 / 2 | 2 | **2** | 0 | 0 | 0 | 1,337 |

"Pending" is the window the compaction measures: the messages **after** the
watermark. The thresholds are `COMPACTION_MESSAGE_THRESHOLD = 200` and
`COMPACTION_BYTE_THRESHOLD = 96 KiB` (98,304 bytes)
(`crates/eggui-server/src/bots/compaction.rs:24-26,533`).

The largest pending window on any branch is **12 messages / 55,068 bytes** —
6% of the message threshold and 56% of the byte threshold. So
`threshold_crossed` is **false on every branch**, `compact_branch_inner`
returns `None` for every branch, and the maintenance pass performs no
compaction and therefore no archiving at all.

That is the whole of "the maintenance pass does not archive": **the pass has
nothing to do**, because the measurement window it uses has already been
consumed.

The cost is visible: the `twentyracoons` branch still holds **351 live rows /
1.91 MB**, which is exactly the growth Bots M016 (closed-prefix compaction) and
Bots M018 (visible archive boundary) were written to bound. Nothing is archived,
so the live branch read, the chat timeline and the accounting still see it.

## 2. Who moved the watermarks

`through_message_id` is written by exactly three SQL statements in the store
(`git grep 'UPDATE conversation_summaries|INSERT INTO conversation_summaries' -- crates`):

| statement | moves the watermark | rotates `previous_summary` | archives |
|---|---|---|---|
| `lib.rs:8154` `upsert_conversation_summary` | yes | **no** | **no** |
| `lib.rs:8268` / `8274` `apply_conversation_summary_inner` | yes | yes | only when `archive = true` |
| `portable.rs:862` portable import | inserts | yes | markers applied separately (format 11) |

The compaction writer (`apply_conversation_summary_archiving`) is the only one
that passes `archive = true`. The other two do not.

Live provenance, by SQL join against `memory_jobs`:

| conversation | summary version | watermark equals a memory job's `through_message_id` | jobs on branch | watermark vs branch tip |
|---|---|---|---|---|
| `4a47b9eb` | 1 | **yes** | 1 | **is the branch tip** |
| `d77c40fd` | 1 | **yes** | 2 | **is the branch tip** |
| `fab7f352` | 1 | **yes** | 1 | **is the branch tip** |
| `4b3ff935` | 1 | **yes** | 1 | **is the branch tip** |
| `a2634c05` | 1 | **yes** | 18 | 12 messages behind |
| `8b14f656` | 18 | no | 6 | 12 messages behind |
| `08703e90` | 1 | no | 2 | 2 messages behind |

**5 of the 7** watermarks are byte-identical to a `memory_jobs.through_message_id`
on the same conversation and branch. The memory extraction worker is the only
production caller of the non-archiving writer
(`crates/eggui-server/src/memory_worker.rs:893`), and the watermark it passes
is `job.through_message_id`, which is the **branch tip at enqueue time**
(`crates/eggui-server/src/main.rs:14445-14457` →
`Store::branch_tip_message`, `crates/eggui-store/src/lib.rs:7992`). Four of
those five watermarks sit exactly on the branch tip.

That is the loop: the memory worker pushes the watermark to the tip of the
branch, which empties the compaction's measurement window, which stops the
compaction, which is the only thing that would archive.

A watermark match is not text provenance. `a2634c05` holds a compaction
digest — headed "Compacted conversation turns:" — *and* a watermark that
matches a memory job, because the compaction's first pass and the extraction
captured the same branch tip at the same moment. Classifying the seven rows by
text rather than by watermark: **2** hold a compaction digest (`8b14f656` at
version 18 and `a2634c05` at version 1), **4** hold the extraction's prose
with a job-matching watermark, and **1** (`08703e90`) holds prose whose writer
is unattributed.

The `8b14f656` row is a different writer and is dated. Its summary is 789
bytes, headed `Compacted conversation turns:`, and begins with the branch's
*first* visible turn ("Hello — I'm your new bot, Eggbot for now…"); `summary`
and `previous_summary` are byte-identical at version 18. The current
`candidate_summary` picks the `Compacted conversation turns:` header **only
when no summary exists yet** (`crates/eggui-server/src/bots/compaction.rs:549-562`),
i.e. only for a write that creates version 1 — so a version-18 row carrying
that header cannot have come from the current tree. It is consistent with the
schema-54 writer at `44517555` (`e287668^`, the parent of the M016 commit):
that writer digested from the branch root when no summary existed, set the
watermark to the branch tip, and — because its candidate carries the previous
summary truncated to `PREVIOUS_CARRY_BYTES = 2 * 1024` and appends a digest
section only when the closed set holds a visible turn — a closed set of only
wake briefs would reproduce the previous text byte-for-byte, which would leave
`summary` and `previous_summary` identical after 18 writes. That is a code
derivation from the schema-54 candidate, not an executed replay.

The remaining row, `08703e90`, carries a model-written summary and a
watermark two messages behind the tip that matches no memory job and is not a
compaction digest. The available evidence does not identify its writer; there
is no `DELETE FROM memory_jobs` path, so the job that wrote it, if it was a
memory job, no longer exists. This is recorded as unattributed rather than
guessed.

## 3. Why the gap cannot close itself

`crates/eggui-server/src/bots/compaction.rs:149-183`:

``rust
let through = summary.and_then(|summary| summary.through_message_id.as_deref());
let start = through
    .and_then(|id| detail.messages.iter().position(|message| message.id == id))
    .map_or(0, |position| position + 1);
let pending = &detail.messages[start..];
if !threshold_crossed(pending) {
    return None;
}
``

The compaction only ever looks at the messages **after** the watermark. The
covered-but-unarchived prefix is exactly the region **before** the watermark,
so no code path can reach it. The archive writer that would close it,
`Store::archive_prefix` (`crates/eggui-store/src/lib.rs:8311`), walks
backwards from the watermark through the parent chain and would archive the
whole prefix correctly — but it is only reachable from
`apply_conversation_summary_archiving`, which only runs when the compaction
decides to compact.

`Store::archive_branch_through` (`crates/eggui-store/src/lib.rs:8345`) is the
one public API that can close a prefix without writing a summary. It has **no
production caller**: the only call site in the repository is a test
(`crates/eggui-server/src/main.rs:18530`), even though its doc comment claims
it is used "by tests and by an owner-requested close".

## 4. What the migration did, and did not, do

`crates/eggui-store/migrations/0056_archived_message_prefix.sql` adds
`archived_at_ms` and the `messages_branch_live` index, and says so in its
own comment:

> every existing message is live (NULL), so an existing database behaves
> exactly as before until a compaction archives a prefix;

That is an explicit, reasonable migration choice: it adds a column and does not
rewrite history. It is also the assumption that turned out to be false. "Until
a compaction archives a prefix" never arrives for these rows, because the
compaction's trigger window is the post-watermark tail and the watermarks were
already pushed to the branch tips. The migration could not have repaired it
either: a SQL migration cannot walk the parent chain and apply the keep-tail
policy (8 visible turns / 64 KiB, Bots M018) that decides how much of the
prefix may close.

So the inconsistency was already present at schema 54, where a watermark was
only a coverage marker and nothing was ever archived — harmless then. What the
migration did was give the watermark a second meaning, attach it with no
backfill, and leave the writers that move the field untouched. A new meaning
on an old field, with a repair assumption that cannot hold, is where the
defect lives; and the reason it cannot heal itself is in the implementation —
the writers that move the boundary without archiving, and a compaction that
only ever looks after the boundary.

## 5. The two meanings, stated plainly

| meaning | read by | written by | consistent today |
|---|---|---|---|
| **coverage** — the summary describes the turns up to the watermark | `recent_tail` (`crates/eggui-server/src/bots/context.rs:869-876`), provider assembly (`crates/eggui-server/src/main.rs:7724,7806`), the context inspector | any summary writer | yes |
| **archive boundary** — everything up to the watermark is archived and leaves the live read | `get_conversation_branch` live read (`crates/eggui-store/src/lib.rs:10306,10350`), the chat timeline, accounting | **only** `apply_conversation_summary_archiving` | **no** |

M016's own invariant — "the summary watermark and the archived prefix agree"
and "the archive writer is the only component that changes `archived_at_ms`"
(`plans/implementation/bots/018-visible-archive-boundary-and-admission.md`,
§4) — holds for the archive writer and is broken by the other two. Nothing
enforces the invariant at the write site, so the mismatch is silent.

## 6. Recommended correction

Full shape in [Bots M020](../implementation/bots/020-archive-boundary-ownership-and-repair.md);
the durable decision in
[ADR-0034](../adrs/ADR-0034-summary-watermark-owns-the-archive-boundary.md).
In outline:

1. **One owner for the boundary.** The archiving compaction writer becomes the
   only writer of `through_message_id`; the non-archiving writers may install
   summary text but must not move the watermark. This restores M016's
   invariant instead of documenting a second meaning.
2. **A repair pass.** The compaction must also close a prefix that is already
   covered but not archived, **independent of the tail threshold** — otherwise
   the covered prefix stays structurally unreachable. This is the change that
   repairs the live database on the next maintenance pass, and it belongs in
   the compaction module because only it knows the keep-tail policy. No schema
   change.
3. **A regression test** that reproduces the live shape (a watermark moved by a
   non-archiving writer, then a compaction pass) and asserts the prefix closes
   and the live read stays bounded.
4. **Live verification** on the migrated database: the `twentyracoons` branch
   shows an archived prefix, its live read drops from 351 rows / 1.91 MB to the
   keep-tail, and the format-11 export carries the summary and the archived
   markers together.

Alternatives that were considered and are recorded in the ADR: keeping one
field with two meanings and only adding the repair pass (leaves the invariant
unenforced and the defect one writer away from returning); splitting the
coverage watermark from the archive boundary into two columns (schema 57, a
wider change that this plan does not need); and dropping the memory worker's
conversation summary entirely (loses a model summary the owner paid for).

## 7. What is verified, and what is not

Verified by direct reads of the live database and of the code at the cited
lines: the zero archived count; the 392 covered-but-unarchived messages; the
per-branch pending windows and their distance to the thresholds; the watermark
provenance for 6 of 7 rows by SQL join against `memory_jobs`; the full writer
inventory of `conversation_summaries` in both the current and the schema-54
tree; the absence of a production caller for `archive_branch_through`; the
schema-54 candidate's header and carry behaviour, read from `44517555`.

Not verified: the writer of the `08703e90` row (§2); whether any other
database upgraded from schema 54 has the same shape (this was inspected on one
live database only); and the behaviour of the proposed repair — it is not
implemented, so no gate has been run against it.

Two subagent explorations of this question were started and both were lost by
the harness before producing output, so every claim above was established from
direct reads instead. `tools.grep` with a directory path was also found to
skip `crates/` in this repository and miss real call sites, so the writer
inventories above were cross-checked with `git grep`.
