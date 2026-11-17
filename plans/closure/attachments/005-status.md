# Attachments M005 — document authoring and editing: closure

Status: **closed** (2026-11-16). Recommendation: **closed**.

- Plan: [Attachments M005 — document authoring and editing](../../implementation/attachments/005-document-authoring-and-editing.md)
- ADRs: [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md), [ADR-0016](../../adrs/ADR-0016-local-asset-library.md), [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md)
- Repository baseline: `52b41af`; SQLite schema 36; Attachments M003/M004 and Library M001 in place. No schema migration was added; `SCHEMA_VERSION` remains 36.
- Source subsystem: [attachments](../../../architecture/attachments.md)

## Result

Attachments M005 adds two local document tools. `write_document` produces DOCX from Markdown (built-in styles or a reference DOCX), XLSX from a structured spec (values, number formats, formulas, merged cells, autofilter), PPTX by filling `{{token}}` text in an existing deck, and UTF-8 Markdown with normalized front matter. `edit_document` rewrites DOCX text/paragraphs/table cells and XLSX cells/ranges without mutating the original; every edit is a new attachment and only the touched part changes.

Every output is one bounded attachment plus one generated Library asset, rendered by a new `document` message part and card. Generation is pure in-process Rust: no network, process spawn, shell, LibreOffice, code execution, provider call or host path. OOXML inputs are untrusted containers and are refused for macros, external relationships, DTDs/entities, zip bombs and non-container bytes before a parser runs. The two tools are advertised in ordinary chat, bot runs and scheduled runs, never deep research, and are gated behind the default-on `documents` feature.

No schema, route, extraction, read-only file tool or Library behavior changed. A build with `--no-default-features` compiles without `docrs`/`rust_xlsxwriter` and advertises neither tool.

## What changed

| Area | Change |
| --- | --- |
| Dependencies | `docrs =1.0.0` (MIT, `markdown` feature) and `rust_xlsxwriter =0.102.0` (MIT OR Apache-2.0), optional behind the default-on `documents` feature. |
| `documents::spec` | Closed argument/spec parsing and bounds for both tools: format, title, Markdown, XLSX sheets, PPTX slides and 1–50 edit operations. |
| `documents::safety` | OOXML container guards: macro content types/parts, embedded OLE, external relationships/URI targets, DTD/entities, zip entry/size/ratio caps and expected main parts. |
| `documents::docx` | Markdown → DOCX through `docrs`, reference styles, redacted warnings, output re-open. |
| `documents::xlsx` | Spec → XLSX through `rust_xlsxwriter`, formula without cached value, re-open with `calamine`. |
| `documents::pptx` | Reference-deck token fill with run splitting, presentation-order slide mapping, untouched-part copy. |
| `documents::edit` | `docrs` DOCX editing; direct worksheet-XML XLSX editing; original never mutated. |
| `documents::deliver` | Temp → fsync → rename → attachment row → Library capture → `document` part, with byte/row cleanup on failure. |
| `documents::mod` | Format/typed-error vocabulary and Markdown front-matter writer. |
| Server | `ToolAvailability.documents_allowed`, two strict definitions, dispatch, 4-document/8 MiB/2 MiB/64,000-character/120-second budgets, `document_parts` registry and completion flush. |
| Store | `append_document_part` appends the part to the assistant message with attachment-id idempotency; no schema. |
| Web | `DocumentPart`/`DocumentFormat` types, `documents.ts` parser, `DocumentCard.svelte`, `MessageItem` dispatch, `app.messageDocuments`. |
| Fixtures/tests | Rust definition/dispatch/delivery/budget/safety/preservation tests; web parser/card tests; `attachments-m005.spec.ts` with a mock `document-model`. |
| Docs | `architecture/attachments.md` "Document authoring (M005)", **generated document** in the terminology, roadmap and registry. |

## Licence audit (WP0)

| Crate | Version | Licence | Decision | Why |
| --- | --- | --- | --- | --- |
| `docrs` | 1.0.0 | MIT | **Adopted** | Preservation-first DOCX editing plus Markdown → DOCX with a reference template; unchanged parts keep original bytes. |
| `rust_xlsxwriter` | 0.102.0 | MIT OR Apache-2.0 | **Adopted** | XLSX creation with formats, formulas, merges and autofilter; no default optional dependencies. |
| `docx-rs` | 0.4.22 | MIT | Audited, not adopted | `docrs` already covers DOCX creation with reference styles and preservation editing; a second DOCX writer would duplicate the surface and its `image` default feature. |
| `umya-spreadsheet` | 4.0.0-beta.1 | MIT | Audited, not adopted | It parses and rewrites the package, so it cannot promise untouched-part byte preservation, the plan's edit invariant. XLSX editing rewrites only the target worksheet instead. |
| `pulldown-cmark` | 0.13.6 | MIT | Transitive (`docrs` `markdown`) | CommonMark parser. |
| `crc32fast` | 1.5.4 | MIT OR Apache-2.0 | Transitive (`docrs`) | Zip CRC. |
| `flate2` | 1.1.10 | MIT OR Apache-2.0 | Transitive (`docrs`) | Deflate. |
| `sha2` | 0.11.1 | MIT OR Apache-2.0 | Transitive (`docrs`) | Content hashing. |
| `serde`, `serde_json` | 1.0.229 / 1.0.154 | MIT OR Apache-2.0 | Transitive (`docrs`) | Tolerant JSON/lossless XML plumbing. |

No GPL, LGPL, AGPL, SSPL or research-only licence is present in the added graph. Both adopted crates are pinned with `=` and must be re-audited on upgrade.

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
| --- | --- | --- | --- |
| 1 | DOCX creation from Markdown with headings, paragraphs, emphasis, lists, block quotes, code blocks, tables and rules. | `documents::docx::tests::markdown_becomes_a_readable_docx_with_styles` (styles `Heading1`, `<w:tbl>`, extractor round trip); `samples/sample.docx`; browser card/download test | Pass |
| 2 | A reference DOCX supplies the styles; a title-only request still produces a heading. | `documents::docx::tests::a_title_only_request_still_produces_a_heading`; `a_docm_reference_is_refused`; reference path exercised by `write_document` in the e2e run; `samples/sample-reference.docx` (36,130 bytes) is a copy of the same writer's DOCX | Pass |
| 3 | XLSX creation from a spec: values, formats, formulas as `f`, merged cells and autofilter; a formula is not pre-computed. | `documents::xlsx::tests::a_spec_writes_values_formulas_formats_merges_and_an_autofilter` (asserts `<f>SUM(B2:B3)</f>`, no cached `<v>`, `mergeCells`, `autoFilter`, `calamine` values); `several_sheets_keep_their_names`; `samples/sample.xlsx` | Pass |
| 4 | Markdown creation normalizes front matter. | `documents::tests::markdown_adds_and_normalizes_front_matter`; `an_unclosed_front_matter_is_refused`; `samples/sample.md` | Pass |
| 5 | DOCX editing: one match, `replace_all`, zero match, ambiguity, insert after anchor and table cell. | `documents::edit::tests::replace_text_changes_one_occurrence_and_preserves_other_parts`, `zero_matches_and_ambiguity_are_typed`, `insert_paragraph_after_an_anchor_and_set_a_table_cell`; dispatch test `m005_edit_document_preserves_the_original_and_returns_changes` | Pass |
| 6 | XLSX editing: `set_cell`, formula, `set_range`. | `documents::edit::tests::xlsx_edits_write_typed_values_and_preserve_other_parts` (`calamine` reads the values back) | Pass |
| 7 | PPTX reference fill replaces a run token without losing run formatting; missing token warns; missing slide index is refused. | `documents::pptx::tests::a_token_is_replaced_and_the_run_properties_are_kept`, `surrounding_text_is_split_into_runs_with_the_same_formatting`, `a_missing_token_is_a_warning_not_an_error`, `a_missing_slide_index_is_refused_and_a_missing_token_warns`, `a_reference_deck_is_filled_and_unrelated_parts_are_copied` | Pass (see deviations) |
| 8 | No network, process, shell, LibreOffice or code execution. | No such call exists in `documents/`; the only new crates are pure Rust parsers/writers; tests run offline. | Pass |
| 9 | Every output is a bounded attachment plus a Library asset; ids only after bytes exist. | `m005_write_document_delivers_an_attachment_a_library_asset_and_a_part` (attachment bytes, generated asset, `document` part); browser test downloads the attachment and finds the Library asset; delete-conversation browser test keeps the asset | Pass |
| 10 | An edit is a new attachment; the original never changes; untouched parts are byte-identical. | `replace_text_changes_one_occurrence_and_preserves_other_parts`; `xlsx_edits_write_typed_values_and_preserve_other_parts`; `samples/preservation-hashes.txt`; dispatch test compares the original bytes after an edit | Pass |
| 11 | OOXML guards hold: macro, external relationship, DTD, zip bomb and non-container are refused. | `documents::safety::tests::macros_external_relationships_dtds_and_bombs_are_refused`, `non_containers_and_zip_bombs_are_refused`, `a_plain_docx_is_accepted` | Pass |
| 12 | Output cap holds: 2 MiB per document, 8 MiB and 4 documents per run. | `documents::tests::a_document_larger_than_two_mebibytes_is_refused_after_writing` (`document_too_large`); `m005_budgets_and_scope_are_typed` (`budget_documents`, `attachment_not_found`, `document_reference_required`); byte budget in `handle_document_call` | Pass |
| 13 | The 51st edit operation is refused and the run completes. | `m005_edit_operations_are_capped` (`budget_edit_operations`); `m005_budgets_and_scope_are_typed` asserts tool JSON, not a run failure | Pass |
| 14 | The part is parsed defensively and the card shows warnings and a download. | `web/src/lib/documents.test.ts` (missing id, unknown format, oversized name, caps, dedupe); `web/src/lib/components/chat/document-card.test.ts` (warnings, no Library link when purged, every format); e2e card/download/Library captures | Pass |
| 15 | Deep research never advertises a document tool. | `m005_documents_are_unavailable_in_deep_research`; `m005_definitions_are_two_strict_functions` | Pass |
| 16 | No schema and no route change; read-only file tools and extraction unchanged. | `SCHEMA_VERSION = 36`; `git diff` touches no migration; the three M004 tools and `extraction.rs` are unmodified; all M003/M004 tests pass | Pass |
| 17 | All gates pass. | Commands below | Pass |

## Preservation evidence

`plans/closure/attachments/005/samples/preservation-hashes.txt` records SHA-256 for every zip part before and after one DOCX edit and one XLSX edit. The edited files are the same samples in `samples/`.

DOCX edit (`replace_text` + `insert_paragraph_after`): 12 of 13 parts are unchanged. Only `word/document.xml` changes:

```text
word/document.xml  c1834cf7132f7790dc06da8d19fadeeb2e20d1539dc3ba428dc2437902d1f678  changed
word/styles.xml    385f24626b0214d7048a21ded4b1e56967117a6ed6e2f46d9f36b780072bac44  unchanged
docProps/core.xml  a9c30c0f352648c51807a260b2cdfc612f791280111a93fe07d5a4da01944925  unchanged
```

XLSX edit (`set_cell` ×2 + `set_range`): 9 of 10 parts are unchanged. Only `xl/worksheets/sheet1.xml` changes:

```text
xl/worksheets/sheet1.xml  d9ccfdccf9be77f15eaa22a7625e3b21271e7459d8ca85f9dfd886e8ad4f074c  changed
xl/styles.xml             cb7ceae185048181827ebbb054e5fe82c26313ea106387fc6a90a6d6700e5240  unchanged
xl/sharedStrings.xml      2606a9370a5269540e76ee11bd6e9b9c43c3ca3356dd624a9baeb88ad31de69d  unchanged
```

The unit tests assert the same invariant programmatically for both formats. The dispatch test reads the original attachment bytes after the edit and asserts they still equal the pre-edit bytes.

## Sample artifacts

Generated by the ignored test `documents::tests::write_closure_samples` with `EGGUI_M005_SAMPLES=plans/closure/attachments/005/samples`. They are writer output, not hand-written fixtures.

| Artifact | Bytes | What it shows |
| --- | --- | --- |
| [`samples/sample.docx`](005/samples/sample.docx) | 36,130 | Heading, bold/italic, bullets, block quote, code block, table and rule from Markdown |
| [`samples/sample-reference.docx`](005/samples/sample-reference.docx) | 36,130 | The same writer's DOCX, usable as the reference-style template |
| [`samples/sample-edited.docx`](005/samples/sample-edited.docx) | 36,152 | The same file after a two-operation edit; only `word/document.xml` changed |
| [`samples/sample.xlsx`](005/samples/sample.xlsx) | 5,794 | Currency/percent formats, `=SUM(B2:B3)`, merge `A6:C6`, autofilter |
| [`samples/sample-edited.xlsx`](005/samples/sample-edited.xlsx) | 5,708 | Revised cell, a formula, and a two-cell range; only sheet 1 changed |
| [`samples/sample-reference.pptx`](005/samples/sample-reference.pptx) | 1,124 | Minimal OOXML reference deck (one slide, `{{title}}`) |
| [`samples/sample.pptx`](005/samples/sample.pptx) | 1,137 | The same deck with `{{title}}` → `Q3 review`, run properties kept |
| [`samples/sample.md`](005/samples/sample.md) | 56 | Normalized front matter plus body |
| [`samples/preservation-hashes.txt`](005/samples/preservation-hashes.txt) | 2,220 | Full before/after SHA-256 table |

The PPTX pair is a minimal OOXML container fixture, not a PowerPoint-authored deck; the fill test proves the text/format transform, not PowerPoint's full layout graph.

## Browser evidence

Run from `web/` with ports 4283–4286 against the mock provider (`document-model`); the first call writes a DOCX, the second renders the card, downloads the attachment, reloads the persisted part, finds the Library asset, and deletes the conversation while keeping the asset.

| Capture | Shows |
| --- | --- |
| [`m005-document-card-desktop.png`](005/m005-document-card-desktop.png) | The assistant answer, the `WORD DOCUMENT · 35 KiB` card, title, filename, Library link and Download action |
| [`m005-library-desktop.png`](005/m005-library-desktop.png) | Library search by the generated title, a `GENERATED` asset with `Document · 35 KiB` |

The live-provider browser gate (asking a real model for a DOCX) was **not run**: no provider credentials are configured in this environment, and the task explicitly forbids faking it. The mock-provider card/download/Library path and the direct dispatch tests cover the same server and web code.

## Commands and results

Run on 2026-11-16 from `/Users/davidbowman/projects/eggui`.

```text
cargo fmt --all -- --check
  → exit 0

cargo clippy --workspace --all-targets -- -D warnings
  → exit 0

cargo test --workspace --all-targets -- --test-threads=1
  → eggui-core 14 passed; eggui-integrations 27 passed; eggui-server 718 passed, 3 ignored; eggui-store 195 passed
  → 954 passed; 0 failed; 3 ignored (one is write_closure_samples)

npm --prefix web run check
  → svelte-check found 0 errors and 0 warnings

npm --prefix web run test
  → 71 test files passed; 856 tests passed (0 failed)

npm --prefix web run build
  → built successfully (vite; no build errors)

cargo check -p eggui-server --no-default-features
  → exit 0; no warnings; neither document tool is compiled or advertised

cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 \
  EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 \
  npx playwright test e2e/attachments-m005.spec.ts
  → 2 passed

cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 \
  EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 \
  npx playwright test e2e/foundation.spec.ts --grep "framed MCP contract"
  → 1 passed (the exact ordinary-chat tool list now includes write_document and edit_document)
```

Verification note: the final full Rust run was clean (954 passed, 0 failed, 3 ignored). An earlier full run had three pre-existing coding timing failures (`a_completed_coding_call_persists_exactly_one_result_part`, `build_software_returns_the_compact_result_and_persists_the_session`, `stopping_a_coding_turn_cancels_it_and_keeps_the_workspace_usable`). All three passed on the immediate `cargo test -p eggui-server coding` rerun (150 passed), and the final full run was clean. No M005 test failed in any run.

## Deviations and interpretations

1. **Two dependencies adopted, two audited and rejected.** The plan named four candidates. `docx-rs` is subsumed by `docrs` (creation with reference styles) and `umya-spreadsheet` cannot meet the untouched-part preservation invariant because it rewrites the package. The adopted pair is MIT / MIT-OR-Apache-2.0 and pinned with `=`.
2. **XLSX editing rewrites one worksheet part.** `set_cell`/`set_range` are applied by a `quick-xml` pass over `xl/worksheets/sheetN.xml`; every other zip part is copied decompressed unchanged. This is what makes the preservation hash assertion possible.
3. **PPTX cross-run tokens are a warning.** A token fully inside one run is replaced by splitting that run into up to three runs with the original `a:rPr`. A token that spans runs, or lives in a run with a break/field, cannot be replaced without merging formatting and is reported as `token_split_across_runs`/`token_in_complex_run`; the deck keeps that text. Missing tokens and a missing slide index are covered.
4. **Scheduled runs are allowed to author.** Plan §5.5 makes a scheduled report a primary use case. Scheduled task runs now see `write_document`; they still have no branch attachment context, so `edit_document` and a `reference_attachment_id` return `attachment_not_found`. This adds a write capability without granting attachment reading.
5. **No per-tool switch yet.** The Tools M001 catalog is not implemented, so the tools use `ToolAvailability.documents_allowed` and the default-on `documents` feature, as §5.5 permits. `attachment_tools_enabled` intentionally does not gate them; it remains the read-only file-tool switch.
6. **The CPU budget is an elapsed-time check.** Generation runs in `spawn_blocking`; cancellation is sampled before and after, and a pass over 120 seconds is discarded with `budget_document_cpu`. The budget cannot interrupt a crate mid-parse, matching the plan's "check between stages" wording.
7. **XLSX column formats use a closed vocabulary:** `general`, `text`, `integer`, `decimal`, `currency`, `percent`, `date`, `datetime`, `number`. Unknown names are refused instead of guessed.
8. **Table addressing:** `set_table_cell.table` is 1-based document order; `row`/`column` are zero-based. XLSX cells are A1 references. `set_cell` takes exactly one of `value` or `formula`.
9. **Output kind:** generated DOCX/XLSX/PPTX keep their `docx`/`xlsx`/`pptx` attachment kind so the existing extractor can read a generated file back; Markdown is `text`. The Library display kind comes from the existing `library_kind_for` mapping (`document`, `spreadsheet`, `presentation`, `text`).
10. **`docrs` output warnings are redacted.** The writer's report is passed through `report.redact()` before its warning codes/messages reach the tool result, so no source text is echoed.

## Known risks and limits

- Markdown → Word style mapping is lossy for complex Markdown; HTML, math and unsupported constructs become redacted warnings rather than rich content.
- PPTX fill is text-only: no new slides, layouts, images, charts or notes; cross-run tokens are not replaced. The sample deck is a structural fixture, not a PowerPoint-authored deck.
- The 2 MiB per-document cap means a large spreadsheet cannot be edited even when the input is well below the 25 MiB attachment cap.
- An OOXML reference with an embedded OLE object is refused (`word/`, `xl/` or `ppt/embeddings/`) because an embedded object can carry a macro; the owner must remove it before using the file as a template.
- `docrs` 1.0.0 is a new writer; it and `rust_xlsxwriter` are pinned and must be re-audited on upgrade. `docrs`'s `max_output_bytes` is set to the attachment cap, so a larger package is refused rather than stored.
- No per-tool UI switch until Tools M001; disabling the whole `documents` feature requires a build flag.
- No DOCX→PDF conversion, PDF editing, inline document preview, OCR, comments, tracked-changes review, charts or pivot tables.
- Scheduled-backed document authoring is available but cannot edit an existing file because scheduled runs have no attachment context.
- The browser evidence is mock-provider only; a live model's tool-argument quality is not measured here.
