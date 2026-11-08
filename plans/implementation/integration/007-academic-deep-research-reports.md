# Integration M007 — Academic deep-research reports and verified PDF delivery

Status: **closed with known limits** (2026-11-08) — ADR-0007 accepted; implementation committed at `c3fd708`; closure evidence at `plans/closure/integration/007-status.md`.

Refs: `plans/adrs/ADR-0007-academic-deep-research-pdf-reports.md`, ADR-0006, `plans/closure/integration/006-status.md`.

## 1. Objective

Turn explicit deep research into a document-producing mode. A deep run must spend more resources on discovery and verification, write a structured academic paper, build an academic reference list from verified evidence, render a local PDF, and show that PDF as a download instead of repeating the report inline. Ordinary web search must keep its current inline citation behavior.

## 2. Requirements

- The deep system prompt requests an academic paper with title, a 150–250 word abstract, keywords, numbered sections, methodology, findings, discussion, verification/limitations, conclusion, and exact `[source:ID]` citations.
- The model must not produce a bibliography; the server converts source IDs to numbered citations and appends the reference list.
- Every in-text citation shown in the PDF must map to a fetched local evidence row. Unknown IDs are removed and counted.
- Deep discovery gets a larger bounded budget: six planner perspectives, 20 results per perspective search, 24 initial reads, two gap-fill rounds, up to 8 additional reads, 32 total reads, 32–48 cards, 33,600 characters of card context, and a 6,000-character brief.
- The model gets 16 searches, 24 fetches, and 20 provider rounds for deep runs.
- A post-draft, non-tool verification pass checks the draft against the evidence cards, removes or qualifies unsupported claims, and returns the final paper. Failure falls back visibly to the draft.
- The final paper is rendered locally to PDF with academic styling and a reference section.
- The PDF is stored as an attachment and linked from the assistant message with a `research_paper` part. The chat shows a download card, not the paper body.
- The report text remains in the message for FTS, copying, branching, regeneration, and future provider context.
- Normal web search messages continue to render inline Markdown and favicon citations.
- No schema migration, new provider tool, external PDF service, or non-loopback path.

## 3. Work packages

### WP1 — Report prompt and budgets

- Add the academic report system message for deep runs.
- Update planner prompt and perspective labels to include `academic`.
- Raise deep search/fetch/round and discovery/read/card budgets.
- Add two-round gap filling and chunked `batch_fetch` reads.
- Add the verification-editor request with timeout, output cap, cancellation, and usage logging.

### WP2 — Local PDF renderer

- Add a server-owned Markdown subset parser: headings, paragraphs, lists, block quotes, code blocks, simple tables, and rules.
- Add citation rewriting, unknown-ID removal, reference ordering, and fallback bibliography.
- Render a title page, abstract, keywords, body, headers, footers, page numbers, and references.
- Use standard PDF fonts and ASCII/WinAnsi-safe sanitization; reject oversized reports.
- Unit-test citation mapping and PDF magic/size.

### WP3 — Completion and persistence

- Extend the terminal `Completed` event with optional `final_text` and `research_paper` artifact.
- Use `final_text` when committing the assistant message and run record.
- Add the `research_paper` part and `message_attachments` link when the PDF is committed.
- Keep unknown field compatibility for existing event rows.
- Add store coverage for verified-text replacement and attachment protection.

### WP4 — Chat surface

- Render `research_paper` as an accessible PDF download card.
- Hide the inline report body for that assistant message.
- Keep copy, branch, retry, search, and source-panel behavior consistent.
- Leave ordinary search citation rendering untouched.

### WP5 — Verification and fixtures

- Update the mock provider for six planner queries, six-result perspective fixtures, two gap rounds, and a verifier response with citations/tables.
- Cover PDF download, no inline report, unknown citations, planner fallback, all-perspective failure, partial failure, cancellation, and unchanged standard search.
- Update screenshots under `plans/closure/integration/007/screenshots/`.

### WP6 — Documentation and closure

- Update README, architecture/search-integration.md, architecture/chat-flow.md, architecture/supported-features.md, the roadmap, and the registry.
- Add a closure record with command results, live smoke evidence, PDF sample, known limits, and recommendation.

## 4. Focused tests

- Citations are numbered by first use; unknown IDs are removed; references contain only cited evidence.
- The PDF starts with `%PDF-`, contains a title page/reference section, and stays under the attachment limit.
- A completed deep run stores verified text, a `research_paper` part, and a referenced attachment.
- The UI hides the inline report and downloads the PDF with a `.pdf` filename.
- Ordinary web search still renders inline citations and favicon links.
- Verifier timeout/failure produces a visible warning and a draft PDF.
- Post-M007 UI cleanup: transcript role labels and relative timestamps are removed; each calendar day gets a date/time divider and each message exposes an absolute timestamp on hover. Sidebar rows omit dates and use hover timestamps.
- Completed runs persist a bounded `work` content part with duration, reasoning, and ordered tool activity. The transcript shows collapsed `Worked for …` disclosure and a live `Working · timer` while generating.
- Sidebar generation state is reconciled from the local active run, terminal events, latest-run polling, and a low-frequency list refresh; selected rows no longer trust stale API `generating` flags.
- The model picker is height-bounded inside the viewport so connection chips remain reachable with multiple connections.
- Planner failure, all-perspective failure, partial failure, and cancellation still complete or cancel without a corrupt PDF.
- No raw evidence framing enters the final report body or PDF.

## 5. Verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
```

## 6. Acceptance

- Deep runs produce a downloadable academic PDF and do not show the paper inline.
- The PDF has a title page, abstract, structured sections, and an academic reference list built from valid source IDs.
- The verification pass runs before completion and visibly falls back if unavailable.
- Deep budgets are larger but bounded; cancellation works during discovery, verification, and PDF preparation.
- Ordinary web search and its citations are unchanged.
- No schema migration, provider tool expansion, external PDF service, or network path is introduced.
- Full Rust, web, browser, and live checks pass.

## 7. Out of scope

- LaTeX/Pandoc/browser rendering, HTML-to-PDF, or hosted PDF services.
- Arbitrary report templates, user-selected citation styles, author metadata editing, or figure/photo embedding.
- Recursive verification agents or multiple independent model verifiers.
- Including generated PDF bytes in portable exports.
- Changing standard search budgets or inline citation presentation.

## 8. Evaluation

Use at least 10 deep tasks across broad comparison, contested evidence, narrow technical, current-events, and entity-rich landscape categories. Record planner validity, discovery/read counts, verification outcome, citation mapping, unknown IDs, PDF bytes/pages, provider tokens, latency, and fallback behavior. At least 9/10 runs must produce a PDF with 100% known in-text citation IDs; report any quality limits honestly.

## 9. Implementation evidence

Final merged-tree gates:

- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: passed.
- `cargo test --workspace --all-targets --locked -- --test-threads=1`: passed (Rust core 1, integrations 20, server 54, store 40; 115 total).
- `npm --prefix web run check`: 0 errors, 0 warnings.
- `npm --prefix web run test`: 8 files, 74 tests passed.
- `npm --prefix web run build`: passed; existing Vite chunk advisory remains.
- `EGGUI_E2E_PORT=<free> npm --prefix web run test:e2e`: 29 tests passed.

Live evaluation used Eggsearch 0.4.4 and `ocg` / `muse-spark-1.3-contributor` across ten deep tasks:

- 10/10 completed with downloadable academic PDFs (8–12 pages, 191,911–353,961 bytes).
- 9/10 reports verified; one visible `draft` fallback.
- 8/10 planner plans valid (7 directly logged; task 2 inferred from 46 reviewed sources); two visible single-search fallbacks still produced PDFs with narrower evidence (9–10 reviewed sources).
- 0 out-of-range citation numbers and 0 raw `[source:` tokens in rendered PDFs.
- Median 26 cited sources, 55.5 reviewed; median end-to-end 157.9s, p95 169.7s.
- The live PDF card and browser download were verified; see `plans/closure/integration/007/screenshots/live-pdf-card-desktop.png` and `plans/closure/integration/007/live/`.

Full live table, aggregate metrics, requirement evidence, and known limits are in `plans/closure/integration/007-status.md`.
