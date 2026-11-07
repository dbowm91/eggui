# Integration M002 Closure — Model-invoked Eggsearch

Status: **closed**

Plan: [Integration M002](../../implementation/integration/002-model-invoked-eggsearch.md)

## Implementation summary

- Opt-in per conversation (`model_web_search`) when `EGGUI_EGGSEARCH_URL` is set; `dispatch_run` passes Eggsearch tool definitions and loops on `ToolCallsReady` with budgets (searches, fetches, provider rounds).
- Executes `web_search` / `web_fetch` via existing `EggsearchClient`, persists evidence and `run_evidence`, emits `tool_activity` events for the UI.
- UI shows tool activity during runs; checkbox disabled when Eggsearch is unavailable.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| ADR-0002 two-function loop only | Tool definitions and execution match `web_search` / `web_fetch` |
| No fetch without prior search hit URL matching | `url_matches_hit` / focus validation in server |
| Instructions boundary | Owner instructions remain a separate system line; tool payloads are tool-role messages |

## Verification

Loopback proof: Playwright `chat streams durable events...` with `EGGUI_EGGSEARCH_URL` pointing at the fixture MCP (`web/e2e/mock-provider.mjs`). Full e2e suite passes.

Work package C (refusals, stop-during-tool, etc.) is not exhaustively covered by automation; spot-check or extend tests if you need full adversarial coverage.

## Recommendation

**Closed** for the scoped loop, budgets, persistence, and UI activity. Treat optional hardening tests as follow-up if product requires them.


## Post-closure hardening

Integration M003 hardened this path against real Eggsearch 0.4.4 responses: normalized upstream trust frames, removed duplicated tool evidence from the system message, added live capability status and default loopback discovery, fixed the fetch URL allowlist and provider-round cap, and added an actual Playwright model tool-loop test. The earlier statement that the streaming browser test proved the loop was inaccurate; see [M003 closure](003-status.md).
