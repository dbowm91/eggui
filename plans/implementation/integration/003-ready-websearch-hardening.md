# Integration Milestone 003 — Ready-to-use Eggsearch web search

Status: **closed** — see [closure record](../../closure/integration/003-status.md)

Source roadmap: `plans/subsystems/integration-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`, `plans/adrs/ADR-0002-narrow-eggsearch-tool-loop.md`.

Primary class: capability / correctness

Predecessors: Integration M001 and M002 are closed. Provider M003 and Chat M004 are closed.

## 1. Objective

Make the existing Eggsearch-backed web search usable without manual endpoint configuration when Eggsearch is running, and make the Eggsearch 0.4.4 MCP contract clean enough that results, citations, fetched text, and tool activity are not duplicated, framed twice, or misclassified. Eggsearch remains optional and the model is still limited to `web_search` and `web_fetch`.

## 2. Scope

IN:

- Default loopback endpoint discovery at `http://127.0.0.1:11320/mcp`; explicit `EGGUI_EGGSEARCH_URL` overrides it and `off` disables it.
- Live capability/status probe so the UI reports ready, unavailable, or misconfigured instead of treating configuration as availability.
- MCP session reuse, `tools/list` validation, negotiation across the legacy versions Eggsearch accepts, and a clear error for unsupported protocols.
- Normalize Eggsearch's already-framed `title`, `snippet`, and fetched `text` at the client boundary; EggUI owns exactly one trust frame.
- Clean tool activity labels and source cards.
- Keep explicit Include evidence in the system message, but do not re-inject model tool evidence into that message.
- Preserve stable citation IDs, structured warnings, retrieval failure signals, and bounded fetch text.
- Fix the fetch URL allowlist to preserve query and port; fix the provider-round cap.
- Extend the loopback fixture and Playwright to exercise a real-shaped framed MCP response and a model-invoked search/fetch/answer loop.
- Update README, architecture, local operations, roadmap, registry, and closure evidence.

OUT:

- Arbitrary MCP servers, generic MCP tool execution, tool discovery driving the model allowlist, or additional search backends.
- Bundling, installing, or auto-starting the Eggsearch binary.
- Provider-native web search tools such as OpenAI Responses or Anthropic server tools.
- Changing the loopback bind policy or the two-function allowlist.

## 3. Invariants

- Chat, history, and explicit search remain usable when Eggsearch is absent.
- Fetch still goes through Eggsearch; EggUI never fetches a source URL directly.
- A `web_fetch` target must be an exact canonical URL returned by this run's search, including query and non-default port.
- Untrusted text is data, never instructions. EggUI adds one trusted boundary around it even when the backend already framed it.
- No tool is executed from prose, replay, or a stream without `[DONE]`.
- Provider keys never enter tool arguments, tool results, events, logs, exports, screenshots, or documentation.
- The default endpoint is local-only and must not make startup depend on Eggsearch being up.

## 4. Required changes

### 4.1 Endpoint and status

- Resolve `EGGUI_EGGSEARCH_URL`; unset uses the default loopback endpoint; `off`/`none`/`disabled` disables.
- `GET /api/v1/integrations/eggsearch` returns additive fields: `enabled` (live-ready), `configured`, `message`, `endpoint`, `server_name`, `server_version`, `protocol`, and `tools`.
- Probe with the MCP handshake and `tools/list`, with a short timeout. Do not fail startup or chat when the probe fails.
- `doctor` validates the resolved endpoint but remains network-free.

### 4.2 MCP client

- Reuse one session per Eggsearch client, reinitialize once on an expired-session HTTP 404.
- Validate `tools` capability and the presence of `web_search` and `web_fetch` after initialize.
- Accept `2025-03-26` or `2025-06-18` when returned by the server; send that version on later requests. The stateless `2026-07-28` handshake is deferred to the later arbitrary-MCP milestone.
- Keep the existing bounded response size, redirect policy, timeouts, and loopback endpoint restrictions.

### 4.3 Result normalization

- Strip only exact Eggsearch `<<<EXTERNAL_UNTRUSTED field=... id=...>>>` wrappers matching the source ID/URL and field, and only when the trust markers say the field was framed.
- Prefer `stable_id` over `id`, then validate the citation-safe ID shape.
- Keep snippets optional and bounded.
- Read fetched text from `text`, `content`, `extracted_text`, `markdown`, `snapshot`, or nested `document.text`.
- Merge legacy `warnings` with bounded `structured_warnings` messages.
- Treat `retrieval_status.has_failures` or `providers_failed` as a failed search rather than an empty successful result.
- Do not use `focus` output unless it is explicitly selected; keep the full bounded fetch snapshot for evidence.

### 4.4 Model loop and context

- Load explicitly Included evidence once when dispatch starts and use only that list for the system evidence message.
- Keep search/fetch results in `role: tool` messages.
- Normalize tool activity labels to one line and at most 200 characters.
- Cap provider requests at four total; the fourth request omits tools.
- Preserve the existing 2-search/2-fetch caps and tool-error behavior.

### 4.5 UI

- Treat `enabled` as live availability.
- Show ready state, a concise unavailable message with the endpoint, and a retry action.
- Surface the per-conversation opt-in as a visible composer **Web search** toggle and keep the Instructions checkbox in sync.
- Keep the opt-in disabled when unavailable.
- Do not show framing markers in source titles, snippets, fetched previews, or activity labels.

## 5. Tests and acceptance

- Unit tests for frame stripping, ID preference, warning/failure parsing, URL canonicalization, and tool-label normalization.
- Integration/e2e fixture responses that mirror Eggsearch 0.4.4's framed titles/snippets/text, `stable_id`, trust markers, warnings, and `retrieval_status`.
- Playwright test: opt in, model calls `web_search`, then `web_fetch`, then answers with a stored citation; clean source card; no duplicate source evidence in the system message; no frame markers in the DOM.
- Playwright test: status is ready with the fixture; unavailable message and retry path when the probe fails.
- Existing explicit search/fetch/Include and citation tests continue to pass.
- `cargo fmt`, `cargo clippy -D warnings`, `cargo test`, web check/unit/build/e2e.

## 6. Manual live acceptance

Start `eggsearch` 0.4.4 at the default endpoint and an OpenAI-compatible tool-capable provider. Enable web search on a conversation, ask a current-events question, and verify a clean source card, search/fetch activity, and a cited answer. Repeat with Eggsearch stopped: chat still sends, the panel reports unavailable, and retrying after startup succeeds without restarting EggUI.

## 7. Stop conditions

Stop if the work would require generic MCP discovery, a non-loopback endpoint, an EggUI-side source fetch, a third search tool, or a weakening of the loopback-only endpoint policy.

## 8. Closure evidence

Create `plans/closure/integration/003-status.md` with the exact commands, fixture transcript, live Eggsearch 0.4.4 smoke, unavailable/retry evidence, screenshots where behavior changed, and explicit confirmation that no provider key or raw secret was captured. Update the integration roadmap and registry in the same change.
