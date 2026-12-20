# Memory M014 — closure record

> **Reconciliation note (2026-12-20).** This record was written on the parallel audit line at schema 53. In the reconciliation merge its migrations were renumbered after Space migration 0071 (`0047`→`0072`, `0048`→`0073`, `0049`→`0074`, `0050`→`0075`, `0051`→`0076`, `0052`→`0077`, `0053`→`0078`); the merged schema is 78. Historical schema and migration numbers below refer to the original audit-line tree.

Status: **closed** (evidence recorded 2026-12-17).

Plan: [Memory M014](../../implementation/memory/014-memory-lifecycle-cold-tier-and-health.md). Architecture: [Scoped memory](../../../architecture/memory.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: `0050_memory_lifecycle.sql`.

## Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| Cold pass protects pinned/profile/owner-edited rows and audits bounded changes. | `memory_lifecycle_cold_pass_skips_protected_rows_and_audits`; `memory_lifecycle_cold_pass_marks_agent_episodes_and_global_level_one_only`. | No lifecycle path deletes rows. |
| Restore rejects invalid/protected successor and replaces an unprotected successor atomically. | `memory_lifecycle_restore_rejects_invalid_and_protected_successors`; `memory_lifecycle_restore_replaces_an_unprotected_successor`. | Protected conflict leaves both source rows unchanged. |
| Cold search/prompt matching and health reconciliation are correct. | `memory_lifecycle_cold_exact_search_and_retrieval_are_separated`; `memory_lifecycle_cold_prompt_match_uses_normalized_title_and_entities`; `memory_lifecycle_health_matches_direct_sql_reconciliation`. | Exact-match cold segment remains bounded by implementation caps. |
| Maintenance snapshot/cursor and entity-blocked consolidation are stable. | `memory_lifecycle_snapshot_and_cursor_are_atomic_and_monotonic`; `consolidation_entity_blocks_find_duplicates_beyond_five_hundred_rows`. | Consolidation is bounded and entity-blocked; rows without an entity block are not compared. |
| Owner UI and accessible states. | `web/e2e/memory-lifecycle.spec.ts`: **memory health, cold filter, warm, restore and protected conflict are keyboard accessible** passed (21.5s). | Screenshot/ARIA artifacts listed below; no provider call. |

## Implementation files

- `crates/eggui-store/migrations/0050_memory_lifecycle.sql`, `crates/eggui-store/src/lib.rs`.
- `crates/eggui-server/src/main.rs`; `web/src/lib/components/settings/MemoryManager.svelte`; browser test `web/e2e/memory-lifecycle.spec.ts`.

## Executed validation

| Command | Observed result |
|---|---|
| `cargo fmt -p eggui-store -- --check` | Passed. |
| `cargo clippy -p eggui-store --all-targets --locked -- -D warnings` | Passed. |
| `cargo test -p eggui-store --locked` | Passed on the final schema-53 tree: 266 unit tests, 11 `memory_awareness_retrieval` integration tests, 9 `memory_lifecycle` integration tests. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 1,256 passed, 0 failed, 7 ignored across 7 test binaries (22 core, 0 empty, 31 integrations, 917 server / 7 ignored, 266 store unit, 11 awareness retrieval, 9 lifecycle). Supersedes the earlier pre-M015 server-only run that recorded one failure. |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed on the final tree: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` / `... run build` | Final unit suite passed: 102 files, 1,054 tests; build passed (`✓ built in 5.87s`, existing >500 kB chunk warning). |
| Browser | `web/e2e/memory-lifecycle.spec.ts` passed in 21.5s; exact Playwright invocation not supplied. |

Screenshots and accessibility tree: `plans/closure/memory/014/screenshots/memory-health-cold-filter.png`, `memory-health-warm-back.png`, `memory-restore-protected-error.png`, `memory-restore-success.png`, and `memory-health-aria.yml`. Supplied visual inspection: cold filter shows the health panel and cold row; after warming, the Cold filter is empty and the count returns; the protected conflict displays `successor_protected` with both rows preserved; success restores the unprotected predecessor and supersedes its successor. The success capture retains the protected-target error because the filter was not reset.

M015 months-scale evaluation is closed at [015-status](015-status.md). The workspace run above is on the final schema-53 tree. Cold state is local; entity-blocked consolidation does not compare unblocked rows. No M004 authorization, v5 default flip, or provider retrieval call is claimed.

## M016 corrective evidence

The 2026-12-18 corrective pass [Memory M016](016-status.md) fixed level-1
project summary cold eligibility while keeping level-2 summaries warm, added
warm paths for episodes and summaries through citation warming and entity-
prefixed owner patching, put `cold` / `cold_at_ms` labels in `memory_search`
and `memory_open` payloads, scoped health to the requested folder and
parenthesised the maintenance lookup. Migration
`0053_memory_awareness_upper_index.sql` adds awareness covering indexes and
`SCHEMA_VERSION = 53`; export format 10 still omits cold state and the
indexes. Focused `memory_lifecycle` (9 tests) and server lifecycle, warm-patch
and cold-label tests pass; the final workspace run is recorded below and in
[016-status](016-status.md).
