# Chat M029 — The phone's page list must use the height it freed, and the desktop frame must show the pages

Status: **implemented and closed** (2026-12-09,
[closure record](../../closure/chat/029-status.md)). Corrective plan, raised by the owner's review of
Chat M028 on 2026-12-09. It follows [Chat M028](028-space-phone-inline-page-list.md) (implementation
commit `6f7a5ad`, [closure record](../../closure/chat/028-status.md)) and carries the five findings that
review raised.
No schema, no API, no event, no export change.

Repository baseline: branch `feat/reconcile-agent-web-memory-20261122`, HEAD `999ae23`
(`docs(plans): correct the M023 frame caption and back the M028 a11y claim (M028)`), above
`05761f4` (the M028 evidence frames), `d9e98aa` (the M028 plan and record) and `6f7a5ad` (the M028
implementation). The branch has no upstream, so nothing is pushed.

Process: [planning process](../../003-planning-process.md) §2, §5.

Source direction: [chat roadmap](../../subsystems/chat-roadmap.md) M028; the Space page's own
contract in [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) is untouched. No new
ADR is needed: the correction is presentation and evidence.

Primary class: the phone layout of the Space page's page list, and the evidence the browser
gates capture.

Dependencies: hard — none. interface — none. soft — none. The plan is one presentation pass plus
one evidence pass over the same two files.

## 1. Objective

Chat M028 replaced the phone's empty canvas with the page list itself. Two things are still wrong
with that state, and the record that closed it says three things that are not true.

1. **The list stops short of the bottom of the screen.** M028 hides the toolbar (**68** pixels) and
   the **Pages** control (**44** pixels) while no page is open, but `.space-content` keeps the
   fixed height it had when both were on the phone — `height: calc(100dvh - 11rem)`. The height
   those two controls gave back is not given to the list: the content's box ends **41.62** pixels
   above the page's content edge (**52.22** pixels above the bottom of the viewport, of which
   9.6 is the page's own padding and 1 is the content's own border). The milestone's own complaint
   was wasted vertical space on the phone.
2. **The desktop half of the gate asserts nothing about content**, and the committed desktop frame
   is a snapshot taken before the page list has loaded. A desktop tree that stopped populating
   would still pass the gate.
3. **The M028 record carries three defects**: it says the commit corrected six gates when it
   corrected five, six of its thirteen evidence rows cite a line that does not hold the cited
   assertion, and it claims the broad set's one failure *"passes in isolation (twice here)"* with
   no isolation run behind it. The desktop frame it presents as evidence of the column was taken
   before the tree had loaded and the record does not say so — a fourth statement, corrected with
   the frame itself.

The correction gives the list the height it freed, makes the desktop case wait for the pages it
seeded and assert them in the column, and fixes the record's four statements.

## 2. The measured defect

Measured in a real Chromium against the live instance at 390 by 844, and at 1440 by 900 for the
desktop:

| Measurement | Now | After |
|---|---|---|
| The phone's list box, bottom edge | y = **791.78** | y = **833.41** |
| The content's bottom edge | y = **792.78** | y = **834.41**, the page's content edge |
| The band between the content's edge and the page's content edge | **41.62** pixels | **0** |
| The space under the list, to the viewport bottom | **52.22** pixels — the page's 9.6 of padding, the content's 1-pixel border and the 41.62-pixel band | **10.59** pixels — the page's 9.6 of padding and the content's 1-pixel border |
| The same layout with the toolbar and the **Pages** control shown — the DOM M028 replaced | content bottom y = **834.41**, gap **9.59** | the band is new |
| The phone's list height | **666** pixels | the height it freed, **707.63** |
| The desktop tree count in the committed frame | **0** — *"Pages 0 / No pages yet"* | the seeded rows, in the column |
| The desktop tree count after load | 0 right after `goto`, 0 after 200 ms, **17** after 2.7 s | — |

The pre-M028 row is not a reconstruction from the source: the pre-M028 layout was re-measured in
the same live page by putting the toolbar and the **Pages** control back and hiding the inline
list, which is the exact DOM M028 replaced. The gap under the content was **9.59** pixels then,
so the band is introduced by M028.

## 3. Why the original tests missed it

**The band was never a target.** M028's gate measured the list's width (368.81), its rows' height
(346.44 by 44), the one visible **New page** action, the editor's absence, the list's scroll under
a real touch gesture and the desktop's column. It never measured where the list's box *ended*
against the bottom of the screen. The audit reports overflow, clipping and target size; a gap is
none of the three. Nothing overflows, nothing is clipped, and the space below the list is not a
control.

**The height is a formula, and the formula did not follow the change.** `.space-content` is
`height: calc(100dvh - 11rem)` — a constant sized for a phone that always showed the toolbar and
the **Pages** control. M028 removed both from the no-page state and left the formula alone, so the
freed height fell on the floor instead of going to the list.

**The desktop frame was captured before the list loaded.** `loadPages()` is asynchronous and the
gate screenshots straight after three visibility assertions. The count is 0 right after `goto` and
still 0 after 200 ms. The desktop case asserted visibility and nothing else, so an empty column
was accepted as evidence that *the column is there*.

**The record's statements were checked against their artifacts, not against their sources.** The
gate count, the matrix's line references, the isolation claim and the desktop frame's caption were
each read back from the commit and the logs, and each was wrong.

## 4. The correction

1. **`web/src/lib/components/space/SpacePage.svelte`** — while no page is open on a phone, the
   content takes the height the toolbar and the **Pages** control gave back:
   `.space-page.no-page-open .space-content { height: auto; flex: 1; }` inside the
   `max-width: 640px` block. The with-a-page state keeps its fixed height, and the desktop keeps
   its own.
2. **`web/e2e/space-phone-list.spec.ts`** — two additions:
   - the phone case asserts the list's box reaches the page's content edge (the gap to the
     viewport bottom is the page's own padding and no more), and
   - the desktop case waits for the pages it seeded and asserts them in the tree column before it
     takes the frame.
3. **`plans/closure/chat/028-status.md`** — the four statements in the M028 record, corrected in
   place: the gate count, the thirteen evidence-matrix line references, the isolation claim, and the
   desktop frame's caption.

## 5. Files

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/components/space/SpacePage.svelte` | The phone's no-page state gives the list the height the toolbar and the **Pages** control gave back. |
| 2 | `web/e2e/space-phone-list.spec.ts` | The phone case asserts the list reaches the content edge; the desktop case waits for the seeded pages and asserts them in the column. |
| 3 | `plans/closure/chat/028-status.md` | The gate count, the evidence-matrix line references and the isolation claim, corrected. |
| 4 | `plans/closure/chat/029-status.md` | New: the M029 closure record. |
| 5 | `plans/closure/chat/029/screenshots/` | New: the milestone's own frames. The gate writes here, not into the M028 record's directory, so a re-run does not overwrite M028's evidence. |

## 6. Work packages

1. **Give the list the freed height.** Independently verifiable: on a phone with no page open the
   list's box ends at the page's content edge and the gap to the bottom of the viewport is the
   page's own padding.
2. **Make the desktop case load its evidence.** Independently verifiable: the desktop case asserts
   the seeded rows in the tree column, and the frame it takes shows them.
3. **Correct the M028 record's four statements.** Independently verifiable: the record says five
   corrected gates, every matrix row cites the line that holds its assertion, the isolation claim
   names a run that exists, and the desktop frame's caption says what the frame carries.
4. **Re-run the gates and the matched-pair audit.** Independently verifiable: `npm run check`,
   `npm run test` and `npm run build` pass; the M028 and M027 gates with the corrected Space gates
   pass; the audit's findings do not grow.

## 7. Layout semantics

- The phone with no page open: the header, the list, the list's own header (count, **New page**,
  Archived). The list's box runs to the page's content edge.
- The phone with a page open: unchanged from M028 — the header, the toolbar, the **Pages** control,
  the editor at **300.97**, the per-page panels. The fixed content height stays, because with the
  toolbar and the **Pages** control back the page scrolls and the panels follow.
- The desktop: unchanged — the tree keeps its column, the editor keeps its empty canvas, and the
  inline copy stays hidden under `display: none`.
- The tree's keyboard handling is unchanged: the roving `tabindex`, the arrow keys, `Home`, `End`,
  `Enter` and `Space`.

## 8. Invariants and non-goals

Invariants: no schema, no migration, no API, no event, no export and no store change; the desktop's
layout is untouched; the rows keep their 44-pixel house target and the **New page** button keeps
the app's standard 32 pixels; the tree's copy on the desktop stays hidden and out of the tab order.

Non-goals: the empty canvas stays on the desktop; the phone's with-a-page state is not redesigned;
the audit's touch-target findings are not re-litigated; the M028 closure record's disposition is
not reopened — M029 corrects four statements inside it and supersedes its known risk on the
phone's vertical budget.

## 9. Crash, cancel, error and concurrency semantics

Presentation only. The list keeps its own scroll container, so the change moves the container's
height and does not touch its scroll behaviour, the focus order or any request. The with-a-page
state's scroll behaviour, the archive path's focus fallback and the tree's expansion state are
untouched.

## 10. Migration and compatibility

None. The correction is presentation and documentation only: no schema, no migration, no API, no
event and no export change. Nothing is stored differently and nothing is sent differently.

## 11. Tests

Focused: `web/e2e/space-phone-list.spec.ts` — the phone case adds the content-edge assertion; the
desktop case waits for the seeded pages and asserts them in the column before the frame.

Broad: `npm run check`, `npm run test`, `npm run build`, and the browser suites that cover the
surface: `space-phone-list`, `space-phone-pages`, `space-m001`–`space-m004`, `space-phone-order`,
`space-reading-order`, `mobile-styling`, `settings-mobile`, `tasks`, `sidebar`, `ui-milestones`,
`foundation`, `scheduled`, `library` and `memory`.

## 12. Verification commands

```sh
cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH

# The web unit gates.
npm run check
npm run test
npm run build

# The M029 and M028 gates with the corrected Space gates.
EGGUI_E2E_PORT=4720 EGGUI_MOCK_PROVIDER_PORT=4721 EGGUI_WIDGET_PORT=4722 \
EGGUI_FIXTURE_PLUGIN_PORT=4723 EGGUI_E2E_DATA_DIR=target/e2e-data-m029 \
EGGUI_E2E_CONFIG_DIR=target/e2e-config-m029 \
npx playwright test space-phone-list.spec.ts space-phone-pages.spec.ts mobile-styling.spec.ts \
  space-phone-order.spec.ts space-reading-order.spec.ts space-m001.spec.ts --reporter=list

# The server embeds web/dist at compile time (RustEmbed), so a bundle change
# only reaches a running instance after the server itself is rebuilt.
cargo build -p eggui-server --features test-fixtures

# The same gates against the M028 build, to show the new assertion bites.
# The source is taken with `git show`, so the index stays empty; `git checkout`
# would stage the reverted file.
git show 999ae23:web/src/lib/components/space/SpacePage.svelte > web/src/lib/components/space/SpacePage.svelte
npm run build && npx playwright test space-phone-list.spec.ts --reporter=list

# The matched-pair audit, before and after, on one instance.
node target/mobile-audit.mjs > target/audit-m029-before.txt
node target/mobile-audit.mjs > target/audit-m029-after.txt
diff target/audit-m029-before.txt target/audit-m029-after.txt
```

## 13. Docs

- `plans/closure/chat/028-status.md` — the three corrections, in the M028 record itself, with the
  reason for each.
- `plans/closure/chat/029-status.md` — new, in the house format: implementation commits, the
  requirements-to-evidence matrix, the exact commands and their results, the browser visual
  evidence, the migration impact, the known risks and the disposition recommendation.
- `plans/registry.md` and `plans/subsystems/chat-roadmap.md` — the M029 entry, and the M028 entry's
  known risk superseded.

## 14. Acceptance criteria

1. With no page open on a phone, the list's box reaches the content's own border, and the space
   under it to the bottom of the viewport is the page's own padding plus that border (**10.59**
   pixels at 390 by 844) — the 41.62-pixel band is gone.
2. The with-a-page state is unchanged: the editor still starts at **300.97** and the toolbar and
   the **Pages** control come back with it.
3. The desktop is unchanged: the tree keeps its column, the phone's list stays out of the layout
   and the editor keeps its empty canvas.
4. The desktop case waits for the pages it seeded, asserts them in the tree column, and the frame
   it takes shows them — the committed frame no longer reads *"Pages 0 / No pages yet"*.
5. The new phone assertion **bites**: against the M028 build the gate fails on the content-edge
   assertion.
6. The M028 record says **five** corrected gates, every evidence-matrix row cites the line that
   holds its assertion, and the isolation claim names a run that exists — or is removed.
7. `npm run check`, `npm run test` and `npm run build` pass, and the Space suites with the M027 and
   M028 gates pass.
8. The matched-pair audit adds no finding, and the broad browser set's result is recorded with its
   own count, including any pre-existing intermittent.

## 15. Stop conditions

Stop and re-scope if the content-edge assertion cannot be met without moving the editor's start
or the with-a-page state, if the list's own scroll container stops scrolling under a finger, if the
desktop's column or the desktop's empty canvas changes, or if the correction needs a second
source of truth for the breakpoint — the phone's layout stays one CSS query.

## 16. Closure evidence and handoff notes

The closure record must carry: the implementation commit; a requirements-to-evidence matrix with
the line each assertion lives on; the exact commands and their results; the browser visual
evidence for the phone's list reaching the content edge and for the desktop's column holding the
seeded pages; the matched-pair audit before and after; the migration impact (none); the known
risks; and a disposition recommendation of `closed`, `conditionally closed`, `blocked` or
`corrective pass required`.

The handoff notes must say which of the five M028 findings are closed and which are carried, and
must not restate the M028 record's superseded claims.
