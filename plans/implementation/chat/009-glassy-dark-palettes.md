# Chat Milestone 009 — Glassy dark palette family

Status: **closed** — the four palettes and planned UI/theme integration are implemented. Svelte diagnostics, production build, Chromium visual/accessibility gates, and focused theme/bridge tests under Node 22.23.5 pass, and the full web unit suite passes in full. The owner resolved the remaining Dark/Light boundary question on 2026-11-19 by scoping the 3:1 meaningful-boundary criterion to the four new palettes and preserving the Dark and Light color values unchanged. No schema, API, provider, export, or CSP change was made.

Repository baseline: 27171ee on main (2026-11-18). The working tree at that point contained the preceding Cyber Red/Green/Blue removal and Dark/Light cleanup, plus unrelated uncommitted work; the implementation preserved those changes. If work starts from the baseline commit without that cleanup, WP1 includes it.

Source roadmap: [Chat Experience Roadmap](../../subsystems/chat-roadmap.md)

Applicable ADRs: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) for accessible UI and design-system constraints; [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) for the local compiled SPA.

Primary class: polish

## 1. Objective

Keep the existing Light and Dark modes, and extend the theme catalog with four restrained dark palettes designed for the current translucent, blurred surfaces and ambient radial-gradient background. The variants should feel like tinted ink and glass, not high-saturation neon skins.

Initial palette seeds (hex values may be adjusted only as needed to meet the contrast gates):

| Theme id / label | Base background | Accent / companion | Ambient background |
|---|---|---|---|
| tidal / Tidal Glass | #071014 | #84B9B1 / #879CCE | Low-opacity teal bloom above-right; slate-blue haze below-left. |
| plum / Plum Mist | #100B12 | #B69BC9 / #C28D9B | Soft plum light above-right; muted rose undertone below-left. |
| ember / Ember Glass | #100D0A | #C7A578 / #C08F83 | Warm brass bloom above-right; dusty terracotta below-left. |
| pine / Pine Glass | #08100D | #8EAF9A / #9F9BCC | Quiet evergreen glow above-right; smoky sage/lilac below-left. |

Dark remains the existing black/violet palette and default; Light remains unchanged. Each new palette reuses the existing two radial-gradient layers and glass treatment. No background image, user-uploaded background, animation, or per-surface theme selector is introduced.

## 2. Readiness and dependencies

HARD: none.

INTERFACE: ThemeName, ThemeDefinition, themes, defaultTheme, the eggui.theme localStorage key, the synchronous theme-boot.js initializer, CSS custom properties in app.css, the data-driven ThemeControl.svelte, and the plugin bridge's MCP Apps light/dark vocabulary.

SOFT: none.

OPERATIONAL: Chromium Playwright is the required visual/keyboard gate. At plan creation, Vitest workers fail before collection with undici/lib/interceptor/decompress.js:78:30 (undefined bind). Re-run the focused and full suites; do not report tests as passing if workers still fail before collecting them.

## 3. Current implementation evidence

- web/src/lib/theme.svelte.ts currently exposes only light and dark; Dark is the default. The controller accepts the legacy system storage value and falls back to Dark for unknown values.
- web/public/theme-boot.js applies the saved theme before app startup and sets the browser theme-color metadata, avoiding a flash of the wrong palette.
- web/src/app.css defines shared semantic tokens, Dark and Light palettes, the existing radial-gradient background, translucent surfaces, blur, border and shadow tokens, and theme swatches. The selector renders swatches from theme ids.
- web/src/lib/plugin-bridge.ts maps app appearances into MCP Apps' standard Light/Dark theme vocabulary and provides sandbox background/text colors.
- The preceding cleanup removes the three Cyber options and CSS blocks. Unknown/stale Cyber preference values resolve to Dark and are persisted as Dark on controller initialization.

## 4. Invariants and non-goals

- The current Dark and Light color values, labels, default behavior and Light appearance do not regress.
- A stored system value continues to resolve from prefers-color-scheme; removed Cyber values continue to fall back to Dark.
- All variants use the same design-token contract, layout, typography, blur, border and shadow behavior. Only palette-dependent tokens and their two background glows vary.
- Normal text meets WCAG AA contrast (4.5:1); large text and meaningful UI boundaries meet the applicable 3:1 criteria. Focus remains visible in every theme. Owner decision, 2026-11-19: the 3:1 meaningful-boundary criterion applies to the four new palettes. The preserved Dark and Light palettes keep their current values and their measured boundary contrast rather than being retro-fitted to meet it.
- Success, warning and danger keep their semantic meaning and remain distinguishable from the chosen accent. Do not turn status colors into palette accents.
- The MCP Apps theme field remains light or dark; a new host protocol or custom widget theme vocabulary is out of scope.
- No persistence/schema/export/API/provider/CSP changes, custom color picker, per-user CSS, background images, light counterparts for each palette, or settings redesign.

## 5. Scope

IN:

- Add the four dark variants in the theme type/catalog and Settings selector, with accessible visible labels, descriptions and distinct swatches.
- Add complete palette token blocks and low-opacity, palette-matched ambient glows in app.css while preserving the existing Dark and Light values.
- Update early theme boot and browser chrome color for every theme.
- Keep plugin widgets legible: each new appearance maps to MCP Apps dark while its sandbox color hint uses that palette's background/text values.
- Add preference, fallback, theme-switching, contrast/accessibility and persistence coverage, plus representative desktop/mobile visual evidence.
- Update the chat roadmap, plan registry and closure record.

OUT:

- Changes to Light, Dark's existing color values, app layout, glass intensity, typography or motion system.
- User-configurable arbitrary colors, imported wallpapers, light/dark pairs per palette, gradient editors, per-component palettes, or palette-specific MCP Apps host contexts.

## 6. Required production changes

### 6.1 Theme catalog and early boot

- Extend ThemeName with tidal, plum, ember, and pine; add labels/descriptions to themes. Keep Dark as the default and preserve the current ordering of Dark and Light before the variants.
- Keep the localStorage key unchanged. Recognize only current ids plus the existing system compatibility value. Unknown/removed values resolve to Dark and are written back during normal controller initialization.
- Keep theme-boot.js pre-paint behavior in sync with the catalog and set a matching theme-color value for each palette.
- Keep ThemeControl.svelte data-driven. Ensure each option has a visible name and useful description; selection and keyboard focus remain apparent without color alone.

### 6.2 Palette tokens and backgrounds

- Add data-theme blocks for tidal, plum, ember, and pine in web/src/app.css.
- Supply every palette-dependent token used by the interface: background and surface levels, borders, text/muted values, accent/ink/text/weak, focus, selection, glass/glass-strong/glass-border, both glows, theme-color, code colors and palette-aware shadows. Keep shared semantic status colors stable unless contrast testing proves a correction is required.
- Reuse the current radial-gradient geometry. Keep the new glows subtle (initial target 8–14% alpha), the background predominantly dark, and glass surfaces translucently tinted rather than saturated.
- Add matching theme-swatch rules. Do not add inline styles or asset files.

### 6.3 Embedded widget colors

- Extend SANDBOX_THEME_COLORS for the four ids using literal background and foreground values from their CSS tokens.
- hostTheme continues to return only light or dark; all four new ids resolve to dark. Unknown ids continue to use the existing neutral dark fallback.

## 7. Ordered work packages

### WP1 — Freeze the appearance contract

Confirm the four ids, labels, seed colors and two-glow direction above. Verify the current cleanup is present; if starting from 27171ee without it, include removal of Cyber options/blocks and the legacy-to-Dark fallback. Capture baseline Dark/Light screenshots for comparison.

Evidence: the theme catalog contains only Dark/Light before palette work; baseline values and current Dark/Light screenshots are recorded.

### WP2 — Catalog, boot and CSS palettes

Implement theme ids, early boot/meta mapping, CSS token blocks, glassy backgrounds and swatches. Keep Dark default and Light/Dark values unchanged.

Evidence: typecheck/build pass; switching each id updates the root dataset, active selector state and browser theme color; reload preserves each selected id.

### WP3 — Widget compatibility and fallback tests

Add plugin-bridge color hints for each variant and tests for Dark/Light, each new theme, unknown ids and stale Cyber ids. Add a browser test that seeds an old Cyber localStorage value before page load and verifies the app lands on and persists Dark.

Evidence: MCP Apps still receive the standard dark host theme for every variant; the sandbox hint matches the chosen variant.

### WP4 — Accessibility and visual QA

Run automated contrast checks and axe on Settings and chat surfaces in all six selectable themes (Dark, Light and four variants). Capture a desktop Settings/chat screenshot per theme plus a 390px mobile check for the darkest and lightest treatments. Verify focus, pressed state, readable muted text, and glass controls over ambient gradients.

Evidence: no serious/critical axe findings; contrast thresholds pass; screenshots show distinct but restrained palettes without changing layout.

### WP5 — Documentation and closure

Update plans/subsystems/chat-roadmap.md, plans/registry.md, this plan's status, and plans/closure/chat/009-status.md with exact commands/results, screenshots, known limits and a requirement-to-evidence matrix. No architecture document or ADR is needed unless implementation expands the widget theme contract or changes persistent/API behavior.

## 8. Failure, cancellation and concurrency semantics

- There is no asynchronous palette work or server state. A theme click applies immediately and writes the existing localStorage key.
- If localStorage is unavailable, the selected palette still applies for the current page; the boot/controller fallback remains Dark.
- An invalid or stale stored id must not leave data-theme unset, reuse a removed CSS selector, or throw; it resolves to Dark.
- Boot-script and controller catalogs must agree. A mismatch is a release blocker because it can cause a flash or a missing theme-color value.
- Palette changes must not mutate app data, interrupt an active run, or reset conversation state.

## 9. Compatibility and migration

- No database migration or server/API contract change.
- Existing eggui.theme storage remains. Current Dark/Light selections and the legacy system value retain their behavior.
- Any old Cyber id falls back to Dark and is replaced in storage after controller initialization; there is no alias that silently preserves a removed appearance.
- MCP Apps continue to see only the standard light/dark value; only their local background/text hint changes for the four new dark variants.

## 10. Required tests

Focused:

- Theme catalog tests: exact ids/labels, Dark default, valid selection, invalid/removed id fallback, system behavior, and matching browser theme-color values.
- Theme boot/browser tests: saved variant on first paint, variant persistence after reload, stale Cyber value fallback and rewrite to Dark, and Light/Dark non-regression.
- Plugin bridge tests: each variant maps to host theme dark and expected sandbox colors; unknown theme remains safe neutral.
- Settings interaction tests: all choices have accessible names, pressed state, keyboard reachability, visible focus and distinct swatches.

Broad:

- Run all web unit tests, Svelte diagnostics, production build, and the Chromium foundation/visual suite.
- Axe/contrast evidence covers Settings and chat in every selectable theme; mobile coverage checks the responsive surface rather than only the Settings swatch.

## 11. Required verification commands

    npm --prefix web run check
    npm --prefix web run test
    npm --prefix web run build
    cd web && EGGUI_E2E_PORT=4177 npx playwright test e2e/foundation.spec.ts --reporter=line
    cd .. && git diff --check

No Rust command is required unless implementation changes the server or protocol; if it does, stop and re-scope rather than silently expanding this UI milestone.

## 12. Documentation updates

- plans/subsystems/chat-roadmap.md: add Chat M009 and keep status synchronized.
- plans/registry.md: list the ready plan and its no-schema scope.
- plans/closure/chat/009-status.md: record implementation commit, per-requirement evidence, test counts, screenshots, the Vitest startup outcome if still blocked, and known limits.
- No user-facing feature/architecture doc unless a current appearance guide is discovered during implementation.

## 13. Acceptance criteria

The Settings theme selector offers exactly Dark, Light, Tidal Glass, Plum Mist, Ember Glass and Pine Glass; Cyber Red/Green/Blue are absent. Dark remains the default and retains its existing appearance. Light retains its existing appearance. Each variant sets a complete token set, distinct glass swatch, matching two-glow background and browser theme color; selection survives reload.

Text, controls, focus and status colors meet the accessibility gates on Settings and chat, and the four new palettes meet the 3:1 meaningful-boundary criterion. Embedded widgets retain the standard Light/Dark host mode and receive safe palette-matched color hints. No schema, API, provider, export, event, CSP, or conversation behavior changes.

## 14. Stop conditions

- An accent cannot pass contrast without becoming neon or materially changing its identity; adjust/review palette values rather than weakening the gate. The new palettes' gates were met by adjusting palette values; the owner's boundary re-scope applies only to the preserved Dark and Light palettes.
- Supporting the variants requires changing MCP Apps' theme vocabulary or a persisted/server contract; stop and write a separate interface/ADR plan.
- The variants require background images, user-uploaded assets, custom color editing, or broad layout/glass redesign; stop and re-scope.
- Dark or Light must change to make the variants work; stop and ask for a separate design decision. **Reached and resolved on 2026-11-19:** the owner decided to preserve the Dark and Light values unchanged and to scope the 3:1 meaningful-boundary criterion to the four new palettes.
- Vitest or Playwright cannot collect/run in the environment; record the blocker and do not claim the milestone is verified.

## 15. Closure evidence required

Create plans/closure/chat/009-status.md with the implementation commit, a requirements-to-evidence matrix for WP1–WP4, desktop screenshots for all six themes, mobile screenshots/checks, axe/contrast results, exact command outputs/counts, storage migration/fallback evidence, plugin-bridge results, and every untested surface or environment blocker. Recommend closed only when all executable gates pass.

## 16. Handoff notes

The theme catalog remains the source of truth for selector choices; theme-boot.js, CSS selectors/swatches and plugin color hints must stay synchronized with it. Keep palette differences in tokens, not scattered component overrides. Keep the current glass blur and layout stable; future light variants or custom backgrounds require separate owner direction.
