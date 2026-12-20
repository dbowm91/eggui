# Memory M013 — closure record

> **Reconciliation note (2026-12-20).** Two memory milestone series used the same numbers. Both closure records are kept below: the Space/bot-memory line first, then the parallel memory-audit line. The audit line's migrations were merged after Space migration 0071 and renumbered: `0047`→`0072`, `0048`→`0073`, `0049`→`0074`, `0050`→`0075`, `0051`→`0076`, `0052`→`0077`, `0053`→`0078`; the merged schema is 78. Schema and migration numbers inside each historical record refer to the tree it was written on unless marked merged.

## Space line — Active-set eligibility without deletion

Status: **closed.**

Implementation commit: `2345bcc` (`feat(memory): exclude long-unused rows from
ordinary retrieval`). No schema change; schema stays 46. Retrieval version stays
4.

Plan: [Memory M013](../../implementation/memory/013-active-set-retirement.md).

### What changed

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

### Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. Ordinary retrieval skips only the defined unused class; the manager still lists those rows | `memory_eligibility_tests::an_unused_row_leaves_ordinary_retrieval_but_stays_active_and_listed`; `pinned_profile_owner_edited_and_sensitive_rows_stay_eligible` |
| 2. No deletion, no status change, no schema change | The same tests assert both rows remain `active` and the manager length is unchanged; no migration was added |
| 3. Standard `memory_eval` is unchanged and inside the M004 thresholds | Metric block below, identical to the M011 and M012 baseline |
| 4. M014 is not started from this result | No embedding dependency, table, job or model call was added |

### Fixture correction

The consolidation unit fixture passed epoch-scale timestamps (1000, 2000) to
`create_consolidation_candidate`. Under a 180-day wall-clock rule those rows are
1970-era and were correctly excluded, which made
`retrieval_excludes_consolidated_duplicates` fail. The helper now anchors its
offset one minute before the run clock, preserving the ordering the test
intends. This is a test-fixture correction, not a product-behaviour change.
The M011 ranking fixture was updated the same way: it now backdates two days,
not to the epoch.

### Commands and results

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

### Migration and compatibility

No migration. Import and export are unchanged. A deployment that rolls back the
server immediately returns the previous candidate set, because no row was
modified.

### Known risks and limits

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

### Recommendation

**Closed.** Acceptance criteria 1–4 hold, the Standard numbers are unchanged, and
nothing was deleted. Handoff: M014 remains blocked on ADR-0030 and the unmet M004
gate; this milestone is not evidence that lexical retrieval has failed.

---

## Audit line — Unified agent memory retrieval and context

Status: **closed** (evidence recorded 2026-12-17).

Plan: [Memory M013](../../implementation/memory/013-unified-agent-memory-retrieval.md). Architecture: [Scoped memory](../../../architecture/memory.md); [Agents](../../../architecture/agents.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: `0049_memory_unified_index.sql`.

### Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| Facts, episodes and summaries share stable search/open paging and subject boundaries. | Store test `unified_index_search_open_paging_and_subject_boundaries_are_stable`; package suite passed. | The named test covers fixture boundaries; no broader corpus guarantee is claimed. |
| Agent context is query-conditioned and stays within the subject and budget. | `agent_memory_context_retrieves_old_relevant_artifacts_within_scope_and_budget`. | Fixture-selected content, not a broad corpus guarantee. |
| Root bot context includes its own summary, not descendants. | Fixture measurements: bot memory section 995 bytes / snapshot 992 bytes; root bot project-summary fixture 869 bytes. | These are fixture byte sizes only. |
| Persistent agent context is bounded. | Fixture rendered block 830 bytes / selected context 583 bytes. | Not a worst-case guarantee. |
| v4 behavior and provider boundary are retained. | `MEMORY_RETRIEVAL_VERSION = 4`; v5 stays off; no live provider calls in retrieval. | M004 remains unauthorized. |

### Implementation files

- `crates/eggui-store/migrations/0049_memory_unified_index.sql`, `crates/eggui-store/src/lib.rs`, and `src/agent_memory.rs`.
- `crates/eggui-server/src/main.rs`, `src/agents.rs`, and `src/bots/context.rs`.
- `architecture/agents.md` already documents the M013 agent-memory behavior; no duplicate note was added.

### Executed validation

| Command | Observed result |
|---|---|
| `cargo fmt -p eggui-store -- --check` | Passed. |
| `cargo clippy -p eggui-store --all-targets --locked -- -D warnings` | Passed. |
| `cargo test -p eggui-store --locked` | Passed on the final schema-53 tree: 266 unit tests, 11 `memory_awareness_retrieval` integration tests, 9 `memory_lifecycle` integration tests. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 1,256 passed, 0 failed, 7 ignored across 7 test binaries (22 core, 0 empty, 31 integrations, 917 server / 7 ignored, 266 store unit, 11 awareness retrieval, 9 lifecycle). Supersedes the earlier pre-M015 server-only run that recorded one failure. |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed on the final tree: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` / `... run build` | Final unit suite passed: 102 files, 1,054 tests; build passed (`✓ built in 5.87s`, existing >500 kB chunk warning). |

M015 months-scale evaluation is closed at [015-status](015-status.md). Agents 004 consumes the unified per-span summary objects.

### M016 corrective evidence

The 2026-12-18 corrective pass [Memory M016](016-status.md) fixed rendered
agent context ids to one `mem:` / `episode:` / `summary:` prefix and a
round-trip `memory_open`, selected the root bot `project_summary_version` from
the current level-2 project summary node, and made bot `memory_search` and
`memory_open` agree on inherited global scope while foreign ids remain
`not_found`. Migration `0053_memory_awareness_upper_index.sql` adds derivative
covering indexes and `SCHEMA_VERSION = 53`; export format 10 is unchanged.
Store tests `unified_index_search_open_paging_and_subject_boundaries_are_stable`,
`unified_summary_span_ids_page_within_cursor_budget` and
`inherited_global_bot_search_results_open_only_inside_effective_scope` pass,
as does server test
`persistent_agent_context_includes_own_memory_and_ephemeral_gets_none`; the
final workspace run is recorded below and in [016-status](016-status.md).
