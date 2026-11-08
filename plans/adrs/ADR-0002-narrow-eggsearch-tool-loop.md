# ADR-0002 — Narrow server-owned Eggsearch tool loop

Status: accepted as a planning decision (2026-11-06); the conversation-flag defaults-off clause is superseded by ADR-0004 (2026-11-07), and the 2-search/2-fetch/4-round caps plus server execution ceiling are superseded by ADR-0005 (2026-11-07). The two-function allowlist and fixed caps for regular web search are superseded by ADR-0009 (2026-11-08); the trust-boundary, URL, tool-execution, and cancellation rules remain in force. This authorizes Integration M002 and the provider tool-call decoding in Provider M003. It does not claim the owner has run a live OpenCode Go smoke, and it does not authorize generic MCP, a plugin runtime, or model-controlled network access.

Related: `plans/000-long-term-specification.md` trust-boundary invariant, `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`, `plans/implementation/integration/001-eggsearch-web-evidence.md`, `architecture/search-integration.md`, `architecture/generation-event-v1.md`.

## Context

Integration M001 retrieves web evidence only after an explicit search, fetch, and Include action. The provider adapter ignores `tool_calls` and does not send a `tools` field. That keeps ordinary chat independent of Eggsearch, but it is not how a person expects web search to work in a chat: the model should be able to look something up during an answer.

OpenCode Go's chat-completions path, including `glm-5.3-flash`, accepts OpenAI-style function tools. A public Go adapter note records a live Chat Completions tool round on that model returning HTTP 200, while the Responses route for the same model was unavailable. EggUI therefore does not need a second provider protocol before it can offer web search on the model already chosen for normal use. GLM's own function-calling guide is the wire shape: `tools` with `type: function`, `finish_reason: tool_calls`, then a follow-up that repeats the assistant `tool_calls` and a `role: tool` result. The model does not execute the function.

Eggsearch 0.4.4 exposes `web_search` and `web_fetch` over MCP Streamable HTTP on a loopback endpoint. The client caps search results, snapshot length, redirects, and URL shape. Those controls are the execution boundary. A general tool runtime would throw them away.

Integration M001 forbids executing tool calls that exist only as model-written prose. This ADR supersedes that prohibition for one case: structured tool-call deltas on an OpenAI Chat Completions stream, for two named Eggsearch tools, when the conversation has opted in.

## Alternatives

1. Keep the explicit search panel as the only web path. No new trust decision, and normal questions that need a source still take several manual steps.
2. Narrow server-owned loop: EggUI advertises two fixed function schemas, executes them through the existing Eggsearch client, and feeds validated results back. Chosen.
3. Generic MCP: discover whatever tools the configured server lists and let the model call them. This is a plugin runtime, a new trust boundary, and a step toward Open WebUI parity. Rejected.
4. Parse tool intent out of assistant prose or a prompt-injected "legacy" tool format. The model can be talked into this by page text, and the call is not a distinct protocol event. Rejected.

## Decision

When a conversation turns model web search on, and `EGGUI_EGGSEARCH_URL` is configured, a run may offer exactly these function tools: `web_search` and `web_fetch`. EggUI executes them. The model never receives a tool list discovered from MCP, and EggUI never fetches a URL with Eggfetch on the model's behalf.

Execution rules:

- The conversation flag defaults off. With the flag off, the request omits `tools`, as it does today. The explicit search, fetch, and Include panel stays.
- Missing or unreachable Eggsearch does not advertise tools and does not fail an ordinary chat. The toggle explains that web search is unavailable.
- Call the tool only from assembled Chat Completions `tool_calls` after a `data: [DONE]` frame with `finish_reason: tool_calls`. EOF, a partial argument buffer, or a tool name written in assistant text is not a call. An intermediate tool round is not a completed run.
- Reject any tool name other than the two above. Return that rejection to the model as a tool error. Do not dispatch it.
- `web_fetch` may load only an `http` or `https` URL that this same run's `web_search` results already returned. Any other URL is a tool error.
- Bound a run to finite search, fetch, and provider-request budgets. The last request omits `tools` so the model can answer. A further tool call after that fails the run and keeps any partial text. (Current numeric profiles: ADR-0005.)
- Tool results and page text are untrusted data. They are not appended to the owner's conversation instructions. They do not grant another tool, a shell, or a provider credential.
- Persist fetched pages through the existing evidence tables and citation rules. Replay of stored events never executes a tool again. A restart leaves the run interrupted.
- Stop cancels the provider stream and the in-flight Eggsearch call. The run is `cancelled`.

Provider M003 teaches the adapter to carry this wire format. Integration M002 owns the opt-in, the loop, and the chat display. Chat M004 owns conversation instructions so those instructions remain a separate system message.

## Consequences

Positive: one chat-completions model can search and cite during a reply without a new inference protocol, a vector store, or a plugin host. The explicit panel still works when the model should not browse.

Negative: a tool-capable model can spend several provider requests on one user message. A hostile page can still try to influence the next model turn; the mitigation is data bracketing, the tool allowlist, and the fetch-URL allowlist, not a claim that prompt injection is solved. Providers that reject `tools` with HTTP 400 fail that run with the upstream error. EggUI does not silently retry the same prompt with the tools removed.

## Compatibility

Generation event v1 gains display-only tool activity. Old events remain valid. Export format moves to version 2 when those events exist; import still accepts format 1. No change to loopback binding, key storage, or the rule that `[DONE]` is required before a successful provider round. Responses, Anthropic Messages, Gemini, and generic MCP remain unplanned.
