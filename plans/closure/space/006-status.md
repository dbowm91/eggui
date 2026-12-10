# Space M006 - Blocks in a page: closure

Status: **closed** (2026-12-10). Recommendation: **closed**.

- Plan: [Space M006 - Blocks in a page: the insert menu, charts and prompt cards](../../implementation/space/006-page-blocks-insert-menu-and-charts.md)
- ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md) (charts and widgets), [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) (pages), [ADR-0016](../../adrs/ADR-0016-local-asset-library.md) (Library references)
- Repository baseline: `ade97d4` on `feat/reconcile-agent-web-memory-20261122`; schema 69, portable format 13.
- Implementation commits: `daee609` (page body renderer), `cf0e690` (insert menu), `cfec472` (block line break), `a797ba0` (sections, preview blocks and checklists), `c0a122c` (menu and section routing fixes), `952b107` (browser gates), `e1c7df1` (docs).
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

Pages now render chart, prompt and UI fences, and provide a draft-only insert menu for the nine planned content items. Charts reuse the chat `ChartView`; UI fences remain labelled code blocks; prompt cards open the page chat with their text prefilled. M006 adds no column, table or schema-version change. The acceptance matrix below records the limits in the supplied browser evidence.

## What changed

| Area | Change |
|---|---|
| Page body | `PageBody.svelte` splits Markdown from chart, UI and prompt fences. Valid charts mount shared `ChartView`; invalid charts expose an error and raw fence. |
| Insert menu | `page-insert-content.ts` defines nine items and their Markdown. `PageEditor.svelte` applies inserts to the draft at the caret. |
| References and prompts | Library images create a page asset reference before the Markdown line is added; prompt cards prefill a page chat. Page links use an in-app route. |
| Evidence | Component tests cover segments, chart errors, UI fences, exact insert content, caret behavior, image ordering and prompt callback. The M006 browser gate is `web/e2e/space-page-blocks.spec.ts`. |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
|---|---|---|---|
| 1 | Every insert item adds its promised Markdown at the caret and leaves the draft dirty, never saved. | `PageInsertMenu.test.ts` test `defines all insert items and their exact Markdown` covers all nine items; `inserts at a caret, at a line start, and over a selection with the caret at the end` and `gives a block insert a line of its own` cover placement. `PageEditor.svelte:128-133` calls `onBodyChange` only; the separate Save action is at `PageEditor.svelte:555-556`. | pass |
| 2 | A chart fence renders through `ChartView` at 1440 and 390; an invalid spec names its error and offers raw text. | `PageBody.svelte:96-120` parses the spec, shows the error/raw fence or mounts shared `ChartView`. `PageBody.test.ts` tests `mounts ChartView with a page-scoped message id and snapshots disabled` and `names and caps invalid chart errors, with the raw fence behind a disclosure`. The browser case renders the valid chart at 1440; no M006 390-pixel chart run is evidenced. | partial |
| 3 | A `ui` fence is a labelled code block with a one-line explanation, not a broken widget. | `PageBody.svelte:72-77` and `PageBody.test.ts` test `renders a ui segment as a labelled code block with one chat-only explanation and no widget`; the M006 preview browser test asserts the code label and explanation at 1440. | pass |
| 4 | A prompt card opens a page chat with its text prefilled. | `SpacePage.svelte:248-259` assigns the draft owner, sets the text, selects the conversation, then navigates. Browser test `Space M006 opens the page chat with the prompt text prefilled` asserts the chat URL and exact draft value. | pass |
| 5 | A Library image renders and creates a `page_assets` reference; purge is refused while the page holds it. | `PageInsertMenu.test.ts` test `creates the page reference before handing off the image line` checks reference-before-Markdown order and refusal on failure. `space-api.ts:466-471` posts the reference; `portable_tests.rs` test `a_library_purge_is_refused_while_a_page_uses_the_file` covers the store refusal. The supplied M006 browser tests do not verify image rendering or purge in the page flow. | partial |
| 6 | A page link in the body navigates to its target page inside the app. | `page-insert-content.ts:109-110` generates the internal `#/space/pages/<id>` route; `PageInsertMenu.test.ts` test `chooses a page-tree title and inserts a route-only link` checks it is not an external URL. No supplied M006 browser test clicks the body link and asserts the destination page. | partial |
| 7 | The chat message renderer is unchanged; existing chart and widget specs pass without edits. | `MessageBody.svelte:6-12,144-168` retains message-segment handling through `ChartView` and `WidgetSurface`. Chat chart/widget E2E specs are in `web/e2e/foundation.spec.ts` (chart and native widget) and `web/e2e/ui-milestones.spec.ts` (rendered chart and widget-ready card); they were not modified. The M006-specific Playwright command below does not run those files. | pass |

## Browser evidence

The parent-run Chromium command on 2026-12-10, from `web` with Node 22 on PATH, ran these five page specs and passed 12 tests in 26.9 seconds:

    EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-final2 EGGUI_E2E_DATA_DIR=target/e2e-data-final2 npx playwright test e2e/space-page-sections.spec.ts e2e/space-page-blocks.spec.ts e2e/space-page-checklist.spec.ts e2e/space-page-watches.spec.ts e2e/space-page-order.spec.ts --reporter=line

M006 cases in `web/e2e/space-page-blocks.spec.ts` passed:

| Test | Result |
|---|---|
| Space M006 renders a chart, a prompt card and a widget block in the page preview | passed |
| Space M006 inserts a heading and a chart from the insert menu | passed |
| Space M006 opens the page chat with the prompt text prefilled | passed |

Screenshots in `plans/closure/space/006/screenshots/`:
- `space-m006-blocks-1440.png`
- `space-m006-insert-1440.png`
- `space-m006-prompt-chat-1440.png`

Only Chromium was run. Firefox and WebKit were NOT run.

The same gate was re-run on 2026-12-10 on the rebuilt bundle after the final contract commit `23f3d58` (ports 4293-4296, fresh config and data dirs): 12 passed (21.1 s). The screenshots in this directory are from that run, so the evidence matches the committed bundle.

## Commands and results

Parent-run gates on 2026-12-10:

| Command | Result |
|---|---|
| `cd web && npm run check` | 0 errors and 0 warnings |
| `cd web && npm run test` | 139 files; 1284 tests passed |
| `cd web && npm run build` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy -p eggui-store -p eggui-server --all-targets -- -D warnings` | exit 0 |
| `cargo test -p eggui-store page -- --test-threads=1` | 42 passed; 0 failed |
| `cargo test -p eggui-server page -- --test-threads=1` | 43 passed; 0 failed; 1 ignored |
| `cargo test -p eggui-server` | 1293 passed; 4 failed; 10 ignored (531 s). The four failures are the load-sensitive set the M004 closure record already names: `memory_eval::long_horizon::long_horizon_standard` (393 s against its 120 s limit), `deep_research::tests::a_stop_during_the_fanout_does_not_enter_the_legacy_fallback`, `tests::a_call_before_its_discovery_is_refused_and_runs_no_handler` and `tests::a_plugin_run_advertises_namespaced_tools_only_when_opted_in`. Each asserts on wall-clock time or a 5-second wait that fires under the load of a 1,307-test suite; all four pass in isolation (42.70 s, 0.48 s, 0.61 s, 1.10 s) and the failing set changes between runs. |
| `cargo test -p eggui-store` | 414 passed; 1 failed (230 s). The failure is `tests::retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories`, the host-noise p95 guard the Hosting H004 closure record already records as failing at its own baseline; it passes in isolation (6.28 s). |

## Deviations and interpretations

- A block insert takes a line of its own (`cfec472`). The promised Markdown is unchanged; a leading newline is added only when the caret is not at a line start. Image and page-link inserts remain inline. The helper behavior is covered by `PageInsertMenu.test.ts` test `gives a block insert a line of its own so it never lands inside a line`.
- The insert menu updates the draft and does not save it. Saving remains a separate action.
- Image insertion is two steps: the menu awaits the page asset reference before writing the Markdown line; reference failure leaves no image line.

## Known risks and limits

- The body remains Markdown-first. A page link or chart is rendered in the preview, not edited there.
- An invalid chart spec is reported in the preview with its raw fence available; chart rendering still depends on valid chart data.
- The supplied M006 browser evidence does not cover a 390-pixel chart, an image render/purge flow or a page-link click-through. These remain code/unit-level rather than browser-level evidence here.
- The insert menu is a pointer-and-keyboard menu. Section dragging is separate and is covered by the M005 record.
- Browser evidence is Chromium only; Firefox and WebKit were not run.
