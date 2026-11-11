# Integration M008 — Exhaustive deep research

Status: **closing — scorecard shortfall** (2026-11-10) — WP1–WP7 implemented; fixture, Rust, web, and browser gates pass; the live 10-task scorecard is complete but below two §14 gates (citation precision 81.0%, uncited factual paragraphs 10.5%) and exposed two audit defects (D1/D2). See [008-status](../../closure/integration/008-status.md).
Primary class: capability with long-running, cost, evidence-quality, and verification invariants.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, [ADR-0005](../../adrs/ADR-0005-expanded-search-budget-and-deep-research.md), [ADR-0006](../../adrs/ADR-0006-perspective-fanout-and-evidence-cards-for-deep-research.md), [ADR-0007](../../adrs/ADR-0007-academic-deep-research-pdf-reports.md), [ADR-0013](../../adrs/ADR-0013-exhaustive-deep-research.md), `plans/subsystems/integration-roadmap.md`, `architecture/search-integration.md`.

## 1. Repository baseline

Start from `main` at `87c3c58` plus the uncommitted Memory M005–M008 working tree; schema version 17, `MEMORY_RETRIEVAL_VERSION = 4`. The memory changes are owner work in progress; preserve them. Do not run `git add -A`, `git checkout`, `git stash`, or `git reset`; stage explicit paths only, and never read, modify, or stage `.worktrees/`.

At plan time:

- `DEEP_RESEARCH_BUDGET` is a `ResearchBudget` with a 600-second deadline, 20 provider requests, 19 tool calls, 16 searches, 24 fetches, one reserved finalization, and 12/3 result/excerpt caps (`crates/eggui-server/src/main.rs:152`).
- Deep runs are started with `clock = None` (`main.rs:6610`) and the loop sets `finalizing = false` for deep (`main.rs:6830`), so the declared deadline, provider-request cap, and tool-call cap are not enforced. Only `search_count` and `fetch_count` are checked per call (`main.rs:5527`, `:5791`). `web_search.rs:139` documents the current state as “Deep research has no clock.”
- The server-owned pipeline uses 6 planner queries, up to 6 fanout searches (4 at a time, 20-second calls), 24 initial reads, 2 gap rounds, 32 total reads, 32–48 cards of 700 characters, 33,600 characters of card context, a 6,000-character brief, and a 180-second verifier (`crates/eggui-server/src/deep_research.rs:19-46`).
- `read_sources` calls `batch_fetch` without its own timeout (`deep_research.rs:1209-1274`); the Eggsearch HTTP client has a 90-second timeout (`crates/eggui-integrations/src/eggsearch.rs:244`). The provider connection defaults to 60 seconds and is capped at 300 (`crates/eggui-integrations/src/catalog.rs:114`, `:136`).
- The planner is all-or-nothing: one wrong-length, duplicate, or prompt-repeating query rejects the entire plan (`deep_research.rs:805-865`), and `run` falls back to the legacy single search (`:193-205`, `:243-258`). M007 measured 2/10 fallbacks; fallback runs reviewed 9–10 sources versus 43–73 for valid plans (`plans/closure/integration/007-status.md`).
- Cards are consecutive 700-character windows at offsets 0/700/1,400/2,100/2,800, filled in source order (`deep_research.rs:1283-1333`). Early and long sources can take multiple cards before later sources are reached; cuts are not sentence-aware.
- Every read uses the original user query as `focus` (`deep_research.rs:1230`), although Eggsearch returns focus-selected chunks (`eggsearch.rs:1255-1263`). Deduplication is canonical-URL only (`deep_research.rs:961-966`). `ResearchClaim.conflicting_source_ids`, `missing_evidence`, `GroupQualitySummary`, and the planner’s `target` field are parsed and mostly unused.
- The verifier receives the evidence context and the whole draft and returns a corrected paper (`deep_research.rs:542-672`); a non-empty response is treated as `verified` (`main.rs:4147-4169`). Unknown citation IDs are deleted afterward (`crates/eggui-server/src/research_paper.rs:183-225`), but the affected sentence is not re-checked. The UI label “evidence checked” therefore overstates the guarantee.
- `normalize_query` trims non-ASCII word edges and counts whitespace-separated words (`deep_research.rs:867-879`). A pure Chinese query normalizes to an empty string and is counted as one word; the 6–16-word validation rejects it, so non-English deep research always falls back. This was verified directly at plan time.
- Cards print `Fetched at: {ms}` (`deep_research.rs:1520`), not a human date; freshness, authority, confidence, and evidence strength are not shown to the writer.
- The browser suite asserts exact deep counts such as “reading 24 sources” and “prepared 48 evidence cards from 32 reads” (`web/e2e/foundation.spec.ts:820-830`), and the fixture planner returns six queries. These must be updated with the new profile.
- There is no repeatable deep-research quality metric. The M007 closure has a ten-task live sample and an ID-mapping check, but no claim-support, uncited-sentence, conflict-recall, independence, or freshness measurement.

Record the exact tree, commit, and schema at implementation start. If `main` has moved, re-read the budget, loop, and deep-research sections before editing.

## 2. Objective

Make the explicit deep-research path genuinely exhaustive and more accurate within a long but bounded wall clock. Deliver a real deep clock and stage reserves; a planner that repairs or falls back deterministically instead of collapsing to one search; materially broader discovery and reading; relevance-selected cards with duplicate/syndication collapse; conflict and freshness surfacing; a deterministic citation audit with bounded claim repair; and a fixture plus live scorecard that proves the result.

This milestone does not change ordinary web search, the Standard/Thorough tiers, the `research` worker, or the PDF layout. Report export formats are M012.

## 3. Readiness and typed dependencies

- **Hard:** Integration M007 closed; ADR-0013 accepted.
- **Interface:** `ResearchBudget`/`BudgetClock` (`crates/eggui-server/src/web_search.rs:84`, `:141`); Eggsearch `research_perspective`/`research_gap`/`batch_fetch` (`crates/eggui-integrations/src/eggsearch.rs:360`, `:389`, `:397`); run events/SSE and the work panel; `ResearchPaperArtifact` (`crates/eggui-core/src/lib.rs:157`); Settings key-value store; `web/e2e/mock-provider.mjs` and the fixture server.
- **Soft:** Eggsearch advertises `research_search` and `batch_fetch`; it may or may not advertise freshness/date filters on `research_search`. Inspect the live `tools/list` schema before passing any new parameter; never invent one. A live acceptance connection should have a provider timeout of at least 180 seconds; a shorter timeout degrades visibly to a draft, not silently.
- **Sequencing:** Integration M012 (report export formats) may be planned now but should land after M008 freezes the `research_paper` audit fields, or the two must coordinate those shared files. The M008 implementation owns `deep_research.rs`, the deep loop in `main.rs`, and the existing deep e2e tests.
- **Operational:** preserve the uncommitted memory line; no other active plan touches the deep loop or `deep_research.rs`.

## 4. Inspected current-state evidence

The effective budget is not the declared budget. `DEEP_RESEARCH_BUDGET` says 20 provider requests and 19 tool calls, but a deep run has no clock and never reaches the `finalizing` branch; only searches and fetches are refused with a budget message. A model that keeps requesting tool rounds can therefore consume more provider requests than the declared profile, and a writer or verifier that runs long is cut by the provider connection timeout rather than the run clock.

The planner is the largest measured quality cliff. The parser rejects the whole plan on one invalid item, and the fallback replaces six perspectives with one legacy search. The closure's own numbers show the effect: 43–73 reviewed sources for valid plans, 9–10 for fallbacks. Repair and a deterministic plan are therefore higher-value than any increase in fan-out width.

The evidence path selects by byte position. The first 700 characters of a page are often navigation or a synopsis, and later offsets can give an early long source up to five cards before later sources are considered. The writer can miss the decisive paragraph even when the source was fetched. `batch_fetch` already supports focus-selected chunks, but all sources receive the same focus, so the counterpoint and academic reads are not aimed at their aspects.

Independent support is not checked. Canonical-URL deduplication does not collapse syndicated copies, and the brief’s “two or more independent domains” count can be inflated by mirrors. This is precisely the failure the report’s validation protocol claims to resist.

Verification is a rewrite, not an audit. The verifier can shorten the paper, introduce unsupported text, or drop citations; unknown IDs are removed after the fact, leaving uncited assertions. A returned paper is marked `verified` without checking citation coverage, numeric support, or uncited factual paragraphs.

Language and instruction-following are fragile. The academic prompt unconditionally requires an English academic structure and 3,000–5,000 words, so a request for a short brief, a specific audience, or another language can be overridden. The planner’s ASCII-only normalization and whitespace word count make non-English queries fall back.

## 5. Invariants

- Deep research remains explicit; ordinary chat never triggers it implicitly.
- A deep run always has a wall clock and a reserved verification/PDF window. No planner, search, fetch, gap round, writer turn, verifier, or PDF render starts after its stage deadline.
- The run is cancellable at every stage; stop cancels in-flight planner, fanout, fetch, gap, verification, and PDF work. No answer is synthesized after cancellation.
- Discovery is bounded by the clock, the read count, the per-domain caps, and the rubric. It stops early when high-value questions are covered and no material conflict or gap remains.
- Only fetched, stored evidence enters the writer context. Raw pages stay in local evidence storage; the model sees cards and the brief.
- Citations are exact. Unknown IDs are removed and counted; an uncited factual paragraph is a visible audit issue, not a silent deletion. `verified` requires the verifier and the audit to pass.
- No new provider tool, network path, crawler, repository clone, code execution, vector search, or recursive worker.
- No schema migration. Settings remain key-value; artifact and message-part additions are optional and serde-defaulted.
- Ordinary search, memory, incognito, attachments, branching, PDF layout, and export/import do not regress.
- The uncommitted memory M005–M008 work is preserved.

## 6. Non-goals

- The former six-to-eight regular-search-worker interpretation of M008; ordinary search and the `research` worker are unchanged.
- A composer tier picker or a second visible research mode. Deep research is the mode; the deadline is a Settings cap.
- Section-by-section writer calls in this pass. One writer call must fit the provider timeout; if the eval shows depth saturation or repeated provider-timeout cuts, splitting by section is a follow-up plan.
- Report export formats, the report card format menu, or Markdown delivery (M012).
- Resume after restart. A long run still becomes `interrupted` on restart; no resume is added here.
- A per-search semantic judge. Selection is deterministic; the only additional model work is the bounded verifier/repair.
- New terminal statuses, a new database table, or a portable-export change.
- Repository cloning, code execution, local workspace indexing, arbitrary MCP, or model-discovered tools.

## 7. Expected changes

### Server (`crates/eggui-server/src/deep_research.rs`)

- Add a `DeepResearchClock` (start + wall-clock deadline) with `remaining()`, `discovery_deadline()`, `writing_deadline()`, `verification_deadline()`, and `total_deadline()`. Pass it into `run` and every stage. Use `min(cap, remaining)` for planner, fanout, gap, `batch_fetch`, verifier, and PDF futures.
- Add the exhaustive constants: 8–10 planner queries, 10 fanout searches / 5 concurrent / 30-second calls, 48 initial reads, 6 gap rounds / 4 searches / 8 reads, 96 total reads, 4 per domain (6 official), 64–96 cards, 100,000 card characters, 12,000 brief characters, 180-second verifier, 60-second repair. Keep them named and tested; no magic numbers in the loop.
- Planner: accept 8–10 queries and 3–7 rubric questions. Add `questions: [{id, question, importance}]` and `covers: [question_id]` to the JSON. Validate each medium/high question has at least one query and each query covers a known question. On error, make one repair call with the invalid JSON and the exact error; if repair fails, build a deterministic eight-query plan using the six existing perspective labels, with reference, methodology, and comparison queries labelled `target` or `independent`. Never fall back to the legacy single search merely because the planner was malformed.
- Normalize with `char::is_alphanumeric` and a CJK-aware token count; do not trim non-ASCII edges. Add tests for Chinese, Japanese, Spanish, and English queries.
- Carry the user’s explicit constraints into the writer prompt. Keep the academic structure as the default, but require the report to follow an explicit format, length, audience, language, or date range. State that the report is written in the user’s language unless another is requested.
- Read sources with per-perspective focus: group selected sources by the perspective/query that discovered them, or extend the Eggsearch batch API to accept a focus per item. Pass the planned query or rubric question as focus, not the whole user query.
- Card construction: split fetched text into headings, paragraphs, and sentences; score blocks by query/rubric term coverage, capped term frequency, numeric/date presence, heading context, and a position prior; penalize navigation, cookie/subscribe boilerplate, and repeated site names. Select non-overlapping blocks, merge to 700 characters, prepend the nearest heading, cap each source at three cards, and fill remaining slots round-robin by score. Keep deterministic tie-breaks by offset.
- Duplicate/syndication: compute a 64-bit SimHash over normalized 5-gram shingles after fetch; treat Hamming distance ≤ 3 as a duplicate/syndication. Keep the higher-scored representative, mark the copy, exclude it from cards and independence counts, and expose a bounded warning. Test exact, near, and distinct pages.
- Brief and cards: include freshness, authority, confidence, and evidence strength; print a human-readable fetched date, not epoch milliseconds. Include rubric coverage, explicit conflict pairs from `conflicting_source_ids`, `missing_evidence`, and the discovery gaps. Require a disagreements subsection when conflicts exist. Add a recency gap when a time-sensitive question has no dated/recent source and mark those claims provisional.
- Citation audit: after the verifier, parse the report for claims and citations. Check that every numeric/date token in a cited sentence appears in at least one cited source’s stored evidence (card excerpt or fetched snapshot); that every factual paragraph in Findings/Discussion has a citation; that every citation ID is known against the run’s evidence; and that reference numbering is first-use order. Produce a bounded `ResearchAudit { unknown_citations, uncited_paragraphs, numeric_mismatches, claims_checked, claims_flagged }`.
- Verification/repair: give the verifier the audit findings before it rewrites. Re-audit its output. If issues remain, allow one bounded repair call that may remove, qualify, or correct flagged claims but may not add sources or IDs. Never loop more than twice. If the final audit fails, return the paper with `verification = draft` and the issue counts.
- Activity/logging: add stage labels and counts (`planning`, `searching`, `reading`, `gap`, `cards`, `auditing`, `verifying`, `report`), elapsed time, and bounded warnings. Do not log source text, provider keys, or raw model output.

### Server (`crates/eggui-server/src/main.rs`)

- Replace the constant `DEEP_RESEARCH_BUDGET` with a deep profile built from the configured deadline: 40 searches, 60 fetches, 60 provider requests, 50 tool calls, 2 reserved finalization, 12/3 result/excerpt caps. Add `ResearchBudget::deep_exhaustive(deadline)` or a named constructor in `web_search.rs`, and update the `BudgetClock` comment that currently says deep research has no clock.
- Create a real deep clock at run start. Keep the server-owned discovery stage within the discovery reserve. After discovery, create a `BudgetClock` for the model loop whose deadline is the writing boundary, so the existing 80% synthesis trigger (relative to the writing clock) fires inside the writing window. Apply the `finalizing` and `allows_tools` logic to deep runs; at the writing boundary, make the final answer request with `tool_choice: none` and commit the text.
- Route deep budget exhaustion through the report path with gaps, not `complete_without_paper`, when text exists. The verification/PDF reserve runs after the model clock; if verification times out, use the draft, mark `draft`, and still render the PDF.
- Enforce the deep provider-request and tool-call caps in the loop, not only searches and fetches. Add a visible gap when the cap is reached before the rubric is covered.
- Use the remaining clock for `provider_timeout` where possible, but keep the connection timeout as the per-call ceiling. Document that a live exhaustive run needs a connection timeout of at least 180 seconds; a shorter timeout produces a visible draft/failure, not a silent truncation.
- Add Settings accessors for `deep_research_deadline_seconds` (default 1,200; range 600–3,600). Read it at run start; invalid values are rejected and the effective value returned.
- Update the deep budget tests (`main.rs:9511`) and the loop tests for deep finalization, cap enforcement, and clock expiry.

### Integrations (`crates/eggui-integrations/src/eggsearch.rs`)

- Add a per-item focused batch method, e.g. `batch_fetch_focused(items: &[(String, String)])`, or extend `batch_fetch` without breaking the search-worker caller. Each item keeps the existing `focus` field and caps.
- If `research_search` advertises freshness, date range, or recency parameters, pass them for the `recent` perspective; otherwise use the returned `freshness` metadata. Do not send an unsupported parameter.
- Preserve `GroupQualitySummary` and conflict metadata in the parsed report; do not add raw page text to the main context.

### Core and store

- `eggui-core`: add optional `audit: Option<ResearchAudit>` to `ResearchPaperArtifact`, serde-defaulted and skipped when absent. Keep `ResearchPaperVerification` compatible; `verified` now means “verifier returned and audit passed,” documented in the UI and architecture.
- `eggui-store`: no migration. Add the `deep_research_deadline_seconds` settings accessor, persist the audit fields in the `research_paper` part when present, and keep old parts valid. `message_attachment_ids` is unchanged by M008.
- Any audit part must stay bounded (counts and short issue strings, not report text).

### Web

- `web/src/lib/tools.ts`: update the Deep research description to state that it can take 10–20+ minutes and prioritizes evidence breadth.
- `WorkPanel`/run progress: show the deep stages and elapsed time clearly for long runs; keep the existing stop control and “Worked for” summary. No new composer control.
- Settings: add the deep deadline in minutes with the 10–60 bounds, help text, validation, and persistence.
- Report card: show the audit result (`citation audit passed` or `draft · N issues`) alongside the existing verification status; keep the PDF download.
- Fixture and e2e: update `web/e2e/mock-provider.mjs` to return 8–10 planner queries and enough sources for 48/96 reads; update the deep tests’ exact counts; add a scaled-deadline test for synthesis/finalization, a planner-repair test, a CJK planner test (unit), and a syndication/conflict fixture. Do not make the browser suite wait 20 minutes; use a test-fixtures-only deadline override (for example `EGGUI_TEST_DEEP_DEADLINE_SECONDS`, 5–120 seconds) that is not exposed in production Settings.

## 8. Work packages

### WP1 — Real deep clock and enforcing budget

Add the clock and stage reserves; make deep runs use a real `BudgetClock`; enforce provider-request and tool-call caps; apply finalization to deep; route budget exhaustion through the report path; add Settings. Verification: unit tests for each reserve boundary, no work after expiry, synthesis/finalization, cap enforcement, and a scaled fixture run.

### WP2 — Planner repair, rubric, constraints, and language

Extend the planner JSON and validation; add one repair attempt and a deterministic fallback; add rubric coverage; make normalization Unicode/CJK-aware; add the conditional report-constraints and language rules. Verification: parser/repair/fallback tests in English, Chinese, Japanese, and Spanish; fixture planner with an invalid query; no single-search fallback unless Eggsearch is unavailable.

### WP3 — Exhaustive discovery, reads, and cards

Raise the fanout/read/card constants; run gap rounds while rubric gaps remain and the discovery reserve holds; add per-perspective focus; update activity counts and the fixture. Verification: 48 initial / 96 total reads; stop-early coverage; per-item focus captured by the fixture; partial fanout/read failures; no unbounded loop.

### WP4 — Passage selection and independence

Implement the passage scorer, per-source cap, heading context, human date, SimHash collapse, and conflict/freshness brief. Verification: seeded pages with navigation, a decisive bottom paragraph, duplicate/syndicated pairs, and distinct pairs; card selection and brief assertions.

### WP5 — Citation audit and honest verification

Add the deterministic audit, audit-aware verifier input, one bounded repair, post-verifier re-audit, `draft` fallback, artifact audit fields, and the card label. Verification: unknown ID, uncited paragraph, wrong number, date mismatch, duplicate reference, and a clean audited report; `verified` only for the clean case.

### WP6 — Evaluation harness and live scorecard

Add a fixture regression suite or test-only harness for the deterministic metrics; run a live 10-task scorecard at the configured deadline; record planner validity, rubric coverage, citation precision, uncited rate, numeric accuracy, conflict recall, independence, freshness, duration, and usage. Define citation precision as supported claim-citation pairs divided by checked pairs, uncited rate as factual paragraphs without a citation divided by factual paragraphs, and rubric coverage as answered high/medium questions divided by planned high/medium questions. The fixture seeds contradictions and duplicates so conflict recall and independence are deterministic; the live sample uses a bounded judge with recorded prompts and results. Do not add a production dependency on an LLM judge.

### WP7 — Long-run UI, settings, docs, and e2e

Update the tool description, work trace, Settings, report audit label, browser tests, screenshots, architecture docs, README/operations, roadmap/registry. Verification: full web gates, screenshot evidence, keyboard access, and a long-run fixture.

## 9. Crash, cancel, error, and concurrency semantics

- **Cancel:** one watch flag cancels the planner, fanout, `batch_fetch`, gap rounds, writer, verifier, repair, and PDF future. The run settles `cancelled`; no report is committed after cancellation.
- **Clock expiry:** discovery stops at its reserve; the writer stops opening tools at the writing boundary and finalizes; at the total boundary no verification/PDF work starts. If the draft exists, it is committed with gaps; if not, `complete_without_paper` applies.
- **Planner failure:** repair once; then deterministic eight-query plan. If Eggsearch is unavailable or every fanout fails, use the legacy single-search path with a visible warning; if that also yields no usable source, fail with a committed partial.
- **Partial fanout/read:** warnings and gaps; continue with the sources that succeeded. A single failed perspective or read never fails the run.
- **Verifier/audit failure:** keep the draft, set `draft`, add visible issue counts, and still render the PDF. No false `verified`.
- **Provider timeout:** if the connection timeout cuts a writer/verifier call, fall back to the draft with a visible activity warning; document the 180-second acceptance requirement.
- **Restart:** interrupted; persisted evidence remains readable; no resume. A 20-minute run is more exposed to restart, and this is an accepted limit, not a hidden failure.
- **Concurrency:** fanout 5, gap searches 4, reads sequential within a batch group; no unbounded concurrency. Database transactions never span a network call.
- **SSE:** the 150 ms poll and event notify remain the keepalive/backstop; a 20-minute run must stay observable and reconnect with `after`.

## 10. Migration and compatibility

- No schema migration. The deep deadline is a key-value setting; audit fields are optional artifact/part additions.
- Existing events, messages, PDFs, export/import bundles, and old `research_paper` parts parse unchanged. Old artifacts have no audit field and render as they do today.
- `ResearchPaperVerification::Verified` retains its name but its meaning tightens; the UI and architecture must say “verifier + citation audit passed.” Old messages are not retroactively audited.
- `ToolActivity` remains unchanged; stage labels use the existing phase strings plus the new `gap`/`cards`/`auditing` labels if the frontend accepts arbitrary phases.
- Export format stays 7; M008 adds no exported data.
- Ordinary search, memory, incognito, attachments, branching, and PDF layout remain unchanged.
- The uncommitted memory line must remain intact; no commit is required for this plan, and no memory file may be reverted.

## 11. Focused tests

- **Clock:** discovery/writing/verification boundaries; no new work after each; cancel at each stage; a scaled 30-second fixture run; a 20-minute-equivalent simulation.
- **Budget:** deep provider-request and tool-call caps enforced; search/fetch caps unchanged; arithmetic invariant; deep exhaustion commits a report with gaps.
- **Planner:** 8–10 queries; rubric coverage; duplicate; wrong length; missing official/independent; repair success; repair failure -> deterministic plan; CJK/Spanish/English normalization; no single-search fallback.
- **Discovery:** 48 initial reads, 96 total, 6 rounds, per-perspective focus, stop-early when covered, per-domain caps, partial failures.
- **Cards:** decisive paragraph over navigation; sentence-boundary merge; per-source cap; heading context; human date; 100,000-character cap; deterministic order.
- **Independence:** exact duplicate, near duplicate (SimHash ≤ 3), distinct pages; corroboration count after collapse.
- **Brief:** rubric, conflict pairs, missing evidence, freshness/authority, recency gap.
- **Audit:** unknown ID, uncited factual paragraph, wrong number, date mismatch, duplicate reference, clean report; `verified`/`draft`.
- **UI:** tool description, long-run progress, Settings bounds/persistence, report audit label, stop at 10+ minutes (scaled), accessibility.
- **Legacy:** old `research_paper` part without audit, old PDF, old export/import.

## 12. Broad tests and verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
cargo test -p eggui-server --locked deep_research -- --test-threads=1
cargo test -p eggui-server --locked research_paper -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
cd web && EGGUI_E2E_PORT=4186 npx playwright test --reporter=line
```

Add the live scorecard outside the unit suite; it requires Eggsearch and the configured provider. Record its exact commands and results in the closure.

## 13. Documentation

- `architecture/search-integration.md`: exhaustive deep profile, clock and stage reserves, budgets, planner repair/rubric, per-perspective focus, passage selection, duplicate collapse, conflict/freshness, citation audit, long-run UI, Settings, failure semantics.
- `architecture/chat-flow.md`: long-run work trace, deep progress, report audit label.
- `architecture/supported-features.md`: deep research can take 10–20+ minutes; exhaustive evidence is the priority; ordinary search unchanged.
- `architecture/conversation-storage.md`: audit fields in the `research_paper` part; no migration.
- `docs/local-operations.md`: deep deadline setting, provider timeout requirement, cost/usage expectations.
- `README.md`: one-line expectation for deep-research duration and the Settings cap.
- `plans/001-terminology-and-domain-model.md`: deep-research clock, evidence rubric, evidence card, syndicated source, claim audit, report export.
- `plans/subsystems/integration-roadmap.md`, `plans/registry.md`: M008 status and the ADR-0013 authorization.

## 14. Acceptance

- A deep run uses a real wall clock (default 20 minutes, Settings 10–60) and never starts work after a stage deadline; stop works at 10+ minutes; restart still marks interrupted.
- The declared provider-request and tool-call caps are enforced, not just searches and fetches; budget exhaustion commits a report with visible gaps.
- Planner validity is at least 95% on the fixture corpus and no malformed plan falls back to the legacy single search; CJK/Spanish/English queries plan successfully.
- Discovery reaches 48 initial and up to 96 total reads at the exhaustive default, stops early when the rubric is covered, and never exceeds the caps.
- Cards are relevance-selected with heading context and a per-source cap; seeded navigation/boilerplate is not selected; syndicated duplicates do not count as independent domains.
- The brief carries rubric coverage, conflict pairs, missing evidence, freshness/authority, and a recency gap when applicable; the report surfaces conflicts and dates.
- The citation audit catches every seeded unknown ID, uncited factual paragraph, wrong number, and date mismatch; `verified` is never shown when the audit fails.
- The live scorecard reports citation precision at least 0.95, rubric coverage at least 90%, uncited factual paragraphs at most 5%, and no numeric mismatches in the fixture; results are recorded, not rounded up.
- Ordinary search, memory, incognito, attachments, branching, PDF layout, and export/import are unchanged; all Rust/web/browser gates pass.

Thresholds are targets for the first pass. If the baseline cannot support a threshold, record the measured baseline and the shortfall; do not silently lower the gate.

## 15. Stop conditions

- The deep clock cannot be enforced across the pipeline without a new transport or a protocol change.
- Eggsearch cannot sustain 48/96 reads within the configured deadline; reduce and report the measured limit rather than silently degrading.
- The provider timeout makes the writer/verifier unreliable and the fix requires a model-transport change or an ADR.
- The citation audit cannot distinguish support from citation presence well enough to justify the `verified` label; keep `draft` and report the limitation.
- A schema migration becomes necessary; replan it as its own milestone.
- Scope drifts toward recursive agents, vector search, crawling, repository cloning, code execution, or arbitrary MCP.
- The uncommitted memory work would be disturbed; stop and coordinate before touching shared store/server files.

## 16. Closure evidence and handoff

Closure requires implementation commits (or an explicit uncommitted-tree record), a requirements-to-evidence matrix, exact command results, fixture traces for the clock/planner/cards/audit, browser screenshots for long-run progress and the report audit label, a live 10-task scorecard with prompts and measurements, known limits (no resume, provider timeout, heuristic audit), and roadmap/registry updates.

Report the former M008 gate explicitly: planner validity, full-preparation latency, and citation breadth before and after. The owner has said latency is acceptable when the evidence warrants it; the measurement still belongs in the record. After M008, execute M012 for the multi-format report card; do not combine the two passes.
