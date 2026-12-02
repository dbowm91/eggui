# ADR-0004 — Web search on by default with global opt-out

Status: accepted (2026-11-07). This supersedes ADR-0002's "conversation flag defaults off" clause. It does not widen the two-function allowlist, URL policy, budgets, or trust boundary. One clause is superseded in the composer by [Chat M017](../implementation/chat/017-chat-workspace-density-and-token-dial.md) on 2026-12-02 — see the annotation on the composer toggle below. The rest of this ADR is unchanged.

Related: `plans/000-long-term-specification.md`, ADR-0001, ADR-0002, Integration M004.

## Context

Integration M002 made model web search a per-conversation opt-in. In practice that made a common tool effectively invisible: a live model conversation with `model_web_search=false` received no `tools` field and correctly told the owner it had no web search. The composer now exposes a web-search control, but a default-off tool still fails the expectation that ordinary chats can look things up.

Eggsearch is locally available, deterministic, and bounded. Ordinary chat remains useful when it is absent. A global preference is needed so an owner can withdraw the tool everywhere without editing every conversation.

## Decision

- New conversations have `model_web_search=1`. The schema migration also enables the flag on existing conversations that predate this decision.
- A persisted `app_settings.web_search_enabled` value defaults to `1` and acts as the master switch for model web search.
- A run advertises `web_search` and `web_fetch` only when all of these are true: the global setting is on, the conversation flag is on, and a live Eggsearch capability probe succeeds.
- Settings exposes **Tools → Web search in chats** with the master switch. The composer exposes a per-conversation **Web search** toggle; the Instructions panel mirrors it.
  - *(Superseded in the composer by Chat M017, 2026-12-02: the composer no longer carries the per-conversation toggle, because web search is on by default and the icon carried little value. The master switch, the Instructions-panel checkbox, the `model_web_search=1` default and the run's tool-advertisement rule are unchanged.)*
- Turning the global setting off withdraws model tools from every chat. The explicit Sources search, fetch, and Include panel is unaffected because it remains a deliberate owner action.
- The two-function allowlist, result/snapshot caps, exact fetch-URL allowlist, four-request cap, untrusted-content framing, cancellation, and persistence semantics remain unchanged.
- A failed or unavailable Eggsearch probe silently omits tools for that run; chat still sends. No provider retry is attempted without tools after a provider rejects the tool schema.

## Alternatives

1. Keep default off and rely on the visible composer toggle. Rejected: the owner expects web search to be a normal built-in capability.
2. Force web search on with no global switch. Rejected: owners need a privacy/network opt-out.
3. Store the preference only in browser localStorage. Rejected: the server makes the tool-advertisement decision and must enforce the preference consistently across browsers and API clients.
4. Enable tools when Eggsearch is merely configured but unreachable. Rejected: the model would waste rounds on guaranteed tool errors.

## Consequences

Positive: web search behaves like an expected chat capability; opt-out is immediate and global; per-chat opt-out remains available; unreachable Eggsearch does not degrade chat.

Negative: a schema migration enables web search on historical conversations that had no explicit preference. With the global master switch and per-chat toggle, the owner can disable it. Every opted-in run performs a bounded local capability probe before advertising tools.

## Compatibility

SQLite schema moves from 7 to 8 with a new `app_settings` table and an update of existing conversation flags. Exports still carry the per-conversation flag. The global setting is local application state and is not exported. Generation event, provider, citation, and URL contracts do not change.
