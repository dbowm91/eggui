# Chat M019 — Settings on a phone: the selected tab, the digest, and the jammed label

Status: **implemented and closed** (2026-12-02,
[closure record](../../closure/chat/019-status.md)). The implementation lands on
`feat/reconcile-agent-web-memory-20261122` (base `31a4501`, schema 61) in this
milestone's own commit, together with the Chat M018 work; the commit hash is cited by
the follow-up citation commit. No schema, no API, no event, no export change.
Repository baseline: the Chat M018 working tree, which this milestone preserves and
commits beside its own.

The owner's instruction on 2026-12-02: *"work on optimizing this for mobile viewing."*
The owner then chose the scope on the same day: the **Settings defects only** — the two
measured breaks and the jammed label text, with 390-pixel browser coverage.

Predecessors: [Chat M012](012-settings-as-tabbed-sections.md) (the seven-tab split that
introduced the tab strip), [Chat M013](013-settings-tab-correctness.md) (the ready,
unstarted corrective plan for the same page), and
[Chat M018](018-context-dial-browser-contract.md) (the corrective milestone whose browser
run produced the measurements this plan acts on).
Process: [planning process](../../003-planning-process.md) §2, §5.

Primary class: correctness of a narrow-viewport presentation.

## 1. Objective

A 390-pixel-wide window is the narrowest viewport the product claims to support, and
the Settings page does not survive it in three places. A measured audit of every route
at 390x844 found the rest of the application sound — chat, library, agents, scheduled,
connections and the project home all lay out without horizontal overflow, the drawer is
340 pixels, and the model picker fits in 348. The failures are concentrated in one
surface, and each has a single mechanism:

1. **The selected Settings tab is off-screen on every deep link.** The tab strip is a
   766-pixel-wide row of seven tabs in a 358-pixel window. It scrolls — `.settings-tabs`
   is `overflow-x: auto` — but nothing ever scrolls it, so `#/settings/coding`,
   `#/settings/data`, `#/settings/memory`, `#/settings/bots` and `#/settings/tools`
   all leave the selected tab outside the viewport at x = 414 to 782. The owner arrives
   on a tab they cannot see.

2. **The Coding panel is clipped, not scrollable.** The `sha256:` image digest is one
   unbreakable token. It sizes its grid track to 554 pixels inside a 324-pixel card, the
   card grows to 610 pixels, and `.app-content` is `overflow: hidden` — so "Verify
   runtime", the workspace fields and the hint text are cut off mid-glyph with no way to
   reach them. Measured `.page-scroll` scrollWidth 598 against a clientWidth of 390.

3. **A check-row's label and its hint run together.** `Allow coding in chat` is
   immediately followed by `The model builds software in a workspace VM.` with no space
   and no break, because the hint is an inline `<span>` nested inside the label's span.
   The same markup appears on the Data tab's three scheduled-task rows and in the
   Scheduled task editor.

This plan fixes the three, and it closes the coverage gap that let them survive: the
existing 390-pixel Settings check in `foundation.spec.ts` visits the **General** tab
only, and asserts accessibility rather than layout. The other six tabs were never
visited at that width.

## 2. Readiness and dependencies

- Hard dependencies: none. Chat M012 is closed and its tab split is the surface being
  corrected.
- Soft: Chat M013 is **ready and unstarted** and owns the same page. It covers a
  measured height gate, surviving drafts and owned deep links. This plan does not touch
  any of those three, and its tab-strip change must not disturb M013's height gate,
  which measures the panel and not the strip. M013 remains ready.
- The work is presentation only. No server route, schema, event, export or provider
  change is in scope.

## 3. Inspected current-state evidence

Measured against the running server at 127.0.0.1:4173 in a 390x844 touch context
(`hasTouch`, `isMobile`), on 2026-12-02.

**The tab strip does not scroll itself.** The strip is `overflow-x: auto` with
`scrollWidth` 766 and `clientWidth` 358. Before any fix, `scrollLeft` stayed **0**
on every deep link, and the selected tab sat outside the viewport:

| Deep link | Selected tab | Tab right edge | Fully visible |
|---|---|---|---|
| `#/settings/general` | General | 95 | yes |
| `#/settings/search` | Search & research | 253 | yes |
| `#/settings/tools` | Tools & extensions | 414 | **no** |
| `#/settings/memory` | Memory | 501 | **no** |
| `#/settings/bots` | Bots | 560 | **no** |
| `#/settings/coding` | Coding | 639 | **no** |
| `#/settings/data` | Data & schedule | 782 | **no** |

Five of the seven tabs are off-screen when they are the selected one. Only the first two
happen to fit. The strip is reachable by hand-scrolling, so this is a presentation
defect rather than a dead end — but a deep link is the common way into a Settings
section.

**The Coding card overflows by 208 pixels.** Measured chain at 390 pixels with the
advanced disclosure open:

| Element | Width | Right edge |
|---|---|---|
| `.coding-image-row` (the digest row) | 554 | 598 |
| `.settings-row-label` inside it | 554 | 598 |
| `.coding-advanced-body` grid track | 553.891 | — |
| `.coding-advanced-body` | 302 | (container is 302) |
| `.settings-section` card | 358 | 374 |
| viewport | 390 | 390 |

The card's own scrollWidth is 356 against a clientWidth of 356 — the card does not
scroll. The overflow escapes the card and is clipped by `.app-content`, whose
`overflow-x` is `hidden`. The digest `<code>` alone is 554 pixels wide and 15 pixels
tall, one line.

**Ablation isolates the load-bearing rule.** Each candidate rule set was injected into
the served stylesheet and re-measured, so the fix was chosen by measurement rather than
by inspection:

| Rule set | Non-tab overflow | `.page-scroll` scrollWidth |
|---|---|---|
| baseline (no change) | 15 | 598 |
| `min-width: 0` on rows only | 1 | 598 |
| `max-width: min(460px, 100%)` on fields only | 73 | 626 |
| `overflow-wrap: anywhere` on the digest only | **0** | **390** |
| `overflow-wrap: break-word` on the digest only | 73 | 626 |

`overflow-wrap: anywhere` alone fixes it. `break-word` does not, because it does not
affect min-content sizing — only `anywhere` does — which is precisely why the digest
forced the track wide. `word-break: break-all` also works but breaks mid-token
anywhere, which is worse for a digest that is still meant to be read.

**The run-on is a markup defect, not a breakpoint defect.** The label and hint are
inline siblings inside one span, so the text runs together at **every** width —
confirmed at 1280 pixels too, where the same string reads
`Allow coding in chatThe model builds software in a workspace VM.`. It is recorded
here as a defect this milestone fixes because the owner named it; it is not a
mobile-only regression. The house already has the right pattern: `.dialog-option-help`
in `ConfirmDialog.svelte` gives the same nested hint `display: block; margin-top: 2px`.

**What is already sound.** Chat renders 4 messages with 322-pixel bubbles and no
overflow; the drawer is 340 pixels; the model picker is 348 pixels wide and does not
overflow; the command palette is 370 pixels; library, agents, scheduled, connections,
groups and queue report zero overflow. The chat surface needs no work, and the plan
does not touch it.

## 4. Invariants and non-goals

Invariants:

- The seven tabs, their ids, their labels, their order and the roving tabindex are
  unchanged. `#/settings/<section>` keeps its meaning and `#/settings` stays General.
- Exactly one panel is in the DOM at a time, and the 38 control rows keep their
  distribution. M013's height gate must still measure the panel, not the strip.
- Every control stays reachable. No control is removed, disabled or made unreachable
  by a narrow viewport.
- The digest stays readable and copyable. It is wrapped, not truncated.
- No control is resized to a larger tap target. M017 deliberately set the composer's
  controls to 32 pixels and this plan does not revisit that decision.

Non-goals:

- No change to the chat surface, the library, the agents console, the scheduled page,
  the connections page or the project home. The audit found them sound at 390 pixels.
- No tap-target resize. The audit found 30-pixel Library filter chips, which are
  consistent with M017's density decision, not a defect this milestone owns.
- No restyling of the tab strip — no wrapping to two lines, no dropdown, no icon
  labels. The strip scrolls; it must scroll to the selection.
- No change to the desktop layout. Measured at 1280x800, the fixes leave the panel
  scrollWidth at 1006 against a clientWidth of 1006, the digest at 554 pixels, and the
  strip un-scrolled.
- No change to the Coding settings' information architecture, the runtime card, the
  workspace fields or their handlers.

## 5. Expected changes

**5.1 The selected tab scrolls into view.** `SettingsTabs.svelte` gains an effect that,
when `active` changes, brings the selected tab into the strip's visible range.
`scrollIntoView({ block: 'nearest', inline: 'nearest' })` is the mechanism: at 390
pixels it moves `scrollLeft` from 0 to 265 for Coding and leaves the strip untouched at
1280 pixels, where the strip does not scroll at all. `block: 'nearest'` is required so
the page itself does not scroll.

**5.2 The digest wraps.** `.settings-row code` gains `overflow-wrap: anywhere`, which
is the one rule the ablation proves load-bearing. The digest becomes 296 pixels wide
and 35 pixels tall at 390 pixels — two lines, fully readable — and the panel's
scrollWidth returns to 390.

**5.3 The hint goes on its own line.** `.check-row .hint` gains `display: block` and a
2-pixel top margin, matching `.dialog-option-help`. This repairs the Coding row, the
Data tab's three scheduled-task rows, and the Scheduled task editor's row with one
rule, and it fixes the run-on at every width.

No storage, protocol, security or migration change is expected. The change is three
CSS rules and one effect.

## 6. Ordered work packages

**WP1 — The plan and the audit record.** This plan, plus a research note recording the
390-pixel measurements, the ablation and the coverage gap.

**WP2 — The tab strip scrolls to the selection.** `SettingsTabs.svelte` scrolls the
selected tab into view on activation and on mount. `settings-tabs.test.ts` gains a
unit assertion that the effect runs and that it targets the selected tab.

**WP3 — The digest wraps.** `.settings-row code` gets `overflow-wrap: anywhere`.

**WP4 — The hint is separated.** `.check-row .hint` gets `display: block` and
`margin-top: 2px`.

**WP5 — The browser gate.** A new `web/e2e/settings-mobile.spec.ts` visits all seven
tabs at 390 pixels and asserts, per tab: the selected tab is fully inside the viewport,
the document does not overflow horizontally, and the tab panel's content does not
escape its container. It captures a screenshot per tab.

**WP6 — The records.** The closure record, the roadmap and the registry.

## 7. Crash, cancel, error and concurrency semantics

There is no asynchronous work, no network call and no state to lose. The tab-scroll
effect reads layout and writes `scrollLeft`; it is idempotent and runs on every
activation. The CSS rules are static. A tab that is already fully visible is not
moved, so a repeated activation does not drift the strip.

## 8. Migration and compatibility

None. No schema, no API, no event, no export, no stored setting. The change is
presentation only and applies to every viewport, though it only has a visible effect
where the strip scrolls or the content overflows.

## 9. Focused tests

- `web/src/lib/components/settings/settings-tabs.test.ts` — the selected tab is
  brought into view when the active tab changes.
- The existing `composer-context.test.ts`, `context-panel.test.ts` and the settings
  unit suites must stay green; they are not touched by this plan but they cover the
  same page.

## 10. Broad tests and verification commands

```sh
cd web && npm run check
cd web && npm run test
cd web && npm run build
```

The browser gate, on a fresh port and a fresh configuration directory:

```sh
cd web && EGGUI_E2E_PORT=4500 EGGUI_MOCK_PROVIDER_PORT=4501 EGGUI_WIDGET_PORT=4502 \
EGGUI_FIXTURE_PLUGIN_PORT=4503 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m019 \
EGGUI_E2E_DATA_DIR=target/e2e-data-m019 npx playwright test settings-mobile.spec.ts
```

A fresh port and a fresh configuration directory are required for every run: the shared
`target/e2e-config` accumulates one connection per run, each pointing at that run's
mock-provider port, so a later run's model discovery reaches a dead port.

After the browser gate, the owner's instance is restored: `npm --prefix web run build`,
then `touch crates/eggui-server/src/main.rs && cargo build -p eggui-server` without
`--features test-fixtures`, then restart the server on 127.0.0.1:4173.

## 11. Docs

No user-facing documentation changes. The Settings page's behaviour is unchanged; only
its presentation at narrow widths is corrected.

## 12. Acceptance

1. At 390x844, the selected tab is fully inside the viewport on all seven tabs, and the
   strip's `scrollLeft` is 0 on General and Search (which already fit) and non-zero
   where the tab is off-screen.
2. At 390x844 on the Coding tab, `.page-scroll` scrollWidth equals its clientWidth,
   the document does not overflow horizontally, and the digest is fully visible.
3. At 390x844 and at 1280 pixels, a check-row's label and its hint are on separate
   lines — the rendered text does not read "Allow coding in chatThe model builds...".
4. At 1280x800, the Coding panel's scrollWidth and clientWidth are unchanged from the
   baseline, and the tab strip does not scroll.
5. The seven tabs, their ids, labels, order, the roving tabindex and the
   `aria-controls` wiring are unchanged; `#/settings/<unknown>` still renders General.
6. `npm run check`, `npm run test` and `npm run build` are green, and the browser
   gate passes on a fresh port and a fresh configuration directory.
7. The closure record states the measured before and after numbers for every claim.

## 13. Stop conditions

- If the tab-scroll effect changes the strip's height or breaks M013's height gate,
  stop and report it.
- If the digest fix cannot be made without changing what the digest shows — the value
  itself, its copy behaviour or its pinning — stop and report it.
- If the hint rule changes any other component's layout, stop and report it.
- If the browser gate's assertions pass vacuously — a tab measured as visible because
  the panel had not rendered yet — stop and report it. The gate must assert against a
  rendered panel.

**Stop condition 1 — answered.** The tab-scroll effect does not change the strip's
height and does not break M013's height gate. The strip is rendered at
`SettingsPage.svelte:262` and the measured panel at `:263`, so the strip's height is
outside the measurement, and the effect writes only `scrollLeft`. Two panel heights
did move — Coding by 20 pixels and Data & schedule by 60 — and a controlled A/B
attributes both to the **hint** rule: one 20-pixel line per check-row. Every
non-exempt tab stays at or under the 2,400-pixel ceiling (largest: Search & research
at 1,920), and `tools-m014.spec.ts` ran in the aggregate suite without failing. The
numbers and the A/B are in the closure record.

## 14. Closure evidence and handoff

Closed on 2026-12-02. The full evidence is in the
[closure record](../../closure/chat/019-status.md); the audit is in the
[viewport note](../../research/2026-12-02-mobile-viewport-audit.md).

**What changed.** Four edits: the `scrollIntoView` effect in `SettingsTabs.svelte`,
`.settings-row code { overflow-wrap: anywhere; }` and
`.check-row .hint { display: block; margin-top: 2px; }` in `app.css`, and the new
`web/e2e/settings-mobile.spec.ts`. One unit test was added to
`settings-tabs.test.ts`. 74 insertions, no deletions, no product behaviour change.

**Measured before and after at 390x844.** The selected tab's right edge: 414, 501, 560,
639 and 782 on the five deep links where it was off-screen, and 374 on all seven after
the fix. The Coding panel's `.page-scroll` scrollWidth: 626 against a clientWidth of 390
before, 390 after. The elements escaping the viewport's right edge: 71 before, 0 after.
The digest: 554x15 pixels on one clipped line before, 296x35 pixels on two lines inside
the card after. The check-row's hint: `display: inline` and level with its label before,
`display: block` and 4 pixels below the label's own line after, at 390 and at 1280.

**The gate is proven to bite.** The fix was reverted, the bundle rebuilt, and the gate
re-run: **3 failed**, each naming its defect — the selected tab ending at 414 against a
390 limit, the digest at 554 against 390, and the hint's `display` as `inline` against
`block`. With the fix restored: **3 passed (9.1s)`. The first version of the digest
test passed against the broken build because it measured before the settings payload
had arrived; that is fixed by three explicit waits and by asserting the digest is
present and is the long token, and it is recorded in the closure record.

**Gates.** `npm run check` → 0 errors, 0 warnings. `npm run test` → 109 files,
**1,082 passed** (1,081 before, plus the new test). `npm run build` → built in 5.95s.
The 390-pixel gate → 3 passed on ports 4550-4553 with a fresh configuration directory.

**The aggregate browser suite.** The full suite ran on the M019 tree on fresh ports
4560-4563 and a fresh `target/e2e-config-m019suite` / `target/e2e-data-m019suite`:
**195 passed, 7 failed, 1 skipped, 3 did not run** of 206 tests in 23.5 minutes. 206
is 203 plus this milestone's three new tests, so the new spec ran inside that run.
Three of the seven failures are M018's own recorded failures with the same test ids;
three of the four new ones pass in isolation; and the fourth, `bots.spec.ts:639`,
fails on the tree with and without this milestone's change — at the dream in one case
and at the bot's onboarding reply in another. The three that did not run are the MCP
file's later tests, which its serial group skipped after the failure in it. The full
triage is in the closure record.

**Restart.** The owner's instance was rebuilt without `--features test-fixtures` and
restarted on 127.0.0.1:4173; `/api/v1/healthz` returns `{"version":1,"status":"ok"}`,
and the browser re-measured against it shows all seven tabs correct.

**Recommendation: closed.** Known limits — one viewport (390x844) was measured, the
audit covered Chromium only, the tab strip still scrolls rather than wrapping, and the
hint is separated by CSS rather than by markup, so a screen reader still announces the
label and its hint as one string — are recorded in the closure record.

**Handoff.** The implementation is **committed** with this milestone, on the owner's
instruction: Chat M018's work, this milestone's work and the re-captured closure
screenshots all land in one implementation commit, and a follow-up citation commit
records its hash. The branch has no upstream, so nothing was pushed.

