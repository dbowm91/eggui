# Memory M016 — closure record

Status: **closed with exceptions.**

Implementation commit: `5bc3de8` (`feat(memory): add long-running bot memory and bounded harness self-improvement`).

Plan: [Memory M016](../../implementation/memory/016-bot-wake-episodes-and-retention.md).

## What changed

- Migration 0048 adds per-bot memory policy defaults and retention classes for episodes and summary nodes.
- A completed bot wake writes a deterministic, bounded episode in the same transaction as its terminal state; a keyed insert makes replay idempotent.
- The five-minute maintenance pass writes one count-only rollup per over-threshold day and demotes eligible warm episodes and nodes without deleting rows.
- The owner can inspect episodes by retention class, policy, counts and the latest maintenance outcome. Ordinary prompt reads use hot/warm only.

## Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. Every completed bot wake has exactly one episode; no other terminal state writes one | `a_completed_bot_wake_writes_one_idempotent_episode` (`crates/eggui-store/src/lib.rs:31574-31630`) checks one episode and an idempotent replay. `finish_bot_wake` calls the writer only for completed state in its immediate transaction (`lib.rs:7275-7309`); `insert_bot_wake_episode` rejects non-completed states (`agent_memory.rs:601-635`). `completed_bot_wake_records_deduplicated_tools_and_a_bounded_summary` checks tool de-duplication and the 4 KiB cap (`agent_memory.rs:1584-1628`). |
| 2. Episodes/nodes carry retention classes; context reads hot/warm only; manager and export read all classes | Migration 0048 adds both columns with warm defaults (`0048_bot_wake_episodes_and_retention.sql:22-25`). Ordinary queries filter hot/warm (`agent_memory.rs:302-317, 375-394`); owner episode and manager queries are unfiltered unless a class filter is requested (`bot_memory_maintenance.rs:363-396`, `agent_memory.rs:276-300`). Portable export selects all rows (`portable.rs:199-202`). `memory_episode_and_policy_dto_serde_goldens` verifies the class in the API DTO (`bots/mod.rs:3991-4021`). Portable export omits the class field; see limits. |
| 3. The rollup is idempotent and bounded | `bot_memory_maintenance_rolls_up_and_demotes_without_deleting` verifies one rollup for an over-threshold bucket (`lib.rs:31483-31508`). The pass inserts one short count-only node keyed by agent/day with `INSERT OR IGNORE` (`bot_memory_maintenance.rs:165-188`). **Partial against the plan’s local-day design:** grouping uses UTC day, not the owner’s local day. |
| 4. Over-quota demotes without deleting; protected rows are never demoted | The same maintenance test verifies 15 demotions, all 25 episode rows remain, and the active-playbook-cited episode stays warm (`lib.rs:31524-31570`). **Partial against the planned quota work:** the pass does not call memory consolidation; it demotes episodes/nodes and may still report quota exceeded. Warm summary-node demotion also has no protection predicate (`bot_memory_maintenance.rs:220-297`). |
| 5. Policy is per bot, bounded and visible; a missing row uses defaults | `bot_memory_policy` returns `BotMemoryPolicyRecord::defaults` when the bot has no row (`lib.rs:4675-4704`); the migration keys policy by `bot_id` (`0048...sql:10-20`). GET/PATCH expose policy and last outcome with validation (`bots/mod.rs:1061-1163`); `memory_policy_get_and_patch_share_last_maintenance_dto_shape` checks the route shape (`bots/mod.rs:3908-3957`). |
| 6. Crash/restart does not duplicate an episode or leave a partial rollup | The writer and maintenance pass use immediate transactions (`lib.rs:7275-7331`, `bot_memory_maintenance.rs:141-142, 323-325`); replay is covered by `a_completed_bot_wake_writes_one_idempotent_episode`, and injected rollback by `maintenance_outcomes_upsert_and_rollback_with_the_pass` (`bot_memory_maintenance.rs:441-502`). **Partial:** no process crash/restart simulation was found. |
| 7. Full store/server/web gates pass and browser gate covers the views | **Partial.** The gate block below records the run: core 23 passed, store 295 passed, server 928 passed and 5 ignored, Clippy and rustfmt clean, web check 0 errors/0 warnings, web build pass, web tests 1,047 passed across 103 files, e2e/bots.spec.ts 12 passed and e2e/bot-memory-line.spec.ts 5 passed. The browser gate covers the episode list, the class filter and the quota round-trip in `e2e/bot-memory-line.spec.ts`; the cold-row retention case and the context inspector are not covered by a browser gate. |

## Commands and results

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

## Migration and compatibility

Migration `0048_bot_wake_episodes_and_retention.sql` sets `PRAGMA user_version=48`; `lib.rs:13457-13462` applies it from version 47. The current crate constant is `SCHEMA_VERSION = 54` (`lib.rs:71`) after later migrations. The migration is additive and existing episodes/nodes default to warm. Portable export/import queries include all rows but omit `retention_class` (`portable.rs:199-202, 1014-1039`), so a cold row may be restored as warm under the schema default.

## Known risks and limits

- Rollup uses SQLite `date(ended_at_ms/1000,'unixepoch')` (`bot_memory_maintenance.rs:165-174`), which groups by UTC day. Episodes around the owner’s midnight can land in a different rollup than local-day grouping would produce.
- Quota maintenance does not trigger consolidation. It counts active memory items but only demotes episodes and nodes; when no eligible rows remain it records `quota_exceeded` rather than deleting or rewriting data.
- Summary nodes are demoted without an active-playbook protection predicate. The current protection helper covers episode references only (`bot_memory_maintenance.rs:69-95, 272-286`).
- Portable export includes every episode/node but does not serialize retention class, so a round trip can make cold history warm and eligible for ordinary context again.
- The pass runs on the five-minute bot maintenance cadence; paused bots are not rolled up until maintenance runs. No process-restart simulation or full store/server/web/browser gate was run here.

## Recommendation

**Closed with exceptions.** The writer, retention filters, rollup, demotion and policy path are present. Keep the UTC grouping, consolidation, summary-node protection, export-class and restart/gate limitations visible when using this milestone as M017 evidence.