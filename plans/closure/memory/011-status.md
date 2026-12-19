# Memory M011 — closure record

Status: **closed** (evidence recorded 2026-12-17).

Plan: [Memory M011](../../implementation/memory/011-memory-awareness-map-and-drilldown.md). Architecture: [Scoped memory](../../../architecture/memory.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: `0047_memory_awareness.sql`.

## Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| Awareness counts/facets follow source rows; folder cascade cleans derived rows. | Store test `awareness_counts_facets_and_folder_cascade_match_source_rows`; `cargo test -p eggui-store --locked` passed. | Facet reconciliation is bounded to 10,000 rows per scope. |
| Preview is side-effect free; run cursors are monotonic and concurrent owners do not hide changes. | `awareness_snapshot_preview_changes_and_concurrent_cursor_are_monotonic`. | Preview does not write a cursor. |
| Memory policy gates do not leak maps or advance cursors. | `awareness_policy_gates_do_not_return_maps_or_write_cursors`. | No provider call or browser gate is claimed for this milestone. |
| Map bytes remain bounded for large UTF-8 facets. | Stress fixture: 12 huge UTF-8 facets; a 256-byte budget omitted the map; 512/1024/1536-byte budgets rendered 404 bytes. | Fixture measurements, not worst-case guarantees. |
| Existing context bounds remain intact. | Measured bot memory section 995 bytes / snapshot 992 bytes; persistent-agent rendered block 830 bytes / selected context 583 bytes. | Recorded fixture sizes only. |
| Retrieval policy remains on v4. | `MEMORY_RETRIEVAL_VERSION = 4`; v5 setting default-off (`0`); M004 remains unauthorized. | No default flip. |

## Implementation files

- `crates/eggui-store/migrations/0047_memory_awareness.sql`; `crates/eggui-store/src/lib.rs`.
- `crates/eggui-server/src/memory_awareness.rs`, `src/main.rs`, `src/bots/context.rs`, `src/memory.rs`, and `src/agents.rs`.

## Executed validation

| Command | Observed result |
|---|---|
| `cargo fmt -p eggui-store -- --check` | Passed. |
| `cargo clippy -p eggui-store --all-targets --locked -- -D warnings` | Passed. |
| `cargo test -p eggui-store --locked` | Passed on the final schema-53 tree: 266 unit tests, 11 `memory_awareness_retrieval` integration tests, 9 `memory_lifecycle` integration tests. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 1,256 passed, 0 failed, 7 ignored across 7 test binaries (22 core, 0 empty, 31 integrations, 917 server / 7 ignored, 266 store unit, 11 awareness retrieval, 9 lifecycle). Supersedes the earlier pre-M015 server-only run that recorded one failure. |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed on the final tree: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` / `... run build` | Final unit suite passed: 102 files, 1,054 tests; build passed (`✓ built in 5.87s`, existing >500 kB chunk warning). |

M011 remains on retrieval v4. M015 months-scale evaluation is closed at [015-status](015-status.md); M004 remains unauthorized and v5 is not a default flip.

## M016 corrective evidence

The 2026-12-18 corrective pass [Memory M016](016-status.md) fixed awareness
in-context counts for project chats with `inherit_global`, replaced the
row-materializing awareness upper-bound and change-count helpers with indexed
`LIMIT 1` / `COUNT(*)` reads, added production dirty-scope reconciliation at
the combined 10,000-row cap, made agent snapshot and cursor writes atomic,
released the bot awareness reserve when the map is omitted, and aligned unified
ids and scopes. Migration `0053_memory_awareness_upper_index.sql` adds derived
covering indexes for the bounded lookups and `SCHEMA_VERSION = 53`; export
format 10 still omits the indexes. Focused `memory_awareness_retrieval` (11
tests) and `memory_lifecycle` (9 tests) pass, and the final workspace run is
recorded below and in [016-status](016-status.md).
