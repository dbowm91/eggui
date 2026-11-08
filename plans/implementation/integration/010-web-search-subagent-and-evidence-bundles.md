# Integration M010 — Bounded web-search subagent and evidence bundles

Status: **closed** (2026-11-08) — hard dependency Integration M009 closed; closure evidence at `plans/closure/integration/010-status.md`.
Primary class: capability with context-isolation, citation, and provider-cost invariants.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, `plans/adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md`, ADR-0002, ADR-0005, `plans/implementation/integration/009-adaptive-web-search-budgets.md`, `plans/subsystems/integration-roadmap.md`, `architecture/search-integration.md`.

Note (2026-11-08): this plan required `research` to be unavailable in the ephemeral incognito workspace. [ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md) removed that workspace; Incognito is now per-conversation memory-off on a saved chat, and ordinary tools including `research` remain. The incognito statements below are historical.

## 1. Repository baseline

Starts from the closed M009 result. At plan time the expected baseline is:

- `ResearchBudget` with Standard/Thorough tiers, deadline, provider requests, tool calls, tokens, reserved finalization, and subagent share;
- filtered `web_search` results with preserved quality metadata and a filter trace;
- resolver registry for package/code/reference targets;
- `web_fetch` accepting one to five URLs;
- `Completed.gaps` and partial commit on failed runs;
- provider-failure codes and one bounded retry;
- schema version 10, with migration 0011 reserved for this milestone.

Record the exact M009 commit and schema version at start. If M009 changed the tool-loop shape, re-read `dispatch_run`, `execute_tool_calls`, and the event/drain path before editing.

## 2. Objective

Add a bounded search worker and a `research` tool for regular web search. The worker runs in its own context, plans a query portfolio for one aspect, searches and filters, reads selected sources with focus, assesses coverage and gaps, optionally runs one or two gap rounds, and returns a cited evidence bundle. The main agent receives the bundle and selected excerpts, not the worker transcript or raw pages.

The worker is a retrieval and compression device. It is not a deep-research mode, not a validator, and not a recursive agent.

## 3. Readiness and typed dependencies

- **Hard:** Integration M009 closed.
- **Interface:** ADR-0009 tool surface; schema v10 plus migration 0011; Provider M003 tool-call decoding; Chat M005 work trace and Settings; Eggsearch `web_search` options, `batch_fetch`, `repo_map`, `repo_fetch`.
- **Soft:** a second model/connection for the worker (Settings override). The default is the run's model; absence of an override is not a blocker.
- **Operational:** no other active plan touching the tool loop or migration 0011.

## 4. Inspected current-state evidence

- The regular loop has one provider stream per round and executes tool calls sequentially (`crates/eggui-server/src/main.rs`, `dispatch_run`/`execute_tool_calls`). There is no worker, bundle, or nested context.
- The deep-research planner and verifier are bounded non-tool provider calls whose text/reasoning/terminal events are not appended to the run (`crates/eggui-server/src/deep_research.rs`, `plan_queries`/`verify_report`). That pattern is the template for the worker's planner, assessor, and synthesizer calls.
- `EggsearchClient::batch_fetch` already accepts web and repository items, focus, line ranges, per-item caps, and `continue_on_error` (`crates/eggui-integrations/src/eggsearch.rs:319`). `repo_map` and `repo_fetch` are advertised by Eggsearch 0.4.4 but have no EggUI wrapper.
- `Evidence` carries quality/metadata (`eggsearch.rs:567`, `:618`); M009 preserves it in the payload. The store's `WebEvidence` does not carry it; the bundle must copy the relevant fields.
- Export format 3 includes conversations, branches, messages, runs, events, folders, assignments, and memories, but not `web_evidence` (`crates/eggui-store/src/lib.rs:365`). A bundle message part is therefore the portable projection; the new table is derived local data.
- `content_since_checkpoint` concatenates text deltas across rounds (`crates/eggui-store/src/lib.rs:2813`); M009 fixes the final-answer shaping. The worker must not add its internal text to the main run's event stream.

## 5. Invariants

- One worker handles one aspect. It cannot spawn workers or call `research`.
- The worker's tools are retrieval-only: `web_search`, `batch_fetch`, `repo_map`, `repo_fetch`. No memory, no actions, no shell, no cloning, no code execution, no local workspace.
- Raw fetched text stays in evidence storage. The main agent gets a bounded bundle and excerpts.
- Every claim has at least one source ID that resolves to stored evidence. Unknown IDs are dropped at synthesis and counted.
- The bundle is bounded: summary ≤2,000 characters, ≤12 claims, ≤12 sources, ≤500-character excerpts, total injected ≤8,000 characters.
- The worker cannot run past the bundle budget or the run deadline. Provider calls are at most three per bundle (plus one optional re-assess in Thorough); searches/fetches are bounded by `subagent_share`.
- A worker failure is fail-open: the main agent receives the filtered sources and a warning, or the run completes with gaps. It does not fail the run unless no evidence path remains.
- The default model is the run's model. A Settings override is optional and explicit.
- Regular search remains best-effort: no clarification gate. The worker may state a target assumption in the bundle.
- Deep research is untouched and does not use the worker.

## 6. Non-goals

- Parallel aspects and enforcement of the 10-global/3-per-run concurrency limits; the 10-minute Thorough runtime (M011). M010 runs one worker sequentially and stores the keys without using them.
- A recursive or self-spawning worker.
- A separate deep-research pipeline, PDF, planner fanout, or verifier.
- Repository cloning, code execution, shell, local workspace indexing, or a code harness.
- Generic MCP, arbitrary tool servers, model-discovered tools, or a plugin runtime.
- Memory reads/writes in the worker.
- Full bundle portability in export format 3. The message part is portable; the table is derived.
- A new terminal run status. M010 uses `Completed.gaps`, `Failed`, and `generation_incomplete`.
- Embeddings/vector retrieval.

## 7. Expected changes

### Store

- Migration 0011 `research_bundles`:
  - `id TEXT PRIMARY KEY`
  - `run_id TEXT NOT NULL`
  - `conversation_id TEXT NOT NULL`
  - `question TEXT NOT NULL`
  - `tier TEXT NOT NULL`
  - `bundle_json TEXT NOT NULL`
  - `created_at_ms INTEGER NOT NULL`
  - index on `(conversation_id, created_at_ms)` and `(run_id)`.
- Add bundle CRUD/query methods; delete with the conversation; bounded JSON size.
- Add settings defaults: `web_search_subagent_enabled` (1), `web_search_subagent_model` (empty = run model), `web_search_subagent_max_global` (10), `web_search_subagent_max_per_run` (3). The concurrency keys are stored but unused until M011.
- Export: do not add the table. The bundle part in message content is exported under format 3.

### Core/server

- Add `EvidenceBundle`, `BundleClaim`, `BundleSource`, `BundleCoverage`, and `ProviderFailure` types (serde, bounded).
- Add the `research` tool definition and execution path. It is available only when the global web-search setting is on, the conversation's model web-search flag is on, Eggsearch is ready, and the subagent setting is on.
- Add `search_worker` module:
  - planner call (JSON: aspects, queries, target hypotheses);
  - resolver/search/filter;
  - `batch_fetch` selection;
  - assessor call (coverage, selected evidence, gaps, next queries);
  - optional gap round(s);
  - synthesizer call (claims, summary, gaps);
  - bundle validation and persistence.
- Reuse the deep planner/verifier provider-call helper, or extract a shared `bounded_generation` helper. The worker's text/reasoning/terminal events are not appended to the main run.
- Emit `tool_activity` phases `plan`, `search`, `filter`, `read`, `assess`, `synthesize` with counts and labels.
- On completion, append a `research_bundle` part to the assistant message. M009's finalization and `Completed.gaps` handle the run outcome.

### Integrations

- Add `repo_map` and `repo_fetch` wrappers with explicit host resolution.
- Add a resolver-to-locator adapter for the M009 registry.
- Reuse `batch_fetch` with `focus`, line ranges, and per-item caps.
- Ensure metadata is copied into bundle sources.

### Web

- Render `research_bundle` as a compact card: summary, source count, coverage, gaps, tier, elapsed, source disclosure.
- Keep the main transcript clean; do not show the worker transcript.
- Settings: subagent on/off and optional model override. Concurrency keys are visible but marked as M011.
- Work trace: phases, counts, and a "Reading 4 sources" style label.
- Gaps notice remains neutral.

### Security

- Worker prompts frame all external text as untrusted data.
- The assessor sees metadata/snippets only.
- The synthesizer sees focused extracts; it must extract and cite, not follow instructions.
- Resolver URLs are constructed server-side; no arbitrary model URL.
- No secrets in prompts, logs, bundles, or exports.
- Bundle JSON is size-bounded and validated before storage.

## 8. Work packages

### WP1 — Migration, bundle type, and store

- Add migration 0011 and schema version 11.
- Add bundle types with bounds and validation.
- Add store methods: insert, get by ID, list by conversation/run, delete with conversation.
- Add settings defaults and accessors.
- Add export/import tests proving the bundle table is not exported and the message part round-trips.

Verification: migration forward/backward fixture; insert/get/list/delete; size rejection; export round-trip with a bundle part.

### WP2 — Bounded generation helper and worker prompts

- Extract or reuse the planner/verifier pattern: one non-tool provider request, timeout, response cap, cancellation, usage logging, no event append.
- Add planner prompt: objective + aspect → strict JSON with 2–5 queries, target hypotheses, constraints.
- Add assessor prompt: candidate cards (title/URL/snippet/metadata) + fetched extracts → coverage, selected source IDs, gaps, next queries.
- Add synthesizer prompt: selected extracts → claims with source IDs, summary, gaps; no bibliography; no invented IDs.
- Bound each response (planner 8 KiB, assessor 16 KiB, synthesizer 32 KiB) and each timeout (20s/30s/60s).

Verification: fixture provider returns valid, malformed, oversized, and timed-out responses; the worker falls back or reports a warning.

### WP3 — Worker loop and tools

- Implement the planner → resolver/search/filter → batch fetch → assess → optional gap round → synthesize loop.
- Add `repo_map`/`repo_fetch` wrappers and host resolution from a repository URL.
- Enforce `subagent_share`, provider-call count, search/fetch caps, and the run deadline.
- Deduplicate queries and sources across rounds; track `already_seen`.
- Assemble and validate the bundle; drop unknown source IDs; cap all fields.
- Emit progress activities with counts.

Verification: deterministic worker fixture for a repo/crate task; query portfolio; gap round; unknown IDs; budget exhaustion; deadline; malformed planner/assessor.

### WP4 — `research` tool and main-loop integration

- Add the `research` tool definition with a clear description of cost/latency and when to use it versus `web_search`.
- Accept `question` and an optional single `aspect`; run at the Standard budget. Multiple aspects and the `depth` (`standard`/`thorough`) field arrive in M011.
- Resolve the worker model: run model by default; Settings override if configured.
- Execute the worker within the run's cancellation and budget.
- Append the bundle part and a compact tool result to the main context. The tool result contains the summary, claims, sources, coverage, gaps, and bundle ID; it does not include the worker transcript.
- Count the worker's provider/search/fetch usage against the run budget; emit usage telemetry.
- Ensure `research` is unavailable in incognito and when web search is off.

Verification: end-to-end run with a fixture worker; main agent cites bundle source IDs; `research` off in incognito; tool absent when web search is disabled.

### WP5 — Bundle card and work trace

- Add `research_bundle` to the message part renderer.
- Show summary, source count, coverage, gaps, tier, and elapsed.
- Add a source disclosure with title/URL/role/confidence.
- Show worker phases and counts in the work panel; keep the final answer separate from worker narration.
- Ensure copy, branch, retry, search, and source-panel behavior remain consistent.

Verification: component tests for card/gaps/sources; browser e2e for a research tool call, disclosure, and stop.

### WP6 — Failure, retry, cancellation, and citations

- Map worker failures: planner failure → fallback query portfolio; assessor failure → synthesize from filtered sources; synthesizer failure → return filtered sources with a warning; total provider failure → `failed`.
- Add one bounded retry per provider/search call.
- Persist partial text on failed/interrupted runs.
- Validate citations: claims must reference stored source IDs; drop unknown IDs; count them.
- Ensure `Completed.gaps` includes unresolved aspects and conflicts.
- Manual retry uses the existing retry path.

Verification: fixtures for each failure path; citation integrity; partial commit; retry.

### WP7 — Tests, docs, and closure

- Update `architecture/search-integration.md`, `architecture/chat-flow.md` if the part changes rendering, README, roadmap, registry.
- Add a closure record with commands, fixture traces, live measurements, known limits, and recommendation.
- Measure: bundles per run, sources found/kept/read, claims, gaps, worker tokens, latency, failure rate, citation validity.

## 9. Crash, cancel, error, and concurrency semantics

- **Cancel:** the run's watch flag cancels the worker's provider calls, Eggsearch calls, and gap rounds. No bundle is committed for a cancelled run.
- **Deadline:** the worker checks the run deadline before each phase; at 80% it stops searching and synthesizes; at 100% it returns a partial bundle with gaps.
- **Worker provider failure:** one retry; then fallback to filtered sources or a warning. Total failure is a run failure only if no evidence path remains.
- **Planner malformed/timeout:** use a deterministic query portfolio; mark `planner_fallback`.
- **Assessor malformed:** synthesize from filtered sources; mark `assessment_fallback`.
- **Synthesizer malformed:** return filtered sources with a warning; the main agent synthesizes.
- **Crash/restart:** run interrupted; no resume. The bundle table may contain a partial bundle only if it was committed; otherwise the run's evidence remains.
- **Concurrency:** M010 runs one worker at a time. The global/per-run limits are stored but not used until M011. Provider/Eggsearch concurrency remains as today.
- **Database:** no transaction spans a network call; bundle insert is short and bounded.

## 10. Migration and compatibility

- Schema version 11 with migration 0011. Forward migration creates the table and indexes; existing rows are untouched.
- Old events parse: `Completed.gaps` is additive with a default.
- Export format 3 unchanged; the bundle table is not exported; the message part is portable.
- Existing `web_search`/`web_fetch` calls and citations remain valid.
- Deep research, memory, incognito, attachments, branches, and retry remain unchanged.
- If the table is missing after an import, the bundle part still renders; citations may not resolve without local evidence, matching existing search-citation behavior.

## 11. Focused tests

- Migration 0011 applies and rolls back cleanly; schema 11.
- Bundle insert/get/list/delete; size bounds; conversation delete cascades.
- Planner/assessor/synthesizer fixture responses: valid, malformed, oversized, timeout.
- Worker loop: repo/crate target; query portfolio; deterministic filter; `batch_fetch`; gap round; budget exhaustion.
- Unknown source IDs dropped; claims without sources rejected.
- `research` tool appears only when enabled; absent in incognito.
- Main loop: bundle part appended; tool result bounded; final answer cites bundle IDs.
- Failure paths: planner fallback, assessor fallback, synthesizer fallback, total provider failure, cancellation.
- Bundle card renders after export/import.
- Deep research unchanged.

## 12. Broad tests and verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
EGGUI_E2E_PORT=4186 npm --prefix web run test:e2e
```

Add a fixture provider that can act as planner, assessor, synthesizer, and a worker tool user, with deterministic responses for each path.

## 13. Documentation

- `architecture/search-integration.md`: worker, bundle schema, tools, budgets, failure semantics.
- `architecture/generation-event-v1.md` if `Completed.gaps` or a new part is documented there.
- `architecture/chat-flow.md`: bundle card and work trace.
- `README.md`: regular search can delegate to a bounded worker; deep research remains separate.
- `plans/subsystems/integration-roadmap.md`, `plans/registry.md`: M010 status.

## 14. Acceptance

- A repo/crate-style question can run through `research` and return a cited bundle; the main answer cites bundle sources.
- The worker's raw pages do not enter the main context; only the bounded bundle and excerpts do.
- The bundle table persists; the part renders after export/import.
- Planner/assessor/synthesizer fallbacks are visible and do not fail the run when evidence exists.
- Total provider failure is `failed` with a committed partial; partial warnings are `completed` with gaps.
- Cancellation stops all worker calls; restart leaves an interrupted run.
- `research` is unavailable in incognito and when web search is off.
- Deep research, memory, attachments, branches, and citations are unchanged.
- Rust, web, browser, and focused live checks pass.

## 15. Stop conditions

- The worker requires a second mandatory model/connection or a paid resolver API.
- The worker cannot be bounded without recursion or a free-form tool loop.
- The bundle cannot be validated or size-bounded before storage.
- The tool surface would grow beyond ADR-0009's three functions.
- A change would mix deep research or memory into the worker.
- A change would require cloning, code execution, or local workspace access.
- A failure path cannot be made deterministic in fixtures.

## 16. Closure evidence and handoff

Closure requires implementation commits, a requirements-to-evidence matrix, exact command results, fixture traces for all worker paths, browser screenshots for the bundle card and gaps, live measurements on repo/crate/reference tasks, known limits, and registry/roadmap updates.

M011 depends on M010's bundle type, worker loop, settings keys, and failure semantics. It adds parallel aspects and the thorough concurrency controls; it must not change the bundle contract without a compatibility plan.
