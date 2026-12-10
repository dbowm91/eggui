# Space M011 - Page event content and dispatch corrections: closure

Status: **closed** (2026-12-10). Recommendation: **closed**.

- Plan: [Space M011 - Page event content and dispatch corrections](../../implementation/space/011-page-event-content-and-dispatch-corrections.md)
- Corrective to: [Space M009 - Page events and bot participation](../../implementation/space/009-page-events-and-bot-participation.md)
- ADRs: [ADR-0044](../../adrs/ADR-0044-bot-page-authorship-and-page-events.md) (accepted 2026-12-09), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md), [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md)
- Repository baseline: `5fb90a6` on `feat/reconcile-agent-web-memory-20261122`; schema 71, portable format 13. No schema, no migration, no new route, no new tool and no ADR.
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

The four defects the 2026-12-10 audit found in the M009 page-event line are fixed. A page write stores a structural excerpt - the page title, or the revision note when the write has one - and never body text; a page create checks that its source run exists and is refused with a typed 404 instead of a foreign key abort and a 500; a coalesced wake reason reserves room for the newest event's marker, so the wake always names the event it is about; and the three bare store sentences are typed codes that the server maps. Events written before this plan keep the excerpt they were stored with.

## What changed

| Area | Change |
|---|---|
| Event excerpt | The create path stores the page title (`crates/eggui-store/src/lib.rs:13553`) and the update path stores the revision note or the page title (`lib.rs:13832-13836`). `bounded_page_excerpt` still bounds the value to 200 characters (`lib.rs:13062-13064`). The four write paths that already complied - the checklist toggle and the three proposal paths - are unchanged. |
| Source run | `create_page_with_attribution` checks that the source run exists inside the same immediate transaction (`lib.rs:13508-13517`) and returns `page_run_not_found`, exactly as the update path (`lib.rs:13799-13808`) and the checklist toggle (`lib.rs:13903-13912`) already did. |
| Coalesced reason | `merge_page_event_reason` reserves the newest marker's room before placing the older ones (`lib.rs:13176-13196`), so the newest marker is always present and always last. A reason resolves to its last marker (`lib.rs:6876-6879`), so the wake now names the newest event. |
| Typed errors | `store_error_code` reads the code of a typed error (`lib.rs:152-158`). The three bare sentences become `page_event_marker_missing` (`lib.rs:6882`, `:13140`), `page_event_not_watched` (`lib.rs:6916`) and `page_event_throttled` (`lib.rs:7054`); the throttle keeps the literal `page_event_throttled`. |
| Server mapping | `page_store_error_response` maps the missing run to 404, the missing run id and the missing marker to 400, and the throttle and the no-longer-watched event to 409 (`crates/eggui-server/src/main.rs:5663-5684`). The dispatcher matches the typed code instead of a substring (`crates/eggui-server/src/bots/wakes.rs:183`). |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
|---|---|---|---|
| 1 | No page write stores body text in `page_events.excerpt`: the create path stores the title, the update path stores the revision note or the title, and the toggle and proposal paths are unchanged. | Store test `page_write_events_carry_a_structural_excerpt_and_never_body_text` (`crates/eggui-store/src/lib.rs:40062-40137`) creates a page whose body begins "SECRET-BODY-TEXT" and asserts the event excerpt is the title, then updates with a note and asserts the excerpt is the note, then updates with no note and asserts the excerpt is the title. Each assertion also checks that the excerpt does not contain the body text. | pass |
| 2 | A create with a `source_run_id` that is absent is refused with a typed 404 and writes no page, no revision and no event. | Store test `a_page_create_with_a_missing_source_run_is_refused_and_writes_nothing` (`lib.rs:40139-40180`) creates with an absent run, asserts the error code is `page_run_not_found`, that `get_page` returns nothing, that no event row exists and that `page_revisions` holds no row. Server test `page_store_errors_carry_a_typed_code_and_a_mapped_status` (`crates/eggui-server/src/main.rs:30488-30508`) asserts the code maps to 404. | pass |
| 3 | `page_store_error_response` maps every page error code the store can produce on these paths, and no page path returns a 500 for a typed refusal. | The server test maps five codes to their statuses: `page_run_not_found` to 404, `page_run_required` and `page_event_marker_missing` to 400, `page_event_not_watched` and `page_event_throttled` to 409 (`main.rs:30491-30495`). The store no longer emits a bare sentence on these paths. | pass |
| 4 | A coalesced wake reason at the 2,000-character cap names the newest event, and `enqueue_bot_wake` resolves it to that event. | Store test `a_coalesced_page_event_reason_always_names_the_newest_event` (`lib.rs:40182-40256`) opens a wake whose reason is already exactly 2,000 characters, coalesces a second event into it and asserts the merged reason still carries the newest marker, that its last marker is the newest event's id and that it stays inside the cap. | pass |
| 5 | The three bare store sentences are typed codes, the throttle code keeps the literal `page_event_throttled`, and the dispatcher matches the code rather than a substring. | Store test `page_event_failures_carry_typed_codes` (`lib.rs:40259-40351`) reaches all three branches: a reason with no marker is refused with `page_event_marker_missing`, an archived page is refused with `page_event_not_watched`, and a second event inside the five-minute window is refused with `page_event_throttled`, whose literal the test also asserts. The dispatcher arm is `eggui_store::store_error_code(&error.0) == Some("page_event_throttled")` (`crates/eggui-server/src/bots/wakes.rs:183`). | pass |
| 6 | The M009 closure record names the defect and this plan, and the full Rust gate passes. | The corrective-pass disclosure is at the top of `plans/closure/space/009-status.md` and in its deviations. The gates are listed below. | pass |

## Commands and results

Run from the repository root on 2026-12-10:

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy -p eggui-store -p eggui-server --all-targets -- -D warnings` | exit 0 |
| `cargo test -p eggui-store page -- --test-threads=1` | 46 passed; 0 failed; 373 filtered out |
| `cargo test -p eggui-server page -- --test-threads=1` | 44 passed; 0 failed; 1 ignored |
| `cargo test -p eggui-server` | 1293 passed; 5 failed; 10 ignored (576 s). The five failures are the load-sensitive set the M004 closure record already names: `memory_eval::long_horizon::long_horizon_standard` (375 s against its 120 s limit), `deep_research::tests::a_stop_during_the_fanout_does_not_enter_the_legacy_fallback`, `deep_research::tests::a_read_timeout_keeps_the_timeout_wording`, `tests::a_call_before_its_discovery_is_refused_and_runs_no_handler` and `tests::a_plugin_run_advertises_namespaced_tools_only_when_opted_in`. Each asserts on wall-clock time or a 5-second wait that fires under the load of a 1,308-test suite; all five pass in isolation (48.78 s, 0.62 s, 2.44 s, 2.11 s, 3.71 s). The M005-M010 baseline run failed the same set minus the read-timeout test, and the failing set changes between runs. |
| `cargo test -p eggui-store` | 418 passed; 1 failed (261 s). The failure is `tests::retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories`, the host-noise p95 guard the Hosting H004 closure record already records as failing at its own baseline; it passes in isolation (6.23 s). |

No browser gate: the change is store- and server-side text, so the M009 browser evidence stays valid. No web gate: no client file changed.

## Deviations and interpretations

- The excerpt of a write event is the page title, and the wake reason already names the title, so the reason repeats it. The plan asks for a bounded structural excerpt and the column is always populated; a page always has a title, so no write stores an empty excerpt.
- The plan said the run codes map to 404. The implementation maps `page_run_not_found` to 404 and `page_run_required` to 400, because a missing run id is a malformed request and a missing run is a missing resource. The plan's §5 was amended to match before the record was written.
- The plan's §5 said the update path stores no excerpt when a write has neither a note nor a title. A page always has a title, so the plan's §5 sentence was corrected to "the page title otherwise" before the record was written.
- Events written before this plan keep the excerpt they were stored with. The excerpt is what the bot was told at the time; rewriting it would rewrite a fact the bot may have acted on.
- The daily page-event cap and the five-minute per-(bot, page) window are unchanged. The dispatcher still swallows a throttled event, so a refusal is a notification path, not a crash.
