# Memory M012 — closure record

Status: **closed.**

Implementation commit: `56834cf` (`feat(memory): resolve time windows and expand
retrieval keys`). No schema change; schema stays 46. Retrieval version stays 4.

Plan: [Memory M012](../../implementation/memory/012-time-scoped-retrieval-and-key-expansion.md).

## What changed

- `memory_time_window` resolves the first time phrase in the prompt, then in the
  recent turns, against the run clock. `last week`, `last month` and
  `last year` are 7/30/365-day rolling windows; `last <month>` is that month's
  most recent completed occurrence; a four-digit year is that calendar year.
- `collect_memory_candidates` adds a half-open validity-overlap predicate
  before ranking. The temporal-history flag is unchanged and independent.
- `expand_memory_keys` adds grounded entity names and a `YYYY-MM` token to
  `retrieval_keys` on owner writes, extraction writes and applied proposals.
  Keys stay within the existing 1,024-byte column; an over-budget token is
  skipped and the row is still stored.
- `backfill_memory_keys` recomputes keys for one scope, updates only
  `retrieval_keys`, is idempotent and refuses to run while memory is paused.
  The maintenance worker runs it after a successful consolidation, so existing
  scopes converge without a new job kind or migration.

## Divergence from the plan

The plan described the window as a pure validity overlap. Measurement showed
that rule loses a legitimate historical answer: the regression probe
`temporal-year` asks "What database did the portal use in 2023?" about a row
whose content is "In 2023 the portal used MySQL." but whose recorded validity is
the write and supersession time. A 2023 window excluded it and the regression
slice fell from `1.000` to `0.960` recall@5.

The implemented rule keeps a row in range when its own title, content or
retrieval keys name the requested period, even when its recorded validity does
not overlap. Memory validity records when a memory was written, not when the
event happened, so a row that names "2023" or "March" is evidence about that
period regardless of its write date. The escape hatch does not weaken the
focused case: a July row that never says "March" is still excluded from a
"last March" query. The measured numbers returned to the pre-change values.

## Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. A resolvable phrase restricts candidates; an unresolvable phrase does not empty the query | `memory_window_tests::last_march_excludes_a_later_row_with_the_same_noun`, `time_phrases_resolve_against_the_run_clock`, `an_unresolvable_phrase_keeps_the_unfiltered_query` |
| 2. New writes carry grounded entity and month keys; content is unchanged | `write_keys_gain_grounded_entities_and_the_validity_month` asserts the entity, the `YYYY-MM` token, the absent ungrounded entity and the untouched content |
| 3. Standard `memory_eval` still meets the M004 thresholds | Metric block below; paraphrase recall@5 `0.955`, miss rate `0.045` |
| 4. No embedding crate, network fetch or retrieval-version bump | `MEMORY_RETRIEVAL_VERSION` unchanged at 4; no dependency added; no network call |

Additional focused checks: `key_backfill_is_idempotent_and_refuses_a_paused_store`
and `key_expansion_never_bypasses_the_credential_refusal`. A wake brief token or
any prompt term that is not present in grounded text cannot become a key.

## Commands and results

```sh
cargo test --offline -p eggui-store -- --test-threads=1
# 261 passed; 0 failed

cargo test --offline -p eggui-server -- --test-threads=1
# 888 passed; 0 failed; 4 ignored

cargo test --offline -p eggui-server memory_evaluation_corpus_reports_m007_metrics -- --test-threads=1 --nocapture
# scenarios=163 answerable=139 paraphrase=22 adversarial=12 stored_items=612
# recall@5=0.905 recall@10=0.906 mrr@10=0.828
# paraphrase_recall@5=0.955 paraphrase_recall@10=0.955 paraphrase_miss_rate=0.045
# adversarial_recall@5=0.000
# ie=1.000 mr=1.000 ku=1.000 tr=1.000 abs=1.000 bot=1.000
# scope_leaks=0 stale_current_hits=0 max_block_bytes=4042
# slice regression: recall@5=1.000 recall@10=1.000

cargo clippy --offline -p eggui-store -p eggui-server --all-targets -- -D warnings
# clean

cargo fmt --all -- --check
# clean
```

The large corpus was not re-run. The Standard gate is the plan's acceptance
surface; the change is lexical and does not touch the scorer.

## Migration and compatibility

No migration. Existing rows keep their keys and remain valid; the backfill is
optional for correctness because new writes already carry expanded keys. Export
and import are unchanged because `retrieval_keys` is already portable. A
rollback returns the previous candidate set without a data repair.

## Known risks and limits

- `last month` is a rolling 30 days and `last year` a rolling 365 days, not a
  calendar month or year. Calendar precision exists only for an explicit year
  or a month name.
- The period-label escape hatch keeps a row that names the period even when its
  validity says otherwise. That is deliberate for a memory store whose validity
  is write time; a later event-time field would make the overlap exact.
- The backfill scans at most 500 rows per maintenance pass, ordered by id, and
  runs after consolidation. A very large scope converges over several passes.
- Key expansion is bounded by the existing 1,024-byte column; a row with many
  grounded entities may skip later tokens.

## Recommendation

**Closed.** Acceptance criteria 1–4 hold, the Standard gate is unchanged from
baseline, and the divergence is measured and recorded. Handoff: M013 may now
exclude long-unused rows, because ranked reads and the time filter exist and
have their own closure records. M014 remains blocked.
