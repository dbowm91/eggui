# Optional Eggsearch web search

EggUI has three web paths: an explicit per-conversation search/fetch/Include panel, a model-invoked loop limited to `web_search` and `web_fetch`, and an explicit user-invoked deep-research pass that the server orchestrates through Eggsearch `research_search` and `batch_fetch`. Ordinary chat never searches unless model web search is enabled or the owner invokes a tool.

## Configuration and readiness

Eggsearch is auto-detected at `http://127.0.0.1:11320/mcp`. `EGGUI_EGGSEARCH_URL` overrides the endpoint; set it to `off` to disable the integration. Invalid, remote, credential-bearing, or non-HTTP endpoints are rejected. EggUI remains usable without Eggsearch.

`GET /api/v1/integrations/eggsearch` performs a bounded live MCP capability check and reports `enabled`, `configured`, `message`, the endpoint, server identity/version, negotiated protocol, and the advertised tools. `enabled` means the server answered and advertised `web_search` and `web_fetch`. Deep research additionally requires `research_search` and `batch_fetch`; the composer disables it with a reason when either is absent. If Eggsearch starts later, **Check again** refreshes the status without restarting EggUI.

The client negotiates the MCP legacy initialize handshake, accepts `2025-03-26` or `2025-06-18`, reuses one session, validates `tools/list`, and retries once after an expired-session `404`. It pins the loopback HTTP endpoint and does not follow redirects. The stateless `2026-07-28` handshake is deferred with general MCP interoperability.

## Normalization

Eggsearch frames untrusted fields as `<<<EXTERNAL_UNTRUSTED field=... id=...>>>`. EggUI strips only an exact matching frame when the source's trust markers say the field was framed, then owns one trust boundary. Source titles, snippets, fetched text, tool activity labels, and citations do not show upstream frame markers. IDs prefer `stable_id` and must be citation-safe. Search warnings merge legacy and structured warnings; a failed retrieval with no usable results is an error, not an empty success. Fetched text is capped and hashed after bounding.

## Explicit path

The owner searches from Sources, optionally fetches a result, and checks up to five evidence IDs to Include. Search and fetch failures stay separate from provider generation. Selected evidence is stored in a system message as untrusted data, separate from the owner's conversation instructions. Inline citation tokens resolve only when their IDs match recorded evidence; unknown tokens are omitted instead of exposing raw model markers.

## Model-invoked path

Model web search defaults on. Existing and new conversations have the per-conversation flag set; the composer **Web search** button and Instructions panel can opt one chat out. The global **Settings → Tools → Web search in chats** switch defaults on and can withdraw model tools from every chat. Citations render in the transcript as favicon/title bubbles. The response-ending Sources control layers up to three source favicons and opens the sources tab. The browser requests icons from the loopback server, which fetches and caches public site icons and falls back to a generated local monogram when an icon cannot be fetched. When both switches are on and Eggsearch is ready, the provider receives exactly two function tools:

- `web_search` with required `query`; EggUI requests up to eight cards with two short excerpts and may make four such searches in a run.
- `web_fetch` with required `url`; it may fetch only an exact `http`/`https` URL returned by this same run's search, including matching query and non-default port. A run may fetch six pages and make eight provider requests.

Before advertising tools, the server performs a bounded local Eggsearch capability probe; an unavailable service leaves the run as ordinary chat without tools. The final provider request after the round budget omits tools. Tool calls execute only after a `[DONE]` frame with `finish_reason: tool_calls`; prose, replay, and incomplete streams never execute a tool. Tool errors return to the model. Stop cancels the provider stream and the in-flight Eggsearch call. Restart marks an unfinished run interrupted and does not resume the loop.

Search and fetch results persist as conversation evidence for citations and provenance. They remain tool-role messages and are not duplicated into the system evidence block; only explicitly Included evidence is injected there, while new deep runs inject compact evidence cards. The Sources panel lists fetched and discovered rows after the run.

## Deep research

`@deepresearch` or the `+`/`@` tools list invokes a default, explicit deep-research tool. The marker becomes a typed `tool` part on the user message, so the visible prompt, auto-title, and provider user content stay free of the mention. Deep research does not run implicitly.

Before the first provider request, the server makes one bounded, non-tool planner request through the run's selected provider connection. The planner normally returns six short, self-contained queries labelled `official`, `independent`, `academic`, `counterpoint`, `recent`, or `target`; five to seven are accepted. Malformed output, duplicate queries, a missing official/independent perspective, or a 20-second ceiling falls back to the previous single-search path with a visible warning. The planner receives a 16,000-character response cap and a 1,000-character user prompt, and its text/reasoning events are not appended to the run.

The server then runs the planned `research_search` calls at deep depth with 20 results, five groups, four results per group, at most four concurrent requests, a 20-second per-call timeout, and an independent MCP session per worker. Perspective labels map only to a server-owned `desired_source_types` allowlist. Canonical-URL and stable-ID merge preserves source metadata, then ranks by role, authority, confidence, freshness, relevance, group, and domain diversity. It selects at most 24 sources for the first read, keeps at most three sources per domain (four official-documentation pages are allowed as one evidence family), and calls `batch_fetch` in chunks of at most 20 with 4,000 focused characters per source.

After the first read, the server consumes Eggsearch `evidence_gaps.recommended_actions` and missing-perspective coverage to run up to two gap-fill rounds, each with at most two searches and four additional reads, for at most 32 total reads. It then builds 32–48 deterministic evidence cards from fetched text, capped at 700 characters per card and 33,600 characters total, plus a 6,000-character brief. Cards and metadata are run-local; raw fetched snapshots remain in local evidence and are not injected into the new deep context. Discovery-only sources remain visible in Sources but are not model-citable.

The provider receives the brief, coverage matrix, card set, an academic-report system prompt, and citation instructions. The paper prompt requires a title, abstract, keywords, numbered sections, methodology, findings, discussion, verification/limitations, and conclusion, with exact `[source:ID]` citations and no model-authored bibliography. The brief reports source/domain coverage, evidence groups, the number of clusters supported by two or more independent domains, conflicts, gaps, and a validation protocol. The protocol requires the model to prefer multi-domain support, mark single-source claims as provisional, report disagreements, cite only supplied `[source:ID]` tokens, and state material gaps. This is evidence qualification, not a guarantee of factual correctness.

After the model finishes the draft, the server performs one bounded, non-tool verification pass through the same provider connection. The verifier receives the evidence context and draft, removes or qualifies unsupported claims, resolves contradictions in favor of stronger and more independent evidence, and returns the final paper. A verifier failure or timeout falls back to the draft with a visible activity warning. The verified Markdown is converted to a PDF with a server-generated academic reference list; unknown citation IDs are removed, and the PDF is stored as an attachment. The assistant message keeps the report text for search/copy/branching but renders a PDF download card instead of the inline report.

The model still receives only `web_search` and `web_fetch`; `research_search` and `batch_fetch` remain server-owned. A deep run has a model-facing budget of sixteen searches, twenty-four fetches, and twenty provider rounds; server-owned planner, fanout, gap fill, and verification do not consume those counts. Stop drops the in-flight planner, fanout, fetch, gap-fill, verification, and PDF futures. If fanout, reading, or card construction fails, the answer continues with the existing deep/ordinary evidence path and a visible activity warning. Ordinary web search keeps its inline Markdown and favicon citations.

## Composer tools

The `+` button opens a data-driven tools list. **Deep research** is the default research tool and **Attach files** preserves local attachment picking. Typing `@` opens the same list as a keyboard-navigable filter; selecting a tool inserts its mention, or opens the file picker for attachments. Tool availability reflects online state, web-search switches, Eggsearch capabilities, editing state, and attachment limits.

## Limits and non-goals

- Search accepts 1–512 UTF-8 bytes; the normal model loop requests eight cards, and snippets are bounded to 2,000 characters.
- Standard runs allow four searches, six fetches, and eight provider requests. Deep runs allow the answering model sixteen searches, twenty-four fetches, and twenty provider requests; server-owned planning, fanout, gap fill, and verification do not consume those counts.
- Deep research discovers candidates from at most six 20-result perspective searches, reads at most 24 initial plus eight gap-fill sources (32 total) at 4,000 focused characters each, and supplies 32–48 cards capped at 700 characters each and 33,600 characters total.
- The deep planner is one non-tool provider request with 5–7 accepted queries (six requested), a 20-second ceiling (15-second p95 target), and a 16,000-character response cap. The verifier is one non-tool provider request with a 180-second ceiling and 80 KiB response cap. Fetched snapshots are bounded to 12,000 characters for single fetches and 4,000 focused characters for deep batch fetches.
- Deep PDFs are text-only, locally rendered, stored as attachments, and capped by the existing 768 KiB attachment limit. Generated PDF bytes are not included in portable export bundles.
- At most five explicitly Included evidence IDs can attach to a run.
- Eggsearch performs source URL safety, SSRF, and redirect checks for search and fetch. EggUI does not fetch source page content outside that path; its separate favicon and image proxy fetches only public HTTP(S) assets, revalidates every redirect, blocks private and special-use addresses, and enforces type and size caps.
- No generic MCP discovery or execution, arbitrary tool servers, autonomous crawling, model-selected deep research, vector search, or local file indexing is exposed. Opening the integration to other MCP servers needs its own planning and ADR.

Provider-native web search APIs are separate from this path and are not used by EggUI's Chat Completions adapter.
