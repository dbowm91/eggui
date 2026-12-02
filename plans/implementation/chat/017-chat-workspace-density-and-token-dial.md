# Chat M017 — Chat workspace density: a compact new-chat band, a one-row composer, and a token dial

Status: **implemented and closed** (2026-12-02, [closure record](../../closure/chat/017-status.md)).
The owner requested this work on 2026-12-02 in one message: *"work on optimizing screen
realestate. the new chat/search are too large in upper left. this also slightly overlaps
on the button underneath it. lets optimize the composer at well for vertical spacing - we
want to waste as little vertical space as possible. for context dial, this should be shown
or converted into tokens, instead of KiB, as this is what users are used to dealing with.
i think we can remove the websearch icon. websearch should always be on anyway. theres little
value in having the icon there. lets change the send message button to be smaller, as an up
arrow."*

All five asks are implemented as written, in implementation commit `f1f9e32` (base
`242aaba`), branch `feat/reconcile-agent-web-memory-20261122`, schema 61. No schema,
no API, no event, no export change.

Primary class: polish and layout. One owner request, five defects, all in the chat
workspace's own CSS and markup.

Source roadmap: [chat-roadmap](../../subsystems/chat-roadmap.md).
Applicable ADRs: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)
(the button, icon and accessible-name rules the compact controls must keep),
[ADR-0004](../../adrs/ADR-0004-web-search-default-on.md) (the composer web-search clause
this plan supersedes in the composer only).
Process: [planning process](../../003-planning-process.md) §2, §5.

## 1. Objective

Give the chat workspace back the pixels it was spending on controls that do not need
them, and speak the owner's language in the one place the product reports context.

Five asks, five mechanisms:

1. The **new-chat band** is two stacked full-width buttons (44 pixels each, 122 pixels
   of band) that **overlap the first destination below them by 12 pixels**. It becomes
   one 32-pixel row and the overlap is removed at its cause.
2. The **composer** spends 101 pixels of layout on a 44-pixel toolbar and a 38-pixel
   textarea with a 9/11/8-pixel padding. It becomes 78 pixels.
3. The **context dial** reports **KiB**. It reports **tokens**.
4. The **composer web-search icon** is removed. The tool stays on, and the two switches
   that actually control it stay where they are.
5. The **send button** is a 40-pixel paper plane. It is a 32-pixel **up arrow**.

## 2. Readiness and dependencies

- Hard dependencies: none. Every change is local to the web UI's own CSS and markup.
- Interface dependencies: `app.contextTokens` and `app.contextTokenLimit` already
  exist in `web/src/lib/app-state.svelte.ts` (the contextTokenLimit is
  `contextLimitBytes / 4`); this plan formats them, it does not compute them.
- ADR-0004 is **not** rewritten. Its composer clause is annotated with a status
  supersede pointer, which is what the ADR threshold in §3 of the planning process
  requires: supersede, do not rewrite.

## 3. Inspected current-state evidence

Measured read-only on the running instance at **1280×800**, before any change:

| Element | Measured |
|---|---|
| `.sidebar-primary-band` | y 12, height **122**, bottom 134 |
| `.sidebar-primary` "New chat" | y 24, height **44** |
| `.sidebar-search` "Search chats" | y 77, height **44**, bottom 121 |
| First `.sidebar-nav .nav-row` | starts at y **122** |
| **Band bottom vs. first nav row top** | **12 pixels of overlap** |
| `.composer` | **127** (101 layout + 26 for the conditional "Choose a model to send this message." hint) |
| `.composer-textarea` | **38** (`min-height: 38px`, padding 7/8/5) |
| `.composer-toolbar` | **44** |
| `.send-button` | **40 × 40** |

**Why the band overlapped.** `.sidebar-body` has `padding: 12px 10px 10px`, and
`.sidebar-primary-band` carried `margin: -12px -10px 0`. The negative top margin
cancelled the body's 12-pixel top padding, so the band's *static* position sat 12
pixels above the scrollport's top edge while the sticky constraint kept it pinned at
`top: 0`. The band was therefore rendered 12 pixels lower than the box the sticky
constraint reserves for it, and it covered the top 12 pixels of the Agents row. The
sideways `-10px` margins are what let the band bleed to the sidebar's edges and are
still wanted; only the `-12px` top margin caused the defect.

## 4. Invariants and non-goals

Invariants:

- The "New chat" **label** survives. It is not reduced to an unlabeled icon.
- The search control keeps the accessible name **"Search chats"** (`aria-label` and
  `title`), because it now carries no visible text.
- The send button keeps the accessible name **"Send message"**.
- The context dial's visible text stays inside its accessible name, so the
  `label-content-name-mismatch` axe rule cannot fire on it again.
- The context dial's **visibility rule does not change**: it is still rendered only when
  `app.selectedConversationId && app.contextKnown`, i.e. only once the server has
  measured a run. This plan changes the unit, not the moment the dial appears.
- The **Settings master switch** (Tools → Web search in chats) and the **Instructions
  panel checkbox** (per-conversation "Let the model search the web") both stay. New
  conversations still default to `model_web_search=1`.
- The global `web_search_enabled` default stays `1`. Removing a composer icon is not
  a behavioural change to tool advertisement.

Explicit non-goals:

- Not a visual redesign. Type scale, colours, radii and the glass treatment are
  unchanged; only sizes and paddings move.
- Not a change to the context *measurement*. Tokens are the same 4-bytes-per-token
  approximation the app state already uses; the cap is still 900 KiB of stored text
  behind it.
- Not a change to the drawer's own band padding, which is a mobile header affordance.
- Not the removal of the bot context inspector's byte budgets. Bot budgets are byte
  budgets and stay bytes.

## 5. Expected changes

**Code**

- `web/src/app.css`
  - `.sidebar-body`: `--sidebar-primary-band-height: 122px` → **55px**.
  - `.sidebar-primary-band`: `margin: -12px -10px 0` → `margin: 0 -10px`; becomes a
    flex row (`display: flex; align-items: center; gap: 6px`) with
    `padding: 12px 10px 10px`.
  - `.sidebar-primary`: `flex: 1 1 auto; min-width: 0`, and the "New chat" button gets
    `min-height: 32px; padding-inline: 12px; font-size: 13px`.
  - `.sidebar-search`: `width: 32px; min-width: 32px; min-height: 32px; padding: 0`,
    `flex: 0 0 auto`; the full-width, left-aligned shape is gone.
  - `.composer`: `border-radius: 20px` → 16px, `padding: 9px 11px 8px` → `6px 8px 6px`.
  - `.composer-textarea`: `min-height: 38px` → **30px**, padding `7px 8px 5px` →
    `4px 6px 2px`, `font: 15px/1.5` → `15px/1.45`.
  - `.composer-toolbar`: `gap: 5px` → 4px, `padding-top: 4px` → 2px.
  - `.send-button`: 40 → **32** pixels, with a `@media (pointer: coarse)` variant that
    keeps the 40-pixel target for touch.
  - `.context-orb-percent` is renamed `.context-orb-value` and now carries the token
    count instead of the percentage.
  - `.web-toggle`, `.web-toggle.is-active`, `.web-toggle-label` and the ≤480-pixel
    `.web-toggle-label` rule are **deleted**.
  - The ≤480-pixel composer keeps its own radius (14 → 12) and padding (6/7/5 → 5/6/5).
- `web/src/lib/components/layout/SidebarContent.svelte`: the band is one flex row —
  `<Button variant="primary">` with `<Plus class="icon-sm" /> New chat`, and a
  `<button class="btn btn--ghost sidebar-search" aria-label="Search chats"
  title="Search chats">` with `<Search class="icon-sm" />`.
- `web/src/lib/components/chat/Composer.svelte`: the `.web-toggle` block and the
  `webSearchOn` derived value are **deleted**; the send button's icon is
  `<ArrowUp class="icon" />`; the orb's `aria-label` becomes
  `Context usage: {contextTokens} / {contextTokenLimit} tokens`; the orb's centre
  becomes `<span class="context-orb-value">{contextTokens}</span>`; the tooltip reads
  `{contextTokens} / {contextTokenLimit} tokens · {app.contextPercent}%`.
- `web/src/lib/components/chat/ContextPanel.svelte`: the "Effective context" row reads
  `{app.contextMeasure} · {formatTokens(app.contextTokens)} /
  {formatTokens(app.contextTokenLimit)} tokens`.
- `web/src/lib/format.ts`: **new** `formatTokens(tokens)` — below 1,000 it is the
  integer; below a million it is one decimal under 10k and an integer above; a million
  and above it is `1.2M`.

**Storage, protocol, security** — none. No migration, no API change, no event, no
export change, no new permission and no new network call.

## 6. Ordered work packages

- **WP1 — the band.** Compact the two buttons into one 32-pixel row, delete the band's
  negative top margin, and update `--sidebar-primary-band-height`. Verify: the band is
  ≤60 pixels tall and its bottom is at or above the first nav row's top.
- **WP2 — the composer.** Tighten the padding, the textarea and the toolbar; make the
  send button a 32-pixel up arrow with a coarse-pointer variant. Verify: the composer
  is ≤90 pixels, the textarea ≤34, the toolbar ≤34 and the send button ≤34, and the
  icon's path is the up arrow's.
- **WP3 — the token dial.** Add `formatTokens`, move the orb's centre, label and
  tooltip to tokens, and move the ContextPanel's "Effective context" row with it.
  Verify: the accessible name matches `/^Context usage: .* tokens$/$, the visible text
  is inside the accessible name, the tooltip says tokens and not KiB, and an axe scan
  of the composer reports no critical or serious violation.
- **WP4 — the web-search icon.** Delete the composer's toggle, its label, its styles and
  the composer's own `toggleModelWebSearch` call site. The method itself stays in
  `app-state.svelte.ts` — the Instructions panel's checkbox is its other caller. Verify: no web-search control exists
  in the composer, the Instructions-panel checkbox is still there and still checked, and
  the Settings master switch is untouched.
- **WP5 — the browser gate.** `web/e2e/chat-m017.spec.ts`, six tests, plus the unit
  tests for the two components that changed and the `foundation.spec.ts` web-search
  expectations that named the removed button.

## 7. Crash, cancel, error and concurrency semantics

None of these change. The composer keeps its own send/cancel/stop semantics; the
`CircleStop` stop control is untouched, and `Enter` still sends. The removed toggle
was a pure view over `app.conversationDetail.conversation.model_web_search` and
`app.toggleModelWebSearch`; the underlying per-conversation flag, its default of `1`,
and the Instructions panel's checkbox are untouched, so no run's tool advertisement
changes. No new fetch, no new async path and no new failure mode is introduced.

## 8. Migration and compatibility

None. The schema stays at **61** and no data is rewritten. The persisted
`model_web_search` column is unchanged; only its *composer* control is gone. Older
saved drafts and conversations are unaffected.

## 9. Focused tests

- `web/src/lib/components/chat/composer-context.test.ts` — the orb's accessible name
  is `Context usage: 28k / 25k tokens`; the orb's visible text is inside the
  accessible name; and the composer contains **no** web-search control.
- `web/src/lib/components/chat/context-panel.test.ts` — the "Effective context" row
  reads `assembled · 11k / 25k tokens`; the unavailable case still reads as
  unavailable and does not claim tokens.
- `web/e2e/chat-m017.spec.ts` — **six** browser tests: the compact band and the
  overlap; the band's keyboard operation; the composer and the up arrow; the keyboard
  send; the token dial and the composer axe scan; the absent web-search icon and the
  surviving per-chat switch.

## 10. Broad tests and verification commands

```sh
cd /Users/davidbowman/projects/eggui && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
cd web && EGGUI_E2E_PORT=4300 EGGUI_MOCK_PROVIDER_PORT=4301 EGGUI_WIDGET_PORT=4302 \
  EGGUI_FIXTURE_PLUGIN_PORT=4303 npx playwright test e2e/chat-m017.spec.ts
```

The gate writes its own measurements to
[017/measurements.json](../../closure/chat/017/measurements.json) so the closure record
cites numbers a later run reproduces.

## 11. Docs

- [Chat M017's closure record](../../closure/chat/017-status.md).
- `plans/subsystems/chat-roadmap.md` — M017 is added to the milestone list.
- `plans/registry.md` — M017 is added to the active planning registry and to the
  Chat UX row.
- [ADR-0004](../../adrs/ADR-0004-web-search-default-on.md) — the composer clause is
  annotated with a status supersede pointer, not rewritten.

## 12. Acceptance

1. The new-chat band is one row, at most 60 pixels tall, and does not overlap the
   first destination below it. Both controls keep their accessible names.
2. The composer is at most 90 pixels tall at 1280×800, its textarea at most 34 and its
   toolbar at most 34, and its send button is a 32-pixel up arrow that still sends.
3. The context dial reports tokens — in its centre, in its accessible name and in its
   tooltip — and the tooltip never says KiB.
4. The composer carries no web-search icon, the Instructions panel still carries the
   per-chat checkbox, and Settings still carries the master switch.
5. The web check, the unit suite, the build and this milestone's browser gate pass, and
   the browser gate proves the band, the composer and the dial with both screenshots
   and keyboard operation.

## 13. Stop conditions

Stop and report if: the compact band cannot clear the first nav row without moving the
drawer's own header padding; the context dial's accessible name cannot carry its
visible text (which would leave the axe violation in place); the removed toggle turns
out to be the only control of the per-conversation flag (which would mean removing a
capability rather than an icon); or the token unit needs a measurement the server does
not expose.

## 14. Closure evidence and handoff

See the [closure record](../../closure/chat/017-status.md): the requirements-to-evidence
matrix, the exact commands and their results, the screenshots, the keyboard evidence,
the deviations, and the known limits — including the pre-existing
`foundation.spec.ts` failure that this work touches but does not own.
