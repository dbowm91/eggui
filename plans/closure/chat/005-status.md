# Chat M005 Closure — Modern workspace overhaul

Status: **closed**

Plan: [Chat M005](../../implementation/chat/005-modern-workspace-overhaul.md)

ADR: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)

Baseline: `55ca58ea47411397300fea276dc3e8c222f99829`. M005 was committed as `251b3a4`; the prior post-closure visual refresh was committed as `c792c8e`; the agent-buffer refinement was committed as `2e3e1e3`; the final styling and navigation cleanup follows in the next commit.

## Implementation summary

- Replaced the 960-line `App.svelte` and global one-off stylesheet with an app shell, hash router, runes state module, and focused layout/chat/connections/settings/UI components.
- Added tokenized light, dark, and cyber red/green/blue themes with a same-origin bootstrap script. All fonts, icons, and styles are bundled; the existing CSP remains unchanged.
- Added a responsive sidebar/mobile drawer, routed `#/chat`, `#/chat/<id>`, `#/connections`, and `#/settings` views, browser history, a command palette, message search, and a responsive context panel for instructions, sources, and details.
- Replaced the duplicate connection/model selects with one searchable model picker with connection chips, explicit discovery, custom model IDs, favorite indicators, and saved defaults. Favorites/defaults remain editable in Connections.
- Added streaming sanitized Markdown, MathML-only KaTeX output, code copy, source citations, reasoning/tool activity, a sticky composer, attachment chips, context meter, Jump to latest, and scoped run errors with Retry.
- Added toast notifications with correct severity, inline field errors, an offline banner, confirmation dialogs for delete/remove/replace, archive visibility, folder filtering, and conversation actions.
- Moved export/import and search-index maintenance to Settings. Import replace requires a confirmation and keeps the user in Settings while showing completion.
- Added provider presets and a drawer editor, model discovery/favorites/defaults, connection status, and confirmed removal.
- Added an automatic accessibility suite covering the empty workspace, Connections, Settings across light/dark/cyber palettes, conversation, model picker, message search, delete confirmation, command palette, connection editor, and mobile drawer.

## Post-closure visual refresh (2026-11-06)

- Densified the shell: 48px top bar, 50px chat header, one-row 920px message buffer, 14px message rhythm, and a compact composer that removes the separate metadata row.
- Replaced the warm palette with a glassy cyber system: translucent sidebar/top bar/context panel/composer, a grid and accent glow backdrop (the grid was later removed), and five palettes (Cyber Red, Cyber Green, Cyber Blue, Dark, Light).
- Added the theme-card picker with CSP-safe swatches and preserved the pre-mount bootstrap, including migration from the old `system` preference.
- Added a native reasoning disclosure: live provider thinking opens while streaming, completed thinking remains available with a one-line preview and expandable monospace body.
- Updated the mock provider to emit typed reasoning, added light/cyber theme axe scans, and regenerated the visual evidence. Three new screenshots cover `settings-cyber-red.png`, `settings-light.png`, and `thinking-desktop.png`.

## Workspace and agent-buffer refinement (2026-11-07)

- Removed the persistent desktop top bar. The only remaining bar is a mobile-only menu/brand strip below 1024px, so the chat column uses the full desktop height.
- Removed the workspace welcome card and empty-transcript prompt. A new chat is a blank buffer with the composer; sending the first message creates the conversation.
- Moved Settings and Connections into the round owner profile menu at the bottom of the sidebar, replacing the duplicated footer links and the "Local server connected" row. The profile menu shows connection state without repeating the word "local" elsewhere in the shell.
- Removed the duplicate command-palette/search icon and keyboard hint that did not match the search-dialog action; New chat now owns the primary row and Search chats is the single search entry.
- Replaced numbered citations with compact source-link bubbles containing a cached site favicon and a truncated source title. Each completed response ends with Copy, a read-aloud placeholder, a branch/retry overflow menu, and a Sources control that layers up to three cited-site favicons before the word "Sources".
- Clicking the transcript Sources control opens the sources tab. The old response source list was removed; source cards now show a favicon and domain instead of a raw URL.
- Added `POST /api/v1/messages/{id}/branch` and `Store::branch_message_to_new_conversation`. Branch in new chat copies the selected message chain into a Main branch, preserving instructions, attachments, and web evidence; Retry continues to create a same-conversation regeneration branch.
- Added `/api/v1/favicons` and `/api/v1/images`. The loopback server fetches and caches public favicons and raster images with manual redirect validation, private/special-use address blocking, no system proxy, type sniffing, byte caps, and generated SVG monogram fallbacks. The browser still loads images only from `'self' data:`.
- Markdown images now display through the local image proxy. The fixture provider emits a remote Markdown image and the browser test verifies the proxied/rendered result.
- Removed all left-border rules from blockquotes, streaming responses, toasts, and the context panel; quotes use a rounded surface instead of a vertical accent line.
- Added empty alt text to decorative favicons, preserved visible-text labels on source controls, and extended axe coverage to the live source bubble.
- Regenerated the empty/chat/rich/source/mobile screenshots, added `rich-mobile-actions.png`, and captured the live GitHub favicon/source-bubble state as `live-source-bubble.png`.
- Added a regression test for sending the first message from the blank composer; the route effect now uses `untrack` so it cannot clear the newly created conversation while the send is starting.

Validation for this refresh:

```text
npm --prefix web run check
  svelte-check: 0 errors, 0 warnings

npm --prefix web run test
  5 files passed, 17 tests passed

npm --prefix web run build
  passed; JS 1,070.06 kB (328.73 kB gzip), CSS 83.37 kB (16.12 kB gzip)

EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
  17 tests passed, including blank-composer send, favicon/image proxy safety,
  inline citation bubbles, layered source bubble/tab, branch-to-new-chat,
  table/code/image formatting, web-search default-on, axe scans, and responsive checks

cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 1 passed; eggui-integrations 17 passed; eggui-server 25 passed; eggui-store 26 passed
```

## Final styling pass (2026-11-07)

- Removed the fixed cross/grid backdrop entirely. The shell now uses the palette background plus restrained radial accent glows.
- Retuned the Dark preset to true black with violet and cyan highlight colors; theme metadata and the swatch match.
- Added palette-derived scrollbar track/thumb colors with a themed hover thumb.
- Moved the conversation and response overflow menus to floating Bits UI portal content anchored to their trigger instead of the earlier static absolute positioning.
- Replaced the composer’s linear context meter and KiB label with a circular percentage ring. Its hover/focus tooltip reports estimated context tokens (`/ 230,400 tokens`) and the Details panel uses the same units. Removed the persistent Shift+Enter hint and made Send/Stop fully round.
- Added a `generating` flag to conversation-list responses from active run IDs in the store; sidebar rows now show a themed spinner while generating.

Validation for this pass:

```text
npm --prefix web run check
  svelte-check: 0 errors, 0 warnings

npm --prefix web run test
  5 files passed, 17 tests passed

npm --prefix web run build
  passed; JS 1,094.97 kB (334.09 kB gzip), CSS 84.34 kB (16.28 kB gzip)

EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
  17 tests passed, including trigger-aligned conversation/response menus, context-token tooltip,
  removed shortcut hint, dark true-black/scrollbar assertions, and generating sidebar spinners.

cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 1 passed; eggui-integrations 17 passed; eggui-server 25 passed; eggui-store 27 passed
```

## Navigation and context-panel cleanup (2026-11-07)

- Removed the EGGUI brand block from the desktop sidebar and the mobile top bar. The desktop sidebar now starts directly with New chat; the drawer reserves space for its close control instead.
- Renamed the user-facing folder concept to **Projects** across the sidebar, create/enable filters, conversation assignment, Details, drawer description, and status toasts. API and storage still use `folder` identifiers.
- Hid the **All chats** filter chip until at least one project exists; the Projects header and create action remain available.
- Removed the redundant Instructions/Sources/Details tab buttons from the right context rail. Those controls stay in the chat header; the rail now has a compact Context label and close button.

Validation for this pass:

```text
npm --prefix web run check
  svelte-check: 0 errors, 0 warnings

npm --prefix web run test
  5 files passed, 17 tests passed

npm --prefix web run build
  passed; JS 1,094.17 kB (333.87 kB gzip), CSS 83.32 kB (16.14 kB gzip)

EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
  17 tests passed, including no brand header, Projects/All chats behavior, project assignment,
  and the context rail without duplicate tabs.

cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 1 passed; eggui-integrations 17 passed; eggui-server 25 passed; eggui-store 27 passed
```

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Readable type and AA contrast | Design tokens in `web/src/app.css`; 15px chat prose, 12–14px controls, 11–12px secondary metadata; axe color-contrast scans pass across light, dark, and cyber palettes. |
| Responsive shell with mobile drawer and sticky composer | `bundled workspace...` checks desktop/390px; drawer screenshot and axe scan; `chat-mobile.png`; no horizontal overflow. |
| Routed deep links and browser history | `#/chat/<id>` reload restores the conversation and draft in the stream test; Connections/Settings are hash routes; `router.test.ts`. |
| Accessible conversation and model controls | `model picker`, message-search, delete-confirmation, command-palette, and mobile-drawer axe scans pass with zero critical/serious findings. |
| Clear, correctly severe feedback | Toast store unit tests; stream test exercises provider failure, retry, stop, and error styling. |
| No CSP weakening or inline style/script attributes | The server CSP is unchanged; e2e records zero CSP console violations across dialogs, menus, command palette, model picker, mobile drawer, and MathML math. Font assets are emitted as files (`assetsInlineLimit: 0`) rather than data URLs. |
| Existing run, branch, draft, attachment, search, and provider semantics | Updated stream test covers streaming, stop, reload/replay, edit branches, attachments, vision qualification, web evidence, search, import/export, pin/folder/archive, and retry. |
| Local-first footprint | No remote fonts or runtime Node; `npm run build` embeds the SPA; `third-party-notices.txt` is served from the same origin. |
| Desktop and mobile QA | `responsive widths...` checks 320, 390, 768, 1024, and 1440px plus a 720×450 viewport as a 200%-equivalent width; the composer stays visible and the page does not gain horizontal overflow. The mobile drawer opens and closes at 320px. |

## Screenshots

- `plans/closure/chat/005/screenshots/empty-desktop.png`
- `plans/closure/chat/005/screenshots/empty-mobile.png`
- `plans/closure/chat/005/screenshots/profile-menu-desktop.png`
- `plans/closure/chat/005/screenshots/connections-desktop.png`
- `plans/closure/chat/005/screenshots/connection-editor-desktop.png`
- `plans/closure/chat/005/screenshots/chat-desktop.png`
- `plans/closure/chat/005/screenshots/streaming-desktop.png`
- `plans/closure/chat/005/screenshots/instructions-desktop.png`
- `plans/closure/chat/005/screenshots/sources-desktop.png`
- `plans/closure/chat/005/screenshots/sources-mobile.png`
- `plans/closure/chat/005/screenshots/attachments-desktop.png`
- `plans/closure/chat/005/screenshots/attachments-mobile.png`
- `plans/closure/chat/005/screenshots/command-palette-desktop.png`
- `plans/closure/chat/005/screenshots/settings-desktop.png`
- `plans/closure/chat/005/screenshots/settings-dark.png`
- `plans/closure/chat/005/screenshots/settings-cyber-red.png`
- `plans/closure/chat/005/screenshots/settings-light.png`
- `plans/closure/chat/005/screenshots/mobile-drawer.png`
- `plans/closure/chat/005/screenshots/rich-desktop.png`
- `plans/closure/chat/005/screenshots/rich-mobile.png`
- `plans/closure/chat/005/screenshots/rich-mobile-actions.png`
- `plans/closure/chat/005/screenshots/live-source-bubble.png`
- `plans/closure/chat/005/screenshots/chat-desktop-long.png`
- `plans/closure/chat/005/screenshots/chat-mobile.png`
- `plans/closure/chat/005/screenshots/error-desktop.png`
- `plans/closure/chat/005/screenshots/thinking-desktop.png`

## Verification

Executed in this working tree:

```text
npm ci --prefix web
  passed (151 packages)

npm --prefix web run check
  svelte-check: 0 errors, 0 warnings

npm --prefix web run test
  5 files passed, 17 tests passed

npm --prefix web run build
  passed; initial JS 1,070.06 kB (328.73 kB gzip), CSS 83.37 kB (16.12 kB gzip)
  baseline before M005 dependencies: JS 805.13 kB (256.85 kB gzip), CSS 47.05 kB (12.94 kB gzip)
  Vite reports the >500 kB chunk advisory; route-level splitting remains a future optimization

EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
  17 tests passed
  Includes health/static shell, connection/attachment/remote-asset APIs, stream/stop/retry/branches,
  branch-to-new-chat, rich Markdown/image rendering, import/export, responsive 320/390/768/1024/1440px checks,
  zero critical/serious axe findings, and a no-JavaScript shell check.

cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 1 passed; eggui-integrations 17 passed; eggui-server 25 passed; eggui-store 26 passed
```

Playwright used the local mock provider and `EGGUI_E2E_PORT=4183` because port 4173 is occupied in the development environment. The default remains 4173 for CI. CSP error collection in the stream test and axe scans passed with no violations. The browser evidence was generated on macOS; strict cross-platform pixel baselines are not enabled, so the checked-in screenshots are the visual evidence rather than a platform-specific screenshot-diff gate. A screen-reader spot check remains a manual follow-up.

## Documentation

- `README.md`: workspace routes, command palette, themes, Settings, model picker, and test port override.
- `architecture/chat-flow.md`: routed shell, responsive context panel, composer, streaming Markdown/MathML, toasts, accessibility, and CSP-safe theme bootstrap.
- `architecture/supported-features.md`: modern workspace, routes, command palette, themes, feedback, and accessibility rows.
- `architecture/runtime-and-http.md`: same-origin font files, no data-URL fonts, CSP-safe styling, and the public-host-only favicon/image proxy.
- `architecture/search-integration.md`: favicon/title citation bubbles, the response-ending Sources control, and proxied icon fallbacks.
- `plans/adrs/ADR-0003-...md`: accepted design-system and primitive decision.
- `web/public/third-party-notices.txt`: runtime/development notices, including the SIL OFL font licenses.

## Known risks

- The initial bundle grew with Bits UI, Lucide, fonts, and the new modules. It remains a locally served, same-origin asset and the build passes, but route-level code splitting is the next measurable optimization.
- Visual screenshot artifacts are checked in, but there is no cross-platform pixel-diff baseline because the CI browser workload is Linux-only and the evidence was generated on macOS. A platform-specific baseline can be added when the CI snapshot storage is defined.
- The model picker deliberately keeps favorite toggles in Connections rather than nesting buttons inside the listbox options; this avoids invalid nested interactive controls while preserving the favorite/default state.
- The e2e suite needs `EGGUI_E2E_PORT` when the developer's 4173 port is occupied. CI keeps the default.
- Favicons and Markdown images are fetched by the local server, not the browser. The proxy blocks private, loopback, special-use, and credential-bearing URLs and revalidates redirects, but icon/image availability still depends on outbound network access; failures fall back to local monograms or a missing image.

## Recommendation

**Closed.** All functional, security, accessibility, and browser gates executed in this tree passed. The remaining items are documented optimization/manual follow-ups, not missing M005 behavior.
