# Chat M022 — A pending question must survive a reload: closure status

Status: **closed**. A pending question that the agent asked **without choices** could not be
answered after the owner reloaded the chat: the server omits the empty options list from the
payload, the client stored that payload as it arrived, and the card read a missing key. The chat
threw `TypeError: Cannot read properties of undefined (reading 'length')`, no answer card rendered,
and the run waited forever for an answer the owner could not give. The reload path now normalizes
the omitted key exactly as the live-event path already did. The unit gate and the browser gate
pass, both fail without the change, and the aggregate browser suite is green.

Owner instruction (2026-12-09): *"for the Fix the free-form question crash, go ahead and fix
now"*, given after the live-provider run reported the defect.

Plan: [the M022 plan](../../implementation/chat/022-pending-question-after-reload.md).

Implementation commit: `725618f` (`fix(chat): render a pending question with no options after a
reload (M022)`), on branch `feat/reconcile-agent-web-memory-20261122` (base `6316330`). The branch
has no upstream, so nothing was pushed.

## What changed

One client-side edit, one new unit gate, one fixture and one browser case. The server, the store,
the schema, the API, the events and the export format are untouched.

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/app-state.svelte.ts` | `loadPendingQuestions` normalizes each question's `options` to `[]` when the server omitted it, the same normalization the live-event path already applied. |
| 2 | `web/src/lib/app-state.questions.test.ts` | New unit gate: a set whose questions carry no `options` key becomes a card that renders and an answer that reaches the server. |
| 3 | `web/e2e/mock-provider.mjs` | A second question fixture, `freeform-question-model`, that asks a question with **no** choices. |
| 4 | `web/e2e/questions.spec.ts` | A browser case that asks a free-form question, reloads the chat, and expects the card to be there, answerable, with the run continuing. |

## The defect

**The server omits an empty options list.** The wire type carries the options with
`#[serde(default, skip_serializing_if = "Vec::is_empty")]` (`crates/eggui-core/src/lib.rs:185-186`),
so a question with no choices has no `options` key in the payload at all. The server builds the
pending questions in `build_questions` (`crates/eggui-server/src/questions.rs:193-203`), where every
question is `allow_freeform: true` — an empty options list is a normal payload, not an error.

**One client path normalized it and the other did not.** The live-event path in the run monitor
(`web/src/lib/app-state.svelte.ts:4096`) maps each question with `options: question.options ?? []`,
so the card renders when the event arrives while the owner is watching. The reload path
(`web/src/lib/app-state.svelte.ts:4229`) stored the set exactly as the server sent it, so
`set.questions[i].options` was `undefined` for a free-form question.

**The card read the missing key.** `web/src/lib/components/chat/QuestionCard.svelte:123` and `:143`
both read `current.options.length`, with no guard.

**How it was found.** The live-provider run of 2026-12-09 against `muse-spark-1.3-contributor`
produced a bot run (`2cde9aa9-c3fe-4ae2-a36f-6c4bf83429ea`) in which the model answered the owner's
greeting and then called the app's `ask_question` tool with three free-form questions. The server
held the question set and the run waited for the owner. After a reload of that conversation the
browser reported `pageerror: Cannot read properties of undefined (reading 'length')` and rendered
**0** `.question-card` elements, while the sidebar badge still read "Waiting for your answer" and
`GET /api/v1/conversations/{id}/questions` still returned the set. The live frames are in
`target/live-evidence/07-m021-bot-reload-state.png` of the scratch instance; the committed evidence
is the browser gate below.

## Why the original tests missed it

- `web/e2e/mock-provider.mjs:1655-1660` — the `question-model` fixture asks two questions and always
  gives both a non-empty `options` list, so the omitted key never occurred in the browser gate.
- `web/src/lib/components/chat/question-card.test.ts` — every set it renders carries `options`.
- `web/src/lib/app-state.draft.test.ts:55` and `web/src/lib/app-state.route.test.ts:83` — both mock
  `conversationQuestions` to `[]`, so **no test ever loaded a pending question set from the server**.
  The reload path had no coverage at all.

## Requirements-to-evidence matrix

| Requirement | Evidence | Result |
|---|---|---|
| A pending free-form question renders after a reload | The browser case reloads the chat and finds the card with its prompt, its answer box and its send button (`plans/closure/chat/022/screenshots/01-freeform-question-after-reload.png`). | Implemented |
| The owner can answer it and the run continues | The answer is typed and sent; the card disappears, the run completes and the agent answers ("Nice to meet you, Pip.") — `plans/closure/chat/022/screenshots/02-freeform-question-answered.png`. | Implemented |
| The chat does not crash | The browser case collects `pageerror` events and asserts the list is empty. | Passed |
| The unit gate bites | With the fix reverted, both cases fail with the exact defect — `TypeError: Cannot read properties of undefined (reading 'length')` at `QuestionCard.svelte:123` (`target/gate-unit-m022-nofix.log`, exit 1). | Proven |
| The browser gate bites | With the fix reverted and the bundle rebuilt from that source, the new case fails at `questions.spec.ts:120` while the two pre-existing question cases pass (`target/e2e-m022-nofix.log`, exit 1). | Proven |
| A question **with** options is unchanged | The pre-existing `question-model` cases still pass in the targeted gate and in the aggregate. | Passed |
| No schema, API, event or export change | The diff touches web sources, one fixture, one spec and the plan records only; `git diff --name-only e86c3c5..HEAD` lists no `.rs` file for this milestone. | Passed |

## Exact commands and results

```sh
cd /Users/davidbowman/projects/eggui/web && npm run check      # 0 errors, 0 warnings — target/gate-webcheck-m022.log
cd /Users/davidbowman/projects/eggui/web && npm run test       # 131 files, 1205 tests passed — target/gate-webtest-m022.log
cd /Users/davidbowman/projects/eggui/web && npm run build      # exit 0 — target/gate-webbuild-m022.log
cd /Users/davidbowman/projects/eggui/web && npx vitest run src/lib/app-state.questions.test.ts   # 2 passed
cd /Users/davidbowman/projects/eggui/web && EGGUI_E2E_PORT=4680 EGGUI_MOCK_PROVIDER_PORT=4681 \
  EGGUI_WIDGET_PORT=4682 EGGUI_FIXTURE_PLUGIN_PORT=4683 \
  EGGUI_E2E_DATA_DIR=target/e2e-data-m022 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m022 \
  npx playwright test questions.spec.ts chat-m021.spec.ts --reporter=list
```

| Gate | Result | Log |
|---|---|---|
| `npm run check` | 0 errors, 0 warnings, exit 0 | `target/gate-webcheck-m022.log` |
| `npm run test` | 131 files, **1205 passed**, exit 0 | `target/gate-webtest-m022.log` |
| `npm run build` | exit 0 | `target/gate-webbuild-m022.log` |
| Unit gate, with the fix | 2 passed | — |
| Unit gate, **without** the fix | 2 failed (the exact TypeError), exit 1 | `target/gate-unit-m022-nofix.log` |
| Targeted browser gate (`questions.spec.ts` + `chat-m021.spec.ts`) | **6 passed** (13.0s), exit 0 | `target/e2e-m022-targeted.log` |
| Targeted browser gate, **without** the fix | 1 failed (the new case), 2 passed, exit 1 | `target/e2e-m022-nofix.log` |
| Aggregate browser suite, first run | 249 tests, 247 passed, 1 skipped, **1 failed**, exit 1 | `target/e2e-m022-aggregate.log` |
| `foundation.spec.ts` in isolation | **33 passed**, exit 0 | `target/e2e-m022-foundation-iso.log` |
| Aggregate browser suite, second run | 249 tests, **248 passed**, 1 skipped, 0 failed (16.7m), exit 0 | `target/e2e-m022-aggregate2.log` |

### The one aggregate failure, and what it is

The first aggregate run failed one spec: `foundation.spec.ts:800` — *"sending from the blank
composer creates the first conversation"* — whose message list rendered **"SQLite operation
failed."**. That is a server-side data error on a spec this milestone does not touch, it is
already recorded as pre-existing in the [Chat M014 record](../014-status.md) — *"a server-side data
error in the dirty tree, with no Settings surface on the path. It passes in isolation"* — and it
passes in isolation here as well: the whole `foundation.spec.ts` file is **33 passed**, exit 0, with
that spec green at 1.4s. The second aggregate run has it green too (1.6s) and the suite finishes
**248 passed, 1 skipped, 0 failed**. The failure is intermittent and is not this milestone's.

The store suite is unchanged by this milestone: it stays **397 passed, 1 failed**, and it was **not
re-run**, because the milestone changes no Rust file — the store's red p95 guard predates it.

## Browser visual evidence

| Frame | What it shows |
|---|---|
| `plans/closure/chat/022/screenshots/01-freeform-question-after-reload.png` | The chat after a reload: the card reads "The agent asked a question", the prompt is "What would you like to call me?", the answer box and the **Send answer** button are there, and no option button is offered — because the agent offered no choices. |
| `plans/closure/chat/022/screenshots/02-freeform-question-answered.png` | After the owner types "Call me Pip." and sends: the card is gone, the run finished ("Worked for 1s") and the agent answered "Nice to meet you, Pip." |

## Migration impact

None. No schema change, no API change, no event change, no export change, no server change. The
client tolerates a payload shape it already had to tolerate on the live-event path.

## Known risks

- **The card still reads `current.options.length` without a guard.** That is safe only because every
  writer of `pendingQuestions` normalizes the value, and there are exactly two writers: the
  live-event path (`app-state.svelte.ts:4090`) and `loadPendingQuestions`
  (`app-state.svelte.ts:4237`). Both normalize; `dropQuestionsForRun` and `answerQuestion` only
  remove. A third writer would have to normalize too.
- **The generated client type declares `options` as required** (`client-api.generated.ts:3589`) while
  the server omits it when the list is empty. That mismatch is in the frozen client contract
  (ADR-0029) and is **not** corrected here: the contract is frozen, and the client normalizes the
  value at both ingestion points instead. A future contract revision should make the field optional
  in the generated type.
- **The defect needed a live model to surface.** The mock fixture always offered choices, so the
  browser suite could not have found it. The new fixture closes that gap, and the new case fails
  without the fix.

## Recommendation

**closed**. The defect is corrected at its only source in the client, the correction is covered by a
unit gate and a browser gate that both fail without it, the pre-existing question behaviour is
unchanged, the aggregate browser suite is green (249 tests, 248 passed, 1 skipped, 0 failed), and the
one failure the first aggregate run carried is the documented pre-existing intermittent
(`foundation.spec.ts:800`, "SQLite operation failed.") that passes in isolation.