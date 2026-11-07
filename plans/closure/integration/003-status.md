# Integration M003 Closure — Ready-to-use Eggsearch web search

Status: **closed**

Plan: [Integration M003](../../implementation/integration/003-ready-websearch-hardening.md)

Roadmap: [integration roadmap](../../subsystems/integration-roadmap.md)

Repository baseline: `251b3a4` plus the UI refresh in the working tree.

## Implementation summary

- Eggsearch is auto-detected at `http://127.0.0.1:11320/mcp`; `EGGUI_EGGSEARCH_URL` overrides it and `off`/`none`/`disabled` disables it.
- The integration status endpoint performs a bounded live MCP probe and reports configuration, readiness, endpoint, server identity/version, negotiated protocol, and advertised tools. The Sources/Instructions panel shows ready or unavailable state, the endpoint, and a **Check again** action. The composer exposes a visible **Web search** toggle for the per-conversation opt-in.
- Reuses one MCP session, validates `tools/list`, requires `web_search` and `web_fetch`, negotiates `2025-03-26`/`2025-06-18`, and retries once after an expired-session `404`.
- Normalizes Eggsearch's already-framed `title`, `snippet`, and `text` fields. EggUI owns exactly one untrusted boundary; frame markers no longer appear in source cards, tool activity, fetched previews, or model context.
- Prefers `stable_id`, merges legacy/structured warnings, treats retrieval failure as failure, supports nested document text, and keeps full bounded fetch snapshots for evidence.
- Model-invoked tool evidence stays in tool-role messages. Only explicitly Included evidence is injected into the system evidence message.
- Tool activity labels are single-line and bounded; the fetch URL allowlist preserves query and port while ignoring fragments; the fourth provider request omits tools.
- Added default-endpoint, live-probe, unavailable/retry, frame-normalization, URL, round-cap, and model tool-loop coverage. The fixture now mirrors Eggsearch 0.4.4 framing.
- Updated README, search architecture, chat flow, supported features, local operations, ADR-0002's version reference, roadmap, and registry.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| Ready without manual endpoint config | Live Eggsearch 0.4.4 on default `127.0.0.1:11320` reported `enabled:true`, `server_name:eggsearch`, `server_version:0.4.4`, protocol `2025-03-26`, and all ten tools. |
| Explicit override and disable | Unit tests cover default, explicit endpoint, and disabled values; `doctor` validates the resolved endpoint without network access. |
| Live status and recovery | Manual stop/restart changed status from unavailable to ready without restarting EggUI; Playwright covers unavailable message, endpoint display, disabled toggle, **Check again**, and ready state. |
| Model opt-in is discoverable | The composer **Web search** toggle is visible whenever Eggsearch is ready; Playwright enables the live model loop through that control and verifies the conversation flag. |
| Single clean trust boundary | Live search/fetch evidence titles/snippets/snapshots had no `<<<EXTERNAL_UNTRUSTED...>>>` wrapper; Playwright asserts the DOM and final provider request contain no upstream frame marker. |
| No duplicated selected evidence | Live model loop final request had no "Selected web sources" system message; tool evidence was only in two `role: tool` messages. Playwright asserts the same. |
| Citation continuity | Playwright verifies the tool-loop answer resolves `[source:src_fixture_1]` to the fixture URL; live run resolved a real `src_` citation from the fetched Tokio source. |
| MCP session/capability contract | Live log showed one session for the status probe plus search, fetch, and final answer; `tools/list` returned both required tools. |
| Exact fetch allowlist | Unit test proves query and non-default port differences are rejected while fragments are ignored; model requests to URLs outside this run's search remain rejected. |
| Four-request cap | Unit test proves rounds 1–3 allow tools and round 4 omits them. |
| Tests/docs | All verification commands pass; the stale "no model-invoked loop" architecture text and 0.4.3 references were replaced. |

## Verification

Executed in this working tree:

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 1 passed; eggui-integrations 17 passed;
  eggui-server 21 passed; eggui-store 23 passed (62 total)

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  4 files passed, 10 tests passed

npm --prefix web run build
  passed; initial JS 1,062.59 kB (326.52 kB gzip),
  CSS 78.89 kB (15.46 kB gzip); existing Vite >500 kB advisory remains

EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
  14 tests passed, including the model tool loop, clean framing,
  unavailable/retry status, and axe scans
```

Live acceptance used Eggsearch 0.4.4 over `http://127.0.0.1:11320/mcp` and a loopback OpenAI-compatible fixture provider that emitted a search tool call, a fetch tool call, and a final cited answer. A subsequent owner-requested check with the configured OpenCode Go `muse-spark-1.3-contributor` completion model confirmed the same `web_search` → two `web_fetch` → cited-answer loop. No credential value was printed, logged, or stored in evidence; automated coverage remains loopback-only. The run completed, five real sources were stored, the fetched source had a 12,000-character-capped snapshot and hash, the provider saw only two tool-role results, and status remained ready.

## Screenshots

- `plans/closure/integration/003/screenshots/web-search-ready.png`
- `plans/closure/integration/003/screenshots/web-search-sources.png`

The sources screenshot shows the real default-endpoint Eggsearch run, five clean source cards, a fetched excerpt, and no frame markers.

## Known limits

- MCP `2026-07-28` stateless discovery is not implemented. Legacy initialize remains compatible with Eggsearch 0.4.4; arbitrary MCP servers and the modern handshake are the next planned interoperability work.
- EggUI does not bundle, install, or auto-start Eggsearch. It detects a locally running loopback service; the operator runs Eggsearch or installs its service.
- Only loopback HTTP endpoints are accepted.
- Evidence stored by versions before M003 may retain old frame markers. New searches and fetches are normalized; no destructive rewrite of historical evidence was performed.
- Provider-native web search tools (OpenAI Responses, Anthropic server tools) remain out of scope.

## Recommendation

**Closed.** Eggsearch-backed web search is usable by default when Eggsearch is running locally, the explicit path remains compatible, the model loop is bounded and opt-in, and the real 0.4.4 response contract is covered by automated tests and a live smoke. Arbitrary MCP search backends should proceed as a separate, ADR-gated milestone.

## Superseded default

ADR-0004 and Integration M004 supersede this milestone's per-conversation default-off behavior: model web search is now on by default, with a persisted global Settings opt-out and the composer per-chat toggle. The trust boundary, caps, and MCP normalization from M003 remain in force.
