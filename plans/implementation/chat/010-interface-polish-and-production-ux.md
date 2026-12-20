# Chat M010 — Interface polish and production UX

Status: **conditionally closed** (implemented 2026-12-20; 20% bundle target missed and full Chromium gate red). See [closure record](../../closure/chat/010-status.md).
Corrective pass prompted by the
[2026-12-19 production-readiness and interface review](../../research/2026-12-19-production-readiness-and-interface-review.md).
Chat M001–M009 remain closed. M010 fixes two P0 layout defects and the accessibility, onboarding,
resilience, bundle and browser-coverage gaps found in the delivered web interface. No schema
change (`SCHEMA_VERSION` stays 53), no API/export/SSE change and no backend feature change.

Repository baseline: commit `267ff9d` on branch `feat/auto-20261217-5706c8ba`, schema 53.
Source roadmap: [chat-roadmap](../../subsystems/chat-roadmap.md).
Applicable ADRs: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md),
[ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md),
[ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md).
Process: [planning process](../../003-planning-process.md) §2 and §5.

Primary class: interface polish, accessibility, onboarding, resilience and frontend performance
corrective; no data or protocol migration.

## 1. Objective

Restore correct layout on the Library page and in mobile Settings, enforce the 12 px visible
text floor and correct sidebar current-page semantics, make Settings and first-run chat
discoverable, add offline/retry/focus management, split the frontend so non-chat pages are not
loaded eagerly, and add responsive/axe/cross-browser gates that catch these classes of defect
before delivery.

## 2. Readiness and dependencies

HARD: none open.

INTERFACE: [Foundation 002](../foundation/002-runtime-reliability-and-observability.md) WP3
defines `/api/v1/healthz` returning `503 {"version": API_VERSION, "status": "unavailable"}`
on store failure while keeping the healthy 200 body. M010 WP5 consumes that signal as an
interface dependency and can land before or after it by treating any non-2xx/failed health
probe as unavailable. [Local Ops 002](../local-ops/002-dependency-and-release-hardening.md)
owns `.github/workflows/release.yml` and the Node pin; M010 WP7 adds Playwright projects and
the browser test command, with CI browser installation wired into the workflow after both plans
are reviewed.

SOFT: none. Local Ops 003, Persistence 003 and Local Ops 004 do not change the frontend
contracts consumed here.

OPERATIONAL: implementation and browser runs must use the Playwright fixture config/data
directories or fresh temporary directories, never the owner config (`~/.config/eggui`), the
owner default data directory, or the live review server's `target/live-data`. Viewport
evidence uses explicit 390×844, 768×1024 and 1440×900 contexts (never default viewport sizes).
The browser matrix installation may add Firefox/WebKit binaries locally.

## 3. Inspected evidence and why existing tests missed it

- **Library has no scroll/padding wrapper (P0).** `LibraryPage.svelte:114` renders a
  `page-container library-page` div without `.page-scroll`. Padding lives on `.page-scroll`
  (`app.css:545-549`) and `.library-page` only sets `position: relative`
  (`app.css:6896-6898`). At 1440×900 the `h1` sits at y=35 under the 48 px topbar
  (overlap and viewport-edge contact); at 390×844 the container and `h1` start at x=0 and the
  left edge is clipped. See the review's
  [desktop 1440×900](../../research/2026-12-19-production-readiness-review/interface-library-desktop-1440.png)
  and [mobile 390×844](../../research/2026-12-19-production-readiness-review/interface-library-mobile-390.png)
  captures.
- **Settings → Coding → Advanced overflows mobile (P0).** Opening `details.coding-advanced` at
  390×844 raises `.page-scroll` `scrollWidth` to 626 against `clientWidth` 390.
  `.coding-advanced-body` is 553.9 px wide, the agent input is 460 px with right edge 504,
  and `.coding-image-row` reaches 598. The contributing rules are the unprefixed grids on
  `.coding-delegation-form` and `.coding-advanced-body`
  (`SettingsPage.svelte:1326-1330,1374-1378`), the 460 px maxima (`:1332-1334,1340-1342,1380-1382`),
  the 210 px minimum on `.coding-number-row .field` (`:1350-1353`) and the long image
  digest code in the coding image row (`:998-1013`, whose own rule at `:1384-1391` only sets
  margin/heading) contributing an unbreakable min-content width. See the review's
  [mobile Advanced capture](../../research/2026-12-19-production-readiness-review/interface-settings-advanced-mobile-390.png).
- **Settings is hard to navigate and reached through one menu.** The 390×844 Settings page is
  16,418 px tall with 13 stacked sections; the header nav only offers “Tools”
  (`SettingsPage.svelte:264-270`); the only Settings entry is inside the profile dropdown
  (`SidebarContent.svelte:529-570`).
- **First-run chat has no onboarding.** With no conversation selected, `MessageList` renders
  nothing unless a `conversationDetail` exists (`MessageList.svelte:68-81`) and
  `ChatWorkspace` renders only the message area and composer (`ChatWorkspace.svelte:238-256`).
  There is no Connections or model CTA when the app is unconfigured. The live review config had
  fixture connections, so this finding is based on the empty rendered state plus source.
- **Text below the design floor.** The mobile Settings DOM pass counted 12 visible text nodes at
  11 px (theme descriptions and bot wake/check headings among them); `app.css` contains 24
  `font-size: 11px` rules. ADR-0003 requires a 12 px minimum for visible text.
- **Sidebar current-page semantics disagree.** On `#/queue` both Agents and Owner queue buttons
  set `aria-current="page"` and both highlight (`SidebarContent.svelte:375-395`); Library
  and Scheduled set `class:is-current` without `aria-current` (`:396-410`).
- **No offline listener, boot retry or route focus.** `online` starts false
  (`app-state.svelte.ts:394`) and is only set true during boot (`:1139`); there are no
  browser `online`/`offline` listeners. The boot-error banner is static with no Retry
  (`App.svelte:77-84`). The route effect calls `app.onRouteChange` (`App.svelte:53-57`)
  but does not move focus to the new page main/heading.
- **Monolithic bundle and narrow browser gate.** Built `web/dist` is 6.4 MB; the main
  `index-*.js` is 1,953,191 bytes (about 581 KB gzip) and CSS is 215 KB. `App.svelte:5-24`
  statically imports every page. `playwright.config.ts:19` defines one Chromium project. Axe
  scans exist in several specs but cover selected regions and viewports; no test asserts
  full-route horizontal overflow, computed text size, sidebar `aria-current` consistency,
  offline/retry behavior or fresh-config onboarding. The review's 13 axe scans reported zero
  violations, which confirms contrast/ARIA basics but not these layout and state gaps.
- **Why the gates missed the defects.** Library's mobile browser spec sets a viewport but does
  not assert header clearance or padding; Settings browser tests do not open the Advanced
  `details` at 390 px (the closed page fits); axe does not detect overflow, clipping or font
  size; no test asserts nav attribute consistency; onboarding is skipped because existing
  fixtures already contain a connection; boot failure, offline transitions and route-focus are
  untested; no bundle budget or cross-browser project exists.

## 4. Invariants and non-goals

- No schema, migration, route API, export format, SSE frame, provider behavior or backend
  feature change. Health failure handling consumes the Foundation 002 contract; do not invent
  new endpoints.
- Preserve ADR-0029 client behavior, all existing routes and deep links (including
  `#/settings/tools`), Light/Dark palette values and the four glassy dark palettes, 3:1
  meaningful-boundary decisions, bits-ui dialog focus management, skip link, reduced-motion and
  forced-colors rules, live regions, focus-visible rings and keyboard parity for common actions.
- Accessibility must not regress: WCAG A/AA axe scans stay at zero violations; contrast, labels,
  keyboard order and Screen Reader semantics are checked. Raising 11 px text to 12 px must keep
  layouts fitting (no new overflow); do not hide text or use transforms to dodge the floor.
- Preserve drafts and unsent composer content across offline/retry; do not mark interrupted
  streams complete; do not auto-send or auto-retry chat runs.
- Keep the app shell offline-capable from embedded assets; lazy chunks must load from the same
  embedded static bundle and fail with an accessible fallback, not a blank screen.
- Non-goals: visual redesign of chat or themes, marketing landing page, new settings features,
  new routes, service-worker offline chat, multi-user/auth UI, replacing Svelte/bits-ui, or a
  wholesale rewrite of `app-state.svelte.ts` (4,897 lines is observed, not this plan's
  refactor scope).

## 5. Expected changes

- **Library layout:** wrap the Library page content in `.page-scroll` (keeping the outer
  region drag/drop handlers) or give `.library-page` equivalent scroll/padding semantics
  consistent with every other page. Keep header actions wrapping on narrow widths; verify
  header clearance below the topbar and centered container with edge padding at 390/768/1440.
- **Settings mobile overflow:** use `minmax(0, 1fr)`/`min-width: 0` for
  `.coding-delegation-form`, `.coding-advanced-body` and their grid children; replace fixed
  460 px maxima with `min(460px, 100%)`; use wrapping/minmax for `.coding-number-row` fields
  instead of a rigid 210 px minimum; allow the image row to wrap and break the digest with
  `overflow-wrap:anywhere` and `min-width:0`; ensure inputs/selects stay within their field
  at 320/390/768/1440. Audit other Settings grids for the same pattern.
- **12 px floor and nav semantics:** raise all visible 11 px text to at least 12 px (introduce or
  reuse a 12 px token if helpful), adjusting spacing where needed; audit component-scoped
  styles as well as `app.css`. Fix sidebar current state so Agents is current only for
  agents/groups routes, Owner queue only for queue, and add `aria-current="page"` to Library,
  Scheduled, Settings and any new nav entry when active.
- **Settings discoverability and section navigation:** add a visible Settings entry in the
  sidebar (for example a gear row in the sidebar navigation/footer) while keeping the profile
  menu item; add a section index derived from the actual Settings sections using buttons in an
  accessible nav (not plain `#section` anchor links, because the hash router owns
  `window.location.hash`) that scroll the target heading into view and move focus. Use a
  wrapping or scrollable layout on mobile; preserve the existing Tools link and
  `#/settings/tools` deep link. Each section gets a stable id and focusable heading order.
  No setting is removed or hidden behind a new permission.
- **First-run empty chat state:** when no conversation is selected and the app is not loading,
  render an accessible empty-state region in the message area: no connections → heading and CTA
  linking to `#/connections`; connections present but no model selected → guidance to choose
  a model (link/open picker using existing state, no new API); ready → concise start guidance.
  Never render over an active conversation or during generation. Use existing app state only.
- **Offline, retry and focus:** register `online`/`offline` listeners during app start and
  remove them on dispose; update `app.online` and show a non-blocking banner distinguishing
  browser-offline from local-server-unavailable; add a Retry button to the boot-error and
  offline banners calling an idempotent health/start retry with a single in-flight guard and
  recovery that clears the banner without losing drafts or reloading unnecessarily (a guarded
  full reload is acceptable only for an unrecoverable boot state if documented). Treat
  Foundation 002's 503 health as unavailable. On structural route changes (not initial load,
  and after overlays close), move focus to `#main-content` or the page heading with
  `tabindex="-1"` so keyboard/screen-reader users land on the new page; keep existing title
  updates and skip link.
- **Route-level code splitting:** lazy-load non-chat route pages (Connections, Settings,
  Library, Scheduled, Agents, GroupBoard, OwnerQueue, ProjectHome as appropriate) while keeping
  `ChatWorkspace` eager as the default route; consider deferring heavy markdown/math/
  highlight modules used only by specific surfaces where measurement supports it; handle chunk
  load rejection with an accessible error + Retry/reload. Verify hashed chunks are served by
  the embedded static server and deep links still resolve.
- **Test infrastructure:** add Firefox and WebKit Playwright projects for the responsive/axe
  smoke suite (keeping full suite on Chromium unless CI cost is approved); add a shared
  responsive/accessibility spec at 390×844, 768×1024 and 1440×900 covering routes, opened
  Settings Advanced, whole-page overflow, header clearance, visible text size, sidebar
  `aria-current` uniqueness, axe full-page scans, offline/retry, route focus and fresh-config
  onboarding (isolated temp config/data). Preserve screenshot evidence under the closure
  evidence directory.

## 6. Ordered work packages

### WP1 — Library page layout (P0)

Changes: add the scroll/padding wrapper (or equivalent CSS) for `LibraryPage`; keep drag/drop
and all actions working; adjust narrow header action wrapping if needed.

Acceptance evidence: at 1440×900 the `h1` and eyebrow sit below the topbar with normal page
padding and the container is centered; at 768×1024 and 390×844 the left edge has padding, no
horizontal overflow, and actions remain reachable; screenshots match the review's corrected
viewports; existing Library unit/e2e behavior passes (including drag/drop, search and actions).

### WP2 — Settings mobile overflow (P0)

Changes: apply `minmax(0,1fr)`/`min-width:0`, `min(460px, 100%)`, wrapping number-row and
image-row rules, and `overflow-wrap:anywhere` for the digest; audit nearby Settings grids and
fields.

Acceptance evidence: at 390×844 with Coding → Advanced open, `.page-scroll scrollWidth <=
clientWidth` (390), the agent input's right edge is within the container, and the image row
does not widen the page; at 320×844, 768×1024 and 1440×900 there is no horizontal overflow and
desktop field widths remain capped and readable; at least one e2e test opens every
`<details>` in Settings at 390 and asserts overflow; screenshots recorded.

### WP3 — 12 px visible text floor and sidebar semantics

Changes: raise visible 11 px text to 12 px across app and component styles, adjust nearby
spacing; fix sidebar `aria-current`/`is-current` mapping and add `aria-current` to all
top-level nav entries including Library, Scheduled and the new Settings entry.

Acceptance evidence: a DOM scan across routes at 390 and 1440 finds no visible text node with
computed font-size below 12 px (excluding hidden/`sr-only` and non-text graphics); the visual
diff shows no clipping or new overflow; on `#/queue` only Owner queue is current, on
`#/agents`/`#/groups` only Agents is current, and Library/Scheduled/Settings mark
themselves current; an automated assertion covers each route.

### WP4 — Settings entry, section index and first-run onboarding

Changes: visible Settings nav entry (with active/aria-current state); Settings section index
of buttons derived from section ids that scroll `scrollIntoView` and focus the target
heading without writing `location.hash` or triggering a route change; empty-chat onboarding
region for unconfigured, no-model and ready states using existing state and routes.

Acceptance evidence: from any route a keyboard user can reach Settings through a visible nav
control; each section-index button scrolls to and focuses its heading without changing the
route hash, and `#/settings/tools` still works; a fresh-config browser fixture with no
connections shows the Connect CTA linking to `#/connections`; with a fixture connection but
no model selected it guides model selection;
with both selected it shows the ready state and the composer remains usable; no conversation
state is replaced or hidden when a conversation is active.

### WP5 — Offline detection, retry and route focus

Changes: online/offline listeners with cleanup; offline/server-unavailable banner and
single-flight Retry on boot and offline banners; health probe consumption (including 503);
focus management on structural route changes; preserve drafts.

Acceptance evidence: a browser context set offline (or health-route abort) mid-session shows
the banner without losing the composer draft and clears/reconnects when connectivity returns;
a server-unavailable boot shows an alert with a working Retry that loads the app when health
recovers; repeated Retry clicks do not launch concurrent starts; keyboard navigation to another
route moves focus to the new main/heading after initial load, while dialogs/command palette
keep their own focus trap; existing skip link and focus-visible tests pass.

### WP6 — Route-level code splitting and bundle measurement

Changes: lazy-import non-chat pages and heavy optional modules where measured; provide an
accessible load-error fallback; keep embedded static serving and deep links working.

Acceptance evidence: build output has separate route chunks; the initial `#/chat` network
does not request Connections/Settings/Library/Scheduled/Agents code; record baseline (main JS
1,953,191 bytes / ~581 KB gzip; CSS 215 KB; dist 6.4 MB) and new sizes, targeting at least a
20% reduction in initial JS gzip (if unreachable, record measurements and a follow-up proposal
instead of claiming completion); all routes still load offline from embedded assets; no
console errors; interaction latency for chat send/stream shows no regression in the fixture
browser test.

### WP7 — Responsive, accessibility, offline and cross-browser gates

Changes: add responsive/a11y spec and Firefox/WebKit projects; cover Library, Settings
(Advanced open), all routes, 390/768/1440 viewports, overflow/header clearance/text floor/nav
semantics/full-page axe, offline/retry, route focus and fresh-config onboarding with isolated
temp dirs. Wire CI browser installation after Local Ops 002 if the workflow matrix is expanded;
otherwise record local Firefox/WebKit runs in closure and keep Chromium in release CI.

Acceptance evidence: the new suite passes on Chromium and locally on Firefox and WebKit for the
responsive/axe smoke; the suite fails if the Library wrapper or settings overflow regression is
reintroduced (verify by a temporary local revert check without committing it); existing axe
and browser tests remain green; screenshot evidence recorded.

## 7. Crash, cancel, error and concurrency semantics

- **Lazy chunks:** a rejected dynamic import renders an accessible error region with a Retry
  that re-imports or reloads; the rest of the shell stays usable if possible. Route navigation
  racing a pending import resolves to the latest route only (no stale page rendered after a
  rapid route change).
- **Offline/retry:** a single in-flight health/start retry guard prevents duplicate boot calls;
  listeners are removed on dispose. Browser `offline` immediately marks unavailable; `online`
  triggers a health probe rather than assuming success; a 503 or timeout remains unavailable.
  Drafts and selected conversation state are not cleared by an offline transition; sending
  while unavailable is blocked with an existing accessible error, not auto-retried.
- **Focus/dialogs:** route-focus movement is skipped on initial load, while a modal owns focus,
  and when the route change was caused by closing an overlay until the overlay closes; skip
  link and dialog focus traps are unchanged.
- **Settings section navigation:** section buttons use `scrollIntoView` and focus without
  writing a `#section` hash or triggering a full route teardown that loses unsaved form state;
  form saves/dirty state remain as today.
- **Fresh-config test server:** uses its own temp config/data directory and port; never reads
  or writes owner paths; teardown removes temp dirs.

## 8. Migration and compatibility

No schema or API migration; `SCHEMA_VERSION` stays 53 and the server is unchanged. Existing
routes, hash deep links, `#/settings/tools`, saved theme selections and MCP Apps theme
contracts remain compatible. CSS fixes target existing components; the 12 px floor changes
visual density slightly but adds no new overflow at supported widths. Lazy route chunks are
served by the existing embedded static fallback; hashed filenames require no config change.
The sidebar new Settings entry is additive; existing profile-menu Settings/Connections remain.
Foundation 002's 503 health response is additive and the client treats any non-2xx as
unavailable. Test config defaults may change only for new specs; existing e2e fixtures remain
compatible.

## 9. Required tests

- Unit/component tests: empty-chat onboarding states, offline/online transitions and retry
  guard, route focus helper, sidebar current-route mapping, Settings section index buttons, lazy
  route error fallback, text-token/style changes that can be unit-checked.
- Browser tests (Chromium full, Firefox/WebKit smoke): all routes at 390×844, 768×1024 and
  1440×900 with console/page-error capture; Library header clearance and padding; Settings
  Advanced open with all details and no horizontal overflow; computed visible font sizes;
  sidebar `aria-current` uniqueness; full-page axe WCAG A/AA zero violations; offline/retry
  banner and recovery with draft preservation; boot failure Retry; route focus; fresh-config
  onboarding CTA; embedded chunk loading from a production build.
- Build/performance: `npm run build`, inspect chunk graph and gzip sizes, record baseline and
  after numbers; verify hashed chunks served by the packaged server smoke if practical.
- Existing suites: web check/unit/e2e, Rust formatting/Clippy/tests (workspace gate) to prove
  no backend regression; no live server or owner data touched.

## 10. Verification commands

These are **planned commands**, not executed by this review.

```bash
npm --prefix web ci
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
du -sh web/dist
ls -lh web/dist/assets
# baseline and after: record the main JS/CSS names and gzip sizes
(cd web && npx playwright install chromium firefox webkit)
(cd web && npx playwright test)
(cd web && npx playwright test --project=firefox e2e/responsive-a11y.spec.ts)
(cd web && npx playwright test --project=webkit e2e/responsive-a11y.spec.ts)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
```

The exact new spec filename/project names are chosen in WP7; record the commands actually run,
browser versions, viewport matrix and screenshot paths in the closure record.

## 11. Documentation updates

- If any new shared design token or behavior is introduced, note it in the architecture/design
  documentation used by ADR-0003 (or the relevant frontend note) and keep ADR-0003 as the
  source of the 12 px and accessibility floor.
- [Chat roadmap](../../subsystems/chat-roadmap.md), `plans/registry.md` and closure record
  `plans/closure/chat/010-status.md` (with screenshot evidence directory) when work lands.
- Local Ops 002's release workflow gets browser install/wiring only after both plans are
  reviewed; mention the Playwright projects in the testing/development docs.

## 12. Acceptance criteria

- Library renders inside the padded scroll container at 1440×900, 768×1024 and 390×844 with
  no topbar overlap, edge clipping or horizontal overflow.
- Settings with Coding → Advanced (and every other `<details>`) open fits 320/390/768/1440
  without horizontal overflow; no input extends past its container.
- No visible text below 12 px on reviewed surfaces; sidebar has exactly the correct
  `aria-current` entry per route; Layout/visual diffs show no clipping.
- Settings is reachable from a visible sidebar control and navigable by a section index while
  preserving deep links; empty chat guides an unconfigured owner to Connections/model selection.
- Offline and boot-failure states show a working single-flight Retry; drafts survive; route
  changes move focus appropriately after initial load.
- Non-chat routes are lazy-loaded; initial chat JS gzip is measured before/after with the target
  recorded; embedded asset loading still works.
- Chromium full suite and Firefox/WebKit responsive smoke pass; full-page axe scans remain at
  zero violations; the new responsive spec catches the Library and Settings regressions.
- Workspace gates pass; no schema or backend API change.

## 13. Stop conditions

Stop and re-plan if the 12 px floor causes unavoidable overflow in dense third-party/plugin
surfaces beyond this scope (record the exact surface and ask before weakening the floor), if
route splitting breaks the embedded static fallback/CSP or causes route races that cannot be
resolved cleanly, if Firefox/WebKit reveal a baseline incompatibility requiring an ADR-level
support decision, if onboarding or retry requires a new backend route instead of existing
state/health, or if the bundle target is unreachable without a larger state-layer refactor
(present measurements and a follow-up plan rather than claiming completion). Do not weaken axe
rules, remove focus indicators, hide messages, or touch the owner's live server/data for tests.

## 14. Closure evidence and handoff notes

Record in `plans/closure/chat/010-status.md`: commits; before/after browser screenshots at
390×844, 768×1024 and 1440×900 for Library, Settings Advanced and key states; measured overflow
and font-size scan results; axe results per route/browser; offline/retry/focus/onboarding test
outputs; bundle size and chunk table; exact commands and browser versions; workspace gate
results; docs updates; remaining risks.

Handoff: Foundation 002 supplies the health failure payload consumed by WP5; Local Ops 002
wires Firefox/WebKit installation into the release workflow after both plans are reviewed.
No backend or schema follow-up is required by this plan.
