# Space M008 - Living checklists: closure

Status: **closed** (2026-12-10). Recommendation: **closed**.

- Plan: [Space M008 - Living checklists](../../implementation/space/008-living-checklists.md)
- ADRs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) (Pages); [ADR-0044](../../adrs/ADR-0044-bot-page-authorship-and-page-events.md), decision 6 (Markdown checklist choice).
- Repository baseline: `ade97d4` on `feat/reconcile-agent-web-memory-20261122`; schema 69, portable format 13.
- Implementation commits: `337511f`, `212e371`, `c18322f`, `34a592e`, `a797ba0`, `952b107`, `e1c7df1`, `686de90` (M008 work, with the named M005/M006/M009/M010 changes in the shared commits).
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md).

## Result

M008 adds Markdown task-list checkboxes to the page preview and a guarded toggle write. The route checks the expected revision and item text. The store changes only the checkbox marker and records a revision note and author. The `page_check_item` tool refuses missing or ambiguous text. The focused browser gate passed on Chromium.

## What changed

| Area | Change |
|---|---|
| Rendering | `taskListPlugin` is enabled only for page rendering; the renderer test confirms default chat output remains plain text (`web/src/lib/markdown-task-list.test.ts:5-14`). `PageBody` passes the page-only render option (`web/src/lib/components/space/PageBody.svelte:62`). |
| Owner toggle | `PATCH /api/v1/pages/{id}/checklist` is registered at `crates/eggui-server/src/main.rs:1720` and handled by `patch_page_checklist` (`main.rs:6233`). The store write is `set_page_task_item_state` (`crates/eggui-store/src/lib.rs:13817`). |
| Tool and provenance | `page_check_item` is the `check_item` action on the `page` wire (`crates/eggui-server/src/tools/catalog.rs:889-902`). Owner and agent revisions carry the item note; `PageDetails` renders notes and author badges (`web/src/lib/components/space/PageDetails.svelte:162-168`). |
| Client and target size | `PageEditor` handles the checkbox event and restores the prior state if the request is refused (`web/src/lib/components/space/PageEditor.svelte:136-156`). The dirty flag disables checklist controls (`PageEditor.svelte:697`; `PageBody.svelte:62`). The checkbox is 24 px on desktop and 44 px on phone (`PageBody.svelte:166-179`). |
| Migration impact | None. `page_task_items` is a function that parses a page’s task items out of its Markdown body (`crates/eggui-store/src/lib.rs:12923`), not a table, and it predates M008. M008 adds no column, table, migration, or schema-version change, as recorded in the plan’s migration section (`plans/implementation/space/008-living-checklists.md:83-86`). |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
|---|---|---|---|
| 1 | A page task item is an interactive checkbox; chat keeps plain task text. | Renderer tests `leaves a chat message unchanged by default` and `renders a task item as a checkbox with its line` (`web/src/lib/markdown-task-list.test.ts:5-17`); browser test `Space M008 checks a checklist item in the preview and keeps it as a revision` (`web/e2e/space-page-checklist.spec.ts:43`). | pass |
| 2 | A toggle writes one revision, changes only the marker, and refuses stale or moved lines. | `the_checklist_route_checks_one_item_and_refuses_a_moved_line` (`crates/eggui-server/src/main.rs:30484`) asserts revision 2, the exact body with only the marker changed, stale 409, and `checklist_line_moved`; store test `page_writes_and_checklist_toggles_commit_events_and_failed_writes_do_not` (`crates/eggui-store/src/lib.rs:40022`). | pass |
| 3 | An agent can use `page_check_item`; duplicate text is refused with a count. | Catalog entry (`crates/eggui-server/src/tools/catalog.rs:889-902`); `the_page_check_item_tool_checks_one_item_and_refuses_an_ambiguous_text` (`crates/eggui-server/src/main.rs:30654`) asserts `match_count` 2 and unique-item success. The supplied browser run has no page-chat end-to-end test. | partial: tool dispatch is covered, not page-chat integration |
| 4 | Revision notes name the item and owner or agent; the details panel shows them. | Owner note and author are asserted in `the_checklist_route_checks_one_item_and_refuses_a_moved_line` (`main.rs:30484`); agent note and author are asserted in `the_page_check_item_tool_checks_one_item_and_refuses_an_ambiguous_text` (`main.rs:30654`); details markup is at `web/src/lib/components/space/PageDetails.svelte:162-168`. The browser gate does not assert the details panel. | covered in API/tool tests and markup; not browser-asserted |
| 5 | Dirty drafts do not offer a toggle and are not rewritten by one. | `PageEditor` passes `dirty` as `readOnlyChecks` (`web/src/lib/components/space/PageEditor.svelte:697`); `PageBody` renders disabled inputs (`web/src/lib/components/space/PageBody.svelte:62`). No dirty-draft assertion is present in the supplied browser spec; its conflict test covers a stale saved revision instead (`space-page-checklist.spec.ts:89`). | partial: implementation path verified, no focused runtime assertion |
| 6 | The phone target meets the house size and passes accessibility scan. | `Space M008 keeps the checklist target large on a phone and passes the accessibility scan` (`web/e2e/space-page-checklist.spec.ts:71`) measures at least 44 CSS px in both dimensions and asserts zero Axe violations; CSS sizes are at `PageBody.svelte:166-179`. | pass |

## Browser evidence

Executed from `web` on Node 22:

```sh
EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-final2 EGGUI_E2E_DATA_DIR=target/e2e-data-final2 npx playwright test e2e/space-page-sections.spec.ts e2e/space-page-blocks.spec.ts e2e/space-page-checklist.spec.ts e2e/space-page-watches.spec.ts e2e/space-page-order.spec.ts --reporter=line
```

Result: **12 passed (26.9 s)**. M008 test titles:

- Space M008 checks a checklist item in the preview and keeps it as a revision
- Space M008 keeps the draft when the page moved on under the owner
- Space M008 keeps the checklist target large on a phone and passes the accessibility scan

Screenshots present in `plans/closure/space/008/screenshots/`:
- `space-m008-checklist-1440.png`
- `space-m008-conflict-1440.png`
- `space-m008-checklist-390.png`

Only Chromium was run. Firefox and WebKit were NOT run.

The same gate was re-run on 2026-12-10 on the rebuilt bundle after the final contract commit `23f3d58` (ports 4293-4296, fresh config and data dirs): 12 passed (21.1 s). The screenshots in this directory are from that run, so the evidence matches the committed bundle.

## Commands and results

Parent-run gates on 2026-12-10:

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

- One `<svelte:window>` click handler in `PageEditor` reads `input.page-task-item[data-task-line]`, computes the guard with `pageTaskItemText(body, line)`, and restores the checkbox if the server refuses (`PageEditor.svelte:136-156, 525-527`).
- A dirty draft disables the preview checkboxes through `taskListDisabled`; the draft is not rewritten by a toggle. This path is established by the component wiring, but is not directly asserted by the supplied browser tests.
- Item text is the handle. Identical text is ambiguous and is refused with a count. A per-item identity is a new decision; ADR-0044 decision 6 records no such identity for M008.
- The provided test name `stale_revision_uses_the_page_conflict_error_without_body_text` was not found in `crates/eggui-server/src/main.rs`. The checked-in route test cited above asserts the stale 409 and absence of body text.

## Known risks and limits

- A concurrent append can move the addressed line. The server refuses the toggle with `checklist_line_moved`; the owner must retry against the current page.
- A stale revision returns 409 and preserves the owner’s draft. The owner must reload or resolve the conflict manually; the browser conflict test covers preservation, not a concurrent append.
- The client grammar in `web/src/lib/page-task-items.ts` mirrors the server rule. A grammar change on either side must be made on both sides.
- No end-to-end page-chat run or dirty-draft browser assertion is included in the supplied browser evidence. Browser coverage is Chromium only.