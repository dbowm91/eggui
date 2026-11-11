# ADR-0013 — Exhaustive deep research with claim-audited reports

Status: accepted (2026-11-09). Owner direction: full deep-research runs may take 10–20+ minutes, and exhaustive evidence is preferred over speed. Extends ADR-0006 and ADR-0007; authorizes Integration M008. It does not change ordinary web search, the provider-facing tool allowlist, or the loopback-only Eggsearch boundary.

Related: [ADR-0005](ADR-0005-expanded-search-budget-and-deep-research.md), [ADR-0006](ADR-0006-perspective-fanout-and-evidence-cards-for-deep-research.md), [ADR-0007](ADR-0007-academic-deep-research-pdf-reports.md), [Integration M008](../implementation/integration/008-exhaustive-deep-research.md), [Integration M012](../implementation/integration/012-report-export-formats.md), `architecture/search-integration.md`.

## Context

The M006/M007 deep path is broad but time-boxed by constants rather than a real clock. It plans six perspectives, runs at most six perspective searches, reads 24 initial plus eight gap sources, builds 32–48 position-based cards, and declares a 600-second/20-provider-request budget that the deep loop does not enforce: deep runs are created with no `BudgetClock`, and the loop never enters finalization for deep. Only the search and fetch counters are enforced per call.

The M007 closure measured 8/10 planner validity, 9/10 verification passes, a median 158 seconds, and 26 cited sources from 55.5 reviewed. Its citation check proves only that rendered numbers map to known IDs; it does not prove that the cited source supports the claim. The closure also showed the cost of planner fallback: valid plans reviewed 43–73 sources, while fallback plans reviewed 9–10.

The owner has since stated that 10–20+ minute runs are acceptable and expected, and that exhaustive research is more valuable than speed. The bottlenecks are not discovery count alone: fallback breadth, position-based card selection, unchecked syndication, and an unaudited “verified” label all limit quality.

## Alternatives

1. **Keep the 10-minute profile and add six to eight regular-search workers.** Rejected: the measured gap is evidence selection and attribution, not worker concurrency. More workers would add cost without fixing fallback breadth, passage selection, or citation support.
2. **Raise the existing constants without a wall clock.** Rejected: the deep path already declares a budget it does not enforce. Unbounded cost with no synthesis or finalization boundary is worse than a bounded exhaustive run.
3. **Add a composer mode or tier picker.** Rejected: deep research is already explicit. A second visible mode duplicates the tool selection surface and invites the wrong default.
4. **Add an exhaustive deep profile with a real clock, stage reserves, quality selection, and a claim audit.** Chosen.

## Decision

### Scope

Integration M008 is authorized as the exhaustive deep-research milestone. It applies only to the explicit `@deepresearch` path. The former “six-to-eight-worker” reading of M008 is not adopted; ordinary search, its Standard/Thorough tiers, and the `research` worker are unchanged.

### Long-run envelope

A deep run has a wall clock from the start of the server-owned pipeline, not from the first provider request:

- default 1,200 seconds (20 minutes), owner-configurable from 600 to 3,600 seconds (10–60 minutes) through `deep_research_deadline_seconds`;
- stage reserves: discovery at most 55% of the clock, writing through 75%, verification through 95%, PDF and commit through 100%;
- new tool calls stop at the writing boundary; the model synthesizes within the writing window and finalizes with gaps by 100%;
- the verifier and PDF use the remaining reserve; a verifier failure still delivers the draft PDF with `draft` status;
- no work starts after the clock expires; cancellation remains immediate at every stage.

The clock is a cap, not a target. The pipeline stops early when the rubric is covered and no material conflict or gap remains. “Exhaustive” means it continues while a high-value question is unanswered and the discovery reserve remains, not that every run waits 20 minutes.

### Budgets

- **Planner:** 8–10 self-contained queries over the existing perspectives, one repair attempt, then a deterministic fallback plan; 3–7 rubric questions; 60-second planner cap.
- **Discovery:** up to 10 perspective searches, five concurrent, 30 seconds per call; 48 initial reads; up to six gap rounds with four searches and eight reads each; 96 reads total; four sources per domain (six for official documentation).
- **Evidence:** 64–96 cards, 700 characters each, 100,000 characters of card context, 12,000-character brief. Cards are passage-selected, not fixed byte windows.
- **Answering model:** 40 searches, 60 fetches, 60 provider requests, 50 tool calls, two reserved finalization requests. These are ceilings, not targets.
- **Verification:** one bounded verification pass plus a deterministic citation audit and at most one repair pass; 180-second verifier and 60-second repair inside the verification reserve.

Exact constants live in the M008 plan and may be tuned by measurement. They may not be silently rounded up or ignored.

### Evidence and accuracy contract

- The planner returns a rubric and queries that cover it; one invalid query triggers repair, not a fallback to the legacy single search.
- Fetches carry per-perspective focus; cards are selected by query/rubric relevance with heading context and a per-source cap.
- Near-duplicate and syndicated text is collapsed before corroboration; “two independent domains” must survive that check.
- Conflicts (`conflicting_source_ids`, `missing_evidence`) and freshness/authority metadata enter the brief; time-sensitive claims are dated or marked provisional.
- The report is written in the user’s language and honors explicit format, length, audience, and date constraints; otherwise the academic structure remains the default.
- A deterministic audit checks citation IDs, uncited factual paragraphs, and numeric/date claims against the cited cards. `verified` requires the verifier and the audit to pass; otherwise the report is `draft` with visible issue counts.
- A bounded claim-level repair may fix flagged claims; it may not introduce new sources or citations.

### Evaluation

M008 must deliver a fixture regression suite and a live scorecard covering planner validity, rubric coverage, citation precision, uncited claim rate, numeric accuracy, conflict recall, source independence, freshness compliance, duration, and provider/Eggsearch usage. No quality claim is accepted without these measurements.

## Consequences

Positive: deep research can spend 20+ minutes on evidence when the question warrants it; fallback breadth improves; citation claims become auditable; the owner sees progress and honest verification status.

Negative: deep runs cost substantially more provider and Eggsearch time; a 20-minute run is more exposed to restart (there is still no resume) and provider timeouts; the passage scorer and audit are deterministic heuristics, not truth guarantees; the live evaluation remains a sample, not a broad corpus.

## Compatibility and boundaries

- No schema migration; the deadline is a key-value setting, and artifact/part additions are optional and serde-defaulted.
- Existing PDFs, messages, events, and export/import bundles remain valid.
- No new provider tool, network path, crawler, repository clone, code execution, vector search, or recursive worker.
- Ordinary web search, memory, incognito, attachments, branching, and citation rendering are unchanged.
- Report export formats are a separate additive plan (M012) and do not change the retrieval contract.
- Affected subsystems: Optional integration (deep-research pipeline), Chat UX (work trace and report card), Persistence (settings and optional artifact fields), Web UI (Settings and progress), Local operations (duration, cost, provider timeout).

## Verification

The M008 plan requires deterministic tests for the clock, planner repair/fallback, budget enforcement, per-perspective focus, passage selection, duplicate collapse, conflict/freshness briefs, and the citation audit; a scaled fixture browser test for long-run progress and finalization; and a live scorecard at the configured deadline. The M008 closure record must report the former gate—planner validity, full-preparation latency, and citation breadth—against the new measurements.
