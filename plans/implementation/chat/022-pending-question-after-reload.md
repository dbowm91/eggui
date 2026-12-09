# Chat M022 — A pending question must survive a reload

Status: **implemented and closed** (2026-12-09,
[closure record](../../closure/chat/022-status.md)). Corrective plan. The implementation is
committed at `725618f` on `feat/reconcile-agent-web-memory-20261122` (base `6316330`). No schema,
no API, no event, no export change.
Baseline: `6316330` — the branch tip after the Chat M021 corrective line.

Predecessors: [Chat M021](021-route-bound-first-message.md) (the corrective milestone for the
owner-message routing defect, whose live-provider verification run surfaced this defect) and the
Questions M001 milestone, whose pending-question card this plan repairs.
Process: [planning process](../../003-planning-process.md) §2, §5.

Primary class: correctness of the pending-question surface in the chat.

## 1. Objective

When an agent asks a question **without options** — a free-form question — and the owner reloads
the chat, the question card cannot render. The server omits the empty `options` list from the wire
payload, the client stores that payload as it arrives, and the card then reads
`current.options.length` on a missing key. The chat throws
`TypeError: Cannot read properties of undefined (reading 'length')`, no answer card appears, and the
run stays waiting for an answer the owner cannot give.

The defect was found by a live-provider run on 2026-12-09 against `muse-spark-1.3-contributor`: the
model asked three free-form questions, the server held the question set, and after a reload the
chat rendered **0** question cards while the sidebar badge still read "Waiting for your answer".

This plan makes the client tolerate the omitted key on **both** paths that read a pending question —
the live event and the reload — so a free-form question is answerable after a reload, and it adds
the gates that keep that true.

## 2. Readiness and dependencies

- Hard dependencies: none. The change is one edit in the web app plus tests and one fixture.
- Soft: none. This plan does not touch the server, the store, the schema, the API contract, the
  events or the export format.
- The owner authorised this work on 2026-12-09 ("go ahead and fix now"), after the live-provider
  run reported the defect.

## 3. Inspected current-state evidence

Every line reference in this section is at branch baseline `6316330`, before this plan's changes.

**The server omits an empty options list.** The wire type carries the options with
`#[serde(default, skip_serializing_if = "Vec::is_empty")]`
(`crates/eggui-core/src/lib.rs:185-186`):

```rust
pub prompt: String,
#[serde(default, skip_serializing_if = "Vec::is_empty")]
pub options: Vec<QuestionOption>,
```

The server builds the pending questions in `build_questions`
(`crates/eggui-server/src/questions.rs:193-203`), where `options` is empty whenever the model asks
a question with no choices — every question is `allow_freeform: true`, so an empty list is a normal
payload, not an error.

**One client path normalizes it; the other does not.** The live-event path in the run monitor
(`web/src/lib/app-state.svelte.ts:4096`) maps each question with
`options: question.options ?? []`, so the card renders when the event arrives. The reload path does
not (`web/src/lib/app-state.svelte.ts:4229-4238`):

```ts
async loadPendingQuestions(conversationId: string): Promise<void> {
  const sets = await fetchConversationQuestions(conversationId).catch(() => [] as QuestionSet[]);
  const next = { ...this.pendingQuestions };
  let changed = false;
  for (const set of sets) {
    next[set.id] = set;
    changed = true;
  }
  if (changed) this.pendingQuestions = next;
}
```

The set is stored exactly as the server sent it, so `set.questions[i].options` is `undefined` for a
free-form question.

**The card reads the missing key.** `web/src/lib/components/chat/QuestionCard.svelte:123` and `:143`
both read `current.options.length`, with no guard.

**The measured failure.** After a reload of a conversation whose run was waiting on a free-form
question, the live browser reported `pageerror: Cannot read properties of undefined (reading
'length')`, `question cards: 0`, while the bot row badge rendered "Waiting for your answer" and the
server still held the question set (`GET /api/v1/conversations/{id}/questions` → 200 with three
questions and no `options` key).

**Why the original tests missed the defect.**

- `web/e2e/mock-provider.mjs:1655-1660` — the `question-model` fixture asks two questions and
  always gives both a non-empty `options` list, so the omitted key never occurs in the browser
  gate.
- `web/src/lib/components/chat/question-card.test.ts` — every set it renders carries `options`.
- `web/src/lib/app-state.draft.test.ts:55` and `web/src/lib/app-state.route.test.ts:83` — both mock
  `conversationQuestions` to `[]`, so **no test ever loaded a pending question set from the server**.
  The reload path had no coverage at all.

## 4. Invariants and non-goals

Invariants:

- The server's wire payload is unchanged. The empty-list omission is the frozen client contract
  (ADR-0029); the client is the layer that must tolerate it.
- A question that *has* options keeps its exact behaviour — the options are still offered as
  buttons, the typed answer still clears the chosen option, and the skip affordances are untouched.
- The live-event path keeps its own normalization, so nothing changes for a question that arrives
  while the owner is watching.
- A question whose run has finished is still dropped (`dropQuestionsForRun`), so a stale card
  never outlives its run.

Non-goals:

- No change to the server, the store, the schema, the API contract, the events or the export format.
- No change to the bot, the agent or the scheduler.
- No change to the generated client types. The generated `PendingQuestion` declares `options` as
  required while the server omits it when empty; that mismatch is recorded as a known limit of the
  frozen contract and is not corrected here, because the contract is frozen and the client already
  normalizes the value at both ingestion points.
- No rework of the question card's design.

## 5. Expected changes

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/app-state.svelte.ts` | `loadPendingQuestions` normalizes each question's `options` to `[]` when the server omitted it, exactly as the live-event path does. |
| 2 | `web/src/lib/app-state.questions.test.ts` | New unit gate: a set that arrives without `options` becomes a card that renders, and the answer reaches the server. |
| 3 | `web/e2e/mock-provider.mjs` | A second question fixture that asks a **free-form** question (no options). |
| 4 | `web/e2e/questions.spec.ts` | A browser case that asks a free-form question, reloads the chat, and expects the card to be there, answerable, with the run continuing. |

## 6. Work packages

1. Normalize `options` in `loadPendingQuestions`. Independently verifiable: the unit gate.
2. Add the unit gate, with a set whose questions carry no `options` key. Independently verifiable:
   the unit gate fails without work package 1.
3. Add the free-form question fixture to the mock provider. Independently verifiable: the mock
   returns a tool call with no `options`.
4. Add the browser case. Independently verifiable: it fails without work package 1, because the
   reload throws and no card appears.
5. Run the broad gates: `npm --prefix web run check`, `npm --prefix web run test`,
   `npm --prefix web run build`, and the aggregate browser suite.

## 7. Crash, cancel, error and concurrency semantics

- The card must render for a question set that has **no** options: the free-form branch shows the
  textarea and the send button, and the options branch is skipped.
- A question set the server returns for a run that has finished is still dropped by
  `dropQuestionsForRun`, so the reload path cannot resurrect a dead card.
- The reload path is a `void` call inside the conversation load; it stays a fire-and-forget load
  that writes one record, so a late answer cannot paint over another conversation.
- An answer that fails to send keeps the card and surfaces the error, exactly as it does for a
  question with options.

## 8. Migration and compatibility

No migration, no schema change, no API change, no event change, no export change. The change is
client-side only and is compatible with every server build that serves the frozen contract.

## 9. Tests

Focused:

- The new unit gate in `web/src/lib/app-state.questions.test.ts` — the reload path with a set whose
  questions carry no `options` key, and the card rendering that set without throwing.
- The new browser case in `web/e2e/questions.spec.ts` — free-form question, reload, card present,
  answer sent, run continues.

Broad: `npm --prefix web run check`, `npm --prefix web run test`, `npm --prefix web run build`, and
the aggregate browser suite.

## 10. Verification commands

```sh
cd /Users/davidbowman/projects/eggui/web && npm run check
cd /Users/davidbowman/projects/eggui/web && npm run test
cd /Users/davidbowman/projects/eggui/web && npm run build
cd /Users/davidbowman/projects/eggui/web && EGGUI_E2E_PORT=4680 EGGUI_MOCK_PROVIDER_PORT=4681 \
  EGGUI_WIDGET_PORT=4682 EGGUI_FIXTURE_PLUGIN_PORT=4683 \
  EGGUI_E2E_DATA_DIR=target/e2e-data-m022 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m022 \
  npx playwright test questions.spec.ts chat-m021.spec.ts --reporter=list
```

## 11. Docs

- This plan, the [closure record](../../closure/chat/022-status.md), the registry entry and the chat
  roadmap entry.

## 12. Acceptance

1. A pending free-form question is rendered as a card after a reload, and the owner can answer it.
2. The answer reaches the server and the run continues.
3. The unit gate fails without the fix.
4. The browser gate fails without the fix.
5. `npm --prefix web run check`, `npm --prefix web run test` and `npm --prefix web run build` pass,
   and the aggregate browser suite is green.

## 13. Stop conditions

Stop and re-scope if the fix needs a server or contract change, if the generated client types must
change, if the question card's behaviour with options changes, or if the aggregate suite shows a
regression outside this plan.

## 14. Closure evidence and handoff

See the [closure record](../../closure/chat/022-status.md). The browser evidence is under
`plans/closure/chat/022/screenshots/`.