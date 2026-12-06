# Space M001 - Pages core and the Space surface

Status: **closed** (2026-12-06) - schema 64, portable format 12. [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) is accepted (2026-12-05) and Library M001 is closed, so both hard dependencies held. Evidence and deviations: [closure record](../../closure/space/001-status.md); the browser gate named in that record passed on 2026-12-06 (both viewport gates green on Chromium).

Repository baseline: `5462508` on `feat/reconcile-agent-web-memory-20261122`, schema 63, clean tree. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [process](../../003-planning-process.md). Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md), [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md), [ADR-0016](../../adrs/ADR-0016-local-asset-library.md), [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md), [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md).

Primary class: capability.

## 1. Objective

The owner gets a Space section with two views. Pages is a durable document tree: create a page or a subpage, write Markdown, see it rendered with the existing sanitized pipeline, save with an explicit revision, browse and restore revisions, move or archive a page, and insert a Library file by reference. Files is today's Library page, reused as-is. `#/library?asset=...` keeps working by redirecting to the Files view with the query intact.

This milestone covers the page object, its revisions, its file references, the Space shell and portable export. It does not add agent tools, page-scoped chat, refresh, comments, sharing, permissions, slides, sheets or a rich-text editor.

## 2. Readiness and dependencies

HARD: ADR-0040 accepted. Library M001 closed (done at schema 20). INTERFACE: `AttachmentStore` and `attachments`; `library_assets`; `Store::attachment_is_referenced` (`crates/eggui-store/src/lib.rs:11438`) and `Store::unregister_attachment` (`:12080`); `Store::table_counts` (`:8457`); the portable export/import seam (`crates/eggui-store/src/portable.rs:844`, format 11 at `:1402`); `web/src/lib/routes.ts`; `SidebarContent.svelte`; `App.svelte`; `schema/client-api-routes.json`. OPERATIONAL: a Chromium browser gate; a schema-63 fixture database; fixture PNG, PDF and CSV attachments.

Attachments M005 (office-file authoring) is soft: it produces files, not pages, and is unaffected. In-chat UI is soft: pages reuse its renderer but no widget route changes.

## 3. Inspected current-state evidence

- `SCHEMA_VERSION` is 63 (`crates/eggui-store/src/lib.rs:79`). The database is opened and migrated by a sequential chain of `if migrated == N { execute_batch(include_str!("../migrations/NNNN_*.sql")) }` below the version guard (`:14256`), so the next slot is migration `0064_pages.sql` and schema 64. A migration must be additive and must leave `PRAGMA foreign_key_check` clean.
- `attachment_is_referenced` (`:11438`) and `unregister_attachment` (`:12080`) are the single reference checks used by the M002 orphan GC, the attachment DELETE refusal and the purge path. `architecture/library.md` records that any live or trashed `library_assets` row is a reference and that `coding_artifacts` is a reference for backup inclusion. A new `page_assets` table that is not added to both checks would let the GC delete bytes a page still renders.
- `table_counts` (`:8457`) enumerates the tables used by diagnostics and backup reporting; a new table that is absent makes the count silently incomplete.
- Portable format is 11 (`crates/eggui-store/src/portable.rs:1402`); the bundle carries conversations, branches, messages, runs, events, folders, memories, summaries and widget snapshots, and it deliberately carries no attachment bytes. `validate_attachment_availability` requires local objects for imported message references, so a page asset reference needs its own missing-object rule rather than borrowing that hard failure.
- `web/src/lib/routes.ts` has no space route. Its union is chat, project, connections, settings, scheduled, library, agents, groups and queue, and the `library` branch reads `?asset=` from the hash. The Space views must extend the union without breaking `routePath` round-trips.
- `SidebarContent.svelte:438-442` renders the Library row and sets `is-current` from `router.route.name === 'library'`; `App.svelte:37` sets the document title to `Library - EggUI` and `App.svelte:89` renders `LibraryPage`. Space replaces that row and title, and reuses the page component as the Files view.
- `LibraryPage.svelte:25` derives its focused asset from `router.route.name === 'library'`. With the route renamed to `space` that derivation returns null, so every `?asset=` focus link silently stops working. The component must take the focus id as a prop instead of reading the route.
- `#/library?asset=` is generated in the client by `web/src/lib/coding-artifacts.ts:129` and by `documentLibraryHref` (`web/src/lib/documents.test.ts:113`). A redirect that drops the query would strand every coding artifact and document card already saved.
- The chat Markdown pipeline and the `chart`/`ui` fences already render sanitized rich content (`architecture/in-chat-ui.md:10`, `:12`), and widget snapshots are derived. A page renderer that copies rather than reuses that pipeline would create a second sanitizer surface.
- The tool catalog already has a `Documents` category (`crates/eggui-server/src/tools/catalog.rs`), so the M002 page tools will not add a settings group.
- Measured external facts behind the shape: Space replaces Library, pages nest as subpages, a page has its own chat and passage comments, files uploaded to a page inherit its permissions, and slides are shipped while sheets are not ([Space help](https://help.openai.com/en/articles/20001549-getting-started-with-space-in-chatgpt), [feature page](https://chatgpt.com/features/space/), [Slides](https://help.openai.com/en/articles/20001605-creating-and-collaborating-on-slides-in-chatgpt)). The owner's decision on 2026-12-05 was to absorb Library rather than keep it beside the new section.

## 4. Invariants and non-goals

Invariants: one page row per page and one row per revision; the revision number on `pages` is the current head and every write appends exactly one revision; a head write with a stale revision is refused and never overwrites; revision 1 and the newest 50 revisions are retained; a page body is at most 131,072 characters (SQLite `length()` counts characters) and a title is 1-160 characters; the tree depth is at most 5 and a move can never create a cycle; at most 1,000 non-archived pages exist (`409 page_limit`); a page under an archived parent cannot be created; archiving and restoring act on the whole subtree in one transaction; a page asset is a reference to an existing attachment and never a copy; a page reference is an attachment reference for GC, purge refusal and backup inclusion; deleting a page never deletes a Library asset; titles and captions are display text, never paths, URLs or markup; page Markdown is rendered only through the existing sanitizer; no page route serves active content; no new network path; no secret in a plan, log, export or screenshot.

Non-goals: agent tools and page chat (M002); refresh, sources and proposals (M003); real-time co-editing; presence; roles or page permissions; public links; comments or annotations; templates; slides or sheets; rich-text or WYSIWYG editing; page-level full-text search beyond the lexical title/body search; image generation; a second storage quota; hard delete or a page trash with retention; exporting automation configuration.

## 5. Expected changes

### 5.1 Storage (schema 64)

```sql
CREATE TABLE pages (
  id TEXT PRIMARY KEY,
  parent_id TEXT REFERENCES pages(id) ON DELETE RESTRICT,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
  body_md TEXT NOT NULL DEFAULT '' CHECK(length(body_md) <= 131072),
  revision INTEGER NOT NULL DEFAULT 1 CHECK(revision >= 1),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  archived_at_ms INTEGER,
  source_conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  source_message_id TEXT REFERENCES messages(id) ON DELETE SET NULL,
  source_run_id TEXT REFERENCES runs(id) ON DELETE SET NULL
);
CREATE INDEX pages_tree ON pages(archived_at_ms, parent_id, updated_at_ms DESC);
CREATE INDEX pages_recent ON pages(archived_at_ms, updated_at_ms DESC);

CREATE TABLE page_revisions (
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  revision INTEGER NOT NULL CHECK(revision >= 1),
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
  body_md TEXT NOT NULL CHECK(length(body_md) <= 131072),
  author_kind TEXT NOT NULL CHECK(author_kind IN ('owner','agent','bot','import')),
  author_id TEXT,
  note TEXT CHECK(note IS NULL OR length(note) <= 500),
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY(page_id, revision)
);

CREATE TABLE page_assets (
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  attachment_id TEXT NOT NULL REFERENCES attachments(id) ON DELETE RESTRICT,
  position INTEGER NOT NULL DEFAULT 0,
  caption TEXT CHECK(caption IS NULL OR length(caption) <= 200),
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY(page_id, attachment_id)
);
CREATE INDEX page_assets_attachment ON page_assets(attachment_id);

PRAGMA user_version=64;
```

The migration is purely additive and has no backfill. `author_kind` admits `agent` and `bot` from the start so M002 does not have to rebuild the table to widen a CHECK; M001 writes only `owner` and `import`. Depth is a store rule, not a CHECK, because it depends on the parent chain.

### 5.2 Store

`Page`, `PageSummary`, `PageRevision`, `PageAsset`, `PageFilter`; `create_page`, `get_page`, `page_path`, `list_pages`, `search_pages`, `update_page`, `move_page`, `archive_page`, `restore_page`, `list_page_revisions`, `restore_page_revision`, `attach_page_asset`, `detach_page_asset`, `list_page_assets`, `page_count`, `ensure_page_export`.

Every mutating call runs in one `BEGIN IMMEDIATE` transaction: re-read the row, compare `expected_revision`, insert the revision snapshot, update the head, prune retention, commit. `move_page` additionally validates the new parent, the subtree height, the depth cap and the cycle in the same transaction. `archive_page`/`restore_page` walk the subtree with a recursive CTE bounded by depth 5 and update every row in one transaction.

`attachment_is_referenced` and `unregister_attachment` gain a `page_assets` clause. The backup inclusion query and `table_counts` gain the three tables. There is no change to message references or to `library_assets`.

### 5.3 Protocol

| Route | Behaviour |
|---|---|
| `GET /api/v1/pages` | `query`, `parent`, `archived`, `limit` (1-100, default 50), `offset`. Default excludes archived and orders newest first. Unknown enum values return `400 invalid_page_filter`. |
| `POST /api/v1/pages` | `{title, parent_id?, body_md?}`; returns `201` with the page. Server generates the id. |
| `GET /api/v1/pages/{id}` | The page, its ancestor path and its assets. `404 page_not_found`. |
| `PATCH /api/v1/pages/{id}` | `{title?, body_md?, parent_id?, expected_revision}`. `409 page_revision_conflict` carries `current_revision` and `current_body_sha256`; `409 page_depth_exceeded`, `409 page_cycle`, `409 page_limit`, `413 page_body_too_large`. |
| `POST /api/v1/pages/{id}/archive` | Archives the subtree; idempotent. |
| `POST /api/v1/pages/{id}/restore` | Restores the subtree; idempotent. |
| `GET /api/v1/pages/{id}/revisions` | `limit` 1-50; newest first. |
| `POST /api/v1/pages/{id}/revisions/{revision}/restore` | `{expected_revision}`; appends a new revision that copies the old body. |
| `POST /api/v1/pages/{id}/assets` | `{attachment_id, position?, caption?}`; idempotent by primary key. `404 page_asset_not_found` when the attachment is absent. |
| `DELETE /api/v1/pages/{id}/assets/{attachment_id}` | Removes the reference only; never deletes bytes. |
| `GET /api/v1/pages/{id}/export` | `format=md`, `include_subpages=true`; `text/markdown` with a bounded attachment filename. At most 100 pages and 1 MiB. |

Every route inherits the existing loopback host/origin checks and the 1 MiB JSON body limit. The export response is the only non-JSON body. Client contract: add the routes to `schema/client-api-routes.json` (class `domain`) and regenerate `schema/client-api.schema.json` and `web/src/lib/client-api.generated.ts`; `npm --prefix web run check:client-api-types` must pass.

### 5.4 Web

`Route` gains `{ name: 'space'; view: 'pages' | 'files'; pageId: string | null; assetId: string | null }`. `#/space/pages`, `#/space/pages/<id>`, `#/space/files` and `#/space/files?asset=<id>` parse to it; `#/library?asset=<id>` parses to the Files view and `history.replaceState` rewrites the hash once, preserving the query. `routePath` round-trips every Space route. The sidebar keeps one Space row (`aria-current` on the space route) — labelled **Pages** by owner direction on 2026-12-06, a deviation from [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decision 1, which carries a dated annotation rather than a rewrite — and `App.svelte` renders `SpacePage.svelte` with a two-view control and sets the title to `Space - EggUI`.

Pages view: a tree pane (nested list, `aria-expanded`, arrow/Home/End keyboard movement, focus restored after create/move/archive), an editor pane, and a details pane. The editor is a monospace Markdown textarea plus a rendered preview using the chat renderer; Save is explicit (button and Cmd/Ctrl+S), with an unsaved-changes guard on navigation and a conflict banner that offers 'reload current' and 'copy my draft'. Toolbar: new page, new subpage, rename, move, archive, revisions, insert file, export. The assets panel lists referenced files with a raster thumbnail or a file-type icon, and 'Insert from Library' adds a Markdown reference and the `page_assets` row in one action. The Files view is `LibraryPage.svelte` with one surgical change: its focus input becomes an `assetId` prop instead of the `router.route.name === 'library'` branch at `LibraryPage.svelte:25`, and `library-focus.test.ts` moves with it.

Security: titles, captions and filenames render as text nodes; the preview is sanitized by the existing message pipeline; only same-origin `/api/v1/attachments/{uuid}` image and link targets are admitted by the 'Insert from Library' action, and the sanitizer must be verified against a raw HTML payload and a `javascript:` URL. No page route is a file server.

### 5.5 Portable export (format 12)

`ExportData` gains `pages`, `page_revisions` and `page_assets` (attachment ids and captions only). Import inserts pages in parent-first order, remaps page ids and every source conversation/message/run id through the existing maps, validates the caps and depth, and drops a page asset whose attachment is absent locally with a counted warning in the import result rather than failing the bundle. Format 12 is written; 1-12 are accepted. Refresh sources and proposals do not exist yet.

### 5.6 Docs

New `architecture/space.md` (object model, routes, reference contract, renderer, caps). Update `architecture/library.md` (Files view, the new reference), `architecture/in-chat-ui.md` (pages reuse the fences; note the limits), `architecture/supported-features.md` (Space row), and, on ADR acceptance, add Page, Page revision, Space and Page asset to `plans/001-terminology-and-domain-model.md`.

## 6. Ordered work packages

### A - Schema 64 and the page store

Add `crates/eggui-store/migrations/0064_pages.sql`, `SCHEMA_VERSION = 64` and the next `if migrated == 63` branch. Add the models and the mutating calls with the transaction shape above. Focused store tests: create/read, title and body caps, depth cap, cycle refusal, stale revision, retention (60 writes leave revision 1 and the newest 50), revision restore, archive/restore subtree, and `PRAGMA foreign_key_check` after migration from a schema-63 fixture.

### B - Reference safety

Extend `attachment_is_referenced`, `unregister_attachment`, the backup inclusion query and `table_counts`. Tests: a page asset makes `attachment_is_referenced` true; `DELETE /api/v1/attachments/{id}` returns `409 attachment_in_use` with a page-specific message; a Library purge is refused while a page references the asset; deleting the page removes the reference and the next purge succeeds; a backup includes the referenced bytes.

### C - Routes and client contract

Register the eleven routes, add validation and the error codes, and add them to `schema/client-api-routes.json`. Tests: status codes, body cap, escaped `%`/`_` in `query`, `limit`/`offset` bounds, a title that looks like a path, an export filename that is ASCII-safe, and a concurrent PATCH that produces exactly one 200 and one 409.

### D - Space shell and the redirect

Extend `routes.ts` and `routePath`, add the sidebar row, mount `SpacePage.svelte` from `App.svelte`, and remove the old Library row without removing `LibraryPage.svelte`. Change `LibraryPage.svelte` to accept the focus id as a prop (the route branch at `:25` goes away) and update `library-focus.test.ts`. Tests: `#/library?asset=x` parses to files with the asset, the hash is replaced with `#/space/files?asset=x`, the browser Back button does not bounce, and every route round-trips.

### E - Tree, editor, revisions, assets, export

Build the tree, editor, preview, save, conflict banner, revisions list, restore, move, archive, assets panel and export. Tests: save on Cmd/Ctrl+S; a stale save shows the conflict and keeps the draft; move refuses a descendant; archive hides the subtree; insert adds a reference; export returns Markdown with headings for subpages.

### F - Portable format 12

Add the export shapes, the import order and the missing-asset warning. Tests: a page tree round-trips at 12; an 11 bundle imports with no pages; a 12 bundle with a missing attachment imports and warns; a duplicate id is rejected; a cycle in the bundle is rejected.

### G - Docs and the browser gate

Write and update the architecture documents, then run the gate at desktop and 390 pixels: create a page and a subpage, edit and save, force a conflict from a second tab, insert a Library image, archive and restore, export, open `#/library?asset=...` from a coding-artifact link, and traverse the tree by keyboard. Capture the screenshots in the closure record.

## 7. Concurrency, crash, cancel and error semantics

Every write is one immediate transaction; a crash leaves either the old head or the new head and never a revision without its head or a head without its revision. A request cancelled before commit changes nothing; the editor keeps the draft in memory and offers a download so a failed save never loses text. Two concurrent writes produce one success and one `409` with the current revision and body hash; the client never retries a stale write automatically. An archive and a move racing on the same subtree serialize on the same transaction. Export reads inside a transaction so the tree and its revisions come from one snapshot. A failed export leaves no partial file. No handler holds a mutex across an await.

## 8. Migration and compatibility

Schema 64 is additive: foreign keys are checked, no row is rewritten, no backfill runs, and a schema-63 database migrates in place with a backup already covered by Local Ops. Portable format 12 accepts 1-12; an older client that receives 12 is out of contract, as with every prior bump. `#/library?asset=` and `/api/v1/library/*` keep their behaviour; the Library M001 closure record stays historical and its tests remain green. No event, run or message shape changes. `table_counts` changes only by addition.

## 9. Tests and verification commands

Focused tests (names are the contract): `a_page_write_with_a_stale_revision_is_refused`, `retention_keeps_revision_one_and_the_newest_fifty`, `archiving_a_page_archives_its_subtree`, `a_move_to_a_descendant_is_refused`, `a_page_asset_is_an_attachment_reference`, `a_library_purge_is_refused_while_a_page_uses_the_file`, `pages_round_trip_through_portable_format_12`, `a_missing_page_asset_is_dropped_on_import_with_a_warning`, `the_library_url_redirects_to_the_files_view_and_keeps_the_asset`, `a_page_title_cannot_become_a_path`. Broad: the existing store, server and web suites.

Commands to run at implementation (not yet executed):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store
cargo test -p eggui-server
npm --prefix web run check
npm --prefix web run build
npm --prefix web run test
npm --prefix web run test:e2e -- space-m001.spec.ts
```

## 10. Acceptance

- A page, a subpage and a revision survive a server restart and appear after a fresh load.
- A stale save is refused with a conflict and the draft is preserved; no path overwrites a newer revision.
- Retention is bounded at 51 rows per page and revision 1 survives.
- A Library image inserted into a page renders; deleting the page then purging the asset removes the bytes; purging while the page exists is refused with a page-specific message.
- `#/library?asset=<id>` opens the Files view focused on the asset and the URL is normalized without a Back-button loop.
- A page tree exports to Markdown and round-trips through format 12; a missing attachment only warns.
- The Markdown preview rejects a raw `<script>`, an `onerror` attribute and a `javascript:` URL.
- The browser gate passes at 1440 and 390 pixels, by keyboard, with focus restored after every tree operation.

## 11. Stop conditions

Stop and re-plan if ADR-0040 is rejected or materially amended; if any write path cannot be made revision-checked (for example a batch import that bypasses the head); if a page body or tree cannot be bounded; if a page asset becomes a byte copy; if the renderer cannot reuse the message sanitizer without a new exception; or if the work starts to require accounts, presence or sharing.

## 12. Closure evidence and handoff

A closure record at `plans/closure/space/001-status.md` with implementation commits, the requirement-to-evidence matrix, the exact commands and results, the migration rehearsal on a copy of the live database, the browser screenshots and keyboard transcript, the known limits, and a `closed | conditionally closed | corrective pass required` recommendation. On closure, update the Space roadmap and registry, and promote M002 only after the reference and conflict tests are green. Handoff to M002: the store API, the revision semantics, the renderer and the Space shell are the interfaces; M002 must not add a write path that skips `expected_revision`.