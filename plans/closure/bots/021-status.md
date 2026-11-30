# Bots M021 — closure record

Status: **closed** with recorded data and diagnostics limits.

Implementation commits `0c5d773`, `0a68c10` and `f27aae7` on branch
`feat/reconcile-agent-web-memory-20261122`. Schema remains **56**; no migration or bulk row rewrite was added. No owner message was deleted or rewritten; no route or client contract changed.

Plan: [Bots M021](../../implementation/bots/021-summary-writer-ownership.md). Decision: [ADR-0035](../../adrs/ADR-0035-summary-writer-ownership.md), accepted 2026-11-30.

## Implementation scope

- The store arbitrates writer ownership inside the summary write transaction. The extraction seed passes no watermark; on a claimed row it returns `SummaryUpdate::Claimed` without changing the summary, watermark or version. The compaction's archiving writer remains the writer that can claim the boundary (`crates/eggui-store/src/lib.rs:8154-8179, 8183-8208, 8228-8246`; test: `crates/eggui-store/src/lib.rs:29642-29694`).
- The extraction worker counts a claimed-row refusal as `summary_claimed_skipped` and appends it after the existing `summary_drift_rejected` field in job diagnostics. The existing drift field and format remain unchanged (`crates/eggui-server/src/memory_worker.rs:354-405, 896-918`).
- The `Conversation summary` agent-memory node mirrors the compaction's rolling summary; a refused seed does not overwrite it (`crates/eggui-store/src/agent_memory.rs:1023-1097`).
- An unclaimed branch can still be seeded, and the compaction's first digest carries that prose; the same-branch test also checks that a later extraction leaves the compaction digest and archive boundary intact (`crates/eggui-server/src/bots/compaction.rs:1456-1543, 1550-1585`).
- The extraction's memories, jobs, cadence and model are unchanged. The change adds no schema, route, or client contract change; the plan records no migration/column/row rewrite and no message deletion or rewrite (`plans/implementation/bots/021-summary-writer-ownership.md:108-115, 137-141`).

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | The compaction's digest remains after extraction on the same branch. | `an_extraction_skips_a_claimed_branch_and_counts_the_skip` preserves the digest after running the extraction (`crates/eggui-server/src/memory_worker.rs:1718-1773`); `the_watermark_and_the_archived_prefix_always_agree` checks the same store-level sequence (`crates/eggui-server/src/bots/compaction.rs:1456-1543`). |
| 2 | Extraction seeds an unclaimed branch, and the seeded prose reaches the first compaction digest. | `extraction_applies_grounded_json_and_summary_without_tools` verifies the note is installed with no watermark (`crates/eggui-server/src/memory_worker.rs:1322-1375`); `the_first_digest_carries_the_seeded_prose` checks the first digest contains the seed (`crates/eggui-server/src/bots/compaction.rs:1550-1585`). |
| 3 | A skipped extraction write is counted. | `an_extraction_skips_a_claimed_branch_and_counts_the_skip` asserts the job is done and diagnostics contain `summary_claimed_skipped=1` (`crates/eggui-server/src/memory_worker.rs:1718-1773`); counter formatting and increment are at `crates/eggui-server/src/memory_worker.rs:354-405, 896-918`. |
| 4 | The agent-memory node mirrors the compaction summary. | `the_conversation_node_mirrors_the_compaction_after_a_seed` checks the node still equals the digest after a refused seed (`crates/eggui-store/src/agent_memory.rs:1023-1097`). |
| 5 | No schema change, row rewrite, or message deletion. | The implementation scope is recorded at `plans/implementation/bots/021-summary-writer-ownership.md:108-115, 137-141`. The supplied commit range adds no migration file; the claimed-seed test checks the summary, watermark and version remain unchanged (`crates/eggui-store/src/lib.rs:29642-29694`), and the compaction test finds the watermark message in the archived transcript rather than the live read (`crates/eggui-server/src/bots/compaction.rs:1523-1543`). |
| 6 | The full gate set is green and its exact commands/results are recorded. | Parent-recorded final-tree results are listed in the Gates section below; they were not rerun for this closure record. |

## Fallback matrix

- Unclaimed branch — the extraction installs a seed with no watermark; when compaction reaches the threshold, its first digest carries the seed (`crates/eggui-server/src/memory_worker.rs:1322-1375`; `crates/eggui-server/src/bots/compaction.rs:1550-1585`).
- Branch already claimed by compaction — the store refuses the seed with `Claimed`, the extraction note is dropped, the skip is counted, and the job settles as done while the compaction digest remains (`crates/eggui-store/src/lib.rs:8243-8246`; `crates/eggui-server/src/memory_worker.rs:1718-1773`).
- Existing summary drift refusal — remains counted as `summary_drift_rejected`; it does not change the claimed-row ownership rule (`crates/eggui-store/src/lib.rs:8260-8268`; `crates/eggui-server/src/memory_worker.rs:907-915`).

## Gates

Results recorded by the parent on the final tree at `f27aae7`. None was rerun for this record.

| Command | Recorded result |
|---|---|
| `cargo test --offline -p eggui-core -- --test-threads=1` | 23 passed; 0 failed/ignored. |
| `cargo test --offline -p eggui-store -- --test-threads=1` | 305 passed; 0 failed/ignored. |
| `cargo test --offline -p eggui-server --bin eggui -- --test-threads=1` | 971 passed; 0 failed; 5 ignored. |
| `cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings` | Clean. |
| `cargo fmt --all -- --check` | Clean. |
| `npm --prefix web run check` | Svelte check: 0 errors, 0 warnings. |
| `npm --prefix web run build` | Built in 5.71 s. |
| `npm --prefix web run test` | 104 files / 1,054 tests passed (14.16 s). |

## Browser evidence

No browser gate was run. None is required because this plan changes no client surface; no browser result is claimed.

## Measured limits

- The extraction's note is dropped on a branch the compaction has claimed. Its content may be in the closed prefix covered by the digest or in the recent tail carried by the prompt, but the note is still lost and the skip is recorded.
- The new `summary_claimed_skipped` counter lives in the job's diagnostics string and is not yet surfaced in the Memory panel. The owner may want to expose it there. The extraction's memories, jobs, cadence and model are unchanged.
- Parent-recorded live state: `~/.local/share/eggui/eggui.sqlite3` is at schema 56 and has 6 summary rows, all with a watermark. Extraction writes to those rows are now skipped; no live data was rewritten. The pre-repair backup is `backups/eggui-20261130-165933-pre-M020.sqlite3` and its CLI archive is the rollback path. The format-11 live export contains 340 messages, 1 archived marker and 6 summaries.
- The research-time count of 7 summary rows is stale. Conversations `8b14f656` and `a2634c05` were deleted from the live database between the research pass and this plan; it now has 6 rows. The earlier M016-era observation for `8b14f656` (1,904,598 bytes in 349 messages; summary version 18 at 789 B with watermark `64a7683f`) is historical, not current live evidence.

## Recommendation

`closed` — every acceptance item is met and evidenced, and the recorded full gate set is green. No schema, route or client contract changed. The dropped note, diagnostics visibility gap and drift in the live summary rows remain recorded limits.
