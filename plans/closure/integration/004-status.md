# Integration M004 Closure — Web search on by default

Status: **closed**

Plan: [Integration M004](../../implementation/integration/004-web-search-default-on.md)

ADR: [ADR-0004](../../adrs/ADR-0004-web-search-default-on.md)

Roadmap: [integration roadmap](../../subsystems/integration-roadmap.md)

## Implementation summary

- Model web search is on by default. New conversations insert `model_web_search=1`, and schema 8 enables existing conversations as part of the migration.
- SQLite schema 8 adds `app_settings`; `web_search_enabled` defaults to `1` and persists across restarts.
- `GET/PATCH /api/v1/settings` exposes and updates the global preference.
- A run advertises `web_search`/`web_fetch` only when the global setting is on, the conversation flag is on, and a bounded live Eggsearch capability probe succeeds.
- Settings gained **Tools → Web search in chats**, default on. The composer **Web search** toggle is active by default and remains the per-conversation opt-out. Instructions mirrors it.
- Turning the global switch off hides the composer control, disables the per-chat control with a Settings explanation, and withholds model tools from provider requests. Explicit Sources search remains available.
- The two-function allowlist, framing, URL policy, caps, cancellation, and event contracts are unchanged.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| New chats default on | Store test asserts the created conversation flag; Playwright creates a new chat and finds the active **Web search** control without a click. |
| Existing chats migrate on | Schema-7 test creates a false conversation, opens it under schema 8, and asserts the flag and global setting are on. The live test instance upgraded from schema 7 to 8; all existing conversations became `1`. |
| Global persistence | Store test closes/reopens the database and confirms the disabled setting remains disabled. |
| Global API | `GET/PATCH /api/v1/settings` is exercised by Playwright and live smoke. |
| Global opt-out removes model tools | Playwright disables the setting, sends with the fixture provider, and asserts the final provider request has no `tools` field. |
| Per-chat opt-out remains | The composer toggle persists `model_web_search` through the existing conversation PATCH route and remains visible only while the global setting is on. |
| Unavailable Eggsearch cannot waste a run | Dispatch performs a two-second live capability probe before advertising tools; failure leaves the request tool-free. |
| Default-on live model | With no manual toggle, the real OpenCode Go `muse-spark-1.3-contributor` run emitted two `tool_calls_ready` events, two `tool_activity` events, completed, and cited a stored source. No credential was printed or persisted in evidence. |
| Explicit Sources unaffected | Existing search/fetch/Include e2e coverage remains green. |

## Verification

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 1, eggui-integrations 17, eggui-server 21,
  eggui-store 25 (64 total) — passed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  4 files, 10 tests passed

npm --prefix web run build
  passed; initial JS 1,065.25 kB (327.35 kB gzip),
  CSS 78.89 kB (15.46 kB gzip); existing Vite advisory remains

EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
  15 tests passed
```

Live acceptance used a loopback fixture provider for automated evidence and one owner-requested real OpenCode Go chat-completions run for the final default-on check.

## Screenshots

- `plans/closure/integration/004/screenshots/settings-tools.png`
- `plans/closure/integration/004/screenshots/default-on-chat.png`
- `plans/closure/integration/004/screenshots/live-default-search.png`

## Known limits

- The migration enables historical conversations that previously had the flag off. There was no stored explicit-choice marker to preserve; the global and per-chat opt-outs are the recovery path.
- The global preference is local application state and is not included in conversation exports. Backups include it because they snapshot SQLite.
- Explicit Sources research remains available when model web search is disabled globally.
- MCP `2026-07-28`, arbitrary search backends, and additional tools remain out of scope.

## Recommendation

**Closed.** Web search now behaves as an expected chat tool: on by default, visible in the composer, globally controllable in Settings, and still bounded by the existing Eggsearch trust and budget rules.
