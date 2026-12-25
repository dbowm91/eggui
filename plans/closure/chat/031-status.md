# Chat M031 — Visual review remediation and four additional themes: closure record

Status: **closed**, 2026-12-24. No schema, API or export change. Implementation commits: the branch delivery on `feat/auto-20261224-ac618ae5` at baseline `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`; see the registry for the commit hash.

Plan: [031-visual-review-and-themes](../../implementation/chat/031-visual-review-and-themes.md). Roadmap: [chat roadmap](../../subsystems/chat-roadmap.md). Research: [2026-12-24 visual review](../../research/2026-12-24-visual-review.md). Bug register: [bugs.md](../../../bugs.md) (UI-01–UI-05).

## What changed

| Area | Change |
|---|---|
| Four new palettes | Added `paper` (warm light), `mint` (cool light), `blush` (rose light) and `slate` (cool dark) to `web/src/lib/theme.svelte.ts` (`ThemeName`, `themes`, `themeColors`, `isTheme`), `web/src/app.css` token blocks and swatches, `web/public/theme-boot.js` accepted/color mapping, `web/src/lib/plugin-bridge.ts` hints, and `web/src/lib/components/layout/CommandPalette.svelte`. Unit coverage is in `theme.svelte.test.ts` and `plugin-bridge.test.ts`. |
| UI-01 theme copy | Added `white-space: normal` to `.theme-option-copy` in `web/src/app.css` so the description is not clipped by the globally inherited `button { white-space: nowrap; }`; all fourteen descriptions wrap at 390 px. |
| UI-02 bot numbers | Bounded the numeric inputs in `BotsSettings.svelte` and `BotWakePanel.svelte`: daily budget/temporary increase 192×36 px, wake ceiling 140×44 px, left-aligned inside their rows at 1440 and 390. |
| UI-03 Agents action | `AgentsPage.svelte` now renders “View root activity” as `btn btn--secondary btn--sm team-card-action` (124.03×32 px) aligned to the team card; label and href unchanged. |
| UI-04 onboarding | Empty-chat onboarding is centered in the message area via `MessageList.svelte`/`app.css`; measured centers match the content center at 1440×900 (857, 395), 390×844 (195, 392) and 390×600 (195, 270), with the composer visible. |
| UI-05 Connections Models | `ConnectionCard.svelte` uses `btn btn--secondary btn--sm` (91.36×32 px) for “Models (N)” at 1440 and 390; model-browser behavior and accessible name unchanged. |
| Visual gate corrections | `web/e2e/m031-visual-review.spec.ts` now finishes finite CSS animations before axe analysis, so contrast is measured on the settled palette rather than a mid-transition blend (the previous slate failure was a transition artifact, not a palette defect). `themes.spec.ts` and `m030-visual-review.spec.ts` count the mock provider's 72 models. |

## Visual evidence

All screenshots were captured in Chromium at 1440×900 and 390×844 under `plans/closure/chat/031/screenshots/` and visually inspected:

- New themes: `paper`, `mint`, `blush`, `slate` × settings/chat at desktop and phone (16 PNGs), plus the matching palette screenshots under `plans/closure/chat/020/screenshots/`.
- Corrections: `ui01-theme-copy-390.png`, `ui01-theme-copy-lower-390.png`, `ui02-bot-inputs-1440.png`, `ui02-bot-inputs-390.png`, `ui03-agents-action-1440.png`, `ui03-agents-action-390.png`, `ui04-onboarding-1440.png`, `ui04-onboarding-390.png`, `ui05-connections-1440.png`, `ui05-connections-390.png`.
- Measurements: `plans/closure/chat/031/browser-measurements.json` holds all 14 `contrast-*` sets, `themeCopy390` (all 14 entries with `whiteSpace: normal`, `textOverflow: clip`, no clipping), `botNumbers1440/390`, `agentsAction1440/390`, `onboarding1440/390`, `onboardingShort390` and `connectionsModels1440/390`. No measured entry reports document overflow.
- New palette sample contrast ratios (normal text on base/surface, accent button label, focus indicator): paper 13.42/14.90, 6.54, 5.80; mint 14.25/15.95, 6.27, 5.61; blush 14.32/16.25, 7.17, 6.32; slate 15.80/14.04, 7.10, 10.22. Existing ten themes remain in the same file.

## Requirements-to-evidence matrix (plan §12)

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | Four new themes selectable, persist/reapply across reload, full token sets/meta colors, every listing/swatch surface | **Met.** `theme.svelte.test.ts` (14 themes/colors/isTheme), `plugin-bridge.test.ts`, boot script, CommandPalette and CSS tokens; `m031-visual-review.spec.ts` selects each theme, reloads, checks `data-theme`, `meta[name=theme-color]` and `localStorage`; `themes.spec.ts` checks the 14-option catalog and swatches. |
| 2 | All 14 themes pass contrast/accessibility at 1440×900 and 390×844 without visual regression | **Met.** `themes.spec.ts` runs palette contrast, focus and axe gates; `m031-visual-review.spec.ts` records 14 contrast sets, audits new themes on settings and chat at desktop, asserts no overflow/tiny text and runs axe (0 serious/critical findings; final focused log shows 0 violations for every theme/settings/chat). |
| 3 | Theme descriptions fully readable at 390 px (no ellipsis/truncation) | **Met.** UI-01 fix; `m031` copies geometry for all 14 descriptions (`whiteSpace` not `nowrap`, `textOverflow` not `ellipsis`, `scrollWidth <= clientWidth`, `scrollHeight <= clientHeight`); screenshots `ui01-*`. |
| 4 | Bot numbers compact/bounded; root activity compact secondary; onboarding centered; Models clear secondary control | **Met.** UI-02–UI-05 code and browser measurements listed above; `m031` tests at desktop/phone; screenshots `ui02`–`ui05`. |
| 5 | M030 phone Space layout gates remain green; no horizontal overflow or visible text <12 px in recaptured screens | **Met.** `space-m014`, `space-m015` and `space-m016` pass in the 62-test focused run; `m031` `assertNoOverflow` and `assertNoTinyText` pass for the four added themes on settings/chat at desktop and phone; screenshots inspected. |
| 6 | Focused Chromium and full web gates pass; screenshots saved and inspected; closure record written | **Met.** Results below; 25 evidence PNGs + measurements JSON are present; this record is the closure. |

## Verification gates

| Command | Recorded result |
|---|---|
| `npm run check` (in `web`) | pass — svelte-check 0 errors, 0 warnings |
| `npm run test` (in `web`) | pass — 153 files / 1,447 tests |
| `npm run build` (in `web`) | pass — built in 6.88s |
| `npm run asset-budget` (in `web`) | PASS — 19.08 MB total / 2.59 MB JS |
| `npm run check:client-api-types` (in `web`) | pass (exit 0) |
| Focused Chromium suite (includes `themes.spec.ts`, `m030-visual-review.spec.ts`, `m031-visual-review.spec.ts`, `space-m014/15/16`) | **62 passed (2.3m), exit 0** (log `/tmp/eggui-focused-e2e-final.log`) |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --all-targets --locked -- --test-threads=1` | pass — 2,309 passed, 0 failed, 13 ignored (M031 touched no Rust file; run as the shared final gate) |
| Follow-up cross-browser/media E2E (`chromium`, `firefox`, `webkit`; responsive-a11y, m004-lazy-chat, m005-tts, m007-image-generation; Chromium also themes and m031-visual-review) | **34 passed, 2 skipped (1.7m), exit 0** (`/tmp/eggui-followup-e2e.log`); themes and m031-visual-review passed on Chromium; an ad-hoc Firefox run of both also passed |

## Migration and compatibility

No data migration. Existing stored theme names remain valid; the four names are additive and unknown values still fall back through `isTheme`/boot script behavior. CSS token names are unchanged; existing plugin-bridge theme-color hints remain compatible. No server API or settings schema change.

## Known limits and risks

- Closure screenshots and recorded measurements are Chromium evidence. The cross-browser smoke (responsive-a11y, lazy-chat, TTS, image generation) passed on Chromium, Firefox and WebKit. An ad-hoc Firefox run of `themes.spec.ts` and `m031-visual-review.ts` also passed; WebKit runs of those two specs hit macOS headless Tab-to-button focus behavior and Playwright's screenshotter CSP message (test-harness limitations, not product defects), so WebKit theme/visual coverage is not claimed.
- `auditAxe` finishes finite animations before scanning. This is a test-timing correction for the transition blend, not a product palette change; the recorded contrast ratios are settled values.
- Pre-existing modified screenshots elsewhere under `plans/closure/**` were not modified or claimed by M031.
- No commits were made before this delivery; the work is committed with this closure record.

## Recommendation

**closed.** All six acceptance items are met; the four new themes and five corrections are covered by unit, browser, contrast, axe and visual evidence.
