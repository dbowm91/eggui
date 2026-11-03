# Attachments Milestone 001 — Bounded uploads and capability-gated image messages

Status: closed

Repository baseline: `fc5e5a9627e8ee591f0709adc93d44ec7c62b302` (uncommitted runtime; Foundation, Provider, Persistence M001/M002, Chat M001/M002 closed).

Source roadmap: `plans/subsystems/attachments-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

Primary class: capability

## 1. Objective

Allow users to attach local images and files to chats, preview/remove them, preserve references and send images only through confirmed model-compatible APIs.

## 2. Readiness and dependencies

HARD: Chat M001 and Persistence M001 are closed. Provider M001 is closed. Persistence M002 is closed; attachment bytes remain outside JSON export pending an attachment-aware portability contract.

## 3. Current implementation evidence

Upload/object storage, typed message attachment parts and model dispatch are implemented in `crates/eggui-server/src/main.rs`; SQLite migration v4 persists attachment metadata and message references. The composer supports picker and drop, progress/error feedback, removal and retained preview/download cards. Image bytes are sent only for model IDs explicitly qualified by `EGGUI_VISION_MODELS`. Eggserve static serving remains read-only. PDF extraction is outside this milestone.

## 4. Invariants that must not regress

Upload count/bytes/MIME/dimension limits, canonical parent confinement, atomic temp-file publication, no symlink/path traversal access, attachment references only by opaque IDs, content-hash integrity, model capability checks, no blind remote URL fetch, no executable file rendering.

## 5. Scope

IN: local image/file upload, previews and deletion, persisted metadata, app-server attachment reads, image-to-supported-model serialization, failed upload cleanup and orphan GC. OUT: PDF parsing/OCR, spreadsheets, knowledge-base indexing, image generation, arbitrary model file tool semantics.

## 6. Required production changes

Add attachment metadata with content hash and declared/detected MIME, original display name, bytes and ownership, file content in private data dir; use write-temp+fsync/rename as appropriate and bounded streaming requests. Allow image types known-safe for display; force download/content-disposition for unsafe types such as SVG/HTML. Image message DTO references stable attachment IDs; server builds provider-specific inline image payload only if capability verified and size limits satisfied. Blob access requires same-origin/Host policy and ID authorization, not arbitrary path argument. Garbage collection delayed until no committed/draft/run reference remains.

## 7. Ordered work packages

### Work package A — confined object store

Required changes: Implement upload/read/delete endpoints and atomic content-hash storage, metadata, caps and error mapping.

Acceptance evidence: Traversal/symlink/oversize/malicious MIME fixtures are rejected; no orphan persists after failed write.

### Work package B — composer/display

Required changes: Drag/drop and picker, preview, upload progress/errors, remove before send, retained attachment cards in message history.

Acceptance evidence: Image and non-image file attach/navigation/reload browser flows work on desktop/mobile.

### Work package C — model dispatch gating

Required changes: Capability metadata, image-only opt-in serialization with normalized provider errors, guard for models with no image support.

Acceptance evidence: Supported vision mock sees expected bytes and metadata; text-only model rejects before upstream dispatch without dropping local file.

## 8. Failure, cancellation, restart and contention semantics

Abort upload stops writing and removes unpublished temp files. Crash between file and DB publication reconciles orphan candidates safely. Deleting a conversation cannot delete an object referenced by another version. Provider refusal leaves local draft and attachment intact. Content sniffing cannot rely on extension alone.

## 9. Compatibility and migration

Add metadata tables to versioned SQLite. No migration of existing messages to fake attachments; old text-only messages continue unchanged. Export/import attached bytes deferred until consistent Local Ops contract is implemented.

## 10. Required tests

Upload size/count/linearity, image dimension bombs, content sniff bypass, ZIP/HTML/SVG download safety, path traversal and symlink races, interrupted upload cleanup, GC with shared references, vision/text-only models, browser drag/drop keyboard and restart tests.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run. Run the focused suites as the workspace introduces them, then the broad gate; document environment exceptions.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
# browser upload and model-capability E2E
```

## 12. Documentation updates

architecture/attachments.md, file type/size policy, privacy cautions, model modality support, registry.

## 13. Acceptance criteria

Owner uploads/previews an image, sends to a qualified vision model and retrieves it after restart; a text-only model explicitly refuses incompatible send; arbitrary files remain local downloadables, not silently interpreted.

## 14. Stop conditions

If a provider cannot verify multimodal support, do not send attachment bytes speculatively. Never weaken confinement for UX convenience.

## 15. Closure evidence required

Security negative test results, resource-cap metrics, crash/GC test evidence, browser screenshots for preview and refusal, exact run commands.

## 16. Handoff notes

Prefer limited formats initially over general-purpose document ingestion.

Closure evidence: `plans/closure/attachments/001-status.md`. Attachment-byte backup/restore remains owned by Local Ops M001.
