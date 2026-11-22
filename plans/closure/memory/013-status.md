# Memory M013 — closure record

Status: **closed.**

Implementation commit: `2345bcc` (`feat(memory): exclude long-unused rows from
ordinary retrieval`). No schema change; schema stays 46. Retrieval version stays
4.

Plan: [Memory M013](../../implementation/memory/013-active-set-retirement.md).

## What changed

- `MEMORY_UNUSED_RETENTION_DAYS = 180` is a named constant, not a setting.
- The ordinary candidate SQL in `collect_memory_candidates` excludes a row when
  `coalesce(last_used_at_ms, updated_at_ms)` is older than 180 days, unless the
  row is pinned, `kind='profile'`, `user_edited=1` or
  `sensitivity='sensitive'`.
- The exclusion is applied only by ordinary prompt retrieval and
  `memory_search` (both call `retrieve_memories_with_policy_parts`). A temporal
  or history query bypasses it, and the extraction contradiction window passes
  `exclude_unused=false`.
- No row is deleted, superseded, rewritten or given a new status. `list_memories`
  (the manager), export and the temporal query are untouched.

## Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. Ordinary retrieval skips only the defined unused class; the manager still lists those rows | `memory_eligibility_tests::an_unused_row_leaves_ordinary_retrieval_but_stays_active_and_listed`; `pinned_profile_owner_edited_and_sensitive_rows_stay_eligible` |
| 2. No deletion, no status change, no schema change | The same tests assert both rows remain `active` and the manager length is unchanged; no migration was added |
| 3. Standard `memory_eval` is unchanged and inside the M004 thresholds | Metric block below, identical to the M011 and M012 baseline |
| 4. M014 is not started from this result | No embedding dependency, table, job or model call was added |

## Fixture correction

The consolidation unit fixture passed epoch-scale timestamps (1000, 2000) to
`create_consolidation_candidate`. Under a 180-day wall-clock rule those rows are
1970-era and were correctly excluded, which made
`retrieval_excludes_consolidated_duplicates` fail. The helper now anchors its
offset one minute before the run clock, preserving the ordering the test
intends. This is a test-fixture correction, not a product-behaviour change.
The M011 ranking fixture was updated the same way: it now backdates two days,
not to the epoch.

## Commands and results

```sh
cargo test --offline -p eggui-store -- --test-threads=1
# 263 passed; 0 failed

cargo test --offline -p eggui-server -- --test-threads=1
# 888 passed; 0 failed; 4 ignored

cargo test --offline -p eggui-server memory_evaluation_corpus_reports_m007_metrics -- --test-threads=1 --nocapture
# scenarios=163 answerable=139 paraphrase=22 adversarial=12 stored_items=612
# recall@5=0.905 recall@10=0.906 mrr@10=0.828
# paraphrase_recall@5=0.955 paraphrase_recall@10=0.955 paraphrase_miss_rate=0.045
# ie=1.000 mr=1.000 ku=1.000 tr=1.000 abs=1.000 bot=1.000
# scope_leaks=0 stale_current_hits=0 max_block_bytes=4042
# slice regression: recall@5=1.000 recall@10=1.000

cargo clippy --offline -p eggui-store -p eggui-server --all-targets -- -D warnings
# clean

cargo fmt --all -- --check
# clean
```

The Large corpus was not re-run. The Standard corpus inserts fresh rows, so the
predicate must not move it; it did not.

## Migration and compatibility

No migration. Import and export are unchanged. A deployment that rolls back the
server immediately returns the previous candidate set, because no row was
modified.

## Known risks and limits

- `memory_search` also hides an unused row, so the model cannot find it by
  search. The owner can still find it in the manager, in an export, or through a
  temporal/history query. That is the plan's intended split, but it is a real
  discoverability limit for a row that was important long ago.
- 180 days is fixed. There is no owner control; the plan makes that a separate
  future milestone.
- Clock skew can hide a row for one run. Nothing is written, so a sane clock
  restores it.
- The exclusion is deterministic from stored timestamps and the run clock; no
  model call and no ranking-weight change.

## Recommendation

**Closed.** Acceptance criteria 1–4 hold, the Standard numbers are unchanged, and
nothing was deleted. Handoff: M014 remains blocked on ADR-0030 and the unmet M004
gate; this milestone is not evidence that lexical retrieval has failed.
