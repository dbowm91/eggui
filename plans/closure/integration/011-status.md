# Integration M011 Closure — Parallel thorough research and subagent controls

Status: **closed with known limits** (2026-11-08)

Plan: [Integration M011](../../implementation/integration/011-parallel-thorough-research-and-controls.md)

ADR: [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)

Roadmap: [integration roadmap](../../subsystems/integration-roadmap.md)

Implementation state: uncommitted `main` working tree at closure; no commit or push was performed for this documentation pass.

Baseline: Integration M010 closed; schema version 11.

## Scope

M011 made Thorough regular search long-running and parallel without surrendering cost or trust control. Delivered:

- A process-wide worker gate and a per-run gate with cancellation- and deadline-aware acquisition, release on drop, dynamic limits, and a 100 ms notification backstop.
- Settings defaults of ten workers globally and three per run, bounded to 1–20 and 1–5; invalid values are rejected and the effective values are returned.
- `research` accepting two to four independent aspects (plus the legacy single-aspect form) and a `depth` field; workers are dispatched with `buffer_unordered(per_run_limit)`.
- Capacity gaps instead of unbounded queueing: an aspect that cannot acquire a gate before its absolute deadline is reported as `Search capacity busy; … was not started.`
- Absolute per-run worker deadlines (120 s Standard, 300 s Thorough) that never restart after the run deadline has passed.
- The 10-minute Thorough tier with 60 provider requests, 50 tool calls, 20 searches, 30 fetches, synthesis at 80%, and finalization at 100%.
- Coverage-based escalation from ADR-0009: after a fanout merge, fewer than two-thirds of reported aspect coverage items being `covered` sets the same one-step escalation for the next round when the run is still Standard and the maximum tier allows Thorough. One server test covers this trigger.
- Deterministic merge of aspect bundles with deduplicated sources, claims, gaps, warnings, and summed usage; one worker failure does not fail siblings, while total failure is `failed` with a committed partial.
- Additive `ToolActivity.aspect_id`; per-aspect progress rows in the work panel with label, step count, elapsed time, and ordered steps.
- Run events wake the SSE stream immediately through a notify channel; the 150 ms poll remains the keepalive/backstop for long runs.
- Stop cancels queued gate waits, provider streams, Eggsearch calls, and workers; no bundle is committed after cancellation. Restart leaves an interrupted run with no resume.
- No composer tier picker; escalation remains automatic and visible. Deep research remains separate and unchanged.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Global/per-run gate enforcement and release | `crates/eggui-server/src/worker_gate.rs`; `enforces_the_limit_and_releases_on_drop`, `raising_the_limit_admits_a_waiter_without_a_release`, `ten_waiters_finish_without_deadlock`, `registry_tracks_per_run_gates_and_updates_limits` |
| Cancellation and deadline while queued | `cancel_wakes_a_queued_waiter`, `deadline_ends_a_queued_wait`; `queued_worker_deadline_never_restarts_after_the_run_deadline` |
| Two-to-four aspect parsing and fanout | `research_argument_parser_accepts_single_multi_and_depth_shapes`, `research_argument_parser_rejects_invalid_arrays_and_depth`; `buffer_unordered(per_run_limit)` in the `research` path |
| Deterministic merge, dedupe, and partial failure | `merge_research_outcomes_is_deterministic_and_deduplicates`, `merge_research_outcomes_reports_partial_and_total_failure`; `research_tool_messages_frame_untrusted_data_and_report_empty_evidence` |
| Capacity gaps and absolute deadline | `capacity_gap`/`remaining_worker_deadline` in `main.rs`; `merge_research_outcomes_reports_partial_and_total_failure`; `queued_worker_deadline_never_restarts_after_the_run_deadline` |
| Coverage-based escalation | `coverage_escalation_needed` in `main.rs`; `coverage_escalation_requires_two_thirds_covered` |
| Thorough tier values and deadline | `ResearchBudget::thorough` and `BudgetClock` in `web_search.rs`; `standard_and_thorough_budgets_satisfy_the_arithmetic_invariant`, `allows_tools_stops_at_the_provider_and_tool_boundaries` |
| Settings bounds and persistence | `settings_round_trip_subagent_controls_and_validate_ranges`; store `web_search_subagent_settings_use_defaults_and_persist`; Settings UI bounds |
| Additive `aspect_id` and per-aspect trace | `tool_activity_aspect_id_is_additive_and_round_trips`; `aspect_progress_events_carry_the_aspect_id`; `workEventsByAspect` tests and `WorkPanel.svelte` |
| Cancellation and worker failure isolation | `cancelled_worker_returns_no_bundle_and_persists_nothing`; gate cancellation tests; worker failure mapping in `main.rs` |
| Long-run SSE wakeup | `event_notify` notification in `append_run_event`; SSE select on `notified()` with a 150 ms backstop |
| No composer tier picker; deep research unchanged | `SettingsPage.svelte` exposes only a maximum-tier setting; composer has no tier control; `DEEP_RESEARCH_BUDGET`/`deep_research.rs` unchanged; 29-test browser suite |

## Verification

Run on the working tree with the coverage-escalation test:

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  218 passed (eggui-core 10, eggui-integrations 25, eggui-server 133,
  eggui-store 50); 0 failed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  10 files, 93 tests passed

npm --prefix web run build
  passed; the existing Vite chunk-size advisory remains

EGGUI_E2E_PORT=4185 npm --prefix web run test:e2e
  29 tests passed
```

## Focused test summary

The passing workspace suite includes gate limit enforcement, release on drop, cancel-while-queued, deadline-while-queued, raised-limit admission, ten-waiter no-deadlock behavior, per-run registry updates, two-to-four aspect parsing, deterministic fanout merge/dedupe, partial and total failure, capacity gaps, absolute worker deadlines, coverage-based escalation, Settings bounds/persistence, additive `aspect_id`, and aspect progress events. These tests are part of the 218-passing workspace suite; no separate filtered Rust run was performed for this record.

## Live verification

After the final merge, the server was restarted on `127.0.0.1:4184`. `GET /api/v1/healthz` returned `{"version":1,"status":"ok"}`, `PRAGMA user_version` returned `11`, and `research_bundles` existed. `GET /api/v1/settings` returned the new tier, deadline, resolver-domain, and subagent keys.

A live run used the real `ocg` connection and `muse-spark-1.3-contributor` with the prompt `review our cargo-cleanme github project`:

- The deterministic resolver produced `rsv_aa8f0388aef8b974` for `https://github.com/dbowm91/cargo-cleanme` from the crates.io registry record before the first search.
- The run escalated to Thorough and called `research` with four independent aspects.
- Four bundles were stored (11, 9, 5, and 3 sources); the main answer cited the resolver and bundle sources, listed visible gaps, and completed in about 5 minutes 53 seconds (459 events, 7,515 characters).
- The first two attempts exposed a real defect: the 4,000-character registry fetch truncated the crates.io JSON, so strict JSON parsing discarded the repository link. A bounded field-scan fallback now extracts `repository`/`homepage` from truncated JSON; the third run passed and the fallback has a regression test.

This is one live multi-aspect task, not the ten-task evaluation matrix described by the plan. No live latency percentiles, gap-rate corpus, or screenshots are claimed.

## Known limits

- No dedicated browser test exercises a four-aspect parallel bundle.
- The fanout merge/failure matrix and the worker deadline/cancel paths are unit/fixture tested, not live-load tested.
- No live multi-aspect provider run has been completed for this line; the coverage trigger is fixture-tested only.
- Repository reads are telemetry-only; repository content is not injected into the main context.
- No screenshots were captured for this line.
- No live throughput, p50/p95 latency, token, or capacity-busy metrics are reported; none were measured for this record.
- Cancellation and deadline behavior under a real provider's concurrent streams remains a live-check item.

## Recommendation

**Closed with known limits.** M011 delivers parallel bounded aspects, Settings-controlled concurrency, capacity gaps, per-aspect progress, the Thorough tier, coverage-based escalation, cancellation, and the SSE wakeup, with all gates passing. The remaining limits are live-load and browser-coverage gaps, not contract or trust-boundary failures. The live resolver, four-aspect fanout, bundle persistence, and final answer were verified after restart; broader live evaluation remains the main limit.
