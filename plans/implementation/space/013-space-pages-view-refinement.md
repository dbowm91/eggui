# Space M013 - The Pages view at the owner's scale

Status: **closed** (2026-12-11) - no schema, no migration, no export change, no new route and no new tool entry. Presentation only: the Space Pages view stops competing with the document it frames. The toolbar is a toolbar again, the chrome type sits on the app's house scale, and the page list takes the row when no page is open. The same plan corrects the M001 browser gate, which has been red since M010 moved Restore into the row menu, and explains why the original tests missed that defect. Evidence and deviations: [closure record](../../closure/space/013-status.md); the browser gate named in that record passed on 2026-12-11 (46 cases green on Chromium), and the new gate is proven to fail without the correction.

Repository baseline: `f3d2c5c`, schema 71, portable format 13. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decision 6 (the Space surface is the owner's working surface), [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) (the bundle is embedded in the server).

Primary class: presentation (usability of an existing surface).

## 1. Objective

The owner asked, on 2026-12-11: the Pages tab is "horizontally jumbled", there is too much going on, the type is too big, and it should be usable by the end user. The Surface is not a product page: it frames one document and the owner's own pages. So the view is brought back to the app's scale and density:

- The toolbar holds **New page**, **Agent** and **More**. Every page-scoped action (New subpage, Rename, Move, Revisions, Insert file, Export, Archive) lives in the one **More** menu, in the house pattern of the section handle menu. With no page open, the page-scoped controls are not rendered at all instead of being rendered disabled.
- The chrome type sits on the app's house scale (11-14px): the Space heading, the tree, the details column, the empty states and the tree panel heading come down from 15px and 23-30px.
- With no page open the content row is the page list alone. The empty editor canvas and the empty details column no longer stand beside the list.
- The tree and details columns are narrower, so the editor keeps the width at a 1025px window.

## 2. Readiness and dependencies

HARD: none. INTERFACE: the M007 agent pane ladder (1200/1000/640), the page tree row menu (M010) and the page details column are all shipped and unchanged. OPERATIONAL: the Chromium Space gate.

## 3. Inspected current-state evidence

Measured in the owner's running instance at a 1025 by 1363 window on 2026-12-11:

- The application shell leaves 719 pixels of content after the 290-pixel workspace sidebar. The content grid gave 240 to the tree, 222 to the editor and 256 to the details column, so the document itself was the narrowest of the three.
- The toolbar was a wall of nine buttons; with no page open eight of them were disabled but still drawn.
- Type: the Space heading rendered at 23.2px, the empty-state heading at 30px, the tree rows and the details column at 15px, against 11-14px everywhere else in the app (`web/src/app.css`).
- With no page open the row held a 30px "Pages / Select a page or create a new one." empty state beside the list, which was the same information twice.

A second defect sat in the gate rather than the view: M010 (`9310cc7`) gave every tree row a portalled menu with Move up, Move down and Restore, and the M001 browser gate still looked for a **Restore <title>** button on the archived row. The M010 gate ran only `space-page-order.spec.ts`, so the M001 gate was never re-run after the affordance moved, and `web/e2e/space-m001.spec.ts` has been red at every width since `9310cc7`. This plan corrects that locator against the shipped UI instead of restoring a control the owner did not ask for.

## 4. Invariants and non-goals

Invariants: no schema, no route, no tool and no server change; every action that the toolbar offered before is still reachable, in the **More** menu or in the details column; the document body type inside the editor is left alone, because a document is meant to be read; the M007 pane ladder and its breakpoints are untouched, so the closed M007 plan and its six-case gate stay valid; the phone keeps exactly one visible **Archived** control at every width; the page list, the editor and the details column keep their roles and their order.

Non-goals: a redesign of the editor or the preview, a new feature, a change to the tree data model, a change to the details column's contents, and any change to the M007 pane.

## 5. Expected changes

### 5.1 The toolbar (WP A)

`SpacePage.svelte:429-456`: `New page` stays the primary button. `Agent` stays. A Bits UI `DropdownMenu` named **More** (`SpacePage.svelte:435-448`) carries New subpage, Rename, Move, Revisions, Insert file, Export and Archive; the danger item is coloured with `.space-page-menu-danger` (`SpacePage.svelte:719`). The page-chat link stays a plain link in the toolbar, because it navigates and `SpacePage.test.ts` pins it as a link.

### 5.2 The type scale (WP B)

Space heading 1.15rem, eyebrow and refresh summary .7rem, view switch .8rem, tree panel heading .8rem, tree title .82rem, archived badge .68rem, details headings .8rem/.76rem, details lists .74-.75rem, editor empty state 1.05rem/.8rem, editor title 1rem (`SpacePage.svelte:650-719`, `PageTree.svelte:190-202`, `PageDetails.svelte:215-248`, `PageEditor.svelte:767-796`).

### 5.3 The list state (WP C)

`SpacePage.svelte:525` carries `space-content--list` when no page is open; `SpacePage.svelte:714-715` collapses the grid to one column and hides the editor and the details column.

### 5.4 The columns (WP D)

The content grid is `minmax(9rem, 11rem) minmax(0, 1fr) minmax(10rem, 12rem)` (`SpacePage.svelte:662`). The details column is not hidden at a new breakpoint, because Revisions and Insert file surface there.

### 5.5 The archived control (WP E)

The **Archived** checkbox moves into the tree panel heading on the desktop (`SpacePage.svelte:549-552`) and stays in the toolbar on the phone (`SpacePage.svelte:455`, `:716-717`), so exactly one visible copy exists at every width.

### 5.6 The corrected gate (WP F)

`web/e2e/space-m001.spec.ts` restores the archived page through the row menu (`Actions for <title>` then **Restore**), the affordance M010 shipped, and the three Space specs that drove the old flat toolbar now open the **More** menu first (`openPageAction`).

## 6. Tests

Unit: the existing Space unit suite (141 files, 1308 tests) must stay green; `SpacePage.test.ts` still pins the page-chat link. Browser: the Chromium Space suite (`web/e2e/space-*.spec.ts`, 43 tests) must be green, including the M007 pane gate. No new test file is shipped; the temporary capture spec is removed before the commit.

## 7. Acceptance

1. The toolbar shows three controls with a page open and one without.
2. The chrome type is at or below the app's house scale, measured in the running build.
3. With no page open the row holds the page list and nothing else.
4. The editor keeps the widest share of the content row at 1025 pixels.
5. Exactly one visible **Archived** control at 1440 and at 390 pixels.
6. Every action the old toolbar offered is reachable.
7. The Chromium Space suite is green and the M001 gate restores an archived page.

## 8. Stop conditions

A stop if the change needs a schema, a route or a server change; if the document body type has to change; if the M007 pane ladder has to change; if a gate can only be made green by weakening it.
