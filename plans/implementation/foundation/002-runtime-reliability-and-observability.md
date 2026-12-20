# Foundation 002 — Runtime reliability and observability

Status: **closed with known limits** (implemented 2026-12-20; repo-wide Chromium failures recorded). See [closure record](../../closure/foundation/002-status.md).
Corrective pass prompted by the
[2026-12-19 production-readiness and interface review](../../research/2026-12-19-production-readiness-and-interface-review.md).
Foundation M001 remains closed; this plan fixes runtime lifecycle, observability, stream and
worker-reliability defects without changing the HTTP wire DTOs or schema.

Repository baseline: commit `267ff9d` on branch `feat/auto-20261217-5706c8ba`, schema 53,
`MEMORY_RETRIEVAL_VERSION = 4`, v5 default-off.
Source roadmap: [foundation-roadmap](../../subsystems/foundation-roadmap.md).
Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md),
[ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md).
Process: [planning process](../../003-planning-process.md) §2 and §5.

Primary class: runtime reliability and observability corrective; no schema, protocol or product
behavior change except an explicit, documented health failure status.

## 1. Objective

Bound server shutdown so a wedged component cannot hang the process; make operational logging
present by default and useful at failure points without leaking content or secrets; make
`/api/v1/healthz` verify the store; stop the SSE stream from re-querying and discarding up to
499 events per emitted event and stop it from reporting store failures as 404; and remove the
production panic/leak/amplification hazards in mutexes, the memory worker and coding progress.

## 2. Readiness and dependencies

HARD: none open.

INTERFACE: [Persistence 003](../persistence/003-sqlite-connection-and-upgrade-safety.md) changes
store connection configuration and pooling; this plan uses the unchanged async store API and
adds only a read-only `Store::ping` helper for health (coordinate if the store adds it there).
[Chat M010](../chat/010-interface-polish-and-production-ux.md) WP5 consumes the health failure
status for its offline/retry banner and must keep the healthy response contract.
[Local Ops 002](../local-ops/002-dependency-and-release-hardening.md) owns workflow files; no
workflow changes are needed here.

SOFT: [Local Ops 003](../local-ops/003-backup-and-restore-safety.md) and
[Local Ops 004](../local-ops/004-local-trust-boundary-hardening.md) share startup/shutdown code
only indirectly; keep shutdown-phase helpers generic so Local Ops 004's helper verification can
participate in the drain sequence without editing this plan's core.

OPERATIONAL: never kill or restart the owner's live server while developing. Tests use fixture
servers and short timeouts. Shutdown hang was not reproduced; treat it as a bounded-timeout
corrective, not a confirmed incident.

## 3. Inspected evidence and why existing tests missed it

- **Shutdown is await-only.** After the shutdown signal, `main` awaits
  `coding_delegate.shutdown().await`, calls `handle.shutdown()` and awaits
  `handle.wait().await` with no outer deadline (`crates/eggui-server/src/main.rs:918-923`).
  Several background loops are spawned detached (for example the memory worker loop,
  `crates/eggui-server/src/memory_worker.rs:54-85`), so there is no tracked join or bounded
  exit path if a component stalls. The live restart at this baseline completed normally; no
  hang was reproduced.
- **Operational logging is absent by default.** Tracing is configured only with
  `EnvFilter::from_default_env()` (`main.rs:738-742`). With `RUST_LOG` unset the live log
  stayed empty during the review's HTTP and UI checks. The memory worker recovers jobs with a
  warning but silently `continue`s when polling fails (`memory_worker.rs:59-65`). There is
  no default structured logging for startup schema/version, shutdown phases/timeouts, backup or
  restore outcomes, or run error correlation.
- **Health does not probe the store.** `health` returns a literal
  `{version: API_VERSION, status: "ok"}` (`main.rs:3082-3087`) without opening or reading
  the database, so locked, missing or unwritable storage still looks healthy.
- **SSE amplifies reads and masks failures.** `run_events` fetches
  `events_after(id, cursor, 500)` and emits only `events.into_iter().next()`, throwing away
  the remaining events and re-querying on the next poll (`main.rs:17140-17195`). A burst of
  500 events therefore issues about 500 database reads and discards the fetched rows each time.
  The initial run lookup uses `get_run(...).ok().flatten()` and returns `not_found` (404) for
  any store error (`:17119-17132`).
- **Panics can poison shared state or leak a worker slot.** Production code calls
  `expect("... poisoned")` on mutexes (for example `main.rs:17213` for the cancellation map
  and `worker_gate.rs:137,146,156` for the worker registry). The memory worker increments a
  running counter, spawns a job, and decrements it after `process_job(...).await` with no drop
  guard (`memory_worker.rs:74-81`; concurrency cap is 2), so a panicking job permanently leaks
  a slot. Coding progress uses an unbounded channel and appends one activity row per item
  (`main.rs:12479-12486`).
- **Why existing tests missed it.** Health tests exercise the healthy literal; SSE tests use
  small runs that fit in one batch and do not inject a store failure at the initial lookup;
  shutdown tests use ordinary components that resolve immediately; worker tests do not panic a
  job after claiming a slot; progress tests do not burst thousands of updates. No test asserts a
  default log level or a bounded progress channel.

## 4. Invariants and non-goals

- Keep the `/api/v1/healthz` response JSON shape `{version, status}`; healthy responses stay
  `200 {"version": API_VERSION, "status": "ok"}`. The documented failure status is
  `503 {"version": API_VERSION, "status": "unavailable"}`; clients that treat non-2xx as
  offline gain recovery, and no other DTO changes.
- Keep the SSE wire format (`id: ...\ndata: ...\n\n`), replay cursor semantics (`after`),
  event ordering, terminal-event closure, the 150 ms keepalive/notify behavior and run
  cancellation semantics exactly as they are. Do not merge, skip, duplicate or reorder events.
- Keep schema 53, all run caps (store `MAX_ACTIVE_RUNS = 8` is already enforced), memory/agent
  behavior, M004 thresholds, v5 default-off and single-owner loopback exposure unchanged.
- Logs go to stderr locally. Never log prompts, messages, memory contents, provider secrets,
  authorization headers, attachment bytes or full request bodies. Log identifiers, phases,
  outcomes, durations and sanitized error codes only. Redaction tests must keep passing.
- Non-goals: remote telemetry, OpenTelemetry/metrics backends, distributed tracing, new HTTP
  endpoints beyond the health failure behavior, WebSocket transport, multi-process coordination,
  changing worker limits or adding authentication. Forced process exit is a last-resort shutdown
  path after logging the timed-out phase, not a normal stop mechanism.

## 5. Expected changes

- **Bounded shutdown and tracked background loops:** introduce a shutdown coordinator with a
  total grace budget (for example 15 seconds) and per-phase timeouts. Signal cancellation to
  tracked loops (`JoinSet` or handles stored in state) and the coding delegate, close the
  HTTP server, await each phase with `tokio::time::timeout`, log phase completion or timeout,
  and if the budget expires log the stuck phase and exit non-zero via `std::process::exit` so
  the process cannot hang indefinitely. Keep the current order that stops the coding helper and
  closes HTTP before exit; document the exact phase order in the architecture note. Detached
  loops should either observe a shutdown token or be explicitly listed as detached with rationale.
- **Default logging and structured events:** initialize tracing with a default directive that
  makes EggUI server/store lifecycle events visible at info/warn even when `RUST_LOG` is unset
  (for example `eggui_server=info,eggui_store=warn,warn`), while preserving `RUST_LOG` as an
  override. Emit structured fields for startup (version, schema), shutdown phases/timeouts,
  backup/restore/doctor outcomes, memory worker recovery/poll failures (rate-limited) and run
  lifecycle failures correlated by `run_id`. Avoid per-token or per-event info logging.
- **Real health probe:** add a read-only store ping (a bounded `SELECT 1` or equivalent) called
  by `/api/v1/healthz` with a short timeout (for example 500 ms) outside the async reactor via
  the existing blocking boundary. Return the healthy literal on success and the 503 unavailable
  shape on store error, timeout or missing database. Keep the probe cheap enough for polling and
  do not hold a write transaction or pool permit across awaits.
- **Batched SSE:** hold a pending queue of fetched events in the stream state; fetch up to 500
  only when the queue is empty; emit from the queue one event per stream item without re-querying;
  update the cursor as each event is emitted; keep the keepalive/notify wait when empty and
  non-terminal; perform the existing single terminal re-read when empty; close after the terminal
  event. Distinguish `Ok(None)` (404) from store error (503 with an explicit error code) on the
  initial lookup; preserve the mid-stream error stream behavior for failures after headers.
- **Panic-safe shared state and bounded work:** replace production mutex `expect` calls with a
  logged poison-recovery helper where the guarded data remains usable (cancellation senders,
  worker registry gates), or an explicit internal error where recovery is unsafe; list every
  production occurrence in the closure. Wrap the memory worker slot count in an RAII guard whose
  `Drop` decrements. Replace the unbounded coding progress channel with a bounded channel
  (for example capacity 64) and coalesce consecutive/repetitive progress labels while preserving
  the final activity state and run completion; count drops in a debug log rather than growing
  memory. Rate-limit repeated memory-worker poll failure logging.

## 6. Ordered work packages

### WP1 — Bounded shutdown and tracked background loops

Changes: add the shutdown coordinator and timeouts, track or explicitly register background
loops, add structured phase logs, and ensure forced non-zero exit only after the grace budget.
Keep coding helper shutdown attempted even if HTTP shutdown times out.

Acceptance evidence: an injected component that never resolves causes shutdown to return/exit
within the configured budget (test uses short timeouts) with a log naming the phase; the normal
fixture-server shutdown completes cleanly and exits 0; cancellation of active runs still settles
their durable state as today; no test kills the live server or relies on wall-clock flakiness.

### WP2 — Default logging and failure visibility

Changes: default filter, structured lifecycle/worker/run-failure logs, rate limiting, redaction
checks. Keep `RUST_LOG` override behavior and no logging from hot token loops.

Acceptance evidence: starting a fixture server with `RUST_LOG` unset emits startup and
shutdown lifecycle lines; a simulated memory worker poll failure emits a rate-limited warning
instead of silent continuation; redaction tests and a grep of new log statements show no prompt,
memory or secret fields are logged; healthy-path log volume is bounded.

### WP3 — Health probe with bounded store check

Changes: read-only store ping, timeout, 200/503 handling and documented JSON failure shape.
Add tests for healthy, missing/corrupt/locked store and slow probe timeout; keep the probe from
blocking spawn_blocking workers indefinitely. Coordinate the shape with Chat M010 WP5.

Acceptance evidence: healthy returns 200 with the exact existing body; a closed or locked store
returns 503 with `status: "unavailable"` within the timeout; concurrent health polls do not
change run or store semantics; existing health consumers pass against the healthy shape.

### WP4 — Batched SSE delivery and honest error mapping

Changes: pending event queue in stream state, single fetch per batch, cursor updates, terminal
handling, 404 vs 503 initial distinction. Add tests that seed more than 500 events, resume with
`after` mid-batch, cross multiple batches, place a terminal event at a batch boundary and
inject a store error at the initial lookup; assert all events are delivered in order once.

Acceptance evidence: a burst of at least 1,000 events uses roughly one store fetch per 500
events (instrumented count) instead of one per event; every event arrives in order with a
monotonic cursor; replay from any cursor returns exactly the remaining events; terminal events
close the stream; initial store failure returns 503 not 404; keepalive behavior is unchanged;
client streaming tests pass.

### WP5 — Panic-safe locks, RAII worker slot, bounded progress

Changes: poison-recovery/error helper for production mutexes; RAII running-slot guard in the
memory worker; bounded coalescing coding progress channel and activity append. Add a test that
panics a claimed memory job and verifies the slot returns, a poison-recovery test, and a burst
progress test that asserts bounded queue/activity growth and still completes the run.

Acceptance evidence: after a panicking job the memory worker continues claiming jobs up to its
cap; no production `expect("... poisoned")` remains without an explicit safety comment/error
path; a 10,000-item progress burst keeps memory and activity rows bounded while the final run
state and visible completion remain correct; existing coding/run activity tests pass.

## 7. Crash, cancel, error and concurrency semantics

- **Shutdown/crash:** normal shutdown drains within the grace budget in a fixed phase order. A
  timed-out phase is logged and the process exits non-zero; SQLite transactions that have not
  committed roll back per existing WAL semantics, so the only loss is an in-flight operation,
  which was already the crash contract. Detached loops must be listed and safe to terminate.
- **Cancellation:** owner cancel and run stop continue to use the existing cancellation map and
  durable terminal-event rules; poison recovery must not lose pending cancel senders. SSE
  clients observe the same terminal event sequence.
- **Health:** probe failures and timeouts are isolated per request with a bounded wait; they
  never mutate the store or block other requests. A slow database reports unavailable rather
  than hanging the health route.
- **SSE:** each connection advances its own cursor and holds at most one batch (500 events) in
  memory; no lock is held across awaits. Store errors stop the stream as today after headers;
  the initial error is an HTTP 503 JSON error, not a 404.
- **Workers/progress:** a panicking job cannot leak a concurrency slot or poison the worker
  registry; progress backpressure drops/coalesces intermediate updates without blocking the
  delegate or losing the final completion signal.

## 8. Migration and compatibility

No schema or migration change. SSE frames and replay semantics are unchanged, so existing web
clients keep working. The health route keeps its healthy body; the new 503 unavailable response
is compatible with clients that already treat non-2xx as offline and is wired into Chat M010's
retry UI. Logging adds local stderr output only; no config file migration is required and
`RUST_LOG` retains precedence. Shutdown changes process exit timing, not stored data format.

## 9. Required tests

- Focused server tests: shutdown timeout with a never-resolving component; normal fixture
  shutdown; health 200 and 503/timeout paths; SSE >1,000 events, cursor replay, terminal
  boundary, initial store error 503, keepalive; mutex poison recovery; panicking memory job
  slot recovery; bounded progress burst/coalescing; logging output and redaction checks.
- Focused store test for `Store::ping` (healthy, missing/corrupt, closed) with no write.
- Broad: full workspace fmt, strict Clippy, `cargo test --workspace --all-targets -- --test-threads=1`;
  web `npm run check`, `npm run test`, `npm run build`; Chromium Playwright streaming/chat
  subset and the Chat M010 responsive suite if landed.
- No test may point at `target/live-data` or the owner's default data directory.

## 10. Verification commands

These are **planned commands**, not executed by this review.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
(cd web && npx playwright test e2e/foundation.spec.ts)
```

Record test names, timing budgets, instrumented fetch counts and log excerpts in the closure
record (sanitize paths if needed).

## 11. Documentation updates

- `architecture/runtime-and-http.md`: health failure response, SSE batching semantics, shutdown
  phase order/budget, logging defaults and `RUST_LOG` override.
- `docs/local-operations.md`: what default logs contain, how to adjust verbosity, health
  failure meaning, troubleshooting a timed-out shutdown.
- [Foundation roadmap](../../subsystems/foundation-roadmap.md), `plans/registry.md` and closure
  record `plans/closure/foundation/002-status.md` when work lands.

## 12. Acceptance criteria

- Shutdown exits within the configured grace budget even when a component never resolves, logs
  the timed-out phase, and exits cleanly in the normal case.
- With `RUST_LOG` unset, the server emits startup, shutdown, worker failure and backup/restore
  lifecycle logs to stderr without leaking prompts, memory or secrets.
- `/api/v1/healthz` performs a bounded read probe; healthy is unchanged and broken storage
  returns documented 503 `unavailable`.
- SSE delivers at least 1,000 queued events in order with about one store fetch per 500 events,
  preserves cursor replay/terminal/keepalive semantics and returns 503 rather than 404 on an
  initial store failure.
- A panicking job releases its worker slot; production mutex poison paths no longer panic the
  request handler; coding progress is bounded and coalesced.
- Existing tests and full gates pass; schema remains 53 and no wire DTO outside the health
  failure status changes.

## 13. Stop conditions

Stop and re-plan if SSE batching changes event ordering, replay or terminal semantics in any
replay test; if health probing adds meaningful latency or pool contention under normal polling;
if default logging exposes content or secrets or floods disk; if shutdown timeout would require
unsafe termination of a store write that bypasses SQLite rollback rules; if progress coalescing
would lose a terminal/user-visible state; or if store changes from Persistence 003 conflict with
the ping helper. Do not add remote telemetry, auth or a new transport.

## 14. Closure evidence and handoff notes

Record in `plans/closure/foundation/002-status.md`: commits; shutdown-timeout test output and
normal shutdown transcript; health healthy/503 test results and timeout measurement; SSE
instrumented fetch counts and replay/terminal test outputs; panic/poison/progress test results;
logging samples with sensitive fields absent; full gates; docs updates; remaining risks.

Handoff: Chat M010 WP5 uses the documented 503 health shape and Retry flow. Local Ops 003 and
Local Ops 004 interact with startup/shutdown sequencing only if they register a component; keep
their hooks bounded by this coordinator's total budget.
