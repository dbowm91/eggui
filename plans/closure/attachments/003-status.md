# Attachments M003 Closure — Local extraction, lexical grounding and page citations

Status: **closed**

Implementation is in the working tree at `87c3c58` plus uncommitted Attachments M003 changes. No commit was made. SQLite moved 20 → **21**; `MEMORY_RETRIEVAL_VERSION` is unchanged at 4. Attachments M002, Scheduled Tasks M001 and Library M001 records were not rewritten.

## Implementation scope

- **A — Extraction framework, states and schema 21.** `crates/eggui-server/src/extraction.rs` exposes one entry point with a 25 MiB input guard, 20-second handler ceiling, cancellation flag, and `catch_unwind` around every parser. The migration is `crates/eggui-store/migrations/0021_attachment_extraction.sql`; it adds `attachment_documents`, `attachment_chunks`, `attachment_chunks_fts` and the `AFTER DELETE` FTS trigger. `Store::replace_attachment_document` writes the document and every chunk in one immediate transaction, deletes old chunks and FTS rows first, and is idempotent. States are `ready`, `text_unavailable`, `failed` and `unsupported`; images stay `extraction: null`.
- **B — PDF text layer.** `lopdf 0.42.0` loads with `Document::load_mem`, reads `get_pages()` and extracts one page at a time with `extract_text(&[page])`. Page numbers are real. A load failure falls back once to `pdf_extract::extract_text_from_mem` with `page_anchors=false`; a page that yields no text contributes no chunk; an empty normalized document is `text_unavailable`; a sparse document stays `ready`; encryption, corruption, a contained panic and timeout are `failed`.
- **C — Text, Markdown, CSV/TSV and JSON.** UTF-8 decoding strips a BOM and rejects invalid UTF-8/NUL with `invalid_utf8`. Markdown splits on headings; plain text on blank lines; CSV/TSV use the `csv` crate with header repetition in each block, quoted comma/newline handling, 20,000-row and 64-column caps; JSON renders bounded `path = value` lines with a 32-level depth guard and a `json_parse_error` failure for invalid input.
- **D — DOCX and XLSX.** ZIP entry-count (2,048), per-entry (32 MiB), total-uncompressed (64 MiB) and compression-ratio (200:1) guards run before parsing. DOCX reads `word/document.xml` with `quick-xml`, preserving paragraphs, tabs, breaks, heading styles, XML entities and table rows as tab-separated lines. XLSX opens with `calamine`, iterates sheets in order, caps 2,000 rows and 64 columns per sheet, and renders `Sheet: <name>` plus a TSV block. A declared worksheet dimension beyond 10,000 rows or 256 columns is rejected as `xlsx_dimensions_too_large` before `calamine` allocates; `row r=` positions are checked as a second guard. A ZIP that is not OOXML is `failed`, never `opaque`.
- **E — Chunking, FTS and CJK.** Chunks are 1,200-character target, 1,800 hard maximum, 150 overlap and 200-character merge floor; pages and headings force boundaries; UTF-8 code points are never split. `normalize_cjk_for_fts` inserts a space between adjacent Han/Kana/Hangul characters in chunk text, headings and query terms. Retrieval takes at most eight non-stopword terms, adds a prefix alternative for terms of five or more characters, builds a quoted `AND` expression, uses `bm25(...,0.0,0.0,3.0,1.0)` so headings outweigh body text, collapses adjacent overlapping chunks, and bounds results by count and characters.
- **F — Grounding, aliases and prompt assembly.** `attachment_profiles_for_run` was replaced by `attachment_context_for_run`, independent of `model_ui`. `attachment_manifest_for_branch` lists every branch attachment oldest-first as `A1..An`; the newest three `ready` documents contribute at most six chunks and 12,000 characters. Query hits fall back to an outline (first chunk per document and heading), then to the first 12,000 characters of the newest ready document. One metadata-only system manifest and one user-role JSON data message (`eggui.attachment_context.v1`) are appended after the branch. The untrusted excerpts never enter a system message. `data_query_enabled` is derived from the presence of a text-like attachment. Grounding is omitted for deep research and scheduled task runs. A non-terminal `attachment_grounding` run event records the files whose excerpts were sent; `commit_assistant_message` turns it into the visible `attachment_usage` part.
- **G — Citation and attachment-state UI.** `Attachment` carries `extraction`; chips show `Reading…`, a page count, `Ready`, `No text layer`, `Couldn't read text` with retry, or `Not extractable`, with sparse-text and truncation hints. Known `[A1 p.3]` tokens become links labelled `<file> p.3` targeting `/api/v1/attachments/{id}#page=3`; unknown aliases stay text and fenced code is untouched. Assistant messages render `Used N files · pages X–Y` from `attachment_usage`.
- **H — Fixtures, tests, docs and closure.** The M003 corpus is in `web/e2e/fixtures/attachments/`; the mock provider reads the exact JSON grounding message and has explicit citation/no-text models. `architecture/attachments.md`, `architecture/supported-features.md`, `README.md` and `docs/local-operations.md` were updated.

## Dependency spike

Required first step; no API was invented.

| Dependency | Pinned version | Verified surface |
|---|---|---|
| `lopdf` | 0.42.0 | `Document::load_mem`, `get_pages() -> BTreeMap<u32,ObjectId>`, per-page `extract_text(&[u32])`, `is_encrypted()`, `EncryptionState` for the encrypted fixture |
| `pdf-extract` | 0.12.1 | `extract_text_from_mem`; returns `Result` on ordinary damage and **panics** on the defective M002 two-page fixture, so the fallback is wrapped in `catch_unwind` |
| `zip` | 9.5.0 | `ZipArchive::new(Cursor)`, `len`, `by_index`, `by_name`, `size`, `compressed_size`, `name()` |
| `quick-xml` | 0.42.0 | str events, `local_name()`, attributes, `Event::GeneralRef` entity resolution |
| `calamine` | 0.38.0 | `Xlsx::new`, `Reader::sheet_names`, `worksheet_range`, `Range::rows`, `Data` |
| `printpdf` | 0.7.0 (existing) | generated two-page, blank and report fixtures; `lopdf` extracted distinct page 1/page 2 text from them |

Outcome: page boundaries are preserved on the generated corpus. The old `text-two-pages.pdf` M002 fixture is internally defective (page 1 points at page 2's font object), so it is used only to prove panic containment, not page equality. `pdf-extract` panics on it; the panic is contained and the process survives. No stop condition was triggered.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| 1. Text PDF page anchors; page-2 citation and file-name link | Rust `extraction::tests::two_page_pdf_keeps_real_page_anchors` and `m003_fixture_corpus_extracts_as_expected`; `attachment_grounding_is_one_manifest_and_one_json_data_message`; browser `a page-two PDF answer cites the file and the exact grounding payload is captured` asserts the `p.2` link, `#page=2`, `Used 1 file · pages 1–2`, and the captured item with `page_start=2` |
| 2. Scanned PDF is honest | Rust `scanned_pdf_is_honest_about_a_missing_text_layer`; server `a_no_text_pdf_is_reported...`; browser `a scanned PDF is honest` asserts `No text layer`, the manifest note, and zero grounding items |
| 3. DOCX/XLSX/CSV/TSV/JSON/Markdown/UTF-8 text excerpts | Rust `m003_fixture_corpus_extracts_as_expected` (+ TSV), `docx_heading_and_table_text_are_extracted`, `xlsx_two_sheets_render_with_headers`, `csv_quoted_commas_and_newlines_are_preserved`, `invalid_json_is_failed_rather_than_empty`; browser `Office, CSV, JSON, Markdown and CJK excerpts reach the model` |
| 4. Ten attachments, complete manifest, bounded block | Server `ten_attachments_produce_a_complete_manifest_and_a_bounded_block`; browser `ten attachments produce ten manifest rows and at most three grounded documents` asserts `A10=`, ≤6 items, ≤3 documents, ≤12,000 characters, <900 KiB serialized context |
| 5. Injection contained in one JSON string | Server `injection_inside_a_document_stays_inside_the_json_string`; browser `prompt-injection text stays inside the JSON data message...` asserts no system message contains the instruction and the JSON item does |
| 6. Failure leaves the file downloadable and the run usable | Server `malformed_extraction_keeps_the_file_downloadable_and_marks_it_failed` proves the failed upload still downloads, the manifest reports `couldn't read text`, and the branch still builds provider messages; `extraction_retry_succeeds_after_a_failed_derived_row` proves a stale failed row is rebuilt by `POST /extract`; the browser test proves the failed chip and retry control. A corrupt stored object correctly remains failed |
| 7. CJK retrieval and heading ranking | Store `attachment_heading_hits_outrank_body_hits`, `attachment_cjk_and_mixed_language_queries_match`, `normalize_cjk_for_fts("预算") == "预 算"` |
| 8. No embedding/vector/OCR/network/code execution | Dependency list contains only local parsers; extraction has no HTTP client, no embedding/vector table, no OCR, no page renderer and no evaluation; tests exercise malformed and hostile containers |
| 9. Provider context under 900 KiB in the ten-attachment fixture | Server and browser tests above; the browser capture is the mock provider's exact received payload |
| 10. M002 upload/capability/security tests still pass | Full Playwright suite: 82 passed, including `attachments.spec.ts`, `foundation.spec.ts` and `library.spec.ts` |

## Verification

Exact commands and observed results. Browser commands were run from `web/`. Loopback port 4173 is held by an unrelated `ssh` process on this host, so the same Playwright suite was run with `EGGUI_E2E_PORT=4273` and the default mock-provider port.

```text
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
  passed (FMT_PASS)

cargo clippy --workspace --all-targets -- -D warnings
  passed (exit 0)

cargo test --workspace --all-targets -- --test-threads=1
  eggui-core 11 passed; eggui-integrations 25 passed; eggui-server 333 passed;
  eggui-store 130 passed; total 499 passed, 0 failed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  520 passed (47 files)

npm --prefix web run build
  passed (vite build)

cd web
EGGUI_E2E_PORT=4273 npx playwright test
  82 passed (3.6m) on a clean target/e2e-data directory

EGGUI_E2E_PORT=4273 npx playwright test e2e/attachments-m003.spec.ts --repeat-each=2
  10 passed (5 tests × 2)
```

The alternate port is the only environment workaround. `npm --prefix web run test:e2e` still targets 4173 and cannot start on this host; the same suite ran with the origin derived from `EGGUI_E2E_PORT=4273`.

## Migration impact

Schema 21 is additive over schema 20. Existing attachment IDs, bytes, hashes, message references and Library rows are untouched; no attachment row or object is rewritten. `attachment_documents`, `attachment_chunks` and `attachment_chunks_fts` cascade from `attachments`; `PRAGMA foreign_key_check` stays empty. Re-extraction deletes old chunks, explicitly deletes any leftover FTS rows, and writes one document plus its chunks in one transaction, so it is idempotent. Deleting an attachment removes the document, chunks and FTS rows (the delete trigger also covers cascade deletes). `SCHEMA_VERSION = 21`; an older binary refuses the database through the existing version guard. Portable export stays format 7 and excludes derived text and chunks; import rebuilds lazily. A local backup snapshots the SQLite database, so it carries derived rows as database content.

The populated-replica migration check is `schema_twenty_one_migrates_a_populated_replica_and_rebuilds_lazily`. It applies migrations 0001–0020 to a fresh database, inserts a conversation, branch, user message and referenced PDF attachment, opens the store, and asserts `user_version = 21` and an empty `PRAGMA foreign_key_check`. It then verifies that the legacy attachment has no derived row, writes extraction once, re-extracts to two chunks, and asserts exactly one document row plus two chunk rows and two FTS rows. Finally it removes the message reference, deletes the attachment, and asserts zero document, chunk and FTS rows. This is the re-extraction idempotency and cascade-cleanup evidence for the migration.

## Extraction corpus

`web/e2e/fixtures/attachments/` adds `m003-report.pdf` (two text pages), `m003-scan.pdf` (blank page), `m003-broken.pdf` (PDF magic/end marker but unparseable), `m003-headings.docx` (Heading 1, entity, table), `m003-budget.xlsx` (two sheets), `m003-quoted.csv`, `m003-nested.json`, `m003-notes.md`, `m003-chinese.txt` and `m003-injection.txt`. ZIP-bomb and renamed-ZIP cases are generated in Rust tests. No existing M002 fixture was changed in content. The pre-existing attachments browser suite still writes its own screenshots under `plans/closure/attachments/002/` when it runs, as it did for M002; the M003 spec writes only `003/`, and no closure record was rewritten.

## Browser captures

Stored under `plans/closure/attachments/003/` (never in the M002 directory):

- `m003-page-citation-desktop.png`, `m003-page-citation-mobile.png`
- `m003-no-text-layer-desktop.png`, `m003-no-text-layer-mobile.png`
- `m003-failed-retry-desktop.png`

## Known limits and remaining risks

- No OCR, page-image rendering, scanned-PDF recovery, PPTX extraction, image extraction, provider-native document blocks, embeddings/vector search, cross-document joins, spreadsheet formulas or code execution. A scanned PDF is `text_unavailable`, not indexed.
- The `pdf-extract` fallback has no page anchors (`page_anchors=false`, `page_count=0`). A document whose `lopdf` load fails therefore loses page-level citations by design rather than inventing page numbers.
- A sparse text PDF stays `ready` with its true character count; the chip adds a may-be-scanned hint below 40 characters per page. It is not silently upgraded to a full text layer.
- `pdf-extract 0.12.1` panics on some damaged input. `catch_unwind` contains it and the process survives; the release profile must not be changed to `panic=abort` or that containment would be lost.
- Extraction runs inline after storage and can delay an upload response by up to 20 seconds. The upload row shows `Reading <name>…` while the request is in flight. A legacy schema-20 attachment is lazily extracted on the next ordinary send; the first send after a large legacy import can therefore be slow.
- Retry re-runs extraction on the stored bytes. It succeeds after a stale failed row (Rust `extraction_retry_succeeds_after_a_failed_derived_row`) and a timeout is written through the same `failed` path, but retry cannot make a genuinely corrupt stored object readable; the browser test asserts the control and the honest repeated failure. No fixture was made to spend a real 20 seconds in a parser, so the timeout branch is exercised by construction rather than by a wall-clock test.
- Grounding is lexical BM25, not semantic. A query with no useful terms falls back to the outline and can miss a relevant later page; this is the documented lexical limit of ADR-0014.
- `attachment_usage` records files whose excerpts were grounded, not files the model happened to mention without grounding; the UI wording is `Used`, matching the grounding event.
- Browser evidence is Chromium only. Port 4173 was unavailable because of an unrelated `ssh` listener; 4273 was used with the same configuration.
- Test-only adjustments for the new user-role data message: the vision test now selects the last array-content user message; the image chip intentionally remains `Stored` because images are not extraction candidates; the mock provider records a dedicated last-attachment request because a later memory-extraction request can overwrite `lastRequest`; and the Library focus assertion now polls `activeElement` instead of sampling immediately after mount. Product behavior is unchanged apart from the M003 contract.
- The pre-existing storage-count browser check compares global object counts and assumes a clean e2e data directory. The 82-pass full-suite result above is from a clean `target/e2e-data`; the migrated schema-21 database is checked separately. A long-lived shared directory can make that count assertion and the Library focus check flaky; both pass in isolation and neither touches M003 extraction.

## Recommendation

**closed.** Work packages A–H are implemented; formatting, clippy, Rust tests, web type-check, web unit tests, the production build and the full Chromium suite pass on the migrated schema-21 data directory. Hand off schema 21, `retrieve_attachment_chunks`, `read_attachment_pages`, `attachment_manifest_for_branch` and the `ready` state contract to Attachments M004; M004 may not change the extraction format without a new extractor version.
