# Persistence Milestone 001 — Conversation, branch and run store

Status: closed

Repository baseline: `fc5e5a9627e8ee591f0709adc93d44ec7c62b302` (planning-only bootstrap; **no EggUI runtime code** at original handoff); Foundation M001 is now closed in the current worktree.

Source roadmap: `plans/subsystems/persistence-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

Primary class: infrastructure

## 1. Objective

Deliver durable SQLite-backed conversations, immutable message versions, selected branch, generation runs, event replay and crash-safe recovery used by Chat M001/M002.

## 2. Why this milestone is blocked / dependencies

HARD: Foundation M001 workspace and configuration closure is satisfied. INTERFACE: Provider M001 generation events are frozen as `eggui_core::GenerationEvent` in `architecture/generation-event-v1.md`; preserve the event envelope and status semantics while implementing.

## 3. Current implementation evidence

Fresh repo has no schema or existing data to migrate. Eggpool's request metrics SQLite is a distinct service and must not be reused. SQLite WAL supports local-first use; need explicit recovery and backup semantics.

## 4. Invariants that must not regress

No silent message overwrite; commit message parent/version relationships atomically; one terminal state per run; ordered idempotent event sequence; no successful status on killed process; bounded incremental writes and WAL growth; no decrypted provider keys in chat database; prepared statements and schema constraints.

## 5. Scope

IN: versioned migrations, conversations/messages/branches/runs/run_events, typed CRUD and API; durable partial output, replay cursor, startup stale-run reconciliation, SQLite integrity/FTS hooks; migrations tested. OUT: user accounts, vector indexes, mandatory FTS UI, attachments binary IO, full backup/export implementation.

## 6. Required production changes

Choose SQLx or rusqlite based on minimal footprint and async blocking isolation; document rationale. Create normalized tables with stable opaque IDs, foreign keys, schema_version, bounded JSON content parts, message parent/branch constraints, run status and usage, monotonically sequenced persisted events. Single-writer or limited pool, WAL and busy timeout. Distinguish committed assistant message parts from provisional run output. Provide per-conversation generation admission policy and atomically update branch tip on completion. Persist partial deltas at bounded intervals/size and before terminal; read-side SSE reconnect replays from last acknowledged id; same event id must not append twice.

## 7. Ordered work packages

### Work package A — migrations/domain

Required changes: Define SQL schema, constraints, migration ordering, data location and APIs for create/open/list conversation, append user message/version, begin run, commit final assistant message and branch selection.

Acceptance evidence: Clean DB creation + repeated migration idempotency; foreign key and branch invariants verified.

### Work package B — run journal/recovery

Required changes: Implement run event journal, checkpoint cadence, terminal compare-and-set, replay after cursor, startup interrupted marking, stale run cleanup, bounded active-run counts.

Acceptance evidence: After kill/restart partial text still visible and marked interrupted; duplicate event/terminal cannot double-append.

### Work package C — API integration/tests

Required changes: Expose bounded query/pagination/update API, navigation of visible branch chain, concurrency tests; supply deterministic store fixtures for Chat M001.

Acceptance evidence: Two concurrent requests to same conversation cannot corrupt branch tip; pagination and empty DB work.

## 8. Failure, cancellation, restart and contention semantics

On database write failure after upstream output, stop or fail run rather than showing untracked data as saved. Browser detachment alone does not alter terminal state. Process crash leaves incomplete runs interrupted on startup without undoing prior partial output; cancellation races are settled once by compare-and-set. Use deterministic fault injection, not timing sleeps.

## 9. Compatibility and migration

Initial migration v1 from empty DB. Future schema migrations are monotonic, documented, and tested against fixtures of prior schemas. No hot arbitrary filesystem copies as backups; later Local Ops M001 owns consistent snapshots.

## 10. Required tests

Migrations on empty/reused DB, schema constraint/foreign key/property checks, parallel writers, rollback simulation, partial-output recovery after forced termination, duplicate event cursor replay, branch selection, corrupted DB startup error and restricted permissions. Run serial Rust suite.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run. Run the focused suites as the workspace introduces them, then the broad gate; document environment exceptions.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
# run SQLite migration fixtures and restart/forced-crash integration targets
```

## 12. Documentation updates

architecture/conversation-storage.md, migration inventory, runtime data directory, event schema, startup recovery, registry and eventual closure record.

## 13. Acceptance criteria

After sending a message and generating partial output, a forced restart preserves both; branch history is navigable; duplicate events do not create duplicate content; an incomplete generation is never labeled completed.

## 14. Stop conditions

If message/run ownership is unclear relative to Chat M001, settle shared DTO before changing schema. Stop if deterministic crash test exposes data loss or an unsafe schema migration; do not patch by disabling WAL safety checks.

## 15. Closure evidence required

Schema/migration files and tested fixtures; restart/kill evidence; requirement-to-test matrix; tracked WAL/replay bounds and unresolved limitations.

## 16. Handoff notes

Keep framework-specific request/response types out of store. Storage is local single-instance, not distributed consensus.

Closed in the current worktree. See `plans/closure/persistence/001-status.md` for migration, concurrency, forced-process-kill recovery, replay, API, and verification evidence.
