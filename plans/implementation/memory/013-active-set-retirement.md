# Memory M013 — Active-set eligibility without deletion

Status: **blocked** on [M011](011-ranked-agent-memory-reads.md) and [M012](012-time-scoped-retrieval-and-key-expansion.md). No schema is proposed. Repository baseline `fd9f245`, schema 46.
Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md).
Applicable decisions: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md). M008 closed consolidation as archive-by-supersession and left automated pruning unplanned. This plan is not that pruning.
Primary class: quality.

## 1. Objective

Keep thousands of true but unused memories addressable without letting them compete in the ordinary 8–12 KiB window. Ordinary retrieval skips a row that has not been used, is not pinned, is not a profile, is not owner-edited, and is not sensitive, after a long unused interval. The row stays `active`. The manager, export, and an explicit history query still return it. Nothing is deleted.

## 2. Readiness and dependencies

HARD: M011 and M012 closed, each with a closure record. Eligibility must be measured after ranked reads and the time filter exist, or a recall change cannot be attributed.

INTERFACE: `retrieve_memories_with_policy_parts`, `last_used_at_ms`, `use_count`, the pinned and profile segments.

OPERATIONAL: Standard `memory_eval` must be re-run. The Large corpus is opt-in and should be run if the machine can; a skip is recorded, not treated as a pass of the scale question.

## 3. Inspected current-state evidence

- Consolidation archives duplicates by supersession and never deletes. It does not retire a true row that is merely unused.
- Ordinary retrieval already excludes superseded rows unless the query is temporal. `last_used_at_ms` affects the recency weight only. An unused row from a year ago still competes if its tokens match.
- The roadmap's remaining risk is unbounded growth inside a fixed block, not disk. M010 measured paraphrase recall falling from `0.955` at 612 items to `0.864` at 4,436 items.
- Automated pruning was deliberately not planned because a deleted row needs an owner restore. This plan avoids that by not changing `status` and not deleting.

## 4. Invariants and non-goals

Invariants:

- No row is deleted, superseded, or rewritten by this pass.
- Pinned, `kind='profile'`, `user_edited`, and sensitive rows are always eligible.
- A temporal or history query does not apply the unused exclusion.
- The memory manager and export list the row. Only ordinary prompt retrieval and `memory_search` apply the exclusion.
- Scope isolation and the M004 thresholds are unchanged. A miss stops the milestone and does not authorize embeddings.
- The exclusion is deterministic from stored timestamps and the run clock. No model call.

Non-goals:

- Owner-facing restore as a new action. Nothing was archived.
- A new `status` value or a memories-table rebuild.
- Changing ranking weights.
- Hiding a row the owner pinned or edited, however old.
- Treating this exclusion as evidence that lexical retrieval has failed.

## 5. Expected changes

No migration. Ordinary candidate SQL gains a predicate: exclude a row when `last_used_at_ms` is older than 180 local days, or null and `updated_at_ms` is older than 180 local days, and the row is not pinned, not profile, not user-edited, and not sensitive. The interval is a named constant, not a setting, until an owner control is separately planned.

The predicate is off for temporal queries and for the manager list. A closure record states the constant and the measured Standard numbers before and after.

## 6. Ordered work packages

1. Predicate and tests, including the protected classes and the temporal bypass.
2. Confirm the manager and export are unfiltered by it.
3. Standard `memory_eval` remeasure. Stop if the gate is missed.
4. Docs. Say this is eligibility, not pruning.

## 7. Crash, cancel, error and concurrency semantics

The predicate is a read. It cannot lose a row. A clock skew that excludes a row is recovered on the next run when the clock is sane; the row was never written. No job, no lock.

## 8. Migration and compatibility

No migration. Import and export are unchanged. A deployment that rolls back the server immediately returns the old candidate set, because no row was modified.

## 9. Focused tests

- An unused 200-day fact is absent from an ordinary query and present in the manager list and in a temporal query.
- A pinned unused fact, a profile fact, an owner-edited fact, and a sensitive fact remain eligible.
- A fact used yesterday remains eligible.
- The predicate does not delete or supersede.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server memory_eval -- --test-threads=1
```

The eval corpus inserts fresh rows, so the predicate must not change Standard numbers. If it does, the fixture clock or the predicate is wrong, and the milestone stops.

## 11. Documentation

`architecture/memory.md` states the 180-day ordinary-retrieval exclusion, the protected classes, and that the row remains active and exportable. The M008 sentence about pruning stays true: this plan did not add pruning.

## 12. Acceptance criteria

1. Ordinary retrieval skips only the defined unused class, and the manager still lists those rows.
2. No deletion, no status change, no schema change.
3. Standard `memory_eval` is unchanged and still inside the M004 thresholds.
4. M014 is not started from this result.

## 13. Stop conditions

Stop if the exclusion needs a new status, a delete, or a weight change. Stop if the only failing tests are fresh eval rows being hidden. Do not lower the unused interval to make a test pass without recording why 180 days was wrong.

## 14. Closure and handoff

Closure record: `plans/closure/memory/013-status.md`. Do not promote M014. A later owner control for the interval is a separate plan.
