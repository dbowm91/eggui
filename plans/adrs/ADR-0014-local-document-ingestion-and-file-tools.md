# ADR-0014 — Local document ingestion, capability metadata and read-only file tools

Status: accepted (2026-11-09). Owner decisions: raise attachment limits to 25 MiB per file and 64 MiB per request; extract text-layer PDFs only; ground answers with lexically retrieved chunks rather than whole documents; do not maintain a curated model-capability list; include a model-callable file-reading tool. Authorizes Attachments M002–M004. It does not change ordinary web search, deep research, memory, the provider-facing search tool allowlist, or the loopback-only Eggsearch boundary.

Related: [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0002](ADR-0002-narrow-eggsearch-tool-loop.md), [ADR-0009](ADR-0009-adaptive-web-search-budgets-and-search-subagent.md), [ADR-0010](ADR-0010-in-chat-charts-widgets-and-plugins.md), [Attachments M002](../implementation/attachments/002-attachment-upload-and-capabilities.md), [Attachments M003](../implementation/attachments/003-document-extraction-and-lexical-grounding.md), [Attachments M004](../implementation/attachments/004-read-only-file-tools.md), `architecture/attachments.md`.

## Context

Attachments M001 shipped a secure local object store, a composer picker/drop path, retained download cards and capability-gated image dispatch. Its own closure records the limits that now define the dysfunction: non-image files remain local and are never inserted into provider prompts; images are sent only for exact `connection_id:model_id` entries in `EGGUI_VISION_MODELS`; objects are capped at 768 KiB; and extraction, OCR and Office/PDF parsing were explicitly deferred.

The result is a feature that accepts a file, shows a chip and then either rejects it or does nothing useful:

- CSV, Markdown and Office vendor media types are rejected by the JSON-only state-changing-request middleware with `State-changing requests must use application/json`; JSON is rejected because the declared type does not equal the sniffed `text/plain`; the file picker also greys those formats out.
- A stored PDF contributes zero provider tokens: the profile path excludes `application/pdf`, and provider content emits only image parts.
- A stored text file contributes at most a five-row, 8 KiB tabular profile with 200-character cells, and only when the conversation's unrelated `model_ui` flag is on.
- A screenshot larger than 768 KiB fails with a byte-limit error; an image under the limit is rejected at send time because no vision model is qualified by default.
- Non-ASCII filenames throw in the browser (`X-Eggui-Filename` is a ByteString) and are stripped to ASCII on the server.

The owner has decided that attachments must become useful local documents, not only provider-native images. The persistent constraints are: no cloud parsing, no vector database or embeddings, no arbitrary code execution, no remote file fetch, and no hardcoded model catalogue because the provider landscape changes faster than this repository can curate.

## Alternatives

1. **Keep the image-only contract and relabel the UI.** Rejected: the owner explicitly wants document attachment to work, and the current picker already advertises PDF and text files.
2. **Send provider-native document blocks (`document`, `input_file`).** Rejected as the primary path: EggUI connects to arbitrary OpenAI-compatible endpoints, Anthropic document blocks do not accept `.docx`/`.xlsx` ([Files API](https://platform.claude.com/docs/en/build-with-claude/files)), and OpenAI file inputs are Responses-only ([file inputs](https://developers.openai.com/api/docs/guides/file-inputs)). Local extraction is the only portable representation.
3. **Bake a curated vision/file model table.** Rejected by the owner: maintenance burden and catalogue churn. Capability must come from provider metadata, an explicit owner override, or the existing environment qualification — with an honest `unknown` state.
4. **Full document RAG with embeddings and a vector store.** Rejected: the registry withholds authorization for complex document RAG, SQLite FTS5 already provides BM25 ranking, and the Memory line demonstrated that lexical retrieval is adequate before a measured semantic gap.
5. **Render scanned PDF pages to images and use OCR now.** Rejected for this line: it adds a native PDF renderer, an OCR engine and per-page vision cost. Text-layer extraction ships first; a scanned PDF is reported as having no extractable text.
6. **Local extraction, lexical chunk grounding, explicit capability resolution, and bounded read-only file tools.** Chosen.

## Decision

### Upload contract

The sniffed content kind is authoritative; the declared `Content-Type` is a hint, never an equality check. The store classifies bytes into `image_png`, `image_jpeg`, `image_gif`, `image_webp`, `pdf`, `text`, `docx`, `xlsx`, `pptx`, or `opaque`. HTML, XHTML and SVG remain active content and are rejected. Office containers are detected by ZIP magic plus container metadata or extension and stored as `application/octet-stream`; they are never served inline.

Limits: 25 MiB per file, 64 MiB per request, eight files per message, 512 objects and 1 GiB total per data directory. Filenames are UTF-8, up to 120 characters, stripped of control characters and path separators. The upload route uses a percent-encoded `X-Eggui-Filename`; multipart is the fallback if the browser cannot deliver that header. Error mapping is `413` for size, `415` for an unsupported or active type, and `422` for corrupt content that passed sniffing. Treating the declared type as advisory follows the [OWASP File Upload Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/File_Upload_Cheat_Sheet.html); size and type failures use [413](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/413) and [415](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/415).

### Extraction and grounding

Text extraction runs locally in Rust for text, Markdown, CSV/TSV, JSON, PDF text layers, DOCX and XLSX. It is bounded by pages, characters, chunks, time, ZIP entries and uncompressed bytes. Extracted text and chunks are derived data: they are stored in SQLite, never exported in portable bundles, and rebuilt when the extractor version changes. PDF page anchors are preserved; a PDF without a text layer is `text_unavailable`, not an empty success.

Retrieval is lexical: FTS5 BM25 over page-anchored chunks, with CJK-aware token normalization, no embeddings and no vector store. The newest three ready documents contribute at most six chunks and 12,000 characters to a run. A document manifest lists every attachment in the branch, including those not grounded and those whose extraction failed.

Attachment content is untrusted data. It is delivered as a separate user-role data block (JSON-encoded) for inline grounding, or as a `tool`-role result when the file tools are used. It is never placed in a system instruction. The system prompt states the policy; the data block states its provenance and truncation.

### Capability metadata

Image capability is resolved per `connection_id:model_id` in this order:

1. an explicit owner override in Settings;
2. the existing `EGGUI_VISION_MODELS` environment qualification;
3. provider metadata read opportunistically from the model list (`architecture.input_modalities`, or a `capabilities` array containing `vision`);
4. `unknown`.

`unknown` blocks image attachment with an actionable Settings message. There is no built-in model list, family glob, or model-name heuristic. The server resolves the same capability at send time; the model picker and composer only present the result. File/text grounding does not need a capability gate because extraction produces text that every chat model can receive.

### Read-only file tools

M004 adds exactly three provider-facing tools, and no others:

- `list_attachments` — list branch attachments with IDs, names, kinds, page counts, extraction state and grounded status.
- `search_attachments` — lexical search over extracted chunks, optionally scoped to one attachment, returning cited page-bounded excerpts.
- `read_attachment` — read a bounded page range or character window from one attachment, with `truncated` and continuation metadata.

Tools are advertised only when the selected branch contains at least one ready attachment, only in ordinary chat, and never in deep research. They are read-only, local, branch-scoped by opaque attachment ID, and budgeted separately: at most six calls, 12,000 characters per call and 36,000 characters per run. They count toward the existing tool-call budget but add no provider request budget. Unknown IDs, unready attachments, missing text layers and exhausted budgets return a tool error and never fail the run.

## Consequences

Positive: the composer accepts the formats users actually attach; PDFs and text files reach the model; answers can cite pages; image sending becomes discoverable and truthful; a malformed or hostile document cannot execute, escape the branch, or silently leave the conversation; and no model catalogue needs curation.

Negative: schema 18 and the extraction migration add two migrations and a derived index; extraction adds CPU work and a new failure class; lexical retrieval is less capable than embeddings on paraphrased questions; text-layer-only PDF support will disappoint users with scanned documents; the 25 MiB cap still rejects large media; and the three file tools consume context and tool-call budget.

## Compatibility and boundaries

- Schema 18 rebuilds `attachments` with a 25 MiB byte check and a `kind` column; the extraction migration adds `attachment_documents`, `attachment_chunks` and their FTS index. The extraction migration was originally planned as schema 19; [ADR-0015](ADR-0015-owner-scheduled-tasks-and-notifications.md) and [ADR-0016](ADR-0016-local-asset-library.md) now occupy schema 19 and 20, so extraction is schema 21. Existing attachment IDs, message references, hashes and bytes remain valid.
- Export format is unchanged: attachment bytes and derived extraction text are not exported; import still requires the local object store and now tolerates a missing derived index by rebuilding it.
- Existing `EGGUI_VISION_MODELS` configurations keep working; owner overrides take precedence.
- The provider wire contract gains only optional model fields and optional attachment metadata. Existing messages and runs remain valid.
- No OCR, page-image rendering, provider-native document blocks, vector search, embeddings, cloud parsing, remote file fetch, repository clone, code execution, arbitrary MCP, deep-research attachments, or per-model context-window policy.
- Affected subsystems: Attachments (upload, extraction, retrieval, tools), Persistence (schema 18/21), Provider connectivity (model metadata), Chat UX (composer, attachment states, citations), Web UI (Settings capability overrides, attachment cards), Local operations (storage quota and GC).

## Verification

Attachments M002 must prove the type matrix, Unicode filenames, size boundaries, the schema-18 rebuild with populated foreign keys, capability precedence, stale-chip recovery, and browser picker/drop/paste behavior. Attachments M003 must prove per-page PDF extraction, scanned-PDF honesty, Office/CSV/JSON fixtures, chunk caps, FTS ranking, CJK matching, prompt-injection containment, and page citations. Attachments M004 must prove tool advertisement conditions, branch scoping, budgets, JSON escaping, and a browser tool-call round trip. No quality claim is accepted without these measurements.
