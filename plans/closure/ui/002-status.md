# In-chat UI M002 Closure — Native widget catalog

Status: **closed with known limits** (2026-11-08)

Plan: [In-chat UI M002](../../implementation/ui/002-native-widget-catalog.md)

ADR: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md)

Roadmap: [in-chat UI roadmap](../../subsystems/in-chat-ui-roadmap.md)

Implementation state: uncommitted `feat/in-chat-ui-m001-m004` working tree at closure; no commit or merge was performed for this documentation pass.

Baseline: In-chat UI M001 closed; schema 12 after M001; schema 14 at closure; export format 3/4/5 conditional.

## Scope

M002 added a closed, native interactive surface without executing model HTML. Delivered:

- A2UI v1.0 JSONL parsing for `createSurface`, `updateComponents`, `updateDataModel`, and `deleteSurface`, scoped to two surfaces per message.
- A closed `eggui.native/1` catalog with 17 components: `Chart`, `Table`, `Card`, `Text`, `Row`, `Column`, `List`, `Metric`, `Callout`, `Divider`, `Tabs`, `Progress`, `Button`, `TextField`, `CheckBox`, `ChoicePicker`, and `Slider`.
- A hand-written validator in `web/src/lib/widgets/a2ui.ts` (no `new Function`, no Ajv), JSON Pointer data binding, per-surface local state, and a static component registry.
- Actions: `insert_text` (composer insertion) and `send_message` (confirmation dialog, then the existing send path). Unknown actions are inert with a visible note.
- A prompt-fragment extension listing the catalog and two examples, sent only when `model_ui` is on.
- Provider-context summaries and FTS stripping for `ui` fences.

M002 added no API route, generation event, message part, or database migration. The widget is text in the assistant message; the stored assistant text is unchanged and the surface is a rendering of it.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| A2UI v1.0 subset and four envelopes | `web/src/lib/widgets/a2ui.ts`; `a2ui.test.ts` "accepts each supported envelope", "rejects version mismatch, sendDataModel and renderer functions", "marks an unsupported catalog instead of rendering raw JSON" |
| Closed `eggui.native/1` catalog with 17 components | `CATALOG_COMPONENT_NAMES` and `catalog.ts`; `widget-surface.test.ts` "renders layout, content, table, metric, callout, tabs, progress and chart" |
| Hand-written validator, no runtime code generation | `a2ui.ts`; no Ajv or `new Function` in the widget path; `a2ui.test.ts` "does not mutate the input and survives hostile/deep JSON" |
| Caps: 2 surfaces, 300 components, depth 12, 128 KiB message, 64 KiB per surface, 64 KiB data model, 8 KiB text, 16 KiB line | `A2UI_LIMITS`; `a2ui.test.ts` "keeps two surfaces independent and rejects a third", "fails a cycle and a tree deeper than 12", "caps components, text fields and payloads", "fails a single surface over the 64 KiB cap", "rejects sparse array expansion instead of allocating a huge array"; `widget-surface.test.ts` "renders a 300-component surface" |
| Progressive children, upserts, delete tombstones | `a2ui.test.ts` "enforces create-before-update, duplicate create and delete tombstones", "allows progressive child references and upserts by id" |
| JSON Pointer binding and local state | `a2ui.test.ts` "resolves pointers and escapes", "upserts and deletes without mutating the source", "resolves @path bindings with missing/null semantics", "raises the non-blocking conflict flag when a model update overwrites a user edit" |
| Inputs, labels, errors and 44px targets | `widget-surface.test.ts` "supports the input form, labels and validation association"; `WidgetTextField.svelte`, `WidgetCheckBox.svelte`, `WidgetChoicePicker.svelte`, `WidgetSlider.svelte` |
| `insert_text` and confirmed `send_message` | `WidgetSurface.svelte`; `widget-surface.test.ts` "inserts action text without sending and reports unknown actions", "confirms sends, shows the exact text, and cancels without sending"; browser suite covers cancel focus return and a confirmed send |
| Safe failure per surface | `WidgetErrorCard.svelte`; `widget-surface.test.ts` "renders an unsupported widget inline, a missing component after a frame, and an error card for bad input", "fails a cyclic surface only, with a raw payload disclosure", "renders multiple surfaces independently when one fails", "renders long text as text and leaves unsafe links inert" |
| Prompt extension only when `model_ui` is on | `model_ui_system_prompt` in `crates/eggui-server/src/main.rs`; `model_ui_prompts_cover_widgets_and_add_query_rules_only_with_profiles` |
| Provider summary keeps the latest `ui` fence up to 8 KiB and summarizes older/oversized/malformed fences | `widget_fence_summary`/`rewrite_widget_fences`; `provider_content_summarizes_ui_fences_and_keeps_the_latest` |
| FTS strips `ui` fences and keeps surrounding text | `strip_widget_fences`; `search_index_strips_ui_widgets_but_keeps_surrounding_text` |
| No storage, API, event, part, or export-format change | No M002 migration; `widget` parts do not exist for native surfaces; existing chat/branch/export suites remain green |
| State is local and lost on reload | No persistence path in `WidgetSurface.svelte`; helper copy states it; browser reload renders the original model values |

## Verification

Run on the working tree at closure:

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  295 passed (eggui-core 11, eggui-integrations 25, eggui-server 197,
  eggui-store 62); 0 failed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  25 files, 286 tests passed

npm --prefix web run build
  passed; main JS 1,402.21 kB / 425.09 kB gzip, lazy app-bridge
  240.41 kB / 62.35 kB gzip, CSS 123.84 kB / 22.52 kB gzip,
  data-worker 27.95 kB / 10,210 B gzip

EGGUI_E2E_PORT=4185 npm --prefix web run test:e2e
  35 tests passed in Chromium, including
  "native widget catalog renders surfaces, forms, actions, and safe failures"
```

The widget browser test asserted a metric/table/callout surface with no `<script>` node, form labels and values, `insert_text` changing the composer without sending, a `send_message` confirmation showing the conversation title and exact text, cancel returning focus, a confirmed send creating the next run, a malformed surface failing only itself, a 390px viewport without overflow, dark mode, zero CSP console errors, and axe with no critical or serious findings at desktop light and dark.

## Browser evidence

Screenshots are committed under `plans/closure/ui/002/screenshots`:

- `widget-desktop-light.png` (1280×720) — metric/table/callout surface in light theme.
- `widget-desktop-dark.png` (1440×1000) — reloaded surfaces in dark theme.
- `widget-mobile-light.png` (390×844) — mobile width with no page overflow.

## Focused test summary

The passing suites include the A2UI envelope and caps, JSON Pointer behavior, catalog rendering, form inputs and validation associations, action dispatch, confirmation/cancel, hostile text, cyclic and oversized surfaces, the prompt-fragment extension, provider summaries, and FTS stripping. No separate filtered Rust run was performed for this record.

## Known limits

- **Real-provider native-widget smoke passed (2026-11-08).** The live `muse-spark-1.3-contributor` run `6157f207-25fd-4503-be22-b44253360b2c` on conversation `63b6a5ce-a3c9-47f3-9b82-5d95af931de0` completed and emitted a valid `ui` fence with `eggui.native/1`, `createSurface`, `updateComponents`, a `Card`, a currency `Metric`, and a two-row `Table`. The browser render path remains covered by the fixture Playwright test.
- Browser evidence is Chromium only. No Firefox or Safari run was performed.
- Axe scans ran at desktop light and dark; the 390px view was checked visually and for horizontal overflow, not with axe.
- `TextField` pattern checks are not implemented. The accepted checks are `required`, `email`, `minLength`, and `maxLength`; a model-emitted pattern check is rejected by the validator rather than evaluated.
- Widget state is intentionally local and is lost on reload; there is no server-side widget-state persistence.
- At closure, the ephemeral incognito workspace kept the Markdown-only renderer, so `ui` fences were not rendered there. Superseded 2026-11-08: ADR-0011 removed that workspace, and widgets render in every chat.
- A `Chart` component inside an A2UI surface renders from inline values or computes a `data.query` chart, but it does not write a snapshot (recorded again in the M003 closure).

## Recommendation

**Closed with known limits.** The A2UI v1.0 subset, closed `eggui.native/1` catalog, validator, JSON Pointer binding, local state, confirmed actions, per-surface caps, prompt extension, provider summaries, FTS stripping, and the real-provider native-widget smoke meet the plan. The browser evidence is Chromium only; the catalog remains intentionally closed.
