# Memory M016 — closure record

> **Reconciliation note (2026-12-20).** Two memory milestone series used the same numbers. Both closure records are kept below: the Space/bot-memory line first, then the parallel memory-audit line. The audit line's migrations were merged after Space migration 0071 and renumbered: `0047`→`0072`, `0048`→`0073`, `0049`→`0074`, `0050`→`0075`, `0051`→`0076`, `0052`→`0077`, `0053`→`0078`; the merged schema is 78. Schema and migration numbers inside each historical record refer to the tree it was written on unless marked merged.

## Space line — Bot wake episodes and retention

Status: **closed with exceptions.**

Implementation commit: `5bc3de8` (`feat(memory): add long-running bot memory and bounded harness self-improvement`).

Plan: [Memory M016](../../implementation/memory/016-bot-wake-episodes-and-retention.md).

### What changed

- Migration 0048 adds per-bot memory policy defaults and retention classes for episodes and summary nodes.
- A completed bot wake writes a deterministic, bounded episode in the same transaction as its terminal state; a keyed insert makes replay idempotent.
- The five-minute maintenance pass writes one count-only rollup per over-threshold day and demotes eligible warm episodes and nodes without deleting rows.
- The owner can inspect episodes by retention class, policy, counts and the latest maintenance outcome. Ordinary prompt reads use hot/warm only.

### Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. Every completed bot wake has exactly one episode; no other terminal state writes one | `a_completed_bot_wake_writes_one_idempotent_episode` (`crates/eggui-store/src/lib.rs:31574-31630`) checks one episode and an idempotent replay. `finish_bot_wake` calls the writer only for completed state in its immediate transaction (`lib.rs:7275-7309`); `insert_bot_wake_episode` rejects non-completed states (`agent_memory.rs:601-635`). `completed_bot_wake_records_deduplicated_tools_and_a_bounded_summary` checks tool de-duplication and the 4 KiB cap (`agent_memory.rs:1584-1628`). |
| 2. Episodes/nodes carry retention classes; context reads hot/warm only; manager and export read all classes | Migration 0048 adds both columns with warm defaults (`0048_bot_wake_episodes_and_retention.sql:22-25`). Ordinary queries filter hot/warm (`agent_memory.rs:302-317, 375-394`); owner episode and manager queries are unfiltered unless a class filter is requested (`bot_memory_maintenance.rs:363-396`, `agent_memory.rs:276-300`). Portable export selects all rows (`portable.rs:199-202`). `memory_episode_and_policy_dto_serde_goldens` verifies the class in the API DTO (`bots/mod.rs:3991-4021`). Portable export omits the class field; see limits. |
| 3. The rollup is idempotent and bounded | `bot_memory_maintenance_rolls_up_and_demotes_without_deleting` verifies one rollup for an over-threshold bucket (`lib.rs:31483-31508`). The pass inserts one short count-only node keyed by agent/day with `INSERT OR IGNORE` (`bot_memory_maintenance.rs:165-188`). **Partial against the plan’s local-day design:** grouping uses UTC day, not the owner’s local day. |
| 4. Over-quota demotes without deleting; protected rows are never demoted | The same maintenance test verifies 15 demotions, all 25 episode rows remain, and the active-playbook-cited episode stays warm (`lib.rs:31524-31570`). **Partial against the planned quota work:** the pass does not call memory consolidation; it demotes episodes/nodes and may still report quota exceeded. Warm summary-node demotion also has no protection predicate (`bot_memory_maintenance.rs:220-297`). |
| 5. Policy is per bot, bounded and visible; a missing row uses defaults | `bot_memory_policy` returns `BotMemoryPolicyRecord::defaults` when the bot has no row (`lib.rs:4675-4704`); the migration keys policy by `bot_id` (`0048...sql:10-20`). GET/PATCH expose policy and last outcome with validation (`bots/mod.rs:1061-1163`); `memory_policy_get_and_patch_share_last_maintenance_dto_shape` checks the route shape (`bots/mod.rs:3908-3957`). |
| 6. Crash/restart does not duplicate an episode or leave a partial rollup | The writer and maintenance pass use immediate transactions (`lib.rs:7275-7331`, `bot_memory_maintenance.rs:141-142, 323-325`); replay is covered by `a_completed_bot_wake_writes_one_idempotent_episode`, and injected rollback by `maintenance_outcomes_upsert_and_rollback_with_the_pass` (`bot_memory_maintenance.rs:441-502`). **Partial:** no process crash/restart simulation was found. |
| 7. Full store/server/web gates pass and browser gate covers the views | **Partial.** The gate block below records the run: core 23 passed, store 295 passed, server 928 passed and 5 ignored, Clippy and rustfmt clean, web check 0 errors/0 warnings, web build pass, web tests 1,047 passed across 103 files, e2e/bots.spec.ts 12 passed and e2e/bot-memory-line.spec.ts 5 passed. The browser gate covers the episode list, the class filter and the quota round-trip in `e2e/bot-memory-line.spec.ts`; the cold-row retention case and the context inspector are not covered by a browser gate. |

### Commands and results

```sh
cargo test --offline -p eggui-core -- --test-threads=1
# 23 passed; 0 failed

cargo test --offline -p eggui-store -- --test-threads=1
# 295 passed; 0 failed

cargo test --offline -p eggui-server --bin eggui -- --test-threads=1
# 928 passed; 0 failed; 5 ignored

cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings
# clean

cargo fmt --all -- --check
# clean

npm --prefix web run check
# 0 errors, 0 warnings

npm --prefix web run build
# pass

npm --prefix web run test
# 103 files, 1,047 passed

npx playwright test e2e/bots.spec.ts
# 12 passed

npx playwright test e2e/bot-memory-line.spec.ts
# 5 passed
```

These are the whole-line gates at the closure commit plus the closure
corrections, not a per-plan subset. One `e2e/bots.spec.ts` run that started
while the web unit suite was still finishing failed two timing-sensitive cases:
the spent-budget case read the bot's first-run charge before it landed
(`remaining_today` 1000 instead of 0), and the dream case waited 90 s for a
wake the scheduler had not started yet. Both pass when the spec runs on its
own, and the recorded runs above are those alone runs.

### Migration and compatibility

Migration `0048_bot_wake_episodes_and_retention.sql` sets `PRAGMA user_version=48`; `lib.rs:13457-13462` applies it from version 47. The current crate constant is `SCHEMA_VERSION = 54` (`lib.rs:71`) after later migrations. The migration is additive and existing episodes/nodes default to warm. Portable export/import queries include all rows but omit `retention_class` (`portable.rs:199-202, 1014-1039`), so a cold row may be restored as warm under the schema default.

### Known risks and limits

- Rollup uses SQLite `date(ended_at_ms/1000,'unixepoch')` (`bot_memory_maintenance.rs:165-174`), which groups by UTC day. Episodes around the owner’s midnight can land in a different rollup than local-day grouping would produce.
- Quota maintenance does not trigger consolidation. It counts active memory items but only demotes episodes and nodes; when no eligible rows remain it records `quota_exceeded` rather than deleting or rewriting data.
- Summary nodes are demoted without an active-playbook protection predicate. The current protection helper covers episode references only (`bot_memory_maintenance.rs:69-95, 272-286`).
- Portable export includes every episode/node but does not serialize retention class, so a round trip can make cold history warm and eligible for ordinary context again.
- The pass runs on the five-minute bot maintenance cadence; paused bots are not rolled up until maintenance runs. No process-restart simulation or full store/server/web/browser gate was run here.

### Recommendation

**Closed with exceptions.** The writer, retention filters, rollup, demotion and policy path are present. Keep the UTC grouping, consolidation, summary-node protection, export-class and restart/gate limitations visible when using this milestone as M017 evidence.

---

## Audit line — M011–M014 audit corrective pass

Status: **closed** (corrective evidence recorded 2026-12-18).

Plan: [Memory M016](../../implementation/memory/016-m011-m014-audit-corrective.md). Architecture: [Scoped memory](../../../architecture/memory.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: `0053_memory_awareness_upper_index.sql`. It adds derived covering indexes for the bounded awareness upper-bound lookup and change counters on facts, episodes and summary nodes. The indexes are created with `IF NOT EXISTS` so a local schema-52 database left with the indexes by an interrupted intermediate build recovers on reopen; the normal migration transaction still sets `PRAGMA user_version=53` atomically. No source content, route, UI or export-format change is made; export format 10 keeps omitting derived indexes. M011–M014 closure records now list the additive migration and the final-tree results.

### Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| A project chat with `inherit_global` reports injected global items as in-context; hidden and facet counts stay exact for the effective policy. | Store tests `awareness_counts_facets_and_folder_cascade_match_source_rows` and `inherited_global_facts_are_counted_in_context_for_project_chat`; focused store run: 11 `memory_awareness_retrieval` tests passed. | Counts come from the shared effective-scope predicate; global chats stay global-only and agent/bot folders stay folder-only. |
| Awareness upper-bound and change-count work does not materialize a scope, and the 50k awareness snapshot is remeasured against the 15 ms reference target. | `awareness_latest_row` and `awareness_count_in_range` use ordered `LIMIT 1` and `COUNT(*)`; global and project lookups are split so SQLite reads the covering index directly (no `MULTI-INDEX OR` sort). Final latency run: 50k `awareness_snapshot` p50 3.181 / p95 3.815 / p99 6.606 ms (n=40, failed 0); target 15 ms **met**. 100k p95 4.875 ms. | The 15 ms reference target is met in the `test-debug` build; `awareness_stale = true` at 50k and 100k remains by design above the 10,000-row bounded reconciliation cap. |
| Dirty scopes are reconciled in production with one 10,000-row combined budget per scope; preview stays read-only and topic facets are populated. | Store tests `awareness_counts_facets_and_folder_cascade_match_source_rows`, `awareness_snapshot_preview_changes_and_concurrent_cursor_are_monotonic` and `awareness_policy_gates_do_not_return_maps_or_write_cursors`; composing chat/bot/agent paths call `reconcile_effective_memory_awareness`, which passes `10_000` as the combined fact/episode/summary cap for one scope. | Preview and oversight call `memory_awareness_snapshot` only; an exhausted budget leaves the scope dirty and reports updating rather than truncating counts. |
| A persistent agent composition records its snapshot and advances its cursor atomically; the second composition has a change line; preview and failed/cancelled runs do not advance. | Store tests `agent_context_reports_changes_and_preview_does_not_advance_cursor` and `memory_lifecycle_snapshot_and_cursor_are_atomic_and_monotonic`; server test `agent_memory_snapshot_and_cursor_commit_only_for_completed_runs`; focused server run: 6 tests passed. | A first composition has no change line; a failed or cancelled run leaves the previous cursor unchanged. |
| When a bot's awareness map is omitted, ordinary items receive the full block budget available without the awareness reserve. | Server test `bot_awareness_reserve_is_released_when_map_is_omitted`; focused server run passed. | `render_memory` re-renders ordinary items without `BOT_AWARENESS_BYTES` when the map is `None`; ordinary items are never dropped for a map that was not placed. |
| Rendered agent ids carry one prefix and open successfully; the root bot's `project_summary_version` comes from the project summary node; bot search and open agree on inherited scope. | Store tests `unified_index_search_open_paging_and_subject_boundaries_are_stable`, `unified_summary_span_ids_page_within_cursor_budget` and `inherited_global_bot_search_results_open_only_inside_effective_scope`; server test `persistent_agent_context_includes_own_memory_and_ephemeral_gets_none` asserts no `mem:mem:` id and the prefixes `["episode", "mem", "summary"]`. | A policy that admits global facts in search admits them in open; foreign, unknown and quarantined ids remain identical `not_found`; a level-1 node is not used as the project summary version. |
| Every artifact that can go cold has a tested warm path; project level-1 summaries can go cold while level-2 summaries stay warm; cold tool results are labelled; health UI counts match the selected scope. | Store tests `memory_lifecycle_cold_pass_skips_protected_rows_and_audits`, `memory_lifecycle_cold_pass_marks_project_level_one_and_supports_warming`, `memory_lifecycle_cold_exact_search_and_retrieval_are_separated`, `memory_lifecycle_cold_prompt_match_uses_normalized_title_and_entities` and `memory_lifecycle_health_matches_direct_sql_reconciliation`; server tests `prefixed_artifact_patch_warms_cold_episode_and_summary`, `memory_tool_payloads_label_cold_facts_episodes_and_summaries` and `memory_lifecycle_routes_filter_cold_restore_conflicts_and_scope_health`. | Cold stays local and reversible; protected-successor restore still returns 409; the health query filters both `scope_key` and `folder_id`. |
| `rebuild_memory_index` heals v5 drift; v4 results, ranking, candidate caps, `MEMORY_RETRIEVAL_VERSION = 4`, v5 default-off, M004 unauthorized, export format 10 and block caps are unchanged. | Store test `memory_lifecycle_rebuilds_both_indexes_idempotently_and_rolls_back`; store test `retrieval_v5_is_opt_in_scope_partitioned_monotonic_and_second_pass_is_repeatable`; final report `retrieval_version_default = 4`, `gate.enabled = false`, `gate.decision = "M004 remains unauthorized"`. | A failed rebuild rolls back both FTS tables; no ranking weight, candidate cap, default, export format or block cap changed. |
| Focused and broad checks pass on the final tree, and M011–M014 closure records contain the final-tree results without the stale pre-M015 server failure. | Focused store 11 + 9 tests passed; focused server 6 tests passed; focused M015 10 passed / 1 ignored (8.23s); final Months and latency runs passed on the schema-53 tree. Final workspace Rust gates passed (fmt clean, strict clippy clean, **1,256 passed, 0 failed, 7 ignored** across 7 test binaries); final web gates passed (0 errors/0 warnings, **102 files, 1,054 tests**, build passed; combined memory/Agents Playwright specs **10 passed**; memory-only **4 passed**). | M011–M014 closure records were updated with the final-tree migration list, corrective evidence and validation; no remaining M016 acceptance defect is recorded. |

### 50k awareness timing and final evaluation evidence

The final latency matrix ran on the M016-corrected schema-53 tree with seed `5561998553747177804`, host `os=macos arch=aarch64 cpu=Apple M4 Pro cpu_count=14 memory_bytes=25769803776`, build profile `test-debug`, 8 queries, 5 warm-ups and 40 samples per operation. All 40 samples per operation completed with `failed_n = 0`.

| Items | Operation | p50 (ms) | p95 (ms) | p99 (ms) | n |
|---:|---|---:|---:|---:|---:|
| 1,000 | awareness snapshot | 3.208 | 3.376 | 3.387 | 40 |
| 10,000 | awareness snapshot | 3.097 | 3.203 | 3.309 | 40 |
| 50,000 | awareness snapshot | 3.181 | 3.815 | 6.606 | 40 |
| 100,000 | awareness snapshot | 3.933 | 4.875 | 6.362 | 40 |

Awareness is complete and reconciled at 1k and 10k; it is stale by design at 50k and 100k (`awareness_stale = true`, `awareness_items_n = 50,000 / 100,000`) because the bounded reconciliation cap is 10,000 rows. The 50k awareness snapshot p95 is 3.815 ms against the 15 ms target (**met**; 100k p95 4.875 ms). The 50k fact v4 p95 is 183.452 ms (target 75 ms, missed) and unified search p95 is 302.100 ms (target 100 ms, missed); those reference-target misses still block any default retrieval flip and are recorded, not hidden. The full 1k–100k matrix is in [Memory M017 closure](017-status.md), [Memory M015 closure](015-status.md), and `/tmp/eggui-m017-report.json` (schema 53); the standalone latency report is `/tmp/eggui-m017-latency.json`.

### Executed validation

| Command | Observed result |
|---|---|
| `cargo test -p eggui-store --locked --test memory_awareness_retrieval --test memory_lifecycle` | Passed on the schema-53 tree: 11 and 9 tests, 0 failed (4.91s and 3.49s after the `IF NOT EXISTS` guard). |
| Reopen a copied schema-52 database that already contains the three 0053 indexes | Passed: server stayed up and the temp database advanced from `user_version = 52` to `53`; the final e2e database reopened at `PRAGMA user_version = 53`. |
| `cargo test -p eggui-server --locked -- memory_lifecycle_routes_filter_cold_restore_conflicts_and_scope_health prefixed_artifact_patch_warms_cold_episode_and_summary memory_tool_payloads_label_cold_facts_episodes_and_summaries agent_memory_snapshot_and_cursor_commit_only_for_completed_runs bot_awareness_reserve_is_released_when_map_is_omitted persistent_agent_context_includes_own_memory_and_ephemeral_gets_none --nocapture` | Passed: 6 passed, 0 failed, 918 filtered out (2.06s). |
| `cargo test -p eggui-server --locked m015_ -- --nocapture` | Passed: 10 passed, 0 failed, 1 ignored (8.23s); hidden-only awareness `injected_n=6, hidden_n=6`, coverage 6/6, no-map 0/6. |
| `EGGUI_MEMORY_EVAL_MONTHS=1 EGGUI_MEMORY_EVAL_REPORT=/tmp/eggui-m017-report.json cargo test -p eggui-server --locked memory_eval_months -- --ignored --nocapture` | Passed: 1 passed, 0 failed (818.55s); 2,011 scenarios / 69,252 items; report written on the corrected tree. |
| `EGGUI_MEMORY_EVAL_LATENCY=1 EGGUI_MEMORY_EVAL_LATENCY_FULL=1 EGGUI_MEMORY_EVAL_LATENCY_REPORT=/tmp/eggui-m017-latency.json EGGUI_MEMORY_EVAL_REPORT=/tmp/eggui-m017-report.json cargo test -p eggui-server --locked memory_eval_latency -- --ignored --nocapture` | Passed: 1 passed, 0 failed (116.59s); 1k–100k matrix, 40 samples per operation, 0 failures; awareness snapshot 50k p95 3.815 ms met; 50k fact v4 (183.452 ms) and unified search (302.100 ms) missed; matrix merged and known limits refreshed. |
| `cargo fmt --all -- --check` | Passed: clean. |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed: clean. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 1,256 passed, 0 failed, 7 ignored across 7 test binaries (22 core, 0 empty, 31 integrations, 917 server / 7 ignored, 266 store unit, 11 awareness retrieval, 9 lifecycle). |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` | Passed: 102 files, 1,054 tests. |
| `npm exec --yes --package=node@22 -- npm --prefix web run build` | Passed: `✓ built in 5.87s` (existing >500 kB chunk warning). |
| `cd web && ./node_modules/.bin/playwright test e2e/memory-lifecycle.spec.ts e2e/memory.spec.ts` | Passed: 4 tests (35.0s) on the schema-53 tree; combined with the Agents 003/004 specs, 10 tests passed (54.4s). |

One intermediate workspace rerun under external host load hit the known noise-sensitive store check `retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories` (selective p95 15.344 ms vs 15 ms); its isolated rerun passed (13.727 ms), and the subsequent full workspace run passed with 1,256 passed, 0 failed, 7 ignored.

### Known limits and handoff

- M004 remains unauthorized, `MEMORY_RETRIEVAL_VERSION = 4`, and v5 stays default-off; any future authorization needs a new ADR and plan.
- The 50k awareness target is met, but the 50k fact v4 and unified search reference targets remain missed and continue to block a default retrieval flip.
- Awareness stays stale above the 10,000-row bounded reconciliation cap at 50k and 100k; counts are exact and facets remain bounded to the existing caps.
- Evidence is deterministic fixture evidence in a `test-debug` build; no live provider, model, owner dataset or network retrieval call is used, and production latency is not claimed.
- Migration 0053 is additive and derived-only; export format 10 still omits it, and import rebuilds it.
- Handoff to [Memory M017 closure](017-status.md): the final Months/latency report and M015 closure updates use this corrected schema-53 tree. No commits were made.
