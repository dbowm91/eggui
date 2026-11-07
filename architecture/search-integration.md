# Optional Eggsearch web search

EggUI has two opt-in web paths: an explicit per-conversation search/fetch/Include panel, and a model-invoked loop limited to `web_search` and `web_fetch`. Ordinary chat never searches unless the conversation has enabled the model loop.

## Configuration and readiness

Eggsearch is auto-detected at `http://127.0.0.1:11320/mcp`. `EGGUI_EGGSEARCH_URL` overrides the endpoint; set it to `off` to disable the integration. Invalid, remote, credential-bearing, or non-HTTP endpoints are rejected. EggUI remains usable without Eggsearch.

`GET /api/v1/integrations/eggsearch` performs a bounded live MCP capability check and reports `enabled`, `configured`, `message`, the endpoint, server identity/version, negotiated protocol, and the advertised tools. `enabled` means the server answered and advertised both required tools. If Eggsearch starts later, the Sources panel's **Check again** action refreshes the status without restarting EggUI.

The client negotiates the MCP legacy initialize handshake, accepts `2025-03-26` or `2025-06-18`, reuses one session, validates `tools/list`, and retries once after an expired-session `404`. It pins the loopback HTTP endpoint and does not follow redirects. The stateless `2026-07-28` handshake is deferred with general MCP interoperability.

## Normalization

Eggsearch frames untrusted fields as `<<<EXTERNAL_UNTRUSTED field=... id=...>>>`. EggUI strips only an exact matching frame when the source's trust markers say the field was framed, then owns one trust boundary. Source titles, snippets, fetched text, tool activity labels, and citations do not show upstream frame markers. IDs prefer `stable_id` and must be citation-safe. Search warnings merge legacy and structured warnings; a failed retrieval with no usable results is an error, not an empty success. Fetched text is capped at 12,000 characters and hashed after bounding.

## Explicit path

The owner searches from Sources, optionally fetches a result, and checks up to five evidence IDs to Include. Search and fetch failures stay separate from provider generation. Selected evidence is stored in a system message as untrusted data, separate from the owner's conversation instructions. Inline citation tokens resolve only when their IDs match recorded evidence; unknown tokens are omitted instead of exposing raw model markers.

## Model-invoked path

Model web search defaults on. Existing and new conversations have the per-conversation flag set; the composer **Web search** button and Instructions panel can opt one chat out. The global **Settings → Tools → Web search in chats** switch defaults on and can withdraw model tools from every chat. Citations render in the transcript as favicon/title bubbles. The response-ending Sources control layers up to three source favicons and opens the sources tab. The browser requests icons from the loopback server, which fetches and caches public site icons and falls back to a generated local monogram when an icon cannot be fetched. When both switches are on and Eggsearch is ready, the provider receives exactly two function tools:

- `web_search` with required `query`; EggUI sets the result cap to five.
- `web_fetch` with required `url`; it may fetch only an exact `http`/`https` URL returned by this same run's search, including matching query and non-default port.

Before advertising tools, the server performs a bounded local Eggsearch capability probe; an unavailable service leaves the run as ordinary chat without tools. A run permits at most two searches, two fetches, and four provider requests. The fourth request omits tools. Tool calls execute only after a `[DONE]` frame with `finish_reason: tool_calls`; prose, replay, and incomplete streams never execute a tool. Tool errors return to the model. Stop cancels the provider stream and in-flight Eggsearch call. Restart marks an unfinished run interrupted and does not resume the loop.

Search and fetch results persist as conversation evidence for citations and provenance. They remain tool-role messages and are not duplicated into the system evidence block; only explicitly Included evidence is injected there. The Sources panel lists fetched and discovered rows after the run.

## Limits and non-goals

- Search accepts 1–512 UTF-8 bytes and requests at most ten results; the model loop uses five. Snippets are bounded to 2,000 characters.
- Fetched snapshots are bounded to 12,000 characters.
- At most five explicitly Included evidence IDs can attach to a run.
- Eggsearch performs source URL safety, SSRF, and redirect checks for search and fetch. EggUI does not fetch source page content outside that path; its separate favicon and image proxy fetches only public HTTP(S) assets, revalidates every redirect, blocks private and special-use addresses, and enforces type and size caps.
- No generic MCP discovery or execution, arbitrary tool servers, additional search backends, crawling, vector search, or local file indexing is exposed. Opening the integration to other MCP web-search servers needs its own planning and ADR.

Provider-native web search APIs are separate from this path and are not used by EggUI's Chat Completions adapter.
