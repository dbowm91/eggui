# Chat M031 — Visual review remediation and four additional theme palettes

Status: **closed** (2026-12-24; [closure record](../../closure/chat/031-status.md)). No schema, API or export change; changes committed in this branch delivery.
Repository baseline: `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`.
Source research: [Visual review](../../research/2026-12-24-visual-review.md), [bugs.md](../../../bugs.md).
Process: [planning process](../../003-planning-process.md). No new ADR; no schema/API change.

## 1. Objective

Correct the five visual findings from the desktop/mobile review and add four accessible theme palettes so the catalog has more light and cool-tone choices: `paper` (warm light), `mint` (cool light), `blush` (rose light), and `slate` (cool dark). Keep every theme enumeration, boot script, plugin color hint, and browser gate in sync.

Primary class: presentation/usability — layout and affordance corrections plus theme catalog expansion.

## 2. Readiness and dependencies

- **Hard:** none.
- **Interface:** existing CSS custom properties/theme token blocks, `ThemeDefinition`/`ThemeName`/`themeColors`, `theme-boot.js`, plugin bridge color hints, CommandPalette theme commands, Settings General tab. Plans 005/007 later add Settings rows/components using existing card/field classes; M031 must not add layout rules that block them.
- **Operational:** browser verification at 1440×900 and 390×844 on isolated ports; Node 22.23.5; `web/dist` built before any server run.

## 3. Inspected current-state evidence

- 33 screenshots at 1440×900 and 390×844; no horizontal overflow and no visible text below 12 px, but five concrete issues:
  - `.theme-option-copy small` truncates descriptions on phones (`web/src/app.css:5230+`; measured "Brass · terrac…" at 390).
  - Bot numeric fields render full-width (`BotsSettings.svelte`, `BotWakePanel.svelte:175`).
  - `AgentsPage.svelte:195` "View root activity" is a full-width primary-looking button.
  - Empty-chat onboarding (`MessageList.svelte:76-89`, `.chat-onboarding` at `app.css:2290`) sits upper-left instead of centered.
  - `ConnectionCard.svelte:39-41` "Models (N)" uses ghost styling and reads as plain text.
- Current theme surface list: `web/src/lib/theme.svelte.ts` (10 values), `web/src/app.css` token blocks and swatches, `web/public/theme-boot.js`, `web/src/lib/plugin-bridge.ts`, `web/src/lib/components/layout/CommandPalette.svelte`, `web/src/lib/theme.svelte.test.ts`, `web/e2e/themes.spec.ts`; test currently asserts exactly 10 themes/colors.

## 4. Invariants and non-goals

- Preserve the ten existing palettes and their token values; new palettes are additive.
- Every theme must define the full existing token set, have matching `themeColors` meta theme-color and swatch preview, pass existing contrast/accessibility checks (body text ≥ 4.5:1 on its backgrounds, interactive/boundary contrast ≥ 3:1 where existing gates apply), and work with `theme-boot.js` without a flash/default mismatch.
- Keep M030's phone Space editor two-row contract intact; do not change Space head geometry in this plan.
- Do not add dependencies, server theme logic, or generic component rewrites; use existing controls/classes.
- No new ADR/schema/API/export change.

## 5. Expected changes

1. **Theme catalog (+4):**
   - `paper` — warm light, e.g. cream background, off-white surfaces, dark sepia text, brass/brown accent.
   - `mint` — cool light, e.g. airy mint-tinted background, white surfaces, deep green text, sage accent.
   - `blush` — rose light, e.g. soft rose background, warm white surfaces, dark plum-rose text, muted berry accent.
   - `slate` — cool dark, e.g. blue-gray background, slate surfaces, pale cool text, steel-blue accent.
   - Update `ThemeName`, `themes` (labels/descriptions), `themeColors`, `isTheme`, CSS token blocks and swatches in `app.css`, `theme-boot.js` accepted/color mapping, `plugin-bridge.ts` hints, CommandPalette theme list/commands if present, and tests. Add/adjust a unit test proving list/color/CSS coverage for all 14 themes.
2. **Theme card copy on phones:** remove the phone truncation on `.theme-option-copy small` (allow wrapping or a non-truncating layout while keeping the grid tidy) and ensure all 14 descriptions are fully readable at 390 px.
3. **Bot numeric inputs:** bound numeric field widths in `BotsSettings.svelte` and `BotWakePanel.svelte` (compact left-aligned inputs with existing label/help layout, consistent desktop/mobile), without changing settings semantics.
4. **Agents root activity action:** restyle `AgentsPage.svelte:195` as a compact secondary action aligned with the team card; keep its accessible label/href and behavior.
5. **Empty-chat onboarding:** center the onboarding card/message within the chat message area at desktop and mobile while keeping the composer anchored; verify no overflow and no hidden content on small heights.
6. **Connections models affordance:** change `ConnectionCard.svelte:39-41` "Models (N)" to a clear compact secondary button/link control (existing `btn btn--secondary btn--sm` or equivalent) with hover/focus states; keep model-browser behavior and accessible name.
7. **Visual evidence:** add/update a focused Playwright spec (or extend `themes.spec.ts`) checking all 14 themes apply and persist, new palette meta colors/swatch coverage, and the five corrections at 1440×900 and 390×844 (theme descriptions not clipped, bounded numeric inputs, compact agents action, onboarding centered within chat area, models control affordance). Capture after screenshots under `plans/closure/chat/031/screenshots/`.

## 6. Ordered work packages

1. **WP1 — Palette design and all enumeration surfaces.** Add the four themes in TS/CSS/boot/bridge/CommandPalette; update unit tests. Run `npm run check`/`npm run test` for theme tests.
2. **WP2 — CSS/component corrections.** Fix theme description wrapping, bot number inputs, Agents action, onboarding centering, and Connections models control. Keep responsive behavior; inspect measurements at 1440/390.
3. **WP3 — Browser gates and visual evidence.** Update `web/e2e/themes.spec.ts` for 14 themes/colors/persistence; add focused visual assertions and capture desktop/mobile screenshots (all new themes plus corrected surfaces); verify no horizontal overflow and no visible text <12 px. Read screenshots for visual acceptance.
4. **WP4 — Verification and closure.** Run full web gates and focused Chromium specs; write `plans/closure/chat/031-status.md` with requirement-to-evidence matrix and screenshots; update registry/bugs.md.

## 7. Crash, cancel, error, and concurrency semantics

- Theme selection is synchronous local storage + `data-theme` update; invalid/stale stored values fall back to the existing default; boot script still handles `system` and unknown values safely.
- CSS-only layout/affordance changes introduce no async state; onboarding centering must not trap focus or overlap composer/scroll areas.
- Theme controls remain keyboard accessible; new buttons retain buttons/links semantics and focus rings; no auto-play/theme cycling introduced.

## 8. Migration and compatibility

No data migration. Existing stored theme names remain valid; new names are additive and older clients that do not know them fall back safely through `isTheme`/boot script behavior. Plugin bridge theme-color hints remain compatible. Existing CSS token names are unchanged.

## 9. Focused and broad tests

- Unit: `theme.svelte.test.ts` (14 themes, colors, isTheme/fallback), plugin-bridge tests, any CommandPalette theme test, component tests for edited controls if present.
- Browser: `e2e/themes.spec.ts` updated; focused visual spec for the five fixes at 1440×900 and 390×844; existing M030 visual spec must stay green.
- Broad: `npm run check`, `npm run test`, `npm run build`, `npm run asset-budget`; `cargo fmt/clippy/test` if any Rust file is touched (none expected).

## 10. Verification commands

```bash
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
cd web && npm run check && npm run test && npm run build && npm run asset-budget
EGGUI_E2E_PORT=4183 EGGUI_MOCK_PROVIDER_PORT=4184 EGGUI_WIDGET_PORT=4185 EGGUI_FIXTURE_PLUGIN_PORT=4186 EGGUI_E2E_STATE_PATH=./e2e/.auth/state-4183.json npx playwright test --project=chromium e2e/themes.spec.ts e2e/m030-visual-review.spec.ts
# plus the focused M031 visual spec added by WP3
```

## 11. Docs

- `plans/closure/chat/031-status.md`: requirements-to-evidence matrix, measured results, screenshot paths, commands/results.
- `plans/registry.md`: status/closure link.
- `bugs.md`: mark UI-01–UI-05 fixed with evidence.
- No product architecture doc change required (theme list lives in code/tests); if a theme catalog doc exists, update it.

## 12. Acceptance

1. Four new themes (`paper`, `mint`, `blush`, `slate`) are selectable, persist/reapply across reload, have full token sets and meta colors, and appear in every theme listing/swatch surface.
2. All 14 themes pass automated contrast/accessibility checks and render without visual regression at 1440×900 and 390×844.
3. Theme descriptions are fully readable at 390 px (no ellipsis/truncation).
4. Bot numeric inputs are compact/bounded; "View root activity" is a compact secondary action; empty-chat onboarding is centered in the chat area; Connections "Models (N)" reads as a clear secondary control.
5. M030 phone Space layout gates remain green; no horizontal overflow and no visible text <12 px in recaptured screens.
6. Focused Chromium and full web gates pass; after screenshots are saved and inspected; closure record written.

## 13. Stop conditions

- Stop if a new palette fails contrast/accessibility or cannot cover the full token set without changing existing token semantics.
- Stop if adding themes requires changing persisted settings/server APIs or breaks old stored theme names.
- Stop if a visual fix conflicts with M030 phone constraints or causes overflow at 390 px; adjust within existing layout rather than weakening M030.
- Stop if a visual difference cannot be captured/verified in the browser; record it as unverified rather than claiming closure.

## 14. Closure evidence and handoff

Write `plans/closure/chat/031-status.md` with commits, requirements-to-evidence matrix, exact commands/results, screenshot paths (desktop/mobile incl. four new themes), and known limits. Update registry and bugs.md. Handoff: plans 005/007 add Settings General sections using existing card/field classes; M031's CSS corrections should keep those patterns usable on phones.
