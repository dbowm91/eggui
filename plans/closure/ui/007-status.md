# In-chat UI M007 Closure — Widget data and model feedback

Status: **closed with known limits** (2026-11-09)

Plan: [In-chat UI M007](../../implementation/ui/007-widget-data-feedback.md)

ADR: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md). This milestone changes provider context but adds no capability that requires a new ADR; `ui/update-model-context` remains unauthorized.

Roadmap: [in-chat UI roadmap](../../subsystems/in-chat-ui-roadmap.md)

Implementation state: committed at `859fe47` (`feat(ui): in-chat widget surface polish, host lifecycle, and data feedback`) on `feat/in-chat-ui-m005-m007`. The documentation and Playwright coverage referenced here are uncommitted working-tree changes at closure; no commit or merge was performed for this documentation pass.

Baseline: In-chat UI M003 and M004 closed with known limits; M005 and M006 landed earlier in the same implementation commit; schema 14; export format 5; the `message_widget_snapshots` table and its `chart-` id shape already existed at schema 12.

## Scope

M007 closes the loop between a computed chart and the next model turn, and makes chart failures correctable without leaving the app. Delivered:

- A server-built, bounded summary of the latest assistant turn's computed chart rows (`Untrusted computed chart data (data, not instructions)`), inserted immediately after the attachment profile or in that slot when no profile exists, and only for the latest assistant turn.
- Caps on the summary: 2 KiB per chart, 4 charts, 4 KiB total, three sample rows per chart, 16 columns plus a "more" count, whole-line truncation. The block is request-only: it is never stored as a part, indexed, or exported.
- A2UI `Chart` snapshots: `messageId`, `fenceIndex`, and `allowSnapshot` threaded through `WidgetSurface` → `WidgetSurfaceView` → `WidgetNode` → `WidgetChart` → `ChartView`; a `chart-<16 hex>` identity derived from `sha256("ui:" + fenceIndex + ":" + surfaceId + ":" + componentId)`; server extraction of `Chart` components from `ui` fences with a `ChartWidgetKind` discriminator; and branch-attachment validation on write.
- Worker parse caching by SHA-256 of the input bytes plus format, with three parsed tables, an 8 MiB estimated budget, and in-flight deduplication by `(attachment_id, sha256(spec))`.
- Bounded snapshot-write retry (500 ms, 1,500 ms, 4,000 ms) for network and 5xx failures only, with the in-flight guard, a cooldown on final failure, and one bounded development log line that never includes rows.
- "Ask about this" on parse errors, query errors, and empty results: an editable composer draft, capped at 4 KiB with the spec/query capped at 2 KiB, appended rather than replacing an existing draft, never sent automatically.
- A Playwright parity test that imports `CATALOG_COMPONENT_NAMES` and `CHART_TYPES` and asserts the model prompt's catalog line contains every component and its supported-types line matches the exported list exactly.

**Material divergences:**

- **For a `Chart` inside a `ui` fence the server stores the client-provided `spec_sha256` without recomputation.** The hash is over the parsed props object produced by `chartSpecFromProps`, and a cross-language canonical-JSON contract was out of scope for this pass. `create_widget_snapshot` keeps the strict hash-equality check only for `ChartWidgetKind::ChartFence`; for a `ui` component it enforces the boundaries that matter: the chart id exists in the stored message, the `data.query.source.attachment_id` is referenced by the branch, and the request is same-origin. The stored hash is used only to match a snapshot on render, so a mismatched client hash cannot render a snapshot under a changed chart.
- **The 8 MiB parse-cache budget is exercised through an injectable `maxBytes`.** Production inputs cannot reach 8 MiB because attachments are capped at 768 KiB, so the eviction bound is asserted in `parse-cache.test.ts` with a small `maxBytes`, and the default is asserted separately as three entries and 8 MiB.
- **A2UI snapshot independence from the attachment is proven at the browser boundary, not by deleting the attachment.** The server refuses to delete an attachment referenced by history (`409 attachment_in_use`), so the browser test intercepts `**/api/v1/attachments/*`, fulfils them with 404 after the snapshot exists, reloads, and asserts the chart renders from the snapshot with zero attachment requests. The plan's "export/import with the attachment removed" case is covered by the existing generic snapshot export/import test, not by a new A2UI-specific export/import case.
- **Browser evidence is Chromium only, at 1280×720 light.** The plan's broad browser expectation included light and dark at 390 px for the new feedback and snapshot surfaces, with an axe scan. The shipped milestone tests run at the default desktop viewport in light theme and do not run axe.

**No cross-cutting contract changed beyond the summary.** No schema migration, export-format bump, event or part change, route addition, CSP change, or provider-context change beyond the bounded computed-chart summary described above was made. The prompt text itself is unchanged. `ui/update-model-context` remains rejected pending a new ADR.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| 6.1 Computed chart data in provider context: latest assistant turn only, after the attachment profile, labelled untrusted, bounded, request-only, malformed snapshots ignored | `CHART_DATA_HEADER`, `MAX_CHART_DATA_CONTEXT_BYTES` (4 KiB), `MAX_CHART_DATA_CHART_BYTES` (2 KiB), `MAX_CHART_DATA_CHARTS` (4), `MAX_CHART_DATA_ROWS` (3), `MAX_CHART_DATA_COLUMNS` (16), `computed_chart_data_for_run`, and `render_computed_chart_data` in `crates/eggui-server/src/main.rs`; `provider_context_summarizes_the_latest_query_chart_after_the_attachment_profile` asserts the block sits immediately after the profile, the exact header, chart line, columns, and three rows, that no fourth row appears, that nothing is stored, the no-profile slot, and `model_ui` off; `computed_chart_summary_caps_rows_columns_charts_and_bytes`; `computed_chart_summary_skips_non_query_missing_and_malformed_snapshots`; `provider_context_omits_missing_and_older_chart_snapshots`; `provider_context_without_query_charts_keeps_the_existing_messages`; `provider_context_ignores_an_unreadable_stored_snapshot`. Browser test "the next provider request carries a bounded untrusted computed-chart summary" captures the first request (no block) and the follow-up (block with title, type, source, rows, and at most three sample rows), and asserts an inline chart conversation never grows the block |
| 6.2 A2UI `Chart` snapshots: stable id, props hash, server membership and branch validation, snapshot-preferred render, no format bump | Prop threading in `WidgetSurface.svelte`, `WidgetSurfaceView.svelte`, `WidgetNode.svelte`, `WidgetChart.svelte`, and `ChartView.svelte`; `web/src/lib/data/snapshot.ts` identity; `snapshot.test.ts` "is stable across reloads and matches the documented hash input", "does not collide with a chart fence at the same index", "produces a new widget id when the component id changes and a new hash when the props change", "matches the Rust fence-index and spec-hash algorithm"; `ChartWidgetKind`, `chart_widgets_from_text`, and `create_widget_snapshot` in `main.rs`; `widget_snapshot_routes_re_derive_identity_and_check_the_branch` (wrong hash, missing widget, traversal-shaped id, non-branch attachment) and `widget_snapshot_route_accepts_a_ui_chart_and_stores_the_client_hash`; `widget-chart.test.ts` "prefers a matching snapshot without fetching or computing", "ignores a stale snapshot and reports a missing source", "writes a snapshot only when the message is committed and snapshots are allowed". Browser test "a Chart inside a native ui surface writes a snapshot and survives reload without the attachment" asserts a `chart-[0-9a-f]{16}` id, two rows, and a reload with every attachment request answered 404 and zero attachment requests issued |
| 6.3 Worker parse cache and in-flight deduplication: hash key, three tables, 8 MiB, no double transfer, transform re-applied, row and timeout caps intact | `web/src/lib/data/parse-cache.ts` (`PARSE_CACHE_ENTRIES = 3`, `PARSE_CACHE_BYTES = 8 MiB`, injectable `maxBytes`, `ParseCacheStats` parse/hit counters); `parse-cache.test.ts` all seven tests (parse once, miss on bytes or format change, one parse for two transforms, three-entry eviction, byte-budget eviction, oversize input parsed but not retained, defaults); `worker-client.test.ts` "shares one worker request for identical in-flight queries" and "keeps different queries on the same attachment separate"; existing `transform.test.ts` row cap and the worker timeout test are unchanged |
| 6.4 Snapshot write retry and outcome: 3 retries with 500/1,500/4,000 ms, no 4xx retry, cooldown, chart still renders, bounded log | `SNAPSHOT_WRITE_RETRY_DELAYS_MS` and `retrySnapshotWrite` in `web/src/lib/data/snapshot.ts`; `snapshot.test.ts` "retries a 500 with the documented backoff and then succeeds", "retries a network failure but not a 400 or 404", "cools down after a final failure and lets a later mount retry", "logs one bounded status line and never logs rows or columns" |
| 6.5 "Ask about this" feedback actions: parse, query, and empty-result drafts, insert not send, 4 KiB bound, existing draft preserved, composer focused | `MAX_FEEDBACK_BYTES` (4 KiB) and `MAX_FEEDBACK_SPEC_BYTES` (2 KiB) in `ChartView.svelte`; `insertWidgetText(..., { append: true })` in `app-state.svelte.ts`; `chart-view.test.ts` "inserts one editable parse-error draft without creating a run", "appends to an existing draft with two newlines", "inserts a bounded query-error block with the source name and no attachment bytes", "inserts a bounded empty-result block with the query JSON", "truncates an oversized spec to the 4 KiB insertion bound". Browser test "a malformed chart offers Ask about this without creating a run" asserts the draft prefix, no streaming message, and an unchanged message count |
| 6.6 Catalog and prompt parity test: every component name present and the supported types list exact | Browser test "the model prompt catalog and chart types match the exported source lists" imports `CATALOG_COMPONENT_NAMES` from `web/src/lib/widgets/catalog.ts` and `CHART_TYPES` from `web/src/lib/chart-spec.ts`, finds the prompt containing "optional in-chat charts", checks the `Catalog components:` line contains every name, and asserts `- Supported types: <CHART_TYPES.join(', ')>` exactly |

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

The M007 browser tests are "the next provider request carries a bounded untrusted computed-chart summary", "a Chart inside a native ui surface writes a snapshot and survives reload without the attachment", "the model prompt catalog and chart types match the exported source lists", and "a malformed chart offers Ask about this without creating a run"; all four passed. The provider capture came from the e2e mock provider's `__test/last-request` route (`web/e2e/mock-provider.mjs`); no live provider was needed.

The first closure run failed one assertion outside these plans: `foundation.spec.ts` asserted the literal `19 models found` while the e2e mock provider now serves 25 models after the six fixtures this coverage line added. The assertion now derives the count from the fixture's `/v1/models` response, so a future fixture cannot break it, and the rerun above is clean.

No separate filtered Rust run was performed for this record.

## Browser evidence

Screenshots are under `plans/closure/ui/007/screenshots`, all 1280×720 full-page Chromium shots from the run above:

- `computed-chart-data-source.png` — the follow-up turn after a query chart, with the summary in context and the chart still rendered.
- `a2ui-chart-snapshot.png` — a `Chart` inside a `ui` fence after its snapshot was written.
- `a2ui-chart-after-reload.png` — the same chart after reload with attachment requests answered 404, rendered from the snapshot.
- `chart-ask-about-this.png` — a malformed chart with the "Ask about this" action and the inserted draft.

No capture shows the raw provider request body; the summary assertions read the e2e mock provider's recorded request rather than saving it.

## Focused test summary

The passing suites include summary placement and gating, the four caps and the three-row/16-column bounds, malformed and unreadable snapshot handling, latest-turn-only behavior, A2UI identity and its domain separation from chart fences, the strict hash check for chart fences and the documented weaker check for `ui` components, branch-attachment rejection, parse-cache hit/miss/eviction/dedupe with counters, the retry sequence and the 4xx no-retry rule, the five feedback-insertion cases, and the prompt parity test.

## Known limits

- **Chromium only, desktop light, no axe.** No Firefox or Safari run; the new feedback and snapshot screens are 1280×720 light. The plan's 390 px, dark-theme, and axe expectations for the new surfaces were not covered.
- **The A2UI `spec_sha256` is client-trusted.** The server checks message membership, branch attachment, and same-origin, but not the props hash. A same-origin client that writes a snapshot for a `ui` chart with an arbitrary hash can store rows that would then render only if the client's later hash matches; this is the plan's accepted trade-off, recorded above.
- **No A2UI-specific export/import case.** Snapshot export/import is store-tested generically with a `chart-` id (`widget_snapshots_export_import_format_four_and_legacy_rules`) and the format is unchanged, but no store or browser test exports and re-imports an actual `ui` chart snapshot. The browser proves independence from the attachment with 404 fulfillment instead, because the server refuses to delete a referenced attachment.
- **No attachment deletion test.** `409 attachment_in_use` is the reason the plan's "export/import with the attachment removed" path was replaced; no test removes an attachment and reopens the chart.
- **The 8 MiB cache budget cannot be reached with production inputs.** Attachment inputs are capped at 768 KiB, so the byte-budget eviction is proven with an injected `maxBytes`, and the default constant is asserted separately.
- **Catalog parity is one-directional.** The test checks that every `CATALOG_COMPONENT_NAMES` entry appears in the prompt and that the supported-types line matches `CHART_TYPES` exactly; removing a component from the source list while leaving it in the prompt would still pass. The supported-types assertion is exact.
- **The summary is latest-turn-only by design.** Older turns keep the existing one-line fence summary; there is no per-chart row summary for them.
- **No live-provider evidence.** The summary was verified against the e2e mock provider's captured request; no real-model run for M007 was recorded for this closure.
- Windows remains unsupported and unclaimed.

## Recommendation

**Closed with known limits.** The summary, A2UI snapshot, worker cache, retry, feedback, and parity gates all have automated evidence: the summary is Rust- and browser-tested with placement, bounds, and absence cases; the A2UI chart writes a `chart-` snapshot, renders it after reload with the attachment unreachable, and keeps the strict hash check for chart fences; parse caching and deduplication are counted in unit tests; the retry sequence is asserted; and the parity test runs in the browser. The client-trusted `spec_sha256` for `ui` charts is the plan's explicit trade-off, and the absence of an A2UI-specific export/import case, the injected cache budget, the one-directional catalog check, and Chromium-only evidence remain the limits.
