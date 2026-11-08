# ADR-0007 — Academic deep-research reports with verified PDF delivery

Status: accepted (2026-11-07). Extends ADR-0006; it does not change ordinary web-search citations, the provider-facing tool allowlist, or the loopback-only Eggsearch boundary.

Related: `plans/adrs/ADR-0006-perspective-fanout-and-evidence-cards-for-deep-research.md`, `plans/implementation/integration/007-academic-deep-research-reports.md`, `architecture/search-integration.md`.

## Context

Deep research is an explicit, resource-heavy mode, but M006 still returned a long chat answer with inline citation bubbles. That is appropriate for ordinary web search, not for a report expected to be read or shared as a document. A deep run should spend materially more time and tokens on discovery, source expansion, and verification, and should deliver a structured academic-style paper as a downloadable PDF.

The existing M006 evidence cards already provide bounded, provenance-preserving material. The missing pieces are a report-oriented prompt, a verification pass, academic reference construction, deterministic PDF rendering, and a message surface that shows the PDF instead of duplicating the paper inline.

## Alternatives

1. Render the report in the browser and print to PDF. Rejected: no reliable headless browser or print service is part of the desktop build.
2. Invoke Pandoc, LaTeX, or a browser binary. Rejected: external runtime dependencies and packaging/security cost.
3. Send the Markdown to a hosted PDF service. Rejected: violates the local-first boundary and adds a new data egress path.
4. Keep the report inline and add a "download" link. Rejected: does not meet the requested report-first chat experience.
5. Use a server-owned Markdown-to-PDF renderer with embedded-standard PDF fonts. Chosen: deterministic, local, small dependency surface, and no new network path.

## Decision

### Report mode

For an explicit deep request, the system message instructs the answering model to produce an academic paper with a title, a 150–250 word abstract, keywords, numbered sections, methodology, findings, discussion, verification/limitations, and conclusion. The paper uses the exact `[source:ID]` tokens supplied by the evidence cards. The model must not produce a bibliography; the server owns citation validation and the reference list.

Deep reporting increases the bounded budget:

- six planner perspectives by default (5–7 accepted), including an academic/formal-source perspective;
- up to six 20-result perspective searches with at most four concurrent workers and a 20-second per-call timeout;
- 24 initial reads, up to two gap-fill rounds, up to eight gap reads, and 32 total reads;
- 32–48 deterministic cards, 700 characters per card, 33,600 characters of card context, and a 6,000-character brief;
- 16 model-facing searches, 24 fetches, and 20 provider rounds.

### Verification pass

After the answering model completes its draft, but before the run is marked complete, the server performs one bounded verification pass through the same provider connection with no tools. The verifier receives the deep evidence context and the draft. It must remove or qualify unsupported claims, resolve contradictions in favor of stronger and more independent evidence, and preserve exact source IDs.

The verifier is an evidence-qualification step, not a truth guarantee. If it fails or times out, the draft is used and the activity feed records the fallback. The verifier response is capped at 80 KiB and 180 seconds.

### Academic references and PDF

The server rewrites known source tokens to numbered citations for the PDF, removes unknown source IDs, and builds the reference list from the cited evidence in first-use order. If the paper has no valid citations, the reviewed sources are listed as a fallback bibliography. References use title, domain, URL, and access date.

The PDF is rendered locally from the verified Markdown:

- US Letter, one-inch margins, Times body text, bold academic headings, page headers, page numbers, justified body paragraphs, lists, code blocks, and simple tables;
- title page with report label, title, author, generated date, abstract, and keywords;
- academic reference section at the end;
- text-only PDF, no HTML/JavaScript, no remote resource loading, and no external PDF service.

The PDF is stored through the existing attachment store and referenced from a `research_paper` content part. The terminal `Completed` event may carry an optional `final_text` replacement and a `research_paper` artifact describing the attachment. The assistant message keeps the report text for search, copying, and future provider context, but the UI hides the inline paper and shows a PDF download card instead.

### Compatibility and boundaries

- Ordinary web search and its inline favicon citations are unchanged.
- Provider-facing tools remain `web_search` and `web_fetch`; deep planner/fanout/verification are server-owned.
- No new provider endpoint, cron, network path, crawler, or arbitrary MCP execution.
- No schema migration. The event envelope remains version 1 with optional fields; existing events deserialize unchanged.
- The PDF attachment is local and subject to the existing 768 KiB attachment limit. Generated reports exceed that limit only if the generated text approaches the 80 KiB report cap; such a run falls back to an inline verified report with a visible warning.

## Consequences

Positive: deep research becomes a document-delivery feature with a clear separation from casual search; the model spends more budget on evidence and an explicit verification pass; and PDF generation is deterministic and local.

Negative: deep runs take longer and use more provider tokens; the verification pass can still miss unsupported claims; the PDF renderer deliberately supports a bounded Markdown subset rather than arbitrary HTML/LaTeX; and generated PDFs are not included in portable export bundles, consistent with the existing attachment-byte export boundary.

## Verification

The implementation plan requires unit coverage for citation rewriting and PDF validity, store coverage for final-text replacement and attachment references, Rust/web coverage for the new content part, and Playwright coverage for PDF download, planner fallback, verification fallback, and unchanged ordinary search citations.
