# Chat Milestone 020 — Ink palettes and an off-white Dark text

Status: **closed** — the four new palettes, the Dark text change, the catalog, boot,
widget-bridge and test updates are in place. Svelte diagnostics, the production build, the
focused theme/bridge suite and the full web unit suite pass; the Chromium theme/accessibility
gate passes across all ten palettes with zero axe violations. No schema, API, event, export or
CSP change was made.

Repository baseline: `6686865` on `feat/reconcile-agent-web-memory-20261122` (2026-12-06). The
branch has no upstream, so nothing was pushed.

Source roadmap: [Chat Experience Roadmap](../../subsystems/chat-roadmap.md)

Applicable ADRs: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)
for the token layer and accessible primitives; [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md)
for the local compiled SPA.

Primary class: polish

## 1. Objective

The owner's request on 2026-12-06: "*work on creating some more themes, using near black matching
the accent color, with accents. also for the dark theme, use a slight off-white text color so it is
less intense.*"

Two deliverables. First, more themes whose base is a near-black that matches the accent hue, so
the accent carries the palette instead of sitting on a neutral grey. Second, the Dark palette's
body text moves from a near-pure white to a slight off-white, because the old value was too
intense to read at length.

The M009 glass family already supplies four tinted near-black palettes, so the new work extends
the catalog rather than replacing it. The new four are an **ink** family: near-black bases whose
hue is the accent's own hue, with the accent and a companion accent-2 carried through the glow,
the selection, the focus ring, the swatch and the widget color hints.

| Theme id / label | Base background | Accent / companion | Base hue -> accent hue |
|---|---|---|---|
| azure / Azure Ink | #060A12 | #5B8DEE / #9A8FD0 | 220 -> 220 |
| scarlet / Scarlet Ink | #140705 | #EE4B2D / #D9A0C0 | 8 -> 9 |
| magenta / Magenta Ink | #160719 | #D95FD0 / #6FB8D8 | 290 -> 304 |
| lime / Lime Ink | #0B1104 | #A8E05F / #D9B45F | 88 -> 86 |

Dark remains the default and keeps its true-black base and violet/cyan accents. Only its text
tokens change.

## 2. Readiness and dependencies

HARD: none.

INTERFACE: ThemeName, ThemeDefinition, themes, defaultTheme, the `eggui.theme` localStorage key,
the synchronous theme-boot.js initializer, the CSS custom properties in app.css, the
data-driven ThemeControl.svelte, and the plugin bridge's MCP Apps light/dark vocabulary.

SOFT: none.

OPERATIONAL: Chromium Playwright is the visual, keyboard and accessibility gate.

## 3. Current implementation evidence

- `web/src/lib/theme.svelte.ts` holds the type union, the label/description catalog, the browser
  theme-color map and the `isTheme` guard. The catalog had six entries and the guard six arms.
- `web/public/theme-boot.js` applies the saved palette before the app mounts and sets the
  browser theme-color meta, so it carries its own copy of the color map.
- `web/src/app.css` defines one `[data-theme='...']` token block per palette, plus the
  swatch rules the Settings selector renders.
- `web/src/lib/plugin-bridge.ts` maps app palettes onto the MCP Apps light/dark vocabulary and
  supplies the sandbox background/text pair as literal hex values.
- The Dark palette's `--text` and `--code-text` were `#f4f4f5`, in both the `:root` block and the
  `[data-theme='dark']` block.

## 4. Invariants and non-goals

- Dark stays the default, keeps its true-black base and its violet/cyan accents, and keeps its
  selection, glass and glow geometry.
- Light is untouched: no color value changes.
- A stored `system` value still resolves from prefers-color-scheme; unknown and removed values still fall
  back to Dark.
- The MCP Apps theme field stays `light` or `dark`; all four new ids resolve to dark.
- Semantic status colors keep their meaning and stay distinguishable from the accent. The four
  accent hues were chosen for that: each is at least 20 degrees in HSL hue from the nearest
  existing accent or status hue, or separated by saturation and lightness.
- No persistence, schema, export, API, provider, CSP or conversation behavior change.
- OUT: a user-configurable color picker, per-palette light counterparts, background images,
  animated themes, and any change to the theme layout or the Settings presentation.

## 5. Scope

IN:

- Four new palettes in the type union, the catalog, the CSS token layer, the swatch rules, the
  boot color map and the widget bridge color hints.
- The Dark body and code text moved to a slight off-white.
- The catalog, boot, bridge and browser gates updated together so no surface keeps a stale list.
- The command palette's theme keywords and the architecture note updated to the real catalog.

OUT:

- Changes to Light, or to Dark's base, accents, selection, glass or glow.
- A schema migration, an ADR, or any change to earlier milestones' records.

## 6. Required production changes

### 6.1 Catalog, boot and the widget bridge

- Extend ThemeName with azure, scarlet, magenta and lime, appended after pine so the existing
  order and the spec's positional references keep their meaning. Add a label and a description to
  each.
- Keep the localStorage key unchanged. Recognize the current ids plus the existing system value.
  Unknown and removed values still resolve to Dark.
- Add the four browser theme-color values to theme-boot.js so the pre-paint meta matches.
- Add the four sandbox background/text pairs to the bridge, using each palette's own `--bg` and
  `--text` values. Update the Dark entry's text to the new off-white.

### 6.2 Palette tokens and backgrounds

- Add one `[data-theme='...']` block per palette with the full token set: background and surface
  levels, borders, text/muted/faint, accent/ink/text/weak, accent-2, focus, selection,
  glass/glass-strong/glass-border, both glows, theme-color, code colors and palette-aware
  shadows. The semantic danger, success and warning tokens are inherited unchanged.
- Reuse the current radial-gradient geometry. The glows carry the accent and the companion at
  16% and 10% alpha.
- Add one swatch rule per palette.

### 6.3 The Dark text

- Change `--text` and `--code-text` from `#f4f4f5` to `#e8e8e4` in both the `:root` block and the
  `[data-theme='dark']` block. `#e8e8e4` is a slight warm off-white, not a grey: it keeps
  17.09:1 against the base and 16.10:1 against the surface.

## 7. Ordered work packages

### WP1 — Fix the palette seeds against the real gates

Compute every candidate against the browser spec's own contrast function before writing any
CSS. Reject an accent whose hue sits too close to a status color or an existing accent, and
recompute the glass-border alpha until the composite clears 3:1 against the surface.

Evidence: the measured minima in the closure record, all above the threshold, and the four
accent hues each at least 20 degrees from the nearest status or accent hue.

### WP2 — Catalog, boot, CSS and bridge

Implement the ids, the label and description entries, the boot map, the CSS token blocks, the
swatches, the bridge colors and the Dark text change in one pass, so no surface keeps a stale
catalog.

Evidence: the Settings selector lists ten themes; each one applies, persists across a reload and
sets its own browser theme color.

### WP3 — Tests

Update the catalog unit test, the bridge color test and the browser theme spec, which pins the
option count, the label list, the swatch tokens, the theme-color meta and the per-palette
contrast.

Evidence: the focused theme/bridge suite and the Chromium gate both pass.

### WP4 — Browser evidence

Collect desktop Settings and chat screenshots for all ten palettes and 390-pixel screenshots
for one existing palette and one new palette, with an axe scan on each surface.

Evidence: the screenshot set under `plans/closure/chat/020/screenshots/` and the recorded axe results.

## 8. Migration and compatibility

No schema change and no data migration. The theme preference is a browser-local key, so a
browser that has never seen the new ids keeps its stored value; a stored value that is not a
current id still resolves to Dark and is rewritten on the next controller initialization.

## 9. Verification

Run, on the final tree:

- `npm --prefix web run check` — Svelte diagnostics.
- `npm --prefix web run test` — the full web unit suite.
- `npm --prefix web run build` — the production bundle.
- `npx playwright test e2e/themes.spec.ts` — the theme, contrast and axe gate on spare ports.
- `npx playwright test e2e/foundation.spec.ts e2e/ui-milestones.spec.ts e2e/plugins.spec.ts` — the
  theme-sensitive browser suites.

The Node 22 toolchain is required: `export PATH=/opt/homebrew/opt/node@22/bin:$PATH`.

## 10. Acceptance

- The Settings selector offers ten themes: Dark, Light, the four M009 glass palettes and the four
  new ink palettes.
- Each new palette's base is a near-black whose hue matches its accent, and its accent and
  accent-2 are visible in the button, borders, focus ring and glow.
- Dark's body and code text render as `#e8e8e4`, measurably softer than the old `#f4f4f5`.
- Every palette meets the browser spec's contrast criteria and produces no serious or critical
  axe violation on the Settings or chat surface.
- No schema, API, event, export or CSP change.

## 11. Stop conditions

Stop if a new palette cannot meet the text, focus and boundary criteria without changing a
shared semantic token; stop if a theme id needs to change a stored preference; stop if the
change needs a schema or an API change.

## 12. Closure evidence and handoff

See [the closure record](../../closure/chat/020-status.md).