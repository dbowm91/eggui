# Bots M021 — Summary writer ownership

Status: **blocked** on [ADR-0035](../../adrs/ADR-0035-summary-writer-ownership.md)
(**proposed, not accepted**) and on [Bots M020](../../implementation/bots/020-archive-boundary-ownership-and-repair.md)
(**blocked** on [ADR-0034](../../adrs/ADR-0034-summary-watermark-owns-the-archive-boundary.md),
also proposed). An ADR is not self-accepted, so this plan authorizes no
implementation until the owner accepts ADR-0035 and Bots M020 closes. No
schema.
Repository baseline `8d6a202`, schema 56.
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
Applicable decisions: [ADR-0032](../../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md)
(accepted), [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md)
(additive contract changes only).
Research: [2026-11-30 summary watermark and archive boundary](../../research/2026-11-30-summary-watermark-archive-boundary-defect.md).
Primary class: corrective.

## 1. Objective

Give one component one continuity slot. The compaction owns
`conversation_summaries`; the extraction worker may seed a branch the
compaction has never compacted and never overwrites a compaction's summary.
After this plan:

- the compaction's rolling summary — the commitment handoff M016 shipped — is
  no longer replaced by the extraction's prose;
- the extraction still provides continuity on a branch below the compaction
  threshold, and its seeded prose is carried into the compaction's first
  digest;
- the agent-memory node "Conversation summary" mirrors the compaction's rolling
  summary instead of whichever writer ran last;
- a skipped extraction write is counted, not silent;
- no schema change, no message deleted or rewritten, no change to the prompt's
  sections or the client contract.

## 2. Readiness and dependencies

HARD: ADR-0035 accepted; Bots M020 closed (the write-site rule that a
non-archiving write cannot move the watermark — this plan's rule is a
refinement of it, and both belong to the same write site); Bots M016 closed
(the compaction, the archive writer and the drift guard).

INTERFACE: `apply_conversation_summary` and
`apply_conversation_summary_inner` in
`crates/eggui-store/src/lib.rs`; the extraction worker's summary write in
`crates/eggui-server/src/memory_worker.rs:893`;
`agent_memory::upsert_conversation_node` in
`crates/eggui-store/src/agent_memory.rs:746`; the compaction's candidate
builder in `crates/eggui-server/src/bots/compaction.rs:549`.

SOFT: none.

OPERATIONAL: the browser gate is a regression gate only — no client surface
changes.

ADR: [ADR-0035](../../adrs/ADR-0035-summary-writer-ownership.md).
If the review prefers the separate-slot shape (ADR-0035 alternative A), amend
ADR-0035 and re-scope this plan rather than shipping a hybrid.

## 3. Inspected current-state evidence

- Two writers, one row: the compaction through
  `apply_conversation_summary_archiving`
  (`crates/eggui-server/src/bots/compaction.rs:210,226,239,512`) and the
  extraction worker through `apply_conversation_summary`
  (`crates/eggui-server/src/memory_worker.rs:893`). Both target the same
  (conversation, branch) key, and the extraction's write replaces the text.
- Live database: 2 of the 7 summary rows hold the compaction's digest (headed
  "Compacted conversation turns:" — `8b14f656` at version 18 and `a2634c05` at
  version 1), 4 hold the extraction's prose with a watermark that matches a
  `memory_jobs.through_message_id`, and 1 (`08703e90`) holds prose whose
  writer is unattributed. A watermark match is not text provenance:
  `a2634c05` has a compaction digest and a job-matching watermark, because the
  compaction and the extraction captured the same branch tip at the same
  moment. The `twentyracoons` branch has 6 extraction jobs and 18 compaction
  writes.
- `crates/eggui-store/src/lib.rs:8268`: the non-archiving writer rotates
  `previous_summary` and replaces the summary text, so the compaction's digest
  moves to `previous_summary` and is overwritten by the next compaction's
  carry — the commitment handoff is lost between them.
- `crates/eggui-store/src/agent_memory.rs:746-778`: the node id is
  `summary:conversation:{agent_id}:{conversation_id}:{branch_id}` for every
  writer, so the extraction's write overwrites the node too. The node has no
  consumer outside the eval harness, so it is a mirror, not a channel.
- `architecture/bots.md`: "the installed rolling summary" and "the compaction
  job uses that drift guard" — the row is documented as the compaction's.
- M016's plan recorded the live symptom and the closure did not carry it: "Live
  data: conversation `8b14f656` has 1,904,598 bytes in 349 messages; summary
  version 18 is 789 B with watermark `64a7683f`. The summary has no effect on
  the stored size or the load."

## 4. Why the original tests missed it

Every M016 fixture installed the summary through the archiving writer, and the
extraction path was never exercised against an existing compaction summary, so
the clobbering had no test to fail. The plan observed the live row — 349
messages, a version-18 summary and a watermark — and concluded that the
summary "has no effect on the stored size or the load", which is true and
which is the symptom of this defect, but it was read as a property of the
summary rather than as evidence that the summary and the archived prefix
disagree. The closure record's "Measured limits" lists the model handoff, the
export flag and the archive-contiguity limit, but not this one. The corrective
references [Bots M016](../../implementation/bots/016-closed-prefix-compaction.md)
and [Bots M020](../../implementation/bots/020-archive-boundary-ownership-and-repair.md)
for that reason.

## 5. Invariants and non-goals

Invariants:

- No owner message is deleted or rewritten.
- The compaction's rolling summary reaches the prompt; the extraction never
  replaces it.
- The extraction still seeds a branch no compaction has claimed.
- A skipped write is counted.
- The prompt's sections, budgets and the client contract do not change.
- The extraction's memories, jobs and diagnostics keep their current shape
  apart from the new skip count.

Non-goals:

- Composing the extraction's note as a second prompt section.
- A separate slot for the extraction's note (ADR-0035 alternative A).
- Giving the extraction's note a coverage watermark of its own.
- Changing the extraction's memory scope, cadence or model.
- Any change to portable format 11.

## 6. Expected changes

Code:

- the store's summary writers — a non-archiving write may install text only on
  a row with no watermark, and it may not create or move a watermark (the
  M020 rule) nor replace a compaction's text (this plan's rule);
- the extraction worker — it skips and counts the write when the branch is
  already claimed, and it stops mirroring its text onto the "Conversation
  summary" node;
- the agent-memory node mirror — it reflects the compaction's rolling summary.

Storage: none. No migration, no column, no row rewrite.

Protocol: none. No route, field, error code or generated type changes.

Security: none.

## 7. Work packages

**WP1 — the store decides who owns the slot.**
Extend the write-site rule from M020: a non-archiving summary write may install
text only when the row carries no watermark, and it may not create or move a
watermark. The rule is enforced in the transaction, so a race between an
extraction and a compaction is settled by the store, not by the caller.
Independently verifiable: a store test asserts that a non-archiving write on an
unclaimed row installs text with a null watermark, that the same write on a
claimed row is refused, and that neither write moves a watermark.

**WP2 — the extraction worker skips and counts.**
The extraction's summary write consults the row: if the branch is claimed, the
write is skipped and a counter is incremented in the extraction's diagnostics,
so a branch that keeps the compaction's summary is auditable. Independently
verifiable: the memory-worker tests assert both the skip and the count.

**WP3 — the node mirror follows the owner.**
The "Conversation summary" node mirrors the compaction's rolling summary; the
extraction's write does not overwrite it. Independently verifiable: a store
test asserts the node text equals the compaction's summary after an extraction
has run.

**WP4 — the compaction's first digest carries the seeded prose.**
The existing 2 KiB previous-summary carry already does this; the plan proves
it rather than changing it. Independently verifiable: a server test seeds a
branch with an extraction summary, compacts it, and asserts the first digest
carries the seeded prose.

**WP5 — the end-to-end ownership test.**
One test that states the invariant: after any sequence of extraction and
compaction writes, the row's text is the compaction's rolling summary and the
extraction's text is either the seed or absent. It must fail on the pre-WP1
tree and pass after WP1 and WP2.

## 8. Crash, cancel, error and concurrency semantics

- The rule is enforced inside the store transaction, so a concurrent
  extraction and compaction cannot both claim the branch: one transaction
  commits and the other sees the watermark.
- A crash before the extraction's commit leaves the row exactly as it was; the
  job is retried under the existing job policy and re-decides on the retry.
- A drift-guard refusal on a compaction leaves the row and the archive
  untouched, exactly as M016 records.
- A skipped extraction write is a success for the job: the extraction produced
  its memories, and the branch already carries a summary.
- No scheduler, cadence or lease changes.

## 9. Migration and compatibility

No schema change and no `SCHEMA_VERSION` change. The rule applies to the
7 live rows immediately: all of them carry a watermark, so the extraction stops
writing to those branches, which is the intended end state. No data is
rewritten, and the rollback path is the existing pre-schema-56 backup.

Portable bundles are unchanged: the row's shape and the format-11 bundle are
identical, and a compacted branch exports as one.

## 10. Tests

Focused:

- store: a non-archiving write installs text on an unclaimed row with a null
  watermark; the same write on a claimed row is refused; neither write moves a
  watermark; the agent-memory node mirrors the compaction's summary;
- server: the extraction skips and counts on a claimed branch; the extraction
  seeds an unclaimed branch; the compaction's first digest carries the seeded
  prose; the commitment handoff survives an extraction;
- server: the end-to-end ownership test of WP5.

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

The web gate is a regression gate only; no client behaviour changes, so no
browser gate is required unless the context inspector's wording changes.

## 11. Docs

- the closure record for this plan, with the requirements-to-evidence matrix,
  the exact commands and results, the known risks (the extraction's note is
  dropped on a claimed branch) and the recommendation;
- the bots roadmap and the registry, on closure;
- a line in `architecture/bots.md` recording that the row has one owner and
  that the extraction seeds it.

## 12. Acceptance

- The compaction's digest is present after an extraction has run on the same
  branch, and a test proves it.
- The extraction seeds a branch no compaction has claimed, and the seeded
  prose is carried into the compaction's first digest.
- A skipped extraction write is counted.
- The agent-memory node mirrors the compaction's summary.
- No schema change, no row rewrite, no message deleted.
- The full gate set is green, and the closure record states the exact commands
  and results.

## 13. Stop conditions

Stop and re-scope if:

- the seeding rule turns out to leave a branch with no continuity artifact
  below the compaction threshold — that is ADR-0035 alternative B, which is
  rejected, and the rule must be amended instead;
- the store's write-site rule turns out to need a schema change — stop and
  amend ADR-0034 or ADR-0035 rather than shipping an unreviewed schema change;
- the commitment handoff still does not reach the prompt after the change —
  the cause is in the composition, not the row, and must be re-researched
  rather than patched here;
- a claimed branch turns out to need the extraction's note for retrieval — that
  is ADR-0035 alternative A, which needs a schema change and a new plan.

## 14. Closure evidence and handoff

On close, write `plans/closure/bots/021-status.md` with: the implementation
commits; a requirements-to-evidence matrix; the exact commands and their
results; the migration impact (none); the known risks (the extraction's note
is dropped on a claimed branch; the extraction's skip count is new and must be
surfaced in the Memory panel if the owner wants it visible); and a
recommendation of `closed | conditionally closed | blocked | corrective pass
required`. Update the bots roadmap and the registry on closure.

Handoff notes: the ownership rule belongs in the store, because the store is
the only place that can settle a race between an extraction and a compaction;
the skip count belongs in the extraction's existing diagnostics, because that
is where the rest of its accounting lives; and the node mirror belongs in the
store's node writer, because it is written in the same transaction as the
summary.
