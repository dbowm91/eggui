# Memory M028 — closure record

Status: **closed**, with the §12.7 live citation not run and stated below.

Implemented in the uncommitted working tree on 2026-12-02; commit pending. Migration 0061
(schema 61) is additive.

Plan: [Memory M028](../../implementation/memory/028-episode-retrieval.md).
Decisions: ADR-0008, ADR-0011, ADR-0027 and ADR-0031, as cited by the plan.

## Implementation scope

- `crates/eggui-store/migrations/0061_memory_episode_fts.sql` creates the external-content
  FTS5 table over `memory_episodes` (`:7-12`), the insert/update/delete triggers
  (`:14-30`) and the rebuilding insert (`:32`). It stores no copy of the text.
- `SCHEMA_VERSION` is 61 (`crates/eggui-store/src/lib.rs:79`) and the migration is
  registered in the ladder at `:14353-14357`.
- `EpisodeScope` at `crates/eggui-store/src/agent_memory.rs:48`, `EpisodeScore` at
  `:56`, the searchable classes and BM25 constants at `:65-70`,
  `episode_scope_for_conversation` at `:377` and `search_episodes` at `:431`.
  Search reads only `hot`, `warm` and `cold`; the score is `-bm25 + boost` with
  hot 0.6, warm 0.3 and cold 0.0, ordered by score, then `ended_at_ms`, then id.
- The combined rebuild is `rebuild_memory_indexes` (`lib.rs:16844`), called by
  `rebuild_memory_index` (`:4545`) and by the portable import (`:10652`).
- `crates/eggui-server/src/main.rs`: the 8 KiB bound and the 5/3 split are
  `:8229-8236`; `render_memory_search_payload` is `:8310`; the handler resolves the
  pause and the actor's episode scope once at `:14336-14348`, queries both sources and
  applies `bounded_tool_payload` (`:14350-14378`). Episode lines render as
  `[ep:ID] ended=… source=… retention=… | title` with a 1,024-character excerpt.
- Docs: `architecture/memory.md:174` and `:580-598` (scope, policy gate, retention,
  split, migration), and `architecture/bots.md:328-329` (episodes are searchable and the
  tail is not the retrieval boundary).

## Requirements to evidence

| # | Requirement | Result | Evidence |
|---|---|---|---|
| 1 | `memory_search` returns episodes from the actor's own scope and never from a sibling, a parent or another project. | PASS | `episode_scope_is_the_bot_root_the_persistent_agent_and_nothing_else` (`agent_memory.rs:1219`) and `episode_search_never_crosses_the_agent_or_folder_fence` (`:1262`) cover bot root, persistent agent, ephemeral agent, plain chat, sibling and foreign folder. `memory_search_returns_the_bots_own_episode_with_retention_and_source` (`main.rs:39497`) proves the tool path. |
| 2 | The pause, incognito and `off` modes return no episodes. | PASS | `memory_search_policy_gate_and_budget_cover_episodes_too` (`main.rs:39547`) drives the gate; the handler suppresses episode scope on a global pause at `:14338-14348`, and the existing policy re-check covers incognito and project `off` before either source. |
| 3 | `archive` episodes are not returned and no read changes a retention class. | PASS | `episode_search_reads_hot_warm_cold_excludes_archive_and_changes_no_class` (`agent_memory.rs:1340`); the class filter is `'hot','warm','cold'` at `:65`. |
| 4 | The payload stays within 8 KiB and a cut is disclosed. | PASS | `memory_search_payload_splits_five_memories_and_three_episodes` (`main.rs:39697`) and `memory_search_payload_cut_is_disclosed_once` (`:39777`) assert the split, the single header and the single cut marker; the bound is `8 * 1024` at `:8229`. |
| 5 | The per-run search budget is unchanged. | PASS | The four-call guard at `main.rs:14285-14312` is unchanged; `memory_search_policy_gate_and_budget_cover_episodes_too` (`:39547`) covers episodes inside it. |
| 6 | Migration 0061 is additive, the rebuild works, and the portable round trip preserves search results. | PASS | `migration_0061_indexes_existing_episodes_and_keeps_the_index_in_sync` (`lib.rs:32674`), `rebuild_memory_index_restores_the_memory_and_episode_indexes` (`:32843`) and `episode_search_survives_portable_export_and_import_without_exporting_the_index` (`:32935`). The export assertion checks the derived table is absent from the bundle. |
| 7 | The full gate set passes and the live check cites an older episode. | PARTIAL | Gates: `cargo fmt` exit 0; Clippy exit 0; store 334 passed, 0 failed; server 1,023 passed, 0 failed, 6 ignored. The live check — a bot citing an `[ep:...]` older than its five-line tail — was **not run**; it needs a live provider. |

## Gates

Run by the parent on the final tree.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Exit 0. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Exit 0. |
| `cargo test -p eggui-store -- --test-threads=1` | 334 passed, 0 failed. |
| `cargo test -p eggui-server -- --test-threads=1` | 1,023 passed, 0 failed, 6 ignored. |

At the point this milestone landed the store suite reported 334 and the server suite
1,023.

## Migration rehearsal on real data

The plan's `doctor --db` option does not exist and `doctor` does not migrate. The
migration was rehearsed instead by starting the real server against a copy:

```sh
cp ~/.local/share/eggui/eggui.sqlite3 /tmp/m028-rehearsal.sqlite3
# served from /tmp/m028-rehearsal-dir
```

The copy came up at `user_version = 61` with the FTS table and three triggers.
`doctor --data-dir` reported `ok` for database integrity. The live database was
re-checked and remains at `user_version = 60`; it was never opened read-write.

## Deviations recorded

- The migration DDL uses `IF NOT EXISTS` for replay safety with the existing
  schema-rewind tests. It is still additive and rewrites no canonical row.
- A global pause now suppresses episode hits, while project `memory_search` remains
  readable during a pause (pre-existing behaviour). Episodes follow the stricter pause so
  acceptance item 2 holds.
- Scope resolution is conversation-keyed because `RunRecord` carries no agent id. The
  store resolves the bot's main root agent or the persistent agent from the conversation.
- Each episode excerpt is bounded to 1,024 characters before the whole payload is bounded
  to 8 KiB.
- The score is `-bm25 + boost` (hot 0.6, warm 0.3, cold 0.0). It is returned to the
  caller and stored in no snapshot.

## Known limits

- **The §12.7 live check was not run.** A bot citing an episode older than its five-line
  tail requires a live provider. Only unit and integration evidence exists; no
  `[ep:...]` citation is claimed from a live run.
- The copy's `doctor` reported 23 missing attachment-object errors because the copied data
  directory has no attachment files. Database integrity itself was `ok`; the errors are a
  property of the copy, not of migration 0061.
- No browser change is required, and no browser run was made.
- The work is uncommitted; no commit hash exists.

## Recommendation

`closed`, with the live older-episode citation recorded as unrun rather than waived.
Scope, the policy gate, retention filtering, ranking, the payload split and cut, the
budget, the migration and the portable round trip all have executable evidence.

## Handoff

Summary-node search and a shared renderer for the two memory blocks remain unplanned. The
shared renderer should follow this work, not lead it.
