# Attachments M002 Closure — Working uploads, honest limits and explicit image capability

Status: **closed**

Implementation is in the working tree at `87c3c58` plus uncommitted Attachments M002 changes. No commit was made. SQLite schema moved 17 → **18**; `MEMORY_RETRIEVAL_VERSION` is unchanged. Attachments M001 remains closed at `7585d30`; its closure and screenshots were not rewritten.

## Implementation scope

- **A — Sniffed-kind classifier and upload contract.** `StoredKind` classifies bytes into `image_png`, `image_jpeg`, `image_gif`, `image_webp`, `pdf`, `text`, `docx`, `xlsx`, `pptx`, `opaque`. Magic bytes are authoritative; the declared `Content-Type` and filename are hints. HTML/XHTML/SVG are rejected as declared or sniffed active content, and plain ZIP is rejected. `X-Eggui-Filename` is percent-decoded as UTF-8 with a raw fallback; names keep Unicode while dropping control characters, bidi overrides, NUL and path separators, capped at 120 characters. The JSON-only middleware exempts `POST /api/v1/attachments` by route. Errors are `400` empty, `413` size, `415` active/unsupported, `422` corrupt image/PDF, `507` quota. `GET /meta` returns the record with `extraction: null`; `GET /storage` and `POST /gc` were added.
- **B — Limits, schema 18 and quota.** 25 MiB per object, 512 objects and 1 GiB total. `0018_attachment_kinds_and_limits.sql` performs the backup-and-restore rebuild from the plan, adds `kind`, raises the byte check and adds `attachments_created`. `SCHEMA_VERSION = 18`. The Eggserve tower body policy and runtime ceiling were raised to 64 MiB; the router keeps a 1 MiB JSON limit; only the attachment route raises it.
- **C — Composer upload experience.** Uploads run three-at-a-time, keyed by upload ID (duplicate names keep separate rows), with abort and retry, preflight count/size/raster-image checks, per-file failure state, uploads before a conversation exists, attachment-only messages, a chat-workspace drag overlay with a depth counter, window-level drop navigation guard, paste-to-attach, `/meta` revalidation on conversation select and before send, DELETE-404 local recovery, and a neutral `Stored` chip state while `extraction` is null.
- **D — Capability metadata and image gating.** Provider `architecture.input_modalities` and `capabilities` are parsed without a model-name table. `resolve_image_capability` applies owner override > `EGGUI_VISION_MODELS` > provider metadata > `unknown`; the model list exposes `image_capability` and `capability_source`; `start_run` and provider content use the same resolver. Settings has per-model overrides and a custom `connection:model` entry. The composer filters image `accept` entries and explains unknown/blocked states; the model picker shows a badge.
- **E — Lifecycle, storage and GC.** Startup reconciliation keeps orphan-file cleanup and removes unreferenced metadata older than seven days. `POST /gc` removes unreferenced objects older than 24 hours and returns the storage summary. Deleting a conversation best-effort frees objects no other message references. Settings → Storage shows counts/bytes and the remove action.
- **F — Fixtures and browser coverage.** Binary fixtures cover PDFs (valid, two-page text, malformed), DOCX, XLSX, PPTX, CSV, TSV, JSON, Markdown, a Unicode filename, SVG, HTML, ZIP and a 3.4 MiB PNG. The mock provider returns model lists with and without `architecture.input_modalities`. The wildcard vision qualification was removed from `playwright.config.ts`; image tests use provider metadata and an owner override instead.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Type matrix and honest errors | Rust `classifier_accepts_documents_and_rejects_active_content` covers PNG/JPEG/GIF/WebP, Office containers, plain ZIP, false PNG, declared and sniffed HTML/SVG, PDF magic and truncated PDF, UTF-8 text, NUL binary. Browser `attachments.spec.ts` attaches CSV, Markdown, DOCX, XLSX, PDF (Unicode name), JSON and TSV, and observes `415`/`422` explanations for SVG, HTML, ZIP and a malformed PDF. |
| Limits and body isolation | Rust `attachment_route_enforces_the_25_mib_file_cap` proves 25 MiB → `201` and 25 MiB + 1 → `413`; `json_routes_keep_the_one_mib_body_limit` proves a 2 MiB JSON request still returns `413`; `attachment_route_accepts_a_body_above_the_json_limit` proves a 4 MiB upload passes the JSON cap. `attachment_quota_boundaries_are_enforced` covers the 512th/513th object and the 1 GiB boundary. |
| Unicode display names | Rust `filenames_preserve_unicode_and_strip_controls` covers CJK, accented, RTL, emoji, percent decoding, traversal, bidi controls and 120-character truncation. The HTTP round trip returns `报告.csv`; the browser uploads `报告.pdf` and shows the same name. |
| Schema-18 rebuild | Rust `schema_eighteen_rebuilds_attachments_without_losing_references` migrates a populated schema-17 database with two referenced attachments, asserts `user_version = 18`, `PRAGMA foreign_key_check` empty, IDs/hashes/bytes/references preserved and kinds derived (`image_png`, `text`). `older_binaries_refuse_a_schema_eighteen_database` proves the downgrade guard. A real pre-M002 data directory was migrated by the server: version 18, one attachment, one reference, `kind = text`, zero foreign-key violations. |
| Uploads before a chat, attachment-only send | Browser `pre-chat attachments, duplicate names and an attachment-only first message`: two same-name files upload before any conversation, two distinct progress rows appear, sending with empty text commits `Attached file: report.csv` and two retained attachment links. |
| Drop and paste | Browser `dropping outside the composer attaches, and unknown image capability blocks the file` drops a CSV on the message list without navigating away; `pasting an image attaches when provider metadata allows images` pastes a PNG through a clipboard `DataTransfer`. |
| Stale chips and DELETE 404 | Browser `a stale pending chip disappears after it is deleted elsewhere` deletes the object through the API, navigates through the router (no reload), and the chip disappears after `/meta` revalidation. The client also removes a chip on a DELETE `404`. |
| Capability precedence and server authority | Rust `image_capability_precedence_is_exhaustive` covers owner > env > provider > unknown, including owner overrides in both directions and malformed settings; `start_run_refuses_an_image_when_the_owner_blocks_the_model` proves the send-time `400 model_not_qualified_for_images`; `attachment_capability_settings_are_validated_and_normalized` enforces the 64 KiB map, key and value contract. Browser covers unknown blocking, provider-blocked and owner-allowed without a restart, and provider-metadata-allowed images. |
| Storage visibility and reclamation | Browser `storage panel reports usage and deleting a conversation frees its sent object` shows the panel and proves deleting the conversation lowers the object count. Rust `storage_summary_and_pruning_retain_referenced_objects` proves the referenced object survives pruning and the unreferenced object is removed at the cutoff. |
| M001 security retained | `foundation.spec.ts` still covers traversal-like filenames, non-UUID paths, integrity, forced download headers and a referenced delete returning `409`; the false-image expectation now asserts the M002 `422`. Browser attachments are never served inline except the four raster image kinds. |

## Verification

Commands and exact observed results. The e2e suite was run on `EGGUI_E2E_PORT=4273` because loopback port 4173 is held by an unrelated `ssh` forwarding process on this machine; the literal `npm --prefix web run test:e2e` invocation is recorded with its exact failure, and the same suite was then run on the alternate app port with the default mock-provider port.

```text
cargo fmt --all -- --check
  passed (no output)

cargo clippy --workspace --all-targets -- -D warnings
  passed

cargo test --workspace --all-targets -- --test-threads=1
  eggui-core 11 passed; eggui-integrations 25 passed; eggui-server 277 passed;
  eggui-store 109 passed; total 422 passed, 0 failed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  461 passed (39 files)

npm --prefix web run build
  passed

npm --prefix web run test:e2e
  Failed to start the server: Os { code: 48, kind: AddrInUse,
  message: "Address already in use" } on 127.0.0.1:4173.
  Port 4173 is held by an `ssh` process, not by EggUI.

EGGUI_E2E_PORT=4273 npx playwright test
  clean data directory: 71 passed
  migrated schema-17 fixture: 71 passed
```

The clean-directory run used a moved-aside `target/e2e-data`; the migrated run used a copied pre-M002 data directory whose database was at `user_version = 17`, contained one `attachments` row and one `message_attachments` reference, and was opened once by the real server before the suite. After migration the database reported `user_version = 18`, one attachment (`kind = text`), one reference and an empty `PRAGMA foreign_key_check`.

Three test-only adjustments keep pre-existing browser checks deterministic without changing product behavior: the custom-model helper waits for the connection chip to become active before filling the ID, the project mobile test dispatches its menu click after a sidebar refresh can detach the node, and the 340px drawer assertion allows Chromium's subpixel fraction (`340.000013`). The loopback body-limit smoke now posts its 1 MiB + 1 byte payload to `/api/v1/conversations` instead of a nonexistent route: the transport policy is 64 MiB now, and a JSON route that reads the body is the contract under test; a 2 MiB JSON request is still rejected with `413`. A Unicode download now also carries an ASCII `filename` fallback plus RFC 5987 `filename*`, so a non-ASCII name cannot fail header construction.

## Browser captures

Stored under `plans/closure/attachments/002/` (never in the M001 directory):

- `attachments-picker-desktop.png`, `attachments-picker-mobile.png`
- `attachments-drop-unknown-desktop.png`, `attachments-drop-unknown-mobile.png`
- `attachments-owner-override-desktop.png`, `attachments-owner-override-mobile.png`
- `attachments-storage-desktop.png`, `attachments-storage-mobile.png`

## Migration impact

Schema 18 is additive in meaning. The migration backs up and restores `message_attachments` around an `attachments` rebuild because `ON DELETE RESTRICT` cannot be deferred through a table drop. Existing IDs, names, media types, byte lengths, hashes, creation times and message references are preserved; `kind` is derived from `media_type` (`image/*` → image kind, `application/pdf` → `pdf`, `text/plain` → `text`, everything else `opaque`). No bytes move. Export format 7 is unchanged because message parts carry `media_type` and `name`, not `kind`. A database at version 18 opened by an older binary is refused by the existing version guard. The body-limit change is per route, so JSON routes keep 1 MiB.

## Known limits and remaining risks

- `extraction` is always `null`; there is no text extraction, PDF parsing, OCR, chunking, grounding or file tooling. Those are Attachments M003/M004.
- Images must be one of PNG/JPEG/GIF/WebP and at most 32 megapixels; media types outside the four kinds are stored as opaque downloads.
- A PDF is checked for magic bytes and an end marker only. A structurally malformed PDF that still carries `%%EOF` is stored; M003 owns real parsing.
- Office detection uses ZIP magic plus `[Content_Types].xml`/container paths or the filename extension. A hand-crafted ZIP that imitates an Office container can be stored as that Office kind; it is never served inline and never executed.
- Provider capability metadata is only useful when the endpoint reports `architecture.input_modalities` or a `vision` capability. Otherwise the honest state is `unknown`, which blocks images until the owner sets an override. A send with an image and no owner/env override may make one bounded model-list request to resolve provider metadata.
- The 24-hour GC TTL is proven with a cutoff in Rust; the browser test proves the panel and conversation-delete reclamation, not a wall-clock 24-hour wait. Orphan files without metadata are removed by startup reconciliation rather than by `/gc`.
- The attachment quota counts filesystem objects on upload; the storage summary counts registered metadata rows. A crashed publication can temporarily make those disagree until startup reconciliation.
- The tabular profile and `data.query` worker keep their existing 768 KiB input cap; the 25 MiB upload cap does not raise them.
- The required default-port e2e command cannot start on this host because port 4173 is occupied. The alternate-port run is the same suite with the same origin derivation; this is an environment blocker, not a product failure.

## Recommendation

**closed.** Work packages A–G are implemented; the focused and broad gates are green on a clean data directory and on a migrated schema-17 database. Promote Attachments M003 against the frozen handoff surface: the `kind` enum, 25 MiB per-file contract, `/meta`, and `extraction: null`.
