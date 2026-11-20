# A004 — Lead autonomy, slots, notes, blackboard and lifecycle: closure record

Status: **implemented; closure recorded** (2026-11-20). The model-driven
verification cycle, the review row and the owner waiver were closed later on this
line and are proven by web/e2e/agents-delegation-cycle.spec.ts. Remaining open
items are named in Known gaps.
Plan: [A004 — Lead autonomy, slots, notes, blackboard and lifecycle](../../implementation/autonomy/004-lead-verification-and-owner-queue.md).
Architecture: [Agents](../../../architecture/agents.md), [Bots](../../../architecture/bots.md), [Chat flow](../../../architecture/chat-flow.md).

Implementation commit: **none**. No commit or push was made; the designated checkout is main at f1b0ffa, and implementation changes remain uncommitted.

## Delivered scope

- Schema 42 adds agent call accounting and lifecycle events, agent notes, group blackboard entries, verification timestamps/owner-waiver state, and agent/group links on notifications (crates/eggui-store/migrations/0042_lead_autonomy_and_lifecycle.sql).
- Store and server paths implement hierarchical slot/token limits, pause/activate checks, move, repurpose/supersede, notes/blackboard, item verification/retry, the owner queue and root team context. The owner-facing Agents surface includes lifecycle controls, verification badges and the queue.
- This closure pass adds deterministic owner-route E2E coverage for the tree, paused slots, note/folder retention on move, empty queue, pause/resume, repurpose and supersede. It does not claim that these direct API interactions prove model-driven agent behavior.

## Acceptance evidence

| # | Criterion | Evidence / classification |
|---|---|---|
| 1 | Lead creation and activation respect token and slot budgets; paused agents free slots. | **Store pass; E2E partial.** slot_allocation_pause_and_activation_check_every_ancestor and token_budgets_attenuate_and_only_parent_can_raise passed (crates/eggui-store/src/agents.rs:3715, :3770). E2E also pauses/resumes agents and checks slot release on the tree (web/e2e/agents-lifecycle.spec.ts:85, web/e2e/agents.spec.ts:98). Agents are created by test API calls, not by a lead model turn. |
| 2 | Provider usage is charged to agents and rolls up to the root. | **Store pass for idempotent usage reconciliation; root-turn rollup not proven.** agent_usage_is_deduplicated_and_reconciled_from_run_events passed in the store suite. No model-driven root turn or root team rollup was observed in this closure pass. |
| 3 | Root lifecycle authority includes pause/archive/delete/repurpose/supersede. | **E2E partial; store pass.** The browser test verified pause/resume, repurpose and supersede, including group reassignment. The store suite passed atomic repurpose/supersede and root-delete coverage. Archive/delete were not exercised through the owner UI in E2E. |
| 4 | Lead cut plans reroute work and the root can force a cut. | **Not proven in this pass.** No model-driven cut request/plan/decision or browser scenario was run. |
| 5 | Move carries memory and notes and refuses cycles/full destinations. | **E2E + store; A005 memory content not proven.** E2E verified the moved specialist's parent, unchanged folder ID, and root-visible note. Store test moves_refuse_cycles_and_destination_overflow_and_refresh_depth passed (crates/eggui-store/src/agents.rs:3916). The E2E did not verify A005 memory records/retrieval. |
| 6 | A paused specialist does not consume a slot; reactivation requires capacity. | **E2E + store.** The tree E2E checked released root slots after pause; store pause/activation accounting passed (crates/eggui-store/src/agents.rs:3715). |
| 7 | Notes are private to the author/ancestors; blackboard is group-scoped and bounded. | **E2E + store.** E2E created a note, moved its subject and read the note as root. Store visibility and blackboard tests passed (crates/eggui-store/src/agents.rs:3958, :4032). The E2E did not test the subject-denial or blackboard UI. |
| 8 | Verification is independent; one rejection retries, a second reaches review; owner may waive. | **Closed: store + model + browser.** web/e2e/agents-delegation-cycle.spec.ts drives the whole cycle through scripted providers: the root delegates a lead, the lead delegates a producer, the producer asks and reports, the lead rejects twice, and the owner waives the resulting review row. It asserts two `rejected` events both attributed to the lead and never to the producer, `attempts >= 2`, the `review` state, the `work_review` queue row, and `done`/`verified`/`waived_by_owner` after the waiver. Store: verification_is_independent_rejects_once_then_reviews_and_owner_can_waive and a_first_rejection_requeues_the_item_and_wakes_its_assignee. |
| 9 | Root team context names the one thing needing the owner. | **Closed: server test.** the_team_section_names_the_one_thing_that_needs_the_owner asserts a review item's row reads `work_review: <blocked reason>` and that the section is marked untrusted data (crates/eggui-server/src/bots/context.rs). |
| 10 | Child questions never enter the owner queue. | **Closed: store + browser.** owner_queue_collects_root_items_and_excludes_child_questions passed (crates/eggui-store/src/agents.rs). The delegation-cycle spec raises a real child question through `ask_parent` and then asserts the owner queue holds the `work_review` row and no `root_question` row. |
| 11 | All gates pass and E2E evidence is captured. | **Partial; not met.** E2E and store gates passed and screenshots are captured, but Vitest has one A005-owned failure and the current Rust source build fails in a concurrent, untouched file. See Verification and Known gaps. |

## Verification

The rows below are this milestone's own point-in-time measurement from its first
closure pass. The cycle-closing pass that added the two fixes above re-ran the
whole line; those numbers are in
[final line gates](../../subsystems/autonomy-roadmap.md#final-line-gates) and in
the "Cycle-closing pass" table further down.

| Command / check | Result |
|---|---|
| EGGUI_DATA_DIR=target/a004-store-data-20261120-093456 cargo test -p eggui-store | **239 passed, 0 failed, 0 ignored** (66.74 s). This includes the A004 tests cited above. |
| npx playwright test e2e/agents.spec.ts e2e/agents-lifecycle.spec.ts --reporter=line --workers=1 with fresh config/data at target/a004-closure-config-20261120-094117 and target/a004-closure-data-20261120-094117 | **2 passed** (3.8 s). A004 queue and lifecycle axe scans reported zero violations. The capture-refresh run used the existing test-fixture binary because the current Rust source no longer compiled; a temporary Playwright launch-command override was restored immediately afterward. |
| Same Playwright specs with the normal cargo run webServer command, fresh paths target/a004-closure-config-20261120-093130 and target/a004-closure-data-20261120-093130 | **2 passed** (6.3 s), including both axe checks. This run preceded the later screenshot-only scroll adjustment. |
| PATH=/opt/homebrew/bin:$PATH npm exec --yes --package=node@22 -- node node_modules/vitest/vitest.mjs run src --pool=forks --maxWorkers=2 | **998 passed, 1 failed (999 total; 91 files passed, 1 failed).** The failure is the A005 memory-panel assertion in web/src/lib/components/agents/AgentsPage.test.ts:69: expected “Build preference” but the panel remained at “Loading memory…”. This closure pass did not edit the A005-owned panel or test. |
| npm run check | **Pass:** svelte-check found 0 errors and 0 warnings. |
| npm run build | **Pass.** Vite emitted dependency annotation warnings for Zod and the existing >500 kB chunk-size warning; build completed successfully. |
| git diff --check | **Pass** after the closure and registry edits; the new closure record also has no trailing whitespace. |
| Fresh source-backed Playwright startup at port 44013 | **Blocked:** cargo run -p eggui-server --features test-fixtures -- serve --bind 127.0.0.1:44013 fails to compile crates/eggui-server/src/main.rs:11152 with unexpected closing delimiter: ')'. This is a concurrent file not modified by this pass. |
| cargo test -p eggui-server, cargo fmt, cargo clippy | **Not run** in this closure pass. No Rust source was edited here. |

Final screenshots under plans/closure/autonomy/004/screenshots/:

- [Three-level tree](004/screenshots/agents-three-level-tree.png)
- [Empty owner queue](004/screenshots/agents-owner-queue-empty.png)
- [Owner lifecycle controls](004/screenshots/agents-owner-surface-lifecycle.png)

The stray tree image was moved from plans/closure/autonomy/002/screenshots/ into the A004 directory; web/e2e/agents.spec.ts now writes future captures to A004 as well.

## Defects found and fixed while closing the verification cycle

Driving a real delegation cycle in a browser exposed two defects that no store
test could see, because both live between the store and the model.

**1. A requeued item had no wake, so a rejection could never be retried.**
`verify_task_item` returned a first rejection to `queued` and stopped there. An
agent run is only ever started by a wake row, so the item sat queued with nobody
to run it — the "retries once" half of criterion 8 was unreachable in
production. The store now writes the assignee's wake in the same transaction as
the rejection (`enqueue_wake_in_tx`, crates/eggui-store/src/agents.rs), and
skips it when the assignee is not an active non-root agent, which is the case
for an ephemeral child that `report_agent_item` already archived. The second
rejection still parks the item in `review` and wakes nobody.

`a_first_rejection_requeues_the_item_and_wakes_its_assignee` covers both halves.
It was proved to have teeth: disabling the new branch makes it fail with
"the requeued item's assignee is woken".

**2. The report wake brief did not name the work item.** `wake_reason` wrote the
sender, the message id and the body. The parent is the only agent that may call
`task_verify`, and it never sees the child's context, so it had no item id to
name. The brief now reads
`Internal report from agent <child> (message <id>, item <item id>): <summary>`
(crates/eggui-server/src/agents.rs). A message without an item — an internal
question, for example — keeps the previous shape, so nothing else changed.
`the_report_wake_brief_names_the_item_the_parent_must_verify` covers both shapes.

**3. The owner's Raise button always failed on a child agent.** A later audit of
where agent logic lives found `AgentBudget.svelte` sending both directions to
`PATCH /api/v1/agents/{id}`. `Store::update_agent` deliberately refuses to raise
a non-root agent's budget — only the parent or the owner allocates more — so
Raise returned `409 agent_budget_exceeded` for every non-root agent while Lower
worked. The owner *can* raise a child, but only through the lifecycle route,
which called `raise_agent_budget`; the action vocabulary had no way to say
"change this allocation and nothing else", so the change had to be piggybacked
onto an unrelated action such as `pause`. The owner route now accepts `budget`
and `slots` as allocation-only actions, and the console uses `budget` for a
child's raise while keeping PATCH for the root (whose budget is the bot ledger)
and for lowering (the direction PATCH permits). Proven by
`a004_owner_allocation_actions_change_one_budget_or_slot_without_a_side_effect`
and `AgentBudget.test.ts`.

**4. The refusal message named the wrong rule.** That same PATCH path reused
`AGENT_TOKEN_BUDGET_EXCEEDED`, whose text is "A child token budget cannot exceed
its parent's budget." — true for delegation and for a parent's raise, false here,
where the rule is that PATCH may not raise at all. It now returns its own
constant, `AGENT_BUDGET_RAISE_REFUSED` ("Only an agent's parent or the owner may
raise its token budget."), mapped to the same `agent_budget_exceeded` code so no
client contract changed.

**5. A message that arrived while the parent was running was silently lost.**
This is what the browser proof had been failing on, and an earlier explanation
on this line — a slow scheduler — was wrong. A Playwright trace of a failed run
shows the child's report landing at 20:48:12 and the item moving to `review`
with a `completed` event; it then sat in `review` for the remaining five
minutes with no `rejected` event at all, so the lead never ran again.
`handle_report_parent` did wake the lead, but `enqueue_agent_wake` coalesces a
new message into the agent's open wake — and when that wake was already
`claimed` or `running` it appended the report to the reason of a wake whose run
had been handed its brief *before* the message existed. Nothing re-reads a
wake's reason after its run starts, so the report was written into a row that
could never act on it. The window is ordinary traffic, not a race at the edge:
the lead was still streaming its answer to the child's question when the child
reported.

The store now puts such a wake back in the queue rather than only extending it
(`enqueue_wake_in_tx`, crates/eggui-store/src/agents.rs). The unique open-wake
index still holds because it is the same row; the claim query already skips an
agent with a live run, so the requeued wake starts as soon as that run ends; and
the finishing run's `finish_agent_wake` no longer matches a queued row, so it
cannot consume the requeued work.
`a_message_that_arrives_mid_run_requeues_the_wake_instead_of_losing_it` covers
it and was proved to have teeth: without the requeue it fails with
`left: "running", right: "queued"`.

**6. Agent wakes were also serialized one per scheduler tick.** `start_due`
claimed a single due wake per tick, so an independent agent's wake waited behind
every older one and behind whatever else that tick ran, including the
five-minute bot maintenance pass. That was not the cause above, but it delayed
every hop of a chain that crosses six of them. The claim is now two per tick —
the ceiling the store already enforces and the count its own test asserts — and
bot wakes stay at one, because a bot run must not starve a due scheduled task.

**Why the earlier draft stalled.** The parked scenario matched roles by marker
text and by which tools the request advertised. Neither works: a lead holds
`ask_parent` and `report_parent` too, because they are the protocol tools its
children need, so tool availability classified the lead as the child and it
asked its own parent a question instead of delegating. The passing scenario
dispatches on the wake brief the server writes for each role
(`Delegated task: <name>`, `Internal question from agent`,
`Internal report from agent`, `Your parent answered your question`,
`was rejected and returned to the queue`) and is self-contained, with its own
scripted provider rather than a new branch in web/e2e/mock-provider.mjs.

## Known gaps and handoff

- **The cut protocol (criterion 4) remains unproven.** No model-driven cut
  request, lead plan or root force was exercised in a browser. The store and
  route paths exist; the scenario does not.
- **Root-turn spend rollup (criterion 2) remains unproven.** Charging is
  idempotent and reconciled in the store, and the team section reads the root
  ledger, but no browser run asserted a dollar figure end to end.
- **Archive/delete through the owner UI (criterion 3) remains unproven.** Pause,
  resume, repurpose and supersede are covered.
- An ephemeral assignee cannot retry a rejected item: `report_agent_item`
  archives it, so the retry wake is skipped and the item stays `queued` with no
  runner. The scenario uses persistent agents. A future milestone should decide
  whether such a rejection should go straight to `review` instead.
- The moved specialist's folder ID and note were checked, not actual A005 memory
  content.
- web/src/lib/components/agents/** and web/src/lib/agents-state.svelte.ts were
  not changed in this pass and remain released for A007.

## Cycle-closing pass

| Command / check | Result |
|---|---|
| EGGUI_DATA_DIR=target/gate-a004-store cargo test -p eggui-store | **248 passed, 0 failed, 0 ignored** (71.76 s). |
| EGGUI_DATA_DIR=target/gate-a004-server cargo test -p eggui-server | **879 passed, 0 failed, 4 ignored** (150.81 s). |
| npx playwright test e2e/agents-delegation-cycle.spec.ts, fresh config/data at target/a004c2-e2e-config and target/a004c2-e2e-data | **1 passed (1.6 m).** The 1.6 m is the wake scheduler's 15 s tick across six hops, not provider latency. |
| Web unit suite (Node 22) | **1016 passed (99 files).** |
| npm run check / npm run build | **0 errors, 0 warnings** / **pass.** |
| cargo fmt --all -- --check | Clean except the pre-existing drift in crates/eggui-integrations/src/openai.rs, which this line does not own. |
| git diff --check | **Pass.** |

## Final line gates

The whole A001–A008 line was gated together after this milestone landed. The
current numbers are in the roadmap's
[final line gates](../../subsystems/autonomy-roadmap.md#final-line-gates); the
tables above are this milestone's own point-in-time measurements.
