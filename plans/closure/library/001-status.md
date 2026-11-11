# Library M001 Closure — Asset capture and the Library page

Status: **closed** — implemented and verified. No commit was made; the work is in the working tree at `87c3c58` plus the existing uncommitted Memory M005–M008, Attachments M002 and Scheduled Tasks M001 changes.

SQLite moved 19 → **20**; `MEMORY_RETRIEVAL_VERSION` stays 4; the portable export format stays **7**; attachment kinds, the 25 MiB per-file cap and the 512-object / 1 GiB envelope are unchanged. Attachments M002 and every earlier closure record are untouched.

Recommendation: **closed**. All ten acceptance criteria are met with store, server, web, browser, migration and restart evidence. The M002 GC expectation that a conversation delete frees a sent file is intentionally superseded and replaced by a Library-specific test. Two residual browser flakes from the pre-existing widget sandbox are recorded below; neither is on a Library path and both passed in the final gates.

## Implementation scope

- **A — Schema 20 and store.** `crates/eggui-store/migrations/0020_library_assets.sql` adds `library_assets` with `UNIQUE(attachment_id)`, `ON DELETE RESTRICT` for the attachment, `ON DELETE SET NULL` for conversation/message/run provenance, the four indexes and two idempotent backfills. `SCHEMA_VERSION = 20` and the migration chain applies it. Store types: `LibraryAsset`, `NewLibraryAsset`, `LibraryAssetFilter`, `LibraryStorageSummary`, `PurgedLibraryAsset`, `PurgeLibraryOutcome`, `PurgedLibraryBatch`, `GeneratedLibrarySource`, `LIBRARY_KINDS`, `LIBRARY_TRASH_RETENTION_MS`. Store methods: idempotent `register_library_asset` (validated origin/kind, derived kind and bounded display title), `list_library_assets`, `get_library_asset`, `library_asset_for_attachment`, `generated_library_source`, `set_library_favorite`, `trash_library_asset`, `restore_library_asset`, transactional `purge_library_asset`, `empty_library_trash`, `purge_expired_library_assets`, `library_storage_summary`, `ensure_library_backfill`, `ensure_library_message_backfill`. `table_counts` includes `library_assets`.
- **B — Capture, repair and reference safety.** `begin_run` inserts one upload asset per attachment part in the same transaction as the message and `message_attachments` rows. Research completion saves `generated/pdf` with the report title and run after the terminal event is durable (`library::capture_generated_asset`); failure is logged and the PDF kept. The schema-20 migration and a successful import run the full two-statement backfill; startup runs only the message-referenced repair. `attachment_is_referenced`, `unregister_attachment`, `prune_unreferenced_attachments` and `delete_unreferenced_attachments` treat any Library row as a reference. `DELETE /api/v1/attachments/{id}` maps a Library reference to `409 attachment_in_use` with "This file is saved in Library. Delete it there first." Conversation and message deletes null provenance and keep the asset.
- **C — Library API.** `crates/eggui-server/src/library.rs` adds list/get/save/patch/trash/restore/purge/empty-trash/storage handlers and the six-hour maintenance loop. List joins `attachments` and source conversation title, escapes `%`, `_` and `\` with `ESCAPE '\'`, clamps `limit` to 1–100 and `offset` to 1,000,000, and validates kind/origin. Save verifies the attachment exists and its bytes pass the store's SHA-256 check, derives origin from a completed research event, returns `201`/`200`, and never copies bytes. Purge refuses a live asset with `409 asset_not_trashed`; unknown assets are `404 library_asset_not_found`.
- **D — Library page.** `#/library` route, sidebar row, `LibraryPage.svelte`, `LibraryCard.svelte`, `LibraryDetail.svelte` and `LibraryStorageDialog.svelte`; `library-state.svelte.ts` owns assets, server-side query/filters/pagination, storage, selection and three-concurrent direct uploads. Cards show a lazy CSS-scaled `/api/v1/attachments/{id}` preview for raster kinds and a file icon otherwise; the detail drawer traps focus through the design-system dialog, restores focus to the invoking card, closes on Escape and becomes a bottom sheet on mobile. Empty, loading, error, no-results and trash-empty states are distinct. The storage dialog reports Library bytes/objects, trash bytes, all-attachment bytes/objects and the unchanged limits, with empty-trash and remove-unused actions.
- **E — Composer reuse and source actions.** "Add from library" in the tools menu and `AddFromLibraryDialog.svelte` search live non-trashed assets, multi-select up to the remaining eight-file limit, and add reference-only chips with `source: 'library'`. `removePendingAttachment` never deletes a Library-sourced attachment; a legacy chip with no source treats `409 attachment_in_use` as already saved and drops the chip. `useLibraryAsset` attaches to the selected chat or a blank composer without persisting an empty conversation. The research card has an idempotent "Save to Library" that reports Saved vs Already in Library. The detail shows "Open source chat" when provenance exists and "Source chat deleted" otherwise.
- **F — Lifecycle, storage and GC integration.** A six-hour in-process tick purges trashed assets older than 30 days and repeats the message-referenced repair; startup also runs one repair and one retention purge. Trashed bytes count toward storage until purged. Purge removes an attachment row and blob only when no message references it; a failed blob delete leaves an orphan for startup reconcile. The Library storage dialog's "Remove unused attachments" calls the M002 GC, which cannot remove a Library row. The Library page uploads without a conversation; a failed Library registration leaves the M002 upload to the TTL sweep and never claims the file was saved.
- **G — Tests, documentation and closure.** Store tests for the schema-19 → 20 fixture, both backfills, repeated no-op, provenance nulling, RESTRICT, idempotent capture, search escaping/Unicode, favorites, trash/restore, message-referenced vs library-only purge, empty trash, expiry and storage sums. Server tests for save idempotency/status codes, generated-origin derivation, filters/search/pagination, favorite, trash/restore/purge, storage, DELETE conflict, capture on `begin_run`, repeated send and the generated helper. Web tests for route parsing, view/query serialization, state transitions, upload batch errors, chip source behavior, Use in chat, storage rows and plain-text title safety. Browser specs for upload/search/filter/favorite/storage, capture/reuse/purge/message survival, generated-report save and keyboard/mobile drawer. Documentation: new `architecture/library.md`; updates to `architecture/attachments.md`, `architecture/conversation-storage.md`, `architecture/supported-features.md`, `README.md` and `docs/local-operations.md`.

## Requirements and evidence

| Requirement (plan §12) | Evidence |
|---|---|
| 1. A sent file appears once with filename/kind/size/source; a research PDF appears as a generated PDF with its report title. | Store `library_capture_favorite_trash_purge_and_storage_are_reference_safe` (two sends, one asset, spreadsheet kind, exact filename) and `library_migration_applies_over_a_populated_schema_nineteen_replica` (generated PDF title, run link). Server `library_capture_keeps_sent_files_and_blocks_attachment_delete` and `library_generated_capture_helper_and_route_agree`. Browser `library.spec.ts` test 2 asserts one API row and the source chat; test 3 asserts `origin=generated`, title and run link. |
| 2. Lists, searches (including Unicode), filters by kind/origin/favorite, paginates, shows image thumbnails and downloads non-images as attachments. | Store/server tests cover wildcard escaping, Unicode, kind/origin/favorite filters and limit/offset. Web `library.test.ts` covers query serialization and raster-only previews. Browser test 1 uploads an image, PDF, CSV and `报告-总结-*.pdf`, searches, filters PDFs, favorites and checks the image alt/filename. Download uses the M002 forced-download route (server `attachment_route_accepts_csv_meta_and_storage_round_trip`). |
| 3. Favorite, soft-delete, restore, purge, empty trash; 30-day purge and storage numbers are honest. | Store `library_capture_favorite_trash_purge_and_storage_are_reference_safe` and `library_generated_capture_empty_trash_and_expiry_are_idempotent` (expired sweep, repeated no-op, freed bytes). Server `library_route_lists_filters_trash_restore_and_storage` and `library_route_saves_idempotently_and_maps_errors`. Browser tests 2 and 4 exercise trash/restore/delete-forever/empty-trash; restart run purged a 31-day-old trashed asset. |
| 4. Add from library attaches without re-upload; removing the chip keeps the saved asset. | Server save is idempotent and returns the same row; app-state tests assert no `deleteAttachment` call for Library chips and the eight-file cap. Browser test 2 adds the CSV to a new chat, asserts `Saved` and no upload row, removes the chip, and confirms the Library card survives. |
| 5. Deleting the source chat keeps the asset; deleting the asset keeps a referenced message; attachment DELETE returns 409. | Store test asserts provenance nulling and that purge keeps a message-referenced attachment. Server `library_capture_keeps_sent_files_and_blocks_attachment_delete` asserts the 409 after a chat delete. Browser test 2 deletes the source chat, deletes the asset forever while the second chat keeps it, then downloads the message's attachment with HTTP 200. |
| 6. The M002 GC never removes a live or trashed Library asset; an orphaned upload is still reclaimed. | `prune_unreferenced_attachments`/`delete_unreferenced_attachments` include `NOT EXISTS library_assets`; `message_attachment_references_are_kept_and_block_orphan_deletion` and the Library store tests assert both sides. The pre-existing `storage_summary_and_pruning_retain_referenced_objects` still asserts an unreferenced stale upload is removed. |
| 7. Schema 20 applies over populated schema 19 with no FK violations; both backfills correct and repeatable; no attachment/message/memory lost. | Replica check and store migration test below: `user_version=20`, `foreign_key_check=0`, attachment row hash unchanged, two expected assets, repeated backfill inserts 0. Memory tables are untouched by the additive migration. |
| 8. The Library page is keyboard-usable, responsive and has distinct empty/loading/error/no-results/trash states. | Browser test 4 opens a card with Enter, asserts focus is inside the drawer, closes on Escape and confirms focus returns to the card; mobile capture `08-detail-mobile.png`; the page renders distinct loading/error/empty/no-results/trash-empty blocks; the browser run asserts the no-results and trash-empty copy and the web state test asserts the error state. |
| 9. No non-image served inline; no title/filename becomes a path or HTML; no cloud request. | `read_attachment` keeps inline only for image kinds; Library detail and cards render titles as text. Web `library-card.test.ts` renders `<img src=x onerror=…>` as text and asserts no `<img>`/`<b>`; the preview URL uses `encodeURIComponent(attachment_id)`. No Library code fetches a remote origin. |
| 10. Existing M002 upload/capability tests pass except the superseded GC assertion; replacement recorded. | `attachments.spec.ts` passes 7/7 with the rewritten storage test: a sent file survives its conversation delete and an unreferenced stale upload is still pruned by the store test. The intentional supersession is recorded below. |

## Verification

Environment: loopback port 4173 is held by an unrelated `ssh` process on this machine, so every Playwright command used `EGGUI_E2E_PORT=4273`; the mock provider stayed on its default 4174. Rust commands ran with `CARGO_NET_OFFLINE=true` because the crates.io index is unreachable. The browser server was built from the final `web/dist`.

```text
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
  passed (no output)

cargo clippy --workspace --all-targets -- -D warnings
  passed (no warnings)

cargo test --workspace --all-targets -- --test-threads=1
  eggui-core unittests: 11 passed; 0 failed
  eggui-integrations unittests: 25 passed; 0 failed
  eggui-server unittests: 311 passed; 0 failed
  eggui-store unittests: 123 passed; 0 failed
  total 470 passed; 0 failed

cargo test -p eggui-store library -- --test-threads=1
  3 passed; 0 failed (120 filtered)

cargo test -p eggui-server library -- --test-threads=1
  4 passed; 0 failed (307 filtered)

npm --prefix web run check
  svelte-check found 0 errors and 0 warnings

npm --prefix web run test
  45 files passed; 510 tests passed

npm --prefix web run build
  built (vite; 1,558 kB main chunk warning only)

EGGUI_E2E_PORT=4273 npx playwright test
  clean data directory: 77 passed (3.1m)
  restored schema-19 fixture: 77 passed (2.8m)
  restart after an expired trashed asset was purged: 77 passed (2.9m)
```

Observed non-reproducible failures (reported, not hidden):

- The first full clean run recorded `76 passed / 1 failed`: `ui-milestones.spec.ts` "the sixth link from one widget within a minute is refused and displayed" timed out in the sandboxed widget link counter. The same spec passed 14/14 in isolation immediately afterwards. This is the same pre-existing widget-sandbox flake recorded by the Scheduled Tasks M001 closure; no Library code path is involved.
- A restart-gate attempt recorded `76 passed / 1 failed`: `plugins.spec.ts` "fixture plugin renders a sandboxed widget, survives reload, and falls back after removal" saw the pre-existing `Framing 'http://127.0.0.1:4175/' violates … frame-ancestors 'none'` console message. This is the same widget-sandbox flake recorded by the Scheduled Tasks M001 closure; it passed in the migrated run and in isolation.
- The first restart-gate attempt recorded `71 passed / 3 failed`: two were test-isolation defects introduced by this milestone's durable Library (fixed filenames colliding with assets from an earlier gate run on the same data directory) and one was the same widget flake. The Library and attachment specs were changed to use a per-run token and to wait for the chip before sending; both then passed on the reused data directory and on the clean gate (77 passed each).

The full gate was run three times with the final code:

1. **Clean data directory.** Both `target/e2e-data` and `target/e2e-config` were removed before the run; the server created schema 20 from scratch. 77 passed (3.1m). Afterwards `user_version=20` and `PRAGMA foreign_key_check` was empty.
2. **Restored schema-19 fixture.** The fixture described under Migration impact was copied back to `target/e2e-data` with `user_version=19`, 12 attachments and the two message references. The gate migrated it on startup: 77 passed (2.8m). Afterwards `user_version=20`, `foreign_key_check=0`, and the fixture Library assets were still present with their conversation provenance nulled by the setup cleanup.
3. **Restart after an expired trashed asset.** A 31-day-old trashed asset was purged by a normal server start (row, attachment and blob gone; `GET` 404), then the full gate ran on that data directory: 77 passed (2.9m). That directory also carried Library assets from the earlier gates, which is why the Library specs use a per-run token rather than assuming an empty Library.


## Migration impact

Schema 20 is additive. The populated-replica check ran against a schema-19 copy of the fixture (`user_version=19`, 2 conversations, 12 attachments, 2 `message_attachments`, 5 `run_events`, `foreign_key_check=0`):

```text
apply 0020_library_assets.sql:
  user_version=20; foreign_key_check=0; 4 indexes; 2 library rows
  attachment rows before == after (SHA-256 of the ordered metadata: eda07c2e4ffc7286)
  fixture-csv  uploaded  spreadsheet  résumé-данные.csv       conversation fixture-conv, message fixture-m1
  fixture-pdf  generated pdf          Fixture Academic Research Report  conversation fixture-conv, run fixture-run
repeat both backfill statements:
  inserted 0; library rows 2 → 2; foreign_key_check=0; attachments 12
```

Row counts before and after the replica apply were identical: conversations 2, messages 4, attachments 12, `run_events` 5, memories 0. A real server start on the same schema-19 fixture (no tests running) observed `healthz=200`, `user_version=20`, `foreign_key_check=0`, and the two rows with their provenance intact. After the migrated-gate run, the setup cleanup deleted the conversations and the fixture assets were still present with `source_conversation_id`, `source_message_id` and `source_run_id` null — the intended `ON DELETE SET NULL` behaviour. No attachment, message or memory row was deleted by the migration.

Intentional supersession: the M002 assertion that deleting a conversation frees a sent file no longer holds. A sent file is a Library asset, so the conversation delete keeps both the row and the bytes. The store test `message_attachment_references_are_kept_and_block_orphan_deletion` now asserts asset survival, source nulling, RESTRICT and the purge ordering; `attachments.spec.ts` "storage panel reports usage and a sent file survives its conversation delete" asserts the object count is unchanged and downloads the saved file after every conversation is deleted. A dropped-but-never-sent upload is still reclaimed by `storage_summary_and_pruning_retain_referenced_objects` (the seven-day metadata TTL). The M002 closure record was not edited.

Restart evidence: a trashed Library-only text asset was created through the API, left in trash, and its `deleted_at_ms` moved 31 days into the past. Before restart the row, attachment row and blob existed. After a normal server start (and before any test), `GET /api/v1/library/assets/{id}` returned 404, the Library row and attachment row were gone, the blob file was removed, `user_version=20` and `foreign_key_check=0`. The full browser gate then passed 77/77 on that restarted data directory (3.1m).

## Browser captures

New directory `plans/closure/library/001/`; every file was created by this milestone and no earlier capture was overwritten. The two Settings storage shots formerly written by the M002 storage test now go here as `m002-settings-storage-*` so `plans/closure/attachments/002/` stays historical.

- `01-library-desktop.png` — Library grid with uploaded image/PDF/CSV/Unicode cards and generated research PDFs, filters and header actions.
- `02-storage-desktop.png` — storage dialog with Library, trash, all-attachment numbers and limits.
- `03-library-mobile.png` — 390 px Library grid and header.
- `04-detail-desktop.png` — detail drawer with metadata, source chat, download and actions.
- `05-add-from-library-desktop.png` — composer picker with a saved CSV selected.
- `06-source-deleted-desktop.png` — detail after the source chat was deleted.
- `07-generated-desktop.png` — Generated filter with the research PDF and report title.
- `08-detail-mobile.png` — mobile bottom-sheet detail with the current opaque surface.
- `m002-settings-storage-desktop.png`, `m002-settings-storage-mobile.png` — the M002 Settings storage panel under the new contract.

## Known limits and risks

- By design: no image generation, OCR/full-text extraction, folders/rename/tags/sharing, cloud-drive connectors, public links, multi-file zip download, in-app PDF preview, chart/widget/image export as assets, portable Library export/import, or a second quota.
- Image previews load the full object (up to 25 MiB) with lazy loading and CSS scaling; there is no thumbnail transcode.
- Deleting an asset while a download is in flight may truncate the response after the row is gone; M001 does not add a download lock.
- A failed blob delete leaves an orphan file for the startup reconcile; the database reference is removed first, never the reverse.
- Generated-report capture is best-effort after the terminal event. A failed insert is recovered by the card's "Save to Library" or by the full import backfill; the startup repair intentionally scans only message-referenced assets.
- Library metadata and bytes are excluded from portable export (format 7 stays). Importing a bundle needs the local attachment objects for message references; Library rows are then rebuilt from the imported messages/events. Library assets are durable storage and are not cleared by an import `replace`, so they survive a conversation-dataset replacement.
- The browser e2e Library specs use per-run filename tokens because Library is durable across runs by design; fixed names would collide with earlier evidence runs on the same data directory.
- `ui-milestones.spec.ts` and `plugins.spec.ts` retain their pre-existing widget-sandbox flakes (link counter timeout and a `frame-ancestors` console message). Both passed in the final clean, migrated and restart gates; neither is related to Library.

## Recommendation

**closed**. Schema 20, capture, reference safety, the API, the page, composer reuse, storage/GC, tests, documentation and this record are complete. Hand off to Attachments M003 with schema 20 frozen and the attachment reference contract extended.
