# In-chat UI M008 - Widget failure legibility: closure

Status: **closed** (2026-12-06). Recommendation: **closed**.

- Plan: [In-chat UI M008 - Widget failure legibility](../../implementation/ui/008-widget-failure-legibility.md)
- ADR: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md). No new ADR: this changes one error surface and one repair affordance inside the frozen Tier 2 contract, not the wire format, the catalog or the trust boundary.
- Repository baseline: `dee154c` on `feat/reconcile-agent-web-memory-20261122`; implementation lands at `4e2d57e` and `4147f31`. No schema, no server change, no new event, part or route.
- Source subsystem: [in-chat UI roadmap](../../subsystems/in-chat-ui-roadmap.md)

## Result

A malformed widget now names its cause and offers a way to fix it. The stored payload from 2026-12-06 rendered a card headed "This surface has no components." while the parse error that produced it - `Widget line 2 is not valid JSON.` - was recorded and discarded. The card now leads with the recorded cause, keeps the surface-level message as secondary text, bounds everything it prints, and gains a **Ask the model to fix this widget** action that fills the composer and sends nothing.

## What changed

| Area | Change |
|---|---|
| Message precedence | `WidgetSurface.svelte:26-79` builds the card message from `A2UIResult.errors`: at most three errors, each truncated to 240 characters, joined and then capped at 1 KiB with a UTF-8-safe bound. The recorded errors lead; `surface.fatal` becomes secondary text, shown only when it adds information the errors do not already carry. |
| The title rule | `failureTitle` (`WidgetSurface.svelte:57`) distinguishes a parse failure (`Widget could not be parsed`) from a genuinely empty surface (`Empty widget surface`) from the generic `Widget unavailable`. The headline no longer claims "no components" when a line failed to parse. |
| An empty surface is not a widget | `WidgetSurface.svelte:100` routes a surface with zero components to the error card, never to an empty widget frame. A surface with no recorded errors is reported as empty and attributed to **no line**, because there is no line to name. |
| The zero-surface branch | `WidgetSurface.svelte:91-98` keeps printing the recorded errors, now through the same bounded assembly, so it stays inside 1 KiB too. |
| The repair action | `WidgetErrorCard.svelte:12-45` adds a UTF-8-safe 4 KiB bound on the draft and a **Ask the model to fix this widget** button that builds a draft from the error line numbers and the already-truncated error text and hands it to `app.insertWidgetText(draft, { append: true })`. It sends nothing; the action is absent when there is no error to quote. The bound follows the chart precedent exactly (`ChartView.svelte:235-255`). |
| The fixture | `web/src/lib/components/widgets/fixtures/ui-m008-failing-payload.jsonl` stores the stored 2026-12-06 payload with the stray token `"priceCard"] Laguna}`. Removing the token leaves a valid twenty-component surface. |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
|---|---|---|---|
| 1 | Replaying the stored 2026-12-06 payload shows a card naming line 2 as invalid JSON, not "This surface has no components." as its headline. | `replays the stored 2026-12-06 payload with the parse cause before the fatal symptom` (widget-surface.test.ts) asserts the title is `Widget could not be parsed` and the message begins `Widget line 2 is not valid JSON.`; the browser test asserts the same and asserts the message does **not** contain `This surface has no components.` | pass |
| 2 | The surrounding prose still renders, and the run is unaffected. | The browser test asserts `The dashboard summary is below.` and `The surrounding explanation remains available.` are both visible around the card, and the fixture run is a plain conversation with no run started. | pass |
| 3 | The repair action is present, bounded and silent until clicked. | `quotes the recorded parse error in the repair draft`, `caps repair drafts at 4 KiB when every error is long` and `does not send or start a run when the repair action is clicked`; the browser test focuses the button, activates it with `Enter`, asserts the composer receives the draft, that no `.streaming-message` appears and that the run-start request count stays at zero. | pass |
| 4 | A valid `ui` fence renders byte-identically to today in the existing fixture. | `renders a valid surface with its existing widget frame and no error note` asserts the widget frame renders and that the trailing "Some widget messages were ignored." note is absent when there are no errors. | pass |
| 5 | The browser gate and the axe scan pass at desktop and mobile widths. | `web/e2e/ui-m008.spec.ts` runs at 1440 and 390 pixels, scans the card with `@axe-core/playwright` under `wcag2a`, `wcag2aa`, `wcag21a` and `wcag21aa`, and asserts zero serious or critical violations. At 390 pixels it also asserts no horizontal overflow. Both cases passed. | pass |

## Browser evidence

Executed command:

    cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m004 EGGUI_E2E_DATA_DIR=target/e2e-data-m004 npx playwright test e2e/space-m004.spec.ts e2e/ui-m008.spec.ts --reporter=line

| Test title | Result | Viewport |
|---|---|---|
| UI M008 widget failure legibility at 1440 pixels | passed | 1440x1000 |
| UI M008 widget failure legibility at 390 pixels | passed | 390x844 |

Evidence directory: `plans/closure/ui/008/screenshots`.

Screenshot files:
- `ui-m008-desktop-1440.png`
- `ui-m008-narrow-390.png`

The desktop capture shows the card titled "Widget could not be parsed", the message "Widget line 2 is not valid JSON.", "This surface has no components." as secondary text, and both **Copy widget JSONL** and **Ask the model to fix this widget**.

Keyboard evidence: the repair action is a native button, so it takes focus and activates with \`Enter\`. The gate focuses it, asserts it is focused, presses \`Enter\` and asserts the composer receives the draft while no run starts.

Only Chromium was run. Firefox and WebKit were NOT run.

## Focused test summary

`web/src/lib/components/widgets/widget-surface.test.ts` gained eight tests:

1. `replays the stored 2026-12-06 payload with the parse cause before the fatal symptom`
2. `reports a genuinely empty surface without attributing it to a line or rendering a widget`
3. `keeps bounded parse errors visible when no surface was created`
4. `bounds the displayed text for many long parse errors to 1 KiB`
5. `renders a valid surface with its existing widget frame and no error note`
6. `quotes the recorded parse error in the repair draft`
7. `caps repair drafts at 4 KiB when every error is long`
8. `does not send or start a run when the repair action is clicked`

Measured sizes: the bounded error message is **1,021 bytes** and the bounded repair draft is **4,096 bytes**.

## Commands and results

| Command | Result |
|---|---|
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 123 files, 1176 passed, 0 failed |
| `npm --prefix web run build` | exit 0 |
| `npx playwright test e2e/space-m004.spec.ts e2e/ui-m008.spec.ts --reporter=line` | 4 passed |

No Rust change was made by this milestone, so no cargo gate applies to it. The repository's `cargo test -p eggui-server` reports the same load-sensitive failures with or without this milestone's changes; the baseline commit `dee154c` reproduces the same three, and each passes in isolation.

## Deviations and interpretations

- **The zero-component check also covers an unsupported-catalog surface with no components.** The plan describes the empty-surface failure under `surface.fatal`, but an unsupported-catalog surface can have zero components without that flag. The component count is checked as well, so a zero-component surface always gets the error card. The pre-existing unsupported-catalog unit case was given a component so it keeps testing that behavior rather than the empty-surface branch.
- **The error truncation is by characters and the message and draft bounds are by UTF-8 bytes.** The plan sets 240 characters per error, a 1 KiB joined message and a 4 KiB draft. The per-error cut is character-based, matching the plan's wording; the two byte caps use the chart path's UTF-8-safe helper so a multi-byte character is never split.
- **The repair draft is appended, not inserted at the caret.** The chart path appends (`insertFeedback` calls `insertWidgetText(..., { append: true })`) and the widget action follows it, so an existing draft survives.

## Known risks and limits

- **The card still names only the first three errors.** A fence with many bad lines shows three of them; the raw JSONL in the disclosure holds the rest. This is the plan's bound.
- **The repair action fills the composer but does not attach the fence.** The draft quotes the error lines and asks for a valid resend; the model must resend the fence itself. That is what the plan specifies and it sends nothing on its own.
- **Browser evidence is Chromium only**, at 1440 and 390 pixels. Firefox and WebKit were NOT run.
- **The stored failing payload is committed as a fixture** with the stray token intact, so the corruption stays visible in the tree rather than being tidied away.
