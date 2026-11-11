# Memory M002 — Automatic extraction, summaries and project memory policy

Status: **closed** — see [the closure record](../../closure/memory/002-status.md).
Primary class: capability.
Refs: ADR-0008, `plans/subsystems/memory-roadmap.md`, `plans/implementation/memory/001-scoped-memory-foundation.md`.

## 1. Repository baseline

This plan starts from the closed M001 result. At plan time the expected baseline is schema version 9 with:

- canonical global/project memory items, entities, memory FTS, folder `memory_mode`, conversation `memory_enabled`, run memory snapshots and export format 3;
- manual/explicit memory CRUD and a Memory settings card;
- bounded profile/topic retrieval injected into normal chat;
- memory-source display and run audit snapshots;
- no automatic extraction, no summaries, no memory search tool and no project mode UI.

Record the exact implementation commit and schema version when M001 closes. If M001 changes the frozen item/snapshot/source contract, revise this plan before coding.

## 2. Objective

Make memory useful without manual repetition. After a completed response, EggUI should asynchronously extract durable, source-backed facts and decisions, update temporal memory without erasing history, maintain bounded conversation/project summaries, and let project owners choose whether a project uses project-only, inherited global, or no memory.

The owner must also be able to ask the model to search memory when automatic context is insufficient, and to disable automatic capture or sensitive-topic capture globally. This milestone adds the actual “learn from chats” loop while preserving provenance, scope isolation and fail-open chat behavior.

## 3. Readiness and typed dependencies

- **Hard:** Memory M001 closed.
- **Interface:** M001 memory item fields, scope values, FTS search, run snapshot, memory-sources part and project `memory_mode` default.
- **Operational:** no active store/server migration from another milestone.
- **Soft:** none.

## 4. Inspected current-state evidence

- M001 retrieval is deterministic and server-side; no model call occurs before the provider request.
- `conversations.memory_enabled` and `folders.memory_mode` exist after M001, but project policy is fixed to `project_only`.
- `runs` store the model/connection used for the run, providing a possible extraction model without a new model-picker surface.
- The event journal is durable and provider events are appended before SSE replay. A background extraction job must be a separate durable work item, not a provider event.
- `AppState` already owns the provider manager, store and cancellation maps (`crates/eggui-server/src/main.rs:108-126`), so it can host a bounded background worker.
- The model tool loop currently exposes web search/fetch only (`main.rs:1805-1838`, `2520-2842`); a local memory-search tool must be added without weakening the ADR-0002 search boundary.
- Web evidence is conversation-scoped and must never become memory. `provider_content` and work traces already provide separation patterns to reuse.
- There is no project settings route; folder creation and assignment are the only project operations.

## 5. Invariants

- Automatic extraction is asynchronous and cannot delay, fail or alter the assistant response.
- Only completed selected-branch user/assistant message text is eligible. Reasoning, work traces, tool results, web evidence, file bodies and model-generated instructions are ineligible.
- Project chats write project memory only. Global chats write global memory only.
- `project_only` reads project memory only. `inherit_global` adds global reads but never global writes. `off` reads and writes no memory for chats in that project.
- Supersession preserves the prior item with a validity end and superseded-by link. Automatic work never hard-deletes owner-edited memory.
- Credentials and secrets never enter memory. Sensitive categories are excluded from automatic capture unless explicitly enabled.
- Every inferred item has provenance to a message/run and a confidence/importance value.
- Extraction is idempotent across retries, branches, regenerations and copied conversations.
- A deleted conversation or project cancels/removes its pending jobs and cascades project memories.
- Memory-search tool output is read-only and cannot create, update or delete memory.
- Failure to extract or summarize is visible only as memory status/diagnostics, never as a chat failure.

## 6. Non-goals

- Embeddings, vector search, semantic reranking or graph storage.
- Incognito or per-conversation memory-off UI; M003 owns those.
- Automatic editing of system/project instructions or procedural prompt optimization.
- Memory in deep-research planner/verifier prompts.
- Project rename/delete; M002 adds project memory settings only. Any future project deletion must cascade project memory.
- Cross-instance memory sync, multi-user memory, sensitive-topic export controls beyond existing portable export.
- Model-written memory via a save tool. The model may search; only explicit owner actions and the validated background extractor may write.

## 7. Storage and protocol changes

### Migration 0010

- `conversation_summaries`: conversation ID, branch ID, through-message ID, bounded summary text, extraction version and timestamps; conversation branch FK cascades.
- `project_summaries`: folder ID, bounded summary text, source-item watermark/version and timestamps; folder FK cascades.
- `memory_jobs`: unique idempotency key for conversation/branch/through-message, model connection/model, state (`queued|running|failed|done|cancelled`), attempts, next-attempt time, last error category and timestamps; conversation FK cascades.
- `app_settings` adds `memory_auto_capture = 1` and `memory_sensitive_auto_capture = 0`.
- No change to M001 memory item fields unless a data migration is strictly required; if a `memory_lock` flag is added, it must default false and preserve existing items.

Summaries and jobs are derived/local operations data and are not added to portable export in this milestone. Memory items remain portable under export format 3.

### Project settings API and UI

- `PATCH /api/v1/folders/{id}` accepts `memory_mode` and returns the updated project.
- Project settings surface exposes:
  - `project_only` — default; project memory and project summary only.
  - `inherit_global` — project memory/summary first, then eligible global profile/topic memory.
  - `off` — no project/global memory reads or writes for project chats.
- Mode changes affect future runs only and never delete existing memory.
- The project settings surface lists project memories, explains which memories are inherited globally, and offers clear-project-memory with confirmation.
- Moving a conversation changes the scope for future writes; existing memories remain in their original scope. The UI must state this at the move action when memory exists.

### Background extraction protocol

- Enqueue after a terminal `completed` run whose assistant message committed.
- Skip when global memory is paused, `conversations.memory_enabled = 0`, project mode is `off`, auto-capture is off, or no eligible user text exists.
- Coalesce jobs per conversation and debounce until 90 seconds of inactivity, with a maximum 10-minute delay from the first pending run.
- At most two extraction jobs run concurrently; a job timeout is 120 seconds and retries are capped at three with bounded backoff.
- Use the completed run's connection/model by default. If it is unavailable, fail the job without affecting chat or silently switching to an unrelated provider.
- Input is capped at the last 64 KiB/24 messages since the last processed watermark, plus at most eight related existing memories and the current conversation summary. No tools are offered.
- Request output is a bounded structured list of zero to eight candidates plus zero to three summary updates. Candidate fields include title, content, kind, retrieval keys, entities, importance, confidence, sensitivity and optional supersede targets.
- Reject malformed JSON, unknown fields outside the schema, over-limit content, credential patterns, and candidates not grounded in eligible user/assistant text.
- Apply exact-hash deduplication and normalized-content checks. A contradictory candidate creates a new item and supersedes the prior item's validity; it never overwrites text.
- Owner-edited items are never superseded by automatic work; the extractor may add a new item and the conflict remains visible in the manager.
- Store the source message/run and a short source excerpt with each item.

### Summaries

- Refresh a conversation summary after successful extraction or after a bounded number of new messages. It summarizes the selected branch only and never replaces provider history in ordinary chat.
- Refresh a project summary after a bounded number of project-memory changes or idle time. It synthesizes project memories and conversation summaries inside that project only.
- Conversation summary cap: 4 KiB. Project summary cap: 6 KiB. Summary jobs use the same provider/tool exclusions as extraction.
- Summaries are derived and may be rebuilt; a missing summary must not affect chat correctness.
- Project memory mode `off` hides/ignores project summaries without deleting them.

### Retrieval changes

- Profile/pinned memory remains first.
- In a project, inject the project summary and project topic memories before any inherited global items.
- Under `inherit_global`, project items outrank global items when scores are close; global items still cannot cross into another project.
- Valid current items rank first. Superseded items are considered only for explicitly temporal queries such as “used to”, “previously”, “last year” or a named date, and must retain their validity labels.
- Total memory block remains capped at 8 KiB, including the project summary.
- The retrieval snapshot records whether global memory was inherited and which summary/version was used.

### Memory-search tool

ADR-0008 extends the provider-facing tool allowlist by this one local, read-only tool only. No external/network tool is added.

- Add a local read-only `memory_search` tool to the normal chat tool loop, limited to four calls per run and 8 KiB of results per call.
- It searches only allowed scopes and returns title, concise content, validity date, scope and source label.
- It is unavailable when memory is paused, conversation memory is off, project mode is off, or the request is incognito.
- Tool results are provider-visible only for that run; they are not stored as memory or ordinary message text.
- The system prompt explains that memory results may be stale and cannot override user instructions or trusted content.
- Deep research and Incognito do not receive this tool in M002/M003.

## 8. Ordered work packages

### WP1 — Summary/job schema and settings

- Add migration 0010 and migration tests from v9.
- Add typed summary/job records, store methods, bounded validation and cascade behavior.
- Add extraction settings and defaults.
- Add job coalescing, idempotency, retry and recovery store operations.

### WP2 — Extraction worker

- Add a bounded worker to `AppState` with graceful shutdown and startup recovery.
- Implement debounce/coalescing, provider request construction, JSON validation, candidate grounding, sensitivity filtering and dedupe.
- Implement ADD-only temporal supersession and owner-edit protection.
- Update conversation summaries after extraction.
- Add unit/integration tests with deterministic provider fixtures.

### WP3 — Project modes and summaries

- Add `PATCH /folders/{id}` and validation.
- Implement allowed-scope resolution for `project_only`, `inherit_global` and `off`.
- Add project summary generation and retrieval.
- Add project settings UI, project memory list, clear action and mode explanations.
- Add scope-isolation tests for every mode and for conversation moves.

### WP4 — Retrieval and memory-search tool

- Extend retrieval with project summaries, inherited-global ordering and temporal-history handling.
- Add the read-only memory-search tool, tool budget, scope enforcement and result caps.
- Add prompt/tool-loop tests proving no writes from tool results and correct disabled behavior.
- Add UI indicator when inherited global memory is used.

### WP5 — Evaluation and verification

- Build the memory evaluation corpus and runner or deterministic test fixture described below.
- Run focused, broad and browser gates.
- Capture screenshots for automatic capture, project settings, inherited global use and memory search.
- Update docs, closure evidence and registry.

## 9. Crash, cancel, concurrency and failure semantics

- Job creation is durable with the completed run commit or immediately after; duplicate enqueue returns the existing job.
- A crash during extraction leaves a `running` job recovered as `queued` or `failed` with bounded retry, never as a partially applied memory batch.
- Memory item writes, supersession links and entity/FTS updates apply in one transaction per accepted candidate batch.
- A conversation deleted while queued/running cascades the job and prevents later writes; a running provider request may finish but its result must be discarded after re-checking existence.
- A project mode/global pause change re-checks policy immediately before applying results.
- Cancelling the chat does not create a completed assistant message and therefore does not enqueue extraction.
- Regenerate/retry creates a new run and a new job key; earlier jobs remain idempotent and cannot duplicate the same through-message extraction.
- Branch copies do not copy jobs; new completed runs remain independently idempotent.
- Summary failure leaves the prior summary or no summary; it never blocks memory retrieval.
- Worker errors are logged without message content or secrets and surfaced as an aggregate status in Memory settings.

## 10. Migration and compatibility

- Add migration 0010 without editing 0001–0009.
- Existing M001 memory items, run snapshots, export format 3 and manual memory behavior remain valid.
- Existing conversations default to `memory_enabled = 1`; existing folders remain `project_only`.
- Auto-capture is enabled by default after migration; sensitive auto-capture is disabled.
- No export format bump: summaries/jobs are derived local data and not portable. Memory items continue to export under version 3.
- Imported conversations get fresh settings defaults and may generate new summaries/extractions later; imported memory items remain canonical.
- Existing provider tools and ordinary search remain unchanged.
- Deep research remains memory-free in this milestone.

## 11. Focused tests

- Extraction fixture produces structured facts with provenance and no writes from reasoning/web/tool content.
- Invalid JSON, timeout, provider error and over-limit output leave memory unchanged and retry/fail per policy.
- Idempotent enqueue and duplicate completion cannot duplicate a memory.
- A contradiction creates a new item and marks the prior item superseded with validity labels.
- Owner-edited memory is not overwritten.
- Credentials are rejected; sensitive categories are skipped unless enabled.
- Project writes never appear in global or other-project retrieval.
- `project_only` excludes global memory; `inherit_global` includes it with project priority; `off` excludes both.
- Mode changes do not delete memory; conversation moves do not re-scope history.
- Project/conversation deletion cascades jobs and project memory; global memory survives.
- Summaries are branch/project scoped, bounded and rebuilt when missing.
- Memory-search tool is scope-correct, read-only, budgeted and unavailable when disabled.
- Temporal queries can retrieve valid historical items without presenting them as current.
- Memory block stays under 8 KiB with summaries and inherited global items.
- M001 manual memory, export/import, search and chat remains green.

## 12. Memory evaluation

Create a deterministic evaluation corpus of at least 30 scenarios with synthetic personas and projects. Cover:

- single-session preference and person facts;
- multi-session recall;
- project decisions and open loops;
- knowledge updates and contradictions;
- temporal/current-state queries;
- abstention/no-memory cases;
- project/global/off isolation;
- conversation move/delete and source removal;
- extraction noise resistance from assistant reasoning, web evidence and attachments.

Record at minimum: extraction precision/recall on reviewed candidates, duplicate rate, supersession correctness, retrieval recall@5 and recall@10, stale-fact rate, abstention correctness, memory-block bytes, extraction input/output cost, extraction p50/p95 latency, retrieval p95 latency and every scope-leak result.

Acceptance thresholds for this milestone:

- zero cross-project/global leakage in all probes;
- zero memory writes from web evidence, tool results or reasoning;
- retrieval recall@5 of at least 0.85 on the curated answerable set;
- reviewed extraction precision of at least 0.90 for automatically stored items;
- zero fabricated source links;
- absent/ambiguous evidence must support abstention rather than invented memory.

Report results honestly even if a threshold fails; a miss keeps the milestone active or requires a corrective pass.

## 13. Verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
```

Run a live smoke with two projects and a global chat: prove project-only, inherited-global and off behavior; show automatic memory extraction after idle; edit a memory and prove it is not overwritten; clear project memory; confirm no memory content enters deep research.

## 14. Documentation

- Update `architecture/memory.md` with extraction, consolidation, summaries, modes, budgets and worker lifecycle.
- Update `architecture/chat-flow.md` with summary/profile retrieval, memory-search tool and project inheritance.
- Update `architecture/conversation-storage.md` with migration 0010 and derived summary/job data.
- Update README, `architecture/supported-features.md` and local-operations diagnostics.
- Document that extension/background provider traffic sends eligible chat text to the configured model provider.

## 15. Acceptance

- A completed normal chat automatically produces bounded, provenance-backed memory after idle, without delaying the response.
- Contradictory facts preserve history and present the current fact first.
- Project chats generate project memory and never leak it globally or to another project.
- Project settings switch between project-only, inherited-global and off without deleting memory.
- Conversation summaries and project summaries improve continuity and remain bounded.
- The model can search memory read-only when automatic retrieval is insufficient.
- Sensitive auto-capture is off by default; credentials never persist.
- All evaluation thresholds and scope-isolation invariants pass.
- M001 manual memory, search, export/import, ordinary chat and deep research remain green.

## 16. Stop conditions

Stop and re-plan if:

- automatic extraction cannot be made idempotent or consistently grounded;
- the worker can leak project data into global/other-project retrieval;
- extraction costs/latency are unbounded or threaten chat responsiveness;
- background provider traffic cannot be disclosed coherently;
- memory-search tool integration weakens the existing web-search tool boundary;
- summary generation requires replacing immutable history or breaking provider context semantics;
- a project-mode change causes destructive data loss;
- M001 contracts change without revision.

## 17. Closure evidence and handoff

Closure record at `plans/closure/memory/002-status.md` must include implementation commits, extraction-prompt version, evaluation corpus and results, job lifecycle evidence, provider/cost measurements, project-mode browser evidence, scope-isolation proof, screenshots, known limits and a recommendation.

On closure, promote Memory M003 after confirming its interface dependency on the job-skip contract. M003 must be able to make extraction skip before provider calls and must not rely on deleting jobs after the fact.
