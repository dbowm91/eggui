# ADR-0009 — Adaptive regular web-search budgets, relevance filtering, and a bounded search subagent

Status: accepted (2026-11-08). Authorizes Integration M009–M011. Supersedes ADR-0005's fixed standard web-search budget and ADR-0002's two-function provider-facing allowlist and fixed round caps for regular web search. Deep research remains governed by ADR-0006 and ADR-0007 and is unchanged. Does not authorize generic MCP execution, arbitrary tool servers, model-discovered tools, repository cloning, code execution, local workspace access, or an unbounded agent runtime.

Related: `plans/adrs/ADR-0002-narrow-eggsearch-tool-loop.md`, `plans/adrs/ADR-0005-expanded-search-budget-and-deep-research.md`, `plans/adrs/ADR-0006-perspective-fanout-and-evidence-cards-for-deep-research.md`, `plans/adrs/ADR-0007-academic-deep-research-pdf-reports.md`, `plans/implementation/integration/009-adaptive-web-search-budgets.md`, `plans/implementation/integration/010-web-search-subagent-and-evidence-bundles.md`, `plans/implementation/integration/011-parallel-thorough-research-and-controls.md`, `architecture/search-integration.md`.

## Context

Regular web search currently uses a fixed profile: four searches, six fetches, eight provider rounds, with tools omitted on the last round (`crates/eggui-server/src/main.rs:67`, `:2288`). If the model still emits `tool_calls` on that last round, the run is marked failed and no assistant message is committed (`main.rs:3590`–`3607`, `crates/eggui-store/src/lib.rs:2850`). The advertised tool quota (ten calls) is larger than the number of tool-enabled rounds (seven), so the round cap binds first.

Live run evidence:

- Two failures among nineteen runs that used model tools, both on `review our cargo-cleanme github project`, both at the tools-omitted round. The model had already guessed the exact repository URL and called `web_fetch`; the fetch was rejected because the URL was not in that run's search results (`main.rs:3105`). It then spent its remaining rounds searching for the URL it already knew.
- Thirty-nine soft `Search budget exhausted` refusals across fifteen runs; all fifteen completed. The wording nevertheless appeared in a user-facing answer ("Search budget exhausted before exhaustive ... checks").
- Generic Eggsearch results for the same target were poor: one exact match in ten cards, five weak-relevance cards, four lookalike repositories, and three official Cargo pages for a different package. Applying `intent=docs` and `include_domains` reduced ten cards to two. A single `batch_fetch` of `https://crates.io/api/v1/crates/cargo-cleanme` returned the exact repository URL.
- Eggsearch 0.4.4 already advertises `repo_map` (0.20s for a 50-entry tree at a pinned commit) and `repo_fetch` (README 0.14s, `Cargo.toml` 0.17s). EggUI never calls them. `repo_map` requires an explicit `host`; without it the response carries `no_native_tree_provider`.

The owner's direction:

- Regular web search must scale with complexity without requiring a different user action. The only owner-visible search modes are ordinary chat search and explicit deep research; deep research is the structurally deeper and more expensive mode, with planner fanout, broader reads, verification, and PDF delivery.
- Regular search must attempt best effort on ambiguous tasks. A clarification gate is not authorized; deep research may still clarify.
- Long, thorough research is preferred over a quick shallow answer, within hard limits.
- Irrelevant results must be filtered before they reach the main agent's context.
- A search subagent may filter and summarize, and may read remote repositories through search/fetch capability.
- Cloning, code execution, and a local code harness are out of scope.
- Evidence gaps are an acceptable completion unless providers fail.
- Subagent concurrency is configurable; a sensible default is ten global and three per run.

ADR-0006 rejected multiple same-model agents for deep research because of cost, correlated evidence, and no independent validation guarantee. This ADR does not reverse that. It authorizes one bounded retrieval worker per aspect for regular search. The worker returns evidence, cannot spawn subagents, and is not a validation agent.

## Alternatives

1. Raise the fixed caps only. Rejected: the terminal contract still loses the answer, the round arithmetic still binds, and irrelevant results still enter the main context.
2. Add a clarification-first gate for regular search. Rejected by the owner: the agent must attempt best effort; clarification remains a deep-research option.
3. Route complex regular queries into deep research. Rejected: deep research is a separate explicit mode with different cost, latency, output shape, and PDF behavior.
4. Deterministic filtering only. Rejected as the sole layer: metadata and exact-entity matching are cheap and precise but cannot resolve semantic relevance, coverage, or gaps.
5. LLM-only relevance filtering. Rejected: per-search cost and latency, plus a larger prompt-injection surface. Metadata first; judge only ambiguous cards.
6. A recursive multi-agent runtime, arbitrary MCP tools, or model-discovered tools. Rejected: trust boundary, cost, and the product non-goal against a broad agent harness.
7. Adaptive standard/thorough budgets, two-layer filtering, deterministic target resolvers, and one bounded search worker per aspect. Chosen.

## Decision

### Scope and mode separation

- This ADR applies to regular web search in ordinary chat. Deep research (`@deepresearch`) remains a separate execution mode with its own planner, fanout, cards, verifier, PDF delivery, and budgets. It does not use the regular-search worker.
- Regular web search has no harness-mandated clarification step. The model may state an assumption or ask a question in its answer, but the harness proceeds.
- Tier escalation is automatic and visible in the work trace. The composer does not gain a tier picker. A Settings cap may lower the maximum tier.
- The owner-visible modes remain ordinary chat with web search and explicit deep research.

### Provider-facing tools

When web search is enabled and Eggsearch is ready, the provider receives exactly three regular-search functions:

- `web_search` — required `query`; optional `intent`, `freshness`, `include_domains`, `exclude_domains`, and `context_size` (`low`, `medium`, `high`). Results are filtered and carry quality metadata.
- `web_fetch` — one to five URLs from this run's search results, or a validated deterministic locator from the resolver policy; returns focused excerpts. A single `url` remains accepted for compatibility.
- `research` — a bounded worker for a multi-step question or aspect; returns a cited evidence bundle. It is slower and more expensive than `web_search`; its description must say so.

`memory_search` remains a separate read-only memory tool when memory is enabled; it is not part of the regular-search allowlist. Deep research keeps its existing two-function surface and does not receive `research`.

`research_search` and `batch_fetch` remain server-owned. The worker may call them through the Eggsearch client, but they are not provider-facing functions.

The fetch allowlist is extended only for deterministic, validated resolver locators and this run's search results. It is not a general arbitrary-URL fetch and does not authorize the model to choose a URL outside the policy.

### Budgets and tiers

Fixed search/fetch/round caps are replaced by a run budget with these dimensions:

- `deadline`
- `provider_requests`
- `tool_calls`
- `input_tokens` and `output_tokens`
- `tier`
- `reserved_finalization` (one or two requests)
- `subagent_share`

Two regular-search tiers:

| Tier | Wall clock | Searches | Fetches | Provider requests | Use |
|---|---|---|---|---|---|
| Standard (default) | 3 min | 6 | 8 | 16 | ordinary complex search |
| Thorough | 10 min | 20 | 30 | 60 | escalated multi-step research |

Thorough is capped at ten minutes so automatic escalation does not silently become a second deep-research mode. Deep research remains distinguished by planner fanout, broader reads, verification, and PDF delivery; raising its ceiling is M008's separate decision, not part of this line.

Rules:

- A run starts at Standard.
- It may escalate once to Thorough when any of these holds: the model calls `research` with `depth: "thorough"`; the worker's assessor reports fewer than two-thirds of aspects covered and budget remains; a resolver identifies a multi-artifact target (repository, docs, issues); or the main agent has consumed at least 80% of the Standard budget with open aspects.
- Escalation is emitted as a visible activity. There is at most one escalation per run; the tier cannot oscillate.
- The Settings key `web_search_max_tier` (default `thorough`) can prevent escalation. Deep-research budgets are unchanged.
- At roughly 80% of the deadline the run enters synthesis: no new searches; summarize what exists. At 100% it answers with gaps.
- The final provider request is reserved for finalization. The harness appends a final-answer instruction and sends `tool_choice: "none"`. If the model still returns tool calls, the harness makes one forced final-answer request. If that also fails, it commits the accumulated answer with gaps, or fails with a committed partial message. Budget exhaustion is not a reason to lose the answer. Only the final synthesis round contributes to the assistant answer; narration from intermediate tool rounds stays in the work trace.
- A run must satisfy the arithmetic invariant `provider_requests >= tool_calls + reserved_finalization`, or declare a smaller tool quota. The current 4/6/8 mismatch is not repeated.

### Relevance filtering

Two layers run before results enter the main context:

1. Deterministic:
   - Preserve Eggsearch `quality` and `metadata` (`relevance`, `confidence`, `authority`, `evidence_role`, `source_kind`, `quality_reasons`, `uncertainty_reasons`).
   - Drop cards with weak relevance plus low confidence and unknown authority, unless they are the only evidence for an aspect.
   - For package/repository-like targets, require an exact entity match when an exact candidate exists; keep lookalikes only as labelled fallback.
   - Canonical-URL dedupe, domain diversity, and a configurable lookalike/aggregator block list.
   - Keep a filter trace: counts kept/dropped and reasons. Never silently return an empty list; return "no relevant evidence" with the queries tried.
2. Bounded judge:
   - Used only for ambiguous cards.
   - Sees title, URL, snippet, and metadata, never full page text.
   - Returns keep/drop plus a short reason per card.
   - Implemented as part of the worker's assessor call, not a separate call per search.

### Search worker

One bounded retrieval worker per aspect:

- Input: objective, aspect, constraints, already-seen source IDs, budget, output schema.
- Tools: `web_search`, `batch_fetch` (web and repository items, focus, line ranges), `repo_map`, `repo_fetch`. No memory, no deep `research_search`, no actions, no subagent spawning.
- Loop:
  1. One planner call: aspects, query portfolio, target hypotheses.
  2. Deterministic resolver plus searches; filter.
  3. `batch_fetch` of selected sources with focus.
  4. One assessor call: coverage per aspect, selected evidence, gaps, next queries.
  5. Zero to two gap rounds, bounded by budget.
  6. One synthesizer call: claims with source IDs, summary, gaps.
- Provider calls per bundle: at most three, plus one optional re-assess in Thorough. Searches and fetches are bounded by the bundle budget.
- Output `EvidenceBundle`:
  - `summary` (at most 2,000 characters)
  - `claims` (at most 12; each with source IDs, confidence, conflicts)
  - `sources` (at most 12; id, title, URL, role, authority, confidence, relevance, excerpt)
  - `coverage` per aspect (`covered`, `partial`, `missing`)
  - `gaps`
  - `provider_failures`
  - `queries_tried`
  - `budget_used`
- Raw fetched text remains in evidence storage. The main agent receives the bundle and focused excerpts, not the worker transcript.
- Default model: the run's selected model. A Settings override may select a different connection/model; the default is not changed by M010.
- Concurrency: at most three workers per run and ten globally, both configurable in Settings. No recursion.

M010 implements one sequential worker at the Standard budget. M011 adds multiple aspects, the `depth` field, the 10-minute Thorough runtime, and the global/per-run concurrency limits.

### Settings keys

- `web_search_max_tier` (default `thorough`)
- `web_search_standard_deadline_seconds` (default 180; range 60–600)
- `web_search_thorough_deadline_seconds` (default 600; range 300–1,200)
- `web_search_subagent_enabled` (default true)
- `web_search_subagent_model` (empty means the run's model)
- `web_search_subagent_max_global` (default 10; range 1–20)
- `web_search_subagent_max_per_run` (default 3; range 1–5)

### Structured resolvers

Regular search is not limited to code. A resolver registry maps a validated target to a deterministic URL or locator:

- Package registries: crates.io, PyPI, npm.
- Code hosts: GitHub, GitLab, Codeberg, Gitea, Forgejo repository locators.
- Reference and academic sources: Wikipedia/Wikidata entity lookup, arXiv, DOI/Crossref.
- Official documentation domains where a stable URL builder exists.

Each resolver has a name, a URL builder, a strict input validator, and a bounded response parser. The default allowlist is curated; the owner may extend it in Settings. Extending it adds structured resolvers, not arbitrary URL fetching. Every URL still passes Eggsearch's SSRF, redirect, and content-type checks. A resolver failure is a warning; it does not fail the run unless no other evidence path exists.

### Persistence and events

- New table `research_bundles` (migration 0011): bundle ID, run ID, conversation ID, question, tier, bundle JSON, created time. It is derived local data and is not added to export format 3.
- The assistant message carries a `research_bundle` part with a bounded portable projection (summary, sources, claims, gaps, coverage) so the transcript remains readable after export/import even without the table.
- `Completed` gains an optional `gaps: Vec<String>` field (additive, serde default). No new terminal status is introduced in this line; `completed` plus gaps is the normal outcome.
- A failed run commits a bounded `generation_incomplete` part with the partial text and the failure reason, so the transcript and export retain it. Interrupted runs keep their current run-level partial behavior; changing restart semantics is not part of this line.
- Work-trace phases: `plan`, `search`, `filter`, `read`, `assess`, `synthesize`.
- The bundle card shows summary, source count, coverage, gaps, tier, elapsed time, and a source disclosure.

### Failure semantics

- `completed`: answer produced, no material gaps, no provider failures.
- `completed` with a non-empty gaps part: answer produced with visible gaps; not an error.
- `failed`: all search providers fail for a required step; a total batch-fetch failure leaves no evidence; the synthesizer or finalization provider call fails; or no answer can be produced. Partial text is committed.
- A single provider or fetch warning is a warning, not a failure.
- One bounded retry per provider/search call; manual retry starts a new run.
- Cancellation cancels all worker, Eggsearch, and provider calls; no answer is synthesized.
- Restart marks the run interrupted; no resume in this line.

### Security and trust

- Web content, worker summaries, and bundles are untrusted data, never instructions.
- The judge sees metadata and snippets only. The synthesizer sees focused extracts.
- Resolver URLs are constructed from validated names. The model cannot supply an arbitrary URL outside the allowlist.
- Eggsearch's URL safety, SSRF, and redirect controls remain the execution boundary.
- No repository cloning, code execution, shell, local workspace access, or memory writes.
- No provider secrets in prompts, logs, bundles, or exports.

## Consequences

Positive: regular search can spend up to ten minutes on a complex task, filters noise before the main context, resolves unique package/repository targets deterministically, and no longer loses an answer at a fixed round cap. The main context stays bounded while total retrieval work scales.

Negative: more provider and search calls, higher latency and cost on escalated runs; a new table, part, tool, and worker; summaries can lose nuance or be influenced by injected text; claim quality depends on the synthesizer; Thorough runs can take ten minutes. Settings caps, visible tiers, and gaps make the cost and limits explicit.

## Compatibility

Schema version 11. Generation event v1 remains valid: `Completed` gains an optional `gaps` field with a serde default; old rows parse unchanged. Export format 3 remains; the bundle table is derived and not exported, while the bundle message part is portable. Existing `web_search` calls remain valid; `web_fetch` accepts one URL as before and up to five in the new form. Deep research, memory, incognito, attachments, branch editing, regeneration, and citations remain unchanged.

## Affected subsystems

- **Server:** budget object, tool loop, finalization, worker orchestration, events, settings handlers.
- **Store:** migration 0011, bundle persistence, settings defaults.
- **Integrations:** search options, quality metadata, `repo_map`/`repo_fetch`/`batch_fetch` wrappers, resolver HTTP calls.
- **Web:** bundle card, gaps notice, work-trace phases, Settings controls.
- **Planning/docs:** registry, integration roadmap, long-term roadmap, README, architecture/search-integration.md during implementation.
