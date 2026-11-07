# Integration Milestone 004 — Web search on by default

Status: **closed** — see [closure record](../../closure/integration/004-status.md)

Source roadmap: `plans/subsystems/integration-roadmap.md`

ADR: `plans/adrs/ADR-0004-web-search-default-on.md`

Predecessors: Integration M001–M003, Provider M003, Chat M004.

## 1. Objective

Make Eggsearch model web search an expected, always-on chat capability. New and existing conversations default to the per-conversation flag on. A persisted global switch in Settings → Tools can withdraw model web search from every chat, while the composer and Instructions controls remain available for per-conversation opt-out.

## 2. Required changes

- SQLite schema 8 adds `app_settings` with `web_search_enabled=1` and sets existing conversation `model_web_search=1`.
- New conversations insert `model_web_search=1` and return it as true.
- `GET/PATCH /api/v1/settings` exposes and persists the global setting.
- A run advertises tools only when the global setting is on, the conversation flag is on, and a bounded live Eggsearch capability probe succeeds.
- Settings gains a **Tools → Web search in chats** master switch, default on.
- The composer **Web search** control is active by default and remains the per-conversation opt-out. Instructions mirrors it.
- When the global setting is off, the composer control is hidden and the Instructions control is disabled with a link to Settings. Explicit Sources search remains available.
- Existing two-function allowlist, caps, trust framing, URL policy, cancellation, and event contracts are unchanged.

## 3. Tests and acceptance

- Store test: default setting on, setting persists across reopen, new conversations default on.
- Migration smoke: a schema-7 database upgrades, existing conversations become on, `app_settings` is present.
- API/Playwright: new chat shows active Web search by default; Settings toggle off hides per-chat controls; a model run omits `tools`; restoring the setting makes new chats active again.
- Existing tool-loop, explicit search, and unavailable/retry tests stay green.
- Full fmt, clippy, Rust, web check/unit, build, and Playwright gates.

## 4. Out of scope

Additional tools, generic MCP, arbitrary search backends, export of the global preference, and changing the explicit Sources workflow.

## 5. Closure evidence

`plans/closure/integration/004-status.md` with schema/API, store, backend tool omission, UI screenshots, and full command results.
