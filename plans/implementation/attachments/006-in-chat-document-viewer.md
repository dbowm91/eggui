# Attachments M006 — In-chat PDF and Markdown viewing

Status: **closed** (2026-12-06) — no schema and no portable-export change. Evidence and deviations: [closure record](../../closure/attachments/006-status.md); the browser gate named in that record passed on 2026-12-06 (all six viewer gates green on Chromium). [ADR-0041](../../adrs/ADR-0041-inline-document-viewing.md) accepted on 2026-12-05 by owner direction. ADR-0014 stores Office containers as `application/octet-stream` and states they are never served inline, and the registry treated in-app PDF preview as future-only before this plan; the ADR reverses the forced-download rule for PDF and Markdown only.

Repository baseline: `5462508` (schema 63). The only working-tree changes are uncommitted planning documents (ADR-0040, the Space line, this plan); no implementation code is modified. Preserve Attachments M001–M005, the extraction pipeline, the read-only file tools, the download route, the Library and every existing route.

Source roadmap: [attachments-roadmap](../../subsystems/attachments-roadmap.md).
Applicable ADRs: [ADR-0041](../../adrs/ADR-0041-inline-document-viewing.md) (inline viewing and the framing exception),
[ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md) (ingestion, untrusted content, bounded extraction),
[ADR-0016](../../adrs/ADR-0016-local-asset-library.md) (Library capture and download),
[ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) (local-first, loopback only).
Process: [planning process](../../003-planning-process.md) §2.

Primary class: capability (local reading surface).

## 1. Objective

The owner can read an attached PDF or Markdown file inside the chat, at the page a citation names, without leaving EggUI, and can still download the original bytes from the same place.

Today every non-image attachment is a forced download. `read_attachment` sends `Content-Disposition: attachment` unless the kind is an image (`crates/eggui-server/src/main.rs:3051`), the message chip is a `download` anchor (`web/src/lib/components/chat/MessageItem.svelte:148`), and the citation generator emits links to the same route with a `#page=` fragment (`web/src/lib/attachment-citations.ts:23`) that no viewer ever reads. Reading a cited page therefore means downloading the file and opening it elsewhere.

Why this milestone: PDFs and Markdown are already stored, extracted, cited and tool-readable; reading is the missing consumer for that work. It needs no new dependency, no new origin, no schema and no export change, and the security decision it requires is narrow enough for one ADR.

Why the existing tests missed it: the attachment tests assert the download disposition, the CSP tests assert the app policy in isolation, and no test asks for a rendered document. There is no second read path to test.

## 2. Readiness and dependencies

HARD: [ADR-0041](../../adrs/ADR-0041-inline-document-viewing.md) accepted on 2026-12-05. Attachments M003 (extraction), M004 (read-only tools) and M005 (document authoring) closed. The attachment store's verified read is the only data dependency.

INTERFACE:
- `AttachmentStore::get` (`main.rs:2094`) — the verified `(record, bytes)` read, including the symlink, length and SHA-256 checks.
- `read_attachment` and its disposition encoding (`main.rs:3019`, `:3044-3059`); the route table at `main.rs:1217-1220`.
- `with_security_headers` (`main.rs:19366`) and `plugins::app_csp` / `BASE_APP_CSP` (`crates/eggui-server/src/plugins.rs:2277-2298`).
- `StoredKind` and `is_image` (`main.rs:1709`, `:1750`), and the public `AttachmentKind` mirror (`crates/eggui-core/src/client_api_dtos.rs:238-259`).
- `attachment_meta` (`main.rs:2945`) and its web wrapper `attachmentMeta` (`web/src/lib/api.ts:1025`).
- The message part type and `messageAttachments` (`web/src/lib/api.ts`, `web/src/lib/app-state.svelte.ts`); the chip in `MessageItem.svelte:145-165`.
- `renderMarkdown` and the shared `markdown-it` instance (`web/src/lib/markdown.ts:36-43`, `:115-118`).
- `bits-ui` `Dialog` as used by `ArchivedTranscriptDialog.svelte:52`, mounted from `MessageList.svelte:173`.

SOFT: none. The dialog primitive and the Markdown pipeline already exist.

OPERATIONAL: fixtures — a text-layer PDF of at least three pages, a scanned PDF with no text layer, a `.md` file with headings, tables, code, a relative image and an external link, a `.MD` file, a 2+ MiB Markdown file, a `.txt` file, and a DOCX. A browser gate on Chrome, Firefox and Safari. No network.

## 3. Inspected current-state evidence

- `read_attachment` (`main.rs:3019`) reads through `state.attachments.get` and answers `inline` only when `record.kind().is_image()` (`:3051`); every other kind gets `attachment` (`:3054`). Headers are `Content-Type` from the stored media type, `Content-Length`, `nosniff`, and a disposition with an ASCII fallback plus RFC 5987 `filename*` (`:3044-3059`). The route is `GET/DELETE /api/v1/attachments/{id}` (`:1217-1220`).
- `AttachmentStore::get` (`main.rs:2094`) rejects a symlink or non-file, checks `data.len() == record.bytes`, and compares the SHA-256 before returning bytes (`:2122-2124`). A view route must reuse it rather than read the directory.
- `with_security_headers` (`main.rs:19366`) overwrites the CSP on every response with `state.csp` (`:19380`), falling back to `BASE_APP_CSP` only if the string is not ASCII. There is no per-route escape today.
- `BASE_APP_CSP` (`plugins.rs:2277`) ends with `frame-ancestors 'none'` and has no `frame-src`. `app_csp` (`:2283`) emits `frame-src {origins}` only when a widget or preview origin exists (`:2295`); an explicit `frame-src` replaces the `default-src 'self'` fallback, so with previews enabled a same-origin frame is refused even before `frame-ancestors` is considered. Exact-string tests live at `plugins.rs:3023-3048`; `main.rs:29621-29624` asserts the preview origin appears in the state policy.
- No `X-Frame-Options` is set anywhere in the server or web client, so there is no conflicting header to reconcile.
- `state.csp` is an `Arc<str>` built from `app_csp` at startup (`main.rs:739`) and rebuilt when previews are enabled (`:814`, `:832`), so any exception must be applied in the middleware, not at construction.
- The chip is `<a href="/api/v1/attachments/{id}" download={name}>` (`MessageItem.svelte:148-162`); images are rendered inside the same anchor and also download.
- Citations are rewritten to `/api/v1/attachments/{id}#page=N` (`attachment-citations.ts:20-24`) and the tests assert that exact href (`attachment-citations.test.ts:12`). The fragment is inert because the response is a download.
- `StoredKind` (`main.rs:1709`) has `Pdf`, `Text`, `Docx`, `Xlsx`, `Pptx`, `Opaque` and the four image variants; `record.kind()` derives a kind for sidecars written before schema 18 (`:1701`). Markdown is a `text` kind distinguished by extension in extraction (`crates/eggui-server/src/extraction.rs:286`), not by media type: a `.md` part commonly carries `text/plain` (`web/src/lib/app-state.attachments.test.ts:86`).
- `attachment_meta` returns `id`, `name`, `media_type`, `bytes`, `sha256`, `kind` and `extraction` (`main.rs:2945-2964`), so the client can confirm the kind before choosing a renderer instead of guessing from the part.
- `markdown.ts` constructs one `MarkdownIt` with `html: false` (`:36-43`), proxies only `http(s)` images (`:96-102`), adds `noopener noreferrer` to `http(s)` links (`:106-113`), and sanitizes with DOMPurify in `renderMarkdown` (`:115-118`). A relative image in a document would resolve against the app origin; a relative link would navigate the app away.
- `bits-ui` `Dialog` already supplies the modal role, focus trap and Escape handling in this codebase (`ArchivedTranscriptDialog.svelte:52`); there is no custom trap to build.
- `architecture/attachments.md:7` records the current rule: image kinds are inline, "every other file, including PDFs, is a forced download with `nosniff`".

## 4. Invariants and non-goals

Invariants:

- `GET /api/v1/attachments/{id}` keeps its exact behavior and headers, including `attachment` for every non-image. It remains the download and the fallback.
- The view route accepts only an opaque attachment id and reads through `AttachmentStore::get`. No path, URL, range, offset or content negotiation is accepted, and no bytes are written.
- Viewability is decided server-side from the sniffed kind and the display name, never from the declared or stored media type. PDF is viewable; Markdown is viewable only when the kind is `text` and the name ends with `.md` or `.markdown`, case-insensitive.
- Office containers, opaque bytes, images and non-Markdown text stay download-only and answer `415 attachment_not_viewable`. HTML, XHTML and SVG remain rejected at upload and are never served as HTML from any route.
- The view response is the only response in the router that may be framed, and only by the same origin: exactly `Content-Security-Policy: frame-ancestors 'self'`. Every other response, including the app shell and every error, keeps `frame-ancestors 'none'`.
- The exception is a private typed response extension. No path matching, no client-controlled header, and no other handler can opt in.
- The app shell may frame the view route (`frame-src 'self'` when a `frame-src` is emitted) but still refuses to be framed itself. No new origin, listener or port exists.
- Markdown is rendered with raw HTML disabled and DOMPurify applied. Relative resources and non-`http(s)` links are inert in document mode; external links get `target="_blank" rel="noopener noreferrer"`. No document script runs.
- A PDF is served as `application/pdf` with `nosniff`; the browser's internal viewer renders it, and EggUI bundles no PDF renderer.
- Markdown view is capped at 2 MiB; above that the route answers `413 attachment_view_too_large` and the UI offers download. A PDF is bounded by the existing 25 MiB upload cap.
- No schema, no migration, no portable-export change, and no change to the attachment part shape `{type, attachment_id, name, media_type, bytes}`.
- Attachment bytes and document text remain untrusted data. The viewer never sends file content to a model and never executes it.

Non-goals:

- DOCX, XLSX, PPTX or opaque rendering, conversion, LibreOffice, a sidecar process, or a document preview service.
- pdf.js, a WebAssembly renderer, server-side rasterization, page thumbnails, or an OCR/scanned-PDF recovery path.
- PDF editing, annotation, comments, forms, signatures, or a tracked-change review.
- Our own in-document search, continuous-scroll virtualization, or a download-all archive.
- A viewer in the Library, deep research or the coding artifact card; those keep their current download affordance. Reusing the route there needs its own milestone.
- Public or shared document links, non-loopback exposure, accounts, or a second origin.
- Range requests, `Cache-Control` changes, or a CDN-style caching layer.
- Syntax highlighting or rendering features beyond the existing chat Markdown pipeline.

## 5. Expected changes

### 5.1 Server allowlist

- Add `ViewMode { Pdf, Markdown }` and `StoredKind::view_mode(self, name: &str) -> Option<ViewMode>` next to `is_image` (`main.rs:1750`). PDF maps by kind; `Text` maps to Markdown when `name.trim_end().to_ascii_lowercase()` ends with `.md` or `.markdown`; every other kind and every other text name maps to `None`.
- Unit tests cover every kind, `.md`, `.markdown`, `.MD`, `.Md`, a trailing space, `report.md.pdf` (PDF by kind), `report.pdf.md` (text, Markdown by name), a Unicode name, and an empty name.

### 5.2 The view handler

- Route: `GET` and `HEAD /api/v1/attachments/{id}/view`, registered next to the download route (`main.rs:1217`).
- `view_attachment` reads through `state.attachments.get(&id)`; any error becomes `404 attachment_not_found` with the store's bounded message, as the download route does.
- `record.kind().view_mode(&record.name)` decides the mode. `None` returns `415 attachment_not_viewable` ("This file can be downloaded but not previewed.").
- Markdown above `MAX_MARKDOWN_VIEW_BYTES = 2 * 1024 * 1024` returns `413 attachment_view_too_large` naming the limit and the download action. The cap is checked after the kind check, so a DOCX never reports a size error.
- Success response: `Content-Type` fixed by mode — `application/pdf` or `text/plain; charset=utf-8`; `Content-Length`; `Content-Disposition: inline` with the same ASCII fallback and RFC 5987 `filename*` encoding as today; `X-Content-Type-Options: nosniff`; and the private framing extension (5.3).
- Factor the disposition builder into `fn attachment_disposition(name: &str, inline: bool) -> String` and call it from both handlers, with the download route passing `record.kind().is_image()`. A regression test asserts the download header string is byte-identical before and after the refactor for an image and a PDF.
- No caching header, no `Accept-Ranges`, no content negotiation, and no new error code outside the three named.

### 5.3 The framing exception

- In `plugins.rs`, change the generated variant only: `frame-src 'self' {origins}` (`:2295`). `BASE_APP_CSP` stays unchanged, so with no widget or preview origin a same-origin frame still works through the `default-src 'self'` fallback.
- In `main.rs`, add a private `struct FrameableDocument;` used as a response extension. `with_security_headers` checks `response.extensions().get::<FrameableDocument>()`: present → insert `HeaderValue::from_static("frame-ancestors 'self'")`; absent → insert `state.csp` exactly as today. The extension is inserted only on the view handler's success path, never on its error path.
- Tests: the base policy still equals `BASE_APP_CSP`; the plugins-only and combined policies contain `frame-src 'self' <origins>` and no wildcard; the state policy still names the preview origin; and router-level tests assert `frame-ancestors` for four responses — the shell, the download route, the view route and a `415` from the view handler.
- The type is private to `main.rs`. The middleware test inserts it directly to prove both branches, and no other handler references it, so no future handler can mark a response by accident.

### 5.4 Web helpers

- New `web/src/lib/document-viewer.ts`:
  - `type ViewerMode = 'pdf' | 'markdown'`;
  - `viewerModeFor(name, mediaType): ViewerMode | null` — mirrors the server allowlist for the affordance only (`.pdf` / `application/pdf`, and `.md` / `.markdown` / `text/markdown`); the server remains authoritative;
  - `viewerUrl(id, page?): string` — `/api/v1/attachments/{id}/view` plus `#page=N` when a page is known;
  - `downloadUrl(id): string` — the existing route;
  - `parseAttachmentHref(href): { id: string; page: number | null } | null` — accepts only the same-origin attachment route, decodes the id, and parses a positive integer page.
  - Tests cover case-insensitive extensions, a PDF name with a `text/plain` media type, a Markdown name with `text/plain`, a non-viewable name, a quoted or malformed id, a page of `0` or `abc`, and an href from another origin.
- `markdown.ts`: `renderMarkdown(source, evidence = [], options: { document?: boolean } = {})`, plus an exported `renderMarkdownDocument(source)` wrapper that passes `[]` and `{ document: true }`. In document mode the shared renderer's image rule keeps only `http(s)` sources (proxied through `remoteImageUrl`) and drops every other `src`; the link rule keeps `http:` and `https:` and removes the `href` from any other link. Raw HTML stays disabled and DOMPurify keeps running. Tests assert that a relative image has no `src`, `javascript:` and relative links have no `href`, an external link is `_blank` with `noopener noreferrer`, and a chat render is unchanged.

### 5.5 Viewer panel, chips and citations

- App state (`web/src/lib/app-state.svelte.ts`): `documentViewer: { attachmentId: string; name: string; page: number | null } | null`, `openDocumentViewer(input)` and `closeDocumentViewer()`. Opening records `document.activeElement`; closing restores focus if that element is still connected.
- New `web/src/lib/components/chat/DocumentViewer.svelte`, mounted once in `ChatWorkspace.svelte`:
  - `bits-ui` `Dialog.Root` with `Overlay`, `Content`, `Title`, `Description` and `Close`, so the modal role, focus trap and Escape come from the existing primitive (`ArchivedTranscriptDialog.svelte:52`).
  - On open, `attachmentMeta(id)` runs under a request-id guard; the returned `kind` chooses the renderer. A stale response is ignored.
  - PDF: an `<iframe src={viewerUrl(id, page)} title={name}>` sized to the panel, with a visible "If the preview does not load, download the file" line and the Download link.
  - Markdown: `fetch(viewerUrl(id), { signal })`, then `renderMarkdownDocument(text)` rendered into `.markdown`. Closing aborts the fetch.
  - States: loading (`aria-busy`), not found, not viewable, too large, network error, and success. Every non-success state shows the file name and a Download link.
  - Footer: name, size and Download. Title is the file name, visually truncated with a `title` attribute.
  - Layout: at most `90vw` by `90vh`, an internal scroll area, the PDF frame filling the available height, and a working layout at 1280×720 and 800×600. No layout shift in the message column; the dialog portals to `body`.
- Chips (`MessageItem.svelte:145-165`): when `viewerModeFor` is non-null, render a `button` labelled `Open {name}` that calls `openDocumentViewer`, plus a separate `a` labelled `Download {name}` with the existing href and `download` attribute. Otherwise keep the current anchor. Images are unchanged. Both controls are at least 24×24 and reachable by keyboard.
- Citations: in `MessageBody.svelte`, a click handler on the rendered Markdown intercepts only an unmodified primary-button click on an `a[href]` whose `parseAttachmentHref` yields a page, then calls `openDocumentViewer` and prevents the default. Modifier-clicks, no-page links, non-attachment links and any unparsable href fall through to the browser's normal download or navigation. `attachment-citations.ts` keeps generating the same href, so the no-JavaScript and fallback paths are unchanged.

### 5.6 Documentation

- `architecture/attachments.md`: revise the line-7 sentence so the download rule names the one exception, and add an "In-chat viewing (M006)" section with the allowlist, the 2 MiB cap, the framing exception, the client behavior and the download fallback.
- `plans/subsystems/attachments-roadmap.md`: add M006 and its blocked state.
- `plans/registry.md`: the attachments row, the blocked-plan list, a narrative paragraph and the future-only list (see §11).
- No `plans/001-terminology-and-domain-model.md` change unless the UI names a new domain term; "document viewer" is a UI label, not a stored object.

## 6. Ordered work packages

- WP0 — ADR-0041 accepted on 2026-12-05. Add the fixtures. Write the failing tests that record today's behavior: the download disposition for a PDF, `frame-ancestors 'none'` on the attachment response, and an inert `#page=` citation link.
- WP1 — `ViewMode` and `StoredKind::view_mode` with the full kind/name matrix.
- WP2 — the shared disposition helper, the `view_attachment` handler, the route, and the 200/404/413/415/HEAD tests.
- WP3 — `frame-src 'self'` in `app_csp`; the private `FrameableDocument` extension; the middleware branch; the exact-string and router-level header tests.
- WP4 — `document-viewer.ts` and `renderMarkdown` document mode with their tests.
- WP5 — app state, `DocumentViewer.svelte`, the chip controls, the citation interception and the mount point, with component tests.
- WP6 — the accessibility and three-browser gate, header captures, and a same-origin shell-framing refusal capture.
- WP7 — the architecture doc, roadmap, registry and the closure record.

## 7. Crash, cancel, error and concurrency semantics

- The route is read-only: no lock, no temp file, no store write, no schema. A crash cannot leave a partial row; a response is either the verified bytes or a typed error.
- `AttachmentStore::get` is the only read. A concurrent `DELETE` makes it fail, and the caller receives `404 attachment_not_found`; there is no partial body because `Content-Length` and the bytes are built from the same vector.
- A symlinked object, a length mismatch or a hash mismatch is a 404, never a read of the link target. The existing message is passed through, as on the download route.
- Closing the dialog aborts the Markdown fetch and unmounts the iframe, which cancels the browser's request. Two rapid opens are serialized by the request-id guard; the stale response is dropped.
- A 413 or 415 is answered before any bytes are written to the body. The client shows the typed state and keeps the Download link, which uses the unchanged route.
- The iframe cannot issue a state-changing request: it loads a GET, and the route accepts only GET/HEAD.
- A deleted attachment leaves the panel in the not-found state; the Download link then fails with the same 404. No retry loop is added.

## 8. Migration and compatibility

No schema, no migration, no portable-export change, and no new stored data. Schema stays 63 and portable format stays 11.

The download route, its disposition and its tests are unchanged; the shared helper is a refactor guarded by a byte-identical header assertion. The attachment part shape is unchanged, so an older web build keeps downloading and ignores the new route. Existing citation hrefs are unchanged, so a client without the viewer still downloads.

The CSP change is one directive in the variant that already emits `frame-src`, plus the view route's own policy. No route loses `frame-ancestors 'none'`. A future Library or research-card viewer can reuse the route without a new security decision.

## 9. Focused tests

- Allowlist: each `StoredKind` maps correctly; `.md`, `.markdown`, `.MD`, `.Md` and a trailing space are Markdown; `report.md.pdf` is PDF by kind; `report.pdf.md` is Markdown; an empty name and a Unicode name are handled; `Text` without a Markdown extension is not viewable.
- Handler: a PDF returns 200, `application/pdf`, `inline`, `nosniff`, the exact length; a `.md` returns 200 and `text/plain; charset=utf-8`; a DOCX, an XLSX, a PPTX, an opaque file, a PNG and a `.txt` each return 415 `attachment_not_viewable`; an unknown id returns 404; a Markdown file over 2 MiB returns 413 `attachment_view_too_large`; HEAD returns the same headers and no body; a non-ASCII name encodes `filename*` correctly on both routes; a tampered hash returns 404.
- Disposition refactor: the download header for an image and for a PDF is byte-identical to the pre-refactor string.
- CSP: the base policy is unchanged; the plugins-only and combined policies contain `frame-src 'self' <origins>` and no wildcard; the shell, the download route and a 415 keep `frame-ancestors 'none'`; the view route carries exactly `frame-ancestors 'self'`; the preview origin remains in the state policy; an unmarked response never gains `'self'`.
- Web helpers: the viewability matrix; URL construction with and without a page; href parsing accepts only the attachment route and a positive integer page; a relative image loses its `src` in document mode; `javascript:` and relative links lose their `href`; an external link is `_blank` with `noopener noreferrer`; a chat render is unchanged.
- Component: a PDF chip shows `Open` and `Download`; a DOCX chip shows only `Download`; opening a PDF mounts an iframe at the view URL with `#page=3`; opening Markdown fetches once, renders sanitized HTML and shows the Download link; a 415 or 413 shows the typed state and keeps Download; Escape closes and focus returns to the trigger; a modifier-click on a citation is not intercepted; a plain click on a page citation opens the panel.
- Security: no route other than the view route carries `frame-ancestors 'self'`; the view response never carries `text/html`; a `.md` containing `<script>`, `<img src=x onerror=...>` or `javascript:` produces no executable node; a same-origin iframe of `/` is refused by the shell policy.

## 10. Broad tests and verification commands

Run, in this order, from the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server
cargo test -p eggui-store
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Browser gate, on Chrome, Firefox and Safari: open a PDF chip, confirm the panel and page 1; click a `[A1 p.3]` citation and confirm page 3; press Escape and confirm focus returns to the trigger; download from the panel and compare the SHA-256 with the upload; open a Markdown file and confirm headings, a table, a code block, no relative image and an external link in a new tab; upload a DOCX and confirm no Open control; open a 2+ MiB Markdown and confirm the too-large state and the working download.

Header evidence, captured from the running server:

```sh
curl -sI http://127.0.0.1:4173/api/v1/attachments/<pdf-id>/view
curl -sI http://127.0.0.1:4173/api/v1/attachments/<pdf-id>
curl -sI http://127.0.0.1:4173/
```

The view response must carry `content-disposition: inline`, `content-type: application/pdf`, `x-content-type-options: nosniff` and `content-security-policy: frame-ancestors 'self'`; the download response and the shell must carry `frame-ancestors 'none'`. The browser console must show a `frame-ancestors` refusal when the shell is iframed from the same origin, and none when the view route is iframed.

This plan is blocked, so none of these commands has been run for M006; the list is the gate the implementation must satisfy.

## 11. Documentation

`architecture/attachments.md` gains "In-chat viewing (M006)" and a corrected line 7. The attachments roadmap adds M006 as ready under ADR-0041. The registry adds: to the attachments row, `M006 ready (ADR-0041 accepted 2026-12-05; in-chat PDF/Markdown viewer; no schema)`; a ready-plan entry, a short narrative paragraph beside the Space entry, and the future-only list, from which "in-app PDF preview" is removed and to which "DOCX/XLSX/PPTX rendering, server-side PDF rasterization, PDF annotation or editing, and in-document search" are added. The closure record is `plans/closure/attachments/006-status.md`.

## 12. Acceptance criteria

- A PDF attachment opens in a modal panel inside the chat, rendered by the browser's native viewer, with the original download still available.
- A Markdown attachment opens in the same panel, rendered by the existing sanitized pipeline, with raw HTML disabled and relative resources inert.
- A citation with `#page=N` opens the panel at page N on a plain primary click; every other click and every non-viewable file keeps the download.
- The view route returns 200 for PDF and Markdown, 404 for an unknown or tampered id, 415 for every other kind, and 413 for Markdown over 2 MiB.
- Only the view response carries `frame-ancestors 'self'`; the shell, the download route, the view route's own errors and every other response keep `frame-ancestors 'none'`.
- The app policy keeps the widget and preview origins in `frame-src` and adds `'self'`; the shell still refuses to be framed.
- No new dependency, origin, listener, schema, migration or export change; the download route and the part shape are unchanged.
- All gates in §10 pass, with three-browser captures and the header evidence recorded in the closure record.

## 13. Stop conditions

Stop for: a view response that is not PDF or plain text; an Office container, image or opaque file served inline; any route other than the view route losing `frame-ancestors 'none'`; a client-controlled CSP opt-in; a wildcard `frame-src`; a new origin or listener; a bundled PDF renderer or a new dependency; a schema or export change; a change to the download route's behavior; document JavaScript; a view path that bypasses `AttachmentStore::get`; or a Markdown render with raw HTML enabled.

## 14. Closure and handoff

Closure requires `plans/closure/attachments/006-status.md` with a requirements-to-evidence matrix, the exact commands and results, the header captures, the three-browser screenshots of a PDF at page 3 and a rendered Markdown file, the sanitizer and relative-resource evidence, the 404/413/415 matrix, and known risks: the native viewer differs across browsers and may fall back to a download; Safari and Firefox will not match Chrome's UI; there is no Range support; Markdown over 2 MiB is download-only; and the view route is a second read path that must keep the same verification as the download route. Then update the roadmap and registry and promote any dependent plan.
