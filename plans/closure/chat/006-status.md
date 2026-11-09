# Chat M006 Closure — Sidebar navigation shell

Status: **closed**

Plan: [Chat M006](../../implementation/chat/006-sidebar-navigation-shell.md)

ADR: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)

Baseline: `7c1c858` on `main` (2026-11-09), schema 14, export format 5. Implementation commit: `41deeb3`.

M006 and M007 landed in one implementation commit. M007 replaces the project chips inside the same sidebar and app-state files, so splitting the commit would have produced an intermediate tree that the plans never described. M006's behavior is unchanged by M007: the resize handle, the three collapsible sections, the undated Recents list, and the icon-only row pin are covered by `web/e2e/sidebar.spec.ts`, which runs against the combined tree.

## Implementation summary

- Added `web/src/lib/sidebar-preferences.ts`: width clamp (240/274/420), read/write with try-catch fallbacks, section-state parse with per-key fallback, a CSSOM `applySidebarWidth`, the 8-row visible slice, and the 100-item load cap.
- `web/src/main.ts` applies the stored width before `mount`, so the sidebar never paints at the default width first. The value is a `--sidebar-width` custom property set through CSSOM; the resize path authors no inline style attribute.
- `Sidebar.svelte` gained the focusable `role="separator"` handle: pointer drag with capture and `requestAnimationFrame` coalescing, commit once on release, `Arrow`/`Home`/`End`, Shift for a larger step, double-click reset, and teardown on cancel, lost capture, blur, and destroy. A body-level `sidebar-resizing` class supplies the `col-resize` cursor, selection lock, and a full-viewport shield outside the backdrop-filtered sidebar.
- Added `SidebarSection.svelte`: a full-width toggle button with `aria-expanded`/`aria-controls`, a sibling action slot, a rotating chevron, and a `hidden` body wrapper so collapsed rows leave the tab order.
- Rebuilt the sidebar as Pinned → Projects → Recents, each with persisted open state under `eggui.sidebarSections`. The Pinned section is absent while empty and returns with its remembered state.
- Replaced day grouping with one undated Recents list: the first eight rows, `Show more`/`Show less` with `aria-expanded`, a session-only expansion, automatic reveal plus `scrollIntoView({ block: 'nearest' })` for a selected chat outside the slice, and a muted hint at the 100-conversation cap. `groupConversations`, `ConversationGroup`, `dayBucket`, and the `recentGroups` getter were removed; transcript day dividers are untouched.
- The client now requests `limit=100` from `GET /api/v1/conversations`, using the server's existing clamp. No new request, route, or pagination path.
- Added `AppState.setPinnedFor`: optimistic row update, the existing organization endpoint, list reload, selection untouched, and a rollback that only restores a row that still exists.
- Each chat row gained a labelled icon-only pin beside the ellipsis (`aria-pressed`, accent when pinned, same glyph for both states). Row actions are visible on hover, focus, and selection, and always visible under `(hover: none)` or a coarse pointer, with a 28px hit area.

## Requirements to evidence

| Requirement | Evidence |
| --- | --- |
| 6.1 drag, clamp, keyboard, double-click, persistence, pre-mount apply | `sidebar.spec.ts` drags 274→360, checks the rendered width, `aria-valuenow`, and the stored value; reload keeps 360; stored `9999` opens at 420 and `10` at 240; `Home`/`End`/`ArrowLeft`/`Shift+ArrowLeft` reach 240/420/412/380; double-click returns to 274; `.app-sidebar` has no `style` attribute; the CSS variable is `274px` on `documentElement` |
| 6.1 no inline style, CSP clean | The resize path only calls `style.setProperty` on `documentElement`; the browser test collects every console error and page error and asserts none; `style-src 'self'` is unchanged |
| 6.1 no overflow, hidden handle below 1024px | Widths 320/390/768 assert `scrollWidth <= innerWidth`; at 1024 the sidebar and separator are hidden |
| 6.2 three independent, persisted sections | `sidebar.spec.ts` collapses Projects and Recents, reloads, and both stay collapsed with `eggui.sidebarSections` equal to the expected JSON; keyboard `Enter` re-expands Projects; the create form appears with the name input focused |
| 6.2 Pinned absent when empty, state remembered | The Pinned region has count 0 before the first pin; after pinning it is visible, collapses, survives a reload collapsed, disappears when the chat is unpinned through the API, and returns still collapsed |
| 6.3 undated Recents, 8 rows, show more/less | Ten seeded chats render eight rows with no Today/Yesterday/Previous 7 days/Older text inside the section; `Show more` yields ten rows and `aria-expanded=true`; `Show less` returns to eight |
| 6.3 deep-link reveal | A deep link to the oldest of ten chats expands the list, marks the row `aria-current="page"`, and keeps it visible |
| 6.3 pinned chats leave Recents | Pinning a seeded chat through the API removes it from the Recents list and shows it in the Pinned region after reload |
| 6.3 project filter still applies | `app-state.sidebar.test.ts` asserts `recentConversations` and `pinnedConversations` both honour `selectedFolderId` and exclude archived chats |
| 6.4 row pin without navigation | `sidebar.spec.ts` pins from the row, asserts `aria-pressed=true`, the Pinned region appears, and `page.url()` plus `window.location.hash` are unchanged; the ellipsis menu's `Unpin` still works |
| 6.4 optimistic update and rollback | `app-state.sidebar.test.ts` covers pin success (list reloaded, no selection change), unpin syncing the open conversation, rollback on rejection, and a no-op for a missing row |
| 6.4 touch-visible actions | A 390px touch context opens the drawer, finds the drawer width ≤340px, and asserts computed `opacity: 1` for the row pin and the ellipsis without hover |
| 6.4 mobile drawer unchanged | The drawer keeps `min(88vw, 340px)` and the focus trap; the desktop handle is inside the hidden sidebar |
| Section collapse leaves no focus trap | The toggle is the only header control; collapsing moves focus to it naturally, and the `hidden` body removes its rows from the tab order |

## Screenshots

`plans/closure/chat/006/screenshots/`:

- `sidebar-default.png` — 274px default width.
- `sidebar-widened.png` — 360px after a pointer drag, with the accent handle.
- `sidebar-collapsed.png` — Projects and Recents collapsed.
- `recents-collapsed.png` — eight rows with `Show more`, no date labels.
- `recents-deep-link-expanded.png` — the tenth chat selected and revealed.
- `row-pin.png` — one chat pinned, Pinned section present.
- `touch-row-actions.png` — 390px touch drawer with always-visible row actions.

## Validation

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 11 passed; eggui-integrations 25 passed; eggui-server 229 passed; eggui-store 69 passed
  334 passed, 0 failed. M006 changes no Rust; the count includes the M007 backend tests
  that landed in the same commit.

npm --prefix web run check
  svelte-check: 0 errors, 0 warnings

npm --prefix web run test
  38 files passed, 446 tests passed

npm --prefix web run build
  passed; JS 1,429.92 kB (435.56 kB gzip), CSS 132.71 kB (23.92 kB gzip)

EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
  58 passed, 0 failed, including the five sidebar tests and the five project tests
```

CSP console: the sidebar, resize, section, and pin flows raise no console error or page error; the `sidebar.spec.ts` width test asserts an empty error array across a drag, four reloads, keyboard changes, and double-click.

## What remains untested

- Pointer drag in Safari and Firefox; Chromium is the required browser.
- Real touch drag on a device; the touch test covers row actions and the drawer, not dragging the handle with a finger.
- Multi-tab width synchronisation. Two tabs keep their own in-memory width and the last write wins in `localStorage`.
- The 100-conversation cap hint is not exercised; the browser fixtures seed ten chats. The cap itself is a client request parameter and is asserted in `api.test.ts`.
- Drag over a live cross-origin widget iframe. The body shield is in place, but the browser fixture does not open a widget and a drag at the same time.

## Recommendation

`closed`. The four owner-visible gates — width persistence, section persistence, undated Recents with reveal, and pin without navigation — are covered by the browser suite, and no schema, API, export, event, part, route, provider, or CSP contract changed.

## Superseded by Chat M008 (2026-11-09)

Chat M008 removed the `All chats` chip, the `selectedFolderId` filter, and the project name on the Recents meta line that this record describes, so Recents is always global and every chat row is one line. The resizable width, the three collapsible sections, the undated Recents list with Show more/less, and the icon-only row pin are unchanged. See [Chat M008](008-status.md).
