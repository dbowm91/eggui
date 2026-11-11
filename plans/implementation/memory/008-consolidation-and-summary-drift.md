# Memory M008 — Consolidation and summary drift control

Status: **closed** — see `plans/closure/memory/008-status.md`. Schema 17, bounded consolidation with archive-by-supersession, and drift-guarded summary history.
Primary class: lifecycle and data hygiene.
Refs: ADR-0008, `plans/subsystems/memory-roadmap.md`, `plans/implementation/memory/002-automatic-memory-and-project-policy.md`, `plans/implementation/memory/006-evidence-grounded-writes.md`, `plans/implementation/memory/007-evaluation-corpus-and-lexical-gap.md`, `architecture/memory.md`.

## 1. Repository baseline

This plan starts from the closed Memory M006 result, with Memory M007 either closed or in progress. At plan time the expected baseline is:

- schema version 16 after M006;
- write-time near-duplicate supersession with a 0.70 token-set Jaccard threshold, guarded by kind and shared entity;
- `memories.evidence_role` and `superseded_reason`-free supersession rows;
- conversation and project summaries rewritten on extraction, each replacement incrementing `version`;
- 90-second debounce, 10-minute maximum delay, two concurrent extraction jobs, three retries, startup recovery;
- no consolidation job, no summary history, no owner-facing maintenance action.

Record the exact commit and schema version at start. M008 owns migration 0017.

## 2. Objective

Stop the store from degrading as it fills, without ever destroying history.

Two specific failures motivate this milestone. First, near-duplicates still accumulate whenever two extraction passes paraphrase the same fact differently enough to fall below the write-time threshold — those rows never merge, and both can be injected. Second, summaries are fully rewritten on every extraction pass from the previous summary plus the last 24 messages, with no version history and no guard; a model that drops a name or a number silently loses it, and the next pass builds on the lossy text. Consolidation and a drift guard address both.

Nothing in this milestone deletes a row.

## 3. Readiness and typed dependencies

- **Hard:** Memory M006 closed. M008 reuses its token-set similarity and `evidence_role`.
- **Hard:** Memory M007 closed, so consolidation's effect can be measured with the paraphrase and distractor corpus rather than asserted.
- **Interface:** `apply_memory_candidates`, `MemoryScore`/`MemoryWeights`, `upsert_conversation_summary`, `upsert_project_summary`, `memory_jobs`, `GET /api/v1/memories/status`, the Memory settings surface.
- **Operational:** this plan owns migration 0017.

## 4. Inspected current-state evidence

- `memory_content_hash` dedupe is exact lowercase-trimmed title+content (`crates/eggui-store/src/lib.rs:4178-4188`), and M006 adds a 0.70 Jaccard check; below that, paraphrases both persist.
- Superseded rows are excluded from ordinary retrieval by `status='active'` in both candidate queries (`lib.rs:4487`, `4498`), so retiring a duplicate removes it from prompts without deleting it.
- `upsert_conversation_summary` overwrites `summary` and increments `version` in place (`lib.rs:1495`); the prior text is lost.
- `upsert_project_summary` follows the same shape at `lib.rs:1539` and after.
- Summaries are rendered before discrete items and share the block budget (`crates/eggui-server/src/memory.rs:98-130`), so a drifted summary directly displaces correct facts.
- Extraction jobs are durable and recoverable (`memory_worker.rs:34-66`), which is the pattern a maintenance worker should copy rather than invent.
- `GET /api/v1/memories/status` already reports counts and job counts; it is the natural place to surface maintenance state.
- There is no setting, route or UI affordance for consolidation.

## 5. Invariants

- No memory row is ever hard-deleted by background work. Consolidation retires by superseding.
- Owner-edited, pinned, profile and sensitive items are never consolidated, merged or retired.
- A consolidated group keeps exactly one active item; every other member gets a validity end, a `superseded_by` link and `superseded_reason='duplicate'`.
- Consolidation is idempotent: rerunning on an already-consolidated scope changes nothing.
- Consolidation is bounded per run and per scope; it can never extend a chat request.
- Summary replacement is atomic and either commits the new text with the old text retained, or leaves both unchanged.
- A rejected summary keeps the previous text and records the rejection; it never leaves an empty summary.
- Fail-open is unchanged: maintenance failure affects only diagnostics.
- Scope isolation is unchanged: a job in one project can never read or write another project or global memory.

## 6. Non-goals

- Automated pruning, expiry or time-based retirement. Reversible retirement needs an owner-facing restore action and its own audit rule; that is a future plan. Unbounded growth is acknowledged as a known limit rather than half-solved here.
- Owner feedback capture, review queues or pending statuses.
- Summaries as an instruction channel, or any summary content entering project instructions.
- Embeddings, clustering models, graph memory or external services. Similarity stays token-set based.
- Merging text in place. The audit trail requires new rows and validity ends only.
- Changing the 8 KiB block, the M005 weights or the M006 evidence rules.

## 7. Storage and protocol changes

### 7.1 Migration 0017

Additive; no canonical column is dropped or renamed.

- `memory_maintenance_jobs`: `id`, `scope` (`global|project`), `folder_id` nullable, `state` (`queued|running|done|failed|cancelled`), `attempts`, `next_attempt_at_ms`, `last_error`, `created_at_ms`, `updated_at_ms`. Folder FK cascades. A partial unique index allows at most one `queued` or `running` job per `(scope, coalesce(folder_id,''))`.
- `memories.superseded_reason TEXT CHECK (superseded_reason IN ('contradicted','duplicate'))`, nullable. Existing superseded rows stay null and render as "Replaced (reason not recorded)". The enum carries only the reasons this line can produce; pruning is not implemented and adds no value speculatively.
- `conversation_summaries.previous_summary TEXT`, `previous_updated_at_ms INTEGER`, `rejected_updates INTEGER NOT NULL DEFAULT 0`.
- `project_summaries.previous_summary TEXT`, `previous_updated_at_ms INTEGER`, `rejected_updates INTEGER NOT NULL DEFAULT 0`.
- Index `memories_maintenance ON memories(scope, folder_id, status, importance, updated_at_ms)` to bound the consolidation scan.
- No change to FTS or its triggers; `summary` columns are not indexed.

### 7.2 Consolidation algorithm

Per scope, bounded and deterministic:

1. Load active items in the scope that are not pinned, not `kind='profile'`, not `user_edited`, not `sensitive`, ordered by `updated_at_ms, id`, capped at 500 per scan.
2. Tokenize `title + content` to lowercased terms of four or more characters with stopword removal.
3. Group items with token-set Jaccard `>= 0.85` **and** the same `kind` **and** at least one shared entity. The 0.85 threshold is deliberately stricter than M006's 0.70 write-time rule because this runs retrospectively and unsupervised.
4. Choose the canonical member: highest `confidence`, then newest `updated_at_ms`, then highest `importance`, then lowest id.
5. Supersede every other member of the group: `status='superseded'`, `valid_to_ms = now`, `superseded_by = canonical.id`, `superseded_reason='duplicate'`, `updated_at_ms = now`.
6. Stop after 25 supersessions or 500 scanned items, whichever comes first; leave the remainder for the next run.

A group with fewer than two members is skipped. Similarity is computed once per pair in the scan window, and the window is capped so the job stays well under its timeout.

### 7.3 Triggers

- After a scope accumulates 25 active memories created since its last completed maintenance job — computed as `created_at_ms` later than the `updated_at_ms` of the scope's most recent `done` job — enqueue one.
- A sweep every 6 hours enqueues a job for any scope with at least one active non-pinned item and no queued or running job.
- `POST /api/v1/memories/consolidate` with `{ "scope": "global" | "project", "folder_id": "…" }` enqueues immediately and returns the job id; validation mirrors `POST /api/v1/memories/clear`.
- `GET /api/v1/memories/status` gains per-scope maintenance counts (`queued`, `running`, `done`, `failed`, `last_completed_at_ms`).

### 7.4 Worker

- One worker loop, same durability pattern as the extraction worker: claim, run, finish, retry up to three times with bounded backoff, recover `running` jobs on startup.
- At most one maintenance job runs at a time. It is local and cheap; serialising it removes cross-scope write interleaving.
- The job re-checks that the scope still exists before writing, and settles as `cancelled` if the project was deleted, reusing `PROJECT_DELETED`.
- Timeout 60 seconds. A scan that reaches the timeout stops at the last committed group and completes; superseded rows are excluded from the next run, so progress is monotonic and no work is retried.

### 7.5 Summary drift control

Applied inside the extraction job where summaries are written:

- Before replacing a summary, copy the current text into `previous_summary` and the current `updated_at_ms` into `previous_updated_at_ms`.
- Extract distinctive tokens from both texts: capitalised words, four-digit years, and alphanumeric identifiers of four or more characters.
- Reject the replacement when the new summary drops **two or more** distinctive tokens that (a) appear in the previous summary and (b) appear in an active memory in the same scope. Increment `rejected_updates`, keep both texts unchanged, and record the rejection in the job's `last_error` as `summary_drift_rejected`.
- Accept the replacement when the cadence rule holds: the job produced at least one new memory, or at least six new messages exist since the summary's `through_message_id`. Otherwise keep the existing summary and do not increment the version.
- A rejected or skipped summary never fails the job.

### 7.6 UI

- Memory settings gains a "Maintain memory" subsection: current maintenance state, last completion time, a per-project selector, and a "Consolidate duplicates" button with a confirmation that states rows are archived, not deleted.
- The memory library shows `Archived as duplicate` for `superseded_reason='duplicate'`, and the existing Superseded filter already exposes the archived rows.
- The project and global summary panels show the previous summary inside a `<details>` block when one exists, plus a rejection count when nonzero.
- No new page, no inline styles, no color literals; reuse existing badge and disclosure variants.

## 8. Ordered work packages

### WP1 — Migration and job store

- Add migration 0017 with the job table, the reason column, summary history columns, the index and the partial unique index.
- Add typed `MemoryMaintenanceJob` records, enqueue-with-coalescing, claim, finish, retry and startup recovery.
- Migration tests from v16 covering fresh, populated and superseded data.

### WP2 — Consolidation worker

- Implement the scan, grouping, canonical choice and supersession inside one immediate transaction per group.
- Bound the scan and the supersession count; implement the timeout truncation.
- Enqueue triggers: threshold, sweep, manual.
- Tests for grouping, canonical selection, exclusions, bounds and idempotency.

### WP3 — API and status

- Add `POST /api/v1/memories/consolidate` with scope validation.
- Extend `GET /api/v1/memories/status` with maintenance counts.
- Route tests for global, project, missing project, duplicate enqueue and paused memory.
- Decide and document whether consolidation runs while memory is globally paused: it must not write while paused, so enqueue is rejected with a clear error.

### WP4 — Summary drift control

- Add previous-summary rotation, distinctive-token extraction, the drop check and the cadence rule.
- Tests for faithful update, drift rejection, cadence skip, and the guarantee that a rejection leaves both texts intact.

### WP5 — UI, docs, verification

- Add the maintenance subsection, reason labels and previous-summary disclosure.
- Run all gates; capture browser evidence for the maintenance section, the archived badge and the previous summary.
- Update docs and write the closure record.

## 9. Crash, cancel, concurrency and failure semantics

- A crash during consolidation leaves a `running` job recovered as `queued`; partially superseded groups are safe to re-scan because superseded rows are excluded on the next pass.
- A crash between superseding members of one group cannot happen: each group commits in one immediate transaction.
- Two enqueues for the same scope coalesce through the partial unique index; the second returns the existing job id.
- A project deleted mid-job cascades the job row and settles the run as `cancelled`.
- A scope that grows during the scan is handled on the next run; the scan reads one consistent snapshot.
- Summary rotation and replacement happen in the same transaction as the summary write, so `previous_summary` can never diverge from `summary`.
- A rejected summary increments a counter and writes a job error; neither can fail the chat.
- The maintenance worker never runs on the request path and never blocks dispatch.

## 10. Migration and compatibility

- Migration 0017 only; 0001–0016 are not edited.
- Existing superseded rows have a null reason and render as unrecorded; no backfill is attempted because the historical cause is unknown.
- Existing summaries gain null `previous_summary`; the next accepted update starts the history from that point.
- No export format change: maintenance jobs are derived local data and are not portable; summary history is derived and not portable, consistent with the existing rule that summaries and jobs are excluded.
- `MemoryItem` is unchanged; `superseded_reason` is internal to the store and the UI response for the manager may include it additively.
- Import merge rebuilds memory and FTS as today; archived duplicates survive as archived.

## 11. Focused tests

- `migration_0017_preserves_memories_and_summaries`.
- `consolidation_groups_paraphrases_and_keeps_one_active`.
- `consolidation_picks_highest_confidence_then_newest_as_canonical`.
- `consolidation_skips_owner_edited_pinned_profile_and_sensitive`.
- `consolidation_requires_shared_kind_and_entity`.
- `consolidation_is_idempotent_on_second_run`.
- `consolidation_is_bounded_to_twenty_five_supersessions`.
- `consolidation_never_deletes_rows`: row count before and after is equal.
- `manual_consolidate_requires_scope_and_existing_project`.
- `consolidate_is_rejected_while_memory_is_paused`.
- `duplicate_enqueue_returns_existing_job`.
- `summary_drift_drops_two_known_tokens_is_rejected`.
- `summary_drift_single_token_change_is_accepted`.
- `summary_cadence_skips_when_nothing_new`.
- `rejected_summary_leaves_previous_and_current_intact`.
- `retrieval_excludes_consolidated_duplicates`.
- `archived_duplicate_label_renders` (web unit test).
- Existing M006 near-duplicate and M005 ranking tests updated for `superseded_reason`.

## 12. Evaluation

Use the M007 corpus plus a dedicated consolidation fixture:

- 40 paraphrase pairs plus 20 distinct controls in one scope;
- assert 40 groups consolidate to 40 active items, 20 controls untouched, total row count unchanged;
- assert the M007 paraphrase recall and ranking metrics are unchanged or improved after consolidation, and that `stale_current_hits` stays zero;
- assert a seeded drifted summary is rejected and a faithful one accepted;
- record maintenance job runtime p50/p95 and the maximum scan size reached.

Acceptance thresholds:

- duplicate reduction ≥ 95% of the seeded paraphrase pairs;
- zero owner-edited, pinned, profile or sensitive items retired;
- zero row deletions;
- zero retrieval regressions on the M007 metric block;
- maintenance p95 < 2 seconds at 500 scanned items;
- summary drift rejection is exact on the fixture, with no false rejections on the faithful update.

## 13. Verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
cargo test -p eggui-server --locked memory_eval -- --nocapture
cargo test -p eggui-server --locked memory_worker -- --nocapture
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
cd web && EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
```

Live smoke: seed a project with paraphrased duplicates through two chats, run consolidation from Settings, confirm one active item remains, the others appear under Superseded with "Archived as duplicate", and the summary panel shows the previous text.

## 14. Documentation

- `architecture/memory.md`: add a "Consolidation and summary maintenance" section covering triggers, thresholds, bounds, the no-delete rule and drift control.
- `architecture/conversation-storage.md`: migration 0017 and the new columns.
- `architecture/supported-features.md` and `docs/local-operations.md`: maintenance status and manual trigger.
- `plans/001-terminology-and-domain-model.md`: define "memory consolidation", "archived duplicate" and "summary drift".
- `plans/subsystems/memory-roadmap.md`: record M008 and note that automated pruning remains future work.

## 15. Acceptance

- Paraphrased duplicates consolidate to one active item without deleting anything.
- Owner-controlled, pinned, profile and sensitive memories are never touched.
- Rerunning consolidation changes nothing.
- A drifted summary is rejected, the prior text is retained and the rejection is counted.
- Summary history is visible to the owner.
- Maintenance state is visible and manually triggerable.
- The M007 metric block does not regress.
- No chat path, provider context, CSP or scope rule changes.

## 16. Stop conditions

Stop and re-plan if:

- consolidation cannot be made idempotent or bounded;
- the 0.85 threshold retires items the owner considers distinct in review;
- summary drift control produces false rejections on faithful updates;
- the job ever deletes a row, or supersedes a pinned, profile, sensitive or owner-edited item;
- maintenance work contends with extraction on the same SQLite connection enough to affect chat latency;
- a scope can be read across the project boundary;
- reversibility would require an owner-facing restore action — in that case stop and plan pruning and restore separately rather than shipping one-way retirement.

## 17. Closure evidence and handoff

Closure record at `plans/closure/memory/008-status.md` must include: implementation commit, schema 17, migration evidence, the consolidation fixture table, row-count invariance, the M007 metric block before and after, summary drift acceptance/rejection cases, maintenance latency, browser evidence, and known limits — explicitly including that automated pruning is not implemented and that unbounded growth remains bounded only by consolidation and manual clearing.

On closure, the memory line has no remaining authorised milestone. Memory M004 stays gated on the M007 paraphrase result. Any further work — pruning and restore, owner feedback, semantic retrieval, graph memory — needs a new plan and, for semantic or graph memory, a new ADR.
