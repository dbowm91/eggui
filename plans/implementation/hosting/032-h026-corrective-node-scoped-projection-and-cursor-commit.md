# Hosting H032 — H026 corrective: node-scoped backup projection and success-committed cursors

Status: **conditionally closed** (2026-12-15; [closure record](../../closure/hosting/032-status.md)). Corrective to [H026](026-bounded-operations-readiness-admin-backup-scheduling-and-worker-fairness.md), drafted from the 2026-12-15 read-only review of `a4e5097..4875a9d` at HEAD `4875a9d`. The review found that scheduled backup projection still pages all placements globally and filters to the local node afterward, so at the production projection limit a node with 10,000 placements needs roughly forty 60-second ticks to reach its accounts; and that both backup and schedule projection advance their rotation cursor before page work succeeds, so a control error silently skips a page until the cursor wraps.

Repository baseline: `4875a9d` (branch `feat/reconcile-agent-web-memory-20261122`, with the pre-existing owner closure assets left untouched). No schema migration or new index (control schema stays 9) and no new ADR.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md). Applicable ADRs:
[ADR-0045](../../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md) (placement, router and node lifecycle),
[ADR-0046](../../adrs/ADR-0046-control-plane-storage.md) (SQLite and Postgres control planes) and
[ADR-0049](../../adrs/ADR-0049-content-plane-ha.md) (backup interval and retention semantics that must not move). No new ADR: no schema, index, placement rule, admin contract, backup interval, bundle format or worker lease contract moves.

Primary class: control-plane paging and durable-work projection cursor correctness.

## 1. Objective

H026 made readiness, admin listings, backup and schedule projection, retention and worker claims bounded by page, batch or cache. The review of `4875a9d` found two correctness defects in the projection paths and one unexecuted evidence obligation:

- Backup projection calls the global `list_placements_page(limit, cursor)` and then filters the returned page by `placement.node_id == node_id`. With `WORKER_PROJECTION_LIMIT = 256` and a 60-second tick, a node must scan the whole installation's placement set once to collect its own accounts; at 10,000 placements that is about forty ticks, roughly forty minutes, before an account is reached. The node-scoped shape H026 required was not implemented in the control store or the scheduler.
- Scheduled backup projection and schedule projection both update their rotating cursor before reading settings/work items/accounts or enqueuing/seeding. A transient control error in the page body returns without restoring the old cursor, so that page is skipped until the rotation wraps (up to the same tens-of-minutes window, or longer for many nodes), delaying or missing a due backup/schedule projection.
- H026's closure correctly records that the 2,000- and 10,000-account backup-projection call-count/timing fixtures were never run. This corrective must supply the multi-node proof for the new node-scoped paths and must not claim the old global scan was bounded without it.

This plan adds a node-scoped placement page backed by the existing `account_placement_node(node_id, state)` index on SQLite and Postgres for backup projection, makes both backup and schedule projection advance cursors only after the page's work succeeds, and adds error-injection and 2,000/10,000-account fixtures. It changes no schema, index, admin API, backup interval, bundle format, lease rule or worker fairness rule.

## 2. Readiness and dependencies

- **HARD:** H009, H011, H012, H013, H016, H017, H018, H019, H020 and H021 are closed; H026 is conditionally closed and this plan is its corrective pass. H022 is soft (capacity evidence consumer); H024 and H025 are soft; H027 is independent; H029 shares the admin DTO/generated client and is not changed here. H030, H031 and H033 are separate corrective lines.
- **INTERFACE:** `crates/eggui-control/src/backend.rs` (shared placement-page contract and backend trait), SQLite and Postgres control backend modules, `crates/eggui-control/migrations/0007_control.sql` (existing index definition, read-only reference), `crates/eggui-server/src/scheduled_backup.rs`, `crates/eggui-server/src/worker_fleet.rs`, `crates/eggui-server/src/main.rs` (projection loops and `WORKER_PROJECTION_LIMIT`), `docs/hosting-deployment.md`, and `plans/closure/hosting/026-status.md`.
- **OPERATIONAL:** SQLite and local Postgres control suites; focused server projection tests and multi-node fixtures run in-process against the test stores. No external service beyond local Postgres is required; no secret appears in logs, reports or commands.

## 3. Inspected current-state evidence

Every item below is read from `4875a9d`.

**F1 — Backup projection pages globally, then filters to one node.** `scheduled_backup` calls `list_placements_page(limit, cursor)` and subsequently keeps only entries whose `placement.node_id == node_id` (`crates/eggui-server/src/scheduled_backup.rs:88-100`). Production uses `WORKER_PROJECTION_LIMIT = 256` (`crates/eggui-server/src/main.rs:1531`), which the loop passes as the page limit (`main.rs:1666-1715`). The backup loop ticks every 60 seconds (`main.rs:1757`), and the schedule loop also sleeps 60 seconds between ticks (`main.rs:1717-1742`). With 10,000 placements across the installation, each tick can examine only 256 global placements before filtering, so a node's account is reached only after roughly 40 ticks (about 40 minutes) even when that node owns a small share of the placements; a dense node must repeatedly scan the global rotation. The control schema already has `account_placement_node(node_id, state)` in both SQLite and Postgres (`crates/eggui-control/migrations/0007_control.sql` lines 27 and 34), so node-scoped paging does not need a new index.

**F2 — Projection cursors advance before the page succeeds.** In backup projection, the cursor is stored at `scheduled_backup.rs:90-92` before the page's settings read, work-item read and `enqueue_work_items` call complete. In schedule projection, `worker_fleet` stores its cursor at `worker_fleet.rs:578-579` before `accounts_to_service_among`, schedule seeding and placement projection run. If any of those control reads or writes returns an error, the page's work is skipped while the cursor has already moved past it; the page is not retried until the cursor wraps through the full global set. At the production page size and tick interval that is tens of minutes per skip, and a transient store error can therefore delay or drop a due backup projection.

**F3 — H026's large-account projection fixtures were not run.** The H026 closure (`plans/closure/hosting/026-status.md`) states that the 2,000/10,000-account backup-projection call-count/timing fixtures and the focused admin browser smoke were not run; its requirements-to-evidence table records that no scale claim is made for projection. The 10,000-stored-account probe sample that was recorded covers a different single-node probe and does not exercise multi-node placement rotation or cursor failure semantics.

## 4. Why H026's gates missed these defects

- Projection tests ran with small fixtures and a single node, where the global page is larger than the placement set and the local-node filter removes little or nothing. They did not plant a second node's placements ahead of the local node's placements in the global rotation, so the O(global placements) scan never showed up as a missing account or call count.
- No test asserted the shape of the control-store query: the existing `list_placements_page` contract test only proves limit/cursor paging over the global set; there was no node-scoped page method or contract test to demand an index-backed node filter.
- Cursor tests checked the happy path: cursor advanced after a successful page. They did not inject a control error in the settings read, work-item read, enqueue or seed steps and then run a second tick to assert the same page is retried instead of skipped.
- The 2,000/10,000-account call-count/timing fixtures were recorded as unmeasured in the closure, so the bounded-work claim rested on code inspection rather than measured page behavior.

## 5. Invariants and non-goals

- **Node-scoped bounded backup work; bounded schedule pages.** Backup projection processes only the local node's eligible placements; its node-scoped page is bounded by the existing configured page limit and does not scan or sort another node's work, using the existing `account_placement_node(node_id, state)` index (`EXPLAIN`/`EXPLAIN QUERY PLAN` must confirm the query does not defeat the page bound). Schedule projection is account-sourced through `list_accounts_page`, not placement-sourced, and keeps H026's bounded rotating account page; if the large fixtures show cross-node accounts still defeat its bound, an additive node-scoped account page/join over the existing placement index is allowed only within this same no-schema stop condition. No new schema, migration or index is added.
- **Complete rotation and fairness.** Every eligible backup placement for a node is visited by its rotation within a bounded number of ticks proportional to that node's own eligible set, not the installation's placement count; schedule projection's account-page rotation remains bounded and fair. Nodes' backup rotations are independent; a larger or slower node does not starve another node's rotation.
- **Success-committed cursor.** A projection cursor advances only after the entire page's work succeeds (reads, seeding, enqueue/projection). Any control error or cancellation leaves the previous cursor in place so the next tick retries the same page. Retrying is safe and idempotent with H026's bulk enqueue contract (queued/live-leased items are not overwritten and duplicates are not created).
- **Preserve H026/H019 semantics.** Backup due/retry/three-bundle retention semantics, H019 work-item lease renewal/fencing, worker concurrency/fair per-kind claims, readiness freshness cache, and admin pagination DTOs/generated clients are unchanged. The global admin placements page remains unchanged.
- **No schema or contract move.** Control schema stays 9; no migration, new index, new required environment variable, route, DTO, backup interval, bundle format or work-item state changes.
- **Non-goals:** durable or cross-process projection cursors, a new projection ledger table, changing the 60-second tick or page-size default, changing how backup intervals or retries are scheduled, re-running the full H022 matrix, or changing admin web UI/browser behavior. The H026 focused admin browser smoke remains outside this corrective unless separately executed; no unmeasured browser claim is made.

## 6. Expected changes

### 6.1 Add a node-scoped placement page in the control store

- Add a node-scoped page method to the shared control backend contract, for example `list_placements_page_for_node(node_id, ...limit, cursor...)`, matching the existing placement page validation and `next_cursor` shape but filtering by `node_id` (and the existing state/eligibility filter) before paging.
- Implement it for both SQLite and Postgres using the existing `account_placement_node(node_id, state)` index with a keyset on `account_id` and the validated bounded limit. Do not change the global `list_placements_page` used by admin endpoints.
- Confirm with `EXPLAIN`/`EXPLAIN QUERY PLAN` on both SQLite and Postgres that the node/state filter plus `account_id` keyset stays within the existing index and the bounded page budget; if it requires a new index or scans/sorts beyond that budget, invoke the stop condition rather than adding schema or overstating the bound.
- Extend the shared backend contract suite (the H011 SQLite/Postgres contract runner) with node-scoped page checks: multiple nodes, empty node, exact page coverage without gaps or duplicates across cursor rotation, invalid cursor/limit rejection, and deterministic `next_cursor`. Record the query-plan evidence and confirm `0007_control.sql` already defines the index; do not add a migration.

### 6.2 Use node-scoped pages and success-committed cursors in backup projection

- In `scheduled_backup.rs`, replace the global `list_placements_page` + `placement.node_id == node_id` filter with `list_placements_page_for_node` for the local node, keeping the existing page limit, eligibility/due rules, settings/work-item batch reads and bulk enqueue semantics.
- Compute the next cursor without storing it; run the page's reads and enqueue to completion; commit the new cursor only after every step succeeds. On any control error, cancellation or failed enqueue, keep the previous cursor so the same page is retried on the next tick. Record the failure with a redacted log/metric and continue the loop without advancing.
- Preserve per-node rotation so a node's cursor passes only over its own eligible placements and wraps at the end of its own set.

### 6.3 Make schedule projection commit its cursor only after success

- `worker_fleet::reconcile_due_schedules_page` is account-sourced: it pages `list_accounts_page`, then calls `accounts_to_service_among`, bulk seeding and projection. Keep that bounded rotating account page (or add a no-schema node-scoped account page/join over the existing placement index only if the fixtures show it is required); do not route schedule projection through the placement-only `list_placements_page_for_node` unless accounts are joined back from the page, preserving bounded bulk seeding and the existing projection batches.
- Stage the next cursor locally and commit it only after `accounts_to_service_among`, schedule seeding and projection all succeed. On error or cancellation keep the previous cursor and retry the page next tick; seeding/projection remain idempotent under retry.

### 6.4 Add multi-node, error-injection and 2,000/10,000-account gates

- Add multi-node fixture tests (at least two nodes with interleaved placement order) proving backup projection services each node's accounts within a bound based on that node's own placement count, and that a second node's placements do not consume the first node's page budget or delay its tick. For schedule projection, assert bounded account-page rotation and no skipped page on error; record its account-page call/coverage observations separately from backup placement scope.
- Add error-injection tests for each read and write stage of both loops (settings read, work-item read, enqueue, account selection, seeding, projection): assert the previous cursor is preserved, the same page is retried on the next tick, no page is skipped until wrap, and retry produces no duplicate or overwritten work.
- Add the 2,000- and 10,000-placement/account multi-node fixtures H026 listed as unmeasured, recording control-call counts per tick/page and local fixture timings. Label them as fixture observations, not service objectives; for backup projection assert page calls are proportional to the local node page limit rather than the global placement count and that all eligible accounts are covered within the expected rotation bound; for schedule projection record account-page call counts and coverage without claiming placement-node scope unless an allowed node-scoped account page/join is added.
- Update the H026 closure table, hosting deployment/operations documentation, and roadmap/registry status text with the corrected node-scoped backup-projection and success-committed cursor semantics; record remaining unmeasured items (including H026's admin browser smoke if still not run) honestly.

## 7. Work packages

1. **Control-store node-scoped placement page.** Add the shared contract method, SQLite and Postgres implementations using the existing index, keyset paging and validation, and shared contract tests. Gate: `cargo test -p eggui-control --lib` and the Postgres contract run.
2. **Backup projection node scoping and cursor commit.** Switch `scheduled_backup.rs` to node-scoped pages and commit the cursor only after all page work succeeds; add multi-node rotation and error-injection tests. Gate: focused `scheduled_backup` tests.
3. **Schedule projection success-committed cursor.** Keep `worker_fleet.rs`'s bounded rotating account page (adding a node-scoped account query/join only if the fixtures require it within the no-schema stop condition), stage and commit the cursor only after all page work succeeds; add rotation and error-injection tests. Gate: focused `worker_fleet` tests.
4. **2,000/10,000 fixtures and call-count evidence.** Add the multi-node large-fixture tests, run them, and record control-call/page and coverage results; verify no migration/index diff. Gate: focused projection fixture tests.
5. **Documentation, closure and broad gates.** Update H026 closure and hosting docs, run formatting, clippy, control SQLite/Postgres suites and the full server suite, and write `plans/closure/hosting/032-status.md`.

## 8. Crash, cancel and concurrency semantics

- Projection cursors remain process-local scheduler state; no durable cursor or schema is added. A process crash or restart resets the rotation, which is safe because due checks and enqueue/seeding are idempotent and re-evaluate current state. No work is marked done merely by projection.
- Cursor commit is ordered last: reads and enqueue/seeding happen first, and only then is the local next-cursor value stored. A cancellation, error or panic before that point leaves the previous cursor in place, so the next tick retries the same page. A panic in one page must not poison the node's rotation or block other schedulers.
- If enqueue succeeds and a later step reports failure, the page is retried; H026's bulk enqueue contract deduplicates and does not overwrite queued/live-leased rows, so retry is safe. No new lock is introduced around cursors; the existing single scheduler owner/single-flight and worker lease semantics remain.
- Backup node-scoped reads and schedule account-page reads are read-only and cannot block content-node work; each node's backup rotation is independent, and multiple nodes do not share a cursor. SQLite/Postgres page queries remain bounded per call.

## 9. Migration and compatibility

No schema migration, index, table or column change; control schema stays 9, and the control migration diff is empty. The node-scoped page method is additive to the control backend contract and does not alter the existing global admin placement page or its cursor format. Cursors remain in-memory and have no persisted compatibility format. Backup interval, retry/backoff, three-bundle retention, bundle format, readiness freshness TTL and cache, admin DTOs/generated client, worker concurrency/fairness and H019 lease renewal/fencing are unchanged. No new environment variable or route is added, so existing SQLite and Postgres deployments continue without migration; the behavioral corrections are that backup projection reads only the local node's page and both backup and schedule projection retry a failed page instead of skipping it after cursor advance.

## 10. Tests and verification commands

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p eggui-control --lib` (SQLite shared contract, including node-scoped placement page)
- `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` (Postgres shared contract)
- `cargo test -p eggui-server --bin eggui -- scheduled_backup --test-threads=1`
- `cargo test -p eggui-server --bin eggui -- worker_fleet --test-threads=1`
- `cargo test -p eggui-server --bin eggui -- --test-threads=4` (full server suite)
- `git diff --exit-code -- crates/eggui-control/migrations crates/eggui-store/migrations` (no schema/index diff)
- The 2,000/10,000 multi-node projection fixtures, recording control-call counts, coverage and local timings in the closure record.

## 11. Acceptance

1. `list_placements_page_for_node` (or equivalent) exists in the shared control backend contract with SQLite and Postgres implementations, keyset paging on `account_id`, validated limit/cursor and `next_cursor`, using the existing `account_placement_node(node_id, state)` index with `EXPLAIN`/`EXPLAIN QUERY PLAN` evidence showing bounded page work; the global admin placements page is unchanged.
2. Backup projection processes only the local node's eligible placements; in a two-node fixture each node's backup accounts are covered within a bound proportional to that node's own eligible count, not the installation's global placement count, with no gaps or duplicates across rotation. Schedule projection keeps bounded account-page rotation (or an allowed no-schema node-scoped account page/join if fixtures require it) and is covered by rotation/error-injection tests.
3. Both loops commit their cursor only after all page work succeeds; injected errors at each read/seed/enqueue/projection stage preserve the previous cursor, retry the same page on the next tick, do not skip a page until wrap, and retry without duplicate/overwritten work items.
4. The 2,000- and 10,000-account multi-node fixtures run and record control-call counts, coverage and timings; they demonstrate backup page work bounded by the configured page limit and the local node set, record schedule projection account-page observations separately, and make no unmeasured projection scale claim beyond the recorded fixture observations.
5. H026's closure, hosting documentation and roadmap/registry records are reconciled to the corrected behavior, including any remaining unmeasured items (such as the H026 admin browser smoke if still unrun); `plans/closure/hosting/032-status.md` records the works-to-evidence matrix and exact commands/results.
6. No schema, migration, index, route, DTO, backup interval, bundle format, readiness cache or lease/fairness behavior change; no secret appears in logs, reports or fixture output.

## 12. Stop conditions

Stop and re-scope if: a bounded node-scoped page cannot be served by the existing `account_placement_node(node_id, state)` index without adding an index, migration or schema change (split a schema plan and do not add it here); correctness requires a durable or cross-process projection cursor or a new projection ledger/table; the node-scoped contract cannot be implemented consistently on both SQLite and Postgres with the same cursor semantics; changing schedule projection requires altering H019 lease/fencing or H026's bulk enqueue idempotency contract; or the 2,000/10,000 fixtures cannot run locally (record the unmeasured status honestly rather than claiming a scale bound). In those cases land only the verified subset and record the stop reason in the H032 closure.

## 13. Closure evidence and handoff

Closure evidence lives in `plans/closure/hosting/032-status.md`: works-to-evidence matrix mapping each acceptance item to code/tests, exact commands/results including both SQLite and Postgres contract suites, the 2,000/10,000 multi-node call-count/coverage/timing tables, error-injection results, the empty migration-diff check, and explicit unmeasured items with reasons. Reconcile the H026 closure record's projection evidence and link this corrective. Handoff: H029's admin DTO/client is untouched; H030's evidence-scope corrections are independent; H033 is the separate H027 corrective; H028 may reference the corrected projection semantics as written. No secret appears in the closure record, logs or fixture output.
