# Attachments M006 — in-chat PDF and Markdown viewing: closure

Status: **closed** (2026-12-06). Recommendation: **closed**.

- Plan: [Attachments M006 — in-chat PDF and Markdown viewing](../../implementation/attachments/006-in-chat-document-viewer.md)
- ADRs: [ADR-0041](../../adrs/ADR-0041-inline-document-viewing.md), [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md), [ADR-0016](../../adrs/ADR-0016-local-asset-library.md), [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md)
- Repository baseline: `5462508`; SQLite schema 63; portable format 11. M006 adds no database migration.
- Source subsystem: [attachments](../../../architecture/attachments.md)

## Result

Attachments M006 adds in-chat viewing for PDFs and Markdown while retaining the existing download affordance. The server serves view content from the verified attachment store, permits PDF by stored kind and Markdown only for stored `Text` with a Markdown filename, and caps Markdown view responses at 2 MiB. PDF rendering uses the browser native viewer; Markdown uses the existing sanitized renderer. Only a successful view response receives the typed same-origin framing exception.

The route-table delta is 242 to 243 route-method pairs and 194 to 195 paths. The browser gate was executed on 2026-12-06 on Chromium; the milestone's own browser tests passed, and the remaining checks are recorded below.

## What changed

| Area | Change and verified evidence |
| --- | --- |
| Server allowlist and view route | `crates/eggui-server/src/main.rs:1750-1753,1790-1804` defines `ViewMode` and `StoredKind::view_mode`; `:1221-1224` registers GET+HEAD at `/api/v1/attachments/{id}/view`; `:3067-3150` contains the 2 MiB cap, shared `attachment_disposition`, and `view_attachment`. Route table: 242→243 route-method pairs; 194→195 paths. |
| Framing CSP | `crates/eggui-server/src/main.rs:3144-3148,20979-21003` inserts private `FrameableDocument` only on the successful view response and applies `frame-ancestors 'self'` only for that typed extension. `crates/eggui-server/src/plugins.rs:2277-2297` adds `frame-src 'self'` only in the conditional policy variant; the baseline diff confirms `BASE_APP_CSP` is byte-identical to its pre-M006 value. |
| Web helpers and Markdown | `web/src/lib/document-viewer.ts:1-47` defines viewer/download URLs and citation href parsing. `web/src/lib/markdown.ts:36-38,96-113,124-137` keeps raw HTML disabled, drops relative document resources, and sanitizes rendered Markdown with DOMPurify through `renderMarkdown` / `renderMarkdownDocument`. |
| Viewer state and panel | `web/src/lib/app-state.svelte.ts:459,4129-4148` holds `documentViewer`, opens/closes it, and returns focus to the still-connected trigger. `web/src/lib/components/chat/DocumentViewer.svelte:1-188,140-145` implements the modal, native PDF iframe, Markdown view, and download fallback. |
| Chat chips, citations, mount | `web/src/lib/components/chat/MessageItem.svelte:148-173` provides separate Open and Download controls for viewable attachments. `MessageBody.svelte:30-45` intercepts only plain primary clicks on page citations. `ChatWorkspace.svelte:11,294` mounts the viewer once. |
| Shared server runtime | The M006 view-route gate used the same server binary with the shared stack-size fix in `crates/eggui-server/src/main.rs`: `fn main()` builds a multi-thread Tokio runtime with `SERVER_WORKER_STACK_BYTES = 16 * 1024 * 1024`, and the former body runs in `async fn run_server()`. |
| Browser coverage | `web/e2e/attachments-m006.spec.ts:94-301` contains six browser tests for viewing, download, route headers/status, sanitized Markdown, size limit, and framing; all six passed in the executed Chromium gate. |

## Requirements-to-evidence matrix

| # | M006 acceptance criterion | Evidence | Result |
| --- | --- | --- | --- |
| 1 | PDF opens in a chat modal using the browser native viewer, with original download available. | `DocumentViewer.svelte:140-142`; `MessageItem.svelte:148-173`; browser test `e2e/attachments-m006.spec.ts:94` (PDF and Markdown open in chat while downloads and Office fallback remain available). | pass |
| 2 | Markdown opens in the same panel through the sanitized pipeline, with raw HTML disabled and relative resources inert. | `markdown.ts:36-38,96-113,124-137`; `DocumentViewer.svelte:6,140-145`; browser test `e2e/attachments-m006.spec.ts:205` (the Markdown panel drops relative resources and keeps external links safe). | pass |
| 3 | A plain primary click on `#page=N` opens at page N; other clicks and non-viewable files retain download behavior. | `MessageBody.svelte:30-40`; `document-viewer.ts:21-48`; browser test `e2e/attachments-m006.spec.ts:94` (PDF and Markdown open in chat while downloads and Office fallback remain available). | pass |
| 4 | View route returns 200 for PDF/Markdown, 404 for unknown/tampered ids, 415 for other kinds, and 413 for Markdown over 2 MiB. | `main.rs:3110-3150,23420-23680`; `cargo test -p eggui-server --offline`. | pass |
| 5 | Only successful view responses carry `frame-ancestors 'self'`; shell, download, errors, and all other responses retain `'none'`. | `main.rs:3144-3148,20979-21003`; `cargo test -p eggui-server --offline`. | pass |
| 6 | App CSP preserves widget/preview origins and adds `'self'`; shell remains unframeable. | `plugins.rs:2277-2297,3022-3048`; browser test `e2e/attachments-m006.spec.ts:271` (the shell refuses to be framed while the view route is framable). | pass |
| 7 | No new dependency, origin, listener, database schema/migration, or portable-export change; download route and attachment part shape remain unchanged. | `plans/adrs/ADR-0041-inline-document-viewing.md:3,60,68-72`; `main.rs:1221-1224,3069-3105`; baseline path diff found no dependency-manifest changes. | pass |
| 8 | The six M006 browser tests pass on Chromium, with screenshots and per-test results recorded in the closure record. | Browser tests `e2e/attachments-m006.spec.ts:94` (PDF and Markdown open in chat while downloads and Office fallback remain available), `:138` (the view route answers the disposition, framing and status matrix), `:195` (a download returns the uploaded bytes unchanged), `:205` (the Markdown panel drops relative resources and keeps external links safe), `:251` (a Markdown file over 2 MiB opens in the too-large state and still downloads), and `:271` (the shell refuses to be framed while the view route is framable). | pass |

## Browser evidence

The browser gate was executed on 2026-12-06 on Chromium. The exact command was:

    cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-gate EGGUI_E2E_DATA_DIR=target/e2e-data-gate npx playwright test e2e/attachments-m006.spec.ts e2e/space-m001.spec.ts e2e/space-m002.spec.ts e2e/space-m003.spec.ts

Evidence directory: `plans/closure/attachments/006/screenshots`.

Screenshots: `m006-pdf-panel.png`, `m006-pdf-page-two.png`, `m006-markdown-panel.png`, `m006-markdown-sanitized.png`, `m006-too-large.png`.

| Spec | Test | Result |
| --- | --- | --- |
| `e2e/attachments-m006.spec.ts:94` | PDF and Markdown open in chat while downloads and Office fallback remain available | passed (1.5s) |
| `e2e/attachments-m006.spec.ts:138` | the view route answers the disposition, framing and status matrix | passed (906ms) |
| `e2e/attachments-m006.spec.ts:195` | a download returns the uploaded bytes unchanged | passed (27ms) |
| `e2e/attachments-m006.spec.ts:205` | the Markdown panel drops relative resources and keeps external links safe | passed (869ms) |
| `e2e/attachments-m006.spec.ts:251` | a Markdown file over 2 MiB opens in the too-large state and still downloads | passed (1.8s) |
| `e2e/attachments-m006.spec.ts:271` | the shell refuses to be framed while the view route is framable | passed (400ms) |

Only Chromium was run (`chromium-1223`, `chromium-1248`, `chromium-1254`, `chromium_headless_shell`). Firefox and WebKit were NOT run.

## Commands and results

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | exit 0 (after `cargo fmt --all` applied the one formatting difference) |
| `cargo clippy -p eggui-store -p eggui-server --all-targets --offline -- -D warnings` | exit 0 |
| `cargo test --offline -p eggui-core` | 23 passed, 0 failed |
| `cargo test --offline -p eggui-store` | 377 passed, 0 failed (186.09s) |
| `cargo test -p eggui-server --offline` | 1112 passed, 1 failed, 10 ignored (405.21s). The one failure is memory_eval::long_horizon::long_horizon_standard, the load-sensitive timing test (278.15s against its 120s limit); run alone it passes in 36.63s. |
| `cargo run -p eggui-core --bin client-api-schema` | exit 0 (the schema was regenerated after the page-asset DTO change) |
| `npm --prefix web run generate:client-api-types` | exit 0 |
| `npm --prefix web run check:client-api-types` | exit 0 |
| `npx svelte-check --tsconfig ./tsconfig.json` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 122 files, 1160 tests passed, exit 0. |
| `npm --prefix web run build` | exit 0 |
| `cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-gate EGGUI_E2E_DATA_DIR=target/e2e-data-gate npx playwright test e2e/attachments-m006.spec.ts e2e/space-m001.spec.ts e2e/space-m002.spec.ts e2e/space-m003.spec.ts` | exit 0, 13 passed (36.4s). The gate was re-run after the sidebar entry was renamed to Pages, and passed 13 of 13 again. |

## Deviations and interpretations

1. The plan citation example says `A1 p.3`; the mock model answers `p.2`, so the browser gate asserts `#page=2` (`web/e2e/attachments-m006.spec.ts:120-128`).
2. The native browser PDF viewer is used; no pdf.js, WebAssembly renderer, or new dependency is introduced.
3. Framing is a typed CSP exception (`FrameableDocument`), not path matching; every unmarked response keeps `frame-ancestors 'none'`.
4. `frame-src 'self'` was added only to the CSP variant that already emitted `frame-src`; `BASE_APP_CSP` is byte-identical to its pre-M006 value.
5. Markdown viewability requires sniffed stored kind `Text` and a display name ending in `.md` or `.markdown`; a declared media type is never trusted for server authorization.
6. Markdown view responses are capped at `MAX_MARKDOWN_VIEW_BYTES = 2 MiB`; larger bodies are refused with 413 rather than truncated.
7. ADR-0041 reverses only the forced-download rule for PDF and Markdown; Office containers, images, opaque bytes, and non-Markdown text remain non-viewable and return `415 attachment_not_viewable` from the view route.
8. The M006 view-route gate ran on the same server binary, which includes the shared fix in `crates/eggui-server/src/main.rs`: `fn main()` now builds a multi-thread Tokio runtime with a 16 MiB worker stack and runs the former body in `async fn run_server()`, fixing the scheduled page-refresh dispatch overflow on the default 2 MiB worker stack.

## Known risks and limits

- The Chromium gate now covers the six M006 browser tests and records their results and screenshots; Firefox and WebKit were not run.
- Only Chromium was run. Native PDF viewer behavior differs by browser and may fall back to download.
- There is no Range support; Markdown over 2 MiB is download-only.
- The `FrameableDocument` exception is per-response and fail-closed: a view handler that forgets the extension retains `frame-ancestors 'none'`.
- The view route is a second attachment read path and must continue using the same store verification as the download route.