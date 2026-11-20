# A007 — Agent tree and owner console: closure record

Status: **UI implemented; required web gates pass; the owner-question, agent-message, grant and quarantine contract gaps were closed by the parent in the same line, so the console now talks to the real routes** (2026-11-20).
Plan: [A007 — Agent tree and owner console](../../implementation/autonomy/007-agent-tree-and-owner-console.md).
Architecture: [Agents](../../../architecture/agents.md), [Agent console](../../../architecture/agents-console.md), [in-chat UI](../../../architecture/in-chat-ui.md).

Implementation commit: **none**. No commit or push was made. The permitted checkout is the repository root on `main` at `f1b0ffa`; changes remain uncommitted. No Rust source was changed for A007.

## Delivered scope

- Added the `#/agents` tree, agent detail, group board, and `#/queue` owner queue screens, with sidebar/navigation and bounded refresh behavior.
- Detail includes hierarchy/budget/lifecycle, notes and read-only message/memory panels. Group board shows work-item state, verification, cost, events, and read-only blackboard. Queue supports an owner waiver for review/blocked work items, grants or denies an agent's capability request, applies or rejects a memory proposal, and answers a root agent's question in free text.
- **Parent reconciliation (same line, after the A007 pass):** the console now calls the routes the server actually registers. `GET /api/v1/agents/{id}/messages` and `POST /api/v1/agents/{root_id}/questions/{message_id}/answer` were added server-side; the client moved grants to `/api/v1/agents/{id}/grants` and quarantine to `/api/v1/agent-memories/quarantined`. A route that is still missing renders a non-blocking unavailable status.
- Added component unit tests and an A007 Playwright scenario. The latter now asserts the group and item cost/state/verification labels in addition to the blackboard.
- Added four browser captures under `plans/closure/autonomy/007/screenshots/`.

## Acceptance matrix

| # | Acceptance criterion | e2e | unit | not proven |
|---|---|---|---|---|
| 1 | Show the full tree at any depth, including paused, archived and superseded agents. | `agents-console.spec.ts` creates a root, lead, nested specialist, and paused specialist; the nested agent is visible, with tree screenshot. | — | Arbitrary-depth coverage and archived/superseded rows in the tree are not asserted. |
| 2 | Show slots used/free and refuse activation when an ancestor is full. | Full destination is filled; activation is disabled with the ancestor-capacity reason. The move dialog disables the full destination and confirm button before submission. | — | An actual activation attempt is intentionally not sent while disabled. |
| 3 | Detail shows slots/token budget, grants, lifecycle, messages, notes and memory link. | Detail lifecycle controls and note author/subject privacy are checked. | `AgentMessages.test.ts` proves a 404 uses a `status`, not an alert. | **Parent reconciliation:** the message log route now exists (`GET /api/v1/agents/{id}/messages`, viewer-checked) and the grant/quarantine paths match the server. The message-log contents and the grant action are still not exercised by a browser scenario. |
| 4 | Group board shows items, verification, cost and blackboard. | Asserts the real fixture item is `review`/`unverified` with `0 spent of 100 tokens`, group spend `0 spent of 20000 tokens`, and a visible filtered blackboard entry with no blackboard buttons. | — | Token spend beyond the zero-spend fixture is not exercised. |
| 5 | Refuse a cycle or full destination before move submission. | Own-subtree and no-capacity options are disabled and `Confirm move` is disabled. | — | No move request is submitted for either refusal case. |
| 6 | Resolve root question, blocked item, MCP review and memory proposal. | A real review work-item is advanced through `queued` → `running` → `review` via API, then waived via the owner UI; it disappears and API state is `done` with `waived_by_owner: true`. | `OwnerQueue.test.ts` proves a root-message row without `question_id` is answered through the agent-question route with `answerAgentQuestion('root', 'root-message-1', 'Ship it')` and never calls the structured question API; a second test proves the answer button stays disabled until the owner writes. | **Parent reconciliation** added the owner answer route, the capability-request grant/deny actions and the memory-proposal apply/reject actions. A browser scenario for those three paths is still outstanding, as are blocked-row resolution and MCP review. |
| 7 | Destructive action names what is retained. | A004 lifecycle regression covers pause/repurpose/supersede confirmation wording and retained folder/group behavior. | — | Delete/archive confirmation flows are not exercised here. |
| 8 | Keep root chat primary; add no second chat surface. | — | — | No explicit root-chat-preservation regression was run in this A007 pass. The console is a separate control surface with a read-only message log; that does not prove unchanged root-chat behavior. |
| 9 | Axe zero, keyboard complete, all web gates pass. | Four axe scans (tree, detail, group board, queue) returned zero violations. Keyboard evidence: focus a tree link and activate it with Enter. | Full Node 22 unit suite passed. | Complete keyboard traversal of every control was not audited. Rust test/fmt/clippy suites were not run; no Rust source was changed. |

## Queue resolution proof and screen inventory

The real owner-resolution proof is specifically a **work-review waiver**, not a root-question answer: the E2E creates a group item, transitions it to `review`, opens `#/queue`, clicks `Waive review item`, waits for the row to leave the queue, and verifies the group detail contains `state: done` and `waived_by_owner: true`. See `web/e2e/agents-console.spec.ts:97-103` and `:183-187`.

| Screen | Browser evidence | Capture |
|---|---|---|
| Agent tree `/#/agents` | Tree/slot assertions; axe; keyboard focus + Enter. | [agents-tree.png](007/screenshots/agents-tree.png) |
| Agent detail `/#/agents/{id}` | Lifecycle controls, unavailable message status; axe. | [agents-detail.png](007/screenshots/agents-detail.png) |
| Group board `/#/groups/{id}` | Item state, verification, cost, read-only blackboard/filter; axe. | [agents-group-board.png](007/screenshots/agents-group-board.png) |
| Owner queue `/#/queue` | Synthetic root-question fallback, no structured question request, real review waiver; axe. | [agents-owner-queue.png](007/screenshots/agents-owner-queue.png) |

Keyboard evidence is intentionally narrow: one tree link receives focus and Enter opens its detail route (`web/e2e/agents-console.spec.ts:113-117`). It does not establish keyboard completeness for every control.

## Verification

| Gate / command | Result |
|---|---|
| `npm --prefix web run check` | **Pass:** svelte-check, 0 errors and 0 warnings. |
| `cd /Users/davidbowman/projects/eggui/web && PATH=/opt/homebrew/bin:$PATH npm exec --yes --package=node@22 -- node node_modules/vitest/vitest.mjs run src --pool=forks --maxWorkers=2` | **Pass:** 98 files, 1,012 tests. Node 22 is required; host default Node is not the suite runtime. |
| `npm --prefix web run build` | **Pass.** Vite reports the existing main-bundle size warning (>500 kB; main JS 1,911.33 kB minified / 570.02 kB gzip). |
| `cd /Users/davidbowman/projects/eggui/web && PATH=/opt/homebrew/bin:$PATH EGGUI_E2E_PORT=43930 EGGUI_MOCK_PROVIDER_PORT=43931 EGGUI_FIXTURE_PLUGIN_PORT=43932 EGGUI_WIDGET_PORT=43933 EGGUI_E2E_CONFIG_DIR=target/a007-final-config-20261120-1110 EGGUI_E2E_DATA_DIR=target/a007-final-data-20261120-1110 npx playwright test e2e/agents-console.spec.ts --reporter=line` | **Pass:** Chromium 1/1 (12.4 s); fresh target config/data and distinct ports. Playwright compiled and launched the server from source. |
| Earlier A004 regression: `cd /Users/davidbowman/projects/eggui/web && PATH=/opt/homebrew/bin:$PATH EGGUI_E2E_PORT=43880 EGGUI_MOCK_PROVIDER_PORT=43881 EGGUI_FIXTURE_PLUGIN_PORT=43882 EGGUI_WIDGET_PORT=43883 EGGUI_E2E_CONFIG_DIR=target/a007-a004-regression-config-20261120-1052 EGGUI_E2E_DATA_DIR=target/a007-a004-regression-data-20261120-1052 npx playwright test e2e/agents.spec.ts e2e/agents-lifecycle.spec.ts --reporter=line --workers=1` | **Pass:** 2/2 (7.8 s), previously run in this A007 work. |
| `git diff --check` | **Pass** on tracked changes; a targeted trailing-whitespace search found no matches in the two new Markdown files. |
| `cargo test` / `cargo fmt` / `cargo clippy` | Not run; A007 changed no Rust files. |

## Known gaps / exact decisions needed

1. **Root-message answer contract — resolved by the parent.** The store's `owner_queue` emits an open root-question row with `id` = agent-message ID, and no structured `question_id`. The parent added `POST /api/v1/agents/{root_id}/questions/{message_id}/answer`, which records the owner's answer against the self-addressed root question exactly as a parent's answer is recorded for a child question. The console uses it for rows without a `question_id` and keeps the structured `questions` path for rows that have one.
2. **Agent messages — resolved by the parent.** `GET /api/v1/agents/{id}/messages?viewer_agent_id=` now exists, backed by `Store::list_agent_message_log` (both directions). The viewer must be the agent itself or an ancestor root, so a sibling can never read another branch's traffic.
3. **A006 grants/quarantine drift — resolved by the parent.** The server's route family is the intended contract: `/api/v1/agents/{id}/grants` (GET/POST), `/api/v1/agents/{id}/grants/{grant_id}` (DELETE), `/api/v1/agent-memories/quarantined` (GET), `.../{id}` (PATCH), `.../{id}/promote` and `.../{id}/reject` (POST). The client was moved onto it. The owner queue's `agent_request` row now carries the requested capability and a clean rationale instead of the raw JSON envelope, and the console grants or denies it through `POST /api/v1/agents/{root_id}/capability-requests/{message_id}`.
4. **Closed by `web/e2e/agents-queue-actions.spec.ts`.** The owner queue's grant and deny actions, the memory-proposal promote and reject actions, the review-row waiver and the group archive download are now exercised in a browser against the real server. The scenario delegates from the root, lets the child's queued wake write quarantined memories, then asserts the granted capability `tool:a007.queue.grant`, the absence of a denied grant, both requests closed, the promoted memory active, the rejected memory superseded, the audit rows, the waiver, and the archive download. MCP review resolution is still not covered by a browser scenario; the server path is covered by Rust tests.
5. Four axe scans and one keyboard focus/Enter check are evidence, not a complete accessibility certification. Build succeeds with the main-bundle warning noted above.
6. **Defect found and fixed during the parent's final gate.** The store and the server emit an owner-queue row of kind `agent_request` for a capability request (crates/eggui-store/src/agents.rs, crates/eggui-server/src/agents.rs), and the console's `OwnerQueue.svelte` renders the grant and deny actions for that kind — but `dedupeOwnerQueue` in web/src/lib/agents-console-utils.ts allowed only the dead kind `grant_request`, so every capability request was filtered out of the queue and the grant/deny path could never fire in the UI. The allowed set now includes `agent_request`, with a unit test in web/src/lib/agents-console-utils.test.ts. This was a real reachability bug in the owner console, not a test-only problem.

7. **The allow-list itself was the defect, and it was removed.** Patching one
   missing kind left the failure mode intact. An audit of the console's
   filtering found the same set still carrying two kinds the server never emits
   (`grant_request`, `quarantine`) while dropping two it does emit:
   `memory_proposal_expiring` (so an expiring proposal never reached the owner)
   and `quarantined_memory` (handled by the page's own section, so harmless, but
   only by accident). A kind allow-list in the presentation layer can only ever
   hide an owner decision. It is now a deny-list naming the single kind the page
   renders in its own section (`quarantined_memory`), so a kind the server adds
   later reaches the owner instead of disappearing, and the function is named
   `queueDecisionRows` because it is no longer only a de-duplication.
   `OwnerQueue.svelte` had a second, independently wrong copy of the same filter
   (`kind !== 'quarantine'`); it is gone, and the page reads the one derived
   list.

8. **The attention badge under-counted.** `ownerAttentionCount` counted only
   `work_blocked` and `root_question`, so a work item waiting in `review` — the
   very thing that puts it in the queue — was excluded from the sidebar badge
   while the page listed it, and while the server's team brief named it as the
   owner's need. It now counts every decision row.

## Parent follow-up (same line, after the A007 pass)

The parent closed the three contract gaps above and re-ran the gates:

- **Rust:** added `GET /api/v1/agents/{id}/messages` (viewer-checked), `POST /api/v1/agents/{root_id}/questions/{message_id}/answer`, the `capability` field on an owner-queue `agent_request` row and the `list_agent_message_log` store query.
- **Web:** the client now calls the server's real grant, quarantine and message routes; the queue answers a root question in free text, grants or denies a capability request, and applies or rejects a memory proposal; the grant scope is a JSON object, as the server requires.
- **E2E:** `e2e/agents-console.spec.ts` now asserts that the console posts the owner's answer to `/api/v1/agents/{root}/questions/{message}/answer` and **never** to `/api/v1/questions/{id}/answer`.
- **Gates:** `cargo test -p eggui-store` **244 passed**, `cargo test -p eggui-server` **876 passed, 0 failed, 4 ignored**, the Node 22 web suite **1,015 passed (99 files)**, `svelte-check` **0 errors / 0 warnings**, the production build passed, and the three agent browser specs passed **3/3**. The store and server counts include the parent's terminal-commit repair, recorded in [A003](003-status.md).
- **Still not proven by a browser scenario:** the capability-request grant/deny action, the memory-proposal apply/reject action, MCP review resolution, blocked-row resolution and the archive download. They are implemented and unit-tested, not browser-tested.
