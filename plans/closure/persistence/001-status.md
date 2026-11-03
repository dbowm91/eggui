# Persistence M001 Closure — Conversation, branch and run store

Status: **closed**

## Implementation revision and dependencies

Implementation is in the uncommitted worktree based on repository HEAD `fc5e5a9627e8ee591f0709adc93d44ec7c62b302`; no commit was created. The planning handoff referenced a different, nonexistent hash and no prior runtime database existed. `GenerationEvent` v1 is unchanged. SQLite v1 is explicit in `crates/eggui-store/migrations/0001_initial.sql` and tracked by `PRAGMA user_version`.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Initial schema, repeat open, constraints and private permissions | Store tests create and reopen an empty database, run `PRAGMA integrity_check`, verify Unix directory/database modes, reject orphan message and selected-branch references, and reject a corrupt DB at startup |
| Atomic conversation/run admission and navigation | API E2E creates, reads, pages, renames and deletes a conversation; store test verifies user-message parent, visible chain and automatic initial title |
| Bounded concurrency | Concurrent same-conversation admissions admit only one run; database-wide admission caps active runs at eight |
| Ordered, idempotent event journal and replay | Store test covers identical duplicate events, reused sequence rejection, sequence gaps, one terminal state and replay after a cursor |
| Bounded checkpoint and output policy | Checkpoints occur at 16 events, 4 KiB since checkpoint, or terminal state; 64 KiB event and 2 MiB per-output bounds are enforced; oversized aggregate output settles durably as failed |
| Atomic completion and cancellation | Assistant message, branch tip and completion event commit together; cancellation appends one terminal event, checkpoints partial text and rejects late events |
| Forced process restart recovery | A child test process writes a partial run and blocks; the parent kills the process, opens the same SQLite file, and verifies the run becomes interrupted with partial output and a terminal journal event |
| Read/update/run APIs and bounded queries | `/api/v1/conversations`, conversation detail/rename/delete, latest run, run status, event replay and explicit cancel routes are wired; pagination caps conversations at 100 and replay at 500 events |
| Provider event integration and browser recovery | Server mock integration commits a run before dispatch, completes it through `ModelBackend`, then replays durable events; Playwright reloads during an active run, restores partial text/model identity and stops upstream work |

## Verification

The serial focused store suite passed, including the subprocess kill/recovery test. The broad workspace gate passed: `rtk cargo fmt --all`, `rtk cargo test --workspace --all-features`, `rtk cargo clippy --workspace --all-targets --all-features -- -D warnings`, `rtk npm --prefix web run check`, `rtk npm --prefix web run test`, `rtk npm --prefix web run build`, and `rtk npm --prefix web run test:e2e` (seven Chromium tests). Store operations use Tokio's blocking pool; no SQL is exposed to API errors.

## Migration and known limits

There was no released schema to migrate. v1 is frozen in its SQL migration file; follow-on changes must add a numbered migration and old-schema fixture. The main branch is the only branch in v1; create/select alternatives are left to Chat M002. FTS5, consistent backup/export, WAL truncation policy and data-retention controls are deferred to Persistence M002/Local Ops. Long-running high-volume use can grow the WAL/database footprint; arbitrary copying of a live SQLite file is unsupported.

## Recommendation and handoff

**Closed.** Provider M001 is integrated through the durable run boundary. Chat M001 may rely on stable conversation/run IDs, event cursor semantics, startup recovery and explicit cancellation. Persistence M002 depends on Chat M001 before adding search, organization and portability features.
