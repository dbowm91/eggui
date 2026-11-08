# ADR-0006 — Perspective fanout and evidence cards for deep research

Status: accepted (2026-11-07). Supersedes ADR-0005's single-call deep-research pipeline, eight-source read cap, and raw-snapshot-heavy deep context. ADR-0005's explicit user invocation, loopback-only Eggsearch path, and deep-research decision remain in force; its standard search budget and the two-function regular-search allowlist are superseded by ADR-0009 (2026-11-08), which does not change this ADR's deep-research pipeline.

Related: `plans/adrs/ADR-0002-narrow-eggsearch-tool-loop.md`, `plans/adrs/ADR-0005-expanded-search-budget-and-deep-research.md`, `plans/implementation/integration/006-perspective-fanout-deep-research.md`, `architecture/search-integration.md`.

## Context

M005 added an explicit deep-research profile, but live evaluation showed it was often narrower than ordinary search. The deep profile made one broad `research_search` call and read at most eight suggested URLs. Across five paired tasks it produced 5–15 sources across 5–11 domains in 15–44 seconds; ordinary search produced 26–32 sources across 12–24 domains. The deep model made no follow-up tool calls unless forced, and forced gap filling consumed 78–100K input tokens and 86–116 seconds.

Direct Eggsearch probes isolated the cause:

- one broad query with 24 results found 5 sources in 5 domains;
- the same query with 48 results, 12 groups, and richer source types found the same 5 sources;
- deterministic four-facet expansion found only 6–11 sources;
- four hand-crafted perspectives found 31 sources/23 domains;
- six hand-crafted perspectives found 45 sources/29 domains;
- one bounded model-planner call emitted target-specific queries, and five fanout searches found 26–39 sources/11–28 domains in 3.7–3.9 seconds of retrieval.

The binding constraint is query decomposition, not the single-call result cap. Raising the cap alone does not improve discovery. Free-form model search loops and multiple same-model agents are too costly, correlated, or operationally complex for this milestone.

## Alternatives

1. Raise the single `research_search` cap. Rejected: 24 and 48 results returned the same five sources.
2. Generate deterministic facets. Rejected: 6–11 sources, below current ordinary search.
3. Let the answering model run a broader free-form search loop. Rejected: unguided models made no calls; forced gap filling consumed excessive context and latency.
4. Spawn multiple same-model research agents. Rejected: high cost, correlated evidence, and no independent validation guarantee.
5. Build a recursive planner or expose planner tools. Rejected: unbounded behavior and a larger trust surface.
6. Use one bounded, non-tool planner call to produce target-specific perspective queries, then a server-owned fanout/read/card pipeline. Chosen.
7. Build the six-to-eight-worker exhaustive tier now. Deferred to M007, gated on M006 evaluation.

## Decision

### Deep-research pipeline

For an explicit deep request, the server performs:

1. One bounded planner request through the run's selected provider connection. The planner receives the latest user prompt, no tools, and a strict JSON contract. It returns 4–6 short, self-contained queries with a perspective label from `official`, `independent`, `counterpoint`, `recent`, or `target`.
2. Server-owned `research_search` calls for the validated queries, each requesting 16 results, at most four groups, and four results per group, with at most four concurrent requests and a 15-second per-call timeout. Each worker uses an independent MCP session so concurrent requests do not share a single session. The server maps perspective labels to Eggsearch source-type hints; the planner cannot choose arbitrary tool arguments.
3. Canonical-URL and stable-ID merge, metadata-aware ranking, and selection of at most 16 sources for the first read.
4. One `batch_fetch` of up to 20 items (16 initial plus up to four gap-fill reads), 4,000 focused characters per source, and at most two sources per registrable domain. Up to three official-documentation pages may count as one source family for independence.
5. Deterministic evidence cards, a coverage matrix, conflicts/gaps, and one bounded gap-fill round.
6. The existing answering model, with the existing deep follow-up budget, writes the answer from cards and a brief.

Planner limits: 4–6 queries, 6–16 words each, target at most 2,000 output tokens, 16,000-character response cap, 20-second ceiling with a 15-second p95 target, no retries, no recursion. Invalid or timed-out plans fall back to the legacy single `research_search` path with a visible warning.

Fanout limits: 4–6 searches, 16 results each, 30–60 candidate sources, 16 initial reads, four gap-fill reads, 20 total. Partial failures remain visible but not fatal. Total failure falls back to the existing deep/ordinary path.

Evidence limits: one card per fetched source, then additional excerpts per source until 24–32 cards or the total cap. Maximum 32 cards, 700 characters per card, 16,000 characters total; brief at most 4,000 characters. Only successfully fetched sources are citable. Discovery-only sources remain local evidence but do not enter the new deep provider context.

### Provider and storage boundaries

- Provider-facing tools remain exactly `web_search` and `web_fetch`.
- `research_search` and `batch_fetch` remain server-owned.
- Deep model-facing follow-up remains eight searches, twelve fetches, and twelve provider rounds.
- The planner is one additional non-tool provider request. Its text, reasoning, and terminal events are not appended to the run event stream. Planner usage is recorded in evaluation and closure metrics, not the `Last usage` display in M006.
- No new API endpoint, event type, database table, provider tool, crawler, or generic MCP runtime.
- No database migration. Evidence cards and source metadata are run-local; historical runs keep the old raw-snapshot behavior for compatibility.

## Consequences

Positive: deep research discovers materially more independent sources without exposing a larger tool surface; the answering model receives bounded, provenance-preserving evidence instead of linearly growing raw snapshots; and the design leaves room for a separately evaluated exhaustive tier.

Negative: deep research adds one provider call and more server orchestration; planner failure can reduce a run to the legacy path; deterministic cards can omit nuance outside focused excerpts; and automated claim support remains evidence qualification, not a truth guarantee.

## Compatibility

`SCHEMA_VERSION` remains 8. Existing deep tool selection, citation IDs, branch editing, regeneration, attachments, export/import, and standard search remain unchanged. Newly completed deep runs use cards and a brief; historical deep runs without cards continue to use stored snapshots for that run only.
