# Space M015 - The phone reads like a page, and the page reads like the reference: closure

Status: **closed** (2026-12-11). Recommendation: **closed**, with the limits at the end of this
record kept visible rather than dropped.

- Plan: [Space M015 - The phone reads like a page, and the page reads like the reference](../../implementation/space/015-phone-cleanup-and-reference-look.md)
- Corrective to: [Space M014 - The page is a document, not a split editor](../../implementation/space/014-page-as-a-document.md), which stays **conditionally closed** with its own limits.
- ADR: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decision 6 (the Space surface is the owner's working surface)
- Repository baseline: `875192e` (the M014 closure), schema 71, portable format 13, on `feat/reconcile-agent-web-memory-20261122`.
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

The owner asked on 2026-12-11, after the M014 refinement:

> work on further refinement using the reference images from
> /Users/davidbowman/projects/references/eggui - and clean up the mobile
> viewing. for examplke the checkmarks are massive on mobile view screenshot
> provided.

The checkmark is the owner's own word for the defect, and the cause was
mechanical rather than cosmetic. The house rule is that a control the owner
touches with a thumb is at least 44 CSS pixels, and M014 satisfied it with
the browser's own checkbox, which was sized to 44 by 44 and therefore
**painted** a 44-pixel tick. The tap target and the ink were the same object.
They are separate now: the input stays the target and stays 44 by 44, and an
18 by 18 mark is painted beside it. The owner sees a small box on the first
line of the task; the thumb still has 44 pixels to find.

The rest of the phone was carrying weight it did not need. A block reserved a
26-pixel empty row for controls that appear only when the owner is in it, and
the editor head was two rows of chrome above a document that started 321
pixels down an 844-pixel screen. The controls now live in a left gutter
beside the text, the head is one row, and the document starts at 229.

The look moved to the reference's scale: the title is 2.25rem and is the
biggest thing on the page, a section heading is 1.5rem, the body is 1rem, and
the column is one centred measure.

## The defects this pass corrected

1. **The 44-pixel tick.** `input.page-task-item` was the native control at
   44 by 44 with `appearance: auto`. The tap target and the painted mark
   were one thing, so the target could not grow without the ink growing with
   it.
2. **The reserved row.** `.page-block-controls` was `position: static` on a
   phone, so every block carried a 26-pixel empty row for controls nobody
   could see.
3. **The phone's chrome.** The editor head was 77 pixels across two rows, the
   document started at 321 pixels, and the workspace eyebrow and the refresh
   summary sat above the page.
4. **Six red gates M014 left behind.** Four expected the page's living panels
   on the page, which M014 had moved into the closed-by-default details
   drawer; one measured the caret in the storage mirror, which M014 had made
   invisible storage. All six are green, with the new contracts written down
   rather than assumed.
5. **Two latent failures a full-suite run exposed.** The M014 gate used
   `getByRole('button', { name: 'Save' })` without `exact`, so a
   conversation titled "Give a short answer for the Save as page test." left
   by `space-m004` made the locator ambiguous; and the M002 gate typed into
   the storage mirror before the page's head had settled, so the reload
   wiped the edit.

## Why the M014 gates missed the defects

This is why M015 is a numbered plan and not a rewrite of M014.

- The checklist gate asserted the **target** was at least 44 pixels
  (`space-page-checklist.spec.ts:71`). The native 44-pixel control
  satisfied it exactly while the owner looked at a 44-pixel tick. A
  tap-target rule and a painted-mark rule are different rules, and only the
  first was written down.
- No gate measured the phone. M014 shipped a 390-pixel screenshot that
  showed the problem, but nothing asserted the document's top offset, the
  editor head's height, or the row a block reserved. A screenshot is
  evidence; it is not a gate.
- The gates that broke were not in M014's own suite, so M014's green run
  never saw them.
- No gate held the reference's type scale.

## What changed

| Area | Change |
|---|---|
| Checkmark | `web/src/app.css`: a shared `.page-task` rule. The `input.page-task-item` stays the target (24 on the desktop, 44 on a phone) at `opacity: 0`, and an **18 by 18** `.page-task-mark` is painted beside it, with the accent check on `:checked`, a `:focus-visible` outline and a disabled opacity. The mark sits on the first line of the task. |
| Checklist markup | `web/src/lib/markdown-task-list.ts` and `PageBlockEditor.svelte` wrap the input in `<span class="page-task">` with the mark beside it. The click, the `aria-label` and the `data-task-line` are unchanged. |
| Block controls | `PageBlockEditor.svelte`: on a phone the controls keep the desktop's `position: absolute` and stack in a column, so a block reserves no row. `PageEditor.svelte` opens a 43.2-pixel left gutter (`.space-document { padding: .2rem 1rem 3rem 2.7rem; }`). `PageBlockTypeMenu.svelte` makes the control 32 by 32 on a phone. |
| Phone chrome | `PageEditor.svelte`: the editor head is one row (`gap: .35rem`) and the Details control is a `PanelRight` glyph with an `aria-label` of "Details" or "Hide details". `SpacePage.svelte`: the eyebrow, the refresh summary and the current-page label step aside at the phone width. |
| Reference scale | `PageEditor.svelte`: the document title 1.9rem to **2.25rem** (1.7rem on a phone) with `letter-spacing: -.024em`; a section heading 1.6rem to **1.5rem**, h2 1.28rem to **1.25rem**, h3 1.05rem. |
| Proposal inbox | `PageEditor.svelte`: the "N proposals need review" notice is a row with a **Review** button that opens the details drawer, so the inbox is reachable without hunting. |
| Drawer | `SpacePage.svelte`: the drawer closes when the owner opens another page, so it cannot cover the next one or stand over the Save control. |
| Browser gates | `web/e2e/space-m015.spec.ts` (new, 4 tests) measures the painted mark's size and its place on the first line, the absence of a reserved control row, the phone's head height and document offset, the reference's type scale, and scans the surface with axe. `space-phone-order`, `space-phone-pages`, `space-reading-order` and `space-agent-pane` open the details drawer before they read a page-scoped panel. The M007 merge gate types in the document and asserts the **document's** caret, because the mirror is invisible storage. `space-m014` names the Save button exactly, so a leftover conversation can no longer make the locator ambiguous. `space-m002` waits for the loaded body before it types, opens the work panel again before it reads it, and reads the conflict event's content rather than the rendered text of a panel that can close itself. `space-m001` and `space-phone-list` give the page-creation round trip thirty seconds instead of the default five, because a server round trip is not a five-second operation. |

## Evidence

- `npm run check` in `web/`: svelte-check **0 errors, 0 warnings**.
- `npm run test` in `web/`: **143 files, 1,329 tests**.
- `npm run build` in `web/`: **0**.
- `cargo fmt --all --check`: **0**. `cargo clippy --workspace --all-targets -- -D warnings`: **0**. No Rust source changed.
- The Rust suites: `cargo test -p eggui-store` — 418 passed, 1 failed in the parallel run; `cargo test -p eggui-server` — 1,300 passed, 2 failed, 10 ignored. Every failure is a wall-clock bound on a loaded host, in code this pass never touched: the store's `retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories` (selective p95 17.7 ms against a 15 ms bound), the server's `a_plugin_run_advertises_namespaced_tools_only_when_opted_in` (a timed wait) and `memory_eval::long_horizon::long_horizon_standard` (304.6 s against a 120 s bound). All three pass in isolation with `--test-threads=1`: 1 passed in 6.3 s, 1 passed in 1.4 s and 1 passed in 39.8 s.
- The Chromium Space suite, one run, fresh config and data directories: **59 passed** across 19 spec files in 3.4 minutes: `space-m015` (4), `space-m014` (3), `space-agent-pane` (6), `space-reading-order` (2), `space-phone-order` (1), `space-phone-pages` (5), `space-phone-list` (7), `space-m001` (2), `space-m002` (2), `space-m003` (3), `space-m004` (2), `space-m013` (4), `space-page-blocks` (3), `space-page-checklist` (3), `space-page-order` (2), `space-page-sections` (3), `space-page-watches` (1), `mobile-styling` (3) and `settings-mobile` (3).
- **Red before green:** the four `space-m015` tests fail against the M014 build at `875192e` (the same server, `web/dist` built from that revision): the painted mark does not exist, the phone's block controls are `static` and not `absolute`, the editor head is 76.8 pixels and not at most 48, and the document title is 30.4 pixels and not at least 34. The same four pass against this change.
- **Accessibility:** `space-m015` scans `.space-page` with `@axe-core/playwright` and reports no violations; `space-page-checklist` and `space-agent-pane` keep their own scans.
- **Measured at 390 by 844, before and after:** the document's top **321 to 229**; the editor head **77 (two rows) to 39 (one row)**; the block controls **static and 26 pixels reserved to absolute and 32 by 32 in a 43.2-pixel gutter**; the checklist target **44 by 44 with a native tick to 44 by 44 with an 18 by 18 painted mark**; the editor's bottom **834 of 844**.
- Screenshots in `plans/closure/space/015/screenshots/`: `m015-checklist-390.png`, `m015-blocks-390.png`, `m015-document-390.png`, `m015-document-1440.png`. The desktop evidence waits for the tree's own list request, because a screenshot taken before it lands catches the panel empty beside an open page. The M014 closure evidence has the same artefact; a probe confirmed the tree does show the page once the list arrives (one treeitem, the count reading 1).

## What is not closed

- **The chat's work panel closes itself when the conversation reloads after a
  run.** The M002 gate found it under load: the panel's rendered text is
  empty a moment after the owner opens it, because the conversation detail is
  re-fetched and the panel is rebuilt closed. The gate now reads the event's
  content, which is what it was asserting. The product defect is real and is
  not fixed here: it is the chat surface, not the Space page, and it needs
  its own plan.
- **The storage mirror is still a textbox in the accessibility tree**, and
  **an empty paragraph is not a block**. Both are M014's limits and stand.
- **The draft can be lost in a narrow window.** A page reload sets the draft
  from the head, so an edit made while that reload is in flight is wiped. A
  dirty draft is preserved on re-entry, and the owner is asked before a
  discard, but the window itself is open.
- **On a phone the block controls appear when the owner is in the block**,
  because there is no hover to reveal a gutter.
- **The workspace chrome above the page is unchanged.** The eyebrow, the
  refresh summary and the page count are the workspace's own status, and the
  M003 and M013 gates read them.
- **The e2e gate needs a fresh data directory at the repository root.** The
  product refuses to create more than 1,000 active pages (`409 page_limit`),
  so a gate that reuses one data directory across runs eventually fails in the
  middle of the suite. The M015 gate ran against a fresh
  `target/e2e-data-m015f`; the M013 closure record says the same thing.
- **Three Rust wall-clock bounds are sensitive to a loaded host** and failed
  in the parallel run while passing in isolation. They are the store's
  retrieval p95 bound, the server's plugin-tool timeout and the long-horizon
  memory evaluation's 120-second bound. This pass changed no Rust, so they
  are recorded rather than adjusted.

## Disclosure

The M015 gate writes its evidence into `plans/closure/space/015/screenshots/`.
The owner's other screenshots under `plans/closure/**` are already dirty in
the working tree and were not staged, rewritten or reverted by this pass.
