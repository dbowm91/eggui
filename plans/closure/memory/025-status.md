# Memory M025 — closure record

Status: **closed.** Implementation commits: `bbb8087` (schema 52, episode labels and maintenance outcome) and `aec865b` (route, DTO and Memory panel). Browser evidence recorded by `663ed5e`.

Plan: [Memory M025](../../implementation/memory/025-episode-fidelity-and-maintenance-visibility.md).

## Implementation scope

- Migration `0052_bot_memory_maintenance_visibility.sql` adds one per-bot last-outcome row. The maintenance pass upserts it in the same transaction.
- Completed wake episodes include bounded, deduplicated tool labels, trigger, reason, outcome and token cost; missing labels render `none recorded`, query errors `not recorded`.
- The policy response carries `last_maintenance`; the Memory panel displays its counters and offers bounded quota/retention edits. `architecture/memory.md` documents the behavior.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| 1. Completed wake episodes preserve trigger/reason/outcome, bounded labels and token cost | `completed_bot_wake_records_deduplicated_tools_and_a_bounded_summary` (`crates/eggui-store/src/agent_memory.rs`) asserts all fields, label deduplication/limit and 4 KiB bound; `wake_tool_label_text_is_capped_at_120_bytes` |
| 2. Missing/error label source degrades truthfully without failing the episode | `completed_bot_wake_without_tool_activity_says_none_recorded` and `wake_tool_label_query_errors_render_not_recorded` (`crates/eggui-store/src/agent_memory.rs`) |
| 3. Last outcome persists/upserts and is returned by policy GET/PATCH | `maintenance_outcomes_upsert_and_rollback_with_the_pass` (`crates/eggui-store/src/bot_memory_maintenance.rs`); `memory_policy_get_and_patch_share_last_maintenance_dto_shape` (`crates/eggui-server/src/bots/mod.rs`); panel branch is in `web/src/lib/components/bots/BotMemoryPanel.svelte` |
| 4. Quota form saves bounded values and preserves prior values on rejection | `saves quota edits and displays the returned values` and `restores saved quotas when the server refuses a policy edit` (`bot-memory-panel.test.ts`); browser test `M025 Memory shows the empty maintenance state and saves bounded quota edits` |
| 5. No provider call or deletion/re-scope/rewrite | `0052_bot_memory_maintenance_visibility.sql` stores counters only; `run_bot_memory_maintenance` is a store transaction in `crates/eggui-store/src/bot_memory_maintenance.rs`; `maintenance_outcomes_upsert_and_rollback_with_the_pass` verifies rollback |
| 6. Schema 52 replays and gates pass | `schema_40_backfills_every_existing_bot_to_a_root_agent` (`crates/eggui-store/src/agents.rs`) resets the fixture to user_version 39 and verifies upgrade to 52; store: 295 passed, 0 failed; server bin: 928 passed, 0 failed, 5 ignored; core: 23 passed; Clippy clean; cargo fmt clean; web check 0 errors/0 warnings, build passes, tests 1,047 passed across 103 files |

## Browser evidence

`npx playwright test e2e/bot-memory-line.spec.ts` → 5 passed. Screenshots: [01-memory-last-run-and-quota-round-trip.png](025/screenshots/01-memory-last-run-and-quota-round-trip.png) and [02-memory-out-of-range-refused.png](025/screenshots/02-memory-out-of-range-refused.png). The first captures the empty maintenance state plus quota round-trip; the server route test covers a non-null maintenance DTO.

## Acceptance and limits

The browser test does not display a completed maintenance outcome; it verifies the empty state and quota edits. The maintenance DTO's `updated_at_ms` equals `ran_at_ms` because the store outcome exposes one timestamp.

Unrelated known issue: `web/e2e/bots.spec.ts` has four stale assertions (context section names/order, disclosure wording, one memory-proposal timeout). It was last updated in `a2ad5e3`, before M015–M021 added `bot_memory`, `episodes` and `harness_development` context sections; it is not caused by M022–M027 and was not changed here.

## Handoff

M025 makes the last maintenance result available to M022 canary reporting and the owner panel.
