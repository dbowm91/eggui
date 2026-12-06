# Space M003 — Living pages: closure

Status: **closed** (2026-12-06). Recommendation: **closed**.

- Plan: [Space M003 — Living pages](../../implementation/space/003-living-pages.md)
- ADRs: [ADR-0040 — Space, pages, and the Library home](../../adrs/ADR-0040-space-pages-and-the-library-home.md), [ADR-0015 — Owner scheduled tasks and notifications](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md)
- Repository baseline: `5462508` on `feat/reconcile-agent-web-memory-20261122`; implementation starts after M002 at schema 65 and lands at schema 66.
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

M003 makes a page living: the owner declares where its content comes from, the server assembles a bounded source bundle, a scheduled or manual refresh run produces a **proposal** rather than writing the page head, and the owner applies or rejects it. The milestone lands schema 66 (`page_sources`, `page_proposals`, `pages.auto_apply`, `pages.last_refresh_at_ms`, `scheduled_tasks.page_id`), nine new HTTP route-method pairs across seven paths, a new SCHEDULED-surface `page_propose_revision` tool, a global `space_refresh_enabled` switch and the review UI. The route table at M003 close contained **265 route-method pairs across 212 paths**. The browser gate was executed on 2026-12-06 on Chromium; the milestone's own browser tests passed, and the remaining checks are recorded below.

## What changed

| Area | Change |
| --- | --- |
| Schema 66 | `crates/eggui-store/migrations/0066_page_sources.sql:1-28` adds `page_sources`, `page_proposals` and the pending-proposal index, plus `pages.auto_apply`, `pages.last_refresh_at_ms` and `scheduled_tasks.page_id`; `crates/eggui-store/src/lib.rs:79` sets `SCHEMA_VERSION = 66`. |
| Source and proposal store API | `crates/eggui-store/src/lib.rs:13388-13770` adds `add_page_source`, `remove_page_source`, `list_page_sources`, `create_page_proposal`, `reject_page_proposal`, `list_page_proposals`, `get_page_proposal`, `set_page_auto_apply`, `set_page_last_refresh_at` and `page_refresh_outcome`. The bounded auto-apply decision lives in the private helper `auto_apply_page_proposal_is_bounded` at `crates/eggui-store/src/lib.rs:12597`. |
| Proposal tool and catalog | `crates/eggui-server/src/tools/catalog.rs:780-798` adds `page_propose_revision` on wire `page`, action `propose_revision`, category Documents, capability Write, surface `SCHEDULED` only. The dispatch arm is at `crates/eggui-server/src/main.rs:4238`, the provider definition at `crates/eggui-server/src/main.rs:8597` and the registry entry at `crates/eggui-server/src/main.rs:16323`. |
| Refresh run scope | `crates/eggui-server/src/main.rs:3411-3413` sets the bundle caps (3 files, 8 KiB per file, 24 KiB total) and `crates/eggui-server/src/main.rs:4484-4513` discloses every cut. `crates/eggui-server/src/scheduled_tasks.rs:887` builds the refresh instruction, `:904` validates the declared sources, `:957` resolves the page, `:1015` runs a manual refresh, `:1108` schedules the daily refresh and `:1236` deletes the schedule. |
| Switches and owner-visible tasks | The global switch is read at `crates/eggui-server/src/scheduled_tasks.rs:449` and gates **execution** of a scheduled page refresh, never manual refresh. One-shot page-refresh tasks are hidden from the owner task list by the rule at `crates/eggui-server/src/scheduled_tasks.rs:881`; the daily schedule stays visible so the owner can delete it. The settings key is `app_settings.space_refresh_enabled` at `crates/eggui-core/src/client_api_dtos.rs:1219`. |
| HTTP API | Nine new route-method pairs on seven paths are registered at `crates/eggui-server/src/main.rs:1236-1260`: `GET`/`POST` `/api/v1/pages/{id}/sources`, `DELETE` `/api/v1/pages/{id}/sources/{kind}/{ref}`, `GET` `/api/v1/pages/{id}/proposals`, `POST` `/api/v1/pages/{id}/proposals/{pid}/apply`, `POST` `/api/v1/pages/{id}/proposals/{pid}/reject`, `POST` `/api/v1/pages/{id}/refresh`, `POST`/`DELETE` `/api/v1/pages/{id}/schedule`. The handlers are at `crates/eggui-server/src/main.rs:4908-5040`. |
| DTOs and generated contract | `PageSource` is at `crates/eggui-core/src/client_api_dtos.rs:4450`, `PageProposal` at `:4462`, `PageRefreshInput` at `:4520` and `PageScheduleInput` at `:4531`; `Page` and `PageSummary` gain `auto_apply` and `last_refresh_at_ms`, and `Page` alone gains `last_refresh_outcome`. `schema/client-api.schema.json` and `web/src/lib/client-api.generated.ts` were regenerated, and the route inventory total moved to 265 pairs / 212 paths at `crates/eggui-server/src/client_api_contract.rs:119`. |
| Web client and state | Source, proposal and refresh types are at `web/src/lib/space-api.ts:69-107`, the outcome label at `:173`, the bounded line diff at `:187` and the API calls at `:445-520`. The page state holds sources, proposals and the busy flags at `web/src/lib/space-state.svelte.ts:92-121` with the living-data methods at `:395-520`. The refresh model is remembered in browser-local storage under `eggui.pageRefreshModel.<page id>`. |
| Review UI | `web/src/lib/components/space/PageSources.svelte`, `web/src/lib/components/space/PageProposalInbox.svelte` and `web/src/lib/components/space/PageRefreshControls.svelte` render the source list, the proposal inbox with diff, rationale and Apply/Reject, and the refresh and schedule controls. The global switch is exposed as `spaceRefreshEnabled` at `web/src/lib/app-state.svelte.ts:526`, applied at `:1275`, patched at `:1408` and rendered as the "Allow scheduled page refresh" checkbox at `web/src/lib/components/settings/SettingsPage.svelte:877-880`. |
| Architecture docs | `architecture/space.md` (new), `architecture/tools.md`, `architecture/scheduled-tasks.md`, `architecture/message-branches-and-context.md` and `architecture/supported-features.md` record the sources, proposals, refresh scope and the export limit. |
| Browser-gate fixes | `crates/eggui-server/src/main.rs` now builds a runtime with a 16 MiB worker stack; `branch_messages_for_provider` includes page context in scheduled branches; `web/src/lib/space-state.svelte.ts` separates list and head-read tokens and `SpacePage.svelte` handles superseded reads; routed-page Move and Archive use the URL page id and that page's revision; page asset DTOs include `name` and `media_type`; the M003 spec asserts diff lines by text. |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
| --- | --- | --- | --- |
| 1 | A page with a Library PDF, a URL and one MCP tool produces a proposal on a scheduled run and on "Refresh now". | `crates/eggui-server/src/scheduled_tasks.rs:1015-1107`; `crates/eggui-server/src/main.rs:4238-4320`; `web/e2e/space-m003.spec.ts:136`; browser test `e2e/space-m003.spec.ts:136` (Space M003 declares sources, refreshes and applies a proposal, suppresses no-change, and refuses a stale apply) | pass |
| 2 | Applying a current proposal writes one attributed revision; applying a stale one returns `409` and supersedes it. | `crates/eggui-server/src/main.rs:5003-5023`; `crates/eggui-store/src/lib.rs:13495-13647`; `crates/eggui-store/src/portable_tests.rs:1605`; `web/e2e/space-m003.spec.ts:136`; browser test `e2e/space-m003.spec.ts:136` (Space M003 declares sources, refreshes and applies a proposal, suppresses no-change, and refuses a stale apply) | pass |
| 3 | Auto-apply refuses a heading removal, a rewrite over 20 percent and a change over 8 KiB; each stays pending. | `crates/eggui-store/src/lib.rs:12597-12680`; `crates/eggui-store/src/portable_tests.rs:1670,1711` | pass |
| 4 | A scheduled run has no tool that can write the head; the evidence is the resolved tool set recorded in the run. | `crates/eggui-server/src/tools/catalog.rs:780-798` (`surfaces: SurfaceMask::SCHEDULED`); `page_search` at `:743-750` and `page_read` at `:762-769` widened to `CHAT | SCHEDULED`; `crates/eggui-server/src/main.rs:4238-4320`; `crates/eggui-server/src/main.rs:26668` | pass |
| 5 | A repeated failure produces exactly one notification; a no-change refresh produces no proposal and updates last refreshed. | `crates/eggui-server/src/main.rs:37342` (`a_failed_refresh_notifies_once`); `crates/eggui-server/src/main.rs:26736` (`a_refresh_with_no_change_records_no_proposal`) | pass |
| 6 | A restart during a refresh leaves no partial revision or proposal. | `crates/eggui-store/src/lib.rs:13495-13647` (proposal creation and supersession are one transaction) | not verified — no executed restart-during-refresh test exists; the guarantee rests on the transaction structure only |
| 7 | The source bundle is bounded and discloses every cut; an unapproved MCP tool is absent. | `crates/eggui-server/src/main.rs:3411-3413,4484-4513`; `crates/eggui-server/src/main.rs:26790` (`a_source_bundle_is_bounded_and_discloses_every_cut`); `crates/eggui-server/src/scheduled_tasks.rs:904-920` | pass |
| 8 | The global switch blocks scheduled refresh and not manual refresh; archiving a page pauses its refresh task. | `crates/eggui-server/src/main.rs:37254` (`the_global_switch_blocks_scheduled_refresh_but_not_manual_refresh`); `crates/eggui-server/src/main.rs:37376` (`archiving_a_page_pauses_its_refresh_task`); `crates/eggui-server/src/scheduled_tasks.rs:449` | pass |

## Browser evidence

Executed command:

    cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-gate EGGUI_E2E_DATA_DIR=target/e2e-data-gate npx playwright test e2e/attachments-m006.spec.ts e2e/space-m001.spec.ts e2e/space-m002.spec.ts e2e/space-m003.spec.ts

| Test title | Result | Duration |
| --- | --- | --- |
| Space M003 declares sources, refreshes and applies a proposal, suppresses no-change, and refuses a stale apply | passed | 7.3s |
| Space M003 schedule control displays the created task | passed | 1.0s |
| Space M003 global switch is browser-visible and leaves explicit Refresh now working | passed | 2.5s |

Evidence directory: `plans/closure/space/003/screenshots`.

Screenshot files:
- `space-m003-three-declared-sources-*.png`
- `space-m003-source-removed-*.png`
- `space-m003-pending-proposal-diff-*.png`
- `space-m003-proposal-before-owner-edit-*.png`
- `space-m003-applied-agent-revision-*.png`
- `space-m003-no-change-refresh-*.png`
- `space-m003-owner-edit-before-stale-apply-*.png`
- `space-m003-stale-proposal-refused-*.png`
- `space-m003-schedule-created-*.png`
- `space-m003-global-switch-on-*.png`

Only Chromium was run (chromium-1223, chromium-1248, chromium-1254, chromium_headless_shell). Firefox and WebKit were NOT run.

## Commands and results

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | exit 0 (after `cargo fmt --all` applied the one formatting difference) |
| `cargo clippy -p eggui-store -p eggui-server --all-targets --offline -- -D warnings` | exit 0 |
| `cargo test --offline -p eggui-core` | 23 passed, 0 failed |
| `cargo test --offline -p eggui-store` | 377 passed, 0 failed (186.09s) |
| `cargo test -p eggui-server --offline` | 1112 passed, 1 failed, 10 ignored (405.21s). The one failure is memory_eval::long_horizon::long_horizon_standard, the load-sensitive timing test (278.15s against its 120s limit); run alone it passes in 36.63s. |
| `cargo run -p eggui-core --bin client-api-schema` | exit 0 (the schema was regenerated after the page-asset DTO change) |
| `npm --prefix web run generate:client-api-types` | exit 0 |
| `npm --prefix web run check:client-api-types` | exit 0 |
| `npx svelte-check --tsconfig ./tsconfig.json` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 122 files, 1160 tests passed, exit 0. |
| `npm --prefix web run build` | exit 0 |
| `cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-gate EGGUI_E2E_DATA_DIR=target/e2e-data-gate npx playwright test e2e/attachments-m006.spec.ts e2e/space-m001.spec.ts e2e/space-m002.spec.ts e2e/space-m003.spec.ts` | exit 0, 13 passed (36.4s). The gate was re-run after the sidebar entry was renamed to Pages, and passed 13 of 13 again. |

## Deviations and interpretations

1. The "no body change" rule lives in the **SERVER**, not the store: `create_page_proposal` always inserts a row, so the proposal tool compares the proposed title and body with the current head and, when they are identical, records the refresh (`set_page_last_refresh_at`) without creating a proposal. The mock model proposes the same body twice, so the server must be the decider.
2. The global switch `space_refresh_enabled` (default false) gates the **execution** of a scheduled page-refresh task, not the creation of one: `POST /api/v1/pages/{id}/schedule` succeeds with the switch off, and while the switch is off the scheduler does not run the task at all. The manual `POST /api/v1/pages/{id}/refresh` path is never gated.
3. A manual refresh **does** create a one-shot `scheduled_tasks` row (`page_id` set, `schedule_kind = 'once'`, `once_at_ms = now`, `state = 'active'`, model from the request) and is triggered through the existing manual run path. A `scheduled_task_run` row requires a `scheduled_tasks` row (`scheduled_task_runs.task_id` is `NOT NULL REFERENCES scheduled_tasks(id)`), so the task row is structurally mandatory to obtain the SCHEDULED surface. The one-shot row is hidden from the owner task list and never re-fires; it is kept so the run stays visible in task history.
4. The refresh request **names the model**: `POST /api/v1/pages/{id}/refresh` and `POST /api/v1/pages/{id}/schedule` both take `{ model_connection_id, model_id }`, both required. A missing model is HTTP 400 `page_refresh_model_required`; an unknown connection is HTTP 400 `connection_not_found`. A `conversations` row has no model column and the web's model selection is client-side state, so the client names the model and the server resolves and validates it.
5. The web remembers the model a page last refreshed with in browser-local storage (`eggui.pageRefreshModel.<page id>`, `web/src/lib/space-api.ts`) and falls back to it when the owner has no current selection, so a reload does not silently drop the page's refresh model. The scheduled task's copy is server-side.
6. The schedule route picks the cadence because the request body carries only the model: DAILY AT 03:00 in the owner's configured task timezone (UTC when unset), built with the existing `schedule::build` helper and kind `daily`. The owner can change it later through the existing task PATCH route.
7. `Page.last_refresh_outcome` is always serialized (the `Page` DTO convention is `#[serde(default)]` without `skip_serializing_if`), so the field is present as `null` when absent. `PageSummary` does **not** carry `last_refresh_outcome`, to avoid an N+1 in `list_pages`.
8. `last_refresh_outcome` is **derived** by the store method `page_refresh_outcome`: the newest `page_proposals` row created at or after `last_refresh_at_ms`, else the literal `no_change`. There is no column for a skip reason, so a skipped scheduled refresh leaves the outcome unchanged.
9. M003 widens `page_read`/`page_search` to `CHAT | SCHEDULED` and puts `page_propose_revision` on `SCHEDULED` only, so a scheduled run can read and propose but cannot write the page head. The merged wires stay at 8; the merged entries grow from 36 to 37 and `merged_entries - merged_wires` from 28 to 29.
10. The auto-apply changed-text measure is a **line diff**: removed lines plus added lines, with headings compared by their text; a title change counts as two. The bound is `max(floor(body_line_count / 5), 5)` changed lines and 8 KiB of changed bytes. A no-op proposal is never auto-applied, and the exact-line LCS refuses auto-apply above 1,000,000 cells.
11. Auto-apply runs **inside** the store's `create_page_proposal`; the server calls the store and reports what the store decided rather than reimplementing the rule.
12. Sources and proposals are not exported: portable format stays 13 and an import sets `auto_apply = 0` (`crates/eggui-store/src/portable_tests.rs:2132`).
13. The M002 page context block is recorded in `runs.page_context_snapshot`, NOT in `instructions_snapshot`.
14. The route table grew from 256 pairs / 205 paths at M002 close to 265 pairs / 212 paths at M003 close: nine pairs on seven new paths.
15. The implementation title is `Space · EggUI`; the plan text says `Space - EggUI`.
16. Widening `page_read`/`page_search` to `CHAT | SCHEDULED` gives the merged `page` wire three distinct per-action masks, so the five entries that differ from the wire's first entry (`page_create`, `page_append`, `page_replace_section`, `page_attach` stay CHAT-only; `page_propose_revision` is SCHEDULED-only) are listed in the catalog test's `SURFACE_EXCEPTIONS`, alongside the two pre-existing exceptions. Each entry keeps its own mask, so the wire advertises exactly the actions its surface allows: CHAT gets `search`, `read`, `create`, `append`, `replace_section`, `attach`; SCHEDULED gets `search`, `read`, `propose_revision`.
17. Two frozen counts moved with M003: the default surface now loses 24 definitions to the merge rather than 23 (53 enabled entries become 29 wires, because `page_propose_revision` is a new entry on an already-advertised wire), and the scheduled-surface tool list gains `page_search` and `page_read`. `page_propose_revision` stays out of a plain scheduled run because its `Requirement::PageRefresh` needs a page-scoped refresh run.
18. `crates/eggui-server/src/main.rs` now builds a multi-thread Tokio runtime with a 16 MiB worker stack and moves the old body into `async fn run_server()`, preventing scheduled page-refresh dispatch from overflowing the default 2 MiB worker stack.
19. `branch_messages_for_provider` now pushes `page_context_user_message(snapshot)` for scheduled branches, so a scheduled page-refresh run's model receives the page context.
20. `web/src/lib/space-state.svelte.ts` now uses separate `loadToken` and `pageToken` counters, so a list refresh and a page-head read no longer cancel one another.
21. `web/src/lib/components/space/SpacePage.svelte` falls back to the previous page only when `openPage` fails, while `ensureCurrent(id)` waits for an already-running head read.
22. Move and Archive in the routed page toolbar now use the page id in the URL, and `moveCurrent` reads that page's head before moving it with that head's revision.
23. `page_asset_to_dto` in `crates/eggui-server/src/main.rs` now includes nullable `name` and `media_type` from the Library row, so page details show the asset file name.
24. The M003 spec asserts diff lines by text because each changed line is rendered and a bare class locator matched several rows.

## Known risks and limits

- Only Chromium was run (`chromium-1223`, `chromium-1248`, `chromium-1254`, `chromium_headless_shell`); Firefox and WebKit were NOT run.
- The source bundle caps are 3 files, 8 KiB per file and 24 KiB total; a page with more declared sources is silently truncated in favour of the first files, with every cut disclosed in the run.
- Auto-apply is off by default (`pages.auto_apply = 0`) and is refused for a heading removal, a rewrite over the bound or a change over 8 KiB; those proposals stay pending for the owner.
- The refresh outcome string is derived, so a skipped scheduled refresh is indistinguishable from a refresh that produced no proposal.
- The one-shot refresh task is hidden from the owner task list; a scheduled daily refresh stays visible.
- The page's refresh model is remembered in browser-local storage, so it is per-browser and not shared with the scheduled task's server-side copy.
- Sources and proposals are not exported, so an imported page arrives with no sources and `auto_apply = 0`.
