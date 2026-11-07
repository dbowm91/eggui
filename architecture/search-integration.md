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

Search and fetch results persist as conversation evidence for citations and provenance. They remain tool-role messages and are not duplicated into the system evidence block; only explicitly Included or deep-research evidence is injected there. The Sources panel lists fetched and discovered rows after the run.

## Deep research

`@deepresearch` or the `+`/`@` tools list invokes a default, explicit deep-research tool. The marker becomes a typed `tool` part on the user message, so the visible prompt, auto-title, and provider user content stay free of the mention. Deep research does not run implicitly.

Before the first provider request, the server runs Eggsearch `research_search` at deep depth (up to 24 cards in eight groups) with primary sources, recent discussion, counterpoints, and security considerations. It persists every usable card, then calls `batch_fetch` for at most eight suggested sources with at most two URLs per domain, a 6,000-character focused extract per source, and the user's prompt as the focus query. Fetched extracts and hashes are stored in the existing evidence tables.

The provider receives a bounded system brief containing source/domain coverage, evidence groups, the number of clusters supported by two or more independent domains, reported conflicts, gaps, and a validation protocol. The protocol requires the model to prefer multi-domain support, mark single-source claims as provisional, report disagreements, cite only supplied `[source:ID]` tokens, and state material gaps. This is evidence qualification, not a guarantee of factual correctness.

The model still receives only `web_search` and `web_fetch`; `research_search` and `batch_fetch` remain server-owned. A deep run uses the extended budget of eight searches, twelve fetches, and twelve provider rounds, with up to ten cards and three excerpts per search. Stop during the deep pass cancels the in-flight Eggsearch future. If deep research fails, the answer continues with ordinary model search and a visible activity warning.

## Composer tools

The `+` button opens a data-driven tools list. **Deep research** is the default research tool and **Attach files** preserves local attachment picking. Typing `@` opens the same list as a keyboard-navigable filter; selecting a tool inserts its mention, or opens the file picker for attachments. Tool availability reflects online state, web-search switches, Eggsearch capabilities, editing state, and attachment limits.

## Limits and non-goals

- Search accepts 1–512 UTF-8 bytes; the normal model loop requests eight cards, and snippets are bounded to 2,000 characters.
- Standard runs allow four searches, six fetches, and eight provider requests. Deep runs allow eight searches, twelve fetches, and twelve provider requests after the server deep pass.
- Deep research persists at most 24 cards and fetches at most eight sources, six focused characters-thousands each, with two URLs per domain.
- Fetched snapshots are bounded to 12,000 characters for single fetches and 6,000 focused characters for deep batch fetches.
- At most five explicitly Included evidence IDs can attach to a run.
- Eggsearch performs source URL safety, SSRF, and redirect checks for search and fetch. EggUI does not fetch source page content outside that path; its separate favicon and image proxy fetches only public HTTP(S) assets, revalidates every redirect, blocks private and special-use addresses, and enforces type and size caps.
- No generic MCP discovery or execution, arbitrary tool servers, autonomous crawling, model-selected deep research, vector search, or local file indexing is exposed. Opening the integration to other MCP servers needs its own planning and ADR.

Provider-native web search APIs are separate from this path and are not used by EggUI's Chat Completions adapter.
