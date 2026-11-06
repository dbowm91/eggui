# Chat M005 Closure — Modern workspace overhaul

Status: **closed**

Plan: [Chat M005](../../implementation/chat/005-modern-workspace-overhaul.md)

ADR: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)

Baseline: `55ca58ea47411397300fea276dc3e8c222f99829` plus this working tree. No commit was created.

## Implementation summary

- Replaced the 960-line `App.svelte` and global one-off stylesheet with an app shell, hash router, runes state module, and focused layout/chat/connections/settings/UI components.
- Added tokenized light, dark, and system themes with a same-origin bootstrap script. All fonts, icons, and styles are bundled; the existing CSP remains unchanged.
- Added a responsive sidebar/mobile drawer, routed `#/chat`, `#/chat/<id>`, `#/connections`, and `#/settings` views, browser history, a command palette, message search, and a responsive context panel for instructions, sources, and details.
- Replaced the duplicate connection/model selects with one searchable model picker with connection chips, explicit discovery, custom model IDs, favorite indicators, and saved defaults. Favorites/defaults remain editable in Connections.
- Added streaming sanitized Markdown, MathML-only KaTeX output, code copy, source citations, reasoning/tool activity, a sticky composer, attachment chips, context meter, Jump to latest, and scoped run errors with Retry.
- Added toast notifications with correct severity, inline field errors, an offline banner, confirmation dialogs for delete/remove/replace, archive visibility, folder filtering, and conversation actions.
- Moved export/import and search-index maintenance to Settings. Import replace requires a confirmation and keeps the user in Settings while showing completion.
- Added provider presets and a drawer editor, model discovery/favorites/defaults, connection status, and confirmed removal.
- Added an automatic accessibility suite covering the empty workspace, Connections, Settings (light/dark), conversation, model picker, message search, delete confirmation, command palette, connection editor, and mobile drawer.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Readable type and contrast; no text below 12px | Design tokens in `web/src/app.css`; 16px chat prose, 14px controls, 12px metadata; axe color-contrast scans pass in all tested states. |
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
- `plans/closure/chat/005/screenshots/mobile-drawer.png`
- `plans/closure/chat/005/screenshots/rich-desktop.png`
- `plans/closure/chat/005/screenshots/rich-mobile.png`
- `plans/closure/chat/005/screenshots/chat-desktop-long.png`
- `plans/closure/chat/005/screenshots/chat-mobile.png`
- `plans/closure/chat/005/screenshots/error-desktop.png`

## Verification

Executed in this working tree:

```text
npm ci --prefix web
  passed (151 packages)

npm --prefix web run check
  svelte-check: 0 errors, 0 warnings

npm --prefix web run test
  4 files passed, 10 tests passed

npm --prefix web run build
  passed; initial JS 1,058.13 kB (325.38 kB gzip), CSS 67.76 kB (13.07 kB gzip)
  baseline before M005 dependencies: JS 805.13 kB (256.85 kB gzip), CSS 47.05 kB (12.94 kB gzip)
  Vite reports the >500 kB chunk advisory; route-level splitting remains a future optimization

EGGUI_E2E_PORT=4183 npx playwright test
  12 tests passed
  Includes health/static shell, connection and attachment APIs, stream/stop/retry/branches, import/export,
  responsive 320/390/768/1024/1440px checks, zero critical/serious axe findings, and a no-JavaScript shell check.

cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 1 passed; eggui-integrations 13 passed; eggui-server 17 passed; eggui-store 23 passed
```

Playwright used the local mock provider and `EGGUI_E2E_PORT=4183` because port 4173 is occupied in the development environment. The default remains 4173 for CI. CSP error collection in the stream test and axe scans passed with no violations. The browser evidence was generated on macOS; strict cross-platform pixel baselines are not enabled, so the checked-in screenshots are the visual evidence rather than a platform-specific screenshot-diff gate. A screen-reader spot check remains a manual follow-up.

## Documentation

- `README.md`: workspace routes, command palette, themes, Settings, model picker, and test port override.
- `architecture/chat-flow.md`: routed shell, responsive context panel, composer, streaming Markdown/MathML, toasts, accessibility, and CSP-safe theme bootstrap.
- `architecture/supported-features.md`: modern workspace, routes, command palette, themes, feedback, and accessibility rows.
- `architecture/runtime-and-http.md`: same-origin font files, no data-URL fonts, and CSP-safe styling.
- `plans/adrs/ADR-0003-...md`: accepted design-system and primitive decision.
- `web/public/third-party-notices.txt`: runtime/development notices, including the SIL OFL font licenses.

## Known risks

- The initial bundle grew with Bits UI, Lucide, fonts, and the new modules. It remains a locally served, same-origin asset and the build passes, but route-level code splitting is the next measurable optimization.
- Visual screenshot artifacts are checked in, but there is no cross-platform pixel-diff baseline because the CI browser workload is Linux-only and the evidence was generated on macOS. A platform-specific baseline can be added when the CI snapshot storage is defined.
- The model picker deliberately keeps favorite toggles in Connections rather than nesting buttons inside the listbox options; this avoids invalid nested interactive controls while preserving the favorite/default state.
- The e2e suite needs `EGGUI_E2E_PORT` when the developer's 4173 port is occupied. CI keeps the default.

## Recommendation

**Closed.** All functional, security, accessibility, and browser gates executed in this tree passed. The remaining items are documented optimization/manual follow-ups, not missing M005 behavior.
