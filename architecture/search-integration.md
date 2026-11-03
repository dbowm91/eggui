# Optional Eggsearch evidence

Web search is an explicit per-conversation action. EggUI does not search during ordinary chat and has no model-invoked tool loop. The owner enables the integration with `EGGUI_EGGSEARCH_URL`, pointing to a loopback Eggsearch Streamable HTTP endpoint such as `http://127.0.0.1:11320/mcp`. Invalid, remote, credential-bearing, or non-HTTP endpoints are rejected at startup. Eggsearch remains optional; without it, chat works normally and the API reports the feature disabled.

EggUI negotiates MCP protocol version `2025-03-26`, calls only `web_search` and `web_fetch`, bounds responses, disables redirects, and rejects malformed results. Search results are capped at ten and carry an opaque validated source ID, URL, title, snippet, trust label, and creation time. Source URLs are retained for display but fetched only through Eggsearch's guarded fetch implementation. Search and fetch failures stay separate from provider generation.

Fetched text is stored with a SHA-256 digest and timestamp. Evidence belongs to a conversation; runs retain a relational reference to each source selected by the user, so citations can be revisited after restart. Generation receives the exact selected excerpts in a system message that declares them untrusted data and brackets each source body. The application grants no tools based on source contents. Inline citation tokens resolve only when their IDs match recorded evidence; unknown tokens remain plain text. The reference in chat is navigational evidence, not an independent claim that the source is authoritative.

The database stores evidence metadata and bounded text snapshots. Persistence M002's portable JSON bundles do not yet include web evidence; replacing conversations clears the current evidence view, and imported content cannot manufacture verified web citations. Attachment bytes and evidence snapshots are local data and should be considered in backup planning.

Configuration and operational limits:

- `EGGUI_EGGSEARCH_URL` is unset by default and restricted to loopback HTTP.
- Search accepts 1–512 UTF-8 bytes, requests 1–10 results, and stores snippets up to 2,000 characters.
- Fetched snapshots are capped at 12,000 characters and hashed after bounding.
- At most five evidence IDs can be attached to a run.
- Eggsearch performs source URL safety and redirect checks; EggUI does not directly fetch source URLs.
- No generic MCP tools, autonomous tool calls, crawling, vector search, or local file indexing are exposed.
