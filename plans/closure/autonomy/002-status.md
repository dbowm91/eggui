# A002 — Agents, groups and work items: closure record

Status: **implemented; repository-wide formatting and strict Clippy gates remain blocked by pre-existing baseline drift**.
Plan: [A002 implementation plan](../../implementation/autonomy/002-agents-groups-and-work-items.md).
Architecture: [Agents, groups and work items](../../../architecture/agents.md).

Implementation commit: **none**. Work remains uncommitted on main at HEAD f1b0ffa; no commit or push was made.

## What changed

- Added additive schema 40 for agents, task groups, items and events; backfilled each existing bot as a root agent, projected bot updates to roots, inherited root workspaces, and cleaned up non-root owned resources on delete (crates/eggui-store/migrations/0040_agents_groups_and_work_items.sql:1, registered at crates/eggui-store/src/lib.rs:13009, crates/eggui-store/src/lib.rs:12758).
- Added transactional root/child agent storage, active-descendant slot validation, hierarchy queries, hidden resource creation/filtering, lifecycle, work-item transitions, and group/event storage (crates/eggui-store/src/agents.rs:312, crates/eggui-store/src/agents.rs:474, crates/eggui-store/src/agents.rs:513, crates/eggui-store/src/agents.rs:688).
- New bot creation inserts its root-agent projection in the existing transaction (crates/eggui-store/src/lib.rs:4399, crates/eggui-store/src/lib.rs:4474). Added typed agent/work routes and admission tests (crates/eggui-server/src/main.rs:1103, crates/eggui-server/src/agents.rs:434).
- Added agent API/state, hash routes, sidebar entry, read-only tree/detail UI and tests (web/src/lib/routes.ts, web/src/lib/agents-state.svelte.ts, web/src/lib/components/agents/AgentsPage.svelte, web/e2e/agents.spec.ts:48).
- Documented hierarchy, budgets, work objects, and explicit A002 non-goals (architecture/agents.md:3, architecture/bots.md, plans/001-terminology-and-domain-model.md).

## Acceptance evidence

| Requirement | Evidence / result |
|---|---|
| Existing bots project to root agents without replacing bot ownership. | Migration selects every bots row and maps active/paused/other to active/paused/retired (crates/eggui-store/migrations/0040_agents_groups_and_work_items.sql:145-160). Store migration fixture covers active, paused and retired bots, checks three roots and active/paused fields (crates/eggui-store/src/agents.rs:935). New-bot root insertion is in the bot transaction (crates/eggui-store/src/lib.rs:4474). The retired fixture is present but its resulting agent state is not directly asserted by that test. |
| Three-level or deeper hierarchy is representable and visible. | Store creates child nodes with parent/depth checks; frontend state test builds root → lead → sub-lead (crates/eggui-store/src/agents.rs:513; web/src/lib/agents-state.test.ts:31). E2E asserts three cards and sub-lead visibility (web/e2e/agents.spec.ts:71-83); captured [tree](002/screenshots/agents-three-level-tree.png) (1280×720). |
| Slot accounting rejects over-budget creation/resume and pause frees capacity. | Store matrix below and active-descendant test (crates/eggui-store/src/agents.rs:1044); E2E checks root slot display and that pausing lead + descendant frees all four slots (web/e2e/agents.spec.ts:66-102). |
| Agent conversations stay out of user-facing lists. | Store exclusion test covers Recents, Projects and search (crates/eggui-store/src/agents.rs:1273); browser asserts ordinary Recents remain while the lead conversation is absent from conversation list and Recents (web/e2e/agents.spec.ts:74-83). Folder and workspace separation is also covered by store tests (crates/eggui-store/src/agents.rs:1349). |
| Routes enforce admission and return typed errors; work objects transition. | Router registers agent/group/item/event endpoints (crates/eggui-server/src/main.rs:1103-1141). Post-fix tests: agent_routes_enforce_host_and_origin_admission and agent_and_work_routes_report_typed_errors_and_round_trip_work (crates/eggui-server/src/agents.rs:434, crates/eggui-server/src/agents.rs:465). Store group/item/event, idempotency, transition, archive and live-group delete guard evidence is in groups_items_events_transitions_archive_and_delete_guard_work (crates/eggui-store/src/agents.rs:1093). |
| Root cascade and owned-resource cleanup are safe. | Root-delete test covers descendants and their hidden resources (crates/eggui-store/src/agents.rs:1217); migration cleanup trigger preserves root-owned resources and removes non-root-owned ones (crates/eggui-store/migrations/0040_agents_groups_and_work_items.sql:135-143). |
| Owner tree remains read-only; A002 does not ship delegation, messages, grants or memory retrieval. | UI is a read-only tree/detail page; scope exclusions are recorded in architecture/agents.md:40-51 and in the plan. No delegation/run/message/grant/retrieval route was added in this milestone. This is scope inspection, not a negative runtime test. |

### Backfill matrix

| Existing bot state | Root agent state from migration | Test evidence / limit |
|---|---|---|
| active | active | Active fixture asserts kind=main, active, persistent, parent/conversation/folder null (crates/eggui-store/src/agents.rs:957-975). |
| paused | paused | Paused fixture asserts paused state (same test). |
| retired | retired | SQL CASE maps all non-active/non-paused states to retired; retired bot is included in fixture and in the three-root count, but mapped state is not directly asserted. |
| all rows | kind=main, persistent, no parent; bot id unique; workspace projected from latest live workspace | Migration SQL (crates/eggui-store/migrations/0040_agents_groups_and_work_items.sql:147-160). No production/live database was read or migrated. |

The bot table and bot-owned conversation/folder remain canonical; roots resolve those resources through bot_id. Schema 40 is additive over 39. New bot and root insertion remain in one store transaction. The existing bot create route behavior was exercised by the bot regression run and full server suite.

### Slot accounting matrix

The accounting rule is child.slot_budget + 1 reserved by each active child; inactive subtrees do not count.

| Scenario | Parent budget | Child allocation | Observed |
|---|---:|---:|---|
| Store: one active lead | root 3 | lead budget 1 → 2 used | 2 used, 1 available. A second lead of budget 1 is refused. |
| Store: pause, reuse, resume | root 3 | pause first lead; create second lead budget 1 | second lead uses 2; resuming first is refused because 4 would exceed 3. |
| Browser: root → lead → sub-lead | root 4; lead 2 | lead reserves 3 at root; sub-lead reserves 1 at lead | 3/4 root and 1/2 lead shown. Pausing lead pauses subtree and yields 0/4 root slots used. |

## Verification

All test/server/e2e commands used isolated data and config beneath target; no live database was used.

| Command | Result |
|---|---|
| EGGUI_DATA_DIR=$PWD/target/a002-store-post-clippy-data-20261119-2915 EGGUI_CONFIG_DIR=$PWD/target/a002-store-post-clippy-config-20261119-2915 cargo test -p eggui-store | **216 passed, 0 failed, 0 ignored** after the lint edits. |
| EGGUI_DATA_DIR=$PWD/target/a002-server-post-fix-data-20261119-3000 EGGUI_CONFIG_DIR=$PWD/target/a002-server-post-fix-config-20261119-3000 cargo test -p eggui-server agents::tests -- --nocapture | **2 passed, 0 failed** after the lint edits. |
| EGGUI_DATA_DIR=$PWD/target/a002-server-data-rerun-20261119-2710 EGGUI_CONFIG_DIR=$PWD/target/a002-server-config-rerun-20261119-2710 cargo test -p eggui-server | **867 passed, 0 failed, 4 ignored** (full suite before the final Clippy-only store refactor; focused server route tests reran after it). |
| cd web && npm exec --yes --package=node@22 -- node node_modules/vitest/vitest.mjs run src --pool=forks --maxWorkers=2 | **996/996 passed**. |
| npm --prefix web run check | Passed: 0 Svelte/type errors and 0 warnings. |
| npm --prefix web run build | Passed; existing Rollup dependency-comment and chunk-size warnings. |
| npx playwright test e2e/agents.spec.ts | **1/1 passed** with fresh target data/config and ports 4513–4516; covers three-level tree, hidden Recents, keyboard, axe and paused slots. |
| npx playwright test e2e/agents.spec.ts e2e/bots.spec.ts e2e/sidebar.spec.ts | **19 passed** with fresh target data/config and ports 4523–4526. |
| rustfmt --edition 2024 --check --config skip_children=true crates/eggui-store/src/agents.rs | Passed after the lint edits. |
| git diff --check | Passed after the implementation changes. |
| cargo clippy -p eggui-store --all-targets -- -D warnings -A clippy::too_many_arguments -A clippy::needless_option_as_deref | Passed; only the two pre-existing baseline lint classes were allowed. |
| EGGUI_DATA_DIR=$PWD/target/a002-clippy-data-20261119-2825 EGGUI_CONFIG_DIR=$PWD/target/a002-clippy-config-20261119-2825 cargo clippy --workspace --all-targets -- -D warnings | **Blocked by baseline lints only**: needless_option_as_deref at crates/eggui-integrations/src/openai.rs:497; too_many_arguments at crates/eggui-store/src/bot_mcp.rs:165, 496, 544. No A002 lint remains in this run. |
| cargo fmt --all -- --check | **Blocked by formatter drift outside A002**: crates/eggui-integrations/src/openai.rs, crates/eggui-server/src/bots/mod.rs, crates/eggui-server/src/pets.rs, crates/eggui-server/src/questions.rs. Scoped A002 store formatting passes; unrelated files were not changed. |

## Migration and rollback

Migration 0040 runs inside the store's immediate migration transaction (crates/eggui-store/src/lib.rs:12575, crates/eggui-store/src/lib.rs:12758). There is no schema-40 down migration. To roll back the deployment, restore a pre-migration database backup together with the prior binary; an older binary refuses a database whose schema version is newer than it supports (crates/eggui-store/src/lib.rs:12570-12573). A general failed-upgrade transaction test exists (crates/eggui-store/src/lib.rs:18139), but no deliberate mid-0040 failure injection or downgrade test was run.

## Known risks / unverified

- Strict workspace formatting and Clippy remain red on existing non-A002 files/lints listed above; therefore all administrative gates are not green.
- The migration was tested on isolated fixtures, not a production-sized database; migration duration and live inventory are unverified.
- The retired→retired backfill mapping is in SQL but is not explicitly asserted in the A002 backfill test.
- Concurrent slot updates are serialized transactionally, but no high-contention stress test was run.
- No delegation, agent execution, memory retrieval, or live provider behavior is tested or implemented; these are intentional later-milestone scope exclusions.
- Existing unrelated dirty files and chat screenshots in the checkout were preserved. The 20 bot screenshots rewritten by the regression run were restored. No commit or push was made.

## Final line gates

The whole A001–A008 line was gated together after this milestone landed. The
current numbers are in the roadmap's
[final line gates](../../subsystems/autonomy-roadmap.md#final-line-gates); the
table above is this milestone's own point-in-time measurement.
