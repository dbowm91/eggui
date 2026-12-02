# Chat M017 — closure record

Status: **closed.** The upper-left band is one 32-pixel row and no longer covers the
button underneath it, the composer spends 78 pixels of layout instead of 101, the
context dial speaks tokens instead of KiB, the composer no longer carries a web-search
icon, and the send button is a 32-pixel up arrow.

Implemented and committed on 2026-12-02 at `f1f9e32`. No schema, no API, no event,
no export change.

Plan: [Chat M017](../../implementation/chat/017-chat-workspace-density-and-token-dial.md).

Implementation commit: `f1f9e32`, on branch `feat/reconcile-agent-web-memory-20261122`,
base `242aaba`, schema 61. The branch has no upstream, so nothing was pushed.

## Implementation scope

- **The band is one flex row.** `web/src/lib/components/layout/SidebarContent.svelte`
  now renders `<Button variant="primary">` with `<Plus class="icon-sm" /> New chat`
  inside `.sidebar-primary`, and a sibling
  `<button class="btn btn--ghost sidebar-search" aria-label="Search chats"
  title="Search chats">` with `<Search class="icon-sm" />`. The "New chat" label
  survives; the search control keeps its accessible name now that it has no visible
  text.
- **The overlap is removed at its cause.** `.sidebar-primary-band` in
  `web/src/app.css` loses its `margin: -12px -10px 0` and keeps only the sideways
  `-10px` bleed; the band's static position now equals its sticky constraint, so the
  sticky band can no longer be rendered over the first nav row.
  `--sidebar-primary-band-height` follows it, 122px → 55px. The drawer's
  `scroll-padding-top: calc(var(--sidebar-primary-band-height) + 52px)` resolves to
  107px, which is exactly the drawer's measured band height (64 padding-top + 32 row +
  10 padding-bottom + 1 border), so the rule needed no change and still holds.
- **The composer is compacted.** `.composer` padding 9/11/8 → 6/8/6 and radius 20 → 16;
  `.composer-textarea` `min-height` 38 → 30 with padding 7/8/5 → 4/6/2 and line-height
  1.5 → 1.45; `.composer-toolbar` `gap` 5 → 4 and `padding-top` 4 → 2;
  `.send-button` 40 → 32 with a `@media (pointer: coarse)` 40-pixel variant for touch.
  The ≤480-pixel composer keeps its own radius (14 → 12) and padding (6/7/5 → 5/6/5).
- **The send button is an up arrow.** `<Send>` is replaced by `<ArrowUp>`; the
  accessible name "Send message" is unchanged.
- **The dial speaks tokens.** `web/src/lib/format.ts` gains `formatTokens(tokens)`;
  the orb's centre, its `aria-label` and its tooltip, and the ContextPanel's
  "Effective context" row all read tokens. The bot byte budgets are left as bytes.
- **The composer web-search control is deleted.** The `.web-toggle` button, the
  `webSearchOn` derived value, the `.web-toggle`, `.web-toggle.is-active` and
  `.web-toggle-label` rules and the ≤480-pixel `.web-toggle-label` rule are gone.
  Nothing else moved: the Settings master switch, the Instructions panel's per-chat
  checkbox, the `model_web_search` default of `1`, and the tool-advertisement rule
  are untouched.
- **Tests.** `web/src/lib/components/chat/composer-context.test.ts` and
  `context-panel.test.ts` are updated; `web/e2e/foundation.spec.ts` drives the
  Instructions-panel checkbox where it used to drive the removed composer button, and
  asserts the removed control is gone; `web/e2e/chat-m017.spec.ts` is **new** with six
  browser tests.

## Requirements to evidence

| # | Requirement | Verdict | Evidence |
|---|---|---|---|
| 1 | The new-chat and search controls are smaller and **do not overlap** the button underneath | PASS | The band is **55 pixels** tall (it was 122) and its bottom is at y **67**; the first `.sidebar-nav .nav-row` starts at y **67** — **0 pixels of overlap**, against **12** before. "New chat" is **215 × 32** (was 44 tall), the search control is **32 × 32** (was 44 tall). Measured by `chat-m017.spec.ts` "the new-chat band is one compact row and clears the first destination" and written to [017/measurements.json](017/measurements.json) by the gate itself. Cross-checked read-only on the owner's live instance at 1280×800: band 55, bottom 67, first row 67, overlap 0 |
| 2 | The composer wastes as little vertical space as possible | PASS | The composer is **78 pixels** at 1280×800 (was **101** of layout, plus a conditional 26-pixel hint). Textarea **30** (was 38), toolbar **34** (was 44), send button **32 × 32** (was 40 × 40). The gate asserts composer ≤ 90, textarea ≤ 34, toolbar ≤ 34 and send ≤ 34, and the numbers it measured are in [017/measurements.json](017/measurements.json). The conditional "Choose a model to send this message." hint is state-dependent, not layout waste, and is left alone |
| 3 | The context dial shows tokens instead of KiB | PASS | The orb's accessible name is **"Context usage: 829 / 230k tokens"**, its visible centre is **"829"**, and its tooltip is **"Assembled context 829 / 230k tokens · 0%"**. No KiB appears in any of them; the gate asserts the tooltip contains `/tokens/` and not `/KiB/`. The ContextPanel's "Effective context" row reads "assembled · 11k / 25k tokens". Tokens are the app's existing 4-bytes-per-token approximation, not a new measurement |
| 4 | The web-search icon is gone from the composer, and web search stays on | PASS | `chat-m017.spec.ts` "the composer carries no web-search icon and the per-chat switch survives" asserts **0** elements match the composer's web-search control and **0** match a globe icon, then opens the Instructions panel and asserts the "Let the model search the web" checkbox is **visible and checked**. The live instance reports `webToggleCount: 0` and `globeCount: 0`. The Settings master switch and the per-conversation flag are untouched — no schema, API or default changed |
| 5 | The send button is smaller and is an up arrow | PASS | The button is **32 × 32** (was 40 × 40) and its icon is Lucide's `ArrowUp` — the gate asserts the rendered path contains `M12 19V5`. The accessible name "Send message" is unchanged, and the live instance renders `m5 12 7-7 7 7` plus `M12 19V5`, which is that icon's two paths. A coarse-pointer media query keeps a 40-pixel target on touch |
| 6 | The change is accessible and keyboard-operable | PASS | Both band controls are reachable and operable from the keyboard: the gate focuses "Search chats", presses `Enter` (the history query appears) and `Escape` (it closes), then focuses "New chat" and presses `Enter` (the route becomes `/#/chat`). The composer still sends with `Enter` from the draft, and the streamed answer arrives. The orb's **visible text is inside its accessible name** ("829" inside "Context usage: 829 / 230k tokens"), which is what the `label-content-name-mismatch` axe rule requires, and an axe scan of `.composer` (tags `wcag2a, wcag2aa, wcag21a, wcag21aa, wcag22aa`) filtered to critical and serious reports **no violation** |
| 7 | The web check, unit, build and this milestone's browser gate pass | PASS | See [Gates](#gates): check 0 errors / 0 warnings; unit 109 files, **1,081 passed**; build ok; this milestone's browser gate **6 passed**. The **aggregate** e2e suite was **not** re-run — see [Known limits](#known-limits) |

## What changed, in pixels

Measured at 1280×800. "Before" was measured read-only on the running instance before the
change; "after" is what the gate wrote to [017/measurements.json](017/measurements.json).

| Element | Before | After |
|---|---|---|
| `.sidebar-primary-band` height | 122 | **55** |
| Band bottom vs. first nav row | **12 over** | **0 over** |
| "New chat" | 44 tall | **32** tall |
| "Search chats" | 44 tall | **32 × 32** |
| `.composer` layout height | 101 (+26 hint) | **78** (+26 hint) |
| `.composer-textarea` | 38 | **30** |
| `.composer-toolbar` | 44 | **34** |
| `.send-button` | 40 × 40 | **32 × 32** |
| Context readout | "5 KiB / 900 KiB" | **"829 / 230k tokens"** |

## Gates

Every command below was run in this milestone's working tree.

```sh
cd /Users/davidbowman/projects/eggui && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
cd web && EGGUI_E2E_PORT=4300 EGGUI_MOCK_PROVIDER_PORT=4301 EGGUI_WIDGET_PORT=4302 \
  EGGUI_FIXTURE_PLUGIN_PORT=4303 npx playwright test e2e/chat-m017.spec.ts
```

| Gate | Command | Result |
|---|---|---|
| Types and lint | `npm --prefix web run check` | **0 errors, 0 warnings** (the client-API type check also passed) |
| Unit | `npm --prefix web run test` | **109 files, 1,081 passed** |
| Build | `npm --prefix web run build` | ok — built in 5.80 s, and rebuilt in 6.44 s on the final tree with the same result |
| Browser (this milestone) | `npx playwright test e2e/chat-m017.spec.ts` on ports 4300/4301/4302/4303 | **6 passed** |
| Browser (sidebar, regression) | `npx playwright test e2e/chat-m017.spec.ts e2e/sidebar.spec.ts` on ports 4280/4281/4282/4283 | 13 passed, **1 failed**, 1 not run — the failure was this milestone's own dial test, before it was corrected to send a turn first; the corrected suite is the 6/6 run above, and `sidebar.spec.ts`'s nine tests passed in the combined run |
| Browser (foundation, filtered) | `npx playwright test e2e/foundation.spec.ts -g "chat streams durable events"` on ports 4288/4289/4290/4291 | **1 failed** — the pre-existing failure described in [Known limits](#known-limits). **Resolved by Chat M018**, which ran this test to the end on 2026-12-02 in 17.5 s |

## Screenshots

Captured by the gate into [017/screenshots](017/screenshots), against the fixture
provider, so no owner data is in them.

- [sidebar-band.png](017/screenshots/sidebar-band.png) — the whole sidebar at 1280×800:
  one compact "New chat" button and a 32-pixel search button in a single row, with the
  Agents row clear underneath.
- [composer-compact.png](017/screenshots/composer-compact.png) — the composer before a
  run: the textarea, the toolbar and the up-arrow send button.
- [composer-with-dial.png](017/screenshots/composer-with-dial.png) — the composer after a
  run: the same toolbar with the token dial (829) beside the up arrow, and no
  web-search icon.
- [context-orb-tokens.png](017/screenshots/context-orb-tokens.png) — the dial itself,
  reading 829.

The owner's live instance was measured read-only after the restart and shows the same
shape: band 55 at y 12 with the first nav row at y 67 (0 overlap), New chat 215 × 32,
search 32 × 32, composer 104 (78 + the 26-pixel "choose a model" hint), textarea 30,
toolbar 34, send 32 × 32, `webToggleCount` 0, `globeCount` 0, search
`aria-label` "Search chats", and the drawer's band at 107 with a 107-pixel
`scroll-padding-top`.

## Keyboard evidence

- **Search chats**: focused with `Tab`/programmatic focus, `Enter` opens the history
  query, `Escape` closes it and removes it from the DOM. Asserted by
  `chat-m017.spec.ts` "the band controls work from the keyboard".
- **New chat**: focused, `Enter` navigates to `/#/chat`. Same test.
- **Sending**: the draft is focused, text is typed and `Enter` sends it; the fixture
  provider's "streamed fixture" answer arrives in the message list. Asserted by
  `chat-m017.spec.ts` "the composer still sends from the keyboard".
- The compact controls keep their accessible names, so a screen reader announces
  "New chat", "Search chats" and "Send message" exactly as before.

## Restart evidence

The owner's dev instance was serving the **old** embedded `web/dist` while this work
was in flight. After the gate:

1. `touch crates/eggui-server/src/main.rs && cargo build -p eggui-server` — rebuilt
   **without** `--features test-fixtures`, so the binary the owner runs is the plain
   one. The build ran **after** `npm --prefix web run build`, which the rust-embed
   `#[folder = "../../web/dist/"]` requires.
2. The old process (PID 55414) did not exit on `SIGTERM` within two seconds and was
   stopped with `SIGKILL`. The instance was started again from the same directory with
   the same command — `./target/debug/eggui serve --bind 127.0.0.1:4173` — and is now
   **PID 54073**.
3. `curl http://127.0.0.1:4173/api/v1/healthz` → `{"version":1,"status":"ok"}`, and the
   read-only browser measurement above confirms the new UI is being served.

No data was migrated, no schema moved (still 61), and no owner conversation was touched:
the verification only read the running instance.

## Deviations and out-of-plan fixes

- **The dial's centre shows the token count, not the percentage.** The percentage still
  exists — it is the ring's fill and the last number in the tooltip. Putting the token
  count in the centre is what makes the visible text a substring of the accessible
  name, which is the `label-content-name-mismatch` rule's requirement, and it is what
  the owner asked for ("shown or converted into tokens"). The alternative — keeping the
  percentage in the centre — would leave the axe violation in place.
- **`.context-orb-percent` was renamed `.context-orb-value`** rather than reusing the
  old class for a different meaning. The old name is gone from the stylesheet.
- **The composer web-search control was removed, not the capability.** ADR-0004's
  composer clause is annotated with a status supersede pointer; the ADR is not
  rewritten, per §3 of the planning process.
- **The ContextPanel's "Effective context" row was converted too**, so the panel and the
  dial cannot disagree about the unit. The bot context inspector's byte budgets were
  left as bytes: they are byte budgets.
- **The drawer's `scroll-padding-top` was left alone.** Its arithmetic still resolves
  to the drawer's measured band height, so changing it would have been a no-op dressed
  as a fix.
- **`plans/closure/chat/006/screenshots/*.png` were reverted.** Running
  `sidebar.spec.ts` rewrites that milestone's screenshots; they were restored with
  `git checkout` so another milestone's closure evidence is untouched by this one.

## Known limits

- **The aggregate e2e suite was not re-run for this milestone.** This milestone's
  gate, the sidebar suite and one filtered foundation test were run here, so the
  suite-wide result was unknown at this milestone's close. It was run afterwards, on
  2026-12-02, under [Chat M018](../../implementation/chat/018-context-dial-browser-contract.md);
  its result is recorded in [M018's closure record](../../closure/chat/018-status.md).
- **`foundation.spec.ts` "chat streams durable events, reports provider errors, and
  explicitly stops upstream work" no longer fails — resolved by Chat M018.** The
  cause recorded here was right, and it stays on the record: the dial **does not
  exist yet at that point in that test's flow**. The server reports the context as
  `source: "unavailable"` until a run has measured it, and the dial is rendered only
  when `app.contextKnown` is true, so the assertion was failing with "element(s) not
  found" at line 402. Chat M018 did not move the assertion to manufacture a pass: it
  split the block into the two states the product actually has — no dial before a
  measurement, a token dial after one — and kept every guard the original block held.
- **The three `foundation.spec.ts` failures attributed to the orb's
  `label-content-name-mismatch` axe violation are fixed.** The mechanism claimed here
  was right — the orb's visible text is now inside its accessible name — and the
  aggregate browser suite confirms it: the composer scans clean, and the three named
  tests no longer fail.
- **Token counts are an approximation.** `app.contextTokenLimit` is
  `contextLimitBytes / 4`, so the 900 KiB cap is shown as "230k". The dial rounds the
  same way in its centre, its accessible name and its tooltip, so the three never
  disagree.
- **The dial is still hidden until the first run.** That is pre-existing behaviour and
  this plan does not change it, but the owner should know that a brand-new chat shows
  no dial at all until it has measured a run.
- **The composer was measured with the "Choose a model" hint absent.** With the hint,
  the live instance measures 104 rather than 78. The hint is state-dependent.

## Recommendation

**closed.** All five of the owner's asks are implemented, measured and gated; the
browser evidence carries both screenshots and keyboard operation; the one failure that
remained in the files this work touches was pre-existing, was recorded above with its
cause, and was not manufactured away. The aggregate suite has since been run and the
three named foundation tests re-checked under Chat M018; their result is in
[M018's closure record](../../closure/chat/018-status.md).

## Handoff

- Committed at `f1f9e32` on the owner's instruction. The branch has no upstream, so
  nothing was pushed. The owner also asked for the instance to be reinstalled and
  restarted; that is done and recorded under [Restart evidence](#restart-evidence).
- The owner's dev instance runs the new UI on <http://127.0.0.1:4173> (PID 54073).
- `web/e2e/chat-m017.spec.ts` is the gate to re-run after any future change to the
  band, the composer or the dial. It writes its own measurements, so a regression
  shows up as a number, not a screenshot.
- The aggregate browser suite and the foundation dial assertion were run on
  2026-12-02 under [Chat M018](../../implementation/chat/018-context-dial-browser-contract.md),
  which also corrected a stale Settings-tab locator in the same test. See
  [M018's closure record](../../closure/chat/018-status.md).
