# Chat M029 — The phone's page list must use the height it freed, and the desktop frame must show the pages

Status: **closed**. Chat M028 put the page list on the phone in place of the editor's empty canvas,
and the owner's review of it on 2026-12-09 found three things: the list stops **41.62** pixels short
of the page's content edge, the desktop half of the gate asserts nothing about content and takes its
frame before the tree has loaded, and the M028 record says four things that are not true.

Plan: [the M029 plan](../../implementation/chat/029-space-phone-list-height-and-desktop-evidence.md).

Implementation commit: `6fa3140` (`fix(web): give the phone's page list the height it freed (M029)`),
on branch `feat/reconcile-agent-web-memory-20261122`, on top of `999ae23` (the M028 record's
corrections). The branch has no upstream, so nothing was pushed.

## What changed

One source file and one gate in the implementation; the M028 record, this record, the plan, the
registry and the roadmap in the docs. The server, the store, the schema, the API, the events and the
export format are untouched.

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/components/space/SpacePage.svelte` | While no page is open on a phone the content takes the height the toolbar and the **Pages** control gave back — `height: auto; flex: 1` in the ≤ 640-pixel block (`:534`). The with-a-page state keeps its fixed height and the desktop is untouched. |
| 2 | `web/e2e/space-phone-list.spec.ts` | The phone case holds the list to the content's edge (`:70`-`:89`); the desktop case waits for the pages it seeded and asserts them in the column before it takes its frame (`:228`-`:231`); the frames go to this milestone's own directory (`:18`). |
| 3 | `plans/closure/chat/028-status.md` | Four of the M028 record's statements corrected in place: the gate count, the evidence matrix's line references, the isolation claim and the desktop frame's caption. |
| 4 | `plans/closure/chat/029-status.md` | New: this record. |
| 5 | `plans/closure/chat/029/screenshots/` | New: the milestone's three frames. |

## The defect

### 1. The list stopped short of the bottom of the screen

Measured in a real Chromium against the live instance at 390 by 844, with pages seeded and no page
open:

| Measurement | Before | After |
|---|---|---|
| The list's box, bottom edge | y = **791.78** | y = **833.41** |
| The content's bottom edge | y = **792.78** | y = **834.41**, the page's content edge |
| The band between the content's edge and the page's content edge | **41.62** pixels | **0** |
| The space under the list, to the viewport bottom | **52.22** pixels | **10.59** pixels — the page's 9.6 of padding and the content's 1-pixel border |
| The list's height | **666** pixels | **707.63** pixels |

The band is new in M028. Re-measured in the same live page by putting the toolbar and the **Pages**
control back and hiding the inline list — the exact DOM M028 replaced — the content's bottom edge was
y = **834.41** and the space under it **9.59** pixels, the page's padding alone.

The cause is a formula that did not follow the change. `.space-content` is
`height: calc(100dvh - 11rem)`, a constant sized for a phone that always showed the toolbar and the
**Pages** control. M028 removed both from the no-page state and left the formula alone, so the 112
pixels they gave back fell on the floor.

### 2. The desktop half of the gate asserted nothing about content

`loadPages()` is asynchronous. The desktop case took its frame straight after three visibility
assertions: the tree count is **0** right after `goto` and still **0** after 200 milliseconds, and
**17** after 2.7 seconds. The committed frame therefore reads **Pages 0 / No pages yet**, and a desktop
tree that stopped populating would still have passed the gate.

### 3. The M028 record said four things that are not true

1. *One source file, one new gate and six corrected gates.* The commit `6f7a5ad` touched seven files:
   one source file, one **new** gate and **five** corrected gates.
2. *Six of its thirteen evidence rows cite a line that does not hold the cited assertion.* Every row's
   reference was re-derived: six of the old ones pointed at a line that holds no assertion of the kind
   the row claims, and five more pointed at a case's declaration rather than at the assertion inside it.
3. *The broad set's one failure passes in isolation (twice here).* The two logs it cited were the
   foundation spec **on this build** (32 passed, 1 failed) and the whole spec on the pre-M028 build
   (33 passed). Neither is an isolation run.
4. *The desktop frame.* The frame is evidence that the column is there, not of what is in it, and the
   record did not say so.

## Why the original tests missed it

**The band was never a target.** M028's gate measured the list's width, its rows' height, the one
visible **New page** action, the editor's absence, the list's scroll under a real touch gesture and
the desktop's column. It never measured where the list's box *ended*. The audit reports overflow,
clipping and target size; a gap is none of the three. Nothing overflows, nothing is clipped, and the
space below the list is not a control.

**The desktop frame was captured before the list loaded.** Visibility was the only assertion, so an
empty column was accepted as evidence that *the column is there*.

**The record's statements were checked against their artifacts, not against their sources.** The gate
count, the line references and the isolation claim were each read back from the commit and the logs,
and each was wrong.

## Requirements and evidence

| Requirement | Evidence | Status |
|---|---|---|
| With no page open on a phone, the list reaches the content's edge | The gate measures the list's bottom against the page's padding and the content's border, both taken from the computed style (`web/e2e/space-phone-list.spec.ts:70`-`:89`); measured on the live instance: the list's bottom y = **833.41**, the content's bottom y = **834.41**, the band **0**. | Implemented |
| The band is gone | The same gate against the **M028 build**: **1 failed, 6 passed** — the phone case fails on the content-edge assertion with a **41.62**-pixel band (`target/e2e-m029-bite.log`). | Proven |
| The with-a-page state is unchanged | Measured on the live instance with a page open: the editor at **300.97**, the content from **299.97** to **683.97**, the toolbar at 68 pixels and the **Pages** control at 44 — the numbers M028 recorded. | Unchanged |
| The desktop is unchanged | The gate asserts the tree keeps its column, the phone's list stays out of the layout and the editor keeps its empty canvas at 641, 1000 and 1440 pixels (`:222`-`:224`); the frame shows the column. | Implemented |
| The desktop case holds its evidence | The desktop case waits for a page it seeded and asserts it in the column (`:228`-`:231`); the frame it takes shows the seeded pages, not *Pages 0 / No pages yet*. | Implemented |
| The M028 record says five corrected gates | `git show --stat 6f7a5ad`: seven files — one source file, one new gate, five corrected gates. | Corrected |
| Every evidence row cites the line that holds its assertion | Ten rows re-derived against the file as committed in `6f7a5ad`; the matrix now names that version. | Corrected |
| The isolation claim names a run that exists | `target/e2e-m029-foundation-iso1.log` and `target/e2e-m029-foundation-iso2.log`: the foundation spec alone, twice, **33 passed** each (1.8m). | Proven |
| The desktop frame's caption says what the frame carries | The M028 frame table now says the frame was taken before the tree loaded and names M029's frame as the one that shows the pages. | Corrected |
| The web unit gates pass | `npm run check`: 0 errors, 0 warnings; `npm run test`: 131 files, **1205 passed**; `npm run build`: exit 0. | Passed |
| The Space suites with the M027 and M028 gates pass | **20 passed** (43.1s): `space-phone-list`, `space-phone-pages`, `mobile-styling`, `space-phone-order`, `space-reading-order`, `space-m001`. | Passed |
| The broad browser set | The M028, M027 and M026 gates, the Space suites, settings, tasks, sidebar, milestones, foundation, scheduled, library and memory: **101 passed, 0 failed** (4.7m). The M028 record's one failure — `foundation.spec.ts:800` — did not recur, and the spec also passes in isolation twice. | Passed |
| The matched-pair audit | Run back to back on the same instance, before and after: **189 findings over 30 route/viewport pairs** both times, and `diff` is empty. No finding was added and none was removed. | Passed |

## Exact commands and results

```sh
cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH

# The web unit gates.
npm run check
npm run test
npm run build

# The server embeds web/dist at compile time, so the bundle has to be rebuilt
# into the binary before a gate sees it.
cd /Users/davidbowman/projects/eggui
cargo build -p eggui-server --features test-fixtures

# The M029 and M028 gates with the corrected Space gates.
EGGUI_E2E_PORT=4720 EGGUI_MOCK_PROVIDER_PORT=4721 EGGUI_WIDGET_PORT=4722 \
EGGUI_FIXTURE_PLUGIN_PORT=4723 EGGUI_E2E_DATA_DIR=target/e2e-data-m029 \
EGGUI_E2E_CONFIG_DIR=target/e2e-config-m029 \
npx playwright test space-phone-list.spec.ts space-phone-pages.spec.ts mobile-styling.spec.ts \
  space-phone-order.spec.ts space-reading-order.spec.ts space-m001.spec.ts --reporter=list

# The same gate against the M028 build, to show the new assertion bites. The
# source is taken with `git show`, so the index stays empty; `git checkout`
# would stage the reverted file.
git show 999ae23:web/src/lib/components/space/SpacePage.svelte > web/src/lib/components/space/SpacePage.svelte
npm run build && cargo build -p eggui-server --features test-fixtures
npx playwright test space-phone-list.spec.ts --reporter=list

# The foundation spec in isolation, twice, to source the M028 record's claim.
npx playwright test foundation.spec.ts --reporter=list --output=target/pw-out-iso1
npx playwright test foundation.spec.ts --reporter=list --output=target/pw-out-iso2

# The broad browser set.
EGGUI_E2E_PORT=4740 EGGUI_MOCK_PROVIDER_PORT=4741 EGGUI_WIDGET_PORT=4742 \
EGGUI_FIXTURE_PLUGIN_PORT=4743 EGGUI_E2E_DATA_DIR=target/e2e-data-m029b \
EGGUI_E2E_CONFIG_DIR=target/e2e-config-m029b \
npx playwright test space-phone-list.spec.ts space-phone-pages.spec.ts chat-incognito-copy.spec.ts \
  space-m001.spec.ts space-m002.spec.ts space-m003.spec.ts space-m004.spec.ts mobile-styling.spec.ts \
  space-phone-order.spec.ts space-reading-order.spec.ts settings-mobile.spec.ts tasks.spec.ts \
  sidebar.spec.ts ui-milestones.spec.ts foundation.spec.ts scheduled.spec.ts library.spec.ts \
  memory.spec.ts --reporter=list --output=target/pw-out-broad

# The matched-pair audit, before and after, on one instance.
node target/mobile-audit.mjs > target/audit-m029-before.txt
node target/mobile-audit.mjs > target/audit-m029-after.txt
diff target/audit-m029-before.txt target/audit-m029-after.txt
```

| Command | Result | Log |
|---|---|---|
| `npm run check` | 0 errors, 0 warnings, exit 0 | — |
| `npm run test` | 131 files, **1205 passed**, exit 0 | — |
| `npm run build` | exit 0 | `target/m029-build.log` |
| The Space gates with the correction | **20 passed** (43.1s), exit 0 | `target/e2e-m029-space.log` |
| The same gate against the **M028 build** | **1 failed**, 6 passed (14.8s): the content-edge assertion, band **41.62** | `target/e2e-m029-bite.log` |
| The foundation spec in isolation, run 1 | **33 passed** (1.8m) | `target/e2e-m029-foundation-iso1.log` |
| The foundation spec in isolation, run 2 | **33 passed** (1.8m) | `target/e2e-m029-foundation-iso2.log` |
| The broad browser set | **101 passed**, 0 failed (4.7m) | `target/e2e-m029-broad.log` |
| The audit, before the correction | 189 findings over 30 route/viewport pairs | `target/audit-m029-before.txt` |
| The audit, after the correction | 189 findings over 30 route/viewport pairs | `target/audit-m029-after.txt` |
| The two audits compared | `diff` is empty: no finding added, none removed | — |
| The phone geometry after the correction | the list 368.81 wide and **707.63** tall, its bottom y = 833.41, the content's bottom y = 834.41; the editor back at 300.97 with a page open | `target/probe-m028-review.mjs` |

The gate writes its frames into `plans/closure/chat/029/screenshots/`, not into the M028 record's
directory: a re-run must not overwrite the evidence of the milestone it supersedes.

## Browser visual evidence

| Frame | What it shows |
|---|---|
| `plans/closure/chat/029/screenshots/space-list-390.png` | The Space page at 390 pixels with no page open: the list, its own header, and no canvas — and the list's box now reaches the bottom of the page, with the page's own padding below it and no band. Its header's count reads **24**: the shared store's total at the moment of capture, not this case's own seed of 17. |
| `plans/closure/chat/029/screenshots/space-page-open-390.png` | The same page with a page open: the editor, the toolbar and the **Pages** control are back, and the list is gone. |
| `plans/closure/chat/029/screenshots/space-desktop-1440.png` | The desktop at 1440 pixels: the tree keeps its column, the phone's list is out of the layout, and the column holds the seeded pages — not *Pages 0 / No pages yet*. The heading's count reads **127**, the shared store's total at capture. |

## Migration impact

None. The correction is presentation and documentation only: no schema, no migration, no API, no
event and no export change. Nothing is stored differently and nothing is sent differently.

## Known risks

- **The phone's no-page state is now exactly as tall as the page.** The list's box reaches the
  content's border, so there is no room below it but the page's own padding. If a future change gives
  the no-page state another element, that element needs the height the list no longer has.
- **The gate measures the edge, not the height.** The phone case holds the list to the content's
  border within a pixel, measured against the computed padding and border rather than a constant, so
  it survives a change to either. It does not assert the list's height, because the height depends on
  the viewport.
- **The desktop case asserts one seeded row, not the whole tree.** The tree is filled from the
  shared store, whose total is not the case's own seed, so the case waits for a page it seeded and
  asserts that one is there. A tree that loaded the wrong pages would still pass it.
- **The M028 record is edited in place.** Four of its statements were wrong, and the corrections are
  made where the reader finds them rather than in a note elsewhere. Its disposition stays **closed**:
  nothing in the corrections reopens the milestone.
- **Two Playwright runs in one checkout share `web/test-results/`** and clobber each other's
  artifacts. The runs here were sequential, and the isolation runs and the broad set each wrote into
  their own `--output` directory. Two runs at once produced a false failure
  (`foundation.spec.ts:183`) that had nothing to do with the code.
- **The claims are Chromium measurements.** Every number here comes from a real Chromium at a stated
  viewport. No Safari or WebKit run was made, and the in-app browser was not connected in this
  session.

## Recommendation

**closed**. The band was measured before it was removed and after, the new assertion fails against
the M028 build with the 41.62 pixels it was written for, the desktop frame now shows the pages it was
taken for, the M028 record's four wrong statements are corrected against their artifacts, the audit's
findings do not grow, the broad browser set is green, and the web unit gates pass (0 errors, 131 files
and 1205 tests). Chat M029 supersedes the M028 record's known risk about the phone's vertical budget.
