# Space M013 - The Pages view at the owner's scale: closure

Status: **closed** (2026-12-11). Recommendation: **closed**.

- Plan: [Space M013 - The Pages view at the owner's scale](../../implementation/space/013-space-pages-view-refinement.md)
- ADR: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decision 6 (the Space surface is the owner's working surface)
- Repository baseline: `f3d2c5c`, schema 71, portable format 13, on `feat/reconcile-agent-web-memory-20261122`.
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

The owner asked on 2026-12-11 that the Pages tab stop being jumbled: too much going on, type too big, not a product page, and usable by the end user. The Space Pages view now reads as one page with a page list beside it. The toolbar holds three controls, the page-scoped actions live in one menu, the chrome sits on the app's 11-16 pixel house scale, the row holds the page list alone when no page is open, and the document keeps the width at a 1025 pixel window.

The same pass corrected two gates that were already broken. The M001 browser gate had been red at every width since M010 (`9310cc7`) moved Restore into the tree row menu, because M010's own gate ran only its own spec and the M001 spec was never re-run. The M003 global-switch gate left the shared global refresh switch on, so its next run started in the wrong state.

## What changed

| Area | Change |
|---|---|
| Toolbar | `SpacePage.svelte:429-456`: `New page`, `Agent` and one `More` menu (New subpage, Rename, Move, Revisions, Insert file, Export, Archive). The page-scoped controls are not rendered at all when no page is open. |
| Page-chat link | `SpacePage.svelte:450-452`: the `Open page chat` link stays a link in the toolbar; `SpacePage.test.ts` pins its role and its href. |
| Type scale | `SpacePage.svelte:650-719`, `PageTree.svelte:190-202`, `PageDetails.svelte:215-248`, `PageEditor.svelte:767-796`: the Space heading 18.4px (was 23.2px), the panel headings 12.8px, the tree rows 13.12px (was 15px), the empty states 13px and 16.8px (was 30px). The document body is not chrome and kept its own size. |
| List state | `SpacePage.svelte:525`, `:714-715`: with no page open the content grid is one column, the empty editor canvas and the empty details column are not drawn, and the toolbar holds one button. |
| Columns | `SpacePage.svelte:662`: `minmax(9rem, 11rem) minmax(0, 1fr) minmax(10rem, 12rem)`. The details column was narrowed rather than hidden, because Revisions and Insert file surface only there. |
| One control per idea | The **Archived** checkbox moved into the tree panel heading on the desktop (`SpacePage.svelte:549-552`) and stays in the toolbar on the phone (`:455`, `:716-717`). The phone's duplicate **Agent** control in the Pages bar was removed; the toolbar carries it at every width. |
| Browser gates | `web/e2e/space-m013.spec.ts` (new) pins the toolbar, the type scale, the list state and the one-control rule. `space-m001.spec.ts` restores through the M010 row menu. `space-m003.spec.ts` sets and restores the global refresh switch. `space-phone-list.spec.ts` asserts the desktop list-only state and the editor's return. `space-agent-pane.spec.ts` drives the toolbar Agent control on the phone. |

## Measured before and after

Measured in the owner's running instance at a 1025 by 1363 window on 2026-12-11, and in the refined build by the same measurements:

| Measurement | Before | After |
|---|---|---|
| Content width at 1025 | 719 | 724 |
| Tree / editor / details at 1025 | 240 / 222 / 256 | 176 / 354 / 192 |
| Toolbar buttons with a page open | 9 | 3 (New page, Agent, More) |
| Toolbar buttons with no page open | 9, eight disabled | 1 |
| Space heading | 23.2px | 18.4px |
| Empty-state heading | 30px | 16.8px |
| Tree row | 15px | 13.12px |
| Details heading | 15px | 12.8px |
| Row with no page open | tree, empty editor, empty details | the page list alone |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
|---|---|---|---|
| 1 | The toolbar shows three controls with a page open and one without. | `Space M013 keeps the toolbar a toolbar and the chrome on the house scale` (`web/e2e/space-m013.spec.ts:34`) counts the toolbar buttons in both states and checks the menu's seven items. | Pass |
| 2 | The chrome type is at or below the app's house scale, measured in the running build. | The same case reads the computed font size of the Space heading, a tree row, the panel heading and the details heading and bounds each at 20px or 14px. The measured values are in the table above. | Pass |
| 3 | With no page open the row holds the page list and nothing else. | `Space M013 shows the page list alone when no page is open` (`space-m013.spec.ts:74`) asserts that the editor and the details column are hidden, that the tree keeps its column, and that both return with a page. | Pass |
| 4 | The editor keeps the widest share of the content row at 1025 pixels. | The measured grid is `176px 354px 192px` at 1025 and `176px 769px 192px` at 1440; the editor was 222 pixels before. | Pass |
| 5 | Exactly one visible **Archived** control and one **Agent** control at 1440 and at 390 pixels, with and without a page open. | `Space M013 shows one Archived control and one Agent control at every width` (`space-m013.spec.ts:94`) counts both controls at 1440, 1025 and 390 pixels in both states. | Pass |
| 6 | Every action the old toolbar offered is reachable. | The seven menu items are the former toolbar's page-scoped actions; the gate names each of them. `space-m001.spec.ts`, `space-m002.spec.ts` and `space-m003.spec.ts` drive New subpage, Move, Insert file, Export, Archive and Revisions through the menu. | Pass |
| 7 | The Chromium Space suite is green and the M001 gate restores an archived page. | 46 tests, 46 passed (see the browser evidence). The M001 gate restores the archived subtree through the row menu at 1440 and at 390 pixels. | Pass |

## Browser evidence

Executed from `web`:

    EGGUI_E2E_CONFIG_DIR=target/e2e-config-m013f EGGUI_E2E_DATA_DIR=target/e2e-data-m013f npx playwright test $(ls e2e/space-*.spec.ts) --reporter=list --output=target/pw-out-m013-final

Result: 46 passed, 0 failed (Chromium). The suite covers the M007 pane gate, the M001 to M004 milestone gates, the page blocks, checklist, order, sections and watches gates, the phone list, phone order, phone pages and reading-order gates, and the new M013 gate.

Only Chromium was run. Firefox and WebKit were NOT run.

The new gate is proven to fail without the correction: with the four refined components reverted to their pre-M013 state (`f3d2c5c`) and the bundle rebuilt, the same spec fails 3 of 4 cases - "the toolbar holds three buttons", "the empty editor is not drawn" and "no Agent control without a page open at 1440px".

Screenshot files:

- `plans/closure/space/013/screenshots/space-m013-page-1440.png`
- `plans/closure/space/013/screenshots/space-m013-page-1025.png`
- `plans/closure/space/013/screenshots/space-m013-page-390.png`
- `plans/closure/space/013/screenshots/space-m013-list-1025.png`

## Commands and results

| Command | Result |
|---|---|
| `cd web && npm run check` | svelte-check: 0 errors and 0 warnings |
| `cd web && npm run test` | 141 files, 1308 tests passed |
| `cd web && npm run build` | exit 0 |
| `cd web && npx playwright test e2e/space-m013.spec.ts` | 4 passed |
| `cd web && npx playwright test $(ls e2e/space-*.spec.ts)` | 46 passed, 0 failed |

No Rust change, so no Rust gate applies: no schema, no migration, no route, no tool and no server change.

## Deviations

1. **The M001 gate locator changed.** M010 gave every tree row a menu with Move up, Move down and Restore, and the M001 gate still looked for a **Restore <title>** button. M010's own gate ran only `space-page-order.spec.ts`, so the M001 gate was never re-run and has been red since `9310cc7`. The gate now restores through the row menu, which is the affordance M010 shipped and that `space-state.test.ts` pins.
2. **The M003 gate now owns the global switch.** It turns the switch on and never turned it off, so the next run started with it on and the first assertion failed. The gate now sets the starting state explicitly and leaves the switch as it found it.
3. **The desktop no-page state changed**, and the Chat M029 gate with it: the empty editor canvas is not drawn when no page is open, so the gate asserts that instead of asserting the editor's presence, and it asserts that the editor returns with a page.
4. **The phone's second Agent control is gone.** M007 put an Agent control in the phone's Pages bar as well as in the toolbar. One control per idea is the point of this pass, so the Pages bar's copy was removed and the M007 gate drives the toolbar control on the phone. The pane still opens as a phone sheet and still gives the focus back.
5. **The gate needs a fresh data directory.** The shared `target/e2e-data` had reached the product's 1000 active-page limit (`PAGE_MAX_ACTIVE`, `crates/eggui-store/src/lib.rs:12594`), so page creation was refused with `page_limit` in the middle of the suite. The gate now runs against its own config and data directories, as the earlier closure records do.

## Known risks and limits

- The document body keeps its own type; only the chrome came down. A page is meant to be read.
- The details column was narrowed, not hidden, because Revisions and Insert file live there.
- The per-page living panels below the fold (Refresh, Sources, Proposals) keep their own type and layout; they were outside this pass.
- The M007 pane ladder and its breakpoints are unchanged, so the closed M007 plan and its six-case gate stay valid.
- Only Chromium was exercised. The tree, the toolbar and the list state are DOM-driven, so the other engines are expected to hold, but they were not run.
- The refinement is presentation only: no behaviour, data or contract changed, so no migration, backup or import impact.

## Handoff

The Space line is closed through M013. The next Space work needs new planning; ADR-0040 authorizes M001-M003, and every later milestone has been planned on its own.
