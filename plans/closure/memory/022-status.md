# Memory M022 — closure record

Status: **closed.** Implementation commit: `bd5f3cf` (independent canary and fail-closed rollback). Browser evidence recorded by `663ed5e` and extended in this closure, which shows a passed, a reverted and an `unmeasured` canary row. The closure adds migration `0053` (schema 53); the plan's "no schema" statement did not hold, and the reason is recorded under Migration and compatibility.

Plan: [Memory M022](../../implementation/memory/022-canary-observation-and-fail-closed-rollback.md).

## Implementation scope

- The canary uses its own deterministic evaluation set/seed and reads at most 200 completed root-bot run snapshots per window, selecting metadata only from `runs.memory_snapshot_json`.
- The health comparison uses six named thresholds. Both windows require at least 20 snapshots and truncation metadata on every snapshot; otherwise the result is `unmeasured`.
- Settlement is retried, escalates to a fail-closed revert after three failed passes or 48 hours, and the resolver falls back to a valid previous profile or default with source `canary_unsettled`.
- No provider call, network, new scheduler, schema, or memory-row write was added. `architecture/memory.md` documents the sample and fallback.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| 1. A shadow-passing config can fail the independent canary and a regression reverts | `independent_canary_fixture_can_fail_a_shadow_passing_candidate` (`crates/eggui-server/src/bots/memory_harness_development.rs`); `memory_harness_canary_reverts_a_regression_to_the_previous_overlay` (`crates/eggui-store/src/memory_harness_development.rs`) |
| 2. Production health regression uses existing snapshots, documented thresholds and a minimum sample | `canary_samples_are_bounded_root_run_snapshot_metadata_only` (`crates/eggui-store/src/bot_memory_canary.rs`); `canary_health_detects_omitted_rate_increase_but_not_equal_windows` and `compare_canary_health` (`crates/eggui-server/src/bots/memory_harness_development.rs`) |
| 3. A small or metadata-incomplete sample is unmeasured, not a pass/revert | `small_canary_health_window_is_unmeasured_not_regressed` (`crates/eggui-server/src/bots/memory_harness_development.rs`); truncation extraction is in `bot_memory_canary_samples` (`crates/eggui-store/src/bot_memory_canary.rs`) |
| 4. Settlement retries and the resolver fails closed | `canary_settlement_retries_count_and_clear_idempotently` (`crates/eggui-store/src/memory_harness_development.rs`); `canary_retry_limit_escalates_to_a_fail_closed_revert`, `a_settlement_pending_past_the_deadline_escalates_to_a_fail_closed_revert` and `resolver_fails_closed_for_expired_unsettled_canary_without_writing_rows` (server harness tests) |
| 5. Settlement is idempotent and records its decision | `canary_settlement_retries_count_and_clear_idempotently` and `memory_harness_canary_keeps_a_passing_overlay_and_leaves_memory_untouched` (`crates/eggui-store/src/memory_harness_development.rs`); decision/sample construction is in `evaluate_canary_candidate` (`crates/eggui-server/src/bots/memory_harness_development.rs`) |
| 6. The sample avoids prompt, provider and memory content; no new schema/write path | `canary_samples_are_bounded_root_run_snapshot_metadata_only` and `memory_harness_canary_reverts_a_regression_to_the_previous_overlay` (store tests); `crates/eggui-store/src/bot_memory_canary.rs` |
| 7. Store, server, Clippy and web gates pass | Store: 295 passed, 0 failed; server bin: 928 passed, 0 failed, 5 ignored; core: 23 passed; Clippy clean; cargo fmt clean; web check 0 errors/0 warnings, build passes, web tests 1,047 passed across 103 files |

## Browser evidence

`npx playwright test e2e/bot-memory-line.spec.ts` → 5 passed. Screenshots:
[01-harness-before-canary-window.png](022/screenshots/01-harness-before-canary-window.png),
[02-harness-canary-passed.png](022/screenshots/02-harness-canary-passed.png),
[02-harness-canary-regressed.png](022/screenshots/02-harness-canary-regressed.png) and
[02-harness-canary-unmeasured.png](022/screenshots/02-harness-canary-unmeasured.png).

The 24-hour production window has no public shortcut, so the gate drives the
real canary path through a `test-fixtures`-only route (`POST
/__test/memory-harness/canary`). That route seeds the bounded production
health sample, applies a candidate over the canonical window and runs the real
`process_canaries`/settlement code with a controlled clock. It writes no
memory row, calls no provider and fabricates no decision: the panel shows the
decision, the sample size, the observed and baseline rates and the reason
exactly as the store recorded them. Each scenario runs on its own bot because
the owner decision log is byte-bounded and one log cannot carry three full
canary samples.

The gate also exposed a real defect. The owner decision log is bounded at 8192
bytes and the stored canary row carries the per-sample windows in both
`evidence_json` and `evaluation_context_json`, so a single row exceeded the
budget and the bounded log dropped it: the panel showed "No harness decisions
yet" for a decision that had been recorded. The log now renders an oversized
row compacted (the decision, the window summaries, the sample size and the
reason stay; the per-sample arrays go), and the stored row keeps the full
evidence. `a_canary_decision_too_large_for_the_log_is_rendered_compacted`
(`crates/eggui-server/src/bots/memory_harness_development.rs`) covers it.

## Migration and compatibility

`0053_canary_unmeasured_outcome.sql` (53) rebuilds `memory_harness_edits` so
`canary_result` also accepts `unmeasured`. The M019 migration `0050`
allowed only `pending`, `passed` and `regressed`, so the `unmeasured`
outcome this plan requires in section 5 was unsatisfiable against the schema
as committed: every `unmeasured` settlement failed the check and fell into
the settlement-pending path. The plan's own "no schema" statement therefore
did not hold, and the plan file carries the same correction. Every existing
row keeps its value.

## Acceptance and limits

The canary outcomes are now shown in the browser as well as asserted in the
store and server suites. The browser route is compiled only under the
`test-fixtures` feature and drives the production settlement code, so it
proves the recorded outcome, not a synthetic row. No production health window
was recorded outside the fixture: the sample the gate shows is the seeded
bounded sample, not a week of real traffic. Snapshots written before
truncation metadata existed are unmeasured, never silently passed. The 48-hour
escalation is implemented in `memory_harness_development.rs` and covered by
its own test, `a_settlement_pending_past_the_deadline_escalates_to_a_fail_closed_revert`,
which drives one failed pass past the deadline and asserts the fail-closed
revert.

## Handoff

M022 is closed; M025 exposes the maintenance outcome that canary reporting cites.
