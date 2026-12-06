# Space M001 — Pages core and the Space surface: closure

Status: **closed** (2026-12-06). Recommendation: **closed**.

- Plan: [Space M001 — Pages core and the Space surface](../../implementation/space/001-pages-core-and-the-space-surface.md)
- ADR: [ADR-0040 — Space, pages, and the Library home](../../adrs/ADR-0040-space-pages-and-the-library-home.md)
- Repository baseline: `5462508` on `feat/reconcile-agent-web-memory-20261122`; SQLite schema 63.

## Result

M001 delivers the durable page tree, revision-checked Markdown editing, page assets, Markdown export and the Space Pages/Files surface. It adds schema 64 and portable format 12. At M001 close, the route contract contained **254 route-method pairs across 204 paths**. The route scanner matches `get/post/put/patch/delete` calls; Axum `head(...)` is invisible to it (`crates/eggui-server/src/client_api_contract.rs:30-31`). The browser gate was executed on 2026-12-06 on Chromium; the milestone's own browser tests passed, and the remaining checks are recorded below.

## What changed

| Area | Change |
| --- | --- |
| Storage and portability | `crates/eggui-store/migrations/0064_pages.sql:1-41` adds pages, retained revisions and page-asset references at schema 64. Page creation and revision insertion are in `crates/eggui-store/src/lib.rs:12842-12881`; pruning keeps revision 1 plus the newest 50 at `crates/eggui-store/src/lib.rs:12805-12810`. Portable export selects format 12 for pages at `crates/eggui-store/src/lib.rs:10741-10752`; unavailable page-asset references are dropped with a warning at `crates/eggui-store/src/portable.rs:1495-1502,1618-1636`. |
| Server and client contract | Nine page paths with 11 route-method pairs are registered at `crates/eggui-server/src/main.rs:1229-1238,1243-1247`. Page DTOs and the schema catalog are at `crates/eggui-core/src/client_api_dtos.rs:4368-4421` and `crates/eggui-core/src/client_api.rs:265-274`. The generated schema and TypeScript include page types at `schema/client-api.schema.json:11390` and `web/src/lib/client-api.generated.ts:4387-4397`; the route contract is `schema/client-api-routes.json:1`. |
| Space routes and legacy Library link | The route union and parsing cover Space Pages/Files and map legacy `#/library?asset=...` to Files at `web/src/lib/routes.ts:1-10,60-79`; `web/src/lib/router.svelte.ts:34-44` replaces the legacy hash. Space embeds the existing Library Files view at `web/src/lib/components/space/SpacePage.svelte:8,241-246`, with the Space sidebar entry at `web/src/lib/components/layout/SidebarContent.svelte:436-444` and Library view in `web/src/lib/components/library/LibraryPage.svelte:1-15`. |
| Page UI and client state | Page list/create and client state loading are at `web/src/lib/space-api.ts:330-354` and `web/src/lib/space-state.svelte.ts:137-159`. The tree's keyboard navigation/focus handling is at `web/src/lib/components/space/PageTree.svelte:29-61`; the conflict banner preserves the draft at `web/src/lib/components/space/PageEditor.svelte:75-85`; page asset preview is at `web/src/lib/components/space/PageDetails.svelte:122-137`. |
| Sanitized page rendering and title | Page Markdown uses the shared DOMPurify pipeline at `web/src/lib/markdown.ts:124-134`. The document title is `Space · EggUI` at `web/src/lib/app-state.svelte.ts:2377-2379`. |
| Shared list and page-head loading | `web/src/lib/space-state.svelte.ts` now uses separate `loadToken` and `pageToken` counters so list refreshes and page-head reads do not cancel each other or leave a stale parent link. |
| Superseded page-head reads | `openPage` distinguishes opened, superseded and failed reads, and `web/src/lib/components/space/SpacePage.svelte` falls back only on failure while `ensureCurrent(id)` waits for an existing head read. |
| Routed-page toolbar | Move and Archive use the page id in the URL, and `moveCurrent` reads that page's head before moving with its revision, preventing stale-page actions and stale-revision conflicts. |
| Shared tree expansion state | Expanded page ids now live in Space state through `expandedPageIds`, `isExpanded` and `toggleExpanded`, and `PageTree.svelte` uses that state. |
| Page asset details | The page-asset DTO in `crates/eggui-server/src/main.rs` now includes nullable `name` and `media_type` from the Library row so the details pane can show the file name without the whole Library list. |
| M001 test correction | `web/e2e/space-m001.spec.ts` locates archived tree rows by page id because an archived row includes an `Archived` badge in its accessible name. |
| Page creation transition | The editor is disabled while a page is being created, preventing transitional typing from landing on the page about to be replaced and preventing the route effect from reopening the previous page mid-create. |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
| --- | --- | --- | --- |
| 1 | A page, a subpage and a revision survive a server restart and appear after a fresh load. | `crates/eggui-store/src/lib.rs:12842-12881`; browser test `e2e/space-m001.spec.ts:24` (Space M001 browser gate at 1440 pixels). | pass |
| 2 | A stale save is refused with a conflict and the draft is preserved; no path overwrites a newer revision. | `crates/eggui-store/src/lib.rs:12644-12652`; `web/src/lib/space-state.svelte.ts:248-258`; `npm --prefix web run test` | pass |
| 3 | Revision retention is bounded at 51 rows per page and revision 1 survives. | `crates/eggui-store/src/lib.rs:12805-12810`; `cargo test --offline -p eggui-store` | pass |
| 4 | A Library image inserted into a page renders; deleting the page then purging the asset removes the bytes; purging while the page exists is refused with a page-specific message. | `crates/eggui-store/src/lib.rs:13317-13342`; `web/src/lib/components/space/PageDetails.svelte:122-137`; browser test `e2e/space-m001.spec.ts:24` (Space M001 browser gate at 1440 pixels). | pass |
| 5 | A page tree exports to Markdown and round-trips through format 12; a missing attachment only warns. | `crates/eggui-store/src/lib.rs:10741-10752`; `crates/eggui-store/src/portable.rs:1495-1502,1618-1636`; `cargo test --offline -p eggui-store` | pass |
| 6 | The Markdown preview rejects a raw `<script>`, an `onerror` attribute and a `javascript:` URL. | `web/src/lib/markdown.ts:124-134`; `npm --prefix web run test` | pass |
| 7 | The browser gate passes at 1440 and 390 pixels, by keyboard, with focus restored after every tree operation. | Browser tests `e2e/space-m001.spec.ts:24` (Space M001 browser gate at 1440 pixels) and `e2e/space-m001.spec.ts:24` (Space M001 browser gate at 390 pixels). | pass |

## Browser evidence

The browser gate was executed on 2026-12-06 on Chromium. The exact command was:

    cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-gate EGGUI_E2E_DATA_DIR=target/e2e-data-gate npx playwright test e2e/attachments-m006.spec.ts e2e/space-m001.spec.ts e2e/space-m002.spec.ts e2e/space-m003.spec.ts

Evidence directory: `plans/closure/space/001/screenshots`.

Screenshots: `space-m001-desktop-1440-pages.png`, `space-m001-narrow-390-pages.png`, `space-m001-desktop-1440-legacy-library-link.png`, `space-m001-narrow-390-legacy-library-link.png`.

| Spec | Test | Result |
| --- | --- | --- |
| `e2e/space-m001.spec.ts:24` | Space M001 browser gate at 1440 pixels | passed (4.4s) |
| `e2e/space-m001.spec.ts:24` | Space M001 browser gate at 390 pixels | passed (4.5s) |

Only Chromium was run (`chromium-1223`, `chromium-1248`, `chromium-1254`, `chromium_headless_shell`). Firefox and WebKit were NOT run.

## Commands and results

The following final-tree command results are transcribed from the verified closure fact sheet; no build or test command was run while preparing this record.

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | exit 0 (after `cargo fmt --all` applied the one formatting difference) |
| `cargo clippy -p eggui-store -p eggui-server --all-targets --offline -- -D warnings` | exit 0 |
| `cargo test --offline -p eggui-core` | 23 passed, 0 failed |
| `cargo test --offline -p eggui-store` | 377 passed, 0 failed (186.09s) |
| `cargo test -p eggui-server --offline` | 1112 passed, 2 failed, 10 ignored (527.16s). Both failures are load-sensitive timeouts that pass on their own: the plugin run test in 0.86s and memory_eval::long_horizon::long_horizon_standard, the timing test, in 42.55s. |
| `cargo test -p eggui-server --offline local_ops` | 11 passed, 0 failed |
| `cargo run -p eggui-core --bin client-api-schema` | exit 0 (the schema was regenerated after the page-asset DTO change) |
| `npm --prefix web run generate:client-api-types` | exit 0 |
| `npm --prefix web run check:client-api-types` | exit 0 |
| `npx svelte-check --tsconfig ./tsconfig.json` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 122 files, 1160 tests passed, exit 0. |
| `npm --prefix web run build` | exit 0 |
| `cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-gate EGGUI_E2E_DATA_DIR=target/e2e-data-gate npx playwright test e2e/attachments-m006.spec.ts e2e/space-m001.spec.ts e2e/space-m002.spec.ts e2e/space-m003.spec.ts` | exit 0, 13 passed (36.4s). The gate was re-run after the sidebar entry was renamed to Pages, and passed 13 of 13 again. |

## Deviations and interpretations

1. The title is rendered as `Space · EggUI` rather than the plan's `Space - EggUI`, matching the existing title separator convention.
2. The `library` route variant was removed rather than left dormant; `parseHash` maps `#/library?asset=x` to Space Files and `router.sync()` rewrites the hash once with `history.replaceState`, preserving old links without adding a Back-history entry.
3. Page search is literal rather than LIKE-pattern matching: the store uses `instr(lower(title),lower(?4))` (and the body equivalent) and the client sends the query literally.
4. The Space list refresh and page-head read now use separate `loadToken` and `pageToken` counters in `web/src/lib/space-state.svelte.ts`, avoiding cancellation that left the refreshed tree with a stale parent link.
5. `openPage` returns opened, superseded or failed; the route effect in `web/src/lib/components/space/SpacePage.svelte` falls back to the previous page only on failure, and `ensureCurrent(id)` waits for an in-flight head read rather than starting another.
6. Move and Archive use the page id in the URL, and `moveCurrent` reads that page's head and moves it using its revision so the toolbar cannot act on a stale page or hit a stale-revision conflict.
7. Expanded page ids are stored in Space state through `expandedPageIds`, `isExpanded` and `toggleExpanded`, so `PageTree.svelte` preserves branches when switching to Files and back.
8. The page-asset DTO in `crates/eggui-server/src/main.rs` now includes nullable `name` and `media_type` values from the Library row, and the client-api schema and generated TypeScript types were regenerated.
9. The M001 browser spec now finds archived tree rows by page id because an archived row carries an `Archived` badge in its accessible name.
10. The editor is disabled during page creation so transitional typing cannot land on the page about to be replaced, and the route effect no longer reopens the previous page mid-create.
11. The sidebar entry is labelled **Pages**. ADR-0040 decision 1 and this plan's section 5.4 named the single left-hand row 'Space'. By owner direction on 2026-12-06 the row reads 'Pages', because the owner opens the Pages view first and expected the entry to say so. The row still navigates to `#/space/pages`, the page heading, the route and the API keep the word Space, and the two views remain the Pages and Files tabs inside the page. ADR-0040 carries a dated annotation rather than a rewrite. No schema, route or test changed: the browser gate navigates to `#/space/pages` directly, so the label is presentation only. The gate was re-run on the renamed tree and passed 13 of 13 again.

12. The attachment-reference read in `crates/eggui-server/src/local_ops.rs` no longer unions the page, Library and coding sources in one statement. It reads each source table the database actually has, because Space M001's `page_assets` source does not exist in a database older than schema 64: the first form made `eggui backup` and `eggui restore` fail on an older database, and a restore of an archive made before Space M001 was refused with "Attachment references could not be read." `referenced_ids_reads_a_database_without_the_page_asset_table` covers it, and `eggui backup` on a schema-63 database now succeeds where it failed before.

## Known risks and limits

- The M001 browser gate passed at 1440 and 390 pixels on Chromium, with screenshots recorded; Firefox and WebKit were not run.
- The tree has no rich-text editing and no comments.
- The recorded route count is scanner-specific: `head(...)` is not recognized by the route-method regex.
- Page search is literal; wildcard characters are not interpreted as SQL LIKE patterns.