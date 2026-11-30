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
- **6** — adds project identity (`pinned`, `icon`, `color`, `instructions`) and `runs.project_instructions_snapshot`. It is selected when any project is pinned, carries a non-default icon or color, has instructions, or any run has a project snapshot; when no higher format is needed, the writer falls back to 5, 4, or 3.
- **7** — adds memory evidence roles and source attribution; selected when portable memories are present.
- **8** — adds bots, the agent tree, task groups and items, task events, agent messages and notes, and blackboard entries; selected when any of those sections is present.
- **9** — adds agent memory episodes and summary nodes; selected when either is present.
- **10** — preserves autonomous memory origin and quarantined status; selected when either appears in a memory record.
- **11** — adds `conversation_summaries` and archived-message timestamps; selected when either section is non-empty. It preserves summary watermarks and versions alongside archived state; import applies archive markers only with a valid summary for that branch. Format 11 is additive and includes lower-format fields. See [ADR-0033](../plans/adrs/ADR-0033-portable-export-format-11.md).

Import accepts formats 1–11 and is capped at 32 MiB. Validation checks the format version, checksum, record bounds, duplicate IDs, references, content JSON, event limits, snapshot caps (256 KiB, 2,000 rows, 64 columns), widget part/event validity (256 KiB), and the export-wide snapshot size before mutation. Agent/task sections have separate caps and validate tree shape, cycles, references, memory scopes, and supported states before writes. A snapshot whose message is absent is dropped with a counted warning. Below format 4, a non-empty snapshot list is rejected. Below format 5, widget parts and widget events are dropped with counted warnings rather than failing the import. Below format 6, project identity or run project instructions are rejected rather than silently truncated. Merge keeps the local project's identity when a folder name already exists and inserts new projects with their imported identity; replace restores every project field. Dry-run reports record counts, dropped widget/snapshot counts, archived ephemeral/overflow agents, and existing conversation ID conflicts. Merge remaps colliding IDs, preserving existing rows. Replace is explicit and refuses while any local generation is active. Both modes insert imported rows in one transaction; a failure leaves the database unchanged. Queued/streaming runs and their journal events are excluded from export; imported agents restore paused, ephemeral agents restore archived, and open agent questions are closed as imported unanswered questions. Folder name collisions merge into the existing folder. Drafts are never imported. For format 11, the preview reports valid summary and archive counts plus ignored archive markers. Invalid summaries (including a missing or wrong-branch watermark, a summary over 4,096 bytes, or a non-positive version) are dropped with a warning; archive markers without a valid summary for that branch are ignored and counted. Formats 1–10 continue to import all messages live without summary data.

A snapshot is derived data: it is exported for render fidelity, never sent to the model, and never indexed for search. The `research_bundles` table remains derived and is not exported; its portable `research_bundle` part travels with the message. A plugin widget renders from its stored part after import; if the plugin is absent, the message shows the text/table fallback.

## Agent portability and task-group archives

Formats 8–11 carry the owner-visible bot/agent tree and durable work record, but never capability grants, MCP approvals, access audit, usage rows, wakes, checks, embeddings, workspace files, or live queued/streaming run state. Format 11 additionally carries conversation summaries and archived-message timestamps. Restored roots and persistent descendants are paused; ephemeral descendants and slot-overflow nodes are archived. Replace keeps local root bots, including roots absent from the import. Terminal run history remains portable; drafts, live run records/events, and pending questions do not.

`GET /api/v1/task-groups/{id}/export?format=md|json` returns a read-only, derived group archive with items, events, messages, notes, blackboard entries, results/evidence, verification, and cost totals. Markdown is the default; `format=json` selects JSON. Neither archive format is accepted by bundle import; `GET /api/v1/export` remains the portable restore source.

Schema v44 does not persist `group_id` on conversations/folders or continuity on non-root agents, so those associations/child continuity are not fully round-tripped. The current schema also requires a parent for non-root agents and a lead for task groups; it cannot retain an ownerless subtree or missing-lead group as blocked/unowned. Such invalid trees/groups are refused before mutation rather than flattened or assigned a fabricated owner. These are known schema-bound gaps; no schema migration is part of A008.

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

Portable export format 11 adds only conversation summaries and archived-message
timestamps; it does not add Local Ops workspace or artifact data. Workspace rows,
coding artifact rows, Library metadata and artifact bytes remain outside the
portable bundle.
