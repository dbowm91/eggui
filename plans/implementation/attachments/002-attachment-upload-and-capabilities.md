# Attachments M002 — Working uploads, honest limits and explicit image capability

Status: **closed** — see [the M002 closure record](../../closure/attachments/002-status.md). Schema 18, sniffed upload kinds, 25 MiB limits, composer upload states, capability overrides and storage/GC. Depends on [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md).

Repository baseline: `87c3c58` with uncommitted Memory M005–M008 work in the tree and schema 17. Do not stage, rewrite or revert that work. Attachments M001 is closed at `7585d30`; [its closure](../../closure/attachments/001-status.md) remains historical evidence.

Source roadmap: [attachments-roadmap](../../subsystems/attachments-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md), [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md).

Primary class: capability

## 1. Objective

Make Attach files do what its label promises. A user can pick, drop or paste a common document, see an honest per-file state, send it with or without text, and receive a clear explanation when the selected model cannot accept an image. The server stores the file safely, reports the right HTTP error, and never silently accepts a file that the rest of the pipeline cannot use.

This milestone fixes the upload and capability surface only. Document text extraction, grounding and file tools are [M003](003-document-extraction-and-lexical-grounding.md) and [M004](004-read-only-file-tools.md).

## 2. Readiness and dependencies

HARD: Attachments M001 closed; ADR-0014 accepted. INTERFACE: schema 17 in the current working tree (M002 adds schema 18); the `Attachment` message-part shape stays `{type, attachment_id, name, media_type, bytes}` with additive fields only. SOFT: none. OPERATIONAL: a Chromium browser gate; the Playwright fixture provider must be able to report a fixed model list with and without `architecture.input_modalities`.

M003 consumes the `kind` column and the raised limits. M004 consumes M003's chunk index. Neither is a hard dependency for M002.

## 3. Inspected current-state evidence

- `crates/eggui-server/src/main.rs:665` caps every object at 768 KiB; `:670` returns "Attachment must be between 1 byte and 768 KiB."; `:667-668` cap the store at 256 objects and 128 MiB.
- `crates/eggui-store/migrations/0004_attachments.sql:5` bakes the same cap into `CHECK(byte_length BETWEEN 1 AND 786432)`, so a constant change alone would fail at the database.
- `crates/eggui-server/src/main.rs:8402-8423` rejects every state-changing request whose `Content-Type` is not JSON, with an attachment-only allowlist of PNG/JPEG/GIF/WebP/PDF/`text/plain`/octet-stream. CSV, Markdown, DOCX, XLSX and PPTX therefore receive `415` with the message "State-changing requests must use application/json."
- `crates/eggui-server/src/main.rs:861-887` requires the declared media type to equal the sniffed type. A browser-declared `application/json` sniffs as `text/plain` and receives `400` with "Declared media type does not match the uploaded content."
- `crates/eggui-server/src/main.rs:844-859` filters filenames to ASCII; `报告.pdf` becomes `.pdf` and `résumé.pdf` becomes `rsum.pdf`.
- `web/src/lib/api.ts:504-518` sends the raw filename in `X-Eggui-Filename`; XHR header values are ByteStrings, so any code point above U+00FF throws before the request is sent.
- `web/src/lib/components/chat/Composer.svelte:239` greys out CSV, Markdown, JSON, DOCX and XLSX in the picker; `:232-243` renders the input only when a conversation exists; `:141-143` handles drag events only on the composer.
- `web/src/lib/app-state.svelte.ts:2099-2117` uploads sequentially with no count check and returns early without a conversation; `:2130-2140` removes a chip only after a successful `DELETE`; `:468-474` requires non-empty text to send.
- `crates/eggui-server/src/main.rs:8141-8164` qualifies images only through `EGGUI_VISION_MODELS`; there is no Settings field, and the browser gate injects a test wildcard at `web/playwright.config.ts:43`.
- `crates/eggui-server/src/main.rs:621-657` reconciles only object files against registered IDs; it never deletes unreferenced metadata rows. `crates/eggui-store/src/lib.rs:3735-3778` deletes a conversation without pruning attachments, and `:4024-4033` treats every `attachments` row as live.
- `web/e2e/foundation.spec.ts:415-461` proves the current contract: a text attachment is uploaded and rendered, but no assertion checks that its content reaches the model; the image path succeeds only under the injected wildcard.

Measured locally with throwaway replicas of the gate and the filename sanitizer: `.txt`, PNG/JPEG/GIF/WebP, PDF and octet-stream succeed; `.csv`, `.md`, `.xlsx`, `.docx` and `.zip` return 415; `.json` returns 400; CJK names throw; accented names are stripped.

## 4. Invariants and non-goals

Invariants: content sniffing is authoritative; HTML/XHTML/SVG remain rejected; objects stay outside the web root with UUID paths, 0700/0600 permissions, sha256 integrity and atomic publication; non-image responses stay forced downloads with `nosniff`; message attachment references stay immutable and opaque; deletion is refused while a message references an object; the provider never receives a file it cannot consume; no secret enters a plan, log, export or screenshot.

Non-goals: text extraction, PDF parsing, OCR, chunking, grounding, file tools (M003/M004); provider-native document blocks; a curated model-capability list; image downscaling or transcoding; deduplication by content hash; remote upload or sync; per-model context-window policy; changing the eight-file message limit.

## 5. Expected changes

Storage: schema 18 rebuilds `attachments` with `MAX_BYTES` 25 MiB and a `kind` column whose values are `image_png`, `image_jpeg`, `image_gif`, `image_webp`, `pdf`, `text`, `docx`, `xlsx`, `pptx`, `opaque`; adds `attachments_created` for GC. `message_attachments`, hashes, IDs and bytes are preserved.

Protocol: `POST /api/v1/attachments` accepts a raw body with a percent-encoded `X-Eggui-Filename: <percent-encoded UTF-8>`; `Content-Type` is a hint. Returns `201` with `{id,name,media_type,bytes,sha256,kind,extraction:null}`. Errors: `413` size, `415` active/unsupported type, `422` corrupt image/PDF, `400` empty body. `GET /api/v1/attachments/{id}/meta` returns the record plus extraction summary and no bytes. `GET /api/v1/attachments/storage` returns `{objects,bytes,oldest_ms,limit_objects,limit_bytes}`. `POST /api/v1/attachments/gc` removes unreferenced objects older than 24 hours and returns the same summary.

Settings: `attachment_capabilities` is a JSON object keyed by connection id and model id, with values `images_allowed` or `images_blocked`. `GET/PATCH /api/v1/settings` round-trip it with a 64 KiB cap. The model-list response adds optional `input_modalities`, `image_capability` (`allowed|blocked|unknown`) and `capability_source` (`owner|env|provider|unknown`).

Runtime limits: the Eggserve runtime body ceiling rises to 64 MiB; a router-wide `DefaultBodyLimit` of 1 MiB preserves the JSON-route cap; the attachments route overrides to 64 MiB. `DefaultBodyLimit` on `/api/v1/import` stays 32 MiB.

Security: filenames are display-only; storage still uses UUIDs. Unicode names are preserved but control characters, bidi controls, NUL and path separators are removed. Office and opaque files are served as forced downloads. Capability is resolved server-side at send time; a client cannot bypass it.

## 6. Ordered work packages

### A — Sniffed-kind classifier and upload contract

Replace the equality check with a `StoredKind` classifier in `crates/eggui-server/src/main.rs`: magic bytes first, extension/container metadata second, declared type only as a hint. Detect ZIP-based Office by `PK\x03\x04` plus `[Content_Types].xml` or the extension; store as `application/octet-stream`. Keep the active-content rejection for declared or sniffed HTML/XHTML/SVG. Decode `X-Eggui-Filename` with `url::form_urlencoded`; keep raw fallback for old clients. Implement `safe_attachment_name` as Unicode-preserving sanitation with a 120-character cap.

Exempt `/api/v1/attachments` from the JSON-only middleware by route, not by extending its allowlist. Map errors as specified. Add `GET /meta` and storage/GC routes.

Acceptance: the type matrix (PNG/JPEG/GIF/WebP/PDF/TXT/MD/CSV/TSV/JSON/DOCX/XLSX/PPTX/ZIP/SVG/HTML) returns the documented status; a 25 MiB file is accepted and a 25 MiB + 1 byte file is rejected with 413; `报告.pdf` round-trips as `报告.pdf`.

### B — Limits, schema 18 and quota

Change `MAX_BYTES` to 25 MiB, `MAX_OBJECTS` to 512, `MAX_TOTAL_BYTES` to 1 GiB. Add the `kind` column and the 25 MiB check in schema 18. The migration must follow the tested rebuild sequence:

```sql
PRAGMA defer_foreign_keys=ON;
CREATE TABLE message_attachments_backup AS SELECT * FROM message_attachments;
DELETE FROM message_attachments;
CREATE TABLE attachments_new (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 120),
    media_type TEXT NOT NULL CHECK(length(media_type) BETWEEN 1 AND 128),
    byte_length INTEGER NOT NULL CHECK(byte_length BETWEEN 1 AND 26214400),
    sha256 TEXT NOT NULL CHECK(length(sha256) = 64),
    created_at_ms INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('image_png','image_jpeg','image_gif','image_webp','pdf','text','docx','xlsx','pptx','opaque'))
);
INSERT INTO attachments_new(id,name,media_type,byte_length,sha256,created_at_ms,kind)
SELECT id,name,media_type,byte_length,sha256,created_at_ms,
    CASE media_type
        WHEN 'image/png' THEN 'image_png'
        WHEN 'image/jpeg' THEN 'image_jpeg'
        WHEN 'image/gif' THEN 'image_gif'
        WHEN 'image/webp' THEN 'image_webp'
        WHEN 'application/pdf' THEN 'pdf'
        WHEN 'text/plain' THEN 'text'
        ELSE 'opaque'
    END
FROM attachments;
DROP TABLE attachments;
ALTER TABLE attachments_new RENAME TO attachments;
INSERT INTO message_attachments SELECT * FROM message_attachments_backup;
DROP TABLE message_attachments_backup;
CREATE INDEX attachments_created ON attachments(created_at_ms);
```

`PRAGMA defer_foreign_keys=ON` alone is insufficient because `message_attachments.attachment_id` is `ON DELETE RESTRICT`; the backup-and-restore step is mandatory. The migration runs inside the existing transaction in `crates/eggui-store/src/lib.rs:4248-4354`. `SCHEMA_VERSION` becomes 18.

Acceptance: a populated database with two attachments referenced by two messages migrates; `PRAGMA foreign_key_check` returns no rows; IDs, hashes, byte counts and references survive; a downgrade to schema 17 is refused by the existing version guard.

### C — Composer upload experience

Rework `web/src/lib/api.ts:504-518` to percent-encode the filename, expose progress by upload ID rather than filename, and support abort/retry. Rework `web/src/lib/app-state.svelte.ts:2099-2140` to upload at most three files concurrently, preflight count/size/type, keep per-file failure state, and allow uploads before a conversation exists. Carry pending attachments through `createConversation` and clear them only after the message is committed. Allow attachment-only sends; the server substitutes a short fallback text when the text part is empty and attachment parts exist.

Add a chat-workspace-level drop guard and overlay (message list, sidebar chat area and composer) so dropping in the chat attaches instead of navigating away; a drop outside the chat workspace must also be prevented from navigating. Clear the drag state with a depth counter or `relatedTarget` check so moving over child elements does not flicker. Add paste-to-attach from `clipboardData.files` or file-kind clipboard items; broaden `accept` to the supported extensions and MIME families. Validate pending IDs through `/meta` on conversation select and before send; a 404 removes the chip locally. Treat a DELETE 404 as already gone. Show a neutral `Stored` state while `extraction` is null; `ready` arrives in M003.

Acceptance: three files upload concurrently; one failed file does not block the others; a duplicate filename produces two distinct progress rows; a dropped CSV outside the composer attaches; a pasted screenshot attaches; a first message can consist only of an attachment; a stale chip disappears without a manual reload.

### D — Capability metadata and image gating

Extend `ModelDescriptor` and the model-list parser in `crates/eggui-integrations/src/openai.rs:168-247` with an optional `architecture.input_modalities` array and an optional `capabilities` array. Do not add any model-name table.

Add `resolve_image_capability` in the server with precedence owner override > `EGGUI_VISION_MODELS` > provider metadata > `unknown`. Use it in `list_models` to decorate the response and in `start_run`/`provider_content` (`crates/eggui-server/src/main.rs:3157-3165`, `:8120-8127`) instead of `vision_model_is_qualified`. Keep the env parser and its test-only `*:` wildcard unchanged.

Add the Settings control and the model-picker badge. Unknown blocks image attach with "Image support is unknown for this model. Set it in Settings." and a link; blocked says "This model does not accept images."; allowed enables the image option. The composer filters image extensions and MIME types out of `accept` when the selected model is blocked or unknown, and rejects a picked or dropped image with the same message; documents remain selectable. The server remains authoritative.

Acceptance: the precedence table is exhaustive; unknown blocks; owner allow overrides provider unsupported; owner block overrides env; a qualified mock receives image bytes; an unqualified model never uploads an image through the UI; a custom model added by id can be marked allowed without a code change.

### E — Lifecycle, storage and GC

Add `GET /api/v1/attachments/storage` and `POST /api/v1/attachments/gc`. Startup reconciliation keeps its orphan-file cleanup and additionally deletes unreferenced metadata rows older than seven days. Best-effort after conversation deletion, delete objects that are now unreferenced. Add a Settings → Storage section showing object count/bytes and a "Remove unused attachments" action; the action removes unreferenced objects older than 24 hours.

Acceptance: a dropped-but-never-sent upload is reclaimed after the TTL; a sent attachment is never reclaimed; deleting a conversation frees its unreferenced objects; the quota error names current usage and the Storage action.

### F — Fixtures and browser coverage

Add binary fixtures for a valid PDF, a text PDF with two pages, a malformed PDF, DOCX, XLSX, CSV, TSV, JSON, Markdown, a Unicode filename, an SVG, an HTML file, a ZIP, and a large image. Extend the Playwright fixture provider to return a model list with `architecture.input_modalities` and a model list without it.

Acceptance: the browser suite covers picker, drag, paste, pre-chat attach, attachment-only send, duplicate names, stale-chip recovery, unknown/blocked/allowed image states, and the storage panel; screenshots are stored under a new closure directory, never overwriting M001 captures.

### G — Documentation and closure

Update `architecture/attachments.md`, `architecture/supported-features.md`, `README.md` attachment paragraphs and `docs/local-operations.md` storage/quota text at closure. Record a requirements-to-evidence matrix in `plans/closure/attachments/002-status.md` with commands, browser captures and known limits. Do not rewrite the M001 closure.

## 7. Failure, cancellation and concurrency

An aborted upload removes its temp file and leaves no metadata row. A failed extraction in M003 is a separate state and must not delete the stored file. Concurrent uploads share the store write lock; three is the client cap and the server remains safe for more. A failed `start_run` keeps pending attachments and their stored objects. A DELETE race with a send returns 409 and the composer refreshes the chip from `/meta`. A crash between object publication and metadata registration is reconciled at startup by the existing orphan-file sweep. Quota checks are per upload and hold the store lock; a rejected upload never partially registers.

## 8. Migration and compatibility

A later [Library M001](../library/001-asset-capture-and-library.md) milestone will treat a sent file as a saved Library asset; when that lands, conversation deletion will no longer free a sent file, and the Library closure will record the superseding GC test. At M002 closure, the GC contract below is authoritative.

Schema 18 is additive in meaning: existing rows gain `kind` derived from `media_type` and the filename extension (`image/*` → image kind, `application/pdf` → `pdf`, `text/plain` → `text`, everything else `opaque`). No bytes move. Export format stays 7; imports of old bundles remain valid because parts carry `media_type` and `name`, not `kind`. A database at schema 18 opened by an older binary is refused by the existing guard. The body-limit change is per route; JSON routes keep 1 MiB. The capability change intentionally tightens image sending: an installation without `EGGUI_VISION_MODELS` and without an override now blocks images at attach time instead of failing after upload.

## 9. Focused tests

- Classifier matrix including false PNG, HTML/SVG declared and sniffed, ZIP/Office, PDF magic, UTF-8 text, BOM, NUL-containing binary.
- Filename: CJK, RTL, emoji, percent-decoding, 120-character truncation, path traversal, control characters, duplicate names.
- Limits: 1 byte, 768 KiB, 25 MiB, 25 MiB + 1, 64 MiB request, 512th/513th object, 1 GiB boundary.
- Middleware: CSV/MD/DOCX upload reaches the handler; JSON routes still reject non-JSON.
- Schema 18: populated migration, `foreign_key_check`, hash/reference preservation, rollback on injected failure.
- Capability: owner/env/provider/unknown matrix; list response fields; send-time rejection; attach-time gating.
- GC: unreferenced TTL, referenced retention, conversation delete, storage summary.
- Server: `start_run` error codes for missing, oversized, too many and unqualified attachments.

## 10. Broad tests and verification commands

Planned commands, not claimed results:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

The full gate must run on a clean data directory and again after restoring a pre-M002 database fixture.

## 11. Documentation

At closure: `architecture/attachments.md` (contract, limits, kinds, errors, capability precedence), `architecture/supported-features.md` (attachments row), `README.md` (attach behavior and Settings), `docs/local-operations.md` (quota/GC/storage), and the M002 closure record. Keep provider secrets and local paths out of screenshots.

## 12. Acceptance criteria

1. A user can pick or drop `.txt`, `.md`, `.csv`, `.tsv`, `.json`, `.pdf`, `.docx`, `.xlsx`, `.pptx`, PNG/JPEG/GIF/WebP and an unknown binary; accepted files appear as chips with name, size and state.
2. CSV/Markdown/JSON/DOCX/XLSX no longer produce a media-type error; the error text for a genuinely unsupported or oversized file names the file and the limit.
3. A 25 MiB file succeeds; 25 MiB + 1 byte returns 413; a 2 MiB JSON request to a non-attachment route is still rejected.
4. `报告.pdf` and `résumé.pdf` keep their display names end to end.
5. Attaching before the first message and sending without text both work.
6. Dropping anywhere in the chat attaches; dropping outside no longer navigates away; pasting an image attaches.
7. Stale pending attachments self-remove; a DELETE 404 does not strand a chip.
8. Image selection is filtered and explained when capability is unknown; an owner override enables it without a restart; an unqualified model cannot receive image bytes.
9. Storage usage is visible, and "Remove unused attachments" frees only unreferenced objects older than 24 hours.
10. All M001 security tests still pass; no attachment is served inline except images; no path traversal or active content is accepted.

## 13. Stop conditions

- Stop if the schema-18 rebuild cannot pass `foreign_key_check` on a populated fixture. Do not ship a migration that drops or orphans references.
- Stop if the runtime body limit cannot be raised without also unbounding JSON routes. A global unbounded body is unacceptable.
- Stop if percent-encoded filenames cannot be delivered reliably by the target browser; switch to multipart rather than stripping Unicode.
- Stop if capability metadata requires a curated model list to be useful. Ship owner overrides plus env, and leave `unknown` as the honest state.
- Stop if the browser suite can only pass by injecting a wildcard vision qualification; that would repeat the M001 blind spot.

## 14. Closure and handoff

Closure requires code, green focused/broad gates, browser evidence on desktop and mobile, a migrated-database fixture, and a requirements-to-evidence matrix in `plans/closure/attachments/002-status.md`. Hand off to M003 with a frozen `kind` enum, the 25 MiB contract, `/meta`, and the `extraction` field reserved but `null`. Promote M003 only after M002 closes. M004 remains blocked on M003.
