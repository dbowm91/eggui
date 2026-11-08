# Integration M007 Closure — Academic deep-research reports and verified PDF delivery

Status: **closed with known limits** (2026-11-08)

Plan: [Integration M007](../../implementation/integration/007-academic-deep-research-reports.md)

ADR: [ADR-0007](../../adrs/ADR-0007-academic-deep-research-pdf-reports.md)

Roadmap: [integration roadmap](../../subsystems/integration-roadmap.md)

Implementation commit: `c3fd708`

Baseline: Integration M006 at `449faf4`; Memory M001–M003 merged at `fd9f245`.

## Implementation summary

- Explicit deep research now uses an academic-report system prompt and a six-perspective planner. The server accepts five to seven self-contained queries with official and independent coverage; malformed, duplicate, incomplete, or timed-out plans fall back visibly to the single-search path.
- Discovery/read budgets are larger but bounded: 24 initial reads, two gap rounds, up to eight gap reads and 32 reads total, 20 results per perspective, 32–48 evidence cards, 33,600 characters of card context and a 6,000-character brief.
- The model keeps the ordinary `web_search`/`web_fetch` allowlist with a 16/24/20 deep budget. `research_search`, `batch_fetch`, planner fanout and verification remain server-owned.
- A post-draft, non-tool verification request checks the draft against evidence cards. Failure or timeout visibly falls back to the draft with `draft` verification status.
- The server strips code fences, builds numbered references from exact known source IDs, removes unknown citation IDs, renders a local PDF with `printpdf`, stores it as an attachment, and emits a `research_paper` message part.
- The chat renders a PDF download card instead of the inline report while retaining the report text for search, copy, branching, retry, and future provider context. Ordinary web-search messages retain inline Markdown and favicon citations.
- M007 added no schema migration, provider tool, external PDF service, or non-loopback path. The merged UI retains the memory/incognito controls and work-trace presentation.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Academic prompt: title, abstract, keywords, numbered sections, methodology, findings, discussion, verification/limitations, conclusion | `ACADEMIC_REPORT_SYSTEM`, verifier prompt, `research_paper` rendering tests, live PDFs under `007/live/` |
| Server owns bibliography and citation numbering | `citations_are_numbered_and_references_are_generated`, `unknown_citations_are_removed`, live PDF check: 0 out-of-range citations, 0 raw `[source:` tokens |
| Six-perspective planner with visible fallback | Planner parser tests; planner logs; two live fallbacks completed with PDFs; browser planner-fallback test |
| Larger bounded discovery/read/card budgets | `deep_research.rs` constants; e2e asserts “prepared 48 evidence cards from 32 reads”; live runs reviewed 9–73 sources |
| Post-draft verification and visible draft fallback | `verify_report`, verifier timeout/error path, `deep research keeps PDF delivery when the verification pass fails`, live results: 9 verified / 1 draft |
| Local academic PDF with title page, references, page numbers | `research_paper` tests, live PDFs (8–12 pages, 191,911–353,961 bytes), visual inspection of title page and references |
| PDF attachment + `research_paper` part + message attachment link | Server completion test `research_paper_completion_uses_verified_text_and_links_the_pdf`; live attachment download |
| Chat shows download card, not inline report | `ResearchPaperCard`, e2e deep-research test, live screenshot `007/screenshots/live-pdf-card-desktop.png` |
| Report text retained for FTS/copy/branch/retry/context | Stored assistant content includes report text; e2e branch/copy/regeneration checks; store verified-text test |
| Standard web search unchanged | Full e2e standard search, budget, citation, and toggle tests |
| No schema/provider-tool/external-PDF expansion | Schema remains v10 (memory only); tools remain `web_search`/`web_fetch`; `printpdf` renders locally |
| Cancellation during discovery/verification/PDF | Cancellation paths in deep research/verifier/PDF futures; e2e cancellation tests |
| Work trace and cleaned transcript after M007 | `completed_response_persists_a_bounded_work_trace`; WorkPanel and e2e screenshots |

## Verification

Run on the merged main tree after the M007 and memory integration:

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 1, eggui-integrations 20, eggui-server 54,
  eggui-store 40 (115 total) — passed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  8 files, 74 tests passed

npm --prefix web run build
  passed; existing Vite chunk advisory remains

EGGUI_E2E_PORT=<free> npm --prefix web run test:e2e
  29 tests passed
```

## Live evaluation

Ten deep tasks were run through the real loopback server, Eggsearch 0.4.4 at `127.0.0.1:11320`, and the configured `ocg` / `muse-spark-1.3-contributor` connection. The isolated smoke used a private temporary data directory; no provider key was printed. A `tool=deepresearch` run was streamed to its terminal event, then the assistant `research_paper` part and PDF attachment were downloaded and inspected. PDF page counts came from `pdfinfo`; body citation numbers, reference counts, and raw `[source:` leakage were checked with `pdftotext`.

| Task | Area | PDF | Cited/reviewed | Verification | Planner | Duration |
|---|---|---|---|---|---|---|
| broad-rust-runtimes | broad comparison | 12 pp / 350,459 B | 10/10 | verified | fallback | 162.3s |
| sqlite-wal | narrow technical | 12 pp / 301,932 B | 25/46 | draft | fanout (log gap) | 170.8s |
| broad-postgres-sqlite | broad comparison | 8 pp / 234,579 B | 28/61 | verified | 6 queries | 168.3s |
| narrow-crdt | narrow technical | 9 pp / 274,171 B | 27/65 | verified | 6 queries | 155.1s |
| current-local-ai | current events | 10 pp / 303,921 B | 29/70 | verified | 6 queries | 51.2s |
| entity-python-packaging | entity landscape | 10 pp / 293,828 B | 9/9 | verified | fallback | 145.1s |
| broad-ssg-frameworks | broad comparison | 11 pp / 352,639 B | 25/73 | verified | 6 queries | 56.3s |
| entity-vector-databases | entity landscape | 12 pp / 353,961 B | 28/50 | verified | 6 queries | 77.0s |
| contested-pdf-archival | contested evidence | 10 pp / 252,941 B | 14/43 | verified | 6 queries | 164.9s |
| current-rust-2024 | current events | 8 pp / 191,911 B | 28/65 | verified | 6 queries | 160.6s |

Aggregate:

| Metric | Result |
|---|---|
| Completed deep runs | 10/10 |
| Downloadable PDFs | 10/10 |
| Known in-text citation mapping | 100% (0 out-of-range numbers, 0 raw source tokens in rendered PDFs) |
| Verified reports | 9/10; one visible `draft` fallback |
| Planner valid plans | 8/10 (7 directly logged; task 2 inferred from its 46 reviewed sources); two visible single-search fallbacks (one missing official/independent coverage, one transient pre-logging failure) |
| PDF pages | median 10; range 8–12 |
| PDF bytes | median 297,880; range 191,911–353,961 |
| Cited sources | median 26; range 9–29 |
| Reviewed sources | median 55.5; range 9–73 |
| End-to-end duration | median 157.9s; p95 169.7s; range 51.2–170.8s |
| Planner latency (7 logged successes) | median 7.6s; p95 12.7s |
| Verifier latency (8 logged successes) | median 58.5s; p95 79.1s |
| Main-answer usage | input median 13,441; output median 9,964 |
| PDF download from live card | succeeded; suggested filename ended in `.pdf` |

The two fallback runs still produced verified PDFs, but with the smaller single-search evidence set (9–10 reviewed sources); all eight fanout runs reviewed 43–73 sources. This is a quality limitation, not a privacy or trust-boundary failure.

## Gate deviations / known limits

- Planner validity is 8/10 in this run. Two plans fell back visibly: one did not cover official and independent evidence, and one failed transiently before info logging was enabled. Fallbacks produced valid PDFs but materially narrower evidence.
- One verification pass fell back to `draft`; the UI and artifact mark it `draft verification` while still delivering the PDF. The cause was not captured because that run preceded info-logging; the verifier path is covered by timeout/failure tests.
- Live evaluation is ten synthetic tasks, not a broad user corpus. Citation mapping proves the renderer only emits known IDs; it does not prove every claim is true.
- Source availability and search quality vary by query. The fallback runs show that thin or invalid plans reduce breadth.
- PDFs are text-only standard-font reports; figures, LaTeX/Pandoc/browser rendering, user templates, and hosted PDF services remain out of scope.
- The live smoke used the configured remote provider and therefore incurred provider usage; no key was printed or stored.

## Screenshots and live artifacts

- `plans/closure/integration/007/screenshots/tools-menu-desktop.png`
- `plans/closure/integration/007/screenshots/tool-mention-filter-desktop.png`
- `plans/closure/integration/007/screenshots/deep-research-desktop.png`
- `plans/closure/integration/007/screenshots/deep-research-planner-fallback-desktop.png`
- `plans/closure/integration/007/screenshots/deep-research-cancelled-desktop.png`
- `plans/closure/integration/007/screenshots/live-pdf-card-desktop.png` — live `ocg` conversation with the PDF card and “evidence checked” status.
- `plans/closure/integration/007/live/academic-report-sample.pdf` — live 8-page, 28-cited-source report.
- `plans/closure/integration/007/live/results.json` — per-task live metrics, timings, verification, and citation checks.

## Recommendation

**Closed with known limits.** The implementation meets the architecture, trust, persistence, PDF delivery, storage, browser, and bounded-execution requirements. All ten live runs produced downloadable academic PDFs with valid known citation mappings, and the PDF card/download path was verified in the real browser. Planner and verifier fallbacks remain measurable quality limits; they are visible to the user and do not corrupt chat or produce an unverified PDF without a `draft` label.
