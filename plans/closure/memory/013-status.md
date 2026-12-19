# Memory M013 — closure record

Status: **closed** (evidence recorded 2026-12-17).

Plan: [Memory M013](../../implementation/memory/013-unified-agent-memory-retrieval.md). Architecture: [Scoped memory](../../../architecture/memory.md); [Agents](../../../architecture/agents.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: `0049_memory_unified_index.sql`.

## Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| Facts, episodes and summaries share stable search/open paging and subject boundaries. | Store test `unified_index_search_open_paging_and_subject_boundaries_are_stable`; package suite passed. | The named test covers fixture boundaries; no broader corpus guarantee is claimed. |
| Agent context is query-conditioned and stays within the subject and budget. | `agent_memory_context_retrieves_old_relevant_artifacts_within_scope_and_budget`. | Fixture-selected content, not a broad corpus guarantee. |
| Root bot context includes its own summary, not descendants. | Fixture measurements: bot memory section 995 bytes / snapshot 992 bytes; root bot project-summary fixture 869 bytes. | These are fixture byte sizes only. |
| Persistent agent context is bounded. | Fixture rendered block 830 bytes / selected context 583 bytes. | Not a worst-case guarantee. |
| v4 behavior and provider boundary are retained. | `MEMORY_RETRIEVAL_VERSION = 4`; v5 stays off; no live provider calls in retrieval. | M004 remains unauthorized. |

## Implementation files

- `crates/eggui-store/migrations/0049_memory_unified_index.sql`, `crates/eggui-store/src/lib.rs`, and `src/agent_memory.rs`.
- `crates/eggui-server/src/main.rs`, `src/agents.rs`, and `src/bots/context.rs`.
- `architecture/agents.md` already documents the M013 agent-memory behavior; no duplicate note was added.

## Executed validation

| Command | Observed result |
|---|---|
| `cargo fmt -p eggui-store -- --check` | Passed. |
| `cargo clippy -p eggui-store --all-targets --locked -- -D warnings` | Passed. |
| `cargo test -p eggui-store --locked` | Passed on the final schema-53 tree: 266 unit tests, 11 `memory_awareness_retrieval` integration tests, 9 `memory_lifecycle` integration tests. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 1,256 passed, 0 failed, 7 ignored across 7 test binaries (22 core, 0 empty, 31 integrations, 917 server / 7 ignored, 266 store unit, 11 awareness retrieval, 9 lifecycle). Supersedes the earlier pre-M015 server-only run that recorded one failure. |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed on the final tree: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` / `... run build` | Final unit suite passed: 102 files, 1,054 tests; build passed (`✓ built in 5.87s`, existing >500 kB chunk warning). |

M015 months-scale evaluation is closed at [015-status](015-status.md). Agents 004 consumes the unified per-span summary objects.

## M016 corrective evidence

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
