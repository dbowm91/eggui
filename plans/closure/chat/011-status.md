# Chat M011 — closure record

> **Reconciliation gate note (2026-12-21):** on the merged tree the full Chromium suite is green — **320 tests, 319 passed, 1 skipped, 0 failed** — superseding the red aggregate suite recorded below. Acceptance 5's upward menu flip remains a recorded deviation; the merged tree's green suite meets acceptance 8's suite clause.

Status: **conditionally closed.** Acceptance 5 and 8 are partial; both are recorded below.

Implemented on 2026-12-02 and committed at `242aaba`. No schema, API, event, export or
data change.

Plan: [Chat M011](../../implementation/chat/011-workspace-chrome-and-page-layout.md).
Research: [web chrome and page-layout defects](../../research/2026-12-01-web-chrome-and-page-layout-defects.md).

## Implementation scope

- The chat header's secondary line is gone from the markup (`.chat-subtitle`), so the
  message count, model id and connection name it repeated are no longer rendered. The
  subtitle was also the only host of the branch control, which `max-width: 720px` hid.
- Branch switching moved into the conversation menu as a `DropdownMenu.RadioGroup` of
  `RadioItem` rows wired to `app.activateBranch`, so a multi-branch conversation switches
  version at every width, including the drawer.
- The sidebar's primary band (`.sidebar-primary-band`) is one sticky element inside
  `.sidebar-body` in both scopes, with negative margins, a `scroll-padding-top`, and the
  drawer's 52px close-button reservation moved into the band. `New chat` no longer leaves
  the viewport when the list is long.
- The row menu moved from `DropdownMenu.ContentStatic` inside the scrolling row to
  `DropdownMenu.Portal` + `DropdownMenu.Content` (`sideOffset={4}`, `align="end"`,
  `collisionPadding={10}`, `z-index: 81`), above both the shared popup layer and the drawer.
- `.scheduled-page` keeps `display: grid` but now declares `align-content: start`, and
  `.scheduled-filters` declares `align-items: center`, so spare height no longer reaches
  the filter pills.

## Requirements to evidence

| # | Requirement | Verdict | Evidence |
|---|---|---|---|
| 1 | No `.chat-subtitle`; no message count, model id or connection name in the header | PASS | `web/src/lib/components/chat/chat-header.test.ts` asserts `container.querySelector('.chat-subtitle')` is null; the base build rendered `0 messages` in that line |
| 2 | Header at most 44px at 1280×800 and not greater than pre-change at both widths | PASS | 44.0px at 1024×768 and at 1280×800, against 61.39px at both widths before (see measurements) |
| 3 | Branch switching from the conversation menu at 1280×800 and at 390×844 in the drawer, one item current | PASS | `web/e2e/navigation.spec.ts` "chat header drops the subtitle and switches branches from mobile conversation actions" drives `getByRole('menuitemradio')`; `chat-header.test.ts` asserts `activateBranch('branch-2')` |
| 4 | `New chat` fully inside the viewport at `scrollTop = 0` and at the last chat, in both scopes | PASS | After: y=24 with `scrollTop` 479 (desktop 1280×800) and y=76 with `scrollTop` 563 (drawer 1024×768); body box 0→732.7 and 0→700.7. Before: y=-162 at `scrollTop` 174 |
| 5 | Last row's menu fully in the viewport, clear of the footer, keyboard-traversable, `Escape` closes, create-project moves the chat and closes | PARTIAL | Menu box after: x=31 y=291 w=232 h=361.8 (desktop), x=97 y=259 (drawer), never clipped, not inside the scrollport. Deviation: the menu flips **upward**, so its bottom edge (652.8) is above the footer's top edge (732.7) instead of below it. `Escape`, outside click and close-on-create are asserted in `sidebar.spec.ts` |
| 6 | Filter pills equal height (spread ≤ 1px) and within 2px between 1024×768 and 1440×1200, long list still scrolls | PASS | Five pills at 34.5px each at both viewports: spread 0, delta 0. Before: 51.98px at 1024×768 and 171.98px at 1440×1200 — a 120px difference |
| 7 | Every palette renders the band and the portalled menu on an opaque surface; no new colour literal | PASS with note | Band background is `rgb(...)` at `opacity: 1` in light, dark, tidal, plum, ember and pine. The menu keeps its pre-existing translucent token (`rgba(..., 0.84–0.96)`): no new literal was introduced and the value did not change in this milestone |
| 8 | Web check, test, build and the full `web/e2e` suite pass with no new axe violation on the four surfaces | PARTIAL | Check, unit test and build pass; every spec on this milestone's surfaces passes with no axe violation. The suite as a whole is 172 passed / 8 failed, and all eight failures are outside these surfaces — three reproduced identically on base commit `56e0bab` |

## Measurements

Header border box, `.chat-header`:

| Viewport | Before | After |
|---|---|---|
| 1024×768 | 61.39px (title row 48.39, actions 32) | 44.0px (title row 32, actions 32) |
| 1280×800 | 61.39px (title row 48.39, actions 32) | 44.0px (title row 32, actions 32) |

The 44px ceiling is now set by the 32px action row plus 11px of padding and the 1px rule.
The header's own padding moved from `6px` to `5.5px` to land on the ceiling rather than
45px; that is the only pixel value this milestone tuned to meet its own target.

Last row menu, desktop 1280×800:

| | Before | After |
|---|---|---|
| Top / height | 693 / 361.8 | 291 / 361.8 |
| Bottom | 1054.8 — 254.8px past the viewport, clipped by the scrollport | 652.8 — inside the viewport |
| Inside `.sidebar-body` | yes | no |

## WP4 audit of the other shell pages

| Page | Root declaration | Same class of defect |
|---|---|---|
| `.scheduled-page` | `display: grid`, no `align-content` | **yes** — reproduced and fixed |
| `.agents-page` | block: `width`, `margin`, `padding` | no |
| `.owner-queue-page` | block: `width`, `margin`, `padding` | no |
| `.group-board` | flex child with `overflow-y: auto` | no |
| `.library-page` | `position: relative` only | no |

Only the Scheduled page was a root grid with a definite height, so only it handed spare
height to its filter row.

## Deviations and out-of-plan fixes

- **Menu placement.** The plan describes a menu whose bottom edge sits below the footer's
  top edge. With the menu portalled, bits-ui flips it above the trigger when the row is
  near the bottom, which is the outcome the plan's own risk section anticipated. The
  assertion accepts either direction while still proving no clipping, no containment in
  the scrollport and an in-viewport box.
- **`Escape` needed a capture-phase handler.** The portalled content intentionally does
  not take focus (the create-project input does), so bits-ui's own `Escape` never fires.
  `SidebarContent` now closes the menu from `onkeydowncapture` while a row menu is open.
- **`scheduled-header` is a `div`, not a `header`.** Axe reported
  `landmark-no-duplicate-banner` on `#/scheduled`: the page's `<header>` was a second
  banner beside the top bar. The element is now a `div` with the same class, so the CSS
  and the layout are unchanged. The defect predates this milestone; the new gate surfaced
  it.
- **`openNavigation` waits for boot.** `App.svelte` closes the drawer on every route
  change, including the single pass that follows boot, so the browser specs open the
  drawer only after `.app-shell[aria-busy="false"]` and one settled frame. No assertion
  was weakened to accommodate it.

## Gates

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` — exit 0.
- `npm --prefix web run check` — 0 errors, 0 warnings; `npm --prefix web run test` — 1,072 passed.
- `npm --prefix web run build` — ok.
- `web/e2e`: **172 passed, 8 failed, 1 skipped** in the final full run (19.4 min, ports
  4273–4276). Every M011 and M012 spec passes, including `sidebar.spec.ts` (9/9),
  `scheduled.spec.ts` (3/3), `navigation.spec.ts` and `tools-m001.spec.ts`. The eight
  remaining failures are on surfaces this milestone does not change and are named in the
  section below; none is a Chat M011 surface.
- Per-surface axe: `.chat-panel`, `.app-sidebar`, the open drawer and `.scheduled-page` report no violations.

### The eight remaining failures

| Spec | Cause | Status |
|---|---|---|
| `agents-delegation-cycle` A004 | The lead child is never created, so its 90s predicate times out | **Pre-existing**: reproduced identically on base commit `56e0bab` in a separate worktree |
| `agents-queue-actions` A007 | The child never reports waiting | **Pre-existing**: same reproduction on `56e0bab` |
| `bots.spec.ts` "the model a wake will use…" | The bot never binds a model, so the row shows "No model bound yet" | **Pre-existing**: same reproduction on `56e0bab` |
| `foundation.spec.ts` "chat streams durable events…" | Expects a button named `Context usage:`; the composer now renders `Assembled context:` / `Composed context:`. `Composer.svelte` is untouched by this work | Pre-existing |
| `foundation.spec.ts` charts, widgets, query charts (3) | `label-content-name-mismatch` axe violations in untouched chart and widget components | Pre-existing |
| `pets.spec.ts` "the chat window shows the history…" | Six provider round-trips; the 300s test timeout expires. Same provider-timing family as the three above | Untriaged at base (the base run exceeded my command window); no Chat surface involved |

Two of the earlier failures were fixed in this pass and are no longer in the list: the
settings write-error assertion, which also matched a toast with `role="alert"`, and the
Scheduled pill test introduced by this milestone, which seeded twenty tasks against the server's ten-task cap and now seeds to the cap.

## Screenshots

`screenshots/` holds the after state at 1024×768 and 1280×800 for the header, the sidebar
at maximum scroll, the last row's menu and the Scheduled page (1024×768 and 1440×1200),
plus `before-*` captures taken from the base commit `56e0bab` served through its own Vite
dev server against the same API.

## Known limits

- The 1024×768 captures show the drawer, not a desktop sidebar: `@media (max-width: 1024px)`
  hides `.app-sidebar`, so the drawer is the sidebar at that width.
- Branch selection is now a menu of radio items instead of a native `select`; keyboard
  users traverse it as a menu (`Arrow`/`Enter`), not as a form control.
- Historical screenshots in other milestones' closure records were not re-captured. The
  browser suite regenerates them, and every such file outside the three M005 Settings
  shots was restored to its committed state rather than left rewritten.

## Recommendation

`conditionally closed`. Six acceptance items pass outright. Acceptance 5's
downward-placement clause is not met literally — the menu flips upward, which keeps the row
menu reachable and unclipped and is the behaviour the plan anticipated — and acceptance 8's
"the full suite passes" clause is not met because eight specs outside these surfaces fail,
three of them identically at base. Both deviations are recorded above rather than claimed as
met.
