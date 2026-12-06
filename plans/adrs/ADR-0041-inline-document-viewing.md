# ADR-0041 — Inline document viewing in the chat surface

Status: **accepted** (2026-12-05 by owner direction). Authorizes Attachments M006 only. It reverses one rule — that every non-image attachment, PDFs included, is served only as a forced download — and only for PDF and Markdown. It does not authorize Office rendering or conversion, PDF editing or annotation, a bundled PDF renderer, server-side rasterization, a second origin or listener, public document links, or any change to attachment storage, the extraction pipeline, the read-only file tools, or the portable export.

Related: [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md) (local-first, loopback only), [ADR-0014](ADR-0014-local-document-ingestion-and-file-tools.md) (ingestion, Office containers never served inline), [ADR-0016](ADR-0016-local-asset-library.md) (Library cards and download), [Attachments M006](../implementation/attachments/006-in-chat-document-viewer.md), `architecture/attachments.md`.

## Context

EggUI stores PDFs and Markdown, extracts their text, cites their pages, and offers a download. There is no way to read one inside the app.

- `read_attachment` serves images inline and every other kind with `Content-Disposition: attachment` (`crates/eggui-server/src/main.rs:3051`). The rule is recorded at `architecture/attachments.md:7`: every non-image file, "including PDFs, is a forced download".
- The message chip is a download anchor (`web/src/lib/components/chat/MessageItem.svelte:148`). Clicking a PDF saves it.
- Citations are generated as links to `/api/v1/attachments/{id}#page=3` (`web/src/lib/attachment-citations.ts:23`). The fragment cannot reach a viewer, because the response is a forced download; the page citation is inert.
- Two controls independently refuse a same-origin frame. `with_security_headers` overwrites the `Content-Security-Policy` on every response (`crates/eggui-server/src/main.rs:19366`), and the app policy ends with `frame-ancestors 'none'` (`crates/eggui-server/src/plugins.rs:2277`). When plugin widgets or coding previews are enabled, `app_csp` emits a `frame-src` that names only those exact loopback origins (`plugins.rs:2295`); an explicit `frame-src` replaces the `default-src 'self'` fallback, so a same-origin document is refused there too. The router has no view route (`main.rs:1217`), and no `X-Frame-Options` is set anywhere.

ADR-0014 chose forced downloads deliberately: Office containers were the active-content risk and there was no viewer. The owner now wants to read an attached PDF or Markdown in the chat, as ChatGPT does, while keeping download. The risk that motivated the original rule — active content in the app origin — is unchanged and must stay blocked. A PDF is not HTML, and the browser's native viewer renders it in an isolated internal viewer with document JavaScript disabled. Markdown can be rendered by the pipeline the chat already uses, which disables raw HTML and sanitizes the result (`web/src/lib/markdown.ts:36`, `:115`).

## Alternatives

1. **Keep download-only.** Rejected: the citation fragment already promises a page target, and reading the file that was just attached is the base case for attachments.
2. **Bundle pdf.js and render into a canvas.** Rejected: a new dependency and worker/CSP surface, a second renderer to maintain for every release, and every target browser already ships a viewer. Text selection, in-document search and accessibility would become bespoke problems.
3. **Rasterize pages on the server into images.** Rejected: adds a PDF renderer, a page-image cache and another image-serving path, and drifts into the page-image/OCR work ADR-0014 excludes. It would ship before any measured need.
4. **Serve documents from a separate loopback origin.** Rejected: a second listener with its own lifecycle, host checks and CSP wiring, for no security gain over `frame-ancestors 'self'`. The point is that the app, and only the app, may frame the document.
5. **Open a `blob:` URL in a new tab.** Rejected: a fresh opaque origin, a duplicate of the bytes in memory, a lost app navigation, and the page fragment still has to be applied by hand.
6. **A dedicated view route, the native viewer, and a typed CSP exception.** Chosen.

## Decision

### The view route

Add `GET` and `HEAD /api/v1/attachments/{id}/view`. It reads the same verified object as the download route — `AttachmentStore::get` (`main.rs:2094`) rejects a symlink, a wrong byte length or a SHA-256 mismatch — and never accepts a path, a URL or a byte range.

The allowlist is decided from the sniffed kind and the display name, never from the declared `Content-Type`:

| Kind | Name | Response |
|---|---|---|
| `pdf` | any | `200`, `application/pdf`, `Content-Disposition: inline` |
| `text` | ends with `.md` or `.markdown`, case-insensitive | `200`, `text/plain; charset=utf-8`, `inline` |
| any other | any | `415 attachment_not_viewable` |
| `text` with a Markdown name | any | `413 attachment_view_too_large` above 2 MiB |

Everything else — DOCX, XLSX, PPTX, opaque bytes, images, and text that is not Markdown — keeps the download route. The 2 MiB cap applies only to the text response; a PDF is bounded by the existing 25 MiB upload cap. `X-Content-Type-Options: nosniff` is sent, as on every response. No `Cache-Control` change and no `Range` support in this milestone: the viewer loads the whole object.

`GET /api/v1/attachments/{id}` keeps its exact behavior, including the `attachment` disposition for every non-image. It remains the download and the fallback.

### The framing exception

The view response is the only response in the router that may be framed, and only by the same origin. The handler marks the response with a private typed extension; `with_security_headers` reads that extension and sends `Content-Security-Policy: frame-ancestors 'self'` instead of the app policy. No path matching and no string replacement. No other route can opt in, because the extension is constructed only by the view handler. Every other response keeps the app policy, whose `frame-ancestors 'none'` is unchanged — including the app shell, so the shell still refuses to be framed even though the shell may now frame the document.

Because an explicit `frame-src` replaces the `default-src 'self'` fallback, `plugins::app_csp` adds `'self'` to the directive when it emits one: `frame-src 'self' <widget and preview origins>`. With no widget or preview origin, the base policy is unchanged and `frame-src` continues to fall back to `default-src 'self'`. No new origin, listener or port exists.

### Client rendering

The web client gets a modal document panel, not a new page. For a PDF it mounts an iframe at the view URL, with the `#page=N` fragment when a citation supplied one. For Markdown it fetches the view URL as text and renders it with the existing `markdown-it` + DOMPurify pipeline in a document mode that drops relative image sources and non-`http(s)` links, keeps external links `target="_blank" rel="noopener noreferrer"`, and leaves raw HTML disabled. The browser's viewer supplies zoom, search and print for PDFs.

The chip keeps a download control for every file and adds an open control only where a viewer exists. A citation click is intercepted only for an unmodified left click on a citation that carries a page target; every other case — modifier-click, a citation without a page, a non-viewable file, JavaScript failure — keeps the existing link and downloads.

### Boundaries

No pdf.js, WebAssembly PDF renderer, server rasterization, OCR, Office rendering or conversion, PDF editing, annotation, comments or forms, our own in-document search, public or shared document links, non-loopback exposure, new dependency, schema change, or portable-export change. Library and deep-research cards keep their current download affordance; reusing this route there is a later decision.

## Consequences

Positive: a PDF and a Markdown file can be read where they are cited; the `#page=` citation finally resolves to a page; the download path is untouched; and the security boundary is explicit, typed and testable. The change is small: one handler, one route, one typed extension, one CSP directive and one client panel.

Negative: the app CSP now permits framing same-origin documents. That is deliberate and bounded — the framed document must itself allow the app via `frame-ancestors 'self'`, and the shell continues to refuse framing. The native PDF viewer differs across browsers, so Safari and Firefox will not match Chrome's UI, and a browser without an internal viewer falls back to a download even inside the panel. The view route is a second read path over the same store and must keep the same verification. Markdown larger than 2 MiB is download-only.

## Compatibility and boundaries

- No migration, no schema version change (63), no portable-format change (11).
- The attachment part shape is unchanged: `{type, attachment_id, name, media_type, bytes}`.
- The download route, its headers and its tests are unchanged; the disposition encoding is factored into a shared helper so the two routes cannot drift.
- Existing citation anchors keep their current `href`; the viewer enhances them and leaves a working fallback.
- `frame-src 'self'` changes only the app-policy variant that already emits `frame-src`; the base policy string is unchanged.
- Affected subsystems: Attachments (serving), Web UI (chips, citations, dialog), Chat UX (modal layering and focus), Security (CSP).

## Verification

Attachments M006 must prove: the disposition and content-type matrix for each kind; the 404, 415 and 413 paths; that the view response is the only one carrying `frame-ancestors 'self'`, and that the shell, the download route and an arbitrary API route keep `'none'`; that the plugin and preview origins still appear in `frame-src` alongside `'self'`; that a same-origin iframe of the shell is refused; that Markdown is sanitized with raw HTML disabled and relative resources inert; and three-browser captures of a PDF opened at page 3 and a rendered Markdown file, with the download fallback. No claim of support without those measurements.
