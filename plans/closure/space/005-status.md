# Space M005 - A page as a document: sections, folds and reordering: closure

Status: **closed** (2026-12-10). Recommendation: **closed**.

- Plan: [Space M005 - A page as a document: sections, folds and reordering](../../implementation/space/005-page-sections-folds-and-reordering.md)
- ADRs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) (Markdown is canonical; a section is derived, not separately stored).
- Repository baseline: `ade97d4` on `feat/reconcile-agent-web-memory-20261122`; schema 69 and portable format 13.
- Implementation commits: `a797ba0`, `c0a122c`, `952b107`, `e1c7df1` and `686de90`.

## Result

M005 adds a derived section view over the existing Markdown page body. The owner can fold, reorder, duplicate, delete and link to sections. Content mutations remain in the draft and use the existing revision-checked save path. There is no schema change, migration or schema-version change.

The plan and parent-run gates report M005 closed on 2026-12-10. Acceptance items 4 and 5 have evidence limits recorded below: Duplicate has no confirmation dialog, and the stale-link fallback is not exercised by a test.

## What changed

| Area | Change |
|---|---|
| Section model | `splitPageSections` derives heading sections, preserving source offsets and heading levels; `moveSection`, `deleteSection` and `duplicateSection` operate on the derived spans (`web/src/lib/page-sections.ts:69-170`). |
| Editor and actions | The preview renders per-section heading rows, fold controls and menus over the existing textarea (`web/src/lib/components/space/PageEditor.svelte:584-592`, `:631-684`). Folds use page-specific localStorage state (`web/src/lib/components/space/PageEditor.svelte:212-244`). |
| Persistence | Content operations update the draft; Save still sends `expected_revision` through `spaceState.save()` (`web/src/lib/space-state.svelte.ts:306-334`). |
| Documentation | The section model and local folds are recorded in `architecture/space.md:74-76` and `plans/001-terminology-and-domain-model.md:105-106`. |
| Migration impact | None: no column, table or schema-version change. |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
|---|---|---|---|
| 1 | A section follows the server definition, with client fixtures covering the WP A parity cases, including the Rust cases. | `replace_page_section` (`crates/eggui-server/src/main.rs:4077-4150`) and Rust tests `page_replace_section_requires_exactly_one_heading` and `page_replace_section_ignores_headings_inside_fences` (`main.rs:29163-29184`); client `splitPageSections server parity` fixtures (`web/src/lib/page-sections.test.ts:13-67`). | pass |
| 2 | Folding hides the body but not the heading, persists across reload for the same page and does not write to the server. | `PageEditor.test.ts:51-68` checks hidden body, visible heading, local persistence and no body/save calls; browser test `Space M005 folds locally...` (`web/e2e/space-page-sections.spec.ts:38-54`) reloads and confirms stored Markdown is unchanged. Fold markup and `eggui.pageFolds.<pageId>` are at `web/src/lib/components/space/PageEditor.svelte:212-244, 647-675`. | pass |
| 3 | Move up/down exchanges a whole sibling section with bytes intact, reachable by pointer and keyboard. | `page-sections.test.ts:79-92` checks whole-subtree byte preservation and moves in both directions. `PageEditor.svelte:380-384` maps Alt+ArrowUp/Down to movement. Browser tests cover keyboard move/save (`space-page-sections.spec.ts:56-70`) and pointer drag plus Escape cancellation (`:85-116`). | pass |
| 4 | Delete and Duplicate act on the handle's section and name it in the confirmation. | Keyed menu actions are wired in `PageEditor.svelte:304-330`; `PageEditor.test.ts:96-104` confirms Delete names the selected section. `page-sections.test.ts:94-105` checks keyed delete/duplicate helpers. Duplicate applies directly and reports a live message (`PageEditor.svelte:304-315`); it has no confirmation dialog. | partial: Delete confirmation is covered; Duplicate has no confirmation. |
| 5 | A copied link scrolls to its section; a stale link goes to the top with one visible message. | The browser test copies and opens Beta after moving it to position 1, then asserts visibility and highlight (`web/e2e/space-page-sections.spec.ts:72-82`); it does not assert off-screen scrolling. `PageEditor.svelte:477-510` calls `scrollIntoView` and contains the stale-link top-of-page message, but no test exercises that branch. | partial: anchor resolution is covered, not off-screen scrolling or stale-link behavior. |
| 6 | Reordering while dirty remains a draft until Save; stale revision shows conflict and preserves the draft. | Browser test confirms the stored body is unchanged before Save and updated after PATCH (`space-page-sections.spec.ts:56-70`). `PageEditor.test.ts:77-93` checks a move with a stale conflict preserves the draft, displays the alert and leaves Save available. | pass |
| 7 | Phone handle is at least 44 px, desktop at least 24 px, and the accessibility scan passes at three widths. | CSS is 28 px desktop and 44 px at phone widths (`PageSectionMenu.svelte:191-216`). Browser test asserts targets and runs axe on `.space-page` at 1440, 768 and 390 px (`space-page-sections.spec.ts:120-146`); the parent-run Chromium gate passed. | pass |

## Browser evidence

Parent-run command from `web` (Node 22 on PATH):

    EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-final2 EGGUI_E2E_DATA_DIR=target/e2e-data-final2 npx playwright test e2e/space-page-sections.spec.ts e2e/space-page-blocks.spec.ts e2e/space-page-checklist.spec.ts e2e/space-page-watches.spec.ts e2e/space-page-order.spec.ts --reporter=line

Result: **12 passed (26.9 s)**. The M005 cases in `web/e2e/space-page-sections.spec.ts` passed: folds/reorder/save/copied anchor (line 38), pointer reordering/Escape (line 85), and the three-width accessibility scan (line 120). Only Chromium was run. Firefox and WebKit were NOT run.

Screenshot files present in `plans/closure/space/005/screenshots/`:
- `space-m005-anchor-390.png`
- `space-m005-moved-1440.png`
- `space-m005-accessibility-1440.png`
- `space-m005-accessibility-390.png`

The axe check ran at 768 px, but no 768 px screenshot is present. There is also no separate folded-state screenshot.

The same gate was re-run on 2026-12-10 on the rebuilt bundle after the final contract commit `23f3d58` (ports 4293-4296, fresh config and data dirs): 12 passed (21.1 s). The screenshots in this directory are from that run, so the evidence matches the committed bundle.

## Commands and results

The parent ran these gates on 2026-12-10; the results below are parent-reported.

| Command | Result |
|---|---|
| `cd web && npm run check` | svelte-check: 0 errors, 0 warnings |
| `cd web && npm run test` | 139 files, 1284 tests passed |
| `cd web && npm run build` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy -p eggui-store -p eggui-server --all-targets -- -D warnings` | exit 0 |
| `cargo test -p eggui-store page -- --test-threads=1` | 42 passed; 0 failed |
| `cargo test -p eggui-server page -- --test-threads=1` | 43 passed; 0 failed; 1 ignored |
| `cargo test -p eggui-server` | 1293 passed; 4 failed; 10 ignored (531 s). The four failures are the load-sensitive set the M004 closure record already names: `memory_eval::long_horizon::long_horizon_standard` (393 s against its 120 s limit), `deep_research::tests::a_stop_during_the_fanout_does_not_enter_the_legacy_fallback`, `tests::a_call_before_its_discovery_is_refused_and_runs_no_handler` and `tests::a_plugin_run_advertises_namespaced_tools_only_when_opted_in`. Each asserts on wall-clock time or a 5-second wait that fires under the load of a 1,307-test suite; all four pass in isolation (42.70 s, 0.48 s, 0.61 s, 1.10 s) and the failing set changes between runs. |
| `cargo test -p eggui-store` | 414 passed; 1 failed (230 s). The failure is `tests::retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories`, the host-noise p95 guard the Hosting H004 closure record already records as failing at its own baseline; it passes in isolation (6.28 s). |

## Deviations and interpretations

- Fold state is a local view preference stored in `localStorage` under `eggui.pageFolds.<pageId>` (`web/src/lib/components/space/PageEditor.svelte:212-244`). It survives reload and does not write to the server.
- The editor remains a textarea (`PageEditor.svelte:584-592`). The handles, menus and drag operate over its rendered preview; M005 adds neither `contenteditable` nor a block storage model.
- Delete asks for confirmation and names the section. Duplicate does not ask for confirmation; its action is keyed to the selected section and emits a status message. This is the limit behind partial item 4.
- The browser link case opens Beta after the preceding reorder put it first, so it proves anchor resolution and highlight but not off-screen scrolling; the implementation calls `scrollIntoView` (`web/src/lib/components/space/PageEditor.svelte:477-510`). Its missing-section/top-of-page message branch is not tested. This is the limit behind partial item 5.
- The details panel renders the loaded `page.path` as its Location value (`PageDetails.svelte:95-96`). After a rename, that breadcrumb can remain stale until page reload refreshes the tree data; this is not part of section parsing.
- The desktop handle is 28 px and the phone rule is 44 px (`PageSectionMenu.svelte:191-216`). The axe scan is scoped to `.space-page` (`space-page-sections.spec.ts:136-138`).

## Known risks and limits

- The pointer handle uses a 4 px distance threshold: a move of 4 px or less opens the menu; a longer move is treated as a drag (`PageSectionMenu.svelte:75-95`).
- Section boundaries follow heading levels. A lower-level heading belongs to the nearest preceding higher-level section; a boundary ends at the next heading of equal or higher level (`page-sections.ts:113-133`).
- Accessibility evidence is a Chromium axe scan of the Space region, not a full-page audit. No screen-reader pass was made. Firefox and WebKit were not run.
- The screenshot set has no folded-state capture or 768 px capture, although the gate asserts fold persistence and scans all three widths.
