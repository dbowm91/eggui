# Chat Milestone 006 — Sidebar navigation shell

Status: **closed** (2026-11-09) at implementation commit `41deeb3`; see the [closure record](../../closure/chat/006-status.md). No hard dependency; [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) is accepted. Chat M007 depended on this plan and landed in the same commit.

Repository baseline: `7c1c858` on `main` (2026-11-09), schema 14, export format 5. Baseline gates are green: 319 Rust tests, 399 web tests, 48 Playwright tests on Chromium.

Source roadmap: [`plans/subsystems/chat-roadmap.md`](../../subsystems/chat-roadmap.md)

Long-term requirements: [`plans/000-long-term-specification.md`](../../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../../002-long-term-roadmap.md), governance [`plans/003-planning-process.md`](../../003-planning-process.md).

Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) for the compiled local SPA; [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) for the CSP, Bits UI/Lucide, focus, and visual gates. No new ADR is required: this plan adds no schema, API, export, event, part, route, provider-context, or CSP change.

Primary class: polish

Companion plans: Chat M007 (`007-projects-as-first-class-workspaces.md`) is blocked on M006. M007 owns project rows, project identity, project settings, and project instructions. M006 must leave the existing project chip/filter behavior and the `Folder` type unchanged so M007 can replace the chips without undoing M006.

## 1. Objective

Make the left panel behave like a modern chat sidebar without changing any persisted data or server contract. The desktop sidebar must be draggable within a safe range and remember its width; Pinned, Projects, and Recents must be independently collapsible in that order; Recents must be one combined, undated list with a show-more/show-less toggle; and every chat row must expose an icon-only pin beside the existing ellipsis.

The owner-visible test: widen the sidebar until long titles are readable, collapse Projects, reload the page, and find the same width and collapsed state; open a chat whose row was hidden behind “Show more” and find the list reveal it; pin a chat from the row pin without leaving the conversation.

## 2. Readiness and dependencies

HARD: Chat M005 is closed. The baseline gates in section 11 are green. ADR-0003 is accepted.

INTERFACE: the existing `Conversation` and `Folder` types (`web/src/lib/api.ts:18`, `:24`); `PUT /api/v1/conversations/{id}/organization` for pin/unpin; the `activeConversations` filter that applies `selectedFolderId`; the `eggui.*` localStorage namespace and its read/write guards; the `--sidebar-width` token; the mobile drawer at the 1024px breakpoint.

SOFT: none.

OPERATIONAL: Chromium remains the required browser. The plan records what is not tested (Safari/Firefox drag, real touch drag, multi-tab width sync) rather than claiming coverage.

## 3. Current implementation evidence

Inspected at `7c1c858`.

- The desktop sidebar is a fixed flex child: `--sidebar-width: 274px` (`web/src/app.css:22`) and `.app-sidebar { width/ flex-basis: var(--sidebar-width) }` (`:387-389`). There is no resize handle and no width state.
- The sidebar renders New chat, Search, Projects (create button plus filter chips), Pinned (only when non-empty), day-grouped Recents, and an optional Archived section (`web/src/lib/components/layout/SidebarContent.svelte:112-193`). The section order is Projects before Pinned, contrary to the requested order.
- `groupConversations` buckets active, non-pinned conversations into Today / Yesterday / Previous 7 days / Older (`web/src/lib/format.ts:60-73`); the sidebar consumes `app.recentGroups` (`web/src/lib/app-state.svelte.ts:447`).
- The only pin control is a menu item inside the ellipsis (`SidebarContent.svelte:76-82`). `updateOrganization` already supports it (`web/src/lib/api.ts:312`), but `togglePinnedFor` first selects the conversation and navigates to `/chat/<id>` (`app-state.svelte.ts:1387-1393`), which is a navigation side effect a row shortcut must not have.
- The ellipsis is hover/focus-only: `.conversation-menu { opacity: 0 }` with hover, focus-within, and selected reveal (`web/src/app.css:977-985`). Touch users cannot discover it by hover.
- The client requests conversations without a limit (`web/src/lib/api.ts:304`), so the server applies its default of 50 (`crates/eggui-server/src/main.rs:2735-2745`); the store clamps any page to 100 (`crates/eggui-store/src/lib.rs:663-670`). There is no pagination state in the client.
- `AppState` has private `readStorage`/`store`/`removeStorage` helpers with try/catch fallbacks (`app-state.svelte.ts:2673-2683`). Existing keys include `eggui.defaultModel`, `eggui.favoriteModels`, `eggui.draft.<id>`, `eggui.attachments.<id>`, and `eggui.models.<connection-id>`.
- The app is mounted in `web/src/main.ts` with no pre-mount preference application, so a restored width applied only in `onMount` would flash at 274px first.
- The shell is a flex row at `web/src/App.svelte:46`; `.app-shell` has `overflow: hidden`, and `.app-sidebar` uses `backdrop-filter` (`web/src/app.css:378-394`), which creates a containing block for fixed descendants inside the sidebar. A drag shield must not be rendered inside that element.
- The existing browser suite depends on the current labels: `Projects`, `Create project`, `All chats`, `Search chats`, `Show archive`, and the `Pinned conversations` region (`web/e2e/foundation.spec.ts:163`, `:586-608`). M006 must keep those names or update the tests deliberately.
- ADR-0003 forbids inline `style` attributes and inline `<style>` blocks; direct CSSOM property assignment is permitted but must pass the CSP console gate. `style-src 'self'` is enforced by `crates/eggui-server/src/plugins.rs:2253`.

## 4. Invariants that must not regress

- No database migration, HTTP route, response shape, export format, generation event, message part, provider message, or CSP directive changes. The only request change is adding the existing `limit=100` query parameter.
- Existing `eggui.*` keys keep working. New keys are namespaced and never clobber an existing key.
- Pinned chats remain excluded from Recents and visible only in Pinned. Archived chats remain excluded from normal lists. The existing project filter (`selectedFolderId`) still filters both Pinned and Recents.
- A deep link or command-palette jump to a conversation must show that conversation's row; if it is outside the collapsed Recents slice, the list expands automatically.
- The transcript's day dividers are unchanged; only the sidebar loses date grouping.
- The mobile drawer keeps its fixed `min(88vw, 340px)` width and focus trap. The desktop width and handle are invisible below 1024px.
- Every new control is keyboard reachable with a visible focus ring and an accessible name. Icon-only controls have labels; pin state is exposed with `aria-pressed`.
- The sidebar never causes horizontal page overflow at 320, 390, 768, 1024, or 1440px.
- Drag over a cross-origin widget iframe must not lose pointer events or select text.
- The width is clamped on read and on write; a corrupted or out-of-range stored value falls back to the default without an error.

## 5. Scope

IN:

- A desktop resize handle with pointer, keyboard, and double-click-reset behavior; clamped 240–420px; default 274px; persisted width.
- Pre-mount application of the stored width and CSSOM updates during drag.
- A drag shield and body state that keep the drag smooth over iframes.
- Three collapsible sections in the order Pinned, Projects, Recents, with persisted open/closed state.
- A single undated Recents list, first 8 visible, Show more/Show less, auto-expand for the selected chat, and an honest 100-item cap hint.
- An icon-only pin button per chat row, using the existing organization endpoint without selecting or navigating.
- Touch-visible row actions.
- Tests, documentation, screenshots, and closure evidence.

OUT:

- Project rows, project menus, project create/edit/delete, project pin/icon/color/instructions, and project settings (M007).
- Changing the Projects filter chips; M006 keeps them and only moves them inside a collapsible section.
- Conversation-list pagination, server-side project filtering, or a “load more” network path.
- Chat-level icons.
- Manual ordering of pinned items.
- A persisted Recents expansion state; it is session-only in this slice.
- Archived-section redesign, route additions, or URL state for the project filter.
- Any backend, schema, export, event, provider, or CSP change.

## 6. Required production changes

### 6.1 Sidebar width, resize handle, and persistence

- Add `web/src/lib/sidebar-preferences.ts` with pure, testable functions and constants:
  - `SIDEBAR_DEFAULT_WIDTH = 274`, `SIDEBAR_MIN_WIDTH = 240`, `SIDEBAR_MAX_WIDTH = 420`.
  - `clampSidebarWidth(value: number): number`.
  - `readSidebarWidth(storage: Pick<Storage, 'getItem'> | null): number` and `writeSidebarWidth(storage, width)`.
  - `applySidebarWidth(width)` sets `--sidebar-width` on `document.documentElement` through CSSOM (never an inline style attribute).
  - A `sidebarWidth` reactive value or a small controller that `Sidebar.svelte` binds to.
- Call `applySidebarWidth(readSidebarWidth(...))` in `web/src/main.ts` before `mount(...)` so the first paint uses the stored width.
- Add a resize separator inside `.app-sidebar`:
  - `role="separator"`, `aria-orientation="vertical"`, `aria-label="Resize sidebar"`, `aria-valuemin`, `aria-valuemax`, `aria-valuenow`, `aria-valuetext="<n> pixels"`, `tabindex="0"`.
  - A 6–8px hit area on the right edge with a 2px visual line on hover/focus/active; `touch-action: none`; `.app-sidebar { position: relative }`.
  - Pointer down records `startX`/`startWidth`, calls `setPointerCapture`, adds a body-level `sidebar-resizing` class, and updates the width through `requestAnimationFrame`.
  - `pointerup`, `pointercancel`, `lostpointercapture`, window blur, and component destroy all end the drag, remove the class, and release capture.
  - The body class adds `cursor: col-resize`, `user-select: none`, and a fixed full-viewport `::after` shield with a high z-index. The shield is on `body`, not inside the backdrop-filtered sidebar, so it covers widget iframes and app dialogs consistently.
  - Keyboard: ArrowLeft/ArrowRight change by 8px, Shift+Arrow by 32px, Home sets minimum, End sets maximum. Double-click resets to 274px.
  - A drag that starts at the current width and moves past a bound clamps without jitter; releasing does not snap.
- Hide the handle at `max-width: 1024px`; do not change the drawer width.
- Do not persist the width while dragging on every pointer move; write once on pointerup/blur/destroy and on keyboard changes.

Gate: drag from 274 to 360 changes the rendered width and the chat column in the same frame; reload preserves 360; a stored `9999` opens at 420 and a stored `10` at 240; keyboard and double-click work; the resize path authors no inline style attribute and raises no CSP console error.

### 6.2 Collapsible sections

- Add `web/src/lib/components/layout/SidebarSection.svelte`:
  - Props: `id`, `title`, `open`, `ontoggle`, an optional `action` snippet, and the body snippet.
  - Header is a flex row: a full-width toggle button (`aria-expanded`, `aria-controls="<id>-content"`, chevron, title) plus the action snippet as a sibling, never nested inside the toggle.
  - Body wrapper has the matching id and uses the `hidden` attribute when closed, so `aria-controls` always resolves and collapsed rows leave the tab order.
  - The chevron rotates 90 degrees; respect `prefers-reduced-motion` through the existing global rule.
- Persist open state under `eggui.sidebarSections`, a JSON object with boolean `pinned`, `projects`, and `recents` keys. Invalid JSON, missing keys, or non-boolean values fall back to `true`. Write only when a section toggles.
- Replace the current hard-coded sections in `SidebarContent.svelte`:
  - Pinned first (render only when there is at least one pinned chat; remember its open state while hidden).
  - Projects second, containing the existing create-project form, the `All chats` chip, and the existing project chips.
  - Recents third, containing the new undated list.
  - Keep the Archived section and the footer archive toggle after Recents; they are not one of the three collapsible sections.
- Each section gets a stable heading id and `aria-labelledby`; keep the existing accessible region names where tests already use them (`Pinned conversations`, `Archived conversations`).
- If the create-project action is used while Projects is collapsed, expand Projects before showing the form.

Gate: collapse all three, reload, and all three stay collapsed; expand Projects with the keyboard and the create form remains reachable; the Pinned section is absent when empty but returns with its previous state when a chat is pinned.

### 6.3 Undated Recents with Show more/Show less

- Remove `groupConversations`, `ConversationGroup`, and the `recentGroups` getter. Keep `dayBucket` only if it has another caller; otherwise remove it with the grouping tests.
- Add `recentConversations` to `AppState`: `activeConversations.filter(item => !item.pinned)` in the server's existing pinned-then-updated order. `activeConversations` already excludes archived chats and applies `selectedFolderId`.
- Add a pure helper for the visible slice if it improves testing, e.g. `visibleRecents(items, expanded, limit = 8)` returning `expanded ? items : items.slice(0, limit)`.
- In `SidebarContent.svelte`, render one list with no date labels:
  - Default 8 rows.
  - A `Show more` button when `recentConversations.length > 8`, and `Show less` when expanded; expose `aria-expanded` and `aria-controls`.
  - Session-only `expanded` state; it resets to collapsed on reload.
  - When the selected conversation is in `recentConversations` but outside the first 8, set `expanded = true` so the current row is visible. Do not scroll the page; the row can be brought into view with `scrollIntoView({ block: 'nearest' })` inside the sidebar body.
  - When the loaded conversation list reaches the 100-item cap, render a muted hint: “Showing the 100 most recent chats.” This is the documented first-slice cap, not a claim of unbounded history.
- Change `conversations()` in `web/src/lib/api.ts` to request `limit=100` alongside `include_archived`. This uses the existing server query and its 1–100 clamp; it does not add pagination.
- Keep pinned chats out of the list. Keep the project filter behavior: when a project is selected, Recents shows that project's chats only.
- Update the empty state: “No conversations yet.” remains, but do not render it while a project filter has no matches; use a project-specific empty line instead.

Gate: ten conversations render eight rows and a Show more button; Show less returns to eight; a deep link to the ninth row opens with the list expanded; there are no Today/Yesterday labels in the sidebar; the transcript still shows its own day dividers.

### 6.4 Icon-only pin and touch-visible actions

- Add a direct `setPinnedFor(id, pinned)` method to `AppState`:
  - Update the matching `conversations` row optimistically.
  - Call `updateOrganization(id, { pinned })`.
  - On success, reload the conversation list and show “Chat pinned.” or “Chat unpinned.”
  - On failure, restore the previous value, show the existing error toast, and leave the selection/route unchanged.
- Replace the row menu's `togglePinnedFor` call with `setPinnedFor(item.id, !item.pinned)`. Keep the menu item and its text. Keep the chat header's existing `togglePinned()` behavior for the already-selected conversation.
- Add a sibling button before `.conversation-menu` in the row:
  - `aria-label={item.pinned ? 'Unpin chat' : 'Pin chat'}`, `aria-pressed={item.pinned}`, `title` with the same text, and a `Pin` icon.
  - Use the accent color when pinned; do not swap the glyph solely for state (avoids layout shift).
  - Clicking it must not open the conversation. Because it is a sibling, no event propagation workaround is required.
- Make the row action cluster visible on hover, focus-within, and selected as today, and **always visible** under `@media (hover: none)` or a coarse pointer. Give both buttons a consistent 28px hit area; the row remains at least 36px tall.
- Keep the menu separator and ordering. The pin button is a shortcut, not a replacement.
- Do not add a pin to the chat header; the existing header menu already has Pin/Unpin.

Gate: clicking the row pin toggles the section without changing the URL; the menu item still works; the button reports `aria-pressed`; on a touch-emulated viewport the pin and ellipsis are visible without hover.

## 7. Ordered work packages

Each package is independently verifiable and leaves the app shippable.

### Work package A — width and resize

Changes: 6.1 and the pre-mount application in `main.ts`.

Evidence: pointer drag at 1280px, keyboard arrows/Home/End, double-click reset, reload persistence, clamp on corrupt values, drag over an open widget iframe, no horizontal overflow, no CSP console error, no inline style attribute authored by the resize path.

### Work package B — sections

Changes: 6.2 and the reordered sidebar structure.

Evidence: three independent collapse states; reload persistence; keyboard toggle; Projects create form reachable from a collapsed section; Pinned hidden when empty and state restored; mobile drawer unchanged.

### Work package C — Recents

Changes: 6.3, the `limit=100` client parameter, and the removal of date grouping.

Evidence: 8/10 rows, Show more/Show less, deep-link auto-expand, no sidebar date labels, project filter still applies, pinned chats absent, transcript dividers intact, 100-item hint.

### Work package D — pin shortcut and touch actions

Changes: 6.4 and the direct pin method.

Evidence: URL unchanged after pin; optimistic update and rollback; `aria-pressed`; menu item still works; touch visibility; no duplicate row click.

### Work package E — documentation and regression

Changes: documentation in section 12; one new Playwright spec or an extension of the existing foundation spec; screenshots; full gates.

Evidence: the command set in section 11; a manual pass at 1280px and 390px; light and dark; `git diff --check`; a short review of `git diff` to confirm no project/API/schema changes.

## 8. Failure, cancellation, and concurrency semantics

- `localStorage` can throw in restricted contexts. Read falls back to 274px and all sections open; write failures keep the in-memory value for the session and never surface an error.
- A pointer sequence interrupted by `pointercancel`, lost capture, window blur, navigation, or component destroy ends the drag, removes the body class, and leaves the last committed width. A destroyed sidebar cannot leave a stuck resize cursor or shield.
- A drag over a cross-origin iframe is handled by pointer capture plus the body shield. If a browser drops capture, the shield still prevents the iframe from receiving hover/selection, and the next pointerup removes it.
- The width is clamped before CSSOM application; a viewport narrower than 1024px hides the sidebar and the handle, so the stored width cannot squeeze the chat column.
- The 3-second generating-conversation poll can replace `conversations` while the list is expanded or a pin is in flight. `expanded` is independent of the array, a late pin result is applied by id, and a rollback only restores the row if it still exists.
- If a pinned row is removed by a refresh (deleted in another tab), the optimistic update is a no-op; no ghost row is rendered.
- Section collapse does not steal focus. If the focused control is inside a section that becomes hidden, focus moves to that section's toggle button.
- Show more/Show less keeps focus on the toggle. New rows are announced through normal DOM order; no live region is added.
- No new network request, timer, worker, or background task is introduced. Pin uses the existing endpoint.

## 9. Compatibility and migration

- No database migration, schema change, export-format change, event/part change, route addition, provider-context change, or CSP change.
- The only request change is the existing `limit=100` query parameter on `GET /api/v1/conversations`; the server already clamps it to 1–100.
- New localStorage keys: `eggui.sidebarWidth` and `eggui.sidebarSections`. Existing keys are untouched.
- The desktop `--sidebar-width` token is still the default; a stored value overrides it at runtime through CSSOM.
- The mobile drawer, its width, and its focus trap are unchanged.
- The existing e2e labels remain unless a deliberate test update is recorded: `Projects`, `Create project`, `All chats`, `Search chats`, `Show archive`, `Pinned conversations`, `Archived conversations`.
- The first 100 conversations are all that the sidebar can show. This is a known limit, not a regression; pagination is a later plan.

## 10. Required tests

Focused:

- `sidebar-preferences.test.ts`: default, valid read, invalid/NaN/negative/oversized read, clamp boundaries, write, storage exceptions, section-state parse/fallback.
- `format.test.ts`: remove the date-grouping assertions; keep `formatDayDivider` tests; add the visible-recents slice if the helper lands there.
- `api.test.ts`: `conversations()` includes `limit=100` and the expected `include_archived` value.
- App-state coverage for `setPinnedFor`: optimistic pin, success reload, failure rollback, no selection/navigation.
- Component-level checks if the existing test setup supports them: section toggle ARIA, pin `aria-pressed`, show-more `aria-expanded`.

Broad:

- Rust: unchanged suite remains green.
- Web: `svelte-check`, Vitest, production build.
- Playwright: a new `web/e2e/sidebar.spec.ts` (or a clearly scoped extension) covering drag, keyboard, reload persistence, double-click reset, clamp, section collapse/reload, 8/10 recents, deep-link auto-expand, no date labels, pin without navigation, touch-visible actions, mobile drawer, CSP console cleanliness, and no overflow at 320/390/768/1024/1440. Update `foundation.spec.ts` only where the new structure legitimately changes a selector.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
cd web && EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
```

Run a single browser spec with `cd web && EGGUI_E2E_PORT=4177 npx playwright test e2e/sidebar.spec.ts --reporter=line`. Port 4173 is frequently occupied; keep 4177. Rebuild `web/dist` before a live-server check.

## 12. Documentation updates

- `architecture/chat-flow.md`: replace the “projects and date-grouped conversations” sentence with the resizable sidebar, the three collapsible sections, the mixed Pinned section, the undated Recents list with its 8/100 behavior, the row pin shortcut, and the mobile drawer limit.
- `architecture/supported-features.md`: update the local-organization and responsive-navigation rows to name the resizable desktop sidebar, persisted width, collapsible sections, undated Recents, and row pin.
- `plans/subsystems/chat-roadmap.md` and `plans/registry.md` already list M006 at planning time; only update them when the plan closes.
- New closure record only. Do not edit any closed closure record or its screenshots.

## 13. Acceptance criteria

The owner can drag the desktop sidebar from 274px to another width, see long titles reflow, reload, and keep the width; keyboard and double-click provide the same control. Pinned, Projects, and Recents collapse independently and remember their state. Recents is one list with no Today/Yesterday headings, shows eight rows, and reveals the rest with Show more; opening a hidden chat expands it. Each chat row has a labeled pin beside the ellipsis, pinning does not navigate, and both actions are visible on touch. The mobile drawer, project chips, project filter, archived section, transcript dates, and all existing routes behave as before.

No schema, API response shape, export format, event, part, route, provider message, or CSP changes. The Rust suite is unchanged and green; the web and browser gates cover the new behavior.

## 14. Stop conditions

- The width cannot be applied without an inline `style` attribute or a CSP change; stop and record the limitation rather than weakening `style-src`.
- A drag over a widget iframe cannot be made reliable with pointer capture plus a body shield; stop and record the browser limit instead of disabling widget interaction.
- A 240px minimum makes a row action or the composer unusable at 1024px, or the 420px maximum causes horizontal overflow; narrow the range or stop.
- Undated Recents with the first 100 conversations cannot honor the selected chat without selecting/navigating on render; stop and add explicit deep-link behavior rather than a hidden selection.
- The pin shortcut cannot avoid navigation with the existing endpoint; stop and add a store/API change only as a separate plan, not inside M006.
- Any package requires pagination, a server route, a schema change, or a project-data change; stop and leave it to M007 or a later plan.
- The only way to keep existing e2e labels is to preserve misleading UI; update the tests deliberately and record the change.

## 15. Closure evidence required

`plans/closure/chat/006-status.md` with: the exact implementation commit; a requirements-to-evidence matrix for 6.1–6.4; desktop screenshots at default, widened, and collapsed states; a narrow/mobile drawer screenshot; a touch-action screenshot; the full command set and counts; CSP console results; and a list of what remains untested (Safari/Firefox drag, real touch drag, multi-tab width sync, more than 100 conversations). Recommendation `closed` requires the width persistence, section persistence, Recents, and pin gates.

## 16. Handoff notes

Land M006 before M007. The two plans touch `SidebarContent.svelte`, `app.css`, and `AppState`, so a parallel implementation will conflict. Keep the project chips, `Folder` type, and folder API untouched; M007 replaces the chips with rows and adds project identity. If the owner wants only the resize behavior immediately, package A is independently shippable and does not depend on B–E.

The most likely regressions are a width flash before mount, a drag that sticks over an iframe, a hidden selected chat, and a pin that navigates. Test those four before the visual polish.
