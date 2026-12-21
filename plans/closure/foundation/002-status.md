# Foundation 002 Closure — Runtime reliability and observability

> **Reconciliation gate note (2026-12-21):** on the merged tree (schema 78), the full Chromium suite is green — **320 tests, 319 passed, 1 skipped, 0 failed** — superseding the 12-failure run recorded below. The two `foundation.spec.ts` expectations named below pass on this tree.

Status: **closed with known limits** (2026-12-20)

Plan: [Foundation 002 — Runtime reliability and observability](../../implementation/foundation/002-runtime-reliability-and-observability.md)
Roadmap: [Foundation roadmap](../../subsystems/foundation-roadmap.md)
Baseline: commit `267ff9d`, schema 53. Implementation is in the uncommitted working tree; no commit or push was made. No migration or schema change occurred; the health 503 unavailable response is the only wire addition.

## Requirements and evidence

| Requirement | Evidence | Result |
|---|---|---|
| Bound shutdown with tracked background loops | `crates/eggui-server/src/lifecycle.rs` adds a 15-second total budget and 5-second per-phase limit (`SHUTDOWN_BUDGET`, `SHUTDOWN_PHASE_TIMEOUT`). `ShutdownCoordinator` runs phases in the existing order and records the first timed-out phase; the server logs each phase and exits non-zero if the budget expires. Background loops use the shutdown watch and `sleep_or_shutdown`. Tests: `stuck_phase_times_out_within_budget_and_names_the_phase`, `normal_phases_complete_and_later_phases_still_run_after_a_timeout`, `expired_budget_skips_remaining_phases` and `background_sleep_wakes_on_shutdown`. | Passed |
| Make default logging visible, structured and redacted | `DEFAULT_LOG_FILTER = eggui=info,eggui_server=info,eggui_store=warn,warn` applies when `RUST_LOG` is unset or empty; `RUST_LOG` still overrides it. Logs go to stderr with lifecycle fields (version, schema, bound, phase, elapsed_ms, run_id, outcomes) and rate-limited worker warnings; no prompt, memory content, provider secret, authorization header, attachment bytes or full request body is logged. Tests: `default_log_filter_is_visible_without_a_rust_log_override`, `memory_poll_failure_is_warned_but_rate_limited`, and the existing helper-stderr redaction tests. | Passed |
| Probe the store from the health route with a bounded wait | `Store::ping` is a read-only probe called outside the async reactor. `HEALTH_PING_TIMEOUT = 500 ms` bounds the wait. Healthy returns HTTP 200 `{"version":1,"status":"ok"}`; missing, corrupt, timed-out or failed stores return HTTP 503 `{"version":1,"status":"unavailable"}`. Tests: `health_probe_is_200_when_the_store_answers`, `health_probe_is_503_when_the_store_is_missing_or_corrupt`, `slow_health_probe_times_out_bounded`, and store `store_ping_is_read_only_and_reports_healthy_missing_and_corrupt_files`. | Passed |
| Batch SSE delivery and distinguish 404 from 503 | The SSE stream holds at most one 500-event batch, fetches only when the pending queue is empty, advances the cursor per emitted event, preserves replay/terminal/keepalive semantics, and maps an initial store error to 503 rather than 404. Tests: `sse_batches_more_than_a_thousand_events_without_discarding` receives 1,201 ordered events with exactly 3 store fetches; `sse_replay_from_a_mid_batch_cursor_returns_exactly_the_remainder`, the two terminal-boundary tests, and `sse_missing_run_is_404_but_store_failure_is_503`. | Passed |
| Replace panic-prone locks, worker slots and unbounded progress | Production mutex/RwLock call sites use the logged poison-recovery helper (`crates/eggui-server/src/locks.rs` and 86 recovery call sites); the memory worker slot count is an RAII guard; coding progress uses a bounded coalescing channel and an activity-row cap. Tests: `poisoned_mutex_guard_is_recovered_with_its_value`, `poisoned_rwlock_guards_are_recovered`, `panicking_memory_job_releases_its_worker_slot`, `activity_rows_coalesce_repeated_labels` and `ten_thousand_progress_updates_stay_bounded_and_keep_the_final_label` (10,000 updates drop without blocking, activity rows stay bounded and the final label is preserved). | Passed |
| Document behavior and preserve compatibility | `architecture/runtime-and-http.md` documents default logging, phase order/budget, health 200/503, SSE batching and 404/503; `docs/local-operations.md` documents default logs, `RUST_LOG`, health failure and timed-out shutdown troubleshooting. No wire DTO other than the health failure shape changed. | Passed |

## Verification

```text
cargo fmt --all -- --check
  passed.

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed.

cargo test --workspace --all-targets --locked -- --test-threads=1
  7 test binaries; 1,305 passed, 0 failed, 7 ignored. The shutdown, health,
  SSE, poison-recovery, memory-worker and progress tests listed above passed.

npm --prefix web run check
  0 errors, 0 warnings.

npm --prefix web run test
  102 files / 1,054 tests passed.

npm --prefix web run build
  passed.
```

Default-startup manual transcript (Node/Rust 1.89.0; temporary data/config, port 46289; `RUST_LOG` unset):

```text
GET /api/v1/healthz -> 200 {"version":1,"status":"ok"}
GET / -> delivered embedded HTML
SIGTERM -> exit 0
stderr:
  INFO eggui: EggUI starting version="0.1.0" schema=53
  INFO eggui: EggUI listening bound=127.0.0.1:46289
  INFO eggui: shutdown signal received
  INFO eggui::lifecycle: shutdown phase completed phase="coding_delegate" elapsed_ms=0
  INFO eggui::lifecycle: shutdown phase completed phase="http_close" elapsed_ms=0
  INFO eggui::lifecycle: shutdown phase completed phase="http_wait" elapsed_ms=0
  INFO eggui::lifecycle: shutdown phase completed phase="background_loops" elapsed_ms=0
  INFO eggui: shutdown complete
```

The isolated full Chromium run finished at 156 passed / 12 failed. The relevant responsive/axe, Library/tab-scroll, attachments and workspace-tools specs passed. Two `foundation.spec.ts` tests fail in isolation as well as in the full run: `chat streams durable events, reports provider errors, and explicitly stops upstream work` fails at `/api/v1/import` dry-run preflight (received 400, expected 200), and `model web search runs through the framed MCP contract and keeps one clean evidence frame` expects the old tool list without `memory_open`. Both expectations already exist at HEAD, and no file in the import, export or tool-catalog paths was changed by this plan's diff. They are recorded as repo-wide known limits rather than repaired here.

## Known limits and risks

- The full Chromium gate is not green: 12 unrelated failures (including the two pre-existing `foundation.spec.ts` expectations above) remain and are listed in the [Chat M010 closure](../chat/010-status.md). All Foundation 002-specific Rust, web-unit and targeted browser evidence passes.
- The shutdown harness exercises the coordinator with short injected timeouts; the manual transcript covers the normal phase path. A wedged production component is covered by the same coordinator tests plus the non-zero exit path, but no test kills the live owner server.
- Logging redaction is enforced by structured fields and the redaction tests; there is no claim that arbitrary third-party debug logging cannot log content if an operator enables verbose dependency filters. Default logging does not include prompts, memory, secrets or attachment bytes.
- Health returns 503 for a missing/corrupt/locked or slow store; clients must treat any non-2xx as unavailable, which Chat M010's offline/retry flow does.
- No schema or migration change; schema 53 and all existing API contracts remain unchanged.

**Closed with known limits.** The runtime reliability and observability work packages, focused tests, full Rust/web gates, manual lifecycle transcript and documentation are complete. The repo-wide Chromium failures are outside this plan's diff and are tracked in the Chat M010 closure.
