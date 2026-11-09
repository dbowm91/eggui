# In-chat UI M005 Closure — Widget surface polish

Status: **closed with known limits** (2026-11-09)

Plan: [In-chat UI M005](../../implementation/ui/005-widget-surface-polish.md)

ADR: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md) authorizes the in-chat surface; [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) governs the CSP and accessible primitives. No new ADR was required for this milestone.

Roadmap: [in-chat UI roadmap](../../subsystems/in-chat-ui-roadmap.md)

Implementation state: committed at `859fe47` (`feat(ui): in-chat widget surface polish, host lifecycle, and data feedback`) on `feat/in-chat-ui-m005-m007`. The documentation and Playwright coverage referenced here are uncommitted working-tree changes at closure; no commit or merge was performed for this documentation pass.

Baseline: In-chat UI M001–M004 closed with known limits; schema 14; export format 5 when widget data exists; plan baseline `f068987` on `main` (2026-11-09).

## Scope

M005 is a presentation and interaction pass over the three already-shipped surfaces. It adds no capability, route, stored field, or provider message. Delivered:

- A host-injected `#eggui-base-style` in the sandbox document: `:root { color-scheme }` and `html { background; color }` built from validated `#rrggbb` theme colors, with a `prefers-color-scheme` fallback for a missing or malformed payload. Only the `html` selector is used; `body`, `*`, box-sizing, typography, line-height, and margins are never set.
- One chart action surface: one icon Copy and one icon Copy-spec control inside the `<figcaption>`, revealed on `:hover` and `:focus-within`, always visible under `(hover: none)` and at `max-width: 720px`, 32 px controls with a 44 px coarse-pointer target. The `.chart-toolbar` row and the in-table "Copy full data" button are removed; error cards keep visible Copy spec and Dismiss.
- `ChartSwatch.svelte` and pie hatch fills: a 14×10 inline SVG swatch sharing the plot's 6 px hatch, `(index * 21 + 30) % 180` angle, `chart-color-N` background, and `chart-pattern-line` stroke; every pie slice gets its own pattern; forced-colors still collapses patterns to system colors.
- Touched-state validation in `WidgetTextField`: no error and no `aria-invalid` before the first blur; the configured message and `aria-describedby` appear after a failing blur; a later edit re-checks.
- Compact plugin chrome: no "PLUGIN WIDGET" kicker; a validated `ui_meta.domain` rendered with `dir="ltr"`; `prefers_border: false` adds `.plugin-widget--flush`; `DEFAULT_WIDGET_HEIGHT` is 240 with `MIN_WIDGET_HEIGHT` 120.
- Dialog-correct fullscreen: background siblings inert, body scroll lock, capture-phase Escape, a Tab cycle across host chrome, focus restore, and `aria-labelledby` on the widget name.
- Conflict-preserving surface updates: a `pending` map, a conflict bar with "Keep mine" and "Use the answer", removed paths treated as conflicts, and later updates merged without stacking bars.
- Native table formatting (`Intl.NumberFormat` with at most two fraction digits over a 50-row numeric sample, right alignment, `tabular-nums`) and a full table that is built only on first open and stays mounted.
- Architecture and operations documentation, plus the Playwright coverage in `web/e2e/ui-milestones.spec.ts`.

**Material divergences:**

- **Fullscreen `inert` is applied to siblings, never to an ancestor.** The plan said to set `inert` on the application shell. `inert` is inherited, so inerting the shell that contains the widget would freeze the widget too. `PluginWidget.applyFullscreenBackground` walks from the widget container up to `.app-shell` and marks each non-ancestor sibling at every level, then restores exactly those elements on exit. The browser test asserts that no ancestor of the fullscreen widget carries `inert` while the sidebar and topbar do.
- **Escape during a host dialog also exits fullscreen.** The capture-phase window listener does not defer to an open dialog. A tool-consent dialog lives outside `.app-shell`, so it stays visible and usable above the overlay as the plan required, but pressing Escape while it is open closes fullscreen and leaves the dialog open instead of dismissing only the dialog.
- **Browser evidence is Chromium only.** The plan allowed one Firefox/Safari attempt for the injected base style and fullscreen `inert`; none was run.

**No cross-cutting contract changed.** No schema migration, export-format bump, event or part change, route addition, CSP change, or provider-context change was made. `ui/update-model-context` remains rejected pending a new ADR.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| 6.1 Base style and theme: validated `#rrggbb` colors, `prefers-color-scheme` fallback, `html`-only, injected after the CSP meta and before plugin content | `baseStyle`/`injectHead` in `crates/eggui-server/assets/sandbox.js`; `sandboxTheme` in `web/src/lib/plugin-bridge.ts`; `base_style_uses_validated_colors_and_follows_the_csp_meta`, `base_style_falls_back_to_system_colors_for_malformed_payloads`. Browser test "unstyled plugin widget is legible in light and dark" asserts exactly one `#eggui-base-style`, the computed `html` colors, and a contrast ratio of at least 4.5:1 in both themes |
| 6.2 One chart action surface: one Copy and one Copy-spec control, hover/focus reveal, always visible on touch and narrow widths, full TSV, recovery actions kept | `chart-actions` in `web/src/lib/components/chat/ChartView.svelte` and `web/src/app.css`; `chart-view.test.ts` "renders exactly one copy and one copy-spec control per chart", "copies the full TSV with headers and every row, not the display subset", "copies the raw spec from the same action surface", "keeps error recovery actions visible and never offers copy-data there", "reveals chart actions on hover and focus and always on touch or narrow screens". Browser test "a rendered chart has one copy action and pattern-consistent encodings" asserts exactly two copy controls per chart and no "Copy full data" |
| 6.3 Pattern-consistent legends and pie slices: shared hatch angle and colors, per-slice pie patterns, forced-colors fallback | `web/src/lib/components/chat/ChartSwatch.svelte`; `PieChart` hatch fills; `chart-view.test.ts` series-encoding block ("gives a bar legend the same hatch angle and colors as the plot", "keeps line and dot swatches for line and scatter and hatches areas", "fills every pie slice and pie legend from its own hatch pattern", "collapses patterns to system colors under forced colors"). The browser test compares legend and plot `patternTransform` values and resolves a pie slice `fill` to its own `hatch-N` pattern |
| 6.4 Validation timing: no error before interaction, error and `aria-invalid` after blur, clears on input | `touched`/`shownError` in `web/src/lib/components/widgets/WidgetTextField.svelte`; `widget-surface.test.ts` "supports the input form, labels and validation association" covers a clean first paint, the message and `aria-invalid` after blur, the clear on input, and the later re-check. Browser test "required native text fields show errors only after interaction" |
| 6.5 Compact plugin chrome: no kicker, validated domain, `prefers_border`, 240 px default height | `PluginWidget.svelte` domain validation and flush class; `DEFAULT_WIDGET_HEIGHT = 240`, `MIN_WIDGET_HEIGHT = 120` in `web/src/lib/plugins.ts`; `plugin-widget.test.ts` chrome block ("validates the declared domain with the discovery host rule", "shows the plugin name and a validated domain without the kicker", "drops an invalid domain instead of rendering a URL or path", "applies flush chrome when prefers_border is false", "uses the compact default height and keeps the minimum", "does not render the former Live badge"). Browser test asserts the flush class, a `0px` border, and the exact declared domain |
| 6.6 Dialog-correct fullscreen: inert background, scroll lock, Escape, Tab cycle, focus restore, accessible name, consent dialog usable | `applyFullscreenBackground`/`restoreFullscreenBackground`, `handleKeydown`, the window capture listener, and `aria-labelledby` in `PluginWidget.svelte`; `plugin-widget.test.ts` "inerts the background, locks body scroll, traps Tab, and restores on exit" and "restores inert state and scroll lock on unmount". Browser test "fullscreen makes the background inert, locks scroll, exits on Escape, and restores focus" checks the ancestor chain, sidebar/topbar inert, `body` overflow, focus, and focus restore |
| 6.7 Conflict-preserving surface updates: keep/apply, multiple paths, removed path, later update without stacking | `pending` map and conflict bar in `web/src/lib/components/widgets/WidgetSurfaceView.svelte`; `widget-surface.test.ts` "keeps an edited value and reports the conflict when the answer updates it", "counts every edited field the answer changed and keeps them all on request", "applies the answer value and clears the edited path when the owner chooses it", "keeps the local value and dismisses the bar when the owner chooses it", "treats a path removed by the answer as a conflict and applies the removal on request", "merges a later answer update without overwriting the pending edit or stacking bars" |
| 6.8 Native table formatting and lazy full table: numeric-only detection over 50 rows, formatting, alignment, one table closed, full table after open | `WidgetTable.svelte` (`INLINE_ROW_LIMIT = 200`, `NUMERIC_SAMPLE_ROWS = 50`, `Intl.NumberFormat`); `widget-table.test.ts` all seven tests (numeric-only formatting and alignment, no string coercion, the 50-row rule, 2,000 rows after opening, the table stays mounted, region/caption/focus retained); `widget-surface.test.ts` "caps inline table rows at 200 and mounts the full table only after opening" |

## Verification

One gate run covered all three M005–M007 records. Run on the working tree at closure:

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  319 passed (eggui-core 11, eggui-integrations 25, eggui-server 221,
  eggui-store 62); 0 failed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  33 files, 399 tests passed

npm --prefix web run build
  passed; main JS 1,395.93 kB / 425.91 kB gzip, app-bridge 240.41 kB /
  62.35 kB gzip, CSS 126.77 kB / 22.91 kB gzip

cd web && EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
  48 tests: 48 passed in 1.6 minutes
  aaa-setup 1/1, foundation 27/27, memory 3/3, plugins 3/3,
  ui-milestones 14/14 (M005 5/5, M006 5/5, M007 4/4)
```

The first closure run failed one assertion outside these plans: `foundation.spec.ts` asserted the literal `19 models found` while the e2e mock provider now serves 25 models after the six fixtures this coverage line added. The assertion now derives the count from the fixture's `/v1/models` response, so a future fixture cannot break it, and the rerun above is clean.

## Browser evidence

Screenshots are under `plans/closure/ui/005/screenshots`, regenerated by the run above at 1280×720 (Playwright Desktop Chrome) unless noted:

- `unstyled-widget-light.png` and `unstyled-widget-dark.png` (918×483 element shots) — the unstyled fixture widget painted only by the host base style in both themes.
- `chart-encoding-light.png` (1280×720) — a two-series bar and a pie with pattern legends and pie slice fills.
- `widget-form-before-blur.png` (1280×720) and `widget-form-after-blur.png` (918×559) — the required field clean before blur and showing its message after.
- `widget-chrome-flush.png` (918×241) — `prefers_border: false` chrome with the declared domain.
- `widget-fullscreen.png` (1280×720) — the fullscreen overlay with the app shell inert behind it.

No 390 px mobile screenshot and no 2,000-row table screenshot were captured for this record.

## Focused test summary

The passing suites include the base-style payload validation and injection order (through the sandbox asset under Node), the single copy surface and full TSV, legend and pie patterns and the forced-colors fallback, touched validation, domain validation and flush chrome, fullscreen inert/scroll/Escape/Tab/focus, the conflict cases, and numeric table formatting with lazy full-table mounting. No separate filtered Rust run was performed for this record.

## Known limits

- **Chromium only.** The plan's optional Firefox/Safari attempt for the base style and fullscreen `inert` was not run. Fullscreen behavior depends on `inert` support in the host browser.
- **No mobile or 2,000-row-table screenshot.** The plan's §15 screenshot set is only partly captured: light and dark unstyled-widget shots, the chart and pie, the form, chrome, and fullscreen exist; a 390 px view and a 2,000-row table view do not. The table split is component-tested (2,000 rows after open, one table while closed).
- **No fixture with its own CSS.** The "plugin CSS still wins" property is enforced by the selector design (`html` only, no `body`/`*`/layout properties) and asserted by the unit test, but no browser test renders a styled widget alongside the injected style.
- **Axe was not run on the fullscreen dialog or the new chart action surface.** The existing plugin-widget axe scan in `plugins.spec.ts` passed and covers the ordinary widget card; the fullscreen test asserts focus, inert, scroll lock, Escape, and heading/`aria-labelledby` behavior rather than an accessibility scan.
- **Escape during an open dialog also exits fullscreen.** The dialog remains usable and open; only the fullscreen state changes.
- **The focus trap covers host chrome only.** Focus inside the cross-origin widget document is the widget's responsibility, as the plan allowed.
- Chromium-only evidence, the missing mobile and 2,000-row screenshots, the absent styled-widget fixture, and the missing axe scan on the new surfaces remain the outstanding limits.
- **No live-provider manual pass was recorded for M005.** The plan's short manual pass over the three existing live conversations in light and dark was not performed for this record; the fixture browser path is covered.
- Windows remains unsupported and unclaimed.

## Recommendation

**Closed with known limits.** The theme-legibility, single-copy-control, pattern-encoding, conflict-preservation, validation-timing, chrome, table, and fullscreen gates all have unit/component and Chromium browser evidence, and the plan's required recommendation gates are met. The sibling-only `inert` strategy and the Escape-dialog interaction are recorded divergences forced by `inert` inheritance and the browser's focus model. Chromium-only evidence, the missing mobile and 2,000-row screenshots, the absent styled-widget fixture, and the missing axe scan on the new surfaces remain the outstanding limits.
