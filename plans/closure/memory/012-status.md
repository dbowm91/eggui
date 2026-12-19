# Memory M012 — closure record

Status: **closed with v5 opt-in only** (evidence recorded 2026-12-17).

Plan: [Memory M012](../../implementation/memory/012-retrieval-scale-and-ranking-hardening.md). Architecture: [Scoped memory](../../../architecture/memory.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: `0048_memory_retrieval_v5.sql`.

## Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| v5 is opt-in, scope-partitioned, monotonic, and its second pass is repeatable. | Store test `retrieval_v5_is_opt_in_scope_partitioned_monotonic_and_second_pass_is_repeatable`; package suite passed. | v4 remains the default; v5 setting is `0`. |
| Exposure without a citation is not treated as citation recency. | `injection_without_citation_is_not_recent_but_citation_is`. | No live provider calls were made in retrieval. |
| Search/open boundaries and paging remain stable across unified object types. | `unified_index_search_open_paging_and_subject_boundaries_are_stable`. | M013 also owns unified-index scope coverage. |
| Prompt packing remains byte-bounded on oversized fixture input. | 40 oversized chat items produced an 8,192-byte block with 2 sources; existing server assertion checks 329-byte header+footer and `MEMORY_BLOCK_BYTES - total == 267`. | Fixture/cap evidence, not a worst-case guarantee. |
| No dense retrieval/default-version change is authorized. | `MEMORY_RETRIEVAL_VERSION = 4`; v5 flag default-off; M004 remains unauthorized. | M015 evaluation is in [015-status](015-status.md); v5 stays default-off. |

## Implementation files

- `crates/eggui-store/migrations/0048_memory_retrieval_v5.sql` and `crates/eggui-store/src/lib.rs`.
- M012 modifies retrieval/accounting in the store; no owner HTTP route or web setting toggle is claimed.

## Executed validation

| Command | Observed result |
|---|---|
| `cargo fmt -p eggui-store -- --check` | Passed. |
| `cargo clippy -p eggui-store --all-targets --locked -- -D warnings` | Passed. |
| `cargo test -p eggui-store --locked` | Passed on the final schema-53 tree: 266 unit tests, 11 `memory_awareness_retrieval` integration tests, 9 `memory_lifecycle` integration tests. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 1,256 passed, 0 failed, 7 ignored across 7 test binaries (22 core, 0 empty, 31 integrations, 917 server / 7 ignored, 266 store unit, 11 awareness retrieval, 9 lifecycle). Supersedes the earlier pre-M015 server-only run that recorded one failure. |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed on the final tree: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` / `... run build` | Final unit suite passed: 102 files, 1,054 tests; build passed (`✓ built in 5.87s`, existing >500 kB chunk warning). |

M015 months-scale evaluation is closed at [015-status](015-status.md); it measured M004 remains unauthorized, v5 paraphrase recall 0.000, the 50k awareness target met, and 50k fact v4 / unified search misses. The workspace run above is on the final schema-53 tree.

## M016 corrective evidence

The 2026-12-18 corrective pass [Memory M016](016-status.md) made
`rebuild_memory_index` rebuild `memory_fts` and `memory_fts_v5` in one
transaction with rollback, and kept v4 ranking, weights, candidate caps,
`MEMORY_RETRIEVAL_VERSION = 4` and v5 default-off unchanged. Migration
`0053_memory_awareness_upper_index.sql` adds the awareness covering indexes
and `SCHEMA_VERSION = 53`; export format 10 still omits derived indexes.
Focused `retrieval_v5_is_opt_in_scope_partitioned_monotonic_and_second_pass_is_repeatable`
and `memory_lifecycle_rebuilds_both_indexes_idempotently_and_rolls_back` pass;
the final workspace run is recorded below and in [016-status](016-status.md).
