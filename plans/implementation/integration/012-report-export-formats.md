# Integration M012 — Report export formats and card

Status: **closed** (2026-11-10) — WP1–WP4 implemented; Rust, web, and browser gates pass; PDF remains primary and Markdown is additive. See [012-status](../../closure/integration/012-status.md).
Primary class: capability/polish with artifact, storage, and accessibility invariants.
Refs: [ADR-0007](../../adrs/ADR-0007-academic-deep-research-pdf-reports.md), [Integration M007](007-academic-deep-research-reports.md), [Integration M008](008-exhaustive-deep-research.md), `plans/subsystems/integration-roadmap.md`, `architecture/search-integration.md`, `architecture/conversation-storage.md`.

## 1. Repository baseline

At plan time the verified report path is:

- `prepare_report` strips the model’s reference section, rewrites known `[source:ID]` tokens into numbered `[n]` citations for the PDF, removes unknown IDs, and renders the PDF locally (`crates/eggui-server/src/research_paper.rs:110-166`, `:183-225`).
- The PDF reference list is generated from the cited evidence in first-use order, using `[n] "Title". domain. URL. Accessed date.` (`research_paper.rs:1385-1412`).
- `PreparedReport` returns the clean in-app Markdown (with `[source:ID]` tokens), the PDF bytes, the title, citation/source counts, verification status, and unknown-citation count (`research_paper.rs:22-31`).
- The `Completed` event carries a `ResearchPaperArtifact` with one `attachment_id`, `name`, `bytes`, title, counts, and verification (`crates/eggui-core/src/lib.rs:157-166`). The store writes a `research_paper` message part with those fields and inserts one `message_attachments` row (`crates/eggui-store/src/lib.rs:4906-4918`, `:4953-4958`).
- The chat renders `ResearchPaperCard`, a single anchor to `/api/v1/attachments/{id}` with `download`, and hides the inline report (`web/src/lib/components/chat/ResearchPaperCard.svelte:14-31`, `MessageItem.svelte:58-67`). `messageResearchPaper` parses only the primary `attachment_id` (`web/src/lib/app-state.svelte.ts:2496-2512`).
- The attachment route serves the stored media type with `Content-Disposition: attachment; filename="…"` (`crates/eggui-server/src/main.rs:500-504`, `:1459-1489`). `AttachmentStore::put` sniffs bytes: PDF is `application/pdf`; valid UTF-8 text is `text/plain` (`main.rs:659-795`, `:861-887`). The object quota is 256 (`main.rs:667`).
- Portable export includes message content and events but not attachment bytes (`crates/eggui-store/src/lib.rs:3046-3117`); import validates that referenced attachments already exist locally (`:6212+`). Generated PDFs are already outside portable bundles.
- The browser deep test clicks the card itself and expects a PDF download (`web/e2e/foundation.spec.ts:806-850`). M008 will update the deep counts and may add audit fields; M012 must preserve them.

Record the exact tree and schema at start. Preserve the uncommitted Memory M005–M008 line; do not run `git add -A`, `git checkout`, `git stash`, or `git reset`, and never touch `.worktrees/`.

## 2. Objective

Turn the PDF-only report card into a report card that can export the same verified report in multiple formats, beginning with PDF and Markdown. The Markdown export must be the full citation-numbered report with a reference list, not the raw in-app text with `[source:ID]` tokens. The design must be additive and extensible to future formats without a new route, schema migration, or a second report-generation pass.

## 3. Readiness and typed dependencies

- **Hard:** Integration M007 closed.
- **Interface:** `PreparedReport`/`prepare_report`, `ResearchPaperArtifact`, the `research_paper` message part, `AttachmentStore` and `/api/v1/attachments/{id}`, `message_attachment_ids` import validation, and `ResearchPaperCard`.
- **Soft:** M008’s optional audit fields. M008 may add `audit` to the same artifact and card label; M012 must preserve it and must not assume the field exists. Sequence M008 first or freeze field names before parallel work.
- **Operational:** do not rewrite M007 closure screenshots. Add M012 browser evidence under a new closure directory. The existing deep e2e evidence path in `foundation.spec.ts` is shared; coordinate the path change with M008.

## 4. Inspected current-state evidence

The server already computes the exact numbered Markdown used by the PDF, but keeps it local: `pdf_markdown` is derived in `prepare_report`, then converted to PDF blocks and discarded. Only `clean_markdown` (raw tokens) and the PDF bytes are returned. The reference list is also built locally inside the PDF renderer, so there is no exported Markdown counterpart.

The card has no format concept. It is one `<a>`; the whole card is the download action, and the inline report is hidden. Adding a second format means changing the card from an anchor to a container with two actions; the existing e2e that clicks the card will need to click the PDF action instead.

The attachment store can hold a Markdown file without a new route, but `put` will record it as `text/plain` because `.md` is valid UTF-8 and there is no Markdown sniff. The download route still uses the stored name, so a `.md` filename downloads correctly; the media type is `text/plain`, not `text/markdown`. Adding a Markdown detector would touch shared upload validation and is not necessary for this milestone.

A second attachment per report consumes one more object against the 256-object quota and one more attachment table row. The total byte quota is 128 MiB; report PDFs are ~200–350 KiB and Markdown ~30–60 KiB, so the object cap is the practical limit at current report sizes. Raising it to 512 supports roughly 256 reports and still stays under the byte cap at those sizes; a higher bound needs a quota review.

`message_attachment_ids` currently reads only the primary `attachment_id` from a `research_paper` part. If the Markdown attachment is referenced only from an `exports` array, import validation and deletion protection would not see it; `unregister_attachment` would allow deleting a referenced file. This must be fixed in the same pass.

## 5. Invariants

- The PDF remains the primary artifact. Existing `attachment_id`, `name`, `bytes`, and `media_type` fields keep their current meaning; old messages and older parts keep working.
- PDF and Markdown are generated from the same verified text, use the same first-use citation numbering, and have the same reference order. They may differ only in presentation.
- The Markdown export contains the full report (title, abstract, keywords, sections, references) and no raw `[source:ID]` tokens.
- All artifact/part additions are optional and serde-defaulted. No schema migration.
- Both attachments are registered, referenced from `message_attachments`, protected from deletion, and cleaned up if a later completion step fails.
- No new HTTP route, network path, or external service. Downloads use the existing attachment route.
- The card is keyboard accessible, has distinct labels for each format, uses existing CSS variables/classes, and adds no inline styles or color literals.
- The inline report remains hidden while the card is shown; the message text remains available for search, copy, branching, retry, and provider context.
- Ordinary search, memory, incognito, PDF layout, and export/import behavior outside the new part fields do not regress.

## 6. Non-goals

- HTML, DOCX, EPUB, or LaTeX exports in this pass. The `format` string is extensible, but only `pdf` and `markdown` are delivered.
- An on-demand server rendering route or a per-request Markdown generator.
- Changing the PDF layout, fonts, page size, cover, or reference style.
- Including attachment bytes in portable export bundles. This remains a documented limit.
- Changing the report prompt, verification, planner, or deep budgets (M008).
- A new report mode, composer control, or download-all-formats archive.
- A client-side Markdown renderer that duplicates the server’s reference logic.
- A `text/markdown` content-type change in shared attachment validation.

## 7. Expected changes

### Server (`crates/eggui-server/src/research_paper.rs`)

- Add `export_markdown: String` to `PreparedReport`. Build it from the citation-numbered `pdf_markdown` plus a `## References` section. Extract a shared `reference_line(index, source, date)` helper so the PDF and Markdown cannot diverge.
- Add `markdown_attachment_name(title, generated_at_ms)` or generalize `attachment_name` with an extension parameter; keep the existing PDF name behavior.
- Ensure the Markdown export contains no `[source:` tokens; unknown IDs are already removed before this point. If there are no references, omit the References section.
- Tests: numbered citations and references match the PDF order; no raw tokens; unknown IDs removed; no-citation fallback; empty export rejected; name slug/extension.

### Server (`crates/eggui-server/src/main.rs`)

- In `complete_research_report`, store the PDF first, then the Markdown. If Markdown storage fails, keep the PDF, add a visible activity warning, and continue; a report is not lost because its secondary format failed.
- Build the artifact with an `exports` array containing both successful formats. Keep the primary fields pointing at the PDF.
- Clean up both attachments if a later completion step fails; use a helper over the stored records so no path deletes only one.
- Register both attachments through the existing attachment table; the store part and `message_attachments` carry both.
- Raise `MAX_OBJECTS` from 256 to 512 (or document and test a higher bound) so two files per report do not exhaust the object quota prematurely; keep the byte quota and per-file limit unchanged.
- Tests: both stored; Markdown failure keeps PDF; later failure deletes both; artifact exports; old path with no Markdown.

### Core (`crates/eggui-core/src/lib.rs`)

- Add `ResearchPaperExport { format: String, attachment_id: String, name: String, media_type: String, bytes: u64 }`.
- Add `exports: Vec<ResearchPaperExport>` to `ResearchPaperArtifact` with `#[serde(default, skip_serializing_if = "Vec::is_empty")]`. Preserve any M008 audit field with its own serde default.
- Tests: old JSON parses with no exports; round trip preserves both formats; unknown formats are tolerated.

### Store (`crates/eggui-store/src/lib.rs`)

- Write `exports` into the `research_paper` message part when present; omit the field when empty so old-shaped parts stay identical.
- Insert `message_attachments` rows for every export, deduplicated; keep the primary row.
- Extend `message_attachment_ids` to collect the primary `attachment_id` and every `exports[].attachment_id`, deduplicated. This is what protects the Markdown file from deletion and validates it on import.
- Keep old parts without `exports` valid; import dry-run must accept them.
- Tests: part round trip; old part; two attachments; duplicate IDs; import availability for both.

### Web (`web/src/lib`)

- Extend `ResearchPaper` in `api.ts` with `exports?: Array<{ format: string; attachment_id: string; name: string; media_type?: string; bytes: number }>`.
- Extend `messageResearchPaper` to parse `exports` defensively: cap at eight, require an attachment id and name, and ignore malformed entries. If absent, keep the old primary-only shape.
- Rewrite `ResearchPaperCard` as a section with the icon, title, meta, and format actions. Render one link per export with `download`, a visible `PDF`/`Markdown` label, and distinct `aria-label`s. Use `data-format` for tests. If `exports` is missing/empty, render the existing single PDF link so old messages keep working.
- Keep the verification/audit label from M008; if present, show `citation audit passed` or `draft · N issues` alongside the formats.
- Add the card styles to `web/src/app.css` using existing variables and class conventions. No inline styles or color literals; no nested interactive elements.
- Tests: two links; fallback; malformed exports; keyboard focus; no inline style; format labels.

### E2E and fixtures

- Update the deep test to click the PDF action, not the card: assert a `.pdf` filename and `%PDF-`.
- Add a Markdown download: assert a `.md` filename, body starts with the report title, contains a numbered citation and `## References`, and contains no `[source:`.
- Fetch both attachment IDs from the `research_paper` part through `/api/v1/attachments/{id}`; assert `application/pdf` and `text/plain`, and that the Markdown body matches the download.
- Assert the part has two `exports`; keep the old-part fallback as a unit test.
- Capture M012 screenshots under `plans/closure/integration/012/screenshots/`; do not rewrite M007’s evidence.
- Keep the fixture provider’s verified paper and citations; the Markdown export must include the same references.

## 8. Work packages

### WP1 — Markdown export rendering

Add `export_markdown`, the shared reference line, the Markdown name, and the formatting tests. Verify that the PDF and Markdown cite the same sources in the same order and that the Markdown has no raw tokens. The no-citation fallback uses the reviewed-source bibliography, matching the PDF, rather than an empty reference section.

### WP2 — Artifact, store, and attachment plumbing

Add the core export type, artifact field, part field, message-attachment rows, `message_attachment_ids`, cleanup, quota, and compatibility tests. Verify that both files survive completion, are protected from deletion, and clean up together on failure.

### WP3 — Card UI and fallback

Rewrite the card as a container with per-format links, preserve the audit/verification label, add CSS and accessibility tests, and keep the primary-only fallback for old messages. Verify keyboard order, labels, and no layout regression.

### WP4 — Browser evidence, docs, and closure

Update the e2e downloads and part assertions, capture new screenshots, update the architecture and storage docs, and record the closure with exact commands and known limits.

## 9. Crash, cancel, error, and compatibility semantics

- **Cancellation:** cancels before the PDF future; no attachment is stored after cancellation. If cancellation races the store, the completion path deletes any record it created, as today.
- **PDF failure:** fall back to the inline report with a visible warning; no Markdown-only card.
- **Markdown failure:** keep the PDF and the current card; add a warning; the artifact has only the PDF export.
- **Later event/store failure:** delete both stored attachments and unregister both; no orphan files or rows.
- **Old messages/events:** no `exports`; the card renders the primary PDF link. No retroactive generation.
- **Import/portable export:** attachment bytes remain outside portable bundles. The part’s exports are validated against locally available attachments; a missing Markdown attachment is an import error just like a missing PDF. Document that a portable bundle does not carry either file.
- **MIME:** Markdown is `text/plain` from sniffing; the `.md` name and `Content-Disposition` drive the browser’s file type. Do not claim `text/markdown` in the UI or tests.
- **Quota:** two objects per report; raise the object cap or document the limit. The byte cap remains 128 MiB, 768 KiB per file.

## 10. Focused tests

- `prepare_report`: Markdown contains title/abstract/body/references; citation numbers and reference order match; no `[source:`; unknown IDs removed; no citations with evidence -> reviewed-source bibliography; no evidence -> no References; name ends `.md`; PDF unchanged.
- Core: `exports` serde default; old artifact JSON; round trip; unknown format tolerated.
- Store: part with two exports; old part; `message_attachment_ids` returns both; duplicate IDs deduped; `message_attachments` rows; deletion blocked while referenced; import dry-run for both.
- Server completion: both attachments stored; Markdown failure keeps PDF; later failure deletes both; artifact exports; old path; content types.
- Web: card with two links; fallback; malformed exports; labels; keyboard; no inline style; audit label preserved.
- E2E: PDF and Markdown downloads; part exports; attachment API; Markdown body references; screenshot.

## 11. Broad tests and verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
cargo test -p eggui-server --locked research_paper -- --test-threads=1
cargo test -p eggui-store --locked research_paper -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
cd web && EGGUI_E2E_PORT=4187 npx playwright test --reporter=line
```

## 12. Documentation

- `architecture/search-integration.md`: report card formats, Markdown export content, attachment storage, old-message fallback, portable-export limit.
- `architecture/conversation-storage.md`: two attachment references per report, `message_attachment_ids` protection, import behavior.
- `architecture/supported-features.md`: PDF and Markdown report downloads.
- `README.md`: one line on report formats.
- `plans/subsystems/integration-roadmap.md`, `plans/registry.md`: M012 status.

## 13. Acceptance

- The report card shows the title, verification/audit status, and both PDF and Markdown actions; old messages show the PDF action only.
- PDF download is unchanged in name, bytes, and content type.
- Markdown download produces a `.md` file containing the full verified report and a reference list with the same first-use numbering as the PDF; no raw `[source:` tokens.
- Both attachments are registered and protected from deletion; a Markdown failure does not lose the PDF; a later failure deletes both.
- No schema migration, new route, inline style, or external service; ordinary search, memory, incognito, and PDF layout are unchanged.
- All Rust, web, and browser gates pass, with new M012 screenshots and a closure record.

## 14. Stop conditions

- The attachment store cannot register two files per report within the object/byte quota, and raising the quota is not acceptable.
- The shared reference formatter cannot be extracted without changing PDF output; stop and replan rather than allowing PDF/Markdown drift.
- The card cannot expose two downloads without breaking accessibility or the existing message layout.
- The change requires schema migration, a new route, or attachment bytes in portable export.
- M008’s artifact/audit fields are still moving; freeze them first.

## 15. Closure evidence and handoff

Closure requires implementation commits or an explicit uncommitted-tree record, a requirements-to-evidence matrix, exact command results, both download artifacts inspected, the `research_paper` part shape, the old-message fallback, browser screenshots, known limits (text/plain Markdown, portable-export bytes), and registry/roadmap updates. After M012, the report delivery line is complete for ADR-0007; further formats (HTML/DOCX) need a new plan, and portable report attachments need a separate export decision.
