# ADR-0005 — Expanded search budget and user-invoked deep research

Status: accepted (2026-11-07). Supersedes ADR-0002's two-search/two-fetch/four-round caps and its two-Eggsearch-tool execution ceiling for server-owned research orchestration. Its fixed standard web-search budget is superseded by ADR-0009 (2026-11-08); the explicit deep-research profile remains in force. It does not authorize generic MCP discovery, arbitrary tool servers, or model-controlled network access.

Related: `plans/adrs/ADR-0002-narrow-eggsearch-tool-loop.md`, `plans/adrs/ADR-0004-web-search-default-on.md`, `architecture/search-integration.md`, `plans/implementation/integration/005-deep-research-and-tool-picker.md`.

## Context

The first model-search loop bounded a run to two searches, two fetches, four provider rounds, and five result cards. In ordinary use those caps are reached while the model is still narrowing a question, testing alternative phrasings, or reconciling sources. Eggsearch 0.4.4 also exposes `research_search` for multi-source evidence planning and `batch_fetch` for bounded fan-out over selected URLs. Their compact forms provide grouped sources, evidence clusters, conflicts, gaps, and focused extracts.

The owner asked for a deep-research mode comparable to ChatGPT or Gemini deep research, a tools list opened by `+`, and an `@` filter for invoking tools. A deep run should cover more sources, take longer, and give the answering model enough verification material to distinguish corroborated facts from single-source claims.

## Alternatives

1. Keep the two-search caps. This protects latency and context but leaves ordinary searches visibly budget-bound.
2. Raise every cap and let the model call all Eggsearch tools. This gives up the narrow provider-facing allowlist and lets model output choose arbitrary tool semantics.
3. Keep the model-facing loop at `web_search` and `web_fetch`, raise its finite caps, and add one explicit user-invoked deep-research profile that the server orchestrates through `research_search` and `batch_fetch`. Chosen.
4. Build a general plugin runtime. Rejected: it is a new trust boundary and does not fit the current single-owner local-first product.

## Decision

### Standard model search

When model web search is enabled for a chat and Eggsearch passes its live capability probe, a run may offer exactly two provider-facing functions: `web_search` and `web_fetch`. The standard run budget is four searches, six fetches, and eight provider requests, with eight result cards and two short excerpts per search. The final request omits tools after the provider-round budget. These limits remain server-owned.

### Deep research

`deepresearch` is a default entry in the composer tool registry. It is invoked explicitly with `@deepresearch`, selected from the `@` filter, or selected from the `+` tools list. It is not run implicitly for every chat.

For a deep request, before the first provider request the server:

1. Runs Eggsearch `research_search` with deep depth, up to 24 cards across at most eight groups, including primary sources, recent discussion, counterpoints, and security considerations.
2. Persists every usable card as conversation evidence for the run.
3. Selects at most eight distinct sources for `batch_fetch`, with at most two URLs per domain, a 6,000-character focused extract per source, and the user's request as the focus query.
4. Stores fetched extracts and hashes, then builds a bounded system brief with source/domain coverage, evidence groups, cross-domain support counts, conflicts, gaps, and a validation protocol.
5. Continues with the normal provider loop under the extended deep budget: eight searches, twelve fetches, and twelve provider rounds, with ten result cards and three excerpts per search.

The model still receives only `web_search` and `web_fetch` as callable functions. `research_search` and `batch_fetch` are executed by the server-owned deep pipeline, not exposed as model-chosen tools.

The validation brief instructs the model to prefer claims supported by two or more independent source domains, mark single-source claims as provisional, report conflicts rather than silently resolving them, cite only supplied `[source:ID]` tokens, and state material evidence gaps. This is evidence qualification, not a claim that automated fact-checking is complete.

Deep research uses the same loopback Eggsearch endpoint, URL validation, trust framing, citation storage, cancellation path, and finite budgets. There is no crawler, no generic MCP adapter, and no second network path.

### Composer tools

The composer exposes a data-driven tool registry through both `+` and an inline `@` filter. Deep research is the default research tool. File attachment moves from the primary paperclip control into that list as `Attach files`; `+` is the primary affordance. Selecting a mention stores a typed `tool` part on the user message so the visible text, auto-title, and provider prompt stay clean. Older text-marker messages remain accepted as a compatibility fallback.

## Consequences

Positive: ordinary searches have room to refine and verify; deep research has a visibly longer, multi-stage path with broad source coverage and explicit corroboration signals; and the provider still has a minimal, server-owned tool surface.

Negative: deep research can spend tens of seconds and produce a larger context. A hostile source can still attempt prompt injection; the mitigations remain untrusted-data framing, source caps, and server execution rather than model-chosen tool discovery. Models may ignore validation guidance, so the UI and answer can still require human review.

## Compatibility

No database migration is required. Tool selection is stored as a typed part inside existing message content JSON; old messages without it continue to work. Generation event v1 remains valid; deep progress uses existing `tool_activity` phases. Export/import retains the tool part within message content. The existing two model-callable functions, citation IDs, URL policy, and loopback-only endpoint stay unchanged.
