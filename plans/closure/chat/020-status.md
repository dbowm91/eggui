# Chat M020 — Ink palettes and an off-white Dark text: closure status

Status: **closed**. The four new palettes, the Dark text change and every surface that lists or
resolves a theme are implemented and consistent. Svelte diagnostics, the production build, the
focused theme/bridge suite and the full web unit suite pass. The Chromium theme/accessibility
gate passes across all ten palettes with zero axe violations, and the theme-sensitive browser
suites pass. No schema, API, event, export or CSP change was made.

The owner's instruction on 2026-12-06: "*work on creating some more themes, using near black matching the
accent color, with accents. also for the dark theme, use a slight off-white text color so it is less
intense.*"

Plan: [the M020 plan](../../implementation/chat/020-ink-palettes-and-off-white-dark-text.md).

Implementation commit: `82b555c` (`feat(chat): add four ink palettes and an off-white dark text`), on branch
`feat/reconcile-agent-web-memory-20261122` (base `6686865`). The branch has no upstream, so nothing was pushed.

## What changed

**Four new themes.** The M009 glass family already gave four tinted near-black palettes, so the
new work extends the catalog instead of replacing it. The four additions are an **ink** family:
a near-black base whose hue is the accent's own hue, so the accent carries the palette instead of
sitting on a neutral grey. Each palette carries its accent and a companion accent-2 through the
button, borders, focus ring, selection, ambient glow, swatch and the widget color hints.

| Theme | Base | Base hue -> accent hue | Accent | Companion |
|---|---|---|---|---|
| Azure Ink | #060A12 | 220 -> 220 | #5B8DEE | #9A8FD0 periwinkle |
| Scarlet Ink | #140705 | 8 -> 9 | #EE4B2D | #D9A0C0 copper |
| Magenta Ink | #160719 | 290 -> 304 | #D95FD0 | #6FB8D8 sky |
| Lime Ink | #0B1104 | 88 -> 86 | #A8E05F | #D9B45F gold |

**A softer Dark.** The Dark palette's `--text` and `--code-text` moved from `#f4f4f5` to `#e8e8e4` in
both the `:root` block and the `[data-theme='dark']` block. #e8e8e4 is a slight warm off-white, not a
grey: the point was to take the glare out of long body text while keeping it comfortably legible.
It still measures **17.09:1** against the base and **16.10:1** against the surface. The widget
bridge's Dark color hint was updated to match, so an embedded plugin sees the same text color.

Dark keeps its true-black base, its violet and cyan accents, its selection, glass and glow. Light
is untouched.

## Every surface that lists a theme was updated together

The theme id list is duplicated across six places, and a stale copy would show the owner a
selector that offers a theme the server cannot serve. All were updated in the same pass:

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/theme.svelte.ts` | The ThemeName union, the catalog labels and descriptions, the browser theme-color map and the `isTheme` guard. |
| 2 | `web/src/app.css` | Four `[data-theme='...']` token blocks and four swatch rules; the Dark text tokens. |
| 3 | `web/public/theme-boot.js` | The pre-paint browser theme-color map, so the chrome color matches before the app mounts. |
| 4 | `web/src/lib/plugin-bridge.ts` | The four sandbox background/text pairs for embedded widgets, and the Dark text hint. |
| 5 | `web/src/lib/components/layout/CommandPalette.svelte` | The theme search keywords, which still advertised the long-removed Cyber trio. |
| 6 | `architecture/chat-flow.md` | The appearance paragraph, which still described the Cyber trio as the theme set. |

The new ids are appended **after pine**, so the existing catalog order is unchanged and the
browser spec's positional references keep their meaning.

## Requirements-to-evidence matrix

| Requirement | Evidence | Result |
|---|---|---|
| More themes, near black matching the accent, with accents | The Settings selector offers ten themes. Each new palette's measured base hue matches its accent hue (220/220, 8/9, 290/304, 88/86), and the accent appears in the button, borders, focus ring, selection and glow. | Implemented |
| A slight off-white Dark text | `--text` and `--code-text` are `#e8e8e4` in both the `:root` and `[data-theme='dark']` blocks, measuring 17.09:1 on the base. The built bundle contains the new token and no `#f4f4f5`. | Implemented |
| Every palette stays legible | The Chromium gate's own contrast function was applied to all four new palettes: 0 failures across 16 checks each. | Passed |
| No accessibility regression | 20 axe scans across the ten palettes on the Settings and chat surfaces: 0 violations, 0 serious or critical. | Passed |
| Catalog, boot and widget bridge stay in step | The unit test pins the ten labels and each theme-color; the bridge test pins each sandbox pair and the Dark off-white; the browser spec pins the option count, the label list, the swatch tokens and the meta color. | Passed |
| No schema, API, event or export change | The diff touches web sources, one architecture paragraph and the plan records only. | Passed |

## Contrast results

Computed with the browser spec's own luminance and composite functions, against the same
thresholds the spec enforces. The four new palettes:

| Palette | Text/base | Muted/base | Faint/base | Accent ink/accent | Focus/base | Strong border/surface | Glass border/surface |
|---|---|---|---|---|---|---|---|
| Azure Ink | 16.74:1 | 9.39:1 | 6.59:1 | 6.12:1 | 8.44:1 | 3.54:1 | 3.53:1 |
| Scarlet Ink | 16.54:1 | 9.41:1 | 6.86:1 | 5.35:1 | 7.33:1 | 3.47:1 | 3.52:1 |
| Magenta Ink | 16.42:1 | 8.87:1 | 6.58:1 | 6.02:1 | 8.38:1 | 3.83:1 | 3.52:1 |
| Lime Ink | 16.84:1 | 10.65:1 | 7.81:1 | 12.31:1 | 13.90:1 | 5.20:1 | 6.34:1 |

Thresholds: 4.5:1 for text, muted, faint and the accent label; 3:1 for focus and for the
meaningful boundaries. Every value is above its threshold.

Two seeds were rejected by this measurement rather than shipped. A pure red accent (`#e8433f`) sat only **10 degrees** from the danger rose `#fb7185` in HSL hue, and its glass border
composite measured 2.91:1 against the surface, under the 3:1 boundary criterion. Scarlet was
re-derived as `#ee4b2d` with a 78% glass border, which separates it from the status colors and
clears the boundary at 3.47:1 and 3.52:1.

The accent hues were also checked against every existing accent and status hue. Azure, Magenta
and Lime are at least 20 degrees from the nearest; Scarlet is 21 degrees from danger and 31
from warning, with a saturation and lightness gap as well.

## Screenshot evidence

All files are under `plans/closure/chat/020/screenshots/`.

Desktop (20):

- `dark-settings-desktop.png`, `dark-chat-desktop.png`
- `light-settings-desktop.png`, `light-chat-desktop.png`
- `tidal-settings-desktop.png`, `tidal-chat-desktop.png`
- `plum-settings-desktop.png`, `plum-chat-desktop.png`
- `ember-settings-desktop.png`, `ember-chat-desktop.png`
- `pine-settings-desktop.png`, `pine-chat-desktop.png`
- `azure-settings-desktop.png`, `azure-chat-desktop.png`
- `scarlet-settings-desktop.png`, `scarlet-chat-desktop.png`
- `magenta-settings-desktop.png`, `magenta-chat-desktop.png`
- `lime-settings-desktop.png`, `lime-chat-desktop.png`

Mobile at 390px (6):

- `tidal-settings-mobile-390.png`, `tidal-chat-mobile-390.png`
- `plum-settings-mobile-390.png`, `plum-chat-mobile-390.png`
- `azure-settings-mobile-390.png`, `azure-chat-mobile-390.png`

The M009 evidence in `plans/closure/chat/009/screenshots/` was **not** rewritten. The theme spec's
output directory moved to this milestone's folder, and it now honors `EGGUI_THEME_EVIDENCE_DIR` so a run
can be collected elsewhere.

## Verification commands and outcomes

Passed, all on the final tree:

- `cd /Users/davidbowman/projects/eggui && export PATH=/opt/homebrew/opt/node@22/bin:$PATH && npm --prefix web run check` — svelte-check found 0 errors and 0 warnings.
- `cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH && npx vitest run src/lib/theme.svelte.test.ts src/lib/plugin-bridge.test.ts --pool=forks --maxWorkers=1` — 2 files / 39 tests passed.
- `cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH && npm run test` — 122 files / 1160 tests passed.
- `cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH && npm run build` — production build succeeded.
- `cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-theme020-config EGGUI_E2E_DATA_DIR=target/e2e-theme020-data npx playwright test e2e/themes.spec.ts --reporter=line` — 1 passed (14.0s); 20 axe scans with 0 violations.
- `cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-theme020-config EGGUI_E2E_DATA_DIR=target/e2e-theme020-data npx playwright test e2e/foundation.spec.ts e2e/ui-milestones.spec.ts e2e/plugins.spec.ts --reporter=line` — 50 passed (2.4m).

The gate ran on ports 4283-4286, not on the live server's 4173.

### The live server

Verified against the running application at `http://127.0.0.1:4173/`: the Settings page reports ten theme options
with the expected labels; each of the four new ids applies, persists in `localStorage` across a reload and sets its own
browser theme color; the Dark palette resolves `--text` to `#e8e8e4` and the body color to `rgb(232, 232, 228)`; the
served stylesheet contains the new token and no `#f4f4f5`; and the browser console reported **0** errors.

The live server was restarted during this work and is running again on the clean binary (PID 87860,
port 4173, widget listener on 4174, `/api/v1/healthz` and `/api/v1/pages` both 200). The live database is
intact at schema 66 with 166 conversations and 370 messages.

## Known risks and deviations

1. **The browser gate runs on Chromium only.** No Firefox or WebKit build is installed, so the
   cross-browser claim is not made.
2. **The e2e run rewrote 57 committed screenshots** belonging to closed milestones (M005,
   integration M008/M012 and ui M001-M007), because those suites write into their own closure
   folders on every run. They were restored to their committed bytes; the tree carries no
   unintended image churn.
3. **The Dark palette no longer matches M009's recorded values.** M009's closure record states
   that the Dark and Light color values were preserved unchanged. That was true for M009 and is
   no longer true for Dark's text: the owner asked for the softer off-white in this milestone.
   M009's record is a historical statement about that milestone and was not rewritten; this
   record is the authority for the current Dark text.
4. **Dark and Light still sit below the 3:1 meaningful-boundary criterion** on strong border and
   glass border, as M009's owner decision of 2026-11-19 recorded. The four new palettes meet it,
   and the browser spec applies the boundary checks to them. Nothing was recolored to hide this.

## Recommendation

**closed**. No open condition remains.