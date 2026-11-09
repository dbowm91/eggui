# In-chat UI Milestone 005 — Widget surface polish

Status: **proposed — not authorized** (2026-11-09). This document plans the work; it does not authorize implementation. No implementation has begun.

Repository baseline: `f068987` on `main` (2026-11-09), schema 14, export format 5, one additive `model_plugins` column from M004.

Source roadmap: [`plans/subsystems/in-chat-ui-roadmap.md`](../../subsystems/in-chat-ui-roadmap.md)

Long-term requirements: [`plans/000-long-term-specification.md`](../../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../../002-long-term-roadmap.md), governance [`plans/003-planning-process.md`](../../003-planning-process.md).

Applicable ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md) authorizes the existing surface and its limits; [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) governs the CSP and accessible primitives. No new ADR is required: this plan adds no capability, schema, route, CSP directive, provider context, or stored data.

Primary class: polish

Companion plans: M006 (host lifecycle) touches `PluginWidget`, `MessageList`, and the sandbox; land M005 first to avoid conflicting edits. M007 (data and model feedback) depends on the same UI surfaces but not on their internals. Neither companion is required for M005.

## 1. Objective

Make the already-shipped chart, native-widget, and plugin-widget surfaces legible and honest in both themes and at narrow widths. Specifically: an unstyled plugin widget is readable in dark mode; a chart has one copy action, not three; series encodings are identifiable without color; form errors appear after interaction, not before; plugin chrome is compact and truthful; fullscreen behaves like a dialog; a model update cannot silently discard what the owner typed; and native tables format numbers instead of printing raw strings.

The owner-visible test is simple: open the existing chart, native-widget, and plugin-widget conversations in light and dark at 1280px and 390px and find no unreadable content, no duplicate control, and no state that changes without the owner's choice.

## 2. Readiness and dependencies

HARD: In-chat UI M001–M004 are closed with known limits under ADR-0010. ADR-0003 is accepted. The baseline gates are green (289 Rust tests, 268 web tests, 34 Playwright tests on Chromium). The fixture plugin and fixture chart specs already exist in the e2e harness.

INTERFACE: the frozen `MessageBody` segment contract; the `eggui.native/1` catalog; the `ui/notifications/sandbox-resource-ready` payload; the `widget` part and `ui_meta` fields; the design-system CSS variables.

SOFT: M006 changes when a plugin iframe mounts; M005 must not depend on that timing. If M006 lands first, the `live` badge and height defaults it touches supersede the equivalent M005 copy.

OPERATIONAL: Chromium remains the required browser. The plan adds one Firefox/Safari attempt for the injected base style and fullscreen inert support; a browser that cannot inject the style must still render the widget, so this is a legibility gate, not a capability gate. No new dependency is planned; icons use the existing `@lucide/svelte`.

## 3. Current implementation evidence

Inspected at `f068987`.

- The proxy injects only a CSP meta tag into the plugin document (`crates/eggui-server/assets/sandbox.js`, `injectCsp`/`createInner`). The host paints a dark surface behind a transparent iframe and sets `color-scheme` on the iframe element (`web/src/lib/components/chat/PluginWidget.svelte:417-427`), which does not cross the document boundary. `plans/closure/ui/004/screenshots/widget-mobile-dark.png` shows black-on-near-black text for an unstyled widget.
- Every chart renders a 44px-tall row with "Copy data" and "Copy spec" (`web/src/lib/components/chat/ChartView.svelte:269-272`, `web/src/app.css:2941-2944`), and the data-table disclosure adds "Copy full data", which calls the same `copyData` function (`ChartView.svelte:329-334`).
- Bars and areas are drawn with per-series hatch patterns (`web/src/lib/components/chat/CartesianChart.svelte:392-403`, `:499-518`), while the legend swatch is a solid color block (`:630-646`, `web/src/app.css:3148-3154`). Pie and donut slices are solid `currentColor` (`web/src/lib/components/chat/PieChart.svelte:231`); the pattern channel exists only in cartesian charts.
- Required-field errors are derived from the initial value (`web/src/lib/components/widgets/WidgetTextField.svelte:44`), so an empty required field shows an error on first paint; `plans/closure/ui/002/screenshots/widget-desktop-dark.png` shows "Traveller is required." before interaction.
- The plugin header always renders a "PLUGIN WIDGET" kicker, a name, and a fullscreen button (`PluginWidget.svelte:391-415`). `ui_meta.domain` and `ui_meta.prefers_border` are parsed (`crates/eggui-server/src/plugins.rs:367`, `:1043`) and never used by the renderer. The default iframe height is 320px (`web/src/lib/plugins.ts:12`, used at `PluginWidget.svelte:45`), which leaves dead space for short widgets in the closure screenshots.
- Fullscreen is `position: fixed` with `role="dialog"` and `aria-modal` (`PluginWidget.svelte:378-390`), but the background is not inert, body scroll is not locked, and `Escape` is handled only on the host container (`:329-334`); focus inside the cross-origin iframe never reaches the host handler.
- `WidgetSurfaceView` overwrites the whole local data model when the answer updates it, then shows a passive note (`web/src/lib/components/widgets/WidgetSurfaceView.svelte:19-31`).
- `WidgetTable` stringifies every cell (`web/src/lib/components/widgets/WidgetTable.svelte:8-14`) and renders a second complete table into the DOM inside `<details>` even while closed (`:44-70`). Cells are left-aligned (`web/src/app.css:3629-3633`).

## 4. Invariants that must not regress

- The application origin still executes no plugin HTML and no model HTML. The only new markup is a host-authored `<style>` element inside the opaque sandbox document.
- No app-origin CSP change, no `'unsafe-inline'` on the app origin, no new `frame-src`, no policy relaxation. The proxy and inner policies are unchanged; the inner policy already permits inline styles.
- The injected base style sets only `html` background, `color`, and `color-scheme`. It must not reset box sizing, typography, margins, or any plugin layout. Any plugin CSS declaration wins by specificity or order.
- A chart spec remains the only chart input. No HTML, image URL, script, expression, or remote content enters a chart.
- Copy remains available for every chart; the change removes duplicate controls, not the ability. Touch and keyboard users can still reach it.
- Nothing sends, calls a tool, opens a link, or changes conversation state without the existing confirmation path.
- Removing the `PLUGIN WIDGET` kicker does not remove plugin attribution; the plugin name and declared domain replace it.
- A theme change never recreates an iframe or discards widget state.
- No stored data, export, event, part, route, or provider message changes.

## 5. Scope

IN:

- Host-injected base style and theme values for the sandboxed widget document.
- One chart action surface with copy and copy-spec, hover/focus revealed, always visible on touch and narrow widths.
- Pattern-consistent legend swatches and pattern-filled pie/donut slices.
- Touched-state validation for native text fields.
- Compact plugin chrome: name, declared domain, `prefers_border`, and a lower default height.
- Dialog-correct fullscreen: inert background, scroll lock, host Escape, focus restore.
- Conflict-preserving native surface updates with an explicit keep/apply choice.
- Numeric formatting and alignment in native tables; lazy full-table rendering.
- Documentation, screenshots, and automated coverage for all of the above.

OUT:

- Lazy mounting, iframe eviction, session budgeting, live-to-committed continuity, teardown semantics, consent scope, link consent, logging, and observability (M006).
- Computed-data summaries for the model, A2UI chart snapshots, worker parse caching, snapshot retry, and catalog/prompt parity (M007).
- New chart types or catalog components; zoom, brush, annotation, log axes, or data labels.
- SVG/PNG download, print layout, or server-side chart rendering.
- Any change to chart/spec limits, prompt text, event envelopes, export format, or the CSP.

## 6. Required production changes

### 6.1 Sandbox base style and theme

The sandbox proxy is the only component that can style a document it hosts without touching the app origin.

- Extend the host-controlled `sandbox-resource-ready` payload with optional `theme` (`"light" | "dark"`) and `colors` (`{background, text}`), both derived by the host from the active app theme. The host computes the two colors from the current computed style tokens (or a fixed token table) and passes validated `#rrggbb` strings. The existing `AppBridge.sendSandboxResourceReady` call is host code; pass the extra fields through the bridge payload (a documented host extension) and keep the required `html`, `csp`, and `permissions` fields unchanged.
- In `sandbox.js` `createInner`, prepend one style element after the CSP meta and before plugin content:

```html
<style id="eggui-base-style">
  :root { color-scheme: dark; }
  html { background: #0b1622; color: #eef4f8; }
</style>
```

- Validate `theme` and both colors in the proxy; on a missing or malformed value, fall back to `@media (prefers-color-scheme: dark)` with neutral system colors. The style is best-effort: if a plugin CSP blocks it, the widget renders unchanged.
- Use only the `html` selector so any plugin rule overrides it. Do not set `body`, `*`, `box-sizing`, `font`, `line-height`, or `margin`.
- On a theme change while mounted, keep the base style as issued and send `hostContext.theme` as today. Dynamic theming remains the widget's responsibility; recreating the document to restyle it would discard state.
- Document that widgets should still read `hostContext.theme`; the base style is a legibility floor, not a theme contract.

Gate: a fixture widget with no CSS renders readable text at 4.5:1 or better in both themes. Verify the injected style exists, the plugin content is not visually altered beyond background/text, and a widget with its own CSS is unchanged.

### 6.2 One chart action surface

- Remove the `.chart-toolbar` row and the "Copy full data" button inside the data-table disclosure.
- Add a `.chart-actions` region inside the `<figcaption>`, right-aligned with the title block. It contains one Copy button (copies the full TSV, including headers, for all rows) and one Copy spec button.
- Reveal on `:hover` and `:focus-within`, with `opacity`/`visibility` matching the existing `.message-actions--user` pattern. Keep both buttons visible under `@media (hover: none)` and at `max-width: 720px`.
- Replace the text labels with icon buttons (`Copy`, `FileJson` from `@lucide/svelte`), each with `aria-label` and `title`; keep a visible text label on narrow widths only if the icons test poorly.
- Apply a 32px control height in the caption; keep a 44px touch target via a `(pointer: coarse)` media query.
- Error and incomplete cards keep "Copy spec" and "Dismiss"; use the same icon treatment but do not hide them behind hover because they are recovery actions.
- Keep the data-table row-count hint; remove its copy button. The table disclosure stays a data view, not a second action surface.

Gate: exactly one Copy control and one Copy-spec control per rendered chart in the accessibility tree; keyboard focus reveals the row; clipboard content is the full data set (not the 200-row display subset).

### 6.3 Pattern-consistent legends and pie slices

- Extract a small `ChartSwatch.svelte` that renders a 14×10 inline `<svg>` with a `<pattern>` using the same 6px hatch, the same `(seriesIndex * 21 + 30) % 180` angle, and the same `chart-color-N` background and `chart-pattern-line` stroke as the plot.
- Use it for bar and area legends. Keep the line swatch for line and area series where the plot draws a line; use a dot for scatter.
- Add pattern fills to `PieChart`: define one `<pattern>` per slice, fill each slice with `url(#<uid>-hatch-<index>)`, and use the same swatch component in the pie legend. Keep the existing gap and hover/active behavior.
- The forced-colors block keeps collapsing patterns to system colors; patterns are a redundant channel, not the only one (labels and the data table remain).

Gate: the legend swatch for a hatched series contains a pattern element with the same angle and colors as the plot; a pie slice's fill references a pattern; no series is identifiable by color alone.

### 6.4 Validation timing

- Add `touched` state to `WidgetTextField`, set on `blur` and when the field's value changes after the first blur.
- Render the error and `aria-invalid` only when `touched` and the check fails. Keep `aria-describedby` wired when an error is rendered.
- Keep the check logic unchanged; do not add `pattern`, date, or cross-field validation in this milestone.
- If a surface-level `send_message` action is later introduced as a submit, it can mark all fields touched; the current catalog has no submit primitive, so this plan uses blur only.

Gate: a fresh required field shows no error and no `aria-invalid`; blur with an empty value shows the configured message; filling the field clears it.

### 6.5 Compact plugin chrome

- Remove the "PLUGIN WIDGET" kicker. The header becomes the plugin name plus a muted domain hint from `ui_meta.domain` when present, and the existing fullscreen control.
- Validate the domain for display with the same lowercase host rule used at discovery (`^[a-z0-9.-]{1,255}$`, no leading/trailing dot) and render it with `dir="ltr"`; never render a URL or a path.
- Apply `prefers_border === false` by adding a `plugin-widget--flush` class that removes the outer border, background, and horizontal padding while keeping the iframe and header spacing. The injected base style keeps an unstyled widget legible in that mode.
- Lower `DEFAULT_WIDGET_HEIGHT` from 320 to 240 and keep `MIN_WIDGET_HEIGHT` at 120. A widget that sends `ui/notifications/size-changed` still governs the height; a widget that does not no longer reserves a large empty block.
- Keep the `Live` badge for now; M006 removes the live mount that makes it meaningful.
- Do not add a reload or overflow menu here; reload is a lifecycle action in M006.

Gate: a `prefers_border: false` fixture has no host border/background; the domain appears exactly as declared or not at all; a two-line widget at the default height has no large empty area; the header has one line of text plus one control.

### 6.6 Dialog-correct fullscreen

- Keep the CSS overlay but make it behave as a modal dialog:
  - While fullscreen, set `inert` on the application shell that contains the sidebar, header, message list, and composer, and set `overflow: hidden` on `document.body`. Restore both on exit, unmount, and teardown.
  - Add a window-level `keydown` listener in the capture phase for `Escape` while fullscreen. The iframe cannot forward the key; the visible minimize control and this listener are the two exits.
  - On entry, focus the container; on exit, restore focus to the fullscreen button. Trap `Tab` among the host chrome (container, size/close controls, iframe element) with a simple first/last cycle. Focus inside the iframe is controlled by the widget and cannot be trapped by the host; document that limit.
  - Add `aria-labelledby` pointing at the widget name element, or keep `aria-label` with the same string; do not set both to different values.
- Ensure the overlay's `z-index` remains above the composer and below the app's dialogs (60 today; dialogs are 70+), and that a tool-consent dialog opened from the widget is usable while fullscreen.

Gate: background is inert; body does not scroll; Escape exits; Tab cycles the host chrome; focus returns to the fullscreen button; axe reports no serious or critical finding in the dialog.

### 6.7 Conflict-preserving surface updates

- On `surface.dataModel` change, compute the incoming model and attempt a merge instead of replacing `model`:
  - For each path the owner edited, compare the incoming value with the local value. If they differ, keep the local value and record the incoming value in `pending` with a count.
  - Apply every non-conflicting path normally.
  - If a path was removed by the answer, treat it as a conflict and keep the local value until the owner chooses.
- Replace the passive "Updated by the answer." note with a conflict bar: "The answer updated N field(s) you edited." with two buttons, "Keep mine" (drop `pending`) and "Use the answer" (apply `pending`, clear `editedPaths` for those paths).
- Do not write the model update back to the server; the surface is local.
- If the answer updates again while a conflict is pending, merge the new non-conflicting paths and keep the unresolved pending set; do not stack duplicate bars.

Gate: typing into a bound field then updating the surface preserves the typed value and shows the bar; "Use the answer" applies the new value; "Keep mine" leaves it and dismisses; a second update does not silently overwrite either choice.

### 6.8 Native table formatting and lazy full table

- Detect a numeric column when every non-null cell in the first 50 rows is a JSON number (do not coerce strings such as `"007"`). Format numeric cells with `Intl.NumberFormat(locale, { maximumFractionDigits: 2 })`; right-align numeric columns and use `font-variant-numeric: tabular-nums`.
- Keep strings, booleans, and nulls as today. Do not infer currency or percent from column names.
- Bind the `<details>` open state. Render the full table only after the first open; keep it mounted afterward to avoid churn. The closed state renders only the 200-row inline table.
- Keep the `role="region"` scroll container, caption, and keyboard focus behavior.

Gate: `72000` renders as `72,000` and is right-aligned; an identifier column stays left-aligned and unchanged; a 2,000-row table has one table in the DOM while closed and a second only after opening; no row is lost.

## 7. Ordered work packages

Each package is independently verifiable and leaves the app shippable.

### Work package A — legible widget document

Changes: 6.1 plus an unstyled fixture widget.

Evidence: injected style present; light/dark screenshots of the fixture at 1280px and 390px; computed contrast; a widget with its own CSS unchanged; inner CSP still blocks the fixture's hostile fetch.

### Work package B — chart action and encoding

Changes: 6.2, 6.3.

Evidence: one copy control per chart; hover/focus/touch behavior; TSV content; legend pattern; pie pattern; screenshots with two series and a pie; axe clean.

### Work package C — form, chrome, and fullscreen

Changes: 6.4, 6.5, 6.6.

Evidence: no premature error; `prefers_border` fixture; domain fixture; default height; fullscreen inert/scroll/Escape/Tab/focus-restore; consent dialog usable over the overlay; axe clean.

### Work package D — surface and table

Changes: 6.7, 6.8.

Evidence: conflict keep/apply; second update; numeric formatting; closed/open table row counts; a 2,000-row table opens without a long main-thread stall.

### Work package E — documentation and regression

Changes: docs in section 12; regenerate the UI screenshots used for evidence (new files, not edits to closed closure records); run the full gates.

Evidence: `git diff --check`; the standard command set in section 11; a short manual pass over the three existing live conversations in light and dark.

## 8. Failure, cancellation, and concurrency semantics

- Base-style injection is best-effort. A plugin CSP that blocks inline styles, a malformed host payload, or an older host leaves the widget unchanged; it is never an error card.
- A theme change while a widget is mounted updates the host context only; the base style is not re-issued. Widgets that ignore theme remain at their creation theme until remount.
- Clipboard denial shows the existing clipboard error toast; the chart still renders.
- A chart that fails to parse shows the recovery card with Copy spec/Dismiss; the new action row is absent because there is no data.
- A conflict is per surface and per field. A deleted surface discards pending conflicts. A surface remount (message key change) resets local edits; that is existing behavior and is not changed here.
- Fullscreen exit on unmount (message replaced, navigation, teardown) restores `inert`, scroll, and focus in the same tick; a missing shell element is tolerated.
- Table formatting is presentation-only; copying and export still use the raw spec.
- No new network request, timer, or background task is introduced.

## 9. Compatibility and migration

- No database migration, export-format change, event/part change, route change, or provider-context change.
- The sandbox payload extension is optional and same-version: server and proxy ship together, and the page is `no-store`. A missing `theme`/`colors` falls back without failing.
- `prefers_border` changes only the host chrome; stored parts are unchanged.
- The default widget height is a layout default; a widget that reports its size is unaffected.
- The chart action markup and CSS are internal; no stable selector is promised.
- No CSP change. The inner document already allows inline styles; the injected style is subject to the widget's own `style-src` if it ships a stricter meta.

## 10. Required tests

Focused:

- Sandbox: resource-ready with/without theme/colors; malformed color; injected style position after the CSP meta; plugin CSS override; blocked inline style leaves the widget rendered.
- Chart actions: one copy control; hover/focus reveal; `(hover: none)` visibility; clipboard TSV includes all rows; error card keeps recovery actions.
- Encoding: legend swatch pattern attributes; pie slice fill; forced-colors fallback; no color-only series identification in the accessibility tree.
- Validation: initial render clean; blur error; `aria-invalid`; clear on input.
- Chrome: domain validation and rendering; `prefers_border` class; default height; no kicker.
- Fullscreen: inert background; body scroll lock; Escape; Tab cycle; focus restore; consent dialog above the overlay.
- Conflict: keep/apply; multiple paths; removed path; second update.
- Table: numeric detection; formatting; alignment; one table closed; full table after open; 2,000 rows.

Broad:

- Rust: unchanged suite; sandbox unit tests for the payload parsing and style injection.
- Web: `svelte-check`, Vitest, build.
- Playwright: the existing chart/native/plugin specs plus the new assertions, light and dark, 1280px and 390px, axe with no serious/critical findings.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
EGGUI_E2E_PORT=4177 npm --prefix web run test:e2e
```

Run a single spec from `web/` with `npx playwright test e2e/<spec>.ts --reporter=line`. Rebuild `web/dist` before a live-server check; the Rust server serves the built bundle.

## 12. Documentation updates

- `architecture/in-chat-ui.md`: the base-style contract and its limits (§3.2/§3.3), the single chart action surface (§3.4), pattern legends and pie patterns (§4.3/§4.4), validation timing and surface conflicts (§5.3/§5.4), chrome and `prefers_border` (§7), fullscreen dialog behavior (§7.3), and table formatting (§5.2).
- `architecture/supported-features.md`: one sentence that an unstyled plugin widget is readable in both themes.
- New closure evidence at implementation: light/dark/mobile screenshots, contrast results, axe output, and the test counts. Do not edit the closed M001–M004 closure records or their screenshots.

## 13. Acceptance criteria

The owner can open an unstyled fixture widget in light and dark and read it without zooming or selecting text. A chart shows one copy control and one copy-spec control, reachable by mouse, keyboard, and touch; the legend and any pie slice use the same pattern channel as the plot. A native form opens without an error; the error appears after blur. A plugin widget shows its name and declared domain, honors `prefers_border`, and does not reserve 320px for two lines. Fullscreen darkens and freezes the app behind it, traps host focus, exits on Escape, and restores focus. A model update cannot replace a value the owner typed without an explicit choice. A native table prints `72,000`, right-aligned, and builds its full view only when asked.

No schema, event, part, route, CSP, provider message, or export changes. The existing chart, native-widget, plugin, memory, and incognito regressions stay green.

## 14. Stop conditions

- The injected style needs a `body` or `*` selector to be legible, or it changes plugin layout beyond background/text; stop and narrow the style rather than reset the document.
- Making fullscreen dialog-correct requires touching the iframe's cross-origin document, or `inert` cannot be applied without breaking iframe keyboard input; stop and record the limit.
- The conflict merge cannot distinguish an owner-edited path from a model-updated path without changing the catalog or the A2UI wire format; stop and scope conflict handling to fields with explicit bindings.
- A pattern legend or pie pattern requires a change to the chart schema, CSP, or export; stop.
- Any package needs a new dependency, a schema change, or a provider-context change; stop and split it into a later milestone.

## 15. Closure evidence required

`plans/closure/ui/005-status.md` with: the exact commit; a requirements-to-evidence matrix for 6.1–6.8; light/dark/mobile screenshots of an unstyled widget, a two-series chart, a pie, a form, and a 2,000-row table; contrast and axe results; the full command set and counts; a note on what remains untested (Firefox/Safari if not run). Recommendation `closed` requires the theme-legibility, duplicate-control, pattern, conflict, and fullscreen gates.

## 16. Handoff notes

This is a presentation pass; do not fold M006's lifecycle work into it. The two plans touch the same components, so sequence M005 first and keep the diff narrow. If the owner wants only the dark-mode fix immediately, package A is independently shippable and does not require B–E.

The most likely regression is the injected style being blocked or over-specific. Test it with a plugin that sets its own `html`/`body` rules and with the hostile fixture before changing anything else.
