# Integration M011 — Parallel thorough research and subagent controls

Status: **closed** (2026-11-08) — hard dependency Integration M010 closed; closure evidence at `plans/closure/integration/011-status.md`.
Primary class: capability with concurrency, cost, and long-running-run invariants.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, `plans/adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md`, `plans/implementation/integration/009-adaptive-web-search-budgets.md`, `plans/implementation/integration/010-web-search-subagent-and-evidence-bundles.md`, `plans/subsystems/integration-roadmap.md`, `architecture/search-integration.md`.

## 1. Repository baseline

Starts from the closed M010 result. At plan time the expected baseline is:

- Standard and Thorough `ResearchBudget` definitions; Standard is the default and one-step escalation exists;
- a single sequential search worker and a `research` tool;
- `research_bundles` table and `research_bundle` message part;
- subagent settings keys stored but concurrency limits unused;
- planner/assessor/synthesizer prompts with fallbacks;
- `Completed.gaps` and partial commit;
- schema version 11.

Record the exact M010 commit and schema version at start. If M010 changed the bundle schema or worker loop, re-read them before editing.

## 2. Objective

Make Thorough regular web search genuinely long-running and parallel without surrendering cost or trust control. Allow independent aspects to run as concurrent bounded workers, cap concurrency globally and per run from Settings, expose progress and cost in the UI, and prove that cancellation, deadlines, and failures remain correct under load.

The owner-visible model stays the same: ordinary chat search scales automatically; deep research remains the explicit, structurally heavier mode. No composer tier picker is added.

## 3. Readiness and typed dependencies

- **Hard:** Integration M010 closed.
- **Interface:** `ResearchBudget` and `subagent_share`; `ResearchBundle`; `research` tool; Settings API and UI; provider/Eggsearch cancellation; run events/SSE.
- **Soft:** a Settings model override for workers; a provider that supports concurrent streams. If the provider serializes, the run still works with lower throughput.
- **Operational:** no other active plan touching the tool loop, Settings, or migration 0011.

## 4. Inspected current-state evidence

- The regular loop executes tool calls sequentially; the deep-research fanout already runs bounded concurrent Eggsearch calls with independent MCP sessions and `buffer_unordered` (`crates/eggui-server/src/deep_research.rs`, `fanout`). The pattern is reusable for worker concurrency.
- The run has one cancellation watch channel; all in-flight calls select on it. A multi-worker run must propagate the same flag to every worker.
- The work panel renders an elapsed timer and an ordered event list (`web/src/lib/components/chat/WorkPanel.svelte`); it does not yet show per-aspect counts or cost.
- The SSE handler polls the store every 150ms and emits empty keepalive frames; a 10-minute run is thousands of queries. An event notification channel or a slower poll is needed for long runs.
- Settings are key-value and exposed through `GET/PATCH /api/v1/settings`; adding numeric/string keys does not require a migration.
- The store has no global concurrency primitive; the server holds `AppState` and per-run cancellation. A semaphore must be added to `AppState` (or a dedicated registry) with a global limit.

## 5. Invariants

- At most three workers run concurrently per run and ten globally, by default; both are Settings-controlled and bounded (per-run 1–5, global 1–20).
- Parallelism never exceeds the run's budget or deadline. Each worker has a share; the main agent keeps a reserved synthesis/finalization share.
- Workers are independent: no lateral communication, no shared mutable context, no worker spawning workers. The main agent is the sole integrator.
- A worker cancellation, timeout, or failure does not cancel sibling workers unless the run is cancelled or the deadline is reached.
- The main context receives bundles, not worker transcripts or raw pages.
- Every committed bundle passes the same validation and size bounds as M010, regardless of concurrency.
- The final answer cites only stored source IDs; unknown IDs are dropped and counted.
- The run remains cancellable at any point; stop cancels every worker and in-flight Eggsearch/provider call.
- Deep research remains separate and unchanged.
- No repository cloning, code execution, local workspace access, or memory writes.

## 6. Non-goals

- A recursive multi-agent system, worker-to-worker messaging, or a shared scratchpad.
- Deep-research changes, PDF changes, or a second deep pipeline.
- A general MCP runtime, arbitrary tools, or model-discovered tools.
- A composer tier picker or a user-facing "start thorough" button. Escalation is automatic.
- Changing the bundle schema incompatibly.
- Export-format changes for the bundle table.
- Repository cloning, code execution, shell, or local workspace indexing.
- Unbounded concurrency or unbounded run time.

## 7. Expected changes

### Server

- Add a global worker semaphore and a per-run worker semaphore to `AppState` (or a `WorkerRegistry`).
- Add Settings accessors: `web_search_subagent_max_global` (default 10, range 1–20), `web_search_subagent_max_per_run` (default 3, range 1–5), and `web_search_subagent_model` (empty = run model).
- Add `research` support for multiple aspects:
  - the tool accepts `aspects: string[]` (2–4) or the main model issues multiple `research` calls in one turn;
  - the server fans out independent workers with `buffer_unordered`, bounded by the per-run limit;
  - each worker gets a distinct aspect, budget share, and `already_seen` set; sibling results are merged only at the main-agent boundary.
- Add the Thorough tier runtime: 10-minute deadline, 20 searches/30 fetches/60 provider requests, synthesis at 80%, finalization at 100%.
- Add a cost/token/request usage record per worker and per run; expose it in diagnostics and the bundle card.
- Add a run-level global concurrency check that fails closed with a visible "search capacity busy" warning rather than silently queueing unbounded work. Queueing is allowed only within the run's budget.
- Improve SSE for long runs: wake the stream on new events (notify/broadcast) or increase the poll interval with keepalives; preserve the terminal re-read fix.

### Store

- No migration for concurrency; settings are key-value.
- Store per-worker usage in the bundle JSON and run diagnostics; do not add a usage table in M011.
- Ensure conversation deletion removes all bundles for the conversation.

### Web

- Settings: global and per-run concurrency, optional worker model, maximum tier. Show the effective values and bounds.
- Work trace: per-aspect cards or rows with status (`planning`, `searching`, `reading`, `assessing`, `done`, `failed`), source counts, and elapsed.
- Bundle card: show the aspect, tier, source count, gaps, and whether it was parallel.
- Cost/usage: tokens, provider requests, and elapsed in the work panel or diagnostics; no secret values.
- Stop: one control cancels all workers; the UI shows "Stopping" until all settle.
- No composer tier picker.

### Protocol and events

- Add an optional `aspect_id: Option<String>` to `ToolActivity` (serde default) and keep the existing phase/label. Labels remain human-readable.
- `Completed.gaps` aggregates all bundle gaps (deduplicated, bounded).
- No new terminal status.
- Bundle parts remain one per `research` call; a parallel run may have several.

## 8. Work packages

### WP1 — Concurrency primitives and settings

- Add global and per-run semaphores with fair acquisition and cancellation-aware waits.
- Add Settings keys and bounds; validate on PATCH; return effective values.
- Add a "capacity busy" path when the global limit is reached; queue within the run budget or return a visible warning.
- Add tests for limit enforcement, release on cancel/error, and no deadlock.

Verification: unit tests with 1/3/10 workers; cancel while queued; error release; global saturation.

### WP2 — Multi-aspect fanout

- Extend `research` to accept 2–4 aspects and a `depth` field (`standard`/`thorough`), or execute multiple calls in one turn.
- Build disjoint aspect briefs; share `already_seen` only as a read-only set to avoid duplicate sources.
- Run workers with `buffer_unordered` bounded by the per-run limit and the global semaphore.
- Merge bundles deterministically; deduplicate sources/claims; aggregate gaps and coverage.
- Keep worker transcript out of the main context.

Verification: fixture provider with 4 aspects; disjoint sources; dedupe; partial failure; cancellation of one worker does not cancel siblings.

### WP3 — Thorough tier and long-running progress

- Implement the 10-minute deadline, 20/30/60 quotas, synthesis at 80%, finalization at 100%.
- Add per-aspect progress events with status/counts.
- Add a heartbeat/keepalive path for long idle gaps; ensure the client reconnects with `after`.
- Add a run-level usage record and a visible "12m 34s · 18 sources · 2 gaps" summary.
- Ensure the run remains cancellable and restart marks it interrupted.

Verification: simulated slow provider/Eggsearch; deadline; synthesis; stop; reconnect; restart.

### WP4 — Settings and work-trace UI

- Add Settings controls for global/per-run concurrency, worker model, max tier.
- Add per-aspect work-trace rows and a bundle card with aspect/tier/sources/gaps.
- Add a usage line (tokens/requests/elapsed) in diagnostics.
- Keep the transcript clean; no worker narration.
- Ensure keyboard/accessibility and mobile layout.

Verification: component tests; Playwright for settings, parallel progress, stop, and disclosure.

### WP5 — Failure, cancellation, and recovery under concurrency

- One worker failure does not fail siblings; the run completes with gaps if at least one bundle is usable.
- Total failure of all workers is `failed` with a committed partial.
- Cancellation cancels all workers and in-flight calls; no bundle is committed after cancel.
- Deadline expiry synthesizes partial bundles and finalizes with gaps.
- Restart leaves an interrupted run; no resume.
- Retry starts a new run.

Verification: failure matrix (0/1/all workers), cancel during fanout, deadline during fanout, restart.

### WP6 — Evaluation and closure

- Golden tasks: crate→repo review; ambiguous project with memory; comparison; current events; docs lookup; security advisory; multi-aspect landscape.
- Metrics: exact target resolution, filtered precision, citation validity, answer completeness, gaps, latency p50/p95, tokens, provider requests, worker failure rate, capacity-busy rate.
- A/B: sequential M010 worker vs parallel M011 at equal token budget; record wall time and quality.
- Load: 3 workers per run, 10 global; verify no deadlock and bounded memory.
- Closure record with commands, results, screenshots, live evidence, known limits, recommendation.

## 9. Crash, cancel, error, and concurrency semantics

- **Global limit:** a new worker waits on the semaphore with the run's deadline/cancel; if it cannot acquire within the budget, the aspect is returned as `gaps` with a capacity warning.
- **Per-run limit:** at most three workers; additional aspects queue or are returned as gaps.
- **Worker failure:** sibling workers continue; the bundle is marked failed; the main agent sees a warning and any evidence.
- **All workers fail:** `failed` with a committed partial message; manual retry.
- **Cancel:** the run watch flag cancels semaphore waits, provider streams, Eggsearch calls, and gap rounds. The UI settles to `cancelled`; no answer is synthesized.
- **Deadline:** per-worker and run deadlines; at 80% synthesis; at 100% finalization with gaps.
- **Crash/restart:** interrupted; any committed bundles remain readable; no resume.
- **Database:** no transaction spans a network call; bundle writes are short and bounded.
- **SSE:** terminal re-read remains; long idle gaps are covered by keepalives or a notify channel.

## 10. Migration and compatibility

- No schema migration expected. Settings are key-value. If per-worker usage must be durable, store it in bundle JSON; a new table requires a separate decision.
- Bundle schema and message part remain M010-compatible.
- `ToolActivity` gains only additive, optional fields.
- Existing Standard/Thorough single-worker runs remain valid.
- Deep research, memory, incognito, attachments, branches, export/import, and citations remain unchanged.

## 11. Focused tests

- Concurrency: per-run 1/3/5; global 1/10/20; fair release; cancel while queued; no deadlock.
- Fanout: 4 aspects; disjoint sources; dedupe; one worker fails; all fail; cancel one.
- Thorough tier: deadline, 80% synthesis, 100% finalization, gaps.
- Settings: bounds, PATCH validation, effective values, restart persistence.
- UI: per-aspect progress, bundle card, usage line, stop, reconnect.
- Usage: tokens/requests aggregate correctly; no secret leakage.
- Deep research unchanged.

## 12. Broad tests and verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
EGGUI_E2E_PORT=4187 npm --prefix web run test:e2e
```

Add a fixture provider/Eggsearch that can delay responses and fail selectively for concurrency and deadline tests.

## 13. Documentation

- `architecture/search-integration.md`: parallel workers, limits, settings, progress, failure semantics, long-running behavior.
- `architecture/chat-flow.md`: per-aspect work trace and bundle cards.
- `architecture/supported-features.md`: automatic standard/thorough scaling; deep research remains separate.
- `README.md`: settings and long-running behavior.
- `plans/subsystems/integration-roadmap.md`, `plans/registry.md`: M011 status.

## 14. Acceptance

- Standard runs still work with one worker; Thorough runs can take up to 10 minutes and show progress.
- At most three workers per run and ten globally, both configurable and enforced.
- Parallel aspects produce independent bundles; the main agent integrates and cites them.
- A worker failure does not fail siblings; total failure is `failed` with a committed partial.
- Cancellation and deadlines settle correctly under load; restart leaves an interrupted run.
- Settings and work-trace UI are accessible and mobile-safe.
- No composer tier picker; no clarification gate.
- Deep research, memory, attachments, branches, export/import, and citations are unchanged.
- Rust, web, browser, load, and live checks pass.

## 15. Stop conditions

- Concurrency cannot be bounded without a global semaphore that risks deadlock with the run cancellation path.
- The provider backend cannot support concurrent streams, and the fallback serializes so far that the Thorough tier is meaningless.
- The bundle contract must change incompatibly.
- A change would require cloning, code execution, local workspace access, or a general agent runtime.
- The SSE path cannot keep a 10-minute run observable without a new transport.
- A failure path cannot be made deterministic in fixtures.

## 16. Closure evidence and handoff

Closure requires implementation commits, a requirements-to-evidence matrix, exact command results, concurrency/deadline/cancel fixture traces, browser screenshots for settings and parallel progress, live measurements on at least ten tasks (including multi-aspect), load evidence, known limits, and registry/roadmap updates.

After M011, the regular-search line is complete for this ADR. Further work (arbitrary MCP, a general agent runtime, repository cloning/code execution, or deep-research exhaustive mode M008) requires separate planning and an ADR.
