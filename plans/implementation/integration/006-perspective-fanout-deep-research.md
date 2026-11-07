# Integration Milestone 006 — Perspective fanout and evidence cards for deep research

Status: **closed with known limits** — implementation and browser gates pass; the provisional live-evaluation gate has documented deviations.

Source roadmap: `plans/subsystems/integration-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, `plans/003-planning-process.md`.

ADRs: `plans/adrs/ADR-0002-narrow-eggsearch-tool-loop.md`, `plans/adrs/ADR-0005-expanded-search-budget-and-deep-research.md`, and [ADR-0006 — Perspective fanout and evidence cards for deep research](../../adrs/ADR-0006-perspective-fanout-and-evidence-cards-for-deep-research.md).

Predecessors: Integration M001–M005 and Chat M005 are closed.

Primary class: capability / retrieval quality / context correctness.

Repository baseline: `a0699aa` (Integration M005 committed). ADR-0006 is accepted.

## 1. Objective

Replace the single-call deep-research pass with a bounded, server-owned, model-planned perspective fanout that discovers 30–60 sources, reads 16–20 focused sources, and gives the answering model 24–32 compact evidence cards instead of raw page snapshots.

The 24-source ceiling becomes a final evidence-card budget, not a discovery ceiling. The model-facing tool allowlist remains exactly `web_search` and `web_fetch`; `research_search` and `batch_fetch` remain server-owned.

## 2. Readiness and dependencies

- **Hard:** Integration M005 and Chat M005 are closed; M005 is committed at `a0699aa`.
- **Hard:** ADR-0006 is accepted.
- **Interface:** Eggsearch 0.4.4 `research_search` and `batch_fetch` compact response shapes, including group/source metadata, `evidence_gaps`, and `suggested_fetches`.
- **Interface:** Existing deep tool selection, run lifecycle, evidence persistence, citation IDs, and provider loop remain unchanged. The planner reuses the provider transport in a bounded collecting helper; it adds no wire-level tool or event contract.
- **Operational:** Live evaluation against Eggsearch 0.4.4 and an OpenAI-compatible model; `ocg` / `muse-spark-1.3-contributor` may be used.
- **Soft:** No frontend component change is expected. Activity labels may change without a new event schema.

## 3. Inspected current-state evidence

### 3.1 Code limitations

- `deep_research.rs` calls one broad `research_search` and then fetches at most eight suggested URLs. Constants: 24 research cards, 8 reads, 2 domains per fetch.
- `eggsearch.rs` caps research groups at eight, sources at twelve per group, claims at twelve, gaps at eight, and suggested fetches at twelve.
- `parse_source_card` discards `metadata.evidence_role`, `source_kind`, domain metadata, provider data, group quality summaries, and source-quality notes.
- `parse_research_report` keeps only gap messages; it drops `evidence_gaps.recommended_actions`.
- `main.rs` injects every run evidence snapshot into the provider system context, so increasing reads scales raw context linearly.
- The unguided deep model made no follow-up tool calls in any of the five benchmark runs.

### 3.2 Experiment results

Experiments used the running app at `127.0.0.1:4184` with `ocg` / `muse-spark-1.3-contributor`, plus direct Eggsearch MCP probes.

| Configuration | Result |
|---|---|
| Broad single `research_search`, 24 results | 5 sources, 5 domains, 2 groups |
| Same query, 48 results, 12 groups, richer source types | Same 5 sources, 5 domains, 2 groups |
| Deterministic four-facet expansion, 4 calls | 6–11 sources, 6–8 domains; insufficient |
| Hand-crafted 2 perspectives × 16 | 14 sources, 13 domains, 2 authoritative |
| Hand-crafted 4 perspectives × 16 | 31 sources, 23 domains, 3 authoritative |
| Hand-crafted 6 perspectives × 16 | 45 sources, 29 domains, 5 authoritative |
| OSS landscape, hand-crafted 4 × 16 | 42 unique sources, 21 domains, 5 authoritative |
| axum technical task, hand-crafted 4 × 16 | 31 unique sources, 12 domains, 3 authoritative |
| Model planner + 5 fanout calls, 3 tasks | 26–39 sources, 11–28 domains, 4–5 authoritative |
| Model planner latency | 9–11s; 224–235 input tokens, 1.3–1.9K output tokens |
| Batch fetch 8 | 0.79s, 6 domains, 8 successful |
| Batch fetch 16 | 1.13s, 12 domains, 16 successful |
| Batch fetch 20 | 1.11s, 14 domains, 20 successful |
| Batch fetch 24 | Rejected: cap is 20 |

Across five paired tasks:

- M005 deep: 5–15 sources, 5–11 domains, 15–44s, 3.6–8.4K input tokens.
- Ordinary search: 26–32 sources, 12–24 domains, 46–80s, 14–44K input tokens.
- Deep plus model-driven gap filling: 47–49 sources, 28–32 domains, 86–116s, 78–100K input tokens.
- The OSS deep answer used 108 citation tokens but only 9 unique sources.
- A deterministic four-facet expansion failed (6–11 sources). A single bounded model-planner call that emitted target-specific short queries produced 26–39 sources across all three test tasks and followed with 3.7–3.9s of parallel retrieval.

The evidence supports **model-planned retrieval fanout**, not an increase to the single-call cap and not model-agent fanout.

### 3.3 Research context

The direction matches external systems:

- Anthropic reports strong breadth-first gains from 3–5 parallel subagents, but about 15× chat token use and coordination cost.
- Kimi finds roughly 206 URLs and cites about 26 sources.
- WebWeaver uses a dynamic outline and evidence memory; it does not put all pages in the final prompt.
- Argus supports dozens of parallel searchers only because a shared evidence graph compresses 25.6M tokens into a 21.5K-token navigator context.

The common pattern is discovery fanout, branch compression, a shared evidence ledger, gap filling, verification, then section synthesis. M006 implements discovery, compression, gap filling, and deterministic verification in a bounded server pipeline; the existing final model still writes the answer.

## 4. Invariants

- All network work still goes through the loopback Eggsearch endpoint. No direct web fetch, crawler, or generic MCP execution.
- Provider-facing tools remain exactly `web_search` and `web_fetch`.
- Deep research remains explicit and user-invoked.
- The only additional provider request is one bounded, non-tool planner call. It cannot search, fetch, recurse, or select tools.
- Evidence cards are built deterministically from fetched text; no model extraction pass is added in M006.
- All source text remains untrusted data, never instructions. EggUI owns exactly one framing boundary.
- Every citation ID must map to a fetched source card supplied to the model.
- No source discovery, fanout, gap fill, or card set is unbounded.
- No raw fetched snapshots are injected into a new deep provider context. Raw text stays in local evidence storage.
- Partial fanout failure is visible but not fatal. Total failure falls back to the existing deep/ordinary search path.
- Cancellation drops all in-flight fanout, fetch, and gap-fill work; no post-cancel events or provider calls.
- Standard model search behavior and its 4/6/8 budget are unchanged.
- No database migration is required in M006.
- No secrets enter queries, evidence, events, logs, exports, tests, or screenshots.

## 5. Decision recorded in ADR-0006

Adopt a five-stage server-owned deep pipeline:

1. One bounded model-planner call producing 4–6 short, target-specific queries.
2. Perspective searches with 16 results each, at most four in flight.
3. Metadata-aware merge, ranking, and 16 focused reads.
4. Deterministic evidence cards plus one gap-fill round.
5. Verified card-only synthesis.

Alternatives rejected:

- Raising the single-call result cap: proven not to change discovery breadth in the current Eggsearch planner.
- Deterministic facet-only query expansion: produced only 6–11 sources; the user question must be decomposed into short target-specific queries.
- Letting the answering model run a free-form search loop: made no unguided tool calls; when forced, it consumed 78–100K input tokens and 86–116s.
- Spawning multiple same-model agents: expensive, correlated, and not independent validation.
- Feeding 24–60 raw reads to the model: linear context growth and middle-context loss.
- Building the exhaustive 6–8 worker tier in the same milestone: premature; gate it on M006 evaluation.

ADR-0006 also records that the planner is a single one-shot provider request with no tools, a strict JSON schema, a short output cap, and a deterministic fallback. The deep model-facing follow-up tools and the 8/12/12 budget remain unchanged in M006; reducing that budget is a later, separately measured decision.

## 6. Expected changes

### 6.1 Eggsearch client (`crates/eggui-integrations/src/eggsearch.rs`)

- Extend `Evidence` with normalized source metadata: group kind, source kind/evidence role, provider labels, and quality notes.
- Extend `ResearchGroup` with quality summary and primary-source counts.
- Extend `ResearchReport` with structured gap actions: tool, query template, priority, rationale, and affected source IDs.
- Preserve more than twelve suggested fetches across fanout reports, or expose a mergeable per-report list.
- Do not change trust framing or URL validation.

### 6.2 Deep orchestrator (`crates/eggui-server/src/deep_research.rs`; new helper module if clearer)

- Make one bounded planner request through the run's existing provider connection before any search:
  - no tools, no streaming to the UI, no recursive planning;
  - strict JSON output with 4–6 entries of `{perspective, target?, query}`;
  - `perspective` is one of `official`, `independent`, `counterpoint`, `recent`, or `target`;
  - queries are 6–16 words, self-contained, distinct, and preserve named entities;
  - server maps the perspective to known Eggsearch `desired_source_types`; the planner cannot choose arbitrary types;
  - target at most 2,000 output tokens, with a 16,000-character response cap and 20-second ceiling; p95 planning latency remains gated at 15 seconds. Observed planner runs used 1.3–1.9K output tokens.
- Validate the plan: 4–6 queries, no duplicate query text, at least one official/primary query, at least one independent query, and no query that simply repeats the full user prompt.
- If planning fails validation or times out, skip fanout and fall back to the existing single `research_search` path with a visible warning. Do not retry recursively.
- Run 4–6 `research_search` calls with 16 results, four groups, and four per group, with at most four concurrent workers and a 15-second per-call timeout.
- Merge by canonical URL and stable ID; preserve the strongest metadata when duplicates appear.
- Rank by source role, group diversity, domain diversity, accessibility, freshness, and query/group relevance.
- Select at most 16 sources for the first read, then up to 4 additional gap-fill reads, for a total of 20.
- Use `batch_fetch` with 4,000 focused characters per source and per-source focus derived from the perspective, group, and user query.
- Keep at most two sources per registrable domain. Allow up to three official-documentation pages when needed, counted as one source family for independence.

### 6.3 Evidence cards and context

- Build cards deterministically from fetched focus chunks. The planner is the only additional provider request; no extraction model call is added.
- Each card contains source ID, title, URL, domain, group, evidence role, fetched timestamp, and an exact bounded excerpt.
- Build one card per fetched source, then additional excerpts per source until 24–32 cards or the 16,000-character cap. Maximum 32 cards, 700 characters per card, 16,000 characters total.
- Cards are drawn only from successfully fetched sources. Discovery-only sources remain in local evidence but are not model-citable.
- Add a coverage matrix over the planned perspectives and source roles, plus conflicts and remaining gaps.
- Build a brief capped at 4,000 characters.
- New deep provider context contains the brief, card set, citable source catalog, and citation instructions. It does not contain raw `content_snapshot` text.

### 6.4 Gap fill

- Consume Eggsearch `evidence_gaps.recommended_actions` where available.
- Add a missing-perspective fallback for uncovered official, independent, counterpoint, or recent evidence.
- Run at most two additional `research_search` calls and four additional reads.
- Rebuild cards and coverage once. Do not recurse.
- Emit activity labels for fanout, reading, coverage, gap fill, and final verification.
- Remaining gaps stay visible in the brief and final activity summary.

### 6.5 Provider loop and UI

- Keep deep follow-up tools and the existing deep model budget unchanged.
- The planner is a non-tool provider request in a bounded collecting helper and does not consume model-facing search/fetch counts. Do not append planner text/reasoning events to run events. Count planner usage separately in evaluation and closure metrics.
- The server fanout does not consume model-facing search/fetch counts.
- The `Last usage` display remains the answering model's usage; planner input/output tokens are recorded as closure metrics rather than added to that display in M006.
- No new API endpoint, event type, database table, or composer tool.
- The existing deep activity surface displays planner, fanout, reading, coverage, gap-fill, and verification labels.
- Standard selected evidence and model tool messages remain unchanged.

## 7. Storage and compatibility

- No schema migration; `SCHEMA_VERSION` stays 8.
- Persist all discovered sources and fetched snapshots in existing `web_evidence` and `run_evidence` records.
- Source metadata and evidence cards are run-local. If the process restarts, the run remains interrupted as today.
- Historical deep conversations and old runs render unchanged.
- Export/import, citation IDs, branch editing, regeneration, and attachments are unchanged.
- If an old or non-fanout deep pass has no cards, fall back to the current raw-snapshot behavior for that run only.
- The prompt context cap changes only for newly completed M006 deep passes.

## 8. Work packages

### WP0 — Accept ADR-0006 and freeze the contract

- ADR-0006 is accepted with the experiment evidence, constants, rejected alternatives, and compatibility impact.
- Freeze the fanout, read, card, gap-fill, timeout, and context limits.
- Confirm M005 is committed at `a0699aa`.
- Exit: complete; implementation may proceed.

### WP1 — Enrich Eggsearch parsing

- Add source/group metadata and structured gap actions.
- Preserve clean framing, stable IDs, URL validation, and compact response limits.
- Add parser tests using a real-shaped 0.4.4 response.
- Exit: metadata and gap actions survive normalization without changing current behavior.

### WP2 — Implement the bounded research planner

- Add a one-shot planner request through the run's selected provider connection.
- Use a strict JSON schema, no tools, a 16,000-character response cap, a 20-second ceiling, and cancellation handling. Drop the collector on timeout or Stop.
- Validate 4–6 short queries, perspective coverage, target preservation, and non-duplication.
- Map perspective labels to the Eggsearch source-type allowlist on the server.
- Fall back to the existing single `research_search` path with a warning on timeout, invalid JSON, too few queries, or duplicate queries.
- Add tests for valid output, malformed output, wrong query count, duplicate queries, provider failure, timeout, and cancellation.
- Exit: 20 evaluation prompts produce valid plans on at least 19 attempts; planner p95 is at most 15 seconds.

### WP3 — Implement perspective fanout and merge

- Run 4–6 planner queries with 16 results, four groups, and four per group, bounded to four concurrent workers with a 15-second per-call timeout.
- Add canonical-URL/stable-ID dedupe and metadata-preserving merge.
- Add partial-failure behavior, cancellation, and activity events.
- Add tests for query ordering, dedupe, metadata merge, one-worker failure, all-worker failure, and cancellation.
- Exit: one deep run discovers 30–60 candidates from concurrent planned queries.

### WP4 — Rank, select, and read

- Implement source scoring, 16-source selection, domain cap, official-docs exception, and per-source focus.
- Persist selected and discovered evidence; call `batch_fetch` with 16 items and 4,000 characters each.
- Add the four-read gap-fill allowance, total 20.
- Add tests for caps, source quality preference, paywall avoidance, fetch partial failure, and 20-item limit.
- Exit: a fixture deep pass fetches 16 sources across at least 10 domains without exceeding service limits.

### WP5 — Build evidence cards, coverage, and the deep context

- Implement deterministic cards, coverage matrix, conflict/gap summary, and bounded brief.
- Replace raw snapshot injection for new deep runs with cards only.
- Validate that every citable ID maps to a fetched source and every card excerpt comes from stored fetched text.
- Add tests for card caps, excerpt provenance, context size, absent raw snapshots, and historical fallback.
- Exit: provider request contains 24–32 cards, no raw fetched snapshot, and exact source IDs.

### WP6 — Add fixtures, browser coverage, and evaluation

- Extend the mock provider/Eggsearch fixture with a planner response, four-to-six distinct research responses, source metadata, gap actions, 16 batch results, and one gap-fill round.
- Playwright: deep run shows planner/fanout/read/coverage/gap activity, stores at least 16 sources, provider request contains cards and no raw snapshots, and the answer cites exact IDs.
- Playwright: invalid planner output falls back with a warning; one fanout worker fails and the run still completes.
- Run the planner reliability pass and the 20-task comparison against M005 deep and ordinary search.
- Exit: browser gates pass and evaluation results are recorded; threshold deviations are carried into the closure.

### WP7 — Documentation and closure

- Update README, search integration, chat flow, supported features, integration roadmap, and registry.
- Add `plans/closure/integration/006-status.md`.
- Include the experiment table, planner reliability/token results, exact commands, live model run, activity/source screenshots if labels changed, known limits, and recommendation.
- Exit: closure record and registry updated atomically.

## 9. Focused tests

- The planner returns valid JSON, 4–6 distinct short queries, preserves named entities, and covers official plus independent evidence.
- Malformed JSON, duplicate queries, too few queries, timeout, cancellation, and provider failure fall back to the legacy single-research path with a warning.
- Planner perspective labels map only to the server's Eggsearch source-type allowlist.
- Planner text, reasoning, and terminal events never enter the persisted run event stream.
- Merge deduplicates canonical URLs and stable IDs, retains the best metadata, and counts domains correctly.
- Ranking prefers primary/official/reference/benchmark evidence, avoids inaccessible duplicates, and respects 2-per-domain plus the official-docs exception.
- Selection never exceeds 16 first reads or 20 total; batch payload never exceeds 20 items.
- Focused fetch text produces exact excerpts with source IDs and bounded card sizes.
- Cards use only fetched text; discovery-only sources are not citable.
- Gap actions from Eggsearch are parsed and a missing primary-source gap triggers at most one gap-fill round.
- One fanout or fetch failure produces a warning and partial success; all failures and planner failures fall back visibly.
- Stop during planning, fanout, batch fetch, or gap fill aborts upstream work and emits no later provider calls.
- Deep provider context has no raw snapshot framing and stays under the card/brief caps.
- Historical deep runs without cards still use the old context path.
- Standard search, explicit Sources, citation rendering, and attachments remain unchanged.

## 10. Verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
```

Live evaluation: real Eggsearch 0.4.4 plus `ocg` / `muse-spark-1.3-contributor`, no provider keys in commands or logs.

## 11. Evaluation gate

Use at least 20 tasks across broad comparison, contested evidence, narrow technical, current-events, and entity-rich landscape categories. Compare M006 against M005 deep and ordinary search.

Required metrics:

- planner success rate, query count, duplicates, latency, input tokens, and output tokens;
- discovered unique sources and unique domains;
- fetched sources and fetch success rate;
- unique cited sources, not citation-token count;
- primary/official source presence;
- card count, context characters, and provider input tokens;
- server preparation time and end-to-end p95;
- gap-fill rounds and remaining gaps;
- invalid citation IDs;
- sampled claim support against fetched excerpts.

Provisional pass thresholds for broad deep tasks:

- planner validity on at least 19 of 20 tasks, with p95 planning latency at most 15 seconds and at most 2,000 output tokens;
- median at least 15 unique cited sources and 10 unique domains;
- at least one primary/official source for technical/comparative tasks;
- no raw snapshots in the new deep provider context;
- 100% citation IDs map to fetched cards;
- sampled claim support at least 90%;
- p95 server preparation, including planning and fanout, at most 20 seconds;
- p95 end-to-end deep run at most 120 seconds;
- median provider input no more than 40K tokens.

If a threshold is missed, record the deviation as a known limit in the closure, keep the exhaustive tier gated, and adjust ranking, card extraction, or gap fill in a later milestone. Do not add the exhaustive tier to compensate.

## 12. Out of scope

- Six-to-eight-worker exhaustive mode, 100+ discovery, and 32–48 reads. That is a later milestone gated on M006 evaluation.
- Recursive planning, planner tool use, planner self-repair loops, or multiple planning calls per run.
- Multiple same-model research agents or independent-agent validation claims.
- Model-based evidence extraction. Cards remain deterministic in M006.
- A generic MCP runtime, arbitrary search backends, crawlers, or direct EggUI fetches.
- Model-selected deep research, automatic deep research on ordinary chats, or cross-run continuation after restart.
- Database migration, persisted evidence cards, or export changes.
- Reducing the model-facing deep 8/12/12 budget.
- Automated truth guarantees. This remains evidence qualification.

## 13. Stop conditions

Stop or re-scope if:

- ADR-0006 is not accepted.
- M005 is not committed and the working tree cannot provide a stable baseline.
- Eggsearch 0.4.4 does not reliably support four concurrent research calls or 16-item batch fetches.
- The selected model cannot produce a valid bounded plan reliably, and no acceptable fallback preserves deep behavior.
- M006 requires a schema migration, a new provider tool, or a non-loopback network path.
- The selected sources cannot be fetched without adding a crawler or bypassing Eggsearch.
- The evaluation gate cannot show a material breadth gain without exhausting context or exceeding the latency/token budget.
- The implementation starts depending on recursive planning, planner tool use, model-based evidence extraction, or multiple model agents.

## 14. Acceptance

- One bounded planner produces 4–6 valid queries, or falls back visibly without breaking the run.
- Planned perspective searches run concurrently, merge to 30–60 unique candidates, and tolerate partial failures.
- A deep run fetches 16 sources across at least 10 domains and can add up to four gap-fill reads.
- The model receives 24–32 deterministic cards and a bounded brief, with no raw fetched snapshots.
- Every cited ID maps to a fetched card; discovery-only sources are never citable.
- One gap-fill round is bounded and visible.
- Stop cancels all in-flight fanout, fetch, and gap-fill work.
- Historical deep runs and ordinary search remain compatible.
- Evaluation results and any threshold deviations are recorded in section 16 and the closure.
- Full Rust, web, browser, and live checks pass.

## 15. Closure evidence and handoff

Create `plans/closure/integration/006-status.md` with:

- implementation commits;
- requirements-to-evidence matrix;
- exact command results;
- fixture trace showing the planner request, 4–6 research calls, 16 reads, card-only context, and one gap-fill round;
- 20-task M005/M006 comparison table with planner reliability, latency, and token results;
- live `ocg` deep run evidence;
- activity screenshots if labels changed;
- cancellation and partial-failure evidence;
- confirmation of no schema migration and no secrets;
- known limits and final recommendation.

Update `plans/subsystems/integration-roadmap.md`, `plans/registry.md`, README, and architecture docs in the same closure change. M007 exhaustive mode remains gated on the known limits recorded in the closure.

## 16. Outcome

Closed with known limits on 2026-11-07. Implementation commit `449faf4`; closure: [Integration M006 status](../../closure/integration/006-status.md).

Live 20-task evaluation: 18/20 valid planner runs, planner p95 9.3s, planning+fanout p95 13.4s, full preparation p95 23.8s, end-to-end p95 72.7s, 24 cards on every successful fanout run, median 13 unique cited sources, and 2 of 790 raw citation tokens filtered as unknown.

The implementation, trust boundaries, compatibility, and browser gates pass. The provisional gate misses planner validity (18/20), full-preparation p95 (23.8s vs 20s), median unique citations (13 vs 15), and maximum planner output (2,076 vs 2,000). M007 is not authorized until those limits improve.
