# Optional Eggsearch web search

EggUI has four web paths: an explicit per-conversation Sources search/fetch/Include panel, model-invoked adaptive regular search through `web_search`, `fetch`, and optionally `research`, a model-invoked cutoff-aware `knowledge_brief` that returns dated developments, and an explicit user-invoked deep-research pass that the server orchestrates through Eggsearch `research_search` and the batch read. Ordinary chat never searches unless model web search is enabled or the owner invokes a tool.

## Configuration and readiness

Eggsearch is auto-detected at `http://127.0.0.1:11320/mcp`. `EGGUI_EGGSEARCH_URL` overrides the endpoint; set it to `off` to disable the integration. Invalid, remote, credential-bearing, or non-HTTP endpoints are rejected. EggUI remains usable without Eggsearch.

`GET /api/v1/integrations/eggsearch` performs a bounded MCP capability probe and reports `enabled`, `configured`, `message`, endpoint, server identity/version, negotiated protocol, advertised tools, readiness, probe timestamps, bounded last error, and provider status. Readiness is `ready`, `cached`, `degraded`, or `unavailable`. A successful process-local capability result is reused after a failed probe for up to ten minutes; the last successful probe and the latest failure remain visible in Settings. Runs use this shared state without waiting for a probe, and a failed probe does not erase a still-valid success. `enabled` means the current or recent capability result advertised `web_search` and a fetch-class capability. Ordinary chat exposes `web_search` and `fetch`; the additional `research` function is advertised only when the persisted `web_search_subagent_enabled` setting is on, which is the default. `repo_map` and `repo_fetch` are optional worker/resolver capabilities: when Eggsearch does not advertise them, repository reads degrade to generic search and fetch with a visible warning rather than failing the run. Deep research additionally requires `research_search` and a batch-read capability (the canonical `fetch` or the legacy `batch_fetch`); the composer disables it with a reason when either is absent. **Check again** refreshes the status without restarting EggUI.

Readiness is a capability set, never a version and never a single tool name ([ADR-0037](../plans/adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md)). Eggsearch 0.4.5 advertises nine canonical tools — `build_evidence_bundle`, `fetch`, `knowledge_brief`, `provider_status`, `repo_map`, `repo_search`, `research_search`, `security_search` and `web_search` — and does not advertise `web_fetch`, `batch_fetch` or `repo_fetch`; 0.4.4 advertises the legacy names. The client resolves what the server advertised: `web_search` plus a fetch-class capability (`fetch` or `web_fetch`) is required, the canonical `fetch` is the wire name for a single read, a batch read and a repository read, and the legacy names are the fallback. `server_version` is never parsed to choose behavior. A tool preset (`full`, `research`, `code`, `minimal`) hides a tool from `tools/list` without disabling it, so an unadvertised optional tool is a preference signal and is never reported as an outage.

The client negotiates the MCP legacy initialize handshake, accepts `2025-03-26` or `2025-06-18`, reuses one session, validates `tools/list`, and retries once after an expired-session `404`. It pins the loopback HTTP endpoint and does not follow redirects. The stateless `2026-07-28` handshake is deferred with general MCP interoperability.

## Normalization

Eggsearch frames untrusted fields as `<<<EXTERNAL_UNTRUSTED field=... id=...>>>`. EggUI strips only an exact matching frame when the source's trust markers say the field was framed, then owns one trust boundary. Source titles, snippets, fetched text, tool activity labels, and citations do not show upstream frame markers. IDs prefer `stable_id` and must be citation-safe.

Search results preserve Eggsearch `quality` and metadata through the tool payload and a run-local evidence map: `relevance`, `confidence`, `authority`, `evidence_role`, `source_kind`, `quality_reasons`, and `uncertainty_reasons`. The model receives a compact metadata line with the filtered cards, not raw page text. The filter records counts and reasons in a trace that appears in the work activity and diagnostics.

When no strong card survives, the default-on `web_search_degraded_fallback` setting may return up to three weak cards that passed dedupe and blocklist checks. Each is labelled `weak` with its authority, confidence, and relevance, framed as untrusted content, and accompanied by instructions to qualify the answer. If the fallback is off or no weak card survives, the result is `no_relevant_evidence` with queries, filter trace, and a bounded provider-health summary. Search warnings merge legacy and structured warnings. A retrieval failure with no usable results is an error, not an empty success. Fetched text is capped and hashed after bounding.

## Explicit path

The owner searches from Sources, optionally fetches a result, and checks up to five evidence IDs to Include. Search and fetch failures stay separate from provider generation. Selected evidence is stored in a system message as untrusted data, separate from the owner's conversation instructions. Inline citation tokens resolve only when their IDs match recorded evidence; unknown tokens are omitted instead of exposing raw model markers.

## Ordinary chat search

Model web search defaults on. Existing and new conversations have the per-conversation flag set; the composer **Web search** button and Instructions panel can opt one chat out. The global **Settings → Tools → Web search in chats** switch defaults on and can withdraw model tools from every chat. Citations render in the transcript as favicon/title bubbles. The response-ending Sources control layers up to three source favicons and opens the sources tab. The browser requests icons from the loopback server, which fetches and caches public site icons and falls back to a generated local monogram when an icon cannot be fetched.

There is no harness-mandated clarification step. The model may state an assumption or ask the owner a question in its answer, but regular search proceeds with its best evidence; only deep research may clarify. There is also no composer tier picker: the run starts at Standard and may extend itself once.

### Model-invoked tools

When both web-search switches are on and Eggsearch is ready, the provider receives exactly these regular-search functions:

- `web_search` with required `query`; optional `intent` (`web`, `docs`, `code`, `issues`, `releases`, `security`, `news`), `freshness` (`any`, `day`, `week`, `month`, `year`), up to eight `include_domains`, up to eight `exclude_domains`, and `context_size` (`low`, `medium`, `high`). The server may expand one call into a bounded portfolio of up to three queries: the original, a docs-intent variant for code/docs questions, a domain-filtered variant, or an exact-phrase variant. Results are merged by canonical URL, filtered, and returned with quality metadata. `context_size` maps to explicit caps of 4 results/1 excerpt (low), 8/2 (medium), or the tier maximum (high), never above Eggsearch's 10-card/3-excerpt ceiling.
- `fetch` with `url` or `urls` (one to five HTTP(S) URLs without embedded credentials). Any URL may be named, whether or not it appeared in this run's search results or resolver evidence. Eggsearch performs the read and owns DNS and redirect checks for every hop.
- `research` when `web_search_subagent_enabled` is on. It accepts `question`, an optional single `aspect`, two to four `aspects` for parallel workers, and `depth` (`standard` or `thorough`). Its description states that it is slower and more expensive than `web_search`. It returns cited evidence bundles, not a worker transcript.
- `knowledge_brief` when the Eggsearch server advertised it, which needs 0.4.5 or later with the `full` or `research` tool preset. It accepts a required `topic` and an optional `max_items` (1–8). It returns dated candidate developments after the run's model cutoff as source links with excerpts and their date basis; it never returns a summary and never claims the model lacks a fact. One call charges one search from the run budget.

`memory_search` remains a separate read-only memory tool when memory is enabled; it is not part of the model-facing web search/fetch tools. Deep research keeps its existing two-function surface (`web_search`, `fetch`) and never receives `research` or `knowledge_brief`. The nine browser tools are not part of deep research either: they are ordinary-chat only (see [browser](browser.md)). `research_search`, `batch_fetch`, `repo_map`, and `repo_fetch` remain server-owned and are not provider-facing.

Before advertising tools, the server performs a bounded local Eggsearch capability probe; an unavailable service leaves the run as ordinary chat without tools. Tool calls execute only after a `[DONE]` frame with `finish_reason: tool_calls`; prose, replay, and incomplete streams never execute a tool. Tool errors return to the model. Stop cancels the provider stream, in-flight Eggsearch calls, and any running workers. Restart marks an unfinished run interrupted and does not resume the loop.

### Knowledge brief

`knowledge_brief` is Eggsearch 0.4.5's cutoff-aware discovery tool, and it is model-facing on every surface where `web_search` is available: ordinary chat, scheduled runs, bots and agents. It is not part of deep research, whose discovery stays server-owned.

The tool answers a question about what changed since the model's knowledge cutoff. It ranks dated candidate developments against a published cutoff and returns bounded deltas with `kdelta_` ids, a coverage summary, a model resolution and warnings. It never synthesizes an answer; it reports a temporal relationship between dated evidence and a cutoff.

The cutoff inputs belong to the server. The run's provider model id is sent as `model_id`, `refresh` is always `live` and `retain` is always `false`, so EggUI never writes into the Eggsearch index. The model can set neither `cutoff_override`, nor `refresh`, nor `retain`, nor `related_topics`.

Two preconditions decide whether the tool returns anything, and both are typed outcomes rather than an empty success:

- an unresolved cutoff returns `knowledge_brief_no_cutoff`, naming the run's model and pointing the model at `web_search` or `research`. Nothing is persisted;
- an empty timestamp-provider set is disclosed in the payload header, because the deltas' date basis is then provider-declared or absent rather than verified.

Each delta becomes an ordinary `WebEvidence` row under its `kdelta_` id, framed as `external_untrusted` and citable with the usual `[source:ID]` token. The upstream delta carries no title and no date value, so the card is host-labelled with the URL host and the date basis stays in the bounded payload. A delta with no usable URL is skipped rather than given an invented one. One call charges one search and one tool call from the run budget, and it records one search outcome, so a brief that reached the server is never read as a failed search. When Eggsearch's item or character budget omits matching developments, or clips an excerpt, the payload says so, so a short list is never presented as the complete set. A transport-level cut follows the same in-payload disclosure rule; see [tools](tools.md).

### Budgets and escalation

ADR-0009's budget scope is ordinary chat: chat keeps the Standard profile and
its existing one-step escalation path. A bot wake or delegated agent run starts
with the existing Thorough profile unless web_search_max_tier is set to standard;
the existing Thorough deadline setting applies. Deep research remains
exhaustive.

Standard and Thorough budgets replace the old fixed four-search/six-fetch/eight-round profile:

| Tier | Wall clock | Provider requests | Tool calls | Searches | Fetches | Reserved finalization |
|---|---|---|---|---|---|---|
| Standard (default) | 3 min | 16 | 14 | 6 | 8 | 2 |
| Thorough | 10 min | 60 | 50 | 20 | 30 | 2 |

The arithmetic invariant `provider_requests >= tool_calls + reserved_finalization` holds for both tiers. Settings can lower the deadlines to 60–600 seconds for Standard and 300–1,200 seconds for Thorough.

A run starts at Standard and may escalate at most once to Thorough when any of these holds:

- the model calls `research` with `depth: "thorough"`;
- a deterministic resolver identifies a multi-artifact target such as a repository, documentation set, or issue tracker;
- the main agent has consumed at least 80% of the Standard search quota with budget remaining;
- after a `research` fanout merge, fewer than two-thirds of the reported aspect coverage items are `covered`, the run is still Standard, and the maximum tier allows Thorough.

The Settings key `web_search_max_tier` defaults to `thorough`. Setting it to `standard` prevents escalation, and a requested Thorough run is visibly downgraded with a gap rather than silently ignored. Escalation is emitted as a visible **Extending research** activity; the tier cannot oscillate. The worker assessor does not change the tier itself; the server evaluates the merged coverage and sets the same one-step escalation for the next round.

At roughly 80% of the deadline the run enters synthesis: it opens no new searches and summarizes the evidence it has. At 100% it answers with gaps. The final provider request is reserved for finalization, so budget exhaustion does not discard the answer. Every provider round, the final drain included, is bounded by the run's remaining deadline: a stream that outlives it is cut at the deadline and the run commits what it has with the deadline gap, so no run overruns its deadline by an unbounded margin.

### Filtering and resolvers

Filtering is deterministic before the main context. The filter:

- deduplicates canonical URLs, ignoring fragments and trailing slashes;
- drops blocklisted aggregator/lookalike domains;
- drops cards with weak relevance, low confidence, and authority below high, keeping official/high-confidence cards even when relevance is weak; weak cards are retained separately, after dedupe and blocklist checks, in a maximum-three-card fallback set and are returned only when `web_search_degraded_fallback` is on and no strong cards remain;
- for package, repository, or reference-like targets, prefers exact entity matches and keeps non-exact cards only as a labelled fallback (at most two, marked `lookalike`), never resurrecting blocklisted or weak cards;
- keeps at most three cards per domain, or four for an authoritative official-documentation domain;
- enforces the tier result cap;
- emits a trace with total/kept/dropped counts and reasons such as `weak`, `lookalike`, `duplicate`, `domain_diversity`, `blocklist`, and `limit`.

If the strong result set is empty, the default-on weak fallback returns at most three cards labelled `weak`; with the fallback off or no eligible weak cards, the result is `no_relevant_evidence` with queries tried, filter trace, and provider summary. The search worker honours the same fallback, the same three-card cap, the same `weak` label, and the same setting: a worker whose accumulated candidates hold no strong card but hold weak ones reports `3 weak sources; no strong card survived in this worker` with the label distribution behind it and returns them as a labelled fallback, never as strong evidence; the statement is decided over the whole worker, so a worker that keeps a strong card from any of its queries neither prints it nor carries the gap, while a single search that kept no strong card prints only the per-search wording; with the setting off the worker keeps the empty result and says why. The main agent never receives a silent empty list.

The bounded semantic judge is not a per-search call. It exists only inside the search worker's assessor, which sees candidate titles, URLs, snippets, and metadata plus focused extracts, and returns coverage, selected source IDs, gaps, and next queries. The main agent's `web_search` path uses deterministic filtering only.

Regular search is not limited to code. Before the first provider request, a resolver registry maps validated targets to deterministic URLs or locators:

- package registries: crates.io, PyPI, npm;
- code hosts: GitHub, GitLab, Codeberg, Gitea, Forgejo repository locators;
- reference and academic sources: Wikipedia/Wikidata entity lookup, arXiv, DOI/Crossref;
- official documentation domains with a stable URL builder.

Resolver inputs are parsed and validated server-side; the model cannot supply an arbitrary URL. Registry responses may name public hosts, but only a curated host allowlist becomes high-authority resolver evidence: `github.com`, `gitlab.com`, `codeberg.org`, `gitea.com`, `forgejo.org`, `crates.io`, `docs.rs`, `pypi.org`, `npmjs.com`, `wikipedia.org`, `arxiv.org`, `doi.org`, and `crossref.org`. The owner may extend this list in Settings with up to 32 additional hostnames, each at most 253 characters. Extension adds structured resolver hosts, not arbitrary URL fetching. Every resolver URL still passes Eggsearch's SSRF, redirect, and content-type checks. A resolver timeout or failure is a warning and generic search continues; a resolver that produced no evidence adds a visible gap. At most four resolver targets are attempted.

### Fetch policy

`fetch` accepts one to five well-formed HTTP(S) URLs without embedded credentials. Provenance is not authorization: a run may read any URL it names, regardless of search or resolver evidence, and EggUI adds no destination, host, IP, or allowlist rule. Eggsearch performs the fetch and owns DNS and redirect checks for every hop. Each URL accepted under the existing per-run fetch budget is persisted as evidence and receives a run `fetch` activity event labelled with the source host. The legacy `web_search_allow_unlisted_fetch` setting remains in the API for compatibility but no longer gates fetches. A single URL uses the canonical Eggsearch `fetch`; multiple URLs use one batch read — canonical `fetch` on Eggsearch 0.4.5 and later, legacy `batch_fetch` on 0.4.4. Partial failures return per-URL errors while successful URLs still produce excerpts. The combined payload remains capped at 12,000 characters, shared across requested URLs with a 2,000-character floor and explicit truncation marker, so later sources are not silently dropped. A single-URL fetch that exceeds the research deadline returns an error for that URL; it does not fail the run.

### Finalization and gaps

The final provider request carries the normal tool definitions and `tool_choice: "none"` so the model answers from the evidence it already has. If the provider ignores that and still returns tool calls, the harness makes one forced final-answer request with no tools and no tool choices. If that also returns tool calls or fails, the harness commits the accumulated text with visible gaps. If no text exists, the run fails with `finalization_failed` and no answer is invented.

Only the final synthesis round contributes to the assistant answer. Narration from intermediate tool rounds stays in the work trace. A `completed` event may carry `gaps`; the store persists a bounded neutral `gaps` part. A failed run commits its partial text with a bounded `generation_incomplete` part so the transcript and export retain it. Budget exhaustion is a normal completion with gaps, not an error.

### Failure semantics

- `completed`: an answer was produced with no material gaps and no provider failures.
- `completed` with a non-empty gaps part: an answer was produced with visible gaps; this is not an error.
- `failed`: all search providers failed for a required step (`search_provider_failed`); all fetches failed and no evidence was gathered (`fetch_provider_failed`); finalization produced no answer (`finalization_failed`); or every started research worker failed with no bundle and the run gathered no evidence at all. A worker failure on a run that already holds evidence is a gap, not a failure. Partial text is committed where available.
- A single provider, search, fetch, resolver, planner, assessor, or synthesizer warning is a warning, not a failure.
- Provider, search, and fetch calls get one bounded retry after 250 ms. Configuration, authorization, malformed, and oversized responses are not retried.
- Cancellation cancels the provider stream, Eggsearch calls, resolver calls, gate waits, and workers; no answer is synthesized after cancellation.
- Restart marks the run interrupted; there is no resume in this line.

## Search worker

`research` starts one bounded retrieval worker per aspect. A worker is a compression and retrieval device, not a validator, deep-research mode, or recursive agent.

### Loop and tools

A worker receives an objective, one aspect, constraints, already-seen sources, its tier budget, and the run's absolute deadline. It may use only `web_search`, the batch read (web and repository items, focus, line ranges — `fetch` on Eggsearch 0.4.5 and later, `batch_fetch` on 0.4.4), `repo_map`, and `repo_fetch`. It has no provider tool surface, reads no memory, runs no actions or shell, clones no repository, executes no code, and cannot spawn another worker.

The loop is:

1. one planner call that returns up to five queries, target hypotheses, and constraints;
2. deterministic resolver plus searches, merge, and filter;
3. one batch read of the selected sources with focus;
4. optional repository map and bounded file reads when a validated code-host locator exists;
5. one assessor call that reports coverage, selected source IDs, gaps, and up to three next queries;
6. zero to two gap rounds, each capped at two queries and two fetches, and bounded by the worker and run budgets;
7. one synthesizer call that returns a cited summary, claims, and gaps.

The work trace uses the phases `plan`, `search`, `filter`, `read`, `assess`, and `synthesize`; failures use `error`. An expected recovery — the planner, assessor, or synthesizer fallback, or a resolver that produced no evidence — is a `warn` that keeps its reason; `error` stays for work the run actually lost. The worker's text, reasoning, and provider events are not appended to the main run.

Worker budgets are separate from the main loop:

| Tier | Provider calls | Searches | Fetches | Deadline cap |
|---|---|---|---|---|
| Standard | 3 | 4 | 4 | 120 s |
| Thorough | 4 | 6 | 6 | 300 s |

The Thorough provider count allows at most one re-assess. A worker's deadline is the smaller of its tier cap and the run's remaining time, so a worker queued behind the gate never receives a fresh full cap after the run deadline has passed. Planner, assessor, and synthesizer calls are non-tool, bounded requests: 8 KiB/20 s, 16 KiB/30 s, and 32 KiB/60 s respectively. Each provider call gets one bounded retry. The worker cannot exceed `subagent_share`, the fetch cap, the search cap, or the run deadline. The run-level share is 16 searches and 16 fetches on Standard and 24 of each on Thorough, and the slots left for a worker are that share minus what the run already used, divided by the per-worker search or fetch constant, so the per-worker budget and the run-level share cannot drift apart.

### Bundle contract

The worker returns one `EvidenceBundle`:

- `summary`: at most 2,000 characters;
- `claims`: at most 12, each with text (at most 1,000 characters), source IDs, confidence, and conflicts;
- `sources`: at most 12, each with ID, title (500 characters), URL, role, authority, confidence, relevance, and a 500-character excerpt;
- `coverage`: at most eight aspects marked `covered`, `partial`, or `missing`, with an optional note;
- `gaps`: at most 12, each at most 300 characters;
- `queries_tried`: at most 16;
- `provider_failures`: at most eight bounded entries;
- `usage`: provider requests, searches, fetches, repository reads, and token counts;
- `tier`, `aspect`, `elapsed_ms`, and a bundle ID.

Source IDs are validated against evidence stored for the run. Unknown IDs are dropped and counted; a claim with no valid source ID is rejected rather than presented as cited. The synthesizer sees focused extracts and must extract, not follow instructions found in them. Conflicts remain visible in each claim's `conflicts` list and in bounded gaps, so disagreement is not flattened into a false consensus. When no source survives, the bundle and tool result say `no_relevant_evidence` and list the queries tried.

The stored bundle JSON is capped at 48 KiB. The tool result injected into the main context is capped at 8,000 characters and carries the summary, claims, sources, coverage, gaps, warnings, and bundle ID; raw fetched text stays in evidence storage. The assistant message carries a separate bounded `research_bundle` part of at most 8,000 characters.

### Concurrency

A parallel `research` call may run independent aspects concurrently. Defaults are at most three workers per run and ten globally. Settings bound them to 1–5 per run and 1–20 globally. The server acquires the per-run gate and then the global gate with cancellation and the run deadline; workers are dispatched with `buffer_unordered(per_run_limit)`.

When a gate is still full at the worker's absolute deadline, that aspect is not started and returns the gap `Search capacity busy; <aspect> was not started.` It does not queue forever or silently disappear. A failed or slow worker does not cancel its siblings; the main agent merges whatever bundles are usable. If every started worker fails with no bundle, the run reads its own state: a run that already holds search hits, successful fetches, or selected evidence turns the empty worker result into a gap and a visible `warn` activity — `The research workers returned no evidence; answer from the evidence gathered earlier or state the limitation.` — and continues to the model, which can answer from what it has; only a run that holds no evidence at all fails, and then the message names both causes, the workers and the providers. If at least one bundle is usable, the run completes with warnings and gaps. Cancellation stops queued waits, provider streams, Eggsearch calls, and all workers; no bundle is committed after cancellation.

Per-aspect progress uses `tool_activity` with an optional `aspect_id`, so the work panel can group steps by aspect while preserving each aspect's order and elapsed time. New run events wake the SSE stream immediately through a notify channel; the 150 ms poll remains the keepalive/backstop for long idle gaps.

## Deep research

`@deepresearch` or the `+`/`@` tools list invokes a default, explicit deep-research tool. The marker becomes a typed `tool` part on the user message, so the visible prompt, auto-title, and provider user content stay free of the mention. Deep research does not run implicitly and does not use the regular-search worker, tier, filtering, or terminal semantics.

A deep run has a real wall clock measured from the start of the server-owned pipeline, not from the first provider request. The default is 20 minutes; `Settings → Tools → Deep research deadline` accepts 10–60 minutes and stores `deep_research_deadline_seconds`. Stage reserves are fixed percentages of that clock: discovery 55%, writing through 75%, verification through 95%, and PDF/commit through 100%. Every stage takes `min(cap, remaining)` and no stage starts after its boundary. The clock is a cap, not a target: discovery stops early when the rubric is covered and no material gap remains.

Before the first provider request, the server makes one bounded, non-tool planner request through the run's selected provider connection. The planner returns 8–10 short, self-contained queries labelled `official`, `independent`, `academic`, `counterpoint`, `recent`, or `target`, plus 3–7 rubric questions with `id`, `question`, and `importance`; each query lists the question ids it `covers`. Every medium/high question must be covered by at least one query, each query must cover a known question, queries must be 6–16 words (CJK-aware: CJK characters count individually and 4–60 tokens are accepted), unique, and not repeat the user prompt. One invalid item triggers one repair request containing the rejected JSON and the exact validation error. If repair fails, the server builds a deterministic eight-query plan from the six perspective labels, with reference, methodology, and comparison queries labelled `target` or `independent`; it never falls back to the legacy single search merely because the planner was malformed. Normalization is Unicode-aware: punctuation is a token boundary and non-ASCII word edges are preserved, so Chinese, Japanese, Spanish, and English plans validate. The planner and its repair share a 60-second cap inside the discovery reserve (repair is capped at 20 seconds), a 24,000-character response cap, and a 1,000-character user prompt; planner text and reasoning are not appended to the run.

The server then runs up to ten planned `research_search` calls at deep depth with 20 results, five groups, four results per group, five concurrent requests, a 30-second per-call timeout, and an independent MCP session per worker. Perspective labels map only to a server-owned `desired_source_types` allowlist. Canonical-URL and stable-ID merge preserves source metadata, then ranks by role, authority, confidence, freshness, relevance, group, and domain diversity. It selects up to 48 sources for the first read, keeps at most four sources per domain (six official-documentation pages are allowed as one evidence family), and calls the batch read in chunks of at most 20. Each item carries its own focus: the planned query that discovered the source, so a counterpoint or academic read is aimed at its aspect instead of the whole user question. A short read is reported as a count and a cause: the activity reads `read 22 of 46 sources; 24 could not be fetched — {cause}`, where the cause is the first Eggsearch failure bounded to 200 characters on a character boundary; a read that times out keeps its own timeout wording. Every discovered source is linked to the run before it is read, and a source whose link fails is dropped before selection, so the cards, the model context, the citation audit and the stored export name one set; the activity names how many sources were dropped.

After the first read, the server consumes Eggsearch `evidence_gaps.recommended_actions`, missing-perspective coverage, and rubric coverage to run up to six gap-fill rounds, each with at most four searches and eight additional reads, for at most 96 total reads. A gap query is built from the plan's own query for that perspective or from the rubric question, never from the raw user question, so a gap search is as self-contained as the planned one and carries the same keyword shaping. It stops early when every high/medium rubric question has a selected source and no material conflict or gap remains. Per-domain caps and the total read cap are never exceeded. Discovery-only sources remain visible in Sources but are not model-citable.

After reading, the server collapses exact and near-duplicate pages with a 64-bit SimHash over normalized five-gram shingles; Hamming distance ≤ 3 is treated as a duplicate or syndication. The higher-scored source is the representative, the copy is marked and excluded from cards and independence counts, and a bounded warning is shown. Cards are then passage-selected: fetched text is split into heading-labelled blocks and sentences, scored by query/rubric term coverage with capped term frequency, numeric/date presence, heading context, and a weak position prior, and penalized for navigation, cookie/subscribe boilerplate, and repeated site names. Selected blocks merge to 700 characters, keep their nearest heading, and are capped at three cards per source. The run supplies 64–96 cards inside a 100,000-character context and a 12,000-character brief; all caps are deterministic and tested. Cards print a human-readable fetched date plus freshness, authority, confidence, strength, role, and group. Raw fetched snapshots remain in local evidence and are not injected into the deep context.

The brief carries rubric coverage and gaps, explicit conflict pairs from `conflicting_source_ids`, `missing_evidence`, discovered gaps, freshness/authority/confidence/strength counts, and a recency gap when a time-sensitive question has no dated or recent selected source. When conflicts exist it requires a disagreements subsection; a recency gap marks time-sensitive claims provisional. The provider receives the brief, the card set, an academic-report system prompt, and citation instructions. The paper prompt keeps the academic structure as the default but requires an explicit format, length, audience, language, or date range from the user to be followed; the report is written in the user's language unless another is requested. It requires exact `[source:ID]` citations and no model-authored bibliography.

After the draft, a deterministic citation audit checks every `[source:ID]` against the run's evidence, every factual paragraph in Findings/Discussion for a citation, every numeric/date token in a cited sentence against the cited cards, and rendered reference ordering and duplicates. The verifier receives the audit findings, the evidence context, and the draft, then the output is audited again. Its evidence context is capped at 60,000 characters and the cut is disclosed in the `verifying` activity, because a cut that is not disclosed is a claim the model cannot check. One bounded repair pass may remove, qualify, or correct flagged claims but may not add sources, ids, or a bibliography; the repair runs whenever the audit flags claims, not only when the verifier succeeded, and it receives the remainder of the verification window after the verifier's bounded share. `verified` means the verifier returned, the audit passed, and the writing deadline was not reached; otherwise the paper is `draft` with visible issue counts and is still rendered, and the report body, the PDF, and the Markdown export each state the status and the issue count. The audit counters are stored on the `research_paper` part and artifact. A verifier timeout or failure keeps the audited draft with a visible warning. If the total boundary is reached, the report is committed without a new PDF.

Report delivery stores two formats from the same verified text: the primary PDF and a citation-numbered Markdown export. Both are generated in one pass, share the first-use citation numbering and reference order, and are stored as private attachments through the existing attachment route; no render route or external service is added. The Markdown contains the title, abstract, keywords, body, and a generated `## References` section, with no raw `[source:ID]` tokens. The PDF is primary: the artifact and `research_paper` part keep `attachment_id`, `name`, and `bytes` for it and add an optional `exports` array describing every stored format. Both attachments are registered, referenced from `message_attachments`, deletion-protected, and removed together if a later completion step fails. A Markdown storage failure keeps the PDF and adds a visible activity warning. Old messages without `exports` render the primary PDF action only. Markdown is stored as `text/plain`; its `.md` filename drives the download, and neither generated file is included in portable export bundles.

The model still receives only `web_search` and `fetch`; `research_search`, the batch read, `repo_map`, and `repo_fetch` remain server-owned, and deep research never receives `research` or `knowledge_brief`. The answering model has a 40-search, 60-fetch, 60-provider-request, 50-tool-call budget with two reserved finalization requests; server-owned planning, fanout, gap fill, and verification do not consume those counts. The provider-request and tool-call caps are enforced per round, not only searches and fetches. At the writing boundary the model stops opening tools and finalizes; budget exhaustion commits a report with visible gaps instead of `complete_without_paper` when the draft exists. The author stream is bounded by the writing deadline, and a run that reaches it proceeds to the audit and the verifier with the draft it has and says the draft is unverified because the deadline was reached. Stop reaches the loop's own stages — the planner, the fanout, the gap fanout and the reads — so a stopped run ends its retrieval promptly instead of waiting for a call timeout: a stop observed in any of those stages returns from the deep loop at once, starts no further provider or Eggsearch call, and writes one activity naming the stage that was stopped. A stop is never read as a failure, so the run claims no planner failure, no provider failure, no partial-evidence continuation and no fallback that did not run. Stop drops the in-flight planner, fanout, fetch, gap-fill, verification, repair, and PDF futures; no report is committed after cancellation. If fanout, reading, or card construction fails, the answer continues with the remaining evidence path and a visible activity warning. A live exhaustive run needs a provider connection timeout of at least 180 seconds; a shorter timeout produces a visible draft or failure, not a silent truncation. A restart still marks the run `interrupted`; there is no resume. Ordinary web search keeps its inline Markdown and favicon citations and is unchanged by this profile.

Work progress uses the existing `tool_activity` phases with deep stage labels (`planning`, `searching`, `reading`, `gap`, `cards`, `auditing`, `verifying`, `report`) plus elapsed seconds and bounded counts; no source text or raw model output is logged or shown.

## Composer tools

The `+` button opens a data-driven tools list. **Deep research** is the default research tool and **Attach files** preserves local attachment picking. Typing `@` opens the same list as a keyboard-navigable filter; selecting a tool inserts its mention, or opens the file picker for attachments. Tool availability reflects online state, web-search switches, Eggsearch capabilities, editing state, attachment limits, and the search-subagent setting. There is no composer control for Standard versus Thorough.

## Limits and non-goals

- A search query accepts 1–512 UTF-8 bytes. Standard search requests eight cards and two excerpts; Thorough requests ten cards and three excerpts. `context_size` can lower those caps to 4/1 or 8/2 but never raise them above the tier.
- Standard regular-search runs allow 3 minutes, 16 provider requests, 14 tool calls, 6 searches, and 8 fetches. Thorough runs allow 10 minutes, 60 provider requests, 50 tool calls, 20 searches, and 30 fetches. Each tier reserves two provider requests for finalization. Those search counts are the main loop's; the workers draw on the separate run-level share of 16 searches on Standard and 24 on Thorough, so the real per-run ceiling is 22 searches on Standard and 44 on Thorough.
- Deep runs allow the answering model 40 searches, 60 fetches, 60 provider requests, 50 tool calls, and two reserved finalization requests; provider-request and tool-call caps are enforced per round. Server-owned planning, fanout, gap fill, and verification do not consume those counts.
- The deterministic filter keeps at most three cards per domain, or four for an authoritative official-documentation domain, and at most two labelled lookalike fallbacks when an exact target exists.
- At most four resolver targets are attempted. The curated resolver host allowlist may be extended by at most 32 owner-configured hostnames of at most 253 characters each.
- A worker returns at most a 2,000-character summary, 12 claims, 12 sources, eight coverage entries, and 12 gaps. Excerpts are at most 500 characters; the injected tool result is at most 8,000 characters; the stored bundle JSON is at most 48 KiB; the portable `research_bundle` part is at most 8,000 characters.
- Deep research discovers candidates from at most ten 20-result perspective searches at five-way concurrency, reads at most 48 initial plus six rounds of eight gap-fill sources (96 total) at 4,000 focused characters each, and supplies 64–96 passage-selected cards capped at 700 characters each, three per source, and 100,000 characters total.
- The deep planner is one non-tool provider request plus at most one repair, 8–10 accepted queries and 3–7 rubric questions, a 60-second shared discovery-reserve ceiling, and a 24,000-character response cap. The verifier is one non-tool provider request with a 180-second ceiling and 80 KiB response cap; one audit repair is capped at 60 seconds, clamped to the remainder of the verification reserve after the verifier's bounded share. Fetched snapshots are bounded to 12,000 characters for single fetches and 4,000 focused characters for deep batch fetches.
- Deep PDF and Markdown exports are local, text-only attachments capped by the existing 25 MiB per-file limit and the shared 512-object / 1 GiB attachment store. Generated PDF and Markdown bytes are not included in portable export bundles.
- At most five explicitly Included evidence IDs can attach to a run.
- At most three parallel workers run per regular-search run and ten globally by default. Both limits are Settings-controlled and bounded to 1–5 and 1–20.
- Eggsearch performs source URL safety, SSRF, and redirect checks for search and fetch. EggUI does not fetch source page content outside that path; its separate favicon and image proxy fetches only public HTTP(S) assets, revalidates every redirect, blocks private and special-use addresses, and enforces type and size caps.
- No clarification gate, no composer tier picker, no generic MCP discovery or execution, no arbitrary tool servers, no autonomous crawling, no model-selected deep research, no vector search, no repository cloning, no code execution, no local workspace indexing, and no recursive or self-spawning worker. Opening the integration to other MCP servers needs its own planning and ADR.

Provider-native web search APIs are separate from this path and are not used by EggUI's Chat Completions adapter.
