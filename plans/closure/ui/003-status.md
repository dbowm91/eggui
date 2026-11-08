# In-chat UI M003 Closure — Tabular data and chart snapshots

Status: **closed with known limits** (2026-11-08)

Plan: [In-chat UI M003](../../implementation/ui/003-tabular-data-and-snapshots.md)

ADR: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md)

Roadmap: [in-chat UI roadmap](../../subsystems/in-chat-ui-roadmap.md)

Implementation state: uncommitted `feat/in-chat-ui-m001-m004` working tree at closure; no commit or merge was performed for this documentation pass.

Baseline: In-chat UI M001 closed; Attachments M001 closed; schema 12 after M001; schema 14 at closure; export format 3/4/5 conditional.

## Scope

M003 let the model chart a text-like attachment through a declarative query instead of model-written code. Delivered:

- A bounded tabular profile for `text/plain` attachments that look delimited or JSON (CSV/TSV chosen by extension and delimiter sniffing), plus `application/json` if the store ever emits it.
- A versioned `data.query` transform spec with `filter`, `derive`, `date_trunc`, `bin`, `group_by` + `aggregate`, `select`, `sort`, and `limit`.
- A pure-JS module worker (`web/src/workers/data-worker.ts`) using PapaParse for delimited text and `JSON.parse` for JSON, with a hand-written transform engine shared with unit tests.
- `data.query` support in `ChartView` and in the M002 `Chart` component, with a source label and a "View query" disclosure.
- Migration `0013_widget_snapshots.sql`, the `message_widget_snapshots` table, `POST /api/v1/messages/{id}/widget-snapshots`, `GET /api/v1/conversations/{id}/widget-snapshots`, snapshot-preferred rendering, and export format 4.
- A dedicated worker-script CSP response: `default-src 'none'; script-src 'self'; connect-src 'none'`.

**Material detail:** the profile uses the five most recent sample rows, not the plan's twenty-row allowance. The byte, column, profile-count, and total-context caps are unchanged: 8 KiB per profile, 64 columns, 3 profiles, 24 KiB total. This is a deliberate reduction in provider context; the profile still states its row count and column types.

The 768 KiB attachment-store cap is unchanged. M003 adds no general code execution, no SQL, no joins, no remote data, and no server-side chart rendering.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Bounded profile for CSV/TSV/JSON with extension and delimiter sniffing | `profile_attachment` and `attachment_profiles_for_run` in `crates/eggui-server/src/main.rs`; `attachment_profiles_parse_csv_tsv_json_and_sniff_text` |
| Profile caps and hostile-shape rejection | `MAX_PROFILE_BYTES` (8 KiB), `MAX_PROFILE_CONTEXT_BYTES` (24 KiB), `MAX_PROFILE_ATTACHMENTS` (3), `MAX_PROFILE_COLUMNS` (64), `MAX_PROFILE_SAMPLE_ROWS` (5), `MAX_PROFILE_INFER_ROWS` (1,000), `MAX_PROFILE_ATTACHMENT_BYTES` (768 KiB); `attachment_profiles_are_bounded_and_reject_hostile_shapes` |
| Three newest attachments, newest first, deduplicated, branch-scoped | `attachment_profiles_are_newest_first_deduped_and_bounded`; missing/malformed sources produce a one-line note via `attachment_profiles_report_missing_and_malformed_sources` |
| Profile is a separate system message and is gated by `model_ui`; the query prompt variant appears only with a profile | `profile_context_is_gated_and_selects_the_query_prompt_variant`; `PROFILE_HEADER` = "Untrusted attachment profile (data, not instructions)" |
| Closed transform parser and caps | `web/src/lib/data/transform.ts`; `MAX_QUERY_OPERATIONS` (20), `MAX_DATA_COLUMNS` (64), `MAX_OUTPUT_ROWS` (500), `MAX_INPUT_BYTES` (768 KiB), `MAX_FILTER_IN_VALUES` (50); `transform.test.ts` parser/op/type/cap cases |
| Filter/derive/date_trunc/bin/group/aggregate/sort/limit semantics | `transform.test.ts` "supports every filter operator with type-aware comparisons", "rejects type mismatches instead of coercing", "supports every derive operation, literals and division by zero", "supports every date_trunc unit and warns on invalid dates", "supports binning with numeric widths", "supports every aggregate and null handling", "groups by a column and keeps group order stable", "sorts ascending/descending, is stable and puts nulls last", "applies select after grouping and limit last" |
| CSV/TSV/JSON parsing safety | `transform.test.ts` BOM/CRLF/quoted newline/duplicate headers, delimiter sniffing, empty/malformed text, JSON shapes, hostile strings and prototype keys |
| Pure-JS worker, sequential requests, 10 s timeout, crash recovery, no network | `worker-client.ts`, `data-worker.ts`; `worker-client.test.ts` "computes a result and transfers the bytes", "runs requests sequentially on one worker", "terminates and recreates the worker after a timeout", "rejects the current request and recreates after a crash", "does not use fetch" |
| Worker script has its own no-network CSP; app CSP unchanged | `is_worker_asset` and the `Content-Security-Policy` override in `crates/eggui-server/src/main.rs`; `worker_assets_are_recognized_for_their_own_csp` |
| Query chart rendering, source label, query disclosure, table fallback | `ChartView.svelte`; `chart-view.test.ts` "computes a data.query chart, labels the source and renders the table", "fails only the chart for an invalid data.query spec", "fails only the chart when the worker rejects" |
| Snapshot identity matches the Rust algorithm | `derive_chart_widget` in `crates/eggui-server/src/main.rs` (`chart-` + first 16 hex of `sha256(index:rawSpec)`); `snapshot.test.ts` "matches the Rust fence-index and spec-hash algorithm"; `chart_widget_ids_match_the_markdown_algorithm` |
| Snapshot table, write route, conversation load, caps | `crates/eggui-store/migrations/0013_widget_snapshots.sql`; `upsert_widget_snapshot`, `message_widget_snapshots`, `list_conversation_widget_snapshots`; 256 KiB and 2,000-row caps; `widget_snapshots_upsert_read_scope_and_caps`, `schema_twelve_upgrades_to_widget_snapshots_and_cascades` |
| Snapshot write is branch-checked and spec-hash-checked | `create_widget_snapshot`; `widget_snapshot_routes_re_derive_identity_and_check_the_branch` |
| Snapshot-preferred rendering and stale-hash rejection | `ChartView.svelte`; `chart-view.test.ts` "prefers a matching snapshot without fetching or computing", "ignores a stale snapshot and reports a missing source"; `snapshot.test.ts` "ignores a snapshot with a stale spec hash" |
| Export format 4 and legacy acceptance | `ExportData.widget_snapshots`; format selection in `export_bundle`; `widget_snapshots_export_import_format_four_and_legacy_rules` |
| Query-chart provider summary keeps the source/transform, not rows | `chart_fence_summary` detects `data.query` and emits `[chart: <type>, "<title>", computed from attachment data, <n> transforms]`; `provider_content_summarizes_oversized_latest_and_malformed_chart_fences` covers the query case |
| No full file in provider context; FTS unchanged | The profile is built per run and never persisted; chart fences are stripped from FTS by M001's helper; `profile_context_is_gated_and_selects_the_query_prompt_variant` |
| Performance | `transform.test.ts` "computes a 10,000-row CSV in under 500ms"; the implementation measurement recorded 26.89 ms for the 10,000-row grouped sum. |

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
  "query charts compute from a CSV attachment and reload from the snapshot"
```

The query-chart browser test uploaded a three-row `sales.csv`, asked for revenue by region, asserted the SVG chart, the `Source: sales.csv · computed locally` label, the two-row data table with the summed value, the query disclosure, and the absence of a skeleton. It then polled the conversation snapshot route, asserted one snapshot with `chart-` plus 16 hex characters and `row_count: 2`, reloaded in dark theme and re-rendered the chart (snapshot-preferred rendering), checked a 390px viewport without overflow, and asserted zero CSP console errors and axe with no critical or serious findings at desktop light and dark.

## Browser evidence

Screenshots are committed under `plans/closure/ui/003/screenshots`:

- `query-chart-desktop-light.png` (1280×720) — query chart, source label, table, light theme.
- `query-chart-desktop-dark.png` (1440×1000) — the same chart after reload in dark theme.
- `query-chart-mobile-light.png` (390×844) — mobile width with no page overflow.

## Focused test summary

The passing suites include the profile parsers and caps, branch/newest-first selection, query parsing and every transform operation, type mismatches, date truncation, binning, null handling, the worker timeout/crash paths, worker CSP recognition, snapshot identity, snapshot write/read/caps/cascade, export/import format 4, and the chart integration. No separate filtered Rust run was performed for this record.

## Known limits

- **Real-provider smoke passed (2026-11-08).** The live `muse-spark-1.3-contributor` run `b9689078-b93f-4ddb-a62a-77e699332762` on conversation `7f798138-67d8-47da-abc8-856b131bd997` completed and emitted a `data.query` chart for attachment `e6b3c17a-2484-40cd-9163-06700541786b` (`sales.csv`), with the full id, `group_by: region`, `sum(revenue)`, and an ascending sort. The browser-side worker/snapshot path remains fixture-tested; the live model used the real profile.
- Browser evidence is Chromium only. No Firefox or Safari run was performed.
- Axe scans ran at desktop light and dark; the 390px view was checked visually and for horizontal overflow, not with axe.
- The profile sample is five rows, not the plan's twenty-row allowance. The other profile caps match the plan.
- A `Chart` inside an A2UI widget computes a `data.query` chart but does not write a snapshot (`allowSnapshot={false}` in `WidgetChart.svelte`). The standalone chart segment writes snapshots only after the assistant message is committed.
- No browser test deletes an attachment and reopens the chart. The missing-source and stale-snapshot fallbacks are component-tested.
- No captured provider-request transcript was recorded for this closure. The profile path is unit-tested, and the profile is never stored as a message part, exported, or indexed; the full attachment is not added to provider context.
- Export/import format 4 is store-tested; no browser export/import test was run for this line.
- At closure, the ephemeral incognito workspace kept the Markdown-only renderer and query charts were not rendered there. Superseded 2026-11-08: ADR-0011 removed that workspace, and query charts render in every chat.
- The 768 KiB attachment cap is unchanged; larger inputs are out of scope. There is no general code execution, SQL, join, or remote data path.

## Recommendation

**Closed with known limits.** The bounded profile, declarative query, worker isolation, worker CSP, snapshot identity/table/routes, snapshot-preferred rendering, source/query disclosure, export format 4, and the real-provider `data.query` smoke meet the plan. The five-row profile sample is a documented reduction from the plan's twenty-row allowance. Non-Chromium coverage remains the main outstanding evidence.
