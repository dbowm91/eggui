# Autonomy A014 — The owner task queue: closure record

Status: **closed**, 2026-12-07. No schema, no new event and no new export field. All seven acceptance
items are met. The owner has one place that lists every work item across the agent tree with its
state, assignee, budget, verification, result summary, deliverables and open questions, and the
queue's three actions reuse the routes that already existed.

Plan: [014-owner-task-queue](../../implementation/autonomy/014-owner-task-queue.md).
Source roadmap: [autonomy roadmap](../../subsystems/autonomy-roadmap.md).
Authority: [ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md). No new ADR: the plan is
a read model over tables that already exist.

Baseline: `7c58094` plus the committed Integration M019 tree (`aa21f0f`).

## What changed

| Area | Change |
|---|---|
| Store | New `crates/eggui-store/src/work_items.rs`: `owner_root_agent` resolves the account root when the client names none, and `list_owner_work_items` is one bounded, subtree-scoped query with cursor paging, a default limit of 25, a cap of 100 and a 12 KiB projection cap. |
| Server | `crates/eggui-server/src/agents.rs`: `WorkItemsQuery` and the `owner_work_items` handler. The queue never writes; the actions are separate routes. |
| Verification door | `POST /api/v1/task-items/{id}/verify` — the one addition the plan's assumption required. The plan stated that verify, waive and cancel call existing routes; waive and cancel do, but the verification action existed only as the `task_verify` agent tool, so the queue had no door onto it. The route calls the store's existing `verify_task_item`, so the semantics are unchanged: the actor must sit in the same root tree as the item's lead and must not be the assignee. |
| Contract | `GET /api/v1/work-items`; DTOs `OwnerWorkItem` and `OwnerWorkItemsResponse`; schema and generated client regenerated. |
| Web | `web/src/lib/work-items.ts`, `components/tasks/WorkItemsPage.svelte`, the `#/tasks` route, a sidebar entry and a link from the owner queue. |
| Scale fixture | A store test seeds 1,000 items and 10,000 events and asserts that one bounded page still answers inside the latency bound and that the page never exceeds its cap. |
| Browser gate | `web/e2e/tasks.spec.ts` creates one group with one item, opens `#/tasks`, proves the row and the detail render, and runs an axe scan. A second Playwright project runs the same spec at a phone viewport. |

## Requirements-to-evidence matrix

### Plan §10 acceptance

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | The owner sees every work item in the root subtree with state, assignee, budget, verification and result summary; a sibling/foreign item is absent | **met** — `list_owner_work_items` filters on the root's subtree; store test `work_items_only_include_the_requested_agent_subtree`. |
| 2 | The list is bounded at 100 and paginates deterministically | **met** — default 25, cap 100; store tests `work_items_default_limit_is_25`, `work_items_limit_is_capped_at_100` and `work_items_cursor_pages_without_duplicates_or_gaps`. |
| 3 | The detail drawer shows the 12 KiB projection and the artifact links | **met** — the projection is capped at 12 KiB (`work_items_result_projection_stays_within_12_kibibytes`) and the drawer renders the library, attachment and coding artifact refs. |
| 4 | Verify, waive and cancel work from the queue and refresh the row | **met** — waive calls `POST /api/v1/task-items/{id}/waive`, cancel calls the existing `PATCH /api/v1/task-items/{id}` with `state=cancelled`, verify calls the new `POST /api/v1/task-items/{id}/verify`, which runs the store's existing verification. Each action reloads the page from the returned state. |
| 5 | The 1,000-item fixture meets the documented latency bound | **met** — `work_items_stay_bounded_and_fast_with_a_thousand_items` seeds 1,000 items and 10,000 events and asserts that a 25-row page answers inside 750 ms and that a 100-row request is capped at 100. |
| 6 | The browser gate passes at desktop and mobile widths with keyboard access | **met** — `web/e2e/tasks.spec.ts` runs in the `chromium` and the `chromium-mobile` projects, proves the row and the detail render, and runs an axe scan over the page. The list keeps its keyboard handling. |
| 7 | No schema, event or export change is present in the diff | **met** — the plan adds no migration, no event kind and no export field. |

## Known limits

- The queue is a read model over the account's root subtree. Reassignment, new budgets, new
  verification semantics and a kanban editor are out of scope, as the plan states.
