# Attachments Roadmap

Status: M001–M004 closed under ADR-0014; schema 21 is frozen. M003 is schema 21 because Scheduled Tasks M001 (schema 19) and Library M001 (schema 20) precede it. [M005](../implementation/attachments/005-document-authoring-and-editing.md) is **ready**: local document authoring and editing, no schema, additive within the ADR-0014 boundary.
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, [ADR-0001](../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0014](../adrs/ADR-0014-local-document-ingestion-and-file-tools.md).

## Owner / invariants

Own local file ingestion, hash-based/confined storage, MIME verification, image/file UI affordances, quota enforcement, local document extraction, lexical attachment retrieval, capability metadata and message-to-attachment references. Never assume provider multimodal support; never transmit unsupported files silently, store arbitrary paths, or allow executable/browser-active uploads to run. Extracted text is derived, rebuildable, never exported, and always treated as untrusted data.

## State and milestones

**M001 — Bounded attachments and capability-gated image message path** (capability; closed). Upload/preview/remove images and basic files, attach to immutable message parts, support images only on explicitly qualified multimodal provider paths. Files not natively understood by a model remained downloadable local attachments. Attachment bytes remain deferred from JSON portability until a consistent Local Ops backup contract exists. See `plans/closure/attachments/001-status.md`.

**M002 — Working uploads, honest limits and explicit image capability** (capability; closed). Sniffed-kind classification, a 25 MiB/64 MiB upload envelope, schema 18, Unicode filenames, correct `413/415/422` mapping, parallel/abortable uploads, window drop and paste, attach-before-chat and attachment-only send, stale-chip recovery, provider-metadata plus owner-override image capability with no curated model list, storage quota and orphan GC. See [the M002 closure record](../closure/attachments/002-status.md).

**M003 — Local extraction, lexical grounding and page citations** (capability; closed). Schema 21. Schema 21, bounded local extraction for text/Markdown/CSV/TSV/JSON/PDF text layers/DOCX/XLSX, page-anchored chunks, FTS5 BM25 retrieval with CJK normalization, aliases, a 12,000-character grounding block in untrusted user data, honest `text_unavailable` handling and citation links. No OCR, embeddings or vector store. See [the M003 plan](../implementation/attachments/003-document-extraction-and-lexical-grounding.md).

**M004 — Read-only file tools** (capability; closed). `list_attachments`, `search_attachments` and `read_attachment` as provider-facing functions, advertised only for a branch with attachments and only in ordinary chat; branch-scoped, JSON-contained `tool` results, six calls/36,000 characters per run, and a Settings opt-out. No writes, OCR, grep, network or deep-research access. See [the M004 plan](../implementation/attachments/004-read-only-file-tools.md).

**M005 — Document authoring and editing** (capability; ready). `write_document` and `edit_document` produce DOCX, XLSX, PPTX (reference fill) and Markdown locally from Markdown and structured data, with no network, process, LibreOffice or code execution. DOCX/XLSX editing is preservation-first; a generated document is an attachment plus a Library asset rendered by a new `document` message part. Per run: 4 documents, 2 MiB each, 8 MiB total, 120 s CPU each. No schema. See [the M005 plan](../implementation/attachments/005-document-authoring-and-editing.md).

## Acceptance / risks

Multipart limits, content sniffing, image size/dimension limits, safe filenames, file URL isolation, garbage-collection safety, capability negatives and restart consistency must stay verified. The M002–M004 line adds schema 18 and 21 migrations (19 and 20 are owned by the scheduled-task and library lines), a local extraction pipeline, a derived FTS index, capability precedence and a new provider-facing tool surface; each needs its own closure record and browser evidence. M002, Scheduled Tasks M001, Library M001, M003 and M004 are closed. Promote each only after the preceding closure record exists. M005 adds the write side with no schema; its acceptance is a licence audit, OOXML safety negatives, a preservation assertion for edits and a browser capture of the card. General OCR, scanned-PDF recovery, PPTX extraction, embeddings, provider-native document blocks and deep-research attachments remain out of scope.
