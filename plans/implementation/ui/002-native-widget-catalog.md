# In-chat UI Milestone 002 — Native widget catalog

Status: **closed** (2026-11-08) with known limits. See the [closure record](../../closure/ui/002-status.md).

Repository baseline: `5323261` on `main` when the plan was imported; reassessed at implementation start (schema 11, export format 3, next migration 0012).

**Implementation result:** the A2UI v1.0 subset, `eggui.native/1` catalog (17 components), hand-written validator, JSON Pointer binding, local-only state, `insert_text` and confirmed `send_message` actions, prompt extension, and FTS/provider summaries shipped with no API, event, part, or database change. The live provider produced a valid `eggui.native/1` surface on 2026-11-08; see the closure record.

Source roadmap: [`plans/subsystems/in-chat-ui-roadmap.md`](../../subsystems/in-chat-ui-roadmap.md)

Long-term requirements: [`plans/000-long-term-specification.md`](../../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../../002-long-term-roadmap.md), governance [`plans/003-planning-process.md`](../../003-planning-process.md).

Applicable ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md) authorizes this milestone. [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) governs the component and CSP rules. [ADR-0002](../../adrs/ADR-0002-narrow-eggsearch-tool-loop.md) is unchanged.

Primary class: capability

Companion plans: M001 is a hard dependency. M003 and M004 may proceed in parallel after M001; this plan must not change their contracts. This plan does not add a generation event, a message part, or a database migration.

## 1. Objective

Let the model compose a small, accessible, interactive surface — a comparison table, a metric card, a checklist, a short form, a calculator, a tabbed explanation — from a closed native catalog, and let the owner fill it in and explicitly send the result back to the conversation.

The model never writes HTML, JavaScript, CSS, or a URL. Every component is a Svelte component in the EggUI design system. Unknown or malformed content fails the surface, not the answer.

## 2. Readiness and dependencies

HARD: In-chat UI M001 is closed. The `MessageBody` segment contract, the chart descriptor, the `model_ui` flag, and the error-card pattern are frozen.

INTERFACE: the A2UI v1.0 message envelope (`createSurface`, `updateComponents`, `updateDataModel`, `deleteSurface`) and the `content_json` text-part behavior. The catalog id and component schemas are owned by this milestone.

SOFT: Bits UI 2.x for tabs, checkbox, slider, and dialog behavior; the existing tokens and focus styles.

OPERATIONAL: no new dependency is required for the envelope. A JSON Schema runtime that compiles validators with `new Function` is forbidden by the CSP; validation is hand-written or uses a CSP-safe evaluator.

## 3. Current implementation evidence

Inspected at the baseline above.

- M001 introduces `MessageBody.svelte`, `markdown-segments.ts`, `ChartView`, and the `model_ui` flag. This plan extends the segment renderer with a `ui` kind.
- `web/src/lib/markdown.ts` has no A2UI parser or catalog. `web/package.json` has Bits UI 2.20.6, Lucide, and no JSON Schema or A2UI dependency.
- The design system provides tokens, scoped styles, dialogs, menus, combobox, tabs, checkbox, switch, tooltip, and a toast queue (ADR-0003). It has no table, slider, or form-field primitives beyond native controls.
- The CSP forbids inline styles and inline scripts (`crates/eggui-server/src/main.rs:2667`). A JSON Schema validator that generates code at runtime (for example Ajv's default mode) would be blocked.
- `messageContent` joins only text parts (`web/src/lib/app-state.svelte.ts:961`). A widget surface needs no new part; its JSONL is text.
- The composer is the only path that starts a run (`web/src/lib/components/chat/Composer.svelte`; `app-state.svelte.ts` send path). A widget action must not bypass it.

## 4. Invariants that must not regress

- No model HTML/CSS/JS. Every component is a native Svelte component. Text is rendered as text nodes.
- No remote content. The v1 catalog has no `Image`, `Video`, `AudioPlayer`, or `Modal`; remote URLs are not rendered.
- No automatic action. A widget cannot start a run, call a tool, change a provider, or write a file. A user confirmation is always required to send.
- No hidden state. Widget data stays in the message surface until the user sends; it is not persisted as conversation state in v1.
- Caps are enforced before rendering; a malformed surface never blocks the surrounding answer.
- Accessibility: every input has a label, help text where needed, an error association, and a 44px target. Tabs and dialogs use the existing keyboard model.
- CSP and bundle: no `'unsafe-inline'`, no `'unsafe-eval'`, no remote assets, no code-generating validator.
- Message truth: the stored assistant text is unchanged; the widget is a rendering of it. Branching and export continue to work.

## 5. Scope

IN:

- A2UI v1.0 JSONL parsing for the four supported messages, scoped to one or two surfaces per message.
- A closed catalog `eggui.native/1` with: `Chart`, `Table`, `Card`, `Text`, `Row`, `Column`, `List`, `Metric`, `Callout`, `Divider`, `Tabs`, `Progress`, `Button`, `TextField`, `CheckBox`, `ChoicePicker`, `Slider`.
- A hand-written validator (no `new Function`), JSON Pointer data binding, local surface state, and a component registry.
- Actions: `insert_text` (composer insertion) and `send_message` (confirmation dialog then the existing send path). Unknown actions are inert with a visible note.
- Accessible rendering, error/fallback states, caps, and tests.
- A prompt fragment extension that lists the catalog and two examples, sent only when `model_ui` is on.

OUT:

- `Image`, `Video`, `AudioPlayer`, `Modal`, `Icon`, `LazyComponent`, or any remote URL.
- `callRendererFunction`, `agentFunctionResponse`, `sendDataModel`, or two-way agent synchronization.
- Server-side persistence of widget state, a widget database, or a widget API.
- A visual catalog editor, a component marketplace, or user-authored components.
- Arbitrary layout primitives beyond the catalog (absolute positioning, raw CSS, custom themes).
- MCP Apps widgets (M004) or data queries (M003).

## 6. Required production changes

### 6.1 Wire format and validation

A `ui` fence contains one JSON object per line. Supported envelopes:

```jsonl
{"version":"1.0","createSurface":{"surfaceId":"s1","catalogId":"eggui.native/1"}}
{"version":"1.0","updateComponents":{"surfaceId":"s1","components":[{"id":"root","component":"Column","children":["title","note"]},{"id":"title","component":"Text","text":"Trip checklist","variant":"title"},{"id":"note","component":"Callout","text":"Nothing is sent until you confirm.","tone":"info"}]}}
{"version":"1.0","updateDataModel":{"surfaceId":"s1","path":"/checked","value":false}}
```

Rules:

- `version` must be `"1.0"`; `catalogId` must be `eggui.native/1` if present.
- `createSurface` must precede updates for that surface. A duplicate surface id is an error unless it was deleted.
- `updateComponents` is an upsert by `id`; a component may reference children that arrive later (progressive rendering). Missing references render a placeholder until resolved, then a bounded error.
- `updateDataModel` uses JSON Pointer upsert/delete; `null` deletes.
- `deleteSurface` removes the surface. Messages after a delete for the same id are errors.
- Each line is capped at 16 KiB; a surface at 64 KiB; a message at 128 KiB.

Validation is a hand-written, closed validator in `web/src/lib/widgets/a2ui.ts`. Do not add Ajv or another runtime code-generating validator. The validator returns `{ok, surfaces, errors}` and never mutates the input.

### 6.2 Catalog `eggui.native/1`

| Component | Key properties | Notes |
|---|---|---|
| `Chart` | the M001 chart spec | Reuses `ChartView`; same caps |
| `Table` | `columns`, `rows`, `caption` | Text cells only; 200 rows inline, full table in a disclosure |
| `Card` | `child` or `children`, `title` | Container |
| `Text` | `text`, `variant` (`body`, `caption`, `title`, `code`) | A small Markdown subset rendered as text nodes; no links with unsafe schemes |
| `Row` / `Column` | `children`, `gap`, `align`, `justify` | Flex layout via classes, not inline styles |
| `List` | `children`, `ordered` | Scrollable if long |
| `Metric` | `label`, `value`, `format`, `delta` | Number/currency/percent formatting |
| `Callout` | `text`, `tone` (`info`, `warning`, `success`, `danger`) | Live-region semantics only for error tone |
| `Divider` | `orientation` | — |
| `Tabs` | `tabs` (`id`, `title`, `child`) | Bits UI tabs; keyboard model |
| `Progress` | `value`, `max`, `label` | Native `progress` semantics |
| `Button` | `label`, `variant`, `action`, `disabled` | Action is a request |
| `TextField` | `label`, `value`, `placeholder`, `variant`, `checks` | Native input/textarea; error association |
| `CheckBox` | `label`, `value` | Native checkbox |
| `ChoicePicker` | `label`, `options`, `value`, `multiple` | Radio/checkbox group or a native select for long lists |
| `Slider` | `label`, `min`, `max`, `step`, `value` | Native range with a visible value |

Every component declares a closed property schema. Unknown components render an "Unsupported widget" card inside the surface; unknown properties are ignored with a warning. A component's text is capped at 8 KiB.

### 6.3 Data binding and state

- `{"@path":"/reservation/guests"}` resolves against the surface data model. A missing path resolves to `null` and renders an empty control, not an error.
- Inputs update a per-surface `$state` object; they do not call the server.
- `updateDataModel` from the model overwrites the path. If the user has edited the same path, the model update wins and a non-blocking "Updated by the answer" note appears. (The model should not update a field the user is editing; this is a bounded conflict rule, not two-way sync.)
- `sendDataModel` is rejected in v1. The host does not send widget state to the agent automatically.
- Surface state is not persisted across reloads in v1. A reload re-renders the original model values.

### 6.4 Actions

`Button.action` is:

```json
{"event":{"name":"send_message","context":{"summary":"Confirm the trip checklist"}}}
```

Supported names in v1:

- `insert_text`: inserts the rendered action context into the composer at the caret. No send.
- `send_message`: opens the existing confirmation dialog with the exact text to be sent, the conversation, and the model. Confirm calls the existing send path. Cancel returns focus to the widget.
- `open_link`: rejected in v1; links are rendered as text. (The `Text` component may render an `http`/`https` link with the existing safe-link treatment; it does not use a widget action.)

Unknown names are inert and show a small note. An action never calls a plugin, a tool, or the network. The confirmation is the trust boundary.

### 6.5 Prompt fragment

Extend the M001 UI fragment with a short catalog list and two examples (a metric/table card and a checklist with a `send_message` button). The fragment must state:

- Use a widget only when interaction or layout clearly helps.
- Keep it small; prefer prose and a table for simple answers.
- No HTML, images, links, or remote content.
- A button is a request; the user confirms before anything is sent.

The fragment is capped at roughly 900 tokens total with M001. It is sent only when `model_ui` is on.

### 6.6 Rendering, errors and caps

- `WidgetSurface.svelte` owns the surface, data model, action dispatcher, and error boundary.
- `registry.ts` maps catalog names to Svelte components; it is a static map, not a dynamic import keyed by model input.
- A surface error renders an error card with the raw JSONL in a disclosure; other segments render.
- A missing child renders a placeholder for one frame, then a muted "Missing component" note.
- `provider_content` summarizes a `ui` fence as `[interactive widget: <n> components]` (or `[widget omitted]` if malformed) for older assistant turns; the latest turn keeps its spec up to 8 KiB, consistent with M001. FTS strips `ui` fences with the same helper.
- Caps: 2 surfaces, 300 components, depth 12, 128 KiB message, 64 KiB data model, 8 KiB text, 200 table rows inline.
- A cyclic `children` graph is detected with a visited set and fails the surface.

## 7. Ordered work packages

### Work package A — envelope, validator and data model

Required changes: `a2ui.ts` types, hand-written validator, JSON Pointer resolver, surface state, caps, error model.

Acceptance evidence: unit tests for valid/invalid envelopes, duplicate surfaces, missing references, cycles, deep nesting, oversize payloads, unknown components, and JSON Pointer upsert/delete.

### Work package B — layout and content components

Required changes: `Card`, `Text`, `Row`, `Column`, `List`, `Metric`, `Callout`, `Divider`, `Table`, `Progress`, `Tabs`, `Chart`.

Acceptance evidence: component tests and a Playwright surface with a metric row, a table, a callout, and a chart; dark/light and 390px; no CSP errors.

### Work package C — inputs and actions

Required changes: `Button`, `TextField`, `CheckBox`, `ChoicePicker`, `Slider`, action dispatcher, confirmation dialog integration.

Acceptance evidence: a checklist and a short form can be filled; `insert_text` changes the composer without sending; `send_message` shows the exact text and sends only on confirm; cancel restores focus; unknown action is inert.

### Work package D — accessibility and hostile input

Required changes: labels, error associations, keyboard order, live-region behavior, caps, XSS tests.

Acceptance evidence: axe has no serious/critical findings; every input is reachable and labeled; a script/HTML payload renders as text; a 300-component surface stays responsive; a cyclic graph fails safely.

### Work package E — prompt, docs and regression

Required changes: prompt fragment, architecture docs, registry/roadmap updates, screenshot evidence.

Acceptance evidence: the fixture provider receives the catalog fragment only when `model_ui` is on; existing chat, chart, branch, export, and search tests stay green.

## 8. Failure, cancellation, restart and contention semantics

- A malformed surface fails that surface only. The run and the surrounding answer are unaffected.
- A component exception is caught at the surface boundary; the error card includes a copyable raw payload.
- Widget state is local. Stop/cancel does not need to unwind widget state; the composer and send path are unchanged.
- A reload loses unsaved widget state. This is explicit in v1 and stated in the helper text.
- An action confirmation is modal to the surface but does not block the text stream; a run cannot start while the existing one-active-run rule rejects it.
- Multiple surfaces render independently; a slow surface does not block typing.

## 9. Compatibility and migration

- No database, API, event, part, or export-format change. The widget is text.
- Existing messages without a `ui` fence render exactly as before.
- The `model_ui` flag and the M001 chart descriptor are reused; no new flag.
- The catalog id is versioned. A future catalog addition is a new id (`eggui.native/2`), not a silent change to `1`.
- A stored surface from an older catalog renders an "Unsupported catalog" card, not raw JSON.

## 10. Required tests

Focused:

- Envelope: each message type; version mismatch; wrong catalog; update before create; duplicate surface; delete then update.
- Components: each catalog entry with required/optional/extra properties; unknown component; unknown property; 8 KiB text; 300 components; depth 12; cycle.
- Data binding: `@path` present/missing/null; JSON Pointer escape (`~0`, `~1`); update upsert/delete; user-edit conflict.
- Actions: insert text; send confirmation; cancel; unknown action; `javascript:` link; no automatic send.
- Security: `<script>`, `<img onerror>`, HTML in every text property, a 10 MB payload, a deeply nested JSON object.
- Accessibility: labels, errors, keyboard tabs, checkbox/slider, focus return after cancel, reduced motion.

Broad:

- Rust: `provider_content` summarizes `ui` fences for older turns and keeps the latest; FTS strips `ui`; existing suite stays green.
- Playwright: metric/table/callout surface; checklist form; send confirmation; invalid surface; 390px; dark; axe; CSP console.
- Regression: M001 chart tests, chat, branches, export, search. A follow-up request contains the widget summary, not the JSONL; searching a component name does not return the JSONL.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

## 12. Documentation updates

`architecture/in-chat-ui.md` (catalog, envelope, actions, caps, state), `architecture/chat-flow.md` (widget rendering and confirmation), `architecture/supported-features.md`, and the subsystem roadmap/registry at closure. Do not describe the catalog as an A2UI-complete implementation; state the subset and the rejected messages.

## 13. Acceptance criteria

With `model_ui` on, the owner can ask for a comparison, checklist, or short form and see a native, accessible surface with a table/metric/callout, fill it in, and explicitly send the result. Nothing is sent without confirmation. Unknown components and hostile text fail safely. With `model_ui` off, no catalog fragment is sent and an ordinary answer renders as today. Reloading loses unsaved widget state, as stated. No CSP or axe regression.

## 14. Stop conditions

Stop if the catalog needs remote images, a `Modal`, arbitrary CSS, or a component that cannot be made accessible with the existing primitives. Stop if validation requires a runtime code-generating JSON Schema library under the current CSP. Stop if an action must start a run without confirmation. Stop if widget state must be persisted to make the feature usable; that is a separate storage plan. Stop if the fragment causes the target model to overuse widgets on ordinary questions.

## 15. Closure evidence required

`plans/closure/ui/002-status.md` with: the validator/component test names; a filled checklist and form transcript; the confirmation evidence; axe and CSP results; desktop/390px light/dark screenshots; the prompt fragment captured in the fixture request; confirmation that no storage or event contract changed; and the exact commands/results.

## 16. Handoff notes

M003 may reuse the surface state/confirmation pattern but must not add data queries to the catalog. M004 is independent; its widgets are plugin HTML, not catalog components, and must not be mixed into `eggui.native/1`.

Freeze the catalog id, component property schemas, and action names at closure. Additions require a new catalog id and a docs update.
