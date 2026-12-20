# Memory M011 — closure record

> **Reconciliation note (2026-12-20).** Two memory milestone series used the same numbers. Both closure records are kept below: the Space/bot-memory line first, then the parallel memory-audit line. The audit line's migrations were merged after Space migration 0071 and renumbered: `0047`→`0072`, `0048`→`0073`, `0049`→`0074`, `0050`→`0075`, `0051`→`0076`, `0052`→`0077`, `0053`→`0078`; the merged schema is 78. Schema and migration numbers inside each historical record refer to the tree it was written on unless marked merged.

## Space line — Ranked reads for persistent agents

Status: **closed.**

Implementation commit: `0c823fb` (`feat(memory): rank persistent-agent reads and
reserve the episode tail`). No schema change; schema stays 46.

Plan: [Memory M011](../../implementation/memory/011-ranked-agent-memory-reads.md).

### What changed

- `Store::agent_memory_prompt_read` is the prompt-facing read. It keeps the
  owner oversight view in `agent_memory_bundle` (recency, LIMIT 100) and ranks
  the agent's own folder with `retrieve_memories_with_policy_parts` against the
  current work item, the active wake reason and the agent name.
- A folder in `off` mode injects nothing; `project_only` reads only its own
  rows; `inherit_global` also reads global memory. Autonomous-origin rows stay
  out of the trusted block and remain in the labelled quarantine segment.
- The bundle carries at most one episode and the highest installed summary node.
  `render_agent_memory_block` reserves at most 1,536 bytes for that tail before
  packing ranked memories, so a long specialist store cannot crowd it out.
- `insert_task_episode` records the terminal state and, only when already
  stored, the blocked reason, result summary, error code and evidence excerpt.
  A missing field is omitted; no provider call was added.

### Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. A persistent agent's block is ranked; a newer recency-only distractor does not displace an older match | `agent_memory::tests::prompt_read_ranks_an_older_match_over_a_newer_distractor` asserts the oversight bundle is distractor-first while the prompt read is match-first and the distractor is absent |
| 2. Scope isolation, ephemeral exclusion, quarantine label, bot composition unchanged | `prompt_read_keeps_siblings_global_and_ephemeral_out`; `agents::tests::persistent_agent_context_includes_own_memory_and_ephemeral_gets_none`; `agent_memory_block_reserves_the_episode_tail_under_the_cap` checks the reference-data header, the unverified label and the 8 KiB cap |
| 3. A settled task episode carries stored outcome fields and no model text | The episode builder reads only `task_items.state`, `verification`, `blocked_reason` and `result_json` keys; no model call exists on the path |
| 4. Standard `memory_eval` unchanged; retrieval version stays 4 | `MEMORY_RETRIEVAL_VERSION` is untouched; the metric block below matches the pre-change numbers |

### Commands and results

```sh
cargo test --offline -p eggui-store -- --test-threads=1
# 255 passed; 0 failed

cargo test --offline -p eggui-server -- --test-threads=1
# 888 passed; 0 failed; 4 ignored

cargo test --offline -p eggui-server memory_evaluation_corpus_reports_m007_metrics -- --test-threads=1 --nocapture
# scenarios=163 answerable=139 paraphrase=22 adversarial=12 stored_items=612
# recall@5=0.905 recall@10=0.906 mrr@10=0.828
# paraphrase_recall@5=0.955 paraphrase_recall@10=0.955 paraphrase_miss_rate=0.045
# scope_leaks=0 stale_current_hits=0 max_block_bytes=4042

cargo clippy --offline -p eggui-store -p eggui-server --all-targets -- -D warnings
# clean

cargo fmt --all -- --check
# clean
```

### Migration and compatibility

No migration. Existing rows, folders and retrieval version 4 are unchanged. An
agent created before this change gains the ranked read on its next run; nothing
is backfilled. The owner oversight route still returns the recent bundle.

### Known risks and limits

- Relevance depends on the current item title and goal. An agent with no item
  and no wake queries by name only, so unrelated rows can be absent from the
  block. That is the intended trade: the block is a ranked read, not a dump.
- The episode/node tail is capped by bytes, not by count of relevance; an
  unrelated prompt falls back to the newest episode rather than omitting it.
- The large corpus was not re-run for this milestone because the scorer and
  retrieval version did not change; the Standard numbers are the gate.

### Recommendation

**Closed.** The ranked read, the bounded tail and the deterministic episode
enrichment meet every acceptance criterion with no schema or scorer change.
Handoff: M012 may add a time window to the same retrieval call without replacing
this ranking; M013 still requires M012 to close.

---

## Audit line — Memory awareness map and drill-down

Status: **closed** (evidence recorded 2026-12-17).

Plan: [Memory M011](../../implementation/memory/011-memory-awareness-map-and-drilldown.md). Architecture: [Scoped memory](../../../architecture/memory.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: `0047_memory_awareness.sql`.

### Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| Awareness counts/facets follow source rows; folder cascade cleans derived rows. | Store test `awareness_counts_facets_and_folder_cascade_match_source_rows`; `cargo test -p eggui-store --locked` passed. | Facet reconciliation is bounded to 10,000 rows per scope. |
| Preview is side-effect free; run cursors are monotonic and concurrent owners do not hide changes. | `awareness_snapshot_preview_changes_and_concurrent_cursor_are_monotonic`. | Preview does not write a cursor. |
| Memory policy gates do not leak maps or advance cursors. | `awareness_policy_gates_do_not_return_maps_or_write_cursors`. | No provider call or browser gate is claimed for this milestone. |
| Map bytes remain bounded for large UTF-8 facets. | Stress fixture: 12 huge UTF-8 facets; a 256-byte budget omitted the map; 512/1024/1536-byte budgets rendered 404 bytes. | Fixture measurements, not worst-case guarantees. |
| Existing context bounds remain intact. | Measured bot memory section 995 bytes / snapshot 992 bytes; persistent-agent rendered block 830 bytes / selected context 583 bytes. | Recorded fixture sizes only. |
| Retrieval policy remains on v4. | `MEMORY_RETRIEVAL_VERSION = 4`; v5 setting default-off (`0`); M004 remains unauthorized. | No default flip. |

### Implementation files

- `crates/eggui-store/migrations/0047_memory_awareness.sql`; `crates/eggui-store/src/lib.rs`.
- `crates/eggui-server/src/memory_awareness.rs`, `src/main.rs`, `src/bots/context.rs`, `src/memory.rs`, and `src/agents.rs`.

### Executed validation

| Command | Observed result |
|---|---|
| `cargo fmt -p eggui-store -- --check` | Passed. |
| `cargo clippy -p eggui-store --all-targets --locked -- -D warnings` | Passed. |
| `cargo test -p eggui-store --locked` | Passed on the final schema-53 tree: 266 unit tests, 11 `memory_awareness_retrieval` integration tests, 9 `memory_lifecycle` integration tests. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 1,256 passed, 0 failed, 7 ignored across 7 test binaries (22 core, 0 empty, 31 integrations, 917 server / 7 ignored, 266 store unit, 11 awareness retrieval, 9 lifecycle). Supersedes the earlier pre-M015 server-only run that recorded one failure. |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed on the final tree: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` / `... run build` | Final unit suite passed: 102 files, 1,054 tests; build passed (`✓ built in 5.87s`, existing >500 kB chunk warning). |

M011 remains on retrieval v4. M015 months-scale evaluation is closed at [015-status](015-status.md); M004 remains unauthorized and v5 is not a default flip.

### M016 corrective evidence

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
