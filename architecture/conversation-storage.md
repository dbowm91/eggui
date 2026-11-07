# Conversation storage and recovery

`eggui-store` owns the private SQLite database. Monotonic SQL migrations live in `crates/eggui-store/migrations`; `PRAGMA user_version` is the migration inventory. Version 1 established conversations, branches, immutable messages, runs and events. Version 2 adds branch ancestry and fork references. Version 3 adds FTS5, folders, manual-title state, and persisted drafts. Version 4 adds attachments, version 5 web evidence and run provenance, version 6 conversation instructions and the web-search flag, version 7 the run instructions snapshot, and version 8 app settings plus default-on web search. `Store::open` enables WAL, `synchronous=FULL`, foreign keys, secure deletion, and a five-second busy timeout. A database newer than the binary or a malformed database prevents startup rather than being overwritten.

## Data model

- `conversations` owns one selected branch and local title/organization flags.
- `branches` hold a message tip; v1 creates a Main branch for each conversation. V2 records the source branch and forked message for alternatives.
- `messages` are immutable content records with parent and branch foreign keys.
- `runs` record model connection, model ID, lifecycle status, event sequence, and periodic output checkpoints.
- `run_events` is the replay source with a unique `(run_id, sequence)` key and one-terminal-event partial unique index.
- `message_fts` indexes immutable messages and title metadata; triggers maintain it and an explicit rebuild is available.
- `folders`, `conversation_folders` and `conversation_drafts` hold local organization and unsent drafts. Drafts are not included in portable exports.

Creating a run uses one immediate transaction: enforce one active run per conversation and at most eight across the local database, insert the user message, advance the branch tip, update an initial title, and insert a `queued` run. Editing creates a new branch and a new user message attached to the edited prompt's original parent; regeneration creates a new branch at the prompt preceding the chosen assistant answer. Existing rows remain unchanged. Branch selection updates only the conversation's selected branch. A run retains the branch ID it captured at creation, so a UI branch switch cannot change its prompt. Each provider event is appended idempotently. A sequence gap or different event reusing an old sequence is rejected. Completion creates the assistant message and advances the run's branch tip in the same transaction as the terminal event. Cancellation also inserts a terminal event and changes run status atomically.

Text and reasoning checkpoints are written after 16 events, 4 KiB of output, or any terminal event. Every individual event is limited to 64 KiB; the accumulated text and reasoning are each limited to 2 MiB so JSON escaping remains within the content column limit. Exceeding the total limit durably settles the run as failed and preserves earlier output. Output size checks inspect only the journal window after the last checkpoint. Replay queries are bounded to 500 events per page. Conversation listing is limited to 100 entries per page; the visible branch chain is loaded in parent order.

At startup, every `queued` or `streaming` run receives one `interrupted` event and status. Its already journaled partial output remains available from the run API. Browser disconnection does not cancel a run. Store operations run on Tokio's blocking pool, keeping SQLite work off async executor threads.

## API surface

`POST/GET /api/v1/conversations`, `GET/PATCH /api/v1/conversations/{id}`, and the read-only latest-run route provide navigation and rename. Organization and draft routes support pin/archive/folders and scoped drafts. `GET /api/v1/search` provides local FTS results and `POST /api/v1/search/rebuild` repairs the index. `GET /api/v1/export` and `POST /api/v1/import` provide checksummed JSON portability with dry-run, merge and explicit replace. `POST /api/v1/conversations/{id}/runs` returns the durable run identity before streaming starts. `GET /api/v1/runs/{id}` reads status and partial output; `GET /api/v1/runs/{id}/events?after=N` replays events with SSE IDs; `POST /api/v1/runs/{id}/cancel` is explicit cancellation. Error messages to the browser do not contain SQL details.

## Limitations and migration policy

V2 and v3 migrations are tested against a v1 database fixture with preserved message content. Future changes must add monotonic schema migrations and fixtures of each released schema; do not edit old migrations in place after users have data. Hot backup snapshots and data retention remain Local Ops work. WAL sidecars are managed by SQLite; arbitrary copying of a live database is not a supported backup operation. There is no automated WAL truncation policy, so long-running high-volume sessions may increase the database footprint.
