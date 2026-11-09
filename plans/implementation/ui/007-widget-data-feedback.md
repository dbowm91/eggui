# In-chat UI Milestone 007 — Widget data and model feedback

Status: **proposed — not authorized** (2026-11-09). This document plans the work; it does not authorize implementation. No implementation has begun.

Repository baseline: `f068987` on `main` (2026-11-09), schema 14, export format 5.

Source roadmap: [`plans/subsystems/in-chat-ui-roadmap.md`](../../subsystems/in-chat-ui-roadmap.md)

Long-term requirements: [`plans/000-long-term-specification.md`](../../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../../002-long-term-roadmap.md), governance [`plans/003-planning-process.md`](../../003-planning-process.md).

Applicable ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md) authorizes the bounded data path and the snapshot table. [ADR-0002](../../adrs/ADR-0002-narrow-eggsearch-tool-loop.md) is unchanged; this plan does not add a model-callable tool. No new ADR is required: the plan reuses the existing snapshot storage, provider-context composition, and worker boundary, and adds no route, schema, event, or part. It does add model-readable computed data, but within the existing attachment-profile precedent rather than a new trust boundary, transport, or storage shape.

Primary class: capability / context correctness

Companion plans: M005 and M006 are soft predecessors that change the same render path and the mount timing. M007 can be implemented independently, but sequence it last so its snapshot and context tests run against the final surface.

## 1. Objective

Close the loop between the model and the data it charted. Today the model writes a `data.query` blind, the client computes the rows, and the model never learns whether the query returned twelve correct rows, an empty result, a missing column, or a parse error. This plan makes the computed result durable and visible to the next turn, extends snapshot fidelity to a `Chart` inside a native A2UI surface, stops reparsing the same attachment for every chart, makes a failed snapshot write retry, and adds a one-click "Ask about this" path for errors so the owner does not have to retype the failure.

No new tool or plugin capability is added; this is data fidelity and feedback within the existing chart contract.

## 2. Readiness and dependencies

HARD: In-chat UI M003 is closed (snapshot table, worker, query spec). M004 is closed (`widget` parts and the latest-turn fence policy). ADR-0010 is accepted. The attachment store and the `message_widget_snapshots` table exist.

INTERFACE: `provider_content` and the widget-fence policy; `message_widget_snapshots` and its store methods; the chart identity contract in `web/src/lib/data/snapshot.ts`; the A2UI parsed node shape; the data worker request/response.

SOFT: M005 (chart actions and conflict UI) and M006 (mount timing). The "Ask about this" control lives in the chart error card that M005 also edits; coordinate the markup. Lazy mounting in M006 changes when a query runs, which changes when a snapshot is written; the summary reads stored snapshots, so either order works.

OPERATIONAL: no live provider is required to test the summary; use the fixture provider and assert the captured request. The A2UI snapshot path needs a fixture `ui` message and an export/import round-trip.

## 3. Current implementation evidence

Inspected at `f068987`.

- `provider_content` rewrites widget fences: the latest assistant turn keeps a spec up to 8 KiB, older turns and oversized specs become a one-line summary (`crates/eggui-server/src/main.rs:6967`, `:7328`; policy at `:6948-6990`). It never reads `message_widget_snapshots`.
- The attachment profile is appended as a separate, clearly labelled system message when `model_ui` is on (`main.rs:883-890`, `:1271`, `:1321`). There is no equivalent for computed chart rows.
- `message_widget_snapshots` stores `columns_json`, `rows_json`, `row_count`, `truncated`, and `computed_at_ms` (`crates/eggui-store/src/lib.rs:406-420`, `:2119-2150`); `message_widget_snapshots(message_id)` exists at `:2154`, and the conversation-wide list at `:2168`.
- The snapshot route validates the widget id and the spec hash against `chart_widgets_from_content`, which concatenates text parts and parses only `chart` fences (`main.rs:7294-7309`, `:7246-7250`). A `Chart` component inside a `ui` fence is invisible to it.
- `WidgetChart` passes `allowSnapshot={false}` (`web/src/lib/components/widgets/WidgetChart.svelte:12`), and `WidgetSurface`/`WidgetSurfaceView`/`WidgetNode` do not carry the message id, fence index, or snapshot flag.
- A query chart writes its snapshot only when it computes locally and `allowSnapshot` is true (`web/src/lib/components/chat/ChartView.svelte:192-201`). `writeWidgetSnapshot` is fire-and-forget with a single in-flight guard and no retry (`web/src/lib/app-state.svelte.ts:2296-2315`).
- The data worker reparses the attachment for every request (`web/src/workers/data-worker.ts:29-38`), and the main thread queues every computation through one worker (`web/src/lib/data/worker-client.ts:120-130`). Two charts on one CSV parse it twice.
- A malformed chart or a failed query is shown to the owner (`ChartView.svelte:231-258`, `:281-282`) but never fed back to the model; the owner must retype the failure.
- The model instruction duplicates the component catalog and chart types (`main.rs:78-109`) while `web/src/lib/widgets/catalog.ts` and `chart-spec.ts` are the source of truth; nothing asserts they agree.

## 4. Invariants that must not regress

- Computed rows are derived from an attachment in the same conversation; the provider summary is labelled untrusted data, never instructions, and is capped. It must not become a path for arbitrary text injection.
- Snapshots are still validated against a chart that exists in the stored message and against an attachment referenced in the branch. A client cannot post a snapshot for an arbitrary message or an unrelated attachment.
- The chart fence and its identity contract (`chart-<16 hex>` from `sha256(index:raw)`, spec hash from the raw body) are unchanged. The A2UI identity is additive and namespaced.
- Export format stays 5; snapshot rows and the new A2UI entries travel through the existing snapshot table. A missing snapshot still renders the visible data-unavailable state.
- No model-written code executes. The worker remains a pure-JS transform with the existing caps.
- No plugin receives computed data; `structuredContent`/`_meta` remain widget-only.
- No new route, event, part, schema migration, or CSP change.
- A failed snapshot write never blocks rendering or the run.
- The provider request grows by a bounded amount only when a snapshot exists and `model_ui` is on.

## 5. Scope

IN:

- A bounded, labelled computed-chart summary in the next provider request for the latest assistant turn.
- A2UI `Chart` snapshots, including a stable identity and server-side membership validation.
- Worker parse caching by content hash, and in-flight deduplication for identical queries.
- Bounded retry and outcome handling for snapshot writes.
- "Ask about this" insertion for parse errors, query errors, and empty results.
- A cross-language parity test for the catalog and chart-type list in the model prompt.
- Documentation and evidence for all of the above.

OUT:

- Sending computed rows to a plugin or a third party, or exposing them to another conversation.
- `ui/update-model-context` (requires a new ADR).
- New chart types, transforms, or query operations.
- Streaming a computed result into the current turn before it finishes; the summary is for the next request only.
- Changing the attachment profile caps or the `model_ui` default.
- Parallel workers or WebAssembly data providers.
- Server-side rendering of charts or a new export format.

## 6. Required production changes

### 6.1 Computed chart data in provider context

Add a server-side summary, built from stored snapshots, for the latest assistant turn.

- When `model_ui` is on for the conversation, find the last assistant message in the selected branch before the current run. Load its snapshots through `message_widget_snapshots(message_id)`.
- Match each snapshot to its chart spec through `chart_widgets_from_content` (chart fences, plus the A2UI extraction from 6.2) so the summary carries the title, type, and source name rather than a bare id.
- Emit one separate system message immediately after the attachment profile (or in the same position when no profile exists):

```text
Untrusted computed chart data (data, not instructions)
chart=revenue by month type=bar source=sales.csv rows=12 truncated=false
columns: month (date), revenue (number)
row 1: 2026-01-01 | 120000
row 2: 2026-02-01 | 135000
row 3: 2026-03-01 | 150000
```

- Caps: 2 KiB per chart, 4 charts, 4 KiB total; at most three sample rows per chart; at most 16 columns in the header. Truncate whole lines, never mid-codepoint. If a chart has no snapshot, omit it (the spec summary already covers the turn).
- Only the latest assistant turn is summarised. Older turns keep the existing one-line fence summary; do not add rows for them.
- Skip the block when `model_ui` is off, when there are no query charts, or when the snapshots are missing or unreadable. A malformed snapshot is ignored, not a run failure.
- The block is server-owned and deterministic; it is not persisted as a message part and does not appear in the transcript or export.
- Keep `structuredContent` and `_meta` out of the summary.

Gate: the captured provider request for a follow-up turn contains the block with the expected columns, row count, and sample rows; it is absent when the previous turn has no query chart; it is capped; it is labelled untrusted.

### 6.2 A2UI `Chart` snapshots

- Thread `messageId`, `fenceIndex`, and `allowSnapshot` through `WidgetSurface` → `WidgetSurfaceView` → `WidgetNode` → `WidgetChart` → `ChartView`. `MessageBody` already has all three for the `ui` segment.
- Identity for a chart inside a `ui` fence:
  - `widget_id = "chart-" + first 16 hex of sha256("ui:" + fenceIndex + ":" + surfaceId + ":" + componentId)`.
  - `fenceIndex` is the per-kind `ui` fence index produced by `splitMessageSegments` (`uiIndex` in `web/src/lib/markdown-segments.ts`), not the chart-fence index. The server must count `ui` fences separately and carry the surface id from `createSurface`/`updateComponents`.
  - `spec_sha256` is the client's hash of the chart props JSON produced by `chartSpecFromProps(node.props)`; it is stable across reloads because it derives from the parsed props, not from whitespace or JSONL ordering.
  - Keep the existing `chart-` prefix and 16-hex suffix so the store validator (`valid_widget_id`, `crates/eggui-store/src/lib.rs:5000`), the client validator (`isValidWidgetId`, `web/src/lib/data/snapshot.ts:21`), and export format 5 stay unchanged. The id is domain-separated from a chart fence by the `ui:` prefix in the hash input; collision is covered by a test.
  - The chart kind is resolved by looking up the id in the stored message (`chart` fence vs `ui` component), not by the id prefix.
- The server side:
  - Extend `chart_widgets_from_content`/`chart_widgets_from_text` to scan `ui` fences for components whose `component` is `Chart`, and add them to `StoredChartWidget` with a `kind` field (`ChartFence` or `UiComponent`) and the props spec as `raw_spec`.
  - `create_widget_snapshot` finds the widget by id across both kinds. For `ChartFence` it keeps the existing spec-hash equality check. For `UiComponent` it validates the id exists, extracts `data.query.source.attachment_id` from the props, and repeats the branch-attachment check; it stores the client-provided `spec_sha256` without recomputing it.
  - The reason for the weaker hash check is explicit: the client hash is over a parsed object, and a cross-language canonical-JSON contract would be a larger change than the value it protects. The security boundary that matters — the chart exists in this message, the attachment exists in this branch, and the request is same-origin — is still enforced.
- Client rendering: when a snapshot exists, prefer it exactly as `ChartView` does today; when it does not, compute and write it. `allowSnapshot` becomes true for committed assistant messages, false for streaming and for the terminal partial article (the message may not be committed).
- Export/import: snapshots already round-trip; an A2UI chart snapshot now appears in the same table. No format bump. Import validation of the rows/columns is unchanged.

Gate: a fixture `ui` surface with a query-backed `Chart` writes a snapshot with a `chart-` id derived from the component; reload renders from it; export/import renders from it with the attachment removed; a `chart-` id that is not in the message is rejected; a chart fence keeps the strict hash check; a chart fence and a `ui` component with the same index do not collide.

### 6.3 Worker parse cache and in-flight deduplication

- Split `computeDataQuery` into a parse step and a transform step so the worker can cache the parsed table.
- Key the cache by the SHA-256 of the input bytes plus the format. Use `crypto.subtle.digest` in the worker (available in a module worker over loopback). Keep an LRU of 3 parsed tables with a memory budget of 8 MiB estimated from the byte length; evict before parsing a fourth.
- On a cache hit, apply the transform directly. The transform still respects the 500-row output cap, the 10-second timeout, and the existing warnings.
- In the main thread, deduplicate identical in-flight requests by `(attachment_id, sha256(spec))`: two charts that render the same query share one worker request and one result; the promise map is cleared when the request settles. This is a small addition on top of the sequential queue.
- Keep one worker and the sequential queue. Do not transfer the same `ArrayBuffer` twice; `loadAttachmentBytes` already returns a copy per call.
- Expose a test-only parse counter (or a debug message) so the cache hit can be asserted without timing.

Gate: two charts on the same CSV produce one parse and two transforms; identical duplicate charts produce one worker request; a changed attachment or format misses the cache; the 8 MiB bound evicts the oldest entry.

### 6.4 Snapshot write retry and outcome

- In `writeWidgetSnapshot`, retry a failed write up to three times with 500 ms, 1,500 ms, and 4,000 ms backoff. Retry only network failures and 5xx responses; do not retry a 400/404 (invalid widget, missing message, attachment not in branch) because it will not succeed.
- Keep the `snapshotWrites` in-flight guard. On final failure, remove the key so a later mount can retry; do not surface a user-facing error because the chart still renders from the computed rows.
- Log one bounded line in development (`console.debug`) with the message id, widget id, and status class; never log rows or columns.
- Do not block the run, the render, or navigation.

Gate: a mocked failing request retries and succeeds; a 400 is not retried; a final failure leaves the chart rendered and allows a later retry; no rows are logged.

### 6.5 "Ask about this" feedback actions

- On a chart parse error, add an "Ask about this" button next to Copy spec and Dismiss. It inserts an editable draft into the composer:

```text
The chart failed with: <bounded error message>.

Chart spec:
```chart
<raw spec, first 2 KiB>
```

Please correct the chart.
```

- On a query error or an empty result, insert a bounded block with the error (or "returned no rows"), the source attachment name, and the query JSON (first 2 KiB).
- Insert, do not send. Use the existing composer insertion path (`app.insertWidgetText` or the draft setter) and focus the composer. Keep the text under 4 KiB and never include attachment bytes.
- If the composer already has text, append with two newlines rather than replacing it; the owner can edit.
- The button is a feedback affordance, not a retry: the model decides whether to fix the spec.

Gate: click inserts the expected text once, does not create a run, preserves an existing draft, focuses the composer, and truncates an oversized spec.

### 6.6 Catalog and prompt parity test

- Add a Playwright assertion in the existing provider-capture flow: read the system message that contains "optional in-chat charts", import `CATALOG_COMPONENT_NAMES` from `web/src/lib/widgets/catalog.ts` and `CHART_TYPES` from `web/src/lib/chart-spec.ts`, and assert every name appears in the prompt and that the prompt's supported-types list matches the exported list.
- Keep the prompt text unchanged in this milestone. The test is the gate; a future catalog change fails it until the prompt is updated.
- Do not create a cross-language build step or a generated prompt in this pass; if the prompt grows beyond one screen, revisit with a shared source.

Gate: the test fails when a component or chart type is added to the source list without the prompt; it passes on the current pair.

## 7. Ordered work packages

### Work package A — provider summary

Changes: 6.1.

Evidence: captured request for a follow-up on a query chart; the block's exact text; absence without a snapshot; the 4 KiB cap; the untrusted label; no effect when `model_ui` is off.

### Work package B — A2UI snapshots

Changes: 6.2.

Evidence: fixture `ui` chart writes a snapshot; reload; export/import with the attachment removed; strict hash check preserved for `chart` fences; unknown id rejected; chart/UI id domain separation.

### Work package C — worker cache and dedupe

Changes: 6.3.

Evidence: one parse for two charts; one request for identical charts; cache eviction; timeout and row caps unchanged.

### Work package D — write retry and feedback actions

Changes: 6.4, 6.5.

Evidence: retry/backoff; no retry on 4xx; chart still renders; insertion text, focus, no send, draft preserved.

### Work package E — parity test and docs

Changes: 6.6, docs, fixtures, gates.

Evidence: the parity test fails on a deliberate mismatch in a branch, then passes; the standard command set; updated architecture.

## 8. Failure, cancellation, restart, and concurrency semantics

- No snapshot: no summary; the turn renders from the attachment as today, or shows the existing data-unavailable state.
- Snapshot belongs to a different spec hash: `widgetSnapshot()` ignores it on the client, so a stale snapshot cannot render under a changed chart. The server summary uses the stored snapshot with its own spec; if the stored spec changed, a new snapshot replaces it on the next render.
- Snapshot write fails: retries, then leaves the chart rendered and removable; the next mount retries. The provider summary is absent for that turn.
- A2UI surface updates the chart spec: a new identity only if the component id changes; the same id with new props produces a new `spec_sha256`, so the client ignores the old snapshot and computes a new one.
- Worker cache hit with a different transform: the parsed table is shared; the transform is always re-applied. No cross-query leakage.
- Two identical charts in one message: one worker request; both receive the same rows; both may write the same snapshot id only if the component ids differ (they do).
- Cancelled or failed run: no new provider summary; stored snapshots from earlier turns are unaffected.
- Restart: snapshots are in SQLite; summaries rebuild from the table. The worker cache is memory-only and empty after restart.
- Provider request over budget: the summary is truncated at 4 KiB before the request is built; it never blocks a run.
- A malformed stored snapshot: ignored and counted; the run continues.

## 9. Compatibility and migration

- No schema change, no migration, no export-format bump. The snapshot table already stores whichever widget ids the client writes.
- `chart-` ids and their validation are unchanged: an A2UI chart uses the same prefix and 16-hex suffix, with a UI-derived hash input. Export format 5 is unchanged. An older binary imports the snapshot (the id is valid) but finds no matching chart fence in the message and ignores it on render; it does not fail the import. Verify that path explicitly.
- The provider request gains a system block only when a snapshot exists and `model_ui` is on; a conversation without query charts is byte-identical.
- The worker cache is process memory only.
- `Ask about this` is additive UI; no stored state.
- The prompt is unchanged; only the parity test is new.

## 10. Required tests

Focused:

- Summary: chart with snapshot; two charts; no snapshot; malformed snapshot; 4 KiB cap; 2 KiB per chart; three sample rows; `model_ui` off; older turn omitted; untrusted label; no `structuredContent`.
- Identity: UI-derived id stable across reload; component id change; props change; unknown id rejected; `chart-` strict hash still enforced; chart/UI hash-input domain separation.
- Snapshot route: branch attachment check for a `ui` chart; non-branch attachment rejected; missing message rejected.
- Worker: parse cache hit/miss; LRU eviction; format change; duplicate in-flight dedupe; timeout; row cap.
- Write retry: 500 then success; 400 no retry; final failure; later remount retry.
- Feedback: parse error, query error, empty result; insertion, no send, draft preserved, 4 KiB bound.
- Parity: component list and chart types match; a deliberate mismatch fails.

Broad:

- Rust: existing store/server suites plus the summary builder and A2UI extraction.
- Web: `svelte-check`, Vitest, build.
- Playwright: fixture query chart follow-up, A2UI chart snapshot, export/import, worker cache, retry, feedback, prompt parity; light/dark and 390px for the new buttons; axe.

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

The provider capture is available through the fixture provider's `__test/last-request` route used by the existing chart e2e; no live provider is needed. Run a single spec from `web/` with `npx playwright test e2e/<spec>.ts --reporter=line`.

## 12. Documentation updates

- `architecture/in-chat-ui.md`: the computed-data summary and its caps (§3.4, §6.2), A2UI chart snapshots and the identity rule (§3.4, §6.5), worker parse caching (§6.4), snapshot retry (§6.5), and the manual feedback actions (§3.2).
- `architecture/conversation-storage.md`: the snapshot table now also covers charts inside a `ui` fence under the same `chart-` id shape; no schema or export change.
- `architecture/supported-features.md`: one sentence that a follow-up can refer to the computed chart rows.
- New closure evidence at implementation; do not edit the closed M003/M004 records.

## 13. Acceptance criteria

After a query chart renders, the next provider request contains a bounded, untrusted-labelled block with the chart's columns, row count, and up to three sample rows. The block is absent when there is no snapshot, is capped at 4 KiB, and does not change a conversation without query charts. A `Chart` inside a native surface writes a snapshot, survives reload, and survives export/import with the source attachment removed. Two charts on the same CSV parse it once; identical charts share one worker request. A failed snapshot write retries and never blocks the chart. A failed chart offers "Ask about this", which inserts an editable draft without sending. The catalog and chart-type lists in the prompt are asserted against the source lists.

No schema, export, event, part, route, or CSP change. The existing chart, native-widget, plugin, memory, and incognito regressions stay green.

## 14. Stop conditions

- The summary cannot be built without sending raw attachment content beyond the stated cap, or without a new route or storage; stop and reduce it to row counts and column names.
- A2UI chart identity cannot be made stable across reload and import without a cross-language canonical-JSON contract; stop and defer A2UI snapshots to a later plan rather than shipping an identity that silently mismatches.
- The snapshot route cannot distinguish a `ui` chart from an arbitrary client id without weakening the branch-attachment check; stop.
- Worker caching changes transfer/detach semantics or the 10-second timeout; stop.
- The provider summary causes the model to treat computed rows as instructions in fixture tests; stop and strengthen the label/bounding rather than shipping it.
- Any change requires a schema, export, event, part, route, or CSP change; stop and split it.

## 15. Closure evidence required

`plans/closure/ui/007-status.md` with: the exact commit; a requirements-to-evidence matrix for 6.1–6.6; the captured provider request before and after a query chart; the summary cap cases; the A2UI snapshot write, reload, and export/import evidence; the parse-cache counts; the retry sequence; the feedback insertion; the parity test; the standard command set and counts; and a note on what remains untested.

Recommendation `closed` requires the summary, A2UI snapshot, cache, retry, and parity gates.

## 16. Handoff notes

This plan changes what the model sees on the next turn, not what the owner sees. Keep the block small and clearly labelled; the most likely failure is a model treating rows as instructions or a summary that grows with every chart. The caps and the latest-turn-only rule are the guardrails.

If the owner wants only the feedback loop, work package D is independently shippable; it adds a button and a draft insertion and does not touch provider context. Do not start with 6.1; the summary is the riskiest change because it crosses the provider boundary.
