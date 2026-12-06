# Chat M009 — Glassy dark palette family: closure status

Status: **closed**. The focused M009 unit tests pass under Node 22.23.5 and the full web suite is green: the unrelated Bots settings failure was a test-isolation defect in `bot-model-editor.test.ts`, where the unmocked MCP-capabilities mount request added a second alert, and it is now fixed. On 2026-11-19 the owner resolved the last condition by scoping the 3:1 meaningful-boundary criterion to the four new palettes and preserving the Dark and Light color values unchanged.

Implementation commit: `e06d697` (`feat(chat): add the glassy dark palette family`). The palette family, its tests, the Chromium gate and this closure record were committed together; the unrelated pre-existing work in the tree was preserved in its own commits.
Dated note, 2026-12-06: the Dark palette's `--text` and `--code-text` later changed from `#f4f4f5` to the
slight off-white `#e8e8e4` under [Chat M020](020-status.md). The values recorded here were correct
for this milestone; see M020 for the current Dark text.

## Outcome

Added Tidal Glass, Plum Mist, Ember Glass and Pine Glass to the theme catalog and Settings selector, synchronized early theme boot and browser theme-color values, added palette-specific CSS tokens/backgrounds/swatches, and supplied matching MCP widget color hints while retaining the MCP Apps `light/dark` host-theme contract. Dark remains default; existing Dark and Light palette values were preserved. The owner decided on 2026-11-19 that the 3:1 meaningful-boundary criterion applies to the four new palettes, which meet it, and that the preserved Dark and Light palettes keep their current values and their measured boundary contrast. No schema, API, provider, export, event, CSP or conversation behavior change was made.

## Requirements-to-evidence matrix

| Work package / requirement | Evidence | Result |
|---|---|---|
| WP1 — Preserve the appearance contract | Six selectable themes and the retained Dark/Light definitions were exercised in the M009 Chromium gate. Dark remains the default; the four requested ids and labels are present. | Implemented |
| WP2 — Catalog, boot, CSS and persistence | `e2e/themes.spec.ts` passed its all-six-theme gate, including early theme/persistence checks, browser theme colors, 390px overflow and focus checks. Svelte diagnostics and production build passed. | Passed |
| WP3 — Widget compatibility and fallback coverage | Bridge color hints and theme preference/bridge unit tests were added. The focused theme/bridge suite passed under Node 22.23.5 (2 files / 39 tests). The full suite collected 85 files / 952 tests with every file and test passing; the earlier unrelated Bots settings failure was a test-isolation defect and is fixed. | Passed |
| WP4 — Visual and accessibility QA | Twelve desktop Settings/chat screenshots and four 390px mobile screenshots are present. The Chromium gate ran 12 axe scans with zero violations. The four new palettes meet the recorded contrast minima below. Preserved Dark/Light strong-border and glass-border contrast is below 3:1; the owner scoped the 3:1 meaningful-boundary criterion to the four new palettes on 2026-11-19 and kept the Dark/Light values unchanged, and that is the scope the Chromium gate encodes. | Passed |

### Contrast results

Across the four new palettes, recorded minima were 17.52:1 for text/base, 10.99:1 for focus/base, 4.06:1 for strong-border/surface, and 3.40:1 for glass-border/surface. These exceed the respective 4.5:1 text and 3:1 focus/boundary thresholds. Preserved Dark and Light strong-border and glass-border contrast against their surfaces is below 3:1. No Dark/Light colors were changed to conceal that result. The owner decided on 2026-11-19 that the 3:1 meaningful-boundary criterion applies to the four new palettes and that the preserved Dark and Light palettes keep their current values and their measured boundary contrast. `web/e2e/themes.spec.ts` encodes that scope: it checks strong-border and glass-boundary contrast for the four new palettes, and applies the text, focus and status criteria to all six themes.

### Screenshot evidence

All files are under `plans/closure/chat/009/screenshots/`.

Desktop (12):
- `dark-settings-desktop.png`, `dark-chat-desktop.png`
- `light-settings-desktop.png`, `light-chat-desktop.png`
- `tidal-settings-desktop.png`, `tidal-chat-desktop.png`
- `plum-settings-desktop.png`, `plum-chat-desktop.png`
- `ember-settings-desktop.png`, `ember-chat-desktop.png`
- `pine-settings-desktop.png`, `pine-chat-desktop.png`

Mobile at 390px (4):
- `tidal-settings-mobile-390.png`, `tidal-chat-mobile-390.png`
- `plum-settings-mobile-390.png`, `plum-chat-mobile-390.png`

## Verification commands and outcomes

Passed:

- `cd '/Users/davidbowman/projects/eggui' && PATH=/opt/homebrew/bin:$PATH npm --prefix web run check` — Svelte check passed with 0 errors and 0 warnings.
- `cd '/Users/davidbowman/projects/eggui' && PATH=/opt/homebrew/bin:$PATH npm --prefix web run build` — production build passed (with existing Rollup annotation and chunk-size warnings).
- `cd '/Users/davidbowman/projects/eggui/web' && PATH=/opt/homebrew/bin:$PATH EGGUI_E2E_PORT=42125 EGGUI_E2E_CONFIG_DIR=target/e2e-m009-final3-config EGGUI_E2E_DATA_DIR=target/e2e-m009-final3-data npx playwright test e2e/themes.spec.ts --reporter=line` — M009 Chromium theme/accessibility gate passed across six themes; 12 axe scans had zero violations.
- `cd '/Users/davidbowman/projects/eggui/web' && PATH=/opt/homebrew/bin:$PATH EGGUI_E2E_PORT=4178 EGGUI_E2E_CONFIG_DIR=target/e2e-m009-config EGGUI_E2E_DATA_DIR=target/e2e-m009-data npx playwright test e2e/foundation.spec.ts --reporter=line` — isolated Chromium foundation suite passed 30/30 tests.

### Unit-test runtime and results

The default Homebrew Node was v20.20.2; installed Undici 8.12.4 requires Node >=22.19 and accesses `zlib.createZstdDecompress`, which is absent in Node 20. The initial Node 20 Vitest runs therefore failed during startup. No project dependency or lockfile was changed.

- Focused: `cd '/Users/davidbowman/projects/eggui/web' && PATH=/opt/homebrew/bin:$PATH npm exec --yes --package=node@22 -- node node_modules/vitest/vitest.mjs run src/lib/theme.svelte.test.ts src/lib/plugin-bridge.test.ts --pool=forks --maxWorkers=1` — passed, 2 files / 39 tests. The isolated runtime was Node 22.23.5.
- Full suite: `cd '/Users/davidbowman/projects/eggui/web' && PATH=/opt/homebrew/bin:$PATH npm exec --yes --package=node@22 -- node node_modules/vitest/vitest.mjs run src --pool=forks --maxWorkers=2` — 85 files / 952 tests, all passing. The earlier failure in `src/lib/components/bots/bot-model-editor.test.ts` was a test-isolation defect: it found two alerts because the Bots MCP-capabilities mount request failed to parse the relative URL `/api/v1/bots/b1/mcp-capabilities`. The test now mocks that request, so the broad unit-suite gate is green.

### Local manual-test server

Rebuilt the web assets and confirmed the existing EggUI server at `http://127.0.0.1:4275/` returns HTTP 200. Its served `index.html` matches the rebuilt `web/dist/index.html`, so it is ready for manual testing; no restart was needed. The Vite listener on port 5173 belongs to a different project and was not touched.

## Remaining closure conditions

All conditions are resolved.
1. **Resolved.** The unrelated Bots settings test failure was fixed: `bot-model-editor.test.ts` now mocks the MCP-capabilities mount request that was adding a second alert. The full web unit suite passes in full (85 files / 952 tests), and the focused M009 tests pass under Node 22.23.5.
2. **Resolved by owner decision, 2026-11-19.** The plan's 3:1 meaningful-boundary requirement is scoped to the four new palettes; the preserved Dark and Light values are unchanged. The implementation plan, this record, the roadmap and the registry all carry that scope.
3. **Done.** The applicable gates were rerun after the fix — the Chromium theme/accessibility gate (12 axe scans, zero violations) and the focused theme/bridge suite (2 files / 39 tests) — and this record, the roadmap and the registry are updated.

Whitespace check after the documentation edits: `git diff --check` passed for tracked changes; no-index checks on the new plan and closure record emitted no whitespace diagnostics.

No commit was created.
