# Local search, organization and data portability

## Search index

Schema v3 builds an FTS5 index from each immutable message row once; the index shape is unchanged through schema v14. The index stores message, conversation, branch and role identifiers without indexing those IDs; conversation title and message text are searchable. Message insert/delete triggers keep it current, title updates refresh the title entry, and conversation deletion cascades through the index. Search uses `unicode61`, parameterized `MATCH`, quoted user terms, AND semantics, BM25 ranking, and bounded snippets. It returns the exact message and originating branch so the UI can switch paths and scroll to that message. Archived conversations are excluded by default. `POST /api/v1/search/rebuild` reconstructs the index from canonical rows if it needs repair.

The index contains no canonical data: rebuilding it does not rewrite conversations or messages. Search pages are capped at 50 rows and the browser requests 20 at a time.

Chart and widget fences never enter the index as JSON. The `strip_widget_fences` SQLite scalar function replaces a `chart` fence with its visible one-line summary (`[chart: bar, "Revenue by month", 12 points]`, or `[chart omitted]` when it cannot be read) and removes a `ui` fence entirely. Ordinary code fences, including chart-looking text inside them, are copied unchanged. The stored message content is never modified, so a search for the chart title finds the message while a search for a JSON key does not.

## Organization and drafts

Pin and archive flags live on conversations. A conversation can be assigned to one local folder, labelled **Project** in the interface. Archiving filters it from normal lists and search without deleting it. Folder moves and title changes do not alter message or branch rows. The first submitted prompt supplies an initial title; an explicit rename sets `title_is_manual`, and later prompts do not replace it.

Unsent drafts are saved per conversation in SQLite and browser local storage. They are omitted from exports. Deleting a conversation cascades its draft and folder assignment.

## JSON export and import

`GET /api/v1/export` emits conversation metadata, folders, assignments, branches, immutable messages, runs, typed journal events, memories, and — when present — widget snapshots. Provider configuration, plugin configuration, credentials, and attachment bytes are not part of the export type. A SHA-256 checksum covers the canonical serialized data object.

The writer selects the lowest format that carries the data:

- **3** — conversations, branches, messages, runs, events, folders, assignments, and memories. This is the baseline format when no snapshot or widget data exists.
- **4** — adds `message_widget_snapshots` (the derived rows behind query-backed charts). An imported format 4 without snapshots is allowed.
- **5** — adds `widget_ready` events and `widget` message parts. It is selected when either exists.
- **6** — adds project identity (`pinned`, `icon`, `color`, `instructions`) and `runs.project_instructions_snapshot`. It is selected when any project is pinned, carries a non-default icon or color, has instructions, or any run has a project snapshot; otherwise the writer falls back to 5, 4, or 3.

Import accepts formats 1–6 and is capped at 32 MiB. Validation checks the format version, checksum, record bounds, duplicate IDs, references, content JSON, event limits, snapshot caps (256 KiB, 2,000 rows, 64 columns), widget part/event validity (256 KiB), and the export-wide snapshot size before mutation. A snapshot whose message is absent is dropped with a counted warning. Below format 4, a non-empty snapshot list is rejected. Below format 5, widget parts and widget events are dropped with counted warnings rather than failing the import. Below format 6, any project pin, non-default icon or color, project instructions, or run project snapshot is rejected rather than silently truncated. Merge keeps the local project's identity when a folder name already exists and inserts new projects with their imported identity; replace restores every project field. Dry-run reports the record counts, dropped widget/snapshot counts, and existing conversation ID conflicts. Merge generates new IDs for collisions, preserving existing rows. Replace is explicit and refuses while any local generation is active. Both modes insert all imported rows in one transaction; a failure leaves the database unchanged. Imported queued/streaming runs are recorded as interrupted because the originating provider process cannot be resumed. Folder name collisions merge into the existing folder. Drafts are never imported.

A snapshot is derived data: it is exported for render fidelity, never sent to the model, and never indexed for search. The `research_bundles` table remains derived and is not exported; its portable `research_bundle` part travels with the message. A plugin widget renders from its stored part after import; if the plugin is absent, the message shows the text/table fallback.

There is no ZIP or generic archive support. Local Ops owns hot SQLite backups; copying a live database file is not a supported snapshot method.

## Local Ops backup

`eggui backup` takes the same attachment barrier as uploads, deletes and the
Library maintenance loop, snapshots SQLite with the online backup API, verifies
`PRAGMA integrity_check` and the schema version, then writes the database plus
every referenced attachment (`{id}.blob` and `{id}.json`) and a checksummed
manifest to one tar.zst archive. The 16 GiB archive cap is unchanged.

The reference sweep is the union of:

```sql
SELECT DISTINCT attachment_id FROM message_attachments
UNION
SELECT DISTINCT attachment_id FROM library_assets WHERE attachment_id IS NOT NULL
UNION
SELECT DISTINCT attachment_id FROM coding_artifacts WHERE attachment_id IS NOT NULL
```

Coding M004 closes the standalone-generated-asset gap: a research PDF or a
coding deliverable that no message references is still included, because its
Library asset holds the reference. A message-referenced attachment appears
exactly once because the union deduplicates. Restore verifies every referenced
object's hash and metadata against the database and refuses a partial archive;
`reconcile` then marks a workspace whose root is absent as `error`, so preview
is unavailable after a restore while download and Library access still work.

Portable export format 7 is unchanged. Workspace rows, coding artifact rows,
Library metadata and artifact bytes are not exported; a future format may add
them and must not silently change format 7.
