# Library Roadmap

Status: M001 closed at schema 20 under [ADR-0016](../adrs/ADR-0016-local-asset-library.md); see [the closure record](../closure/library/001-status.md). M002 is future, not authorized.

Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, [ADR-0001](../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0014](../adrs/ADR-0014-local-document-ingestion-and-file-tools.md), [ADR-0016](../adrs/ADR-0016-local-asset-library.md).

## Owner / invariants

Own one durable Library row per existing attachment, with origin, display kind, title, source, favorite and trash state. Bytes remain in the existing AttachmentStore; there is no second blob store. A sent file or generated research PDF is saved automatically; a merely dropped, never-sent upload is not. Deleting a chat never deletes a saved asset. Deleting an asset never breaks a message that still references the bytes. A trash row still counts as a reference and still counts toward storage. Library assets are local, owner-only, and never fetched from or uploaded to a cloud service. The Library is not a document-extraction or OCR surface; that is the separate Attachments M003 line.

## State and milestones

**M001 — Asset capture and the Library page** (capability; closed). Schema 20. `library_assets` with `uploaded`/`generated` origin, display kinds, source conversation/run, favorite and soft-delete; automatic capture at message commit and research-PDF registration; migration and startup backfill for historical sent files and research PDFs; list/search/filter/detail APIs; storage summary; a `/library` route and sidebar entry; image thumbnails, file-type cards, download, source-chat link, favorite, trash/restore/purge and empty-trash; direct upload and drag-in; "Add from library" and "Use in chat" without re-uploading; Library-aware attachment reference checks and GC. See [the M001 plan](../implementation/library/001-asset-capture-and-library.md).

**M002 — Portability and richer artifacts** (future; blocked on M001 and a new ADR). Export/import format 8 for Library metadata with explicit attachment-byte semantics; multi-select and zip download; in-app PDF preview; rename and folders; chart SVG/PNG and widget-data exports as generated assets; optional generated-image capture if EggUI ever gains an image-generation path. Cloud-drive connectors, sharing and public links are not authorized by this line.

## Acceptance / risks

Capture must be idempotent: a send, a retry, an import and a startup sweep must never create two assets for one attachment. Conversation deletion must keep the asset; asset purge must keep message-referenced bytes. The attachment DELETE endpoint must return a conflict for a saved asset, and the composer must not try to DELETE a Library-sourced pending chip. The trash must be recoverable and must free storage only on purge. Search must handle Unicode filenames from M002. The migration must backfill from both `message_attachments` and completed `research_paper` events without deleting anything. Known limits at M001 closure: no portable export, no multi-file download, no PDF preview, no server-side thumbnail transcode, no folders, no sharing, no cloud connectors, and no generated-image pipeline.
