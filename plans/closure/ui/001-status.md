# In-chat UI M001 Closure — Chart surface

Status: **closed with known limits** (2026-11-08)

Plan: [In-chat UI M001](../../implementation/ui/001-chart-surface.md)

ADR: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md)

Roadmap: [in-chat UI roadmap](../../subsystems/in-chat-ui-roadmap.md)

Implementation state: uncommitted `feat/in-chat-ui-m001-m004` working tree at closure; no commit or merge was performed for this documentation pass.

Baseline: schema 11 and export format 3 before the line; schema 14 at closure.

## Scope

M001 made a model-authored chart a first-class, safe part of an ordinary answer. Delivered:

- A versioned `chart` fence (`version: 1`) with `bar`, `line`, `area`, `scatter`, `pie`, and `donut`.
- A segment-based message renderer that separates Markdown text from chart segments and memoizes by `(message_id, kind, fence_index, sha256(raw))`; a chart is not re-instantiated when a text delta leaves its fence unchanged.
- Native hand-written SVG chart components (`ChartView`, `CartesianChart`, `BarChart`, `LineChart`, `AreaChart`, `ScatterChart`, `PieChart`), a fixed-height `ChartSkeleton` while a fence is open, and a bounded error card that leaves the surrounding answer readable.
- A per-conversation `model_ui` flag (default on) in migration `0012_conversation_model_ui.sql`, the conversation summary/detail/PATCH API, export/import, and the context panel.
- One server-owned system prompt fragment, sent only when `model_ui` is on, after conversation instructions and before branch messages.
- Provider-context summarization and FTS stripping for chart fences.
- A `<details>` data table (first 200 rows), full TSV copy, spec copy, `figure`/`figcaption`, `role="img"` summary, keyboard point navigation, reduced-motion and forced-colors handling.

**Material divergence:** the renderer is hand-written SVG, not LayerChart. LayerChart relies on inline style attributes, which `style-src 'self'` blocks; the plan explicitly allowed the hand-written SVG fallback. Chart-specific code is approximately 21 KiB gzipped inside the main bundle; there is no separate chart chunk.

M001 added no generation event, message part, provider transport, run-state, or attachment change. The only schema change is the additive `model_ui` column.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| `model_ui` migration, default on, summary/detail/PATCH | `crates/eggui-store/migrations/0012_conversation_model_ui.sql`; `SCHEMA_VERSION = 14`; `schema_eleven_adds_default_on_model_ui_without_touching_existing_rows`, `conversation_model_ui_patch_preserves_instructions_and_web_search` in `crates/eggui-store/src/lib.rs` |
| Flag survives export/import; older bundles default on | `model_ui_round_trips_through_export_and_older_bundles_default_on`; `ConversationSummary`/`PortableConversation` use serde defaults |
| Closed chart-spec parser and six types | `web/src/lib/chart-spec.ts`; `chart-spec.test.ts` parser cases (title, unknown/reserved type, rows, series, 64 KiB, duplicate keys, NaN/Infinity, HTML-like strings, negatives, single row, pie limits, time axes) |
| Strict caps (64 KiB, 2,000 rows, 1–8 series, 4 charts/message) | `MAX_CHART_BYTES`, `MAX_CHART_ROWS`, `MAX_CHART_SEGMENTS` in `chart-spec.ts`; `MAX_SCATTER_POINTS`; `message-body.test.ts` fifth-segment case |
| Segment renderer and memoization | `web/src/lib/markdown-segments.ts`, `MessageBody.svelte`; `markdown-segments.test.ts` (start/end/two fences/unclosed/CRLF/four-backtick), `message-body.test.ts` (prose order, no JSON leak, no remount on unchanged fence, skeleton, four-segment cap) |
| Native SVG rendering, empty/error states, themes | `ChartView.svelte` and the six chart components; `chart-view.test.ts` (pie 12 + Other, stacked bars, legend toggle, single row, horizontal/all-negative/all-zero, no data, 2,000 points, HTML-like title, tooltip, malformed spec, keyboard live region) |
| Data table, TSV, spec copy | `chart-spec.test.ts` table/TSV/summary cases; `markdown-segments.test.ts` copy cases |
| Prompt fragment is separate and flag-gated | `model_ui_system_prompt` in `crates/eggui-server/src/main.rs`; `model_ui_prompt_fragment_is_separate_stable_and_gated_by_the_flag` |
| Provider summary keeps the latest spec up to 8 KiB and summarizes older/oversized/malformed fences | `rewrite_widget_fences`/`chart_fence_summary`; `provider_content_summarizes_older_chart_fences_and_keeps_the_latest`, `provider_content_summarizes_oversized_latest_and_malformed_chart_fences` |
| FTS strips chart JSON but keeps the title summary | `strip_widget_fences` and the `strip_widget_fences` SQLite scalar function; `search_index_strips_chart_json_but_keeps_titles_and_code_fences` |
| CSP unchanged; no inline style or script exception | App CSP is `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'`; the chart Playwright test asserts zero CSP console errors |
| Accessibility | Chart Playwright test asserts `figure`, accessible plot label, table headers/rows and runs axe; `chart-view.test.ts` covers keyboard navigation, reduced-motion/forced-colors behavior at the component level |
| Run truthfulness and branch behavior | A chart is text; no run/event/branch state changes. Existing chat, branch, export and search suites remain green. |
| Incognito is unchanged | At closure, the ephemeral incognito workspace kept the Markdown-only renderer and no chart surface was added there. Superseded 2026-11-08: ADR-0011 removed that workspace, and charts render in every chat. |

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
  "model-authored charts render natively with a table, toggle, and safe failure"
```

The Playwright run started the mock provider on 4174, the widget sandbox on 4175, and the fixture plugin on 4176. The chart spec asserted the chart title, SVG, accessible label, data table, the `model_ui` toggle round-trip, the fragment appearing only when the flag is on, a malformed chart failing only its segment, a 390px viewport without page overflow, dark mode, zero CSP console errors, and axe with no critical or serious findings at desktop light and dark.

## Browser evidence

Screenshots are committed under `plans/closure/ui/001/screenshots`:

- `chart-desktop-light.png` (1280×720) — rendered bar chart, data table, light theme.
- `chart-desktop-dark.png` (1440×1000) — the same conversation after reload in dark theme.
- `chart-mobile-light.png` (390×844) — mobile width with no page overflow.

These are test-generated evidence for this closure; they do not replace the missing real-provider smoke.

## Focused test summary

The passing workspace and web suites include the parser limits, segment splitting and memoization, all six chart renderers, table/TSV/spec copy, the prompt-fragment gate, provider summary/retention, FTS stripping, migration 11→12, PATCH preservation, and export/import defaults. The browser suite covers the full user path, CSP, and axe. No separate filtered Rust run was performed for this record.

## Known limits

- **Real-provider smoke passed (2026-11-08).** The live `muse-spark-1.3-contributor` run `c6e8f10c-f118-4f75-80e5-0c678206a7a7` on conversation `df64aa3c-a469-48d7-b505-f87002dbbaf8` completed and produced a valid `bar` chart fence with four inline rows, a title, x key, and one series. The provider key stayed server-side; no key was copied. The fixture provider remains the automated path.
- Browser evidence is Chromium only. No Firefox or Safari run was performed.
- Axe scans ran at desktop light and dark; the 390px view was checked visually and for horizontal overflow, not with axe.
- At closure, the ephemeral incognito workspace kept the Markdown-only renderer, so chart fences were not rendered there. Superseded 2026-11-08: ADR-0011 removed that workspace, and charts render in every chat.
- The hand-written SVG renderer is a deliberate replacement for LayerChart; advanced chart types (heatmap, treemap, sankey, graph, geo, 3d) remain unsupported and reserved.
- The chart renderer does not add a separate lazy chunk; chart code contributes to the main bundle.

## Recommendation

**Closed with known limits.** The chart fence, parser, renderer, table alternative, prompt gate, provider summary, FTS behavior, CSP, accessibility, responsive evidence, and real-provider model-compliance smoke meet the plan. The hand-written SVG substitution is the plan's permitted fallback and is recorded as a material divergence. Firefox/Safari and the 390px axe scan remain the evidence gaps.
