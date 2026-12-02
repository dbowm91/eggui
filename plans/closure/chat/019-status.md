# Chat M019 — Settings on a phone: the selected tab, the digest, and the jammed label

Status: **implemented and closed** (2026-12-02). The implementation is committed at
`03650e1` on `feat/reconcile-agent-web-memory-20261122` (base `31a4501`, schema 61),
together with the Chat M018 work. No schema, no API, no event, no export change.

The owner's instruction on 2026-12-02: *"work on optimizing this for mobile viewing."*
The owner then chose the scope the same day: the **Settings defects only** — the two
measured breaks and the jammed label text, with 390-pixel browser coverage.

Plan: [the M019 plan](../../implementation/chat/019-settings-mobile-viewing.md).
Audit: [the 2026-12-02 viewport audit](../../research/2026-12-02-mobile-viewport-audit.md).

Implementation commit: `03650e1`, on branch `feat/reconcile-agent-web-memory-20261122`,
base `31a4501`, schema 61. The branch has no upstream, so nothing was pushed.

## What was actually wrong

A measured audit of every route at 390x844 found the application broadly sound and the
failures concentrated in one surface. The chat workspace renders 4 messages with
322-pixel bubbles, the drawer is 340 pixels, the model picker is 348 pixels, and the
library, agents, scheduled, connections, groups and queue all report zero horizontal
overflow. **The chat surface needed no work.**

Settings had three defects, each with a single mechanism.

**1. The selected tab was off-screen on every deep link.** The tab strip is a
766-pixel row of seven tabs in a 358-pixel window. It scrolls — `.settings-tabs` is
`overflow-x: auto` — but nothing scrolled it, so `scrollLeft` stayed **0** and the
selected tab sat outside the viewport:

| Deep link | Selected tab | Right edge (before) | Visible (before) | Right edge (after) | Visible (after) |
|---|---|---|---|---|---|
| general | General | 95 | yes | 95 | yes |
| search | Search & research | 253 | yes | 253 | yes |
| tools | Tools & extensions | 414 | **no** | 374 | yes |
| memory | Memory | 501 | **no** | 374 | yes |
| bots | Bots | 560 | **no** | 374 | yes |
| coding | Coding | 639 | **no** | 374 | yes |
| data | Data & schedule | 782 | **no** | 374 | yes |

Five of the seven tabs were unreachable on sight.

**2. The Coding panel was clipped, not scrollable.** The `sha256:` image digest is one
unbreakable token. It sized its grid track to 553.891 pixels inside a 324-pixel body; the
`.coding-image-row` measured 554 pixels and the card 610 pixels in a 390-pixel window.
The card's own scrollWidth equalled its clientWidth (356 = 356), so the card did not
scroll — the overflow escaped and `.app-content` (`overflow-x: hidden`) clipped it.
"Verify runtime", the workspace fields and the hint text were cut off mid-glyph.
Measured `.page-scroll` scrollWidth **626** against a clientWidth of **390**, with
**71** elements reaching past the viewport's right edge.

**3. A check-row's label and its hint ran together.** The hint is an inline `<span>`
nested inside the label's span, so the rendered text read
`Allow coding in chatThe model builds software in a workspace VM.` — no space, no
break. **This reproduces at 1280 pixels too**, so it is a markup defect at every width,
not a mobile regression; it is recorded here because the owner named it.

## The four changes

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/components/settings/SettingsTabs.svelte` | A `$effect` scrolls the selected tab into the strip's visible range with `scrollIntoView({ block: 'nearest', inline: 'nearest' })`. `block: 'nearest'` keeps the page itself still. |
| 2 | `web/src/app.css` | `.settings-row code { overflow-wrap: anywhere; }` — the digest and any other long token in a settings row may break. |
| 3 | `web/src/app.css` | `.check-row .hint { display: block; margin-top: 2px; }` — the hint takes its own line, matching the house's existing `.dialog-option-help`. |
| 4 | `web/e2e/settings-mobile.spec.ts` (new) and `web/src/lib/components/settings/settings-tabs.test.ts` | A 390-pixel browser gate over all seven tabs, and a unit assertion that the effect scrolls the selected tab. |

No other product file changed. The diff is 74 insertions across three files, plus the
new spec.

## Why the fix is what it is

The CSS was chosen by **ablation**, not by inspection. Each candidate rule set was
injected into the served stylesheet through Playwright's route interception and
re-measured. The page's Content Security Policy forbids inline styles, so an injected
sheet has to arrive as the real stylesheet.

| Rule set | Non-tab overflow | `.page-scroll` scrollWidth |
|---|---|---|
| baseline | 15 | 598 |
| `min-width: 0` on rows | 1 | 598 |
| `max-width: min(460px, 100%)` on fields | 73 | 626 |
| `overflow-wrap: break-word` on the digest | 73 | 626 |
| `word-break: break-all` on the digest | **0** | **390** |
| `overflow-wrap: anywhere` on the digest | **0** | **390** |

`overflow-wrap: anywhere` alone is enough and is the better of the two working rules.
`break-word` does not work at all, because it does not affect min-content sizing, and
that is precisely why the digest forced its track wide. `break-all` works but breaks
the digest at any character rather than only where it must.

The effect uses the **optional call** `selected?.scrollIntoView?.(...)`, matching
`LibraryPage.svelte:45`. jsdom has no `scrollIntoView`, and the unguarded form threw
across 25 tests in two files.

## The panel heights, and M013's ceiling

The plan's first stop condition is about the tab strip and M013's height gate, so it
is answered with a measurement rather than an assertion. The strip is a **sibling** of
the measured panel — `<SettingsTabs>` is rendered at `SettingsPage.svelte:262` and
`#settings-panel` at `:263` — and the effect writes only `scrollLeft`. The strip's
own height cannot enter the measurement.

Two panel heights did move, and they belong to the **hint** rule, not to the tab
effect. `web/e2e/tools-m014.spec.ts` rewrites
`plans/closure/chat/014/panel-heights.json` on every run, and the M019 aggregate run
left these values:

| Tab | Before (HEAD) | After | Change | Ceiling |
|---|---|---|---|---|
| general | 715 | 715 | 0 | 2,400 |
| search | 1,920 | 1,920 | 0 | 2,400 |
| tools | 644 | 644 | 0 | 2,400 |
| memory | 2,310 | 2,403 | +93 | exempt |
| bots | 1,317 | 1,317 | 0 | 2,400 |
| coding | 1,216 | 1,236 | **+20** | 2,400 |
| data | 1,277 | 1,337 | **+60** | 2,400 |

The attribution is measured, not inferred. The `.check-row .hint` rule was patched back
to `display: inline` through the same route interception the ablation used, and the
panels were re-measured on the running instance at 1280 × 800:

| Tab | With the hint rule | Without it | Difference |
|---|---|---|---|
| coding | 1,263 | 1,243 | **+20** |
| data | 1,337 | 1,277 | **+60** |

One check-row's hint on its own line is one 20-pixel line, and `SettingsPage.svelte`
carries five check-row labels — one on the Coding tab and three on the Data tab — so
+20 and +60 are exactly what the rule predicts. Every other tab is unchanged.

**The ceiling still holds.** M013's documented ceiling is 2,400 pixels for every tab
except Memory, whose height is the owner's own memory rows. The largest measured tab
is Search & research at 1,920; Coding is 1,236 and Data & schedule is 1,337. Memory
is 2,403 and is the exempt tab — the same movement M018's record documents ("M014's
Memory panel moved from 2,310 to 2,403 at 1280 × 800, which is the documented,
ceiling-exempt tab"), because other specs write memory rows first.
`tools-m014.spec.ts` ran in the M019 aggregate suite and did not fail, which is the
gate's own verdict on these numbers.

The 390-pixel file is **recorded, not gated** — that spec asserts only that each
height is greater than zero — and the M019 run left coding at 2,342, data at 2,285,
search at 2,915 and Memory at 3,918. The 390 numbers move for reasons this milestone
does not own: the same A/B on the running instance measured the hint rule's
contribution at 390 pixels as −4 on Coding and +9 on Data, and the digest wraps to a
second line at that width (+20) because it no longer fits on one. The Coding panel's
+52 and the Data panel's −70 are therefore not attributed to this milestone's rules by
measurement, and the Memory tab's +241 is the stored memory rows again.

## Requirements to evidence

| Requirement | Evidence | Status |
|---|---|---|
| The selected tab is visible on all seven tabs at 390px | The gate visits each tab, asserts the selected tab's box ends inside the viewport, and asserts the document does not overflow. Measured after: right edge 374 or less on every tab. | **MET** |
| The Coding panel does not overflow at 390px | `.page-scroll` scrollWidth 626 → **390**, equal to its clientWidth; the element sweep reports **0** escapes, down from 71. | **MET** |
| The digest stays readable | 554x15 pixels, one clipped line → **296x35** pixels, two lines inside the card. The digest's text is unchanged. | **MET** |
| A label and its hint are on separate lines | The hint's top is 4 pixels below the label text's bottom at 390px and at 1280px. | **MET** |
| The desktop layout is unchanged | At 1280x800 the panel's scrollWidth and clientWidth are both 1006, the strip does not scroll (`scrollLeft` 0), and the digest stays 554 pixels. | **MET** |
| The seven tabs, their ids, labels, order and roving tabindex are unchanged | `settings-tabs.test.ts` still asserts the seven ids in order, the single selection and the single `tabindex="0"`; the new test asserts the same. | **MET** |
| The unit and type gates are green | `npm run check` → 0 errors, 0 warnings; `npm run test` → **109 files, 1,082 passed**. | **MET** |
| The browser gate is load-bearing | Proven by falsification — see below. | **MET** |
| The aggregate browser suite's real result is recorded and every failure triaged | See [The aggregate browser suite](#the-aggregate-browser-suite): **195 passed, 7 failed, 1 skipped, 3 did not run** of 206, with each failure compared against M018's recorded set, the four new ids re-run in isolation, and the one that fails in isolation triaged by a controlled A/B against the tree without this milestone's change. | **MET** |
| M013's height gate is not broken and the plan's first stop condition is not tripped | The strip is a sibling of `#settings-panel`, so its height is outside the measurement, and the effect writes only `scrollLeft`. The two panels that moved are the hint rule, measured at +20 (coding) and +60 (data), and every non-exempt tab stays at or under 2,400 (largest: search 1,920). See [The panel heights, and M013's ceiling](#the-panel-heights-and-m013s-ceiling). | **MET** |

## The gate is proven to bite

A gate that cannot fail proves nothing, so the fix was **reverted** and the gate re-run
against the negative build, then restored.

**Without the fix — 3 failed:**

```
✘ every settings tab shows its selected tab inside the viewport
    Error: the selected tab must end inside the viewport on tools
    Expected: <= 390    Received: 414.078125
✘ the coding panel keeps a long digest inside the viewport
    Error: the digest must fit its container
    Expected: <= 390    Received: 554
✘ a check-row label and its hint are on separate lines
    Error: expect(received).toBe(expected)
    Expected: "block"   Received: "inline"
3 failed
```

**With the fix — 3 passed:**

```
✓ every settings tab shows its selected tab inside the viewport (757ms)
✓ the coding panel keeps a long digest inside the viewport (477ms)
✓ a check-row label and its hint are on separate lines (273ms)
3 passed (9.1s)
```

### A vacuous pass, found and closed

The first version of the digest test **passed against the broken build**. The reason was
the test's own fault, and it is worth recording because it is the exact failure mode
the plan's stop conditions name.

The coding rows are rendered from the settings payload, so on a fresh page the panel is
empty until that payload arrives. The test waited for the tabpanel and the heading,
neither of which waits for the payload, and then measured — against a panel that did
not yet contain the digest. Measured directly: at the moment the test measured,
`digestPresent` was **false** and the digest's width was **0**. There was no overflow
to find, so the test passed.

The fix is three waits, and the gate now asserts the digest is really present and
really the long token:

- wait for `#settings-row-coding-runtime`, which only exists once the payload has
  arrived;
- open the disclosure and wait for the digest to have a non-zero box, since a closed
  `<details>` does not lay its content out;
- assert the digest's text matches `/^sha256:[0-9a-f]{64}$/` and that its width is
  within the viewport.

With those, the negative build fails on `the digest must fit its container` with
**554** against the 390-pixel limit.

## The browser gate

```sh
cd web && EGGUI_E2E_PORT=4550 EGGUI_MOCK_PROVIDER_PORT=4551 EGGUI_WIDGET_PORT=4552 \
EGGUI_FIXTURE_PLUGIN_PORT=4553 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m019c \
EGGUI_E2E_DATA_DIR=target/e2e-data-m019c npx playwright test settings-mobile.spec.ts
```

Result: **3 passed (9.1s)**. Screenshots in
[`plans/closure/chat/019/screenshots/`](019/screenshots) — one per tab, plus the coding digest and the coding
label.

A fresh port and a fresh configuration directory are required for every run: the shared
`target/e2e-config` accumulates one connection per run, each pointing at that run's
mock-provider port, so a later run's model-discovery request reaches a dead port.

## The other gates

```sh
cd web && npm run check   # 0 errors, 0 warnings
cd web && npm run test    # 109 files, 1,082 passed
cd web && npm run build   # built in 5.95s
```

The unit suite gained one test: **1,081 → 1,082**. It asserts that the selected tab is
scrolled into view on activation and on a change of the active tab, with
`block: 'nearest'` and `inline: 'nearest'`, and that a tab which is not selected is
never the one scrolled.

## The aggregate browser suite

The full suite ran on the M019 tree, on fresh ports and a fresh configuration and data
directory:

```sh
cd web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
/Users/davidbowman/.minimax/bin/mavis-trash --rm-compatible -rf \
  ../target/e2e-config-m019suite ../target/e2e-data-m019suite
EGGUI_E2E_PORT=4560 EGGUI_MOCK_PROVIDER_PORT=4561 EGGUI_WIDGET_PORT=4562 \
EGGUI_FIXTURE_PLUGIN_PORT=4563 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m019suite \
EGGUI_E2E_DATA_DIR=target/e2e-data-m019suite npx playwright test
```

**195 passed, 7 failed, 1 skipped, 3 did not run** of **206** tests, in **23.5
minutes**. The suite's directory was created at 19:19:00 and last written at 19:42:27,
which is the 23 minutes 27 seconds the run reports.

**206 is 203 + 3.** M018 recorded 203 tests; this milestone adds the three new
390-pixel tests. The count is the evidence that the new spec ran inside that suite:
the run's own `.last-run.json` names ten test ids — the seven failures and the three
that did not run — and none of them is a `settings-mobile` test. The M019
screenshots are stamped 19:41:14 to 19:41:16, inside the run's window.

### The failure set, against M018's

Three of the seven are M018's own failures, with the same test ids and the same
errors:

| # | Test | M018 | M019 | In isolation | Verdict |
|---|---|---|---|---|---|
| 1 | `agents-delegation-cycle.spec.ts:331` | fail | fail | not re-run | pre-existing, unchanged |
| 2 | `agents-queue-actions.spec.ts:168` | fail | fail | not re-run | pre-existing, unchanged |
| 3 | `pets.spec.ts:400` | fail | fail | not re-run | pre-existing, unchanged |
| 4 | `attachments-m004.spec.ts:319` | — | fail | **pass, 2.0 s** | order- or state-dependent |
| 5 | `bots.spec.ts:733` | — | fail | **pass, 14.3 s** | order- or state-dependent |
| 6 | `mcp.spec.ts:185` | — | fail | **pass, 3.9 s** | order- or state-dependent |
| 7 | `bots.spec.ts:639` | — | fail | **fail** | flaky on both trees — see the A/B below |

M018's other two failures, `attachments.spec.ts:71` and `bots.spec.ts:195`, **passed**
in this run. The failure set moves between runs, exactly as M018's record and
`016-status.md` say. Four ids are new to the set, and none of them is a
Settings-layout failure or caused by this milestone.

### The three that did not run

They are `mcp.spec.ts:293`, `mcp.spec.ts:335` and `mcp.spec.ts:395` — the three tests
that follow the failing `mcp.spec.ts:185` in the same file. `mcp.spec.ts:18` is
`test.describe.configure({ timeout: 150_000, mode: 'serial' })`, and in a serial group
a failure skips the rest of the group, which Playwright reports as "did not run"
rather than as skipped or failed.

The consequence is a **coverage gap**, not a new defect: that run's assertions that
no MCP child process survives a run, that a crashed server leaves no child process,
and that a loopback server never logs the auth header were not exercised. The next
milestone should run that file on its own.

### What the four new failures actually are

The three that pass in isolation were re-run on fresh ports 4570-4573 and a fresh
`target/e2e-config-m019iso` / `target/e2e-data-m019iso`:

```sh
cd web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
/Users/davidbowman/.minimax/bin/mavis-trash --rm-compatible -rf \
  ../target/e2e-config-m019iso ../target/e2e-data-m019iso
EGGUI_E2E_PORT=4570 EGGUI_MOCK_PROVIDER_PORT=4571 EGGUI_WIDGET_PORT=4572 \
EGGUI_FIXTURE_PLUGIN_PORT=4573 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m019iso \
EGGUI_E2E_DATA_DIR=target/e2e-data-m019iso npx playwright test \
  attachments-m004.spec.ts bots.spec.ts mcp.spec.ts \
  --grep 'an image-only chat receives no file tools|a continuity rewrite keeps the previous note|a dream proposes a memory change|the server manager approves two tools'
```

**3 passed, 1 failed** in 55.2 s:

- `attachments-m004.spec.ts:319` — the failure was inside the spec's `capturedWhen()`
  helper: an `expect.poll` with a 20-second timeout waiting for the mock provider to
  have recorded the request carrying the image part. The chip, the send and the
  answer all completed; the captured request never arrived. In isolation the whole
  test passes in 2.0 seconds.
- `bots.spec.ts:733` — the dream's memory proposal never appeared. In isolation the
  whole test passes in 14.3 seconds.
- `mcp.spec.ts:185` — the assistant message stayed a `streaming-message` with the
  body "Working · <1s" for 60 seconds. Everything before it in that test passed:
  the server was added through the page, and both tools were listed and approved, so
  the Settings page and the MCP panel itself rendered correctly under this
  milestone's change. In isolation the whole test passes in 3.9 seconds.

`bots.spec.ts:639` is the one that fails in isolation too, so it was triaged against
the tree without this milestone's change.

### The controlled A/B for `bots.spec.ts:639`

The test failed in the aggregate run at `bots.spec.ts:658`, waiting 90 seconds for
the continuity note "The owner works on compilers" while the panel still read
"Continuity note v0 · Never dreamed". The same command was run twice on each side,
with the two product files reverted to `HEAD` by `git checkout` and the bundle
rebuilt for the negative side.

| Side | Command | Result |
|---|---|---|
| **Without M019** | `git checkout -- web/src/app.css web/src/lib/components/settings/SettingsTabs.svelte && npm --prefix web run build`, then `npx playwright test bots.spec.ts --grep 'a continuity rewrite keeps the previous note' --repeat-each=2` on ports 4580-4583 with `target/e2e-config-m019neg3` / `target/e2e-data-m019neg3` | **1 failed, 1 passed** (2.3 m) — the failure at `bots.spec.ts:658`, the same assertion, the same "Never dreamed" panel |
| **With M019** | the same command on ports 4590-4593 with `target/e2e-config-m019pos` / `target/e2e-data-m019pos` | **2 passed** (1.6 m) |

The files were restored byte-identically — `shasum -a 256` matched before and after
the A/B — and the rebuilt bundle was checked to contain `overflow-wrap:anywhere`,
`.check-row .hint{display:block;margin-top:2px}` and the `scrollIntoView` effect.

Across every sample of this test taken during this work, the **M019** tree failed 1 of
3 and the **pre-M019** tree failed 1 of 2. The failure point moves between runs — the
aggregate run and the negative run failed at the dream, the positive isolation run
failed earlier, at the bot's onboarding reply in `bindModel` — so the test is flaky
against the mock provider's dream and onboarding sequences. The counts are small and
are reported as counts, not as a rate. The direction is what matters: the tree
**without** this milestone's change failed the assertion the aggregate run failed at,
and the tree **with** it did not.

## Restart evidence

The owner's instance was rebuilt with the new bundle and restarted:

```sh
npm --prefix web run build                       # built in 6.54s on the final rebuild
touch crates/eggui-server/src/main.rs && cargo build -p eggui-server
./target/debug/eggui serve --bind 127.0.0.1:4173
curl -s http://127.0.0.1:4173/api/v1/healthz    # {"version":1,"status":"ok"}
```

The server runs as PID 30220 on 127.0.0.1:4173 with the non-fixtures binary, which
was rebuilt again after the aggregate-suite triage, because every browser run's web
server rebuilds `target/debug/eggui` **with** `--features test-fixtures`. The rebuilt
binary contains no `EGGUI_TEST_PROVIDER_KEY` string. The browser was re-measured
against the running instance at 390x844 after that final restart: the selected tab's
right edge is 95, 253, 374, 374, 374, 374 and 374 on the seven tabs, every tab reports
`.page-scroll` scrollWidth 390 against a clientWidth of 390 with **0** elements past
the viewport's right edge, the digest is 296x35 pixels, and the check-row's hint is
`display: block` and 4 pixels below its label.

## Known limits

- **The audit covered one viewport.** 390x844 is the iPhone-class width, and it is the
  only narrow width the plan claims. 320, 360, 412 and 430 pixels were not measured.
  The changes are not width-specific, but neither are they proven at every width.
- **The chat surface was audited, not changed.** It measured sound at 390 pixels, so
  the plan left it alone. That is an audit result, not a guarantee.
- **The run-on is fixed by CSS, not by markup.** `.check-row .hint` is now a block
  everywhere. The markup still nests the hint inside the label's span, so a screen
  reader announces the label and its hint as one string. The house's
  `.dialog-option-help` already works the same way, so this follows the existing
  pattern rather than departing from it.
- **The tab strip still scrolls.** Seven tabs do not fit in 358 pixels, and the strip
  remains a horizontal scroller. It now scrolls to the selection, which is the fix, but
  a two-row or dropdown tab strip would show every tab at once. That is a design
  change this milestone does not own.
- **Chromium only.** Every measurement and every gate is Chromium. No Firefox or Safari
  evidence exists.
- **Chat M013 remains ready and unstarted.** It owns the height gate, the surviving
  drafts and the owned deep links on the same page. This milestone's tab change does
  not disturb its height gate: the strip is a sibling of the measured panel and the
  effect writes only `scrollLeft`. The hint rule does move two panels — Coding by 20
  pixels and Data & schedule by 60, one line per check-row — and every non-exempt tab
  stays under the 2,400 ceiling. M013 still owns the ceiling itself.
- **The aggregate browser suite is not green, and no claim is made that it is.** 7 of
  206 tests fail and 3 did not run. Three failures are M018's own; three of the four
  new ones pass in isolation; the fourth is flaky on the tree with and without this
  milestone's change. The three that did not run are the MCP file's later tests,
  which its serial group skipped after the failure in it — a coverage gap the next
  milestone should close by running `mcp.spec.ts` on its own.

## Recommendation

**closed.** All three defects are fixed, each with a measured before and after, the
browser gate is proven to fail without the fix, the desktop layout is unchanged, and
the unit and type gates are green. The one thing this record cannot claim is that the
aggregate browser suite is green: 7 of 206 tests fail and 3 did not run. That failure
set is triaged above — three failures are M018's own, three of the four new ones
pass in isolation, and the fourth is flaky on the tree with and without this
milestone's change. The next milestone must not claim a green aggregate until the
MCP file's later tests are re-run and the pre-existing failures are addressed.

## Handoff

- The implementation is **committed** at `03650e1`, on the owner's instruction. The
  Chat M018 work, this milestone's work and the re-captured closure screenshots from
  the browser runs all land in that one implementation commit. The branch has no
  upstream, so nothing was pushed.
- The next milestone must not claim a green aggregate browser suite. It should run
  `mcp.spec.ts` on its own first: the serial group skipped that file's last three
  tests after the failure in it, so its later assertions were never exercised in the
  M019 run.
- If the owner later wants the whole application audited at more narrow widths, the
  audit note's method — measure, isolate, ablate — is the pattern to follow.
