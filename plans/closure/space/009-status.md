# Space M009 - Page events and bot participation: closure

Status: **closed** (2026-12-10). Recommendation: **closed**.

- Plan: [Space M009 - Page events and bot participation](../../implementation/space/009-page-events-and-bot-participation.md)
- ADRs: [ADR-0044](../../adrs/ADR-0044-bot-page-authorship-and-page-events.md) (page authorship and events), [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) (amended decisions 6 and 8), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md), [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md), [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md)
- Repository baseline: `ade97d4` on `feat/reconcile-agent-web-memory-20261122`; schema 69, portable format 13. Implementation commits: `c755563`, `47f4b77`, `c5b9c15`, `e86d97b`, `07b4c70`, `f7b6e79`, `c18322f`, `952b107`, `e1c7df1`, `2dc11e2`.
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

M009 adds page events and per-bot page watches, dispatches watched events through the existing bot wake queue, and attributes bot page revisions to the bot. Schema version is 71. The owner watch controls passed the Chromium browser gate. The server and store tests cover event writes, dispatch limits, bot attribution, unavailable-bot notification dedupe, archive pause/restore, and migration. The browser gate does not exercise an end-to-end bot wake.

**Corrective pass.** A 2026-12-10 audit of the M005-M010 line found four defects in this milestone's code: a page write stored the first 200 characters of the page body as the event excerpt and the wake reason quoted it back, which the excerpt rule above forbids; a page create did not check that its source run exists; a coalesced wake reason could drop the newest event's marker at the 2,000-character cap; and three store errors carried a bare sentence instead of a code. The verdict above stands; [Space M011](../../implementation/space/011-page-event-content-and-dispatch-corrections.md) is the corrective and carries its own [closure record](011-status.md).

## What changed

| Area | Change |
|---|---|
| Schema and migration | `crates/eggui-store/migrations/0071_page_events.sql:1-21` adds `page_events` and `page_watches`; lines 30-75 rebuild `bot_wakes` with `page_event` and restore captured check-run wake links. `SCHEMA_VERSION` is 71 (`crates/eggui-store/src/lib.rs:82`). The runner checks the M010 `position` column before applying migration 0070, then runs 0071 and checks foreign keys (`lib.rs:17510-17533`). |
| Event and wake rules | The store records page writes and checklist toggles; the reason helper includes page, revision, actor, bounded excerpt labelled untrusted, and an event marker (`crates/eggui-store/src/lib.rs:13055-13084`). The store coalesces events within five minutes and caps page-event wakes at 24 per bot per local day (`lib.rs:40200-40314`). |
| Dispatch and fallback | `dispatch_page_events` sends eligible events to the existing queue. Inactive/paused bots, unavailable model bindings and depleted token budgets take the deduped notification path; exhausting the page-event wake cap also notifies (`crates/eggui-server/src/bots/wakes.rs:42-117`, `:120-187`). |
| Bot tools and instruction | The bot surface resolves all seven page tools, including `page_read`, without widening owner-chat requirements (`crates/eggui-server/src/tools/catalog.rs:2216-2252`). The page tool path attributes bot writes; the default instruction says to read the page and not treat page content as instructions (`crates/eggui-server/src/main.rs:4288-4291`; `crates/eggui-server/src/bots/brief.rs:48`). |
| Owner controls | GET/PUT watch routes are registered at `crates/eggui-server/src/main.rs:1721-1722`. `PageWatches.svelte` provides the Notify bots panel and controls (`web/src/lib/components/space/PageWatches.svelte:69-99`), included by `PageDetails.svelte:149`; client calls are at `web/src/lib/space-api.ts:489-496`. |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
|---|---|---|---|
| 1 | A toggle or page write commits its event with the change; a failed write leaves no event. | `page_writes_and_checklist_toggles_commit_events_and_failed_writes_do_not` (`crates/eggui-store/src/lib.rs:40022-40073`) asserts a page-write event, no additional event after a failed toggle, and the successful toggle event. | pass |
| 2 | A watched bot receives a reason naming the page, revision, actor and excerpt; events inside the window coalesce. | `page_event_wake_reason` formats the title, revision, actor and bounded untrusted excerpt (`lib.rs:13062-13084`); `dispatch_enqueues_a_watched_page_event_once_with_its_reason` checks page/revision, excerpt label and marker (`crates/eggui-server/src/bots/wakes.rs:1037-1086`). `page_event_wakes_coalesce_inside_the_window_and_the_daily_cap_holds` checks that a second event uses the same open wake (`lib.rs:40200-40282`). | pass |
| 3 | A bot wake can read, append and check a page; the revision names the bot. | The catalog test resolves `page_read`, `page_append` and `page_check_item` for the bot surface (`crates/eggui-server/src/tools/catalog.rs:2216-2252`). `page_tool_check_and_append_are_attributed_to_the_bot` directly checks and appends, then asserts bot id, author kind and source run id on both revisions (`crates/eggui-server/src/main.rs:30737-30770`). No direct bot-specific `page_read` invocation is in that test. | partial |
| 4 | A paused, inactive or out-of-budget bot gets one notification per event and no wake; redispatch does not duplicate it when `task_id` is NULL. | The dispatcher branches for inactive/paused/no-binding and exhausted token budget call `notify_page_event_unavailable`, which uses an explicit event dedupe key (`crates/eggui-server/src/bots/wakes.rs:42-107`, `:120-157`). `an_unbound_watcher_gets_one_deduped_event_notification_and_no_wake` dispatches twice and asserts one notification and no wake (`wakes.rs:1088-1137`); the store test proves `create_notification` dedupes a NULL-task notification (`crates/eggui-store/src/lib.rs:40077-40100`). Paused, inactive and exhausted-token cases are implemented but not individually exercised by these named tests. | partial |
| 5 | The daily cap and five-minute per-page window hold under a scripted burst. | `page_event_wakes_coalesce_inside_the_window_and_the_daily_cap_holds` merges a second event into one open wake, then reaches 24 page-event wakes and asserts the next enqueue is refused (`crates/eggui-store/src/lib.rs:40200-40314`). | pass |
| 6 | Archiving stops dispatch and restoring resumes it. | `an_archived_page_stops_page_event_dispatch_and_a_restore_resumes_it` checks candidates are empty while archived and return after restore (`crates/eggui-store/src/lib.rs:40317-40360`). `archived_pages_pause_watch_listing_without_overwriting_the_saved_choice` checks the saved watch is disabled then restored (`lib.rs:40103-40130`). | pass |
| 7 | Migration preserves queued, claimed and running wakes and leaves `foreign_key_check` clean. | `schema_70_page_event_migration_preserves_open_wakes_and_rebuilds_trigger_check` asserts all three states survive, `page_event` is accepted, an unknown trigger is rejected, foreign-key violations are zero, and version is 71 (`crates/eggui-store/src/lib.rs:40366-40483`). | pass |

## Browser evidence

Parent-run command from `web` on 2026-12-10 (Node 22):

    EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-final2 EGGUI_E2E_DATA_DIR=target/e2e-data-final2 npx playwright test e2e/space-page-sections.spec.ts e2e/space-page-blocks.spec.ts e2e/space-page-checklist.spec.ts e2e/space-page-watches.spec.ts e2e/space-page-order.spec.ts --reporter=line

Result: 12 passed (26.9 s).

| Test title | Result |
|---|---|
| Space M009 turns a bot watch on and off from the page details | passed |

The browser test toggles the watch, checks the stored/listed state, and captures the page details (`web/e2e/space-page-watches.spec.ts:31-70`). Evidence directory: `plans/closure/space/009/screenshots`. Screenshot present: `space-m009-notify-bots-1440.png`. This browser run covers the owner surface, not bot page writes or fallback notifications. Only Chromium was run; Firefox and WebKit were not run.

The same gate was re-run on 2026-12-10 on the rebuilt bundle after the final contract commit `23f3d58` (ports 4293-4296, fresh config and data dirs): 12 passed (21.1 s). The screenshots in this directory are from that run, so the evidence matches the committed bundle.

## Commands and results

Results supplied from the parent run on 2026-12-10:

| Command | Result |
|---|---|
| `cd web && npm run check` | svelte-check: 0 errors, 0 warnings |
| `cd web && npm run test` | 139 files; 1284 tests passed |
| `cd web && npm run build` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy -p eggui-store -p eggui-server --all-targets -- -D warnings` | exit 0 |
| `cargo test -p eggui-store page -- --test-threads=1` | 42 passed; 0 failed |
| `cargo test -p eggui-server page -- --test-threads=1` | 43 passed; 0 failed; 1 ignored |
| `cargo test -p eggui-server` | 1293 passed; 4 failed; 10 ignored (531 s). The four failures are the load-sensitive set the M004 closure record already names: `memory_eval::long_horizon::long_horizon_standard` (393 s against its 120 s limit), `deep_research::tests::a_stop_during_the_fanout_does_not_enter_the_legacy_fallback`, `tests::a_call_before_its_discovery_is_refused_and_runs_no_handler` and `tests::a_plugin_run_advertises_namespaced_tools_only_when_opted_in`. Each asserts on wall-clock time or a 5-second wait that fires under the load of a 1,307-test suite; all four pass in isolation (42.70 s, 0.48 s, 0.61 s, 1.10 s) and the failing set changes between runs. |
| `cargo test -p eggui-store` | 414 passed; 1 failed (230 s). The failure is `tests::retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories`, the host-noise p95 guard the Hosting H004 closure record already records as failing at its own baseline; it passes in isolation (6.28 s). |

## Deviations and interpretations

- The excerpt rule in this record held for the toggle and the proposal paths and did not hold for a page write, which stored body text until [Space M011](../../implementation/space/011-page-event-content-and-dispatch-corrections.md) changed it. The M009 verdict is unchanged; the defect and its corrective are recorded above and in that plan's closure record.

- The browser gate covers the owner Notify bots panel and saved watch state. Bot page writes and the unbound-bot notification path are evidenced by Rust tests, not by a browser run.
- The bot surface enables `page_read`, but the named bot-attribution test invokes check and append only; no full bot wake reading a page is shown by this evidence set.
- The unavailable-bot server test covers an unbound bot. Other unavailable states and token-budget exhaustion are handled in code, but the focused named tests do not assert each state separately.
- The migration test builds a schema-70 fixture and verifies the 70-to-71 migration. It does not show a separate schema-69-to-71 rehearsal; slot 70 is M010's migration.
- The migration SQL stages and restores `bot_check_runs.wake_id` while rebuilding `bot_wakes` (`crates/eggui-store/migrations/0071_page_events.sql:23-28`, `:69-72`), but the named migration test does not seed or assert that link.

## Known risks and limits

- A watch left on an archived page is paused, not deleted; restore brings back the saved choice.
- A bot that churns page events can hit the 24-wake daily cap and then receives the deduped degraded notification instead of another wake (`crates/eggui-server/src/bots/wakes.rs:171-176`).
- The excerpt is page content. It is bounded and labelled untrusted in the wake reason. Bot instructions, not page text, govern the bot's actions.
- No per-item identity, bot-authored proposals, or watch rules per event kind are shipped; each requires a new decision.
