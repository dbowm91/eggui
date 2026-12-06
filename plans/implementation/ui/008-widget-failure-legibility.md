# In-chat UI M008 - Widget failure legibility

Status: **closed** (2026-12-06). Corrective to [M002](002-native-widget-catalog.md) and to the failure path [M007](007-widget-data-feedback.md) touched: a widget whose JSONL has one bad line rendered a card that named the consequence and discarded the cause. Implemented at `4e2d57e` and `4147f31`; see the [closure record](../../closure/ui/008-status.md). Promoted from `proposed` after an evidence review the same day corrected the payload size, established that the error list is unbounded, and found that `insertWidgetText` does not enforce the 4 KiB draft bound the plan had assumed.

Repository baseline: `dee154c` (branch `feat/reconcile-agent-web-memory-20261122`, clean tree on 2026-12-06). Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [in-chat-ui-roadmap](../../subsystems/in-chat-ui-roadmap.md). Applicable ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md). No new ADR: this changes one error surface and one repair affordance inside the frozen Tier 2 contract, not the wire format, the catalog or the trust boundary.

Primary class: correctness and legibility. No schema, no server change, no new event, part or route.

## 1. Objective

A malformed widget tells the reader what is wrong and offers a way to fix it. On 2026-12-06 the owner asked for a page, the model emitted a `ui` fence with one stray token in the second line, and the app answered "Widget unavailable / This surface has no components." - a statement about the result of the mistake, not the mistake. The parse error existed and was thrown away. The same fence, with valid JSON, renders correctly, so the defect is the failure surface, not the parser.

## 2. Readiness and dependencies

HARD: In-chat UI M002 closed (the A2UI subset, the segment contract and the failure card). INTERFACE: `parseA2UI` (`web/src/lib/widgets/a2ui.ts:382`) and `A2UIResult.errors` (`a2ui.ts:45-49`); `graphError` (`a2ui.ts:352`); `WidgetSurface.svelte:46-90`; the `WidgetErrorCard` props and body (`WidgetErrorCard.svelte:1-32`); `app.insertWidgetText` (`web/src/lib/app-state.svelte.ts:4407`); the frozen segment memo key; the existing unit suites `web/src/lib/widgets/a2ui.test.ts` and `web/src/lib/components/widgets/widget-surface.test.ts`. OPERATIONAL: a Chromium browser run and the stored failing payload as a fixture. No Rust change.

## 3. Inspected current-state evidence

- The stored message in conversation `a406bbdd-032e-4855-80e7-2a3eb947d355` contains a `ui` fence whose first line is `createSurface` and whose second line is `updateComponents`. The second line contains `"priceCard"] Laguna}`: the token `Laguna` sits between the closing array bracket and the closing object brace, so the line is not JSON.
- `parseA2UI` parses each line inside a `try`, records `Widget line N is not valid JSON.` and continues (`web/src/lib/widgets/a2ui.ts:407-413`). The surface created by line 1 therefore exists with zero components.
- `graphError` returns `This surface has no components.` when no root exists (`a2ui.ts:352-354`), and the parse loop stores it as `surface.fatal`.
- `WidgetSurface.svelte` renders `surface.fatal` as the card message (`:57-58`) and only mentions the recorded parse errors as `Some widget messages were ignored.` (`:79-81`). The cause never reaches the reader. The zero-surface branch is different and already better: when `parsed.surfaces.length === 0` it prints `parsed.errors.join(' ')` as the message (`:46-51`). The defect is therefore the fatal branch of a surface that does exist, and the fix must not regress the zero-surface branch.
- The rest of that payload was valid: `Column`, `Text`, `Card`, `Row`, `Metric` and `Table` are all in the closed catalog, `variant: "title"` is an allowed enum value, and `Metric.format: "currency"` is allowed (`web/src/lib/widgets/catalog.ts:336-342`). One stray token discarded a twenty-component surface.
- `WidgetErrorCard.svelte` takes `{title, message, raw}`, offers Copy widget JSONL (`:23-27`) and the raw payload inside a `details` element (`:28-32`), and has no repair action. The raw payload is displayed through a `raw.slice(0, 8_000)` bound (`:9`), so the card already has a display cap to stay inside.
- `A2UIResult.errors` is unbounded in both directions: `a2ui.ts` caps neither the number of recorded errors nor the length of one, and several messages interpolate model-controlled text (a component id up to 200 characters, a surface id, a catalog id). A card that prints them must bound them itself.
- The parser is sound where the JSON is valid: the natural-request run on 2026-12-06 (conversation `70b949c8-aa56-4f0c-9152-f6ef33b86971`) emitted a valid `ui` fence with a surface that parses and renders.
- `architecture/in-chat-ui.md:123` states that a failed segment renders a bounded error card and does not hide the surrounding answer. It does not promise that the card names the cause; that is the gap this plan closes.

## 4. Invariants and non-goals

Invariants: the segment contract, the memo key and the catalog do not change. A failure still renders in place and never fails the run, hides the surrounding prose or reaches `{@html}`. Validation stays closed and bounded: no payload is re-parsed, repaired or sent to a model by the renderer. The card stays inside its existing byte bound, and it bounds what it prints: at most three errors, each truncated, because the producer bounds neither the count nor the length of one. A valid widget renders exactly as today.

Non-goals: rendering a partially constructed surface as if it were whole; auto-repairing or rewriting model JSON; a retry that calls the provider from the renderer; changing the JSONL format, the component catalog or the caps; surfacing component-level warnings as errors.

## 5. Expected changes

### 5.1 Cause first

When `A2UIResult.errors` is non-empty, the card message leads with the first recorded error - for the stored payload, `Widget line 2 is not valid JSON.` - followed by up to two more. The card truncates each error to 240 characters and the joined message to 1 KiB, because the producer does not bound either; a component id up to 200 characters can otherwise arrive inside an error string. The surface-level message becomes secondary text, shown only when it adds information the errors do not already carry. The card title distinguishes a parse failure from an empty surface, so the headline no longer says "This surface has no components." when a line failed to parse.

### 5.2 An empty surface is not a widget

A surface with zero parsed components is not presented as a widget: it gets the error card, never an empty widget frame. When at least one line failed, the card leads with the cause above. When nothing failed and the surface is genuinely empty, the card states that the surface declared no components, because there is no line to name and saying otherwise would be a false attribution. The change is confined to the `surface.fatal` branch and the title rule: the `surfaces.length === 0` branch already prints the joined errors (`WidgetSurface.svelte:46-51`) and must keep doing so. Either way the reader is told which line and which rule, not the downstream symptom.

### 5.3 A repair action

The card gains Ask the model to fix this widget, which builds a draft - the error line numbers, the already-truncated error text and a short instruction to resend the fence with valid JSON - bounds it to 4 KiB, and inserts it through the existing `app.insertWidgetText` (`web/src/lib/app-state.svelte.ts:4407`). That helper inserts what it is given and does not truncate, so the card is the bound; the chart path bounds its own draft the same way (`chart-view.test.ts:667` asserts the 4 KiB ceiling). It sends nothing by itself.

## 6. Ordered work packages

### A - Message precedence

Change the card message assembly in `WidgetSurface.svelte` and the title rule. Unit tests: one bad line names that line; a fatal surface error yields to the recorded cause; no errors and no components gets the empty-surface wording and attributes it to no line; a long error list stays inside the 1 KiB bound; a valid surface is unchanged.

### B - Repair action

Add the action and its bound. Tests: the draft quotes the error line number; the draft stays at or under 4 KiB even when every error is long; the action is absent when there is no error to quote; nothing is sent on click.

### C - Fixture and browser evidence

Add the stored failing payload as a fixture and assert the rendered card text in a browser. Capture the desktop and 390-pixel renders, and an axe scan of the card.

## 7. Concurrency, crash, cancel and error semantics

The renderer is pure and synchronous: a parse failure cannot leave partial state, and a remount re-parses the same text. Streaming keeps today's rule - an unclosed fence stays a skeleton until it closes. A card failure cannot fail the run, and the repair action cannot send without an owner click.

## 8. Migration and compatibility

No schema, no API, no export change, no event or part change. Stored messages re-render through the new path, so old broken widgets also gain the clearer message. No stored payload is rewritten.

## 9. Tests and verification commands

Focused, in `web/src/lib/widgets/a2ui.test.ts` and `web/src/lib/components/widgets/widget-surface.test.ts`: a bad line names its line number; a fatal surface error yields to the recorded cause; an empty surface is reported as empty and never as a widget; the rendered message stays inside 1 KiB for many long errors; a valid surface renders unchanged; the repair draft quotes the error and stays at or under 4 KiB; the repair action sends nothing by itself.

Commands at implementation (not yet executed):

```sh
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npx playwright test e2e/ui-m008.spec.ts --reporter=line
```

## 10. Acceptance

- Replaying the stored 2026-12-06 payload shows a card naming line 2 as invalid JSON, not "This surface has no components." as its headline.
- The surrounding prose still renders, and the run is unaffected.
- The repair action is present, bounded and silent until clicked.
- A valid `ui` fence renders byte-identically to today in the existing fixture.
- The browser gate and the axe scan pass at desktop and mobile widths.

## 11. Stop conditions

Stop and re-plan if the fix requires parsing model JSON loosely or repairing it; if it changes the segment contract, the memo key or the catalog; if it needs a server change; if a failed widget can hide the surrounding answer; or if the repair action can send without an owner click.

## 12. Closure evidence and handoff

A closure record at `plans/closure/ui/008-status.md` with the replayed fixture, before and after captures, the draft byte count and the gate results. On closure, update the roadmap and the registry. The companion defect - the model choosing a widget when the owner asked for a page - is owned by [Space M004](../space/004-pages-reachable-from-chat.md), not by this plan.