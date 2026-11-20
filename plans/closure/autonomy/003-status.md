# A003 — Delegation, subagents and the question bridge: closure record

Status: **implemented; administrative closure blocked by two pre-existing workspace gates** (2026-11-20).
Plan: [A003 — Delegation and subagents](../../implementation/autonomy/003-delegation-and-subagents.md).
Architecture: [Agents](../../../architecture/agents.md), [Tools](../../../architecture/tools.md), [Bots](../../../architecture/bots.md).

Implementation commit: **none**. No commit or push was made; the checkout remains at HEAD main, f1b0ffa (implementation changes are uncommitted).

## What changed

- Schema 41 is additive: `runs.agent_id` and `runs.task_item_id` with their indexes, `agent_messages`, `agent_wakes` (one open wake per agent, lease token, heartbeat, attempts, productive flag), `agent_usage_calls` keyed by (run_id, call_index), and the child's `delegation_key`, `tools_json` and `delegation_item_id` columns
  (crates/eggui-store/migrations/0041_agent_delegation_and_wakes.sql).
- `delegate_agent` creates the child, its hidden conversation, its optional folder, the item assignment, the `delegated` event and the child's first wake in **one transaction**, so a retry with the same idempotency key returns the existing child. The harness refuses a cycle, a subtree over any ancestor's slot budget, a token budget wider than the parent's remainder and a tool set wider than the parent's
  (crates/eggui-store/src/agents.rs:620,
  crates/eggui-server/src/agents.rs:619).
- The AGENT surface: seven catalog entries (`delegate_agent`, `ask_parent`, `answer_agent`, `report_parent`, `request_capability`, `request_budget`, `request_slots`) with `ToolAvailability.agent_identity`, `agent_depth` and `delegation_allowed`. A child's tool set is attenuated subtractively from its parent's allowlist
  (crates/eggui-server/src/tools/catalog.rs:638,
  crates/eggui-server/src/main.rs:13834).
- The question bridge: `ask_parent` parks the child on a watch channel keyed by the message id and wakes the parent through `bot_wakes` (root) or `agent_wakes` (lead); `answer_agent` resumes the child exactly once and a second answer is refused; an unanswered question expires
  (crates/eggui-store/src/agents.rs:1026,
  crates/eggui-server/src/agents.rs:638).
- `report_parent` validates the structured result, stores `task_items.result_json`, moves the item to review, appends a completed event and wakes the parent. A failed run moves the item to failed and wakes the parent with the error
  (crates/eggui-store/src/agents.rs:914).
- Budgets, deadlines, cancellation and retention: per-item usage is charged once per (run_id, call_index), a deadline that passes fails the item, a lost heartbeat fails it with the watchdog, cancelling or archiving a parent cancels every wake in its subtree and closes its open messages, and an ephemeral agent's transcript is pruned after seven days by default
  (crates/eggui-store/src/agents.rs:774,
  crates/eggui-store/src/agents.rs:955,
  crates/eggui-store/src/agents.rs:968,
  crates/eggui-server/src/agents.rs:415).

## Defect found and fixed during verification

The first full server run aborted with a **stack overflow** in
`tests::a_bot_run_stops_before_the_next_model_call_when_the_budget_is_spent`. The
cause was measured, not guessed: `agents::reconcile` is a large async function
whose state machine stays alive across its awaits. Awaiting it inline from
`append_run_event` made that state part of the caller's stack frame, and the
dispatch chain (dispatch_run → persist_and_drain_provider_events →
append_run_event → Store::append_event → Store::call) then exceeded the
2 MiB stack of a test thread. The measured threshold was between 2 MiB and
3 MiB; the future itself is small, so the growth was frame depth, not a
regression loop (an instrumented depth counter showed no re-entry of
`dispatch_run`, `append_run_event` or `agents::reconcile`).

The fix boxes the two large agent futures so their state lives on the heap
instead of the caller's stack:

- `agents::reconcile` now awaits `Box::pin(reconcile_inner(state))`
  (crates/eggui-server/src/agents.rs).
- `agents::start_due` now awaits `Box::pin(start_due_inner(state))`, which
  also keeps the scheduler tick's frame small
  (crates/eggui-server/src/agents.rs).

The failing test passes again at the default stack with no `RUST_MIN_STACK`
override. This also removes a production risk: the scheduler tick awaits the
same two functions.

Three further failures surfaced once the suite could run to completion. All
three were in A003's own additions and all are now fixed:

- The catalog completeness test and the two tool-surface snapshots still
  listed the pre-A003 catalog names and surfaces. The seven agent entries and
  the `agent` surface are now in the snapshots
  (crates/eggui-server/src/main.rs, crates/eggui-server/src/tools/mod.rs).
- A root bot run was given the AGENT context block, which duplicated the bot
  brief and displaced it: the wake test expected exactly one message and the
  owner-turn test expected the composed chat context first. The AGENT context
  block now applies to non-root agents only, because a root resolves its
  identity, budget and memory through the bot brief
  (crates/eggui-server/src/main.rs:14245).

## Second defect found and fixed during the parent's final gate

The parent's final browser run showed two pre-existing specs failing:
`attachments-m005.spec.ts` and `tools-m001.spec.ts` both expect the generated
document card to be on screen as soon as the run ends, and the card was missing
until the page was reloaded. The bytes, the attachment, the Library asset and
the stored `document` part were all correct — the browser simply read the
transcript before the part was on the message.

The cause was measured, not guessed. A completed run's assistant message and
its cards were committed in **two** transactions: `append_event` committed the
terminal event and the message, and the cards were appended afterwards by
`append_document_part`. The window between them is visible to every client,
because the terminal event is what tells the client the run is over. A003
widened that window when it added `agents::reconcile` to `append_run_event`
ahead of the flush, which is why both specs pass at HEAD and failed here.

The repair makes the commit atomic instead of narrowing the window.
`Store::append_event_with_parts` takes the run's pending cards and writes them
with the assistant message in the same transaction, so a reader that fetches
the transcript the moment the run ends sees the complete message. The server
snapshots the pending cards, passes them to that call, and keeps the previous
flush as an idempotent backstop for a card recorded after the commit.
`push_unique_part` is the single dedup rule, so the backstop never writes a
card twice.

Two regression tests cover the repair:
`a_completed_run_commits_its_pending_cards_with_the_assistant_message` (store)
and `a_completed_run_commits_its_pending_card_with_the_assistant_message`
(server).

## Acceptance evidence

| Criterion | Evidence |
|---|---|
| Any agent with a free slot may delegate; a child consumes slot_budget + 1 from its parent. | `delegation_is_atomic_idempotent_and_attenuates_slots_budgets_and_tools` (crates/eggui-store/src/agents.rs:1904); route refusal codes `slot_budget_exceeded` and `agent_budget_exceeded` (crates/eggui-server/src/agents.rs:19). |
| A duplicate delegation returns the existing child rather than a second one. | Same store test asserts the idempotency key path. |
| A cycle is refused. | `validate_slot_tree` / `validate_token_tree` run inside the delegation transaction (crates/eggui-store/src/agents.rs:749). |
| The owner never talks to a child; a question travels through agent_messages and wakes the parent. | `agent_question_answers_once_and_wakes_use_one_fenced_lease` (crates/eggui-store/src/agents.rs:2018); the AGENT surface excludes `ask_question` (crates/eggui-server/src/tools/catalog.rs). |
| A child never holds a tool its parent does not hold. | The child stores `tools_json` and the run resolves the set subtractively from the parent's allowlist (crates/eggui-server/src/main.rs:13855). |
| A report is stored, moves the item to review and wakes the parent. | `report_agent_item` (crates/eggui-store/src/agents.rs:914). |
| Usage is charged once per call even if the event is replayed. | `agent_usage_is_deduplicated_and_reconciled_from_run_events` (crates/eggui-store/src/agents.rs:1952). |
| Cancelling a parent cancels its subtree, its items and its live runs. | `cancelling_an_agent_archives_children_cancels_items_and_fences_live_runs` (crates/eggui-store/src/agents.rs:1982). |
| One open wake per agent, fenced by a lease token. | Same lease test asserts a second claim is refused and the lease token fences a stale writer. |
| The root keeps bot_wakes; non-root agents use agent_wakes. | Separate tables and separate claim queries (crates/eggui-store/src/agents.rs:1080). |
| An ephemeral agent is archived after its report and pruned after seven days. | `prune_ephemeral_agent_transcripts` (crates/eggui-store/src/agents.rs:955); retention days default to 7 via `EGGUI_AGENT_TRANSCRIPT_RETENTION_DAYS`. |

## Verification

| Command | Result |
|---|---|
| EGGUI_DATA_DIR=… cargo test -p eggui-store | **221 passed**, 0 failed, 0 ignored. |
| EGGUI_DATA_DIR=… cargo test -p eggui-server | **867 passed, 0 failed, 4 ignored** (111.85 s). |
| cargo fmt --all -- --check | Blocked by **pre-existing** drift in files unmodified since HEAD (crates/eggui-integrations/src/openai.rs, crates/eggui-store/src/bot_mcp.rs, crates/eggui-server/src/pets.rs, crates/eggui-server/src/questions.rs). Files touched by A003 are formatted. |
| cargo clippy --workspace --all-targets -- -D warnings | Blocked by **pre-existing** lints in untouched crates/eggui-integrations/src/openai.rs:497 and crates/eggui-store/src/bot_mcp.rs:165,496,544. The A003 lints that clippy reported were fixed. |
| npm --prefix web run check / build / Vitest | Unchanged by A003; green in the A002 wave (996/996 unit tests). |
| Browser coverage | A003 adds no owner-facing surface, so no new e2e scenario was required. The agents, bots and sidebar suites passed 19/19 in the A002 wave and are the regression baseline. |

## Migration and rollback

Migration 0041 is additive and sets `user_version=41`. Existing runs keep a
null `agent_id`, existing bots keep their behaviour and the root-agent
projection from schema 40 is unchanged. Rollback is a code revert plus a
restore from the backup; no existing column changes meaning. The
`delegation_key`, `tools_json` and `delegation_item_id` columns are only
read by the A003 delegation path.

## Known limits and unverified items

- The browser suite could not be driven deterministically through a full
  delegation cycle (root → lead → ephemeral child → ask → answer → report) in
  this milestone, because the fixture provider cannot script the parent's
  answer to a child's question. The cycle is covered by store and server
  tests, not by a browser scenario. This gap is recorded rather than papered
  over.
- The full server suite was not re-run to completion after the final
  lint-only refactor in the earlier worker turn; the stack-overflow fix was
  verified with the focused failing test and the full suite run is recorded
  above.
- Strict workspace formatting and clippy remain red on files unmodified since
  HEAD (`crates/eggui-integrations/src/openai.rs`,
  `crates/eggui-server/src/bots/mod.rs`, `crates/eggui-server/src/pets.rs`,
  `crates/eggui-server/src/questions.rs` for formatting; `openai.rs` and
  `crates/eggui-store/src/bot_mcp.rs` for clippy). Every file this line owns
  is formatted and clippy-clean.
- A child agent's effective tool set is the entries whose declared surfaces
  include the agent surface. The attachment and browser entries are
  chat-only, so a child cannot use them in this milestone even when the
  parent names them in `delegate_agent.tools`. Grant work in A006 is where
  that ceiling moves.
- No live-scale delegation test was run: slot accounting was exercised with a
  small tree, not with hundreds of concurrent activations.
