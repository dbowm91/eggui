# Space M010 - Page tree order and recency: closure

Status: **closed** (2026-12-10). Recommendation: **closed**.

- Plan: [Space M010 - Page tree order and recency](../../implementation/space/010-page-tree-order-and-recency.md)
- ADRs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md), decisions 1 and 2.
- Repository baseline: `ade97d4`, schema 69 and portable format 13, on `feat/reconcile-agent-web-memory-20261122`.
- Implementation commits: `337511f`, `34a592e`, `800c9a8`, `9310cc7`, `128ea92`, `952b107`, `e1c7df1` and `686de90`.
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

M010 fixes sibling order in the Space tree. Content edits no longer move a page, new pages appear above older siblings, and owners can move a page up or down. The browser gate verifies keyboard reorder, focus return, reload persistence and the phone list target. The separate `?sort=recent` view was not shipped.

## What changed

| Area | Change |
|---|---|
| Migration and storage | `crates/eggui-store/migrations/0070_pages_position.sql:1-7` adds `position` and backfills deterministic creation order. Create uses `max(position) + 1` (`crates/eggui-store/src/lib.rs:13506-13514`); list and search use position first (`lib.rs:13555-13579`, `13608-13620`). Reorder swaps adjacent positions in an immediate transaction (`lib.rs:13625-13689`). The migration is schema slot 70; current `SCHEMA_VERSION` is 71 (`lib.rs:82`) because M009 takes slot 71 (plan: `plans/implementation/space/010-page-tree-order-and-recency.md:3`). Portable format remains 13 (`crates/eggui-store/src/portable_tests.rs:1400-1402`); `PortablePage` has no position field (`crates/eggui-store/src/portable.rs:6-18`). |
| Route and client | `POST /api/v1/pages/{id}/order` is registered at `crates/eggui-server/src/main.rs:1719`. It accepts up/down, returns the sibling order, treats edges as no-ops, refuses archived pages and changed parents, and does not use a revision (`main.rs:30382-30480`). The client call is `web/src/lib/space-api.ts:397-412`; state preserves the returned order at `web/src/lib/space-state.svelte.ts:193-201`. |
| Tree and phone list | `web/src/lib/components/space/PageTree.svelte:34-60,105-161` renders the server order, provides the row menu and restores focus after a move. The phone trigger is 44 by 44 pixels (`PageTree.svelte:197-199`). The no-page-open phone list renders the same tree (`web/src/lib/components/space/SpacePage.svelte:431-450`). |
| Browser gate | `web/e2e/space-page-order.spec.ts:34-123` covers desktop keyboard reordering and reload, plus phone reorder and target size. The gate writes screenshots under `plans/closure/space/010/screenshots/`. |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
|---|---|---|---|
| 1 | Editing a page, or an agent appending to it, leaves its tree position unchanged. | Store test `page_create_stays_at_top_and_content_write_keeps_the_sibling_order` (`crates/eggui-store/src/lib.rs:40631-40653`) updates an older page and asserts the sibling order is unchanged. | Partial: the content edit is covered; the M010 gates do not exercise an agent append specifically. |
| 2 | A new page appears above older siblings. | The same store test asserts the later-created page is first (`lib.rs:40655-40664`); creation assigns the next position (`lib.rs:13506-13514`). | Pass |
| 3 | Move up and Move down swap with the adjacent sibling and persist across a reload. | `page_reorder_swaps_neighbors_noops_at_edges_and_refuses_archived_or_changed_parent` (`lib.rs:40668-40745`) checks both directions and edge behavior. Browser test `Space page rows reorder by keyboard and keep sibling order after reload` (`web/e2e/space-page-order.spec.ts:34-85`) checks both directions and reload. | Pass |
| 4 | Migration assigns distinct positions in newest-created order, uses the id tie-break, asserts the expected order, and puts a previously edited page at its creation place. | Migration `0070_pages_position.sql:1-7`; test `schema_69_page_position_migration_preserves_rows_and_backfills_creation_order` (`lib.rs:40522-40627`) asserts `[z, c, d, b, a]`, distinct positions, the equal-time `c`/`d` order and edited page `b` in its creation slot. | Pass |
| 5 | Keyboard reaches the reorder menu and focus returns to the moved row. | The desktop browser test opens the row menu with the keyboard, moves the page and asserts focus on its treeitem (`web/e2e/space-page-order.spec.ts:54-70`); focus handling is in `PageTree.svelte:34-60`. | Pass |
| 6 | Phone list offers the same reorder and keeps its target size. | `Space M010 offers the same reorder on the phone list and keeps its target size` (`web/e2e/space-page-order.spec.ts:88-122`) checks the inline list, reorder response and a target at least 44 CSS pixels wide and high. | Pass |

## Browser evidence

Executed from `web`:

    EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-final2 EGGUI_E2E_DATA_DIR=target/e2e-data-final2 npx playwright test e2e/space-page-sections.spec.ts e2e/space-page-blocks.spec.ts e2e/space-page-checklist.spec.ts e2e/space-page-watches.spec.ts e2e/space-page-order.spec.ts --reporter=line

Result: 12 passed (26.9 s). The two M010 tests listed in the matrix passed in this combined run.

Screenshot files:
- `plans/closure/space/010/screenshots/space-m010-order-1440.png`
- `plans/closure/space/010/screenshots/space-m010-order-390.png`

Only Chromium was run. Firefox and WebKit were NOT run.

The same gate was re-run on 2026-12-10 on the rebuilt bundle after the final contract commit `23f3d58` (ports 4293-4296, fresh config and data dirs): 12 passed (21.1 s). The screenshots in this directory are from that run, so the evidence matches the committed bundle.

## Commands and results

Parent-run gates on 2026-12-10:

| Command | Result |
|---|---|
| `cd web && npm run check` | svelte-check: 0 errors and 0 warnings |
| `cd web && npm run test` | 139 files, 1284 tests passed |
| `cd web && npm run build` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy -p eggui-store -p eggui-server --all-targets -- -D warnings` | exit 0 |
| `cargo test -p eggui-store page -- --test-threads=1` | 42 passed; 0 failed |
| `cargo test -p eggui-server page -- --test-threads=1` | 43 passed; 0 failed; 1 ignored |
| `cargo test -p eggui-server` | 1293 passed; 4 failed; 10 ignored (531 s). The four failures are the load-sensitive set the M004 closure record already names: `memory_eval::long_horizon::long_horizon_standard` (393 s against its 120 s limit), `deep_research::tests::a_stop_during_the_fanout_does_not_enter_the_legacy_fallback`, `tests::a_call_before_its_discovery_is_refused_and_runs_no_handler` and `tests::a_plugin_run_advertises_namespaced_tools_only_when_opted_in`. Each asserts on wall-clock time or a 5-second wait that fires under the load of a 1,307-test suite; all four pass in isolation (42.70 s, 0.48 s, 0.61 s, 1.10 s) and the failing set changes between runs. |
| `cargo test -p eggui-store` | 414 passed; 1 failed (230 s). The failure is `tests::retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories`, the host-noise p95 guard the Hosting H004 closure record already records as failing at its own baseline; it passes in isolation (6.28 s). |

## Deviations and interpretations

- Work package D's separate `?sort=recent` view is not shipped. The page listing follows the server order. The page search query path calls `search_pages`, whose SQL orders by `position DESC, updated_at_ms DESC, id` (`crates/eggui-store/src/lib.rs:13608-13620`); this is not a recency-first alternate view.
- The treeitem is a `div[role=treeitem]`, and the row menu is inside it. The tree therefore owns treeitems only. This keeps the menu button from becoming a disallowed sibling in the tree (`web/src/lib/components/space/PageTree.svelte:108-161`).
- Reorder does not take a revision: order is not page content. The server test asserts the response has no `current_revision` (`crates/eggui-server/src/main.rs:30464-30480`).
- The content-write test proves the storage invariant for an edit; no agent-append-specific browser case ran in the supplied gate. The acceptance row records that limit rather than claiming that workflow was tested.

## Known risks and limits

- Portable bundles do not include positions. Import assigns them by creation time within each parent (`crates/eggui-store/src/portable.rs:6-18`; `crates/eggui-store/src/lib.rs:2623-2653`), so an imported tree uses creation order, not the order from the source bundle. The focused import test is `imported_page_positions_follow_creation_order_within_each_parent` (`lib.rs:40789` onward).
- On an in-place migration, a page edited after creation moves once to its creation place because its former order came from `updated_at_ms`. The migration test asserts this for page `b` (`lib.rs:40617-40626`).
- Browser evidence is Chromium only; Firefox and WebKit remain unverified.
