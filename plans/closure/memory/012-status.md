# Memory M012 — closure record

> **Reconciliation note (2026-12-20).** Two memory milestone series used the same numbers. Both closure records are kept below: the Space/bot-memory line first, then the parallel memory-audit line. The audit line's migrations were merged after Space migration 0071 and renumbered: `0047`→`0072`, `0048`→`0073`, `0049`→`0074`, `0050`→`0075`, `0051`→`0076`, `0052`→`0077`, `0053`→`0078`; the merged schema is 78. Schema and migration numbers inside each historical record refer to the tree it was written on unless marked merged.

## Space line — Time-scoped retrieval and key expansion

Status: **closed.**

Implementation commit: `56834cf` (`feat(memory): resolve time windows and expand
retrieval keys`). No schema change; schema stays 46. Retrieval version stays 4.

Plan: [Memory M012](../../implementation/memory/012-time-scoped-retrieval-and-key-expansion.md).

### What changed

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

### Divergence from the plan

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

### Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. A resolvable phrase restricts candidates; an unresolvable phrase does not empty the query | `memory_window_tests::last_march_excludes_a_later_row_with_the_same_noun`, `time_phrases_resolve_against_the_run_clock`, `an_unresolvable_phrase_keeps_the_unfiltered_query` |
| 2. New writes carry grounded entity and month keys; content is unchanged | `write_keys_gain_grounded_entities_and_the_validity_month` asserts the entity, the `YYYY-MM` token, the absent ungrounded entity and the untouched content |
| 3. Standard `memory_eval` still meets the M004 thresholds | Metric block below; paraphrase recall@5 `0.955`, miss rate `0.045` |
| 4. No embedding crate, network fetch or retrieval-version bump | `MEMORY_RETRIEVAL_VERSION` unchanged at 4; no dependency added; no network call |

Additional focused checks: `key_backfill_is_idempotent_and_refuses_a_paused_store`
and `key_expansion_never_bypasses_the_credential_refusal`. A wake brief token or
any prompt term that is not present in grounded text cannot become a key.

### Commands and results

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

### Migration and compatibility

No migration. Existing rows keep their keys and remain valid; the backfill is
optional for correctness because new writes already carry expanded keys. Export
and import are unchanged because `retrieval_keys` is already portable. A
rollback returns the previous candidate set without a data repair.

### Known risks and limits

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

### Recommendation

**Closed.** Acceptance criteria 1–4 hold, the Standard gate is unchanged from
baseline, and the divergence is measured and recorded. Handoff: M013 may now
exclude long-unused rows, because ranked reads and the time filter exist and
have their own closure records. M014 remains blocked.

---

## Audit line — Retrieval scale and ranking hardening

Status: **closed with v5 opt-in only** (evidence recorded 2026-12-17).

Plan: [Memory M012](../../implementation/memory/012-retrieval-scale-and-ranking-hardening.md). Architecture: [Scoped memory](../../../architecture/memory.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: `0048_memory_retrieval_v5.sql`.

### Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| v5 is opt-in, scope-partitioned, monotonic, and its second pass is repeatable. | Store test `retrieval_v5_is_opt_in_scope_partitioned_monotonic_and_second_pass_is_repeatable`; package suite passed. | v4 remains the default; v5 setting is `0`. |
| Exposure without a citation is not treated as citation recency. | `injection_without_citation_is_not_recent_but_citation_is`. | No live provider calls were made in retrieval. |
| Search/open boundaries and paging remain stable across unified object types. | `unified_index_search_open_paging_and_subject_boundaries_are_stable`. | M013 also owns unified-index scope coverage. |
| Prompt packing remains byte-bounded on oversized fixture input. | 40 oversized chat items produced an 8,192-byte block with 2 sources; existing server assertion checks 329-byte header+footer and `MEMORY_BLOCK_BYTES - total == 267`. | Fixture/cap evidence, not a worst-case guarantee. |
| No dense retrieval/default-version change is authorized. | `MEMORY_RETRIEVAL_VERSION = 4`; v5 flag default-off; M004 remains unauthorized. | M015 evaluation is in [015-status](015-status.md); v5 stays default-off. |

### Implementation files

- `crates/eggui-store/migrations/0048_memory_retrieval_v5.sql` and `crates/eggui-store/src/lib.rs`.
- M012 modifies retrieval/accounting in the store; no owner HTTP route or web setting toggle is claimed.

### Executed validation

| Command | Observed result |
|---|---|
| `cargo fmt -p eggui-store -- --check` | Passed. |
| `cargo clippy -p eggui-store --all-targets --locked -- -D warnings` | Passed. |
| `cargo test -p eggui-store --locked` | Passed on the final schema-53 tree: 266 unit tests, 11 `memory_awareness_retrieval` integration tests, 9 `memory_lifecycle` integration tests. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 1,256 passed, 0 failed, 7 ignored across 7 test binaries (22 core, 0 empty, 31 integrations, 917 server / 7 ignored, 266 store unit, 11 awareness retrieval, 9 lifecycle). Supersedes the earlier pre-M015 server-only run that recorded one failure. |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed on the final tree: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` / `... run build` | Final unit suite passed: 102 files, 1,054 tests; build passed (`✓ built in 5.87s`, existing >500 kB chunk warning). |

M015 months-scale evaluation is closed at [015-status](015-status.md); it measured M004 remains unauthorized, v5 paraphrase recall 0.000, the 50k awareness target met, and 50k fact v4 / unified search misses. The workspace run above is on the final schema-53 tree.

### M016 corrective evidence

The 2026-12-18 corrective pass [Memory M016](016-status.md) made
`rebuild_memory_index` rebuild `memory_fts` and `memory_fts_v5` in one
transaction with rollback, and kept v4 ranking, weights, candidate caps,
`MEMORY_RETRIEVAL_VERSION = 4` and v5 default-off unchanged. Migration
`0053_memory_awareness_upper_index.sql` adds the awareness covering indexes
and `SCHEMA_VERSION = 53`; export format 10 still omits derived indexes.
Focused `retrieval_v5_is_opt_in_scope_partitioned_monotonic_and_second_pass_is_repeatable`
and `memory_lifecycle_rebuilds_both_indexes_idempotently_and_rolls_back` pass;
the final workspace run is recorded below and in [016-status](016-status.md).
