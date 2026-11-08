# In-chat UI Milestone 003 — Tabular data and chart snapshots

Status: **closed** (2026-11-08) with known limits. See the [closure record](../../closure/ui/003-status.md).

Repository baseline: `5323261` on `main` when the plan was imported; reassessed at implementation start (schema 11, export format 3, next migration 0012).

**Implementation result:** the bounded attachment profile, `data.query` v1, pure-JS module worker, `message_widget_snapshots` table, snapshot routes, snapshot-preferred rendering, source/query labels, and export format 4 shipped. The profile sample is five rows rather than the plan's twenty; the other caps match. The live provider produced a `data.query` chart from a real CSV attachment on 2026-11-08; see the closure record.

Source roadmap: [`plans/subsystems/in-chat-ui-roadmap.md`](../../subsystems/in-chat-ui-roadmap.md)

Long-term requirements: [`plans/000-long-term-specification.md`](../../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../../002-long-term-roadmap.md), governance [`plans/003-planning-process.md`](../../003-planning-process.md).

Applicable ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md) authorizes the bounded data path and explicitly defers general code execution. [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) governs the CSP and frontend stack. [ADR-0002](../../adrs/ADR-0002-narrow-eggsearch-tool-loop.md) is unchanged.

Primary class: capability

Companion plans: M001 is a hard dependency. M002 may land before or after; this plan must not change its catalog. M004 is independent. This plan adds one table, one export-format bump, and one provider-context addition.

## 1. Objective

Let the model chart a CSV/TSV/JSON attachment by writing a **declarative query**, not code. The server gives the model a small, clearly labelled profile of the attachment; the model emits a chart spec whose `data.query` selects, filters, groups, aggregates, sorts, and limits rows; a pure-JS worker computes the rows locally; the chart renders; the computed rows are snapshotted so export/import and deleted attachments do not lose the chart.

The owner can upload a sales CSV, ask "chart revenue by region per month", and get a correct, interactive chart without the full CSV entering the model context and without executing model-written code.

## 2. Readiness and dependencies

HARD: In-chat UI M001 is closed. Attachments M001 is closed. The attachment store, read route, and 768 KiB cap already exist.

INTERFACE: the M001 chart descriptor (`data.query` is the additive field), the M001 segment renderer, the provider message builder, the conversation detail API, and the export/import format.

SOFT: M002's widget surface, if the model puts a `Chart` component inside an A2UI surface. The data path must work identically in both renderers.

OPERATIONAL: no runtime Python, no WebAssembly, no remote data. The worker is a same-origin static asset.

## 3. Current implementation evidence

Inspected at the baseline above.

- Attachments are capped at 786,432 bytes by schema (`crates/eggui-store/migrations/0004_attachments.sql`). `detect_attachment_type` stores any UTF-8, NUL-free upload as `text/plain`; CSV, TSV, and JSON are therefore stored as `text/plain`, not `text/csv` (`crates/eggui-server/src/main.rs:557-583`). PDF is stored as `application/pdf`; images are image types.
- `provider_content` sends text and image parts only (`crates/eggui-server/src/main.rs:2381-2418`). Non-image attachments are stored but invisible to the model.
- `GET /api/v1/attachments/{id}` returns the stored bytes (`crates/eggui-server/src/main.rs:632`). The browser already uses it for downloads and image previews.
- `messageContent` and `messageAttachments` ignore unknown part types (`web/src/lib/app-state.svelte.ts:961-978`).
- The export format is 3 (`crates/eggui-store/src/lib.rs:400-413`, `:1467`). `ExportData` contains conversations, branches, messages, runs, events, folders, folder assignments, and memories.
- There is no worker in `web/src`, no CSV/JSON parser dependency, and no snapshots table. `web/vite.config.ts` has no worker configuration; Vite supports `new Worker(new URL(...), {type:"module"})` without a plugin.
- The CSP has `script-src 'self'` and `connect-src 'self'` (`crates/eggui-server/src/main.rs:2667`). A same-origin module worker is allowed; `eval`/`new Function`/WASM are not.

## 4. Invariants that must not regress

- No model-written code execution. The model writes a closed transform spec; the worker interprets it. No `eval`, `new Function`, dynamic import of model strings, or WASM in this milestone.
- The full attachment never enters provider context. Only the bounded profile and the model's own spec are sent.
- The attachment bytes are untrusted data. Labels, values, and headers are rendered as text; a CSV cannot inject instructions into the system message or HTML into the DOM.
- The worker is network-free. It receives bytes from the main thread; it does not fetch.
- Chart correctness is visible: the chart states its source attachment and the transform summary; a snapshot is labelled as computed data.
- Export/import remains deterministic. A snapshot is derived data, never provider context, and never a secret.
- The application-shell CSP is unchanged. No `'wasm-unsafe-eval'`, `'unsafe-eval'`, or `'unsafe-inline'` is added.
- A data failure never marks a run complete or fails the whole answer.

## 5. Scope

IN:

- A bounded tabular profile for `text/plain` attachments that look delimited or JSON, and for `application/json` if the store ever emits it.
- A versioned `data.query` transform spec with filter, derive, group, aggregate, bin, date truncate, sort, and limit.
- A pure-JS Web Worker with a CSV/TSV/JSON parser and a hand-written transform engine.
- `data.query` support in the M001 chart renderer and the M002 `Chart` component.
- A `message_widget_snapshots` table, a write route, conversation-load integration, and export/import format 3.
- A "Source: sales.csv · computed locally" label and a "View query" disclosure.
- Tests for correctness, caps, hostile data, worker failure, export/import, and CSP.

OUT:

- General Python/JS execution, a REPL, Pyodide, DuckDB-WASM, a native sidecar, or a shell.
- SQL, joins across attachments, pivots, window functions, or arbitrary expressions.
- PDF/Excel/Parquet parsing. PDF is stored but not profiled. Excel is not an accepted attachment format today.
- Remote data sources or URLs in a spec.
- Server-side chart rendering or a chart image export.
- Persisting widget/form state (M002 remains local-only).

## 6. Required production changes

### 6.1 Attachment profile

Add a server-side `profile_attachment(name, media_type, bytes)` helper in `eggui-server`:

- Choose the parser from the filename extension (`.csv`, `.tsv`, `.json`) and fall back to delimiter sniffing (comma, tab, semicolon, pipe) for `.txt`/`text/plain`. Do not trust the declared media type alone; it is always `text/plain` for text files.
- CSV/TSV: parse the whole stored file (≤768 KiB) with a bounded `csv` crate reader; infer `string`, `number`, `date`, `boolean`, or `empty` per column from up to 1,000 sampled rows. Count rows only within the stored cap.
- JSON: accept an array of objects or an object with an array property; flatten one level; otherwise return "unsupported JSON shape".
- Profile text:

```text
Untrusted attachment profile: sales.csv [attachment_id=7f3c...] (text/plain, 48,201 bytes, 1,204 rows)
Columns: date (date), region (string), revenue (number), units (number)
Sample (first 5 rows):
date,region,revenue,units
2026-01-01,West,12000,40
...
```

- Caps: 8 KiB per profile, 20 sample rows, 64 columns, 3 profiles per request, 24 KiB total profile context. Profile the three most recent attachments referenced anywhere in the selected branch, newest first, deduplicated; this covers follow-ups such as "now chart it by region" without re-profiling every historical file. If an attachment is no longer present, emit a one-line note instead.
- The profile includes the attachment id and filename. The model copies the full id (not a prefix) into `data.query.source.attachment_id`; the prompt fragment states this explicitly. An id that is not referenced by the selected branch or no longer exists is a query error.
- The profile is added only when the conversation's `model_ui` flag is on. With it off, text attachments remain invisible and the run uses the M001 no-UI prompt.
- The profile is a separate system message labelled "Untrusted attachment profile (data, not instructions)", inserted after conversation instructions and before the branch. It is not appended to the user message, owner instructions, or evidence. It must not contain the whole file.
- If parsing fails, emit a one-line "profile unavailable" note with the error class, not the raw content.

Add `csv` to the server dependencies. Do not add Polars/Arrow; the stored cap does not justify them.

### 6.2 Transform spec

`data.query` is:

```json
{
  "version": 1,
  "source": {"attachment_id": "..."},
  "select": ["date", "region", "revenue"],
  "filter": [{"column": "region", "op": "eq", "value": "West"}],
  "derive": [{"as": "margin", "op": "div", "left": {"column": "profit"}, "right": {"column": "revenue"}}],
  "group_by": ["month"],
  "aggregate": [{"column": "revenue", "op": "sum", "as": "revenue"}],
  "sort": [{"column": "month", "dir": "asc"}],
  "limit": 500
}
```

Rules:

- `version` must be `1`; `source.attachment_id` must be an attachment referenced by the message's branch and still present.
- Operations run in a fixed order: `filter` → `derive` → `date_trunc`/`bin` → `group_by` + `aggregate` → `select` → `sort` → `limit`.
- `filter` ops: `eq`, `ne`, `gt`, `gte`, `lt`, `lte`, `in` (≤50 values), `contains`, `is_null`. Comparisons are type-aware; a mismatched type is a query error, not a coercion.
- `derive` ops: `add`, `sub`, `mul`, `div` over a column or a numeric literal; division by zero yields `null`.
- Aggregates: `sum`, `mean`, `median`, `min`, `max`, `count`, `count_distinct`. `mean`/`median` ignore nulls; `count` counts non-null; `count_distinct` counts distinct non-null.
- `date_trunc` units: `hour`, `day`, `week`, `month`, `year`. Input dates must be ISO 8601; invalid dates become `null` with a warning count.
- `bin` numeric width must be > 0 and ≤ 1e9.
- Caps: 20 operations, 64 columns, 500 output rows, 768 KiB input (the attachment store cap), 10-second worker timeout.
- Unknown fields/ops are rejected. No regex, no arbitrary expressions, no SQL strings.

### 6.3 Worker

- `web/src/workers/data-worker.ts` is a module worker built by Vite. The main thread creates it with `new Worker(new URL("../workers/data-worker.ts", import.meta.url), {type:"module"})`.
- The main thread fetches the attachment through the existing route (`GET /api/v1/attachments/{id}`), checks the byte cap, and transfers an `ArrayBuffer` plus the transform spec. The worker has no `fetch`.
- The worker parses with PapaParse (MIT) for delimited text and `JSON.parse` for JSON. The transform engine is hand-written TypeScript (`web/src/lib/data/transform.ts`) and shared with the unit tests.
- The response is `{columns, rows, row_count, truncated, warnings}`. Rows are plain objects with scalar values. The worker never returns HTML.
- One worker instance per app, sequential requests. A 10-second timeout terminates and recreates it. A crash rejects the current request and does not affect the main thread.
- The worker script is served by a dedicated route (or the static handler sets the header for the emitted `data-worker-*.js`) with `Content-Security-Policy: default-src 'none'; script-src 'self'; connect-src 'none'` so it cannot fetch even if a future import tries. This is the worker script response, not the app document; the application-shell CSP is unchanged. `script-src 'self'` still allows Vite's same-origin module chunks. A future WASM provider would add `'wasm-unsafe-eval'` to this worker response only; this milestone does not.

### 6.4 Chart integration

- If a chart spec has `data.query`, `ChartView` shows the M001 skeleton, verifies `source.attachment_id` appears in an attachment part in the selected branch, runs the worker, and renders the returned rows. The snapshot route repeats the branch check server-side. If `data.values` is present, it renders as today. Exactly one of `values` or `query` is required.
- The chart caption adds `Source: <attachment name> · computed locally` and a "View query" disclosure with the JSON.
- The table alternative uses the computed rows.
- If the attachment is missing, a matching snapshot is used; if neither exists, the chart shows "Data source unavailable" and the prose remains.
- `data.query` is also accepted inside a M002 `Chart` component; the data path is the same.

### 6.5 Snapshots

Migration (next after the shipped schema; at the baseline `0013_widget_snapshots.sql`):

```sql
CREATE TABLE message_widget_snapshots (
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    widget_id TEXT NOT NULL,
    spec_sha256 TEXT NOT NULL CHECK(length(spec_sha256) = 64),
    columns_json TEXT NOT NULL,
    rows_json TEXT NOT NULL,
    row_count INTEGER NOT NULL,
    truncated INTEGER NOT NULL,
    computed_at_ms INTEGER NOT NULL,
    PRIMARY KEY(message_id, widget_id)
);
```

- `widget_id` is `chart-` plus the first 16 hex characters of `sha256(fence_index + ":" + raw_spec)`. It is stable across reloads and does not depend on the message id.
- `POST /api/v1/messages/{message_id}/widget-snapshots` accepts `{widget_id, spec_sha256, columns, rows, row_count, truncated}`. The server re-derives the widget id and spec hash from the stored message's `chart` fences and rejects a mismatch; it also validates rows/columns limits and 256 KiB total. Return 204.
- The client writes a snapshot after the assistant message exists (on completion or on the next conversation load) and after a successful computation. It does not write on a partial or failed run.
- Conversation detail loads snapshots in one same-origin call (`GET /api/v1/conversations/{id}/widget-snapshots`) and attaches them by `(message_id, widget_id)`. The message DTO is unchanged.
- A snapshot is derived data. It is never sent to the model, never used for search, and never treated as assistant text.
- If the spec hash does not match, the snapshot is ignored and recomputed.

### 6.6 Export and import

- `ExportData` gains `widget_snapshots`. The exporter writes format 4 when any snapshot exists; otherwise it keeps the existing conditional (1, 2, or 3). The importer accepts 1, 2, 3, and 4. Format 4 without snapshots is allowed.
- Import validates message ids, widget ids, hashes, column/row caps, and total size. A snapshot whose message is absent is dropped with a counted warning, not a hard failure.
- No attachment bytes are added to the export. A query chart remains readable through its snapshot after import; a "View query" disclosure explains the original source.

### 6.7 Context, search and copy

- The profile is added only to the provider request, not to stored messages, exports, or search.
- The provider summary for a query chart includes the source name and transform summary, not the rows.
- FTS continues to strip chart fences (M001); snapshots are not indexed.
- "Copy data" copies the computed rows as TSV; "Copy spec" copies the full spec including `data.query`.

## 7. Ordered work packages

### Work package A — profile and prompt

Required changes: `profile_attachment`, provider-context inclusion, caps, prompt fragment update.

The prompt fragment gains a compact `data.query` schema (version, source, select, filter ops, group_by, aggregate ops, sort, limit) only when at least one profile is included in the run, so ordinary chats do not pay the tokens. It must state: use the full `attachment_id` from the profile, do not paste the file, and do not invent columns. It replaces M001's "inline values only" sentence rather than adding a contradictory second rule.

Acceptance evidence: a CSV attachment produces a bounded profile; a 768 KiB file is summarized without exceeding 8 KiB; an image/PDF produces no profile; the full file is absent from the fixture request; the query fragment appears only with a profile.

### Work package B — transform engine and worker

Required changes: `transform.ts`, `data-worker.ts`, PapaParse dependency, Vite worker build, request/response types, timeout/terminate.

Acceptance evidence: unit tests for every op and type mismatch; a 10,000-row CSV computes in under 500 ms on the test machine; a 10 s timeout returns an error; a malformed CSV returns a bounded parse error.

### Work package C — chart integration

Required changes: `data.query` parsing, worker invocation, source label, query disclosure, table fallback, snapshot preference.

Acceptance evidence: a query chart renders from a CSV fixture; the same chart renders from a snapshot with the attachment removed; `data.values` and `data.query` are mutually exclusive; an invalid query fails only the chart.

### Work package D — snapshots and export

Required changes: migration, store methods, API route, conversation-load integration, export format 4, import validation.

Acceptance evidence: export/import round-trip with a snapshot; import of format 2 without snapshots; a snapshot with a bad hash is ignored; a deleted message cascades; a 256 KiB+ snapshot is rejected.

### Work package E — hostile data and accessibility

Required changes: tests and any fixes for script/HTML in cells, huge column counts, duplicate headers, empty files, BOM, CRLF, quoted newlines, dates, negative numbers, nulls, and a 500-row result.

Acceptance evidence: every text cell is a text node; no CSP error; axe has no serious/critical findings; the table and query disclosure are keyboard reachable.

## 8. Failure, cancellation, restart and contention semantics

- A profile failure adds a one-line note; the run continues.
- A query parse/execute failure fails the chart segment; the model can answer in prose.
- A worker timeout terminates the worker and returns a bounded error; the next chart recreates it.
- Stop/cancel does not need to abort a completed computation; if a computation is in flight when the run is cancelled, its result is discarded and no snapshot is written.
- A restart mid-run follows the existing `interrupted` path. A completed chart's snapshot is already stored; a partial chart is not.
- A snapshot write failure is non-fatal; the chart recomputes on the next load.
- Two charts using the same attachment share the fetch cache but run sequentially through the worker; a slow query does not block typing.
- The one-active-run rule is unchanged. A snapshot write is not a run.

## 9. Compatibility and migration

- One new table; no change to `messages`, `runs`, `run_events`, or attachments.
- One additive chart field (`data.query`). A M001 reader that sees it fails that chart with "data queries are not enabled"; the stored text is unchanged.
- Export format 4; import accepts 1, 2, 3, and 4. Older binaries reject format 4, consistent with the existing format rule.
- No CSP change. No new runtime. The worker asset is same-origin and embedded in the build.
- The 768 KiB attachment cap is unchanged. A user who needs more data is out of scope for this milestone.
- `text/plain` remains the stored type for CSV/TSV/JSON; the plan does not add new MIME types or upload paths.

## 10. Required tests

Focused:

- Profile: CSV/TSV/JSON; comma/tab/semicolon/pipe; BOM; CRLF; quoted newline; duplicate headers; 0 rows; 1 column; 64 columns; 65 columns; 768 KiB; invalid UTF-8; PDF/image; JSON array/object/unsupported.
- Transform: each filter op; type mismatch; `in` >50; each derive op; div by zero; each aggregate; null handling; date trunc each unit; bin width; sort asc/desc/stable; limit; 20-op cap; unknown op; 500-row cap.
- Worker: happy path; parse error; timeout; crash/terminate; transferable bytes; no network.
- Chart: values vs query; missing both; both present; source label; query disclosure; table; snapshot preference; stale snapshot.
- Snapshot: write/read; hash mismatch; size cap; cascade delete; conversation scoping; export/import 2→3; malformed import.
- Security: script/HTML in headers and cells; formula-looking text (`=cmd|...`) is stored/rendered as text, not executed; huge numbers; prototype-polluting keys (`__proto__`, `constructor`); path traversal in `attachment_id`.
- Accessibility: table headers, query disclosure, error card, keyboard.

Broad:

- Rust: profile inclusion only for the latest user message; caps; store/export/import; existing suite.
- Playwright: upload a CSV fixture, ask for a chart, see it render, reload, remove/rename the fixture attachment, see the snapshot, export/import, dark/390px, axe, CSP.
- Regression: M001/M002, chat, attachments, branches, search.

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

Record the worker chunk size and the 10,000-row timing. Build the frontend before Playwright.

## 12. Documentation updates

`architecture/in-chat-ui.md` (profile, transform, worker, snapshots, caps), `architecture/attachments.md` (profiling and the 768 KiB boundary), `architecture/search-and-export.md` (format 4), `architecture/supported-features.md`, and the subsystem roadmap/registry at closure. State that no general code execution exists.

## 13. Acceptance criteria

With a CSV attachment, the owner can ask for a chart and get a correct, interactive chart whose data is computed locally from a declarative query; the full file is absent from the provider request; the chart names its source and exposes its query; reload, export, and import preserve the chart through the snapshot; deleting the attachment does not break the stored chart. An invalid query fails only the chart. No CSP, accessibility, or runtime regression.

## 14. Stop conditions

Stop if the transform needs arbitrary expressions, SQL, or joins. Stop if the worker needs `eval`, `new Function`, WASM, or network access. Stop if the profile cannot be bounded below 8 KiB or leaks the full attachment. Stop if snapshots require changing message immutability or putting derived rows into provider context. Stop if the 768 KiB attachment cap must be raised; that is a separate attachment decision.

## 15. Closure evidence required

`plans/closure/ui/003-status.md` with: profile fixtures and sizes; transform test names; a 10,000-row timing; worker timeout/crash evidence; the provider request showing no full file; a query chart with source/query disclosure; export/import 2→3 and 3→3; deleted-attachment snapshot evidence; axe/CSP results; desktop/390px screenshots; exact commands/results.

## 16. Handoff notes

M004 does not depend on this plan. Do not reuse the transform spec for plugin tool arguments; plugin tools use MCP schemas, not the data DSL.

A future execution provider must keep `data.query` v1 stable and add a new `data.query` version or a provider capability field. Do not silently change aggregation or date semantics; a changed result must be a new version.
