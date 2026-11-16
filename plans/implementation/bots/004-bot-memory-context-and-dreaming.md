# Bots M004 — Bot memory, context and dreaming

Status: **ready**; hard dependency on [M003](003-autonomous-wakes-and-continuation.md). [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) accepted 2026-11-13. No implementation started.

Repository baseline: planning at `1ddadd3` with 18 uncommitted files in the tree. M001–M003 land schemas 26–28; this milestone takes schema 29. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md). Applicable ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md) (memory scopes and incognito), [ADR-0012](../../adrs/ADR-0012-project-identity-and-project-instructions.md) (projects and project memory), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).

Primary class: capability.

## 1. Objective

Give the bot a memory that lasts and a context that stays bounded. Its hidden project folder is its memory scope, so retrieval, extraction and consolidation work unchanged; its runs read a rolling summary plus a recent tail instead of an ever-growing transcript; a background compaction keeps the summary current; and a periodic "dreaming" wake reconciles memory, records contradictions instead of overwriting them, and refreshes a bounded continuity note that the wake brief carries.

This milestone covers bot memory scope wiring, the bot context builder, compaction and dreaming. It does not add budgets (M002), wakes (M003) or capability grants (M005).

## 2. Readiness and dependencies

HARD: M003 closed (wakes, brief seam, `dream` trigger).

INTERFACE: `branch_messages_for_provider` (`crates/eggui-server/src/main.rs:5484`); memory block assembly and injection (`:10260`, `:10739`); `conversation_summaries` accessors (`crates/eggui-store/src/lib.rs:3523`, `:3544`); `memory_worker::spawn` and `spawn_maintenance` (`crates/eggui-server/src/memory_worker.rs:50`, `:92`); `ConsolidationOutcome` (`crates/eggui-store/src/lib.rs:1304`, `:4480`); `MEMORY_SCOPES` (`:931`); `folders.memory_mode`; the bounded-brief pattern in `build_brief` (`crates/eggui-server/src/coding/host.rs:1903`); `MAX_CHAT_CONTEXT_BYTES` and `context_exceeds_budget` (`crates/eggui-server/src/main.rs:76`, `:12013`).

SOFT: M005 later consumes the continuity note as the bot's self-model.

OPERATIONAL: a fixture provider that can be driven through many turns; a fake clock or seeded timestamps for compaction thresholds; a browser for the continuity/summary display in the bot settings.

## 3. Inspected current-state evidence

- `conversation_summaries` already exists with `through_message_id`, `version`, `previous_summary`, `previous_updated_at_ms` and `rejected_updates` (`crates/eggui-store/src/lib.rs:3523-3600`). It is written by the memory extractor and read for retrieval; it is not used to build provider context.
- The chat path sends the branch through `branch_messages_for_provider` (`crates/eggui-server/src/main.rs:5484`) with a hard 900 KiB guard (`MAX_CHAT_CONTEXT_BYTES`, `:76`; `context_exceeds_budget`, `:12013`). There is no compaction and no summary path.
- Memory retrieval injects a block built from the store (`:10260`, `:10739`); project memory is keyed by `folders.id`, and `folders.memory_mode` selects `project_only`, `inherit_global` or `off`. M001 creates the bot folder with `inherit_global`.
- The memory worker already runs extraction and maintenance in the background, including a consolidation pass that archives duplicates and never deletes a row (`crates/eggui-server/src/memory_worker.rs:50-121`, `ConsolidationOutcome` at `crates/eggui-store/src/lib.rs:1304`).
- `memories` carries `valid_from_ms`, `valid_to_ms`, `superseded_by`, `status`, `confidence`, `importance` and `evidence_role`, so a contradiction can be superseded without destroying history.
- The coding brief (`build_brief`, `crates/eggui-server/src/coding/host.rs:1903`) is the existing bounded-brief pattern: fixed preamble, sections, a hard byte cap, and a trailing instruction block.
- There is no continuity object and no bot-level self-model; the only cross-run state is the conversation and the memory rows.
- The wake brief seam is introduced by M003 and is the place the context section is filled.

## 4. Invariants and non-goals

Invariants: a bot's memory is its hidden project folder; retrieval includes that folder and, when `memory_mode` allows, global memory, never another project; the provider context for a bot run is summary + bounded tail + continuity + memory block, and never the full branch; the summary is drift-guarded — a rejected update leaves the previous summary installed; compaction never deletes or rewrites stored messages; the continuity note is bounded (8 KiB) and versioned; a dream wake never invents a fact, and a contradiction is recorded as a supersession with evidence, not a silent overwrite; a dream is idempotent for the same input; dream tokens are charged like any other wake and are capped per dream.

Non-goals: a new `bot` memory scope or a `memories` rebuild; embeddings or a vector store; cross-bot memory; memory export/import beyond the existing backup; automatic deletion of low-confidence items; dreaming that calls the network beyond the bot's normal tools; summarisation of the owner's other conversations.

## 5. Expected changes

Storage (schema 29):

```sql
ALTER TABLE bots ADD COLUMN continuity TEXT
  CHECK(continuity IS NULL OR length(CAST(continuity AS BLOB)) <= 8192);
ALTER TABLE bots ADD COLUMN continuity_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE bots ADD COLUMN dream_hour INTEGER NOT NULL DEFAULT 3
  CHECK(dream_hour BETWEEN 0 AND 23);
ALTER TABLE bots ADD COLUMN last_dream_at_ms INTEGER;
```

Server: a `bots::context` module with `build_bot_context` (summary + tail + continuity + memory, byte-capped) used by the wake brief; a `bots::compaction` job that runs on the maintenance tick, checks the bot conversation against a threshold (for example 200 messages or 96 KiB since the summary), and upserts the rolling summary with the existing drift guard; a `bots::dream` wake scheduled at `dream_hour` through the M003 wake queue with a per-dream token cap; the dream brief and a bounded continuity update path; memory retrieval for bot runs scoped to the bot folder.

Web: the Settings Bots subsection shows the continuity note (read-only, with a last-dreamed timestamp) and a "dream now" action; the bot view may show the current summary state in a diagnostics line, not as chat content.

## 6. Ordered work packages

- WP1 — Migration 29 and the continuity/dream accessors.
- WP2 — Bot memory scope wiring: retrieval and extraction use the bot folder; assert isolation in tests.
- WP3 — `build_bot_context`: summary + tail + continuity + memory, byte-capped; replace the brief's context seam.
- WP4 — Compaction job: threshold, drift-guarded upsert, no message loss, restart-safe.
- WP5 — Dream wake: schedule at `dream_hour`, bounded brief, consolidation, contradiction supersession, continuity refresh, token cap.
- WP6 — UI: continuity display, last dream, dream now.
- WP7 — Docs and closure evidence.

## 7. Crash, cancel, error and concurrency semantics

Compaction is a single transaction: a crash leaves the previous summary installed and `rejected_updates` unchanged. Two compactions cannot run at once for one bot (a per-bot lock). A dream that fails leaves `last_dream_at_ms` unchanged and the previous continuity intact. A dream is idempotent: re-running on the same inputs produces no duplicate memory rows because consolidation keys on content hash and supersession links. A cancelled dream charges what it used and records `cancelled`. Context assembly never blocks on compaction; it reads the installed summary and the tail.

## 8. Migration and compatibility

Schema 29 is additive. Existing bots have no continuity and dream at 03:00 local by default. No existing table changes shape, no memory row is rewritten by the migration. The chat path for non-bot conversations is untouched; only bot runs use the new context builder.

## 9. Focused tests

Context: byte cap enforced; summary plus tail ordering; continuity included and bounded; no other project's memory appears. Compaction: threshold triggers once; rejected update keeps the old summary; messages remain in the store; restart keeps the installed summary. Dreaming: contradiction supersedes with evidence and keeps the old row; duplicate facts consolidate; continuity version increments; token cap respected; idempotent re-run. Memory: extraction attributes to the bot folder; incognito/off modes respected.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace --all-targets -- --test-threads=1`; `npm --prefix web run check`; `npm --prefix web run build`; `npm --prefix web run test`; Playwright for the continuity panel and dream-now. A long-run simulation (hundreds of turns) must show a bounded context and a stable summary version.

## 11. Documentation

The bots architecture doc gains the memory model (folder as scope), the context composition and byte cap, the compaction rule and the dreaming contract. The roadmap and registry are updated.

## 12. Acceptance criteria

A bot remembers facts across hundreds of wakes without its context growing; its memory is isolated from other projects and follows the owner's global memory; a compaction keeps the summary current without losing a message; a dream reconciles duplicates, records contradictions as supersessions and refreshes a bounded continuity note; the owner can see the continuity note and trigger a dream; all of it is charged to the bot's budget.

## 13. Stop conditions

Stop for a context that can exceed its cap, a compaction that loses or rewrites messages, a summary update that overwrites a rejected one, a dream that overwrites a contradicting fact, cross-bot or cross-project memory leakage, or a memory scope change that would require a `memories` rebuild.

## 14. Closure and handoff

Closure requires `plans/closure/bots/004-status.md` with the requirements-to-evidence matrix, exact commands and results, a long-run context measurement, restart evidence for compaction and dreaming, and browser evidence. Then update the roadmap, mark M005 blocked on ADR-0020 and M006 blocked on M003/M004 plus the CodeGG work, and update the registry.
