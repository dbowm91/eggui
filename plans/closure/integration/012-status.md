# Integration M012 Closure — Report export formats and card

Status: **closed** (2026-11-10)

Plan: [Integration M012](../../implementation/integration/012-report-export-formats.md)

ADRs: [ADR-0007](../../adrs/ADR-0007-academic-deep-research-pdf-reports.md), [ADR-0013](../../adrs/ADR-0013-exhaustive-deep-research.md)

Roadmap: [integration roadmap](../../subsystems/integration-roadmap.md)

Baseline: `main` at `87c3c58`, SQLite schema 21, plus the uncommitted Memory M005–M008, Attachments M002–M004, Scheduled Tasks M001, Library M001, Integration M008 and M013 work. This is an explicit uncommitted-tree record, as M012 §15 permits; no commit was made.

## Implementation summary

### WP1 — Markdown export rendering

- `research_paper::PreparedReport` now carries `export_markdown`. It is built from the same citation-numbered text used by the PDF plus a generated `## References` section, with the canonical plain title restored as the first `# ` heading.
- `reference_line(index, source, date)` is the single formatter used by both the PDF renderer and the Markdown export, so title, domain, URL, access date, and first-use order cannot diverge.
- `markdown_attachment_name` shares the existing slug/date builder with `attachment_name` and appends `.md`; the PDF name, bytes, and layout are unchanged.
- Unknown source IDs are removed before either renderer runs. With no known citations, Markdown uses the same reviewed-source bibliography as the PDF; with no evidence, the References section is omitted. No `[source:` token reaches the export.

### WP2 — Artifact, store, and attachment plumbing

- Core adds `ResearchPaperExport { format, attachment_id, name, media_type, bytes }` and an optional, serde-defaulted `exports` array on `ResearchPaperArtifact`. Old artifacts and bundles parse unchanged; unknown future formats are tolerated.
- The `research_paper` message part writes `exports` only when non-empty. The primary `attachment_id`, `name`, `media_type`, and `bytes` still describe the PDF; the M008 `audit` field is preserved unchanged.
- The completion path stores the PDF first, then Markdown as `text/plain`. A Markdown storage or registration failure keeps the PDF and appends the visible activity warning `Deep research · Markdown export unavailable; the PDF is still available`. A failure after either store (cancellation, sequence error, event append) deletes and unregisters every stored export through `discard_report_attachments`.
- Every successful export gets a `message_attachments` row, deduplicated by attachment ID. `message_attachment_ids` now returns the primary plus every `exports[].attachment_id`, which protects both files from deletion/GC and validates both on import. Old parts without `exports` return only the primary.
- Provider grounding deliberately continues to use the primary attachment only (`message_primary_attachment_ids`), so generated exports do not become user-attachment excerpts on later turns.
- `MAX_OBJECTS` was already 512 (M002), the store total is 1 GiB, and the per-file limit is 25 MiB, so no quota change was needed or made.

### WP3 — Card UI and fallback

- `ResearchPaperCard` is now a labelled section containing the icon, title, meta line, and one download action per export. Each action has `data-format`, a download attribute, a visible `PDF`/`Markdown` label, and a distinct `aria-label` (`Download <title> as PDF` / `Download <title> as Markdown`).
- The meta line shows the format summary, cited-source count, primary PDF size, and the M008 audit label (`citation audit passed` / `draft · N issues` / legacy `evidence checked` / `draft verification`).
- When `exports` is absent or empty, the card renders exactly the old primary PDF action. Unknown formats get a bounded readable label. No inline styles, color literals, or nested interactive elements were added.
- CSS uses existing variables and adds only `.research-paper-actions` plus link hover/focus states and the mobile margin adjustment.

### WP4 — Browser evidence, docs, and closure

- `messageResearchPaper` parses `exports` defensively: valid entries require a non-empty attachment ID and name, malformed entries are dropped, and at most eight valid entries are retained. Old parts yield an empty export array and the card fallback.
- The deep browser test now clicks the PDF action (not the card), asserts both download filenames and bodies, checks the `research_paper` part's two `exports`, fetches both attachment IDs, and asserts `application/pdf` plus `text/plain`.
- New M012 capture: `plans/closure/integration/012/screenshots/deep-research-export-formats-desktop.png`. The inspected artifacts are under `plans/closure/integration/012/artifacts/` (generated fixture evidence, no secrets).
- Documentation updated: `architecture/search-integration.md`, `architecture/conversation-storage.md`, `architecture/supported-features.md`, `architecture/library.md`, `README.md`.

## Requirements and evidence

| Requirement (plan §13 / §10) | Evidence |
|---|---|
| Card shows title, verification/audit status, and both PDF and Markdown actions; old messages show PDF only | `web/src/lib/components/chat/research-paper-card.test.ts` (two-link, fallback, unknown-format, keyboard, draft-label, no-inline-style cases); `web/src/lib/app-state.attachments.test.ts` (old part, valid/malformed/capped exports); browser deep test asserts `PDF + Markdown` and both `aria-label`s; capture below shows the rendered card |
| PDF download unchanged in name, bytes, and content type | PDF action still uses the primary `attachment_id`/`name`; browser asserts a `.pdf` filename and `%PDF-`; the stored fixture PDF starts `%PDF-1.3`; `cargo test -p eggui-server research_paper` still passes all PDF/citation tests |
| Markdown download is a `.md` file with the full verified report and the same first-use numbering/reference order; no `[source:` | `research_paper::tests::export_markdown_uses_pdf_citation_numbers_and_reference_order`, `export_markdown_removes_unknown_citations_and_keeps_the_reference_order`, `reference_line_matches_the_pdf_reference_shape`; browser asserts title start, a numbered citation, `## References`, and no `[source:`; stored artifact inspected below |
| Both attachments are registered and deletion-protected; Markdown failure keeps the PDF; later failure deletes both | `crates/eggui-store` completion test asserts both `message_attachments` rows, `attachment_is_referenced` for both, and that `unregister_attachment(markdown)` is refused; `crates/eggui-server` tests cover both-stored, Markdown-oversize-keeps-PDF, PDF-failure-stores-nothing, and shared cleanup; `discard_report_attachments` is used on every post-store failure path |
| No schema migration, new route, inline style, or external service; ordinary search/memory/incognito/PDF layout unchanged | Schema remains 21; the only route used is the existing `GET /api/v1/attachments/{id}`; the card has no inline style; full Rust/web/browser gates pass, including ordinary search, memory, incognito, attachments M003/M004, scheduled tasks and Library tests |
| Old messages/events keep working | Core test parses an artifact without `exports`; store test `message_attachment_ids` returns only the primary for an old-shaped part; component test renders one PDF link with `exports: undefined` |
| Import requires both export attachments | `crates/eggui-store` test `import_availability_requires_every_export_attachment` fails for the Markdown ID until it is registered, then passes; the same helper drives `validate_attachment_availability` |
| Library reference safety for the second file | Both exports are captured as `generated` Library assets (`pdf` and `text`); the Library browser test asserts two generated assets for the run, and the attachments storage test confirms a sent file and both report files survive conversation deletion |

## Exact commands and results

```text
$ cd /Users/davidbowman/projects/eggui
$ cargo fmt --all -- --check
FMT_OK
```

```text
$ cargo clippy --workspace --all-targets -- -D warnings
    Checking eggui-server v0.1.0
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 6.29s
```
Exit 0; no warnings.

```text
$ cargo test --workspace --all-targets -- --test-threads=1
test result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s   (eggui-core)
test result: ok. 25 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.19s   (eggui-integrations)
test result: ok. 381 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 44.94s (eggui-server)
test result: ok. 132 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 15.28s (eggui-store)
```
Total 552 passed, 0 failed.

```text
$ cargo test -p eggui-server research_paper -- --test-threads=1
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 371 filtered out; finished in 0.08s
```

```text
$ cargo test -p eggui-store research_paper -- --test-threads=1
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 130 filtered out; finished in 0.06s
```

```text
$ npm --prefix web run check
svelte-check found 0 errors and 0 warnings
```

```text
$ npm --prefix web run test
Test Files  48 passed (48)
     Tests  528 passed (528)
  Duration  38.16s
```

```text
$ npm --prefix web run build
dist/assets/index-DyKZxCeJ.js  1,567.69 kB │ gzip: 475.34 kB
✓ built in 15.34s
```
The >500 kB chunk advisory is pre-existing and not an error.

```text
$ rm -rf target/e2e-data target/e2e-config
$ cd web && EGGUI_E2E_PORT=4273 npx playwright test
...
91 passed (3.9m)
```
Port 4173 is held by an unrelated `ssh` process, so the suite used 4273 as directed. Three earlier full runs were red before the final green run: the first served a stale `web/dist` and correctly failed the new card assertions; the next two exposed order-dependent races in pre-existing tests (an upload/send race in the attachments storage and M003 injection tests, and a detached mobile project-menu item). The bundle was rebuilt and those tests were stabilized with an upload-ready wait and a dispatched menu click; the final full run above is green. No product behavior was changed for those fixes.

## Browser evidence

- Capture: `plans/closure/integration/012/screenshots/deep-research-export-formats-desktop.png` (1280×720 PNG). It shows the report card with `PDF + Markdown · 4 cited sources · 26 KiB · citation audit passed`, the `PDF` and `Markdown` actions, and the `Save to Library` action below the card.
- The deep test asserted both actions are links with distinct `aria-label`s and `.pdf`/`.md` download names; the PDF body starts with `%PDF-`, and the Markdown body starts with `# Fixture Academic Research Report`, contains a numbered citation and `## References`, and contains no `[source:`.
- The same test fetched both attachment IDs and asserted `application/pdf` and `text/plain`; the Markdown API body equals the downloaded file. It also asserted `paperPart.exports` is exactly `['pdf', 'markdown']` with the PDF export sharing the primary `attachment_id`.

## Both artifacts inspected

Stored under `plans/closure/integration/012/artifacts/`:

| Artifact | Inspection | SHA-256 |
|---|---|---|
| `fixture-academic-research-report-2026-11-10.md` | 2,861 bytes; starts `# Fixture Academic Research Report`; includes `## Abstract`, `**Keywords:** fixture research, evidence quality, verification`, sections 1–7, citations `[1]`–`[4]` in first-use order, and a `## References` list `[1]`–`[4]` with title, domain, URL, and `Accessed 2026-11-10.`; zero `[source:` matches | `7c89b3159de77e753346d67de11305636fabd8a016dcbd686b6543938424c32b` |
| `fixture-academic-research-report-2026-11-10.pdf` | 26,310 bytes; first bytes `%PDF-1.3`; server returned `application/pdf`; remains the primary attachment | `4cdf9208f87522362c6feb6731d36f32a778e427414fb720ff2c9dad02fda7a3` |

The Markdown reference tail is, verbatim:

```text
## References

[1] "Fixture recent source 1". q2735198260-0.fixture4.example.com. https://q2735198260-0.fixture4.example.com/research/compare_fixture_library_report_sourc/0. Accessed 2026-11-10.

[2] "Fixture recent source 2". q2735198260-1.fixture5.example.com. https://q2735198260-1.fixture5.example.com/research/compare_fixture_library_report_sourc/1. Accessed 2026-11-10.

[3] "Fixture target source 1". q3883142890-0.fixture4.example.com. https://q3883142890-0.fixture4.example.com/research/compare_fixture_library_report_sourc/0. Accessed 2026-11-10.

[4] "Fixture target source 2". q3883142890-1.fixture5.example.com. https://q3883142890-1.fixture5.example.com/research/compare_fixture_library_report_sourc/1. Accessed 2026-11-10.
```

## `research_paper` part shape

Field shape verified by the store completion/import tests and the deep browser assertion:

| Field | Value |
|---|---|
| `type` | `research_paper` |
| `attachment_id` | primary PDF attachment UUID; equals `exports[0].attachment_id` |
| `name` | `fixture-academic-research-report-2026-11-10.pdf` |
| `media_type` | `application/pdf` |
| `bytes` | `26310` in the inspected fixture |
| `title` | `Fixture Academic Research Report` |
| `cited_sources` | `4` in the inspected fixture |
| `source_count` | present, bounded evidence count |
| `verification` | `verified` or `draft`; unchanged M008 meaning |
| `audit` | optional M008 counters, preserved when present |
| `exports` | `[{ format: "pdf", attachment_id: <pdf>, name: "...pdf", media_type: "application/pdf", bytes: 26310 }, { format: "markdown", attachment_id: <md>, name: "...md", media_type: "text/plain", bytes: 2861 }]` |

`exports` is omitted from the part when empty, so old-shaped parts are byte-identical apart from no new field.

## Old-message fallback

- `web/src/lib/components/chat/research-paper-card.test.ts` renders a paper with `exports: undefined` and asserts exactly one `a[data-format="pdf"]`, the primary `href`/`download`, and the PDF-only label; no Markdown action exists.
- `web/src/lib/app-state.attachments.test.ts` parses an old part and asserts `exports` is `[]`; malformed exports are dropped and valid entries are capped at eight.
- Core parses an old artifact without `exports`; store `message_attachment_ids` returns only the primary for an old part.
- No retroactive Markdown is generated for old messages.

## Deviations from the plan

- **Stale attachment constants.** The plan expected `MAX_OBJECTS` 256, a 128 MiB total cap, and a 768 KiB per-file cap. The current tree already has `ATTACHMENT_MAX_OBJECTS = 512`, a 1 GiB total cap, and a 25 MiB per-file cap from Attachments M002. No quota change was made; two report objects fit comfortably.
- **Library M001 post-dates the plan.** The second export is now captured as a `generated/text` Library asset and the PDF as `generated/pdf`, with the Markdown title suffixed ` (Markdown)`. This is required so deleting the source chat cannot orphan either export. The Library browser test now expects two generated assets for a report. A direct-capture failure remains recoverable through the existing uploaded backfill.
- **Provider grounding stays primary-only.** `message_attachment_ids` covers both files for deletion/import, while `attachment_manifest_for_branch` uses a primary-only helper so the new Markdown export does not enter ordinary prompt grounding on later turns.
- **Shared reference formatter.** `reference_line` was extracted verbatim from the PDF renderer. The PDF output tests and the reference-line test pass unchanged; no PDF layout/font/page/reference style changed.
- **Markdown media type.** The stored Markdown is `text/plain` from byte sniffing; the `.md` filename and `Content-Disposition` drive the download. No `text/markdown` detector was added.
- **Browser-test stabilization.** Three pre-existing order-dependent tests were made deterministic: an upload-ready wait in `attachments-m003.spec.ts` and the storage panel test, and a dispatched click for the mobile project menu item. These are test-only changes; the final full suite is green.

## Known limits

- Markdown is served as `text/plain`, not `text/markdown`. The `.md` filename is the format signal.
- Portable export bundles carry the `research_paper` part and its `exports`, but never attachment bytes. Importing a bundle requires both local attachment objects to exist, exactly as for the primary PDF.
- Only PDF and Markdown are delivered. HTML/DOCX/EPUB/LaTeX, a render route, a client-side Markdown renderer, and portable export of report bytes remain out of scope.
- Old reports are not backfilled with a Markdown export.
- Two objects per report consume the shared 512-object / 1 GiB store; reports remain bounded by the existing 80 KiB report-text cap and 25 MiB per-file limit.
- Library capture is best-effort and logged on failure; the report card and the import/uploaded backfill remain the recovery paths, consistent with the PDF behavior.

## Recommendation

**closed.** All acceptance criteria and gates pass, the PDF remains primary and byte-compatible, Markdown is citation-correct with no raw source tokens, both files are registered/referenced/cleaned up, and old messages keep the PDF-only card.
