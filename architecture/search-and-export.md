# Local search, organization and data portability

## Search index

Schema v3 builds an FTS5 index from each immutable message row once. The index stores message, conversation, branch and role identifiers without indexing those IDs; conversation title and message text are searchable. Message insert/delete triggers keep it current, title updates refresh the title entry, and conversation deletion cascades through the index. Search uses `unicode61`, parameterized `MATCH`, quoted user terms, AND semantics, BM25 ranking, and bounded snippets. It returns the exact message and originating branch so the UI can switch paths and scroll to that message. Archived conversations are excluded by default. `POST /api/v1/search/rebuild` reconstructs the index from canonical rows if it needs repair.

The index contains no canonical data: rebuilding it does not rewrite conversations or messages. Search pages are capped at 50 rows and the browser requests 20 at a time.

## Organization and drafts

Pin and archive flags live on conversations. A conversation can be assigned to one local folder, labelled **Project** in the interface. Archiving filters it from normal lists and search without deleting it. Folder moves and title changes do not alter message or branch rows. The first submitted prompt supplies an initial title; an explicit rename sets `title_is_manual`, and later prompts do not replace it.

Unsent drafts are saved per conversation in SQLite and browser local storage. They are omitted from exports. Deleting a conversation cascades its draft and folder assignment.

## JSON export and import

`GET /api/v1/export` emits format version 1: conversation metadata, folders, assignments, branches, immutable messages, runs and typed journal events. Provider configuration and credentials are not part of the export type. Attachments do not exist in this schema. A SHA-256 checksum covers the canonical serialized data object.

Import accepts only JSON and is capped at 32 MiB. Validation checks format version, checksum, record bounds, duplicate IDs, references, content JSON and event limits before mutation. Dry-run reports the record counts and existing conversation ID conflicts. Merge generates new IDs for collisions, preserving existing rows. Replace is explicit and refuses while any local generation is active. Both modes insert all imported rows in one transaction; a failure leaves the database unchanged. Imported queued/streaming runs are recorded as interrupted because the originating provider process cannot be resumed. Folder name collisions merge into the existing folder. Drafts are never imported.

There is no ZIP or generic archive support. Local Ops owns hot SQLite backups; copying a live database file is not a supported snapshot method.
