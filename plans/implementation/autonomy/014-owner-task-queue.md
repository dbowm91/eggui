# Autonomy A014 — The owner task queue

Status: **closed** (2026-12-07). Implemented with no schema, no new event and no
export change. Closure record:
[closure record](../../closure/autonomy/014-status.md).

Source roadmap: [autonomy roadmap](../../subsystems/autonomy-roadmap.md).
Decisions: [ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md).
Related: [A004](004-lead-verification-and-owner-queue.md) (items, verification,
owner queue), [A007](007-agent-tree-and-owner-console.md) (console and group
board), [Bots M024](../bots/024-surface-run-budgets.md) (the run envelope the
queue displays).

Primary class: owner-facing read model.

## 1. Objective

Give the owner one place to see what the bot tree is working on: every work item
across the account's agents, with status, assignee, budget spend, verification,
result summary, deliverables and open questions. It is a read model over tables
that already exist, plus the existing verify/waive/cancel actions. It is not a
new execution surface.

## 2. Readiness and dependencies

- **Hard:** none. A002–A007 and A012 are closed.
- **Interface:** `agent_groups`, `agent_work_items`, `task_events`, the
  verification routes, `read_task_result`, and the artifacts recorded by Coding
  and Library.
- **Operational:** a browser gate at two viewports and a large-tree fixture that
  proves the list stays bounded.

## 3. Inspected current-state evidence

- Work items carry a goal, acceptance criteria, state, optional assignee,
  budget, result and verification status
  (`architecture/agents.md:36-40`); events are append-only.
- Verification is a separate action: the assignee cannot verify its own item;
  acceptance marks it done, rejection returns it to the queue once; the owner
  can waive (`agents.md:133-136`).
- `read_task_result` returns a 12 KiB structured projection (summary, claims,
  artifacts, evidence, open questions, item and verification state) under subtree
  authorization (`agents.md:226-231`).
- The agents console has Teams, Agents, Memory and Activity tabs
  (`Agents 002`), and `#/queue` renders owner questions and attention items.
- There is no list of work items across agents with their artifacts; an owner
  must open each agent or group to find what finished.
- Artifacts exist in Coding and Library but are not attached to a work item in
  any owner-facing view.

## 4. Invariants and non-goals

- The queue is scoped to the account and, within it, to the root's subtree. A
  child sees only its own subtree if it ever gets a view; the owner sees the
  root tree.
- The list is bounded and paginated; it never loads every event or every row.
- The read model never changes an item; the only actions are the existing
  verify/waive/cancel routes.
- A result projection is the existing 12 KiB form; the queue does not invent a
  fuller transcript view.
- **Non-goals:** reassignment, new budgets, new verification semantics, a
  kanban editor, cross-account views, or a second task system.

## 5. Expected changes

**Route:** `GET /api/v1/work-items?state=&assignee=&group=&cursor=&limit=`,
bounded (default 25, max 100), ordered by state priority then `updated_at`
descending. Each row carries: item id, title/goal summary, group and agent
names, state, assignee, budget spent and remaining, deadline, verification
state, result summary counts, artifact refs (library asset, attachment, coding
artifact) and open-question count. It joins existing tables; no new storage.

**UI:** `#/tasks`, linked from the agents console and the sidebar attention
area. A filter bar (state, assignee, group, verification), a virtualised list,
and a detail drawer with the result projection, artifacts, open questions and
the existing actions. The owner queue (`#/queue`) keeps its question/attention
role and links to the matching task.

**Actions:** verify, waive and cancel call the existing routes; the queue
refreshes from the returned state. No action is added on the server.

**Performance:** one query plan per filter shape with indexes already present;
a fixture with 1,000 items and 10,000 events proves the page and the projection
stay under the documented latency bound.

## 6. Work packages

1. **Store read model.** One bounded query with joins and cursor pagination; a
   test that the scope predicate is subtree-only.
2. **Route and contract.** The `work-items` route, response types, filters,
   stable errors and the generated client.
3. **UI.** The `#/tasks` route, filters, virtualised list, detail drawer,
   artifact links, empty/loading/error states and keyboard support.
4. **Actions.** Wire verify, waive and cancel to the existing routes with
   optimistic state and refresh.
5. **Performance and scale fixture.** 1,000 items / 10,000 events, measured
   latency, and a pagination test.
6. **Tests and docs.** Server scoping, browser at two viewports, accessibility,
   and the autonomy roadmap/architecture updates.

## 7. Crash, cancel and concurrency semantics

The queue is read-only; a stale row is harmless because the detail request
re-reads the item. Verification actions use the existing optimistic-concurrency
checks; a conflict returns the current state and the queue refreshes. Cancelling
from the queue uses the existing terminal cancel path. No new crash surface.

## 8. Migration and compatibility

No schema, no migration, no export change. The route is additive; an older web
bundle ignores it. Account scoping is inherited from the session in H001/H002;
on the single-tenant tree the root is the only account.

## 9. Tests and verification

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 work_items
export PATH=/opt/homebrew/opt/node@22/bin:\$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

## 10. Acceptance

1. The owner sees every work item in the root subtree with state, assignee,
   budget, verification and result summary; a sibling/foreign item is absent.
2. The list is bounded at 100 and paginates deterministically.
3. The detail drawer shows the 12 KiB projection and the artifact links.
4. Verify, waive and cancel work from the queue and refresh the row.
5. The 1,000-item fixture meets the documented latency bound.
6. The browser gate passes at desktop and mobile widths with keyboard access.
7. No schema, event or export change is present in the diff.

## 11. Stop conditions

Stop and re-scope if: the read model needs a new table or event; the scope
predicate cannot prove subtree isolation; the list requires loading a transcript;
or the actions diverge from the existing verification routes.

## 12. Closure evidence and handoff

The closure record must include the scope test, the pagination and latency
measurements, the browser evidence at both viewports and the action results. It
must state that reassignment and new task semantics are not delivered.
