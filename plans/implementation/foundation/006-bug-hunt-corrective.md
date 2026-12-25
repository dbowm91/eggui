# Foundation M006 — Bug-hunt corrective: restore bounds, pet quota, pending-aware deletion, coding host pre-ACK drain, and web state races

Status: **closed**, 2026-12-26. Implementation commit: `4721ad94237839eaed8c411f6d69fbfe176a9ed5`; closure: [006-status](../../closure/foundation/006-status.md). Repository baseline: `e356fbb` on `feat/auto-20261224-ac618ae5` (current tree equals cycle-2 code `499782e` plus docs; unrelated UI commit `8224980` remains separate). The cycle-3 `bugs.md` report was the source for this plan and is removed after plan creation.
Process: [planning process](../../003-planning-process.md). No new ADR. No schema migration and no public API shape change.

## 1. Objective

Correct every confirmed defect found by the cycle-3 bug hunt: backups that exceed the single-account restore entry cap (multi-account and account-root content such as coding/library/space/exports/pets), pet-sheet uploads that bypass the account storage quota, SHA-keyed attachment deletes that ignore in-flight pending publications (GC prune can delete freshly uploaded bytes), a coding host reader that can starve JSON-RPC ACK processing behind a full notification queue, and four web state/UI defects (Library state surviving sign-out, admin quota saved to the wrong account, Library deep-link focus silently failing past the 8-page walk, and clobbered per-bot action busy state).

Primary classes: correctness and data safety — backup/restore symmetry, quota enforcement, concurrency/race safety, session/tenant isolation, and request ownership.

## 2. Readiness and dependencies

- **Hard:** none. All affected crates and web modules exist; no new dependency is required.
- **Interface:** No HTTP route or DTO shape changes. Restore archive `FORMAT_VERSION = 1` stays compatible; backups written by this and previous revisions keep `manifest.json` first (verified in the current writer and the pre-M003 writer history). Pet upload keeps the same request/response shape but can now return the standard `403 quota_exceeded` response when the account storage quota refuses the write.
- **Operational:** Node 22.23.5 at `/opt/homebrew/opt/node@22/bin`; build `web/dist` before Rust gates; use isolated E2E ports 4183–4186 and default `target/e2e-data`/`target/e2e-config`; never touch the unrelated server on ports 4173/4174 (PID 26933). Commit explicit paths only; preserve the 380 pre-existing `plans/closure/**` screenshot entries untouched and never `git add -A`.

## 3. Inspected current-state evidence

Cycle-3 verification confirmed the following source contracts (line references are baseline pre-change):

- Restore/backup: `crates/eggui-server/src/local_ops.rs:20-22` (`MAX_RESTORE_ENTRIES = ATTACHMENT_MAX_OBJECTS * 2 + 2 + 30 = 1,056`), `:270-309` (backup walks every account root), `:408-421` (unbounded tar writer), `:2299-2316` (`extract_archive` global count), `:2455-2512` (layout allowlist), `:2992-3028` (`write_test_archive` manifest-first), `:3244-3252` (single-account near-quota assertion), `:3280-3296` (legacy over-limit refusal); `crates/eggui-server/src/accounts/paths.rs:84-102` (account root includes `coding`, `library`, `space`, `exports`); `crates/eggui-server/src/pets.rs:93-100` (pets under account root). Manifest-first order is present in the original writer (`2714bcf^`).
- Pets/quota: `crates/eggui-server/src/pets.rs:39,107-146,228-310` (no quota call, 16 MiB sheet, slug-derived folder); `crates/eggui-server/src/permissions.rs:423-427` (`ChatUse`); `crates/eggui-server/src/quotas.rs:256-356` (`reserve_storage_replacing`, `measure_account_root` walks the whole account root); `crates/eggui-server/src/main.rs:2809-2815` (pet routes), `:29530-29540` (`test_state`), `:30007-30053` (`set_test_storage_quota`).
- Attachment pending/GC: `crates/eggui-server/src/main.rs:4357-4416` (`delete_known`/`delete_meta`/`delete_record`), `:4476-4533` (`put`), `:4567-4575` (mark then PUT before barrier), `:5600-5700` (`PublicationGuard` owns its mark through cleanup), `:5769-5809` (staged upload), `:5885-5916` (GC prune), `:6156-6205` (HTTP delete), `:12802-12816` (conversation delete); `crates/eggui-server/src/library.rs:257,317`; `crates/eggui-server/src/blob_ops/pending.rs:37-70`; `crates/eggui-server/src/blob_ops/gc.rs:168-215` (`delete_object_with_pending`).
- Coding host: `crates/eggui-server/src/coding/host.rs:76-82` (`EVENT_CHANNEL_CAPACITY = 64`), `:1182`, `:1247-1272` (reader awaits `send`), `:1588-1591` (stale drain), `:1607-1625` (ACK wait before receiver lock), `:1628-1654` (turn pump), `:1716-1808` (`apply_event` terminal methods); `crates/eggui-server/src/coding/host_tests.rs:1337-1461` (flood/close-marker backpressure tests), `:951+` (turn test harness).
- Web state: `web/src/lib/app-state.svelte.ts:2725-2755` (`teardownWorkspace`), `:994-996` (`botActionBusy`); `web/src/lib/library-state.svelte.ts:50-67,81-103,140-178,331` (no `reset`, 8-page focus walk visits at most 216 rows, `LIBRARY_PAGE_SIZE` at `library.ts:36`); `web/src/lib/components/space/SpacePage.svelte:60-71,572-590`; `web/src/lib/components/library/LibraryPage.svelte:24,291-310`; `web/src/lib/components/admin/AdminProviders.svelte:33-39,172-210,283-296`; `web/src/lib/bots-state.svelte.ts:239,526-606,778-812,896-907,987-1116`; `web/src/lib/components/bots/BotsSettings.svelte:58-61,107,118,128,168,177`; panels `BotWakePanel.svelte:23`, `BotModelEditor.svelte:13`, `BotBudgetEditor.svelte:31`, `BotMemoryPanel.svelte:58`, `BotMemoryProposals.svelte:17`; tests `web/src/lib/library-focus.test.ts:79-178`, `web/src/lib/app-state.auth.test.ts:117-140`, `web/src/lib/bots-state.test.ts`, `web/src/lib/components/bots/*.test.ts`.
- Baseline checks (cycle 2): Rust fmt/clippy clean, 2,350 tests passed / 0 failed / 13 ignored; web check 0 errors, 1,488 tests passed, build and asset budget pass; focused E2E 52 distinct tests pass.

## 4. Invariants and non-goals

- Restore must continue to refuse path traversal, duplicate paths, non-file entries, unsupported paths, oversized archives (>16 GiB total), oversized manifests (>4 MiB) and manifest/content mismatches. Backup creation must not become subject to an arbitrary lower file-count failure.
- Format-v1 backup compatibility: archives created before this change must remain restorable; existing single-account near-quota and legacy restore tests must keep passing.
- Pet upload must keep the same validation (empty, 16 MiB, PNG header dimensions) and response shape; only quota refusal is added.
- Pending publication: the 24 h GC TTL, pending mark lifecycle, barrier ordering and rollback cleanup semantics remain. A pending object is never deleted by prune; a publication that fails still cleans up its own object (unless another publication for the same SHA is pending, in which case later GC collects it).
- Host notification channel stays bounded with awaited backpressure and ordered delivery; close markers remain ordered; no unbounded host memory buffering is introduced; existing flood/close-marker tests stay valid.
- Web fixes preserve established UX: chat/Library/Admin/Bots flows, route shapes, focus semantics and no cross-account bleed. No new user-facing features.
- Reviewed non-goals/known limits (not fixed in M006; do not re-report): session-gate fail-open on undeclared future routes (no currently reachable sensitive route), router-process health/metrics listeners, slow-drip provider deadlines, cross-midnight charge day key, plugin metadata override, and the prior M005 known-limits list.

## 5. Expected changes by work package

### WP1 — Server storage: restore bound, pet quota, pending-aware delete (STO-04, STO-05, STO-06)

- **STO-04 (`crates/eggui-server/src/local_ops.rs`):** Replace the single global `MAX_RESTORE_ENTRIES = 1,056` extraction cap with a manifest-aware bound:
  - Keep a hard extraction ceiling `MAX_RESTORE_ENTRIES = 64 * 1024` for entries before/without a manifest, documented as covering any valid manifest capped at 4 MiB (each manifest file entry requires at least the allowed `accounts/<id>/<path>` key plus JSON size/sha256 fields, bounding a valid manifest to well under 64k files).
  - In `extract_archive`, after unpacking the `manifest.json` entry (size already capped at 4 MiB), parse it as `Manifest` and set the archive limit to `min(MAX_RESTORE_ENTRIES, manifest.files.len() + 1)` (the manifest itself plus every declared file); reject as soon as `count` exceeds the effective limit. Reject an extra/undeclared entry before unpacking it; keep duplicate/unsupported/non-file/byte-cap checks. If the manifest is missing or malformed, existing `validate_staged` errors still apply.
  - Because format-v1 backups always write `manifest.json` first, valid backups of any account count/content size restore exactly; an archive with an undeclared extra file is refused at `files.len() + 2` without unpacking the rest.
  - Tests: update `near_quota_archive_restores_all_attachment_pairs` to drop/relax the 1,056 constant assertion while still asserting 1,026 entries and full restore; replace `archive_above_derived_restore_entry_limit_is_refused` with a test building a manifest that declares N files while the tar contains N+1 (rejected with "restore limits", target preserved, no staging/journal); add a multi-account restore test (two accounts via `create_test_account`, plus enough small files under each `accounts/<id>/exports/` that total entries > 1,056) proving backup succeeds and restore succeeds (old cap would refuse); keep legacy single-root and layout validation tests green.
- **STO-05 (`crates/eggui-server/src/pets.rs`):** In `upload_pet`, build the `PetRecord` and serialized `pet.json` before writing, compute the bytes of existing `spritesheet.png` + `pet.json` for the same id (0 when absent), and call `crate::quotas::reserve_storage_replacing(&state, body.len() as u64 + manifest.len() as u64, existing_bytes)` before creating/writing the folder. Hold the returned guard across the folder creation and both writes; return `refusal.response()` on refusal (standard 403 `quota_exceeded`/`quota_unavailable`). On write failure keep existing `storage_error()` behavior. Tests: extend main.rs pet route tests with a quota-refusal case (using `test_state` + `set_test_storage_quota(&state, 0)`, expect 403 with `quota_exceeded` and no folder created) and an in-quota success case (quota large enough, expect 201 and readable sheet); keep the existing owner-brought and invalid-pet tests passing and verify replacing the same pet name does not double-count.
- **STO-06 (`crates/eggui-server/src/main.rs`):** Make SHA-keyed metadata deletion pending-aware:
  - Change `AttachmentStore::delete_meta` so that when `self.backend` is `Some(backend)`, it takes `backend.pending.exclusive().await` around the check-and-delete, checks `backend.pending.is_pending(&backend.account_id, &meta.sha256)`, and returns `Ok(false)` without calling `delete_known` while any publication for that SHA is in flight. When not pending, call `delete_known` while still holding the gate so a new mark cannot slip between check and delete. For local (`backend: None`) accounts keep the existing per-id `delete_shipped` path. Leave `delete_record` unchanged because `PublicationGuard::cleanup` owns its pending mark through rollback cleanup (a blanket check there would leak failed-upload objects; adding a guard there also requires releasing the mark first, which this corrective avoids).
  - This covers GC prune (`attachment_gc`), HTTP `delete_attachment`, conversation delete, `rollback_registered_attachment` and Library purge (`library.rs`) since all use `delete_meta`.
  - Tests: add a regression test using the existing S3/blob test harness in `blob_ops/gate.rs` (or main.rs attachment tests) proving: an old unreferenced content row + object with a pending publication of identical SHA (mark + fresh PUT) is not deleted by prune/`delete_meta` (object remains readable and control row survives); after the mark drops and the new row is published, reads succeed; a later unreferenced delete still removes the object. Also cover the GC prune route path if the existing harness supports it; keep the cycle-2 pending/GC tests passing.

### WP2 — Coding host pre-ACK drain (COD-03)

- **COD-03 (`crates/eggui-server/src/coding/host.rs`):** Change `HostSession::turn` so the sole stdout reader cannot deadlock on a full notification queue while the pump awaits the `turn/submit` ACK:
  - Lock/take the `receiver` before sending `turn/submit` (after the existing stale-event drain) and keep it through the turn. While awaiting the ACK oneshot with the existing `TURN_SUBMIT_TIMEOUT`, `tokio::select!` between the reply and `events.recv()`.
  - Buffer pre-ACK `turn/*` notifications in a bounded `VecDeque` of at most `EVENT_CHANNEL_CAPACITY` events; when full, drop the oldest non-terminal event (documented; retained order preserved). Keep the first terminal (`turn/done`/`turn/error`) event in a separate slot so it can never be dropped by overflow; treat a `__host_closed` marker as a closed session and return the existing `closed_error` after forgetting the RPC id. After the ACK yields `active_turn_id`, replay buffered events followed by the terminal (if any) through `apply_event` before entering the normal `select!` pump so existing ordering/usage/progress behavior is preserved.
  - Do not change the reader's awaited `send` backpressure or the close-marker path; the existing flood/close-marker tests must still pass.
  - Tests (`coding/host_tests.rs`): add a regression test where a fake guest emits more than `EVENT_CHANNEL_CAPACITY` `turn/*` notifications before writing the `turn/submit` JSON-RPC ACK (and then a terminal `turn/done`), and assert `turn()` completes quickly (within a few seconds, not the 30 s timeout) with the expected report/progress. Keep `a_guest_notification_flood_blocks_at_the_bounded_queue_and_drains_in_order`, `a_close_marker_queues_behind_a_full_notification_queue` and `shutdown_releases_queued_notifications` unchanged and passing.

### WP3 — Web state and UI (WEB-17, WEB-18, WEB-19, WEB-20)

- **WEB-17 (`web/src/lib/library-state.svelte.ts`, `web/src/lib/app-state.svelte.ts`):** Add `LibraryState.reset()` that bumps `requestToken` and `focusToken` (invalidating in-flight `load`/`loadMore`/`focusAsset`), resets all reactive fields (assets/storage/view/loading/loadingMore/error/hasMore/selectedId/busyId/uploads/focusId/focusMissing/focusBusy and the WEB-19 pinned selection), and optionally guards in-flight upload completions by a generation counter so a signed-out upload cannot call `load()` into the next account. Import `libraryState` in `app-state.svelte.ts` and call `libraryState.reset()` inside `teardownWorkspace()`. Tests: add a library-state reset test with a deferred `load()` resolving after reset (state stays empty, `loading` false), and extend `app-state.auth.test.ts` to seed `libraryState` (assets/storage/selection/view/focus/uploads), sign out, and assert all cleared; add `libraryState.reset()` to that spec's `beforeEach`.
- **WEB-18 (`web/src/lib/components/admin/AdminProviders.svelte`):** Track the account whose quota was actually loaded (`quotaTargetId`) in a state field; `loadQuota` clears the loaded flag at start and, on success, sets `quotaTargetId` + `quotaLoaded`. `saveQuota` must write to `quotaTargetId` (never re-read the editable input). Only show/enable the quota save form while `quotaLoaded && quotaAccountId.trim() === quotaTargetId` (editing the Account ID hides the form until Load quota is pressed again) and show the loaded account id near the form. Keep the success notice compatible with existing expectations. Tests: add a focused `AdminProviders` component test (or extend an existing admin test) that loads quota for account A, edits the Account ID to B, asserts the Save form is hidden and no save targets B; loading B then saving targets B; keep `npm run check` clean.
- **WEB-19 (`web/src/lib/library-state.svelte.ts`):** Fix deep-link focus beyond the 8-page walk. Add a reactive pinned selection (`selectedAsset`) used by the `selected` getter as a fallback when `selectedId` is not in `assets`. `focusAsset` keeps the already-fetched target: after the page walk, if the target is in `assets` clear the pin, otherwise set the pin to the fetched asset; `select`, `setView`, `trash`, `restore`, `purge` and `reset` clear/update the pin, and `toggleFavorite` updates the pin when it matches. `load()` must not clear a pinned selection for the same id. Tests in `library-focus.test.ts`: a target beyond the 8-page walk still sets `selectedId` and `selected?.id` to the target (with `focusMissing` false) and renders the detail if practical; existing found-in-list/trashed/not-found/clear-focus tests stay green.
- **WEB-20 (`web/src/lib/bots-state.svelte.ts`, bot components, `app-state.svelte.ts`):** Serialize bot lifecycle actions instead of allowing a clobbered single busy string: add an early guard (`if (this.actionBusy) return false/[]/null` as appropriate) to every action that sets `actionBusy` (`runAction`, `wakeBot`, `dreamBot`, `rename`, `create`, `applyMemoryProposal`, `rejectMemoryProposal`, `bulkApplyMemoryProposals`, `bulkRejectMemoryProposals`, `setWakeCap`, `setDreamHour`, `setOwnerContextEnabled`, `setModel`; bulk guards compare any busy, not `=== botId`). Update every component busy check from `app.botActionBusy === bot.id` to "any action busy" (`app.botActionBusy !== ''`) for the bot action buttons/panels (`BotsSettings`, `BotWakePanel`, `BotModelEditor`, `BotBudgetEditor`, `BotMemoryPanel`, `BotMemoryProposals`) while keeping the `'create'` label logic. Keep `app.botActionBusy` as the public string getter. Tests: add a two-bot deferred-action test in `bots-state.test.ts` proving a second bot action is rejected/no-op while the first is in flight and the busy flag clears only after the first finishes; add/extend a `BotsSettings` component test asserting another bot's controls and New bot are disabled while one bot action is busy; update any existing tests relying on per-bot-only disabling.

### WP4 — Verification, docs and closure

Run focused tests per package, then all web/Rust gates, focused Chromium E2E specs, update docs/closure, commit explicit paths and push. `bugs.md` is deleted before implementation begins; closure records map every finding ID to code/tests/evidence.

## 6. Ordered work packages

1. **WP1 Storage** — STO-04 restore bound/tests, STO-05 pet quota/tests, STO-06 pending-aware `delete_meta`/test; run focused `eggui-server` local-ops/pets/gc/attachment tests.
2. **WP2 Coding** — COD-03 pre-ACK drain/bounded buffer + pre-ACK flood regression; run `cargo test -p eggui-server coding::` (all host tests including flood/close-marker).
3. **WP3 Web** — WEB-17/18/19/20 implementations and focused Vitest specs; run `npm run check` and focused `npm run test -- <spec>`.
4. **WP4 Gates/docs/closure** — full web suite/check/build/asset-budget/client-types, Rust fmt/clippy/workspace tests, focused Chromium E2E (redirecting evidence writes to `/tmp` and cleaning temp copies), update docs/plan/registry/closure, commit explicit paths, push, then decide whether cycle 4 is warranted (stop after at most 5 cycles or when no bugs are found).

## 7. Crash, cancel, error, and concurrency semantics

- Restore: archive extraction remains bounded in bytes and entries; a manifest-declared count is checked as soon as the manifest entry is read; an extra/undeclared entry is refused before unpacking; malformed/missing manifests still fail validation; no partial data is installed and the journal/rollback behavior is unchanged.
- Pet upload: the storage reservation lock is held across measurement and writes; refusal writes nothing and creates no folder; a failed write leaves the reservation dropped and any partial files accounted; same-id replacement subtracts the old two files from the projected total. Concurrent account writes serialize on `storage_quota_lock` just like other bounded writes.
- Attachment deletion: pending marking and SHA-count/delete are serialized by the pending gate; an in-flight publication (marked before PUT, released only after publication or cleanup) cannot have its object deleted by GC prune/HTTP/conversation/Library deletion. Rollback cleanup that owns a pending mark still deletes its own object via `delete_record`.
- Coding host: the notification queue remains bounded and backpressured; the turn pump drains it during the ACK window into a bounded pre-ACK buffer, preserving order and never dropping a terminal event; a closed host during ACK returns the existing closed error and forgets the RPC waiter. No deadlock/timeout from a pre-ACK notification flood.
- Web: reset and request tokens invalidate in-flight Library work on sign-out; admin quota save is bound to the loaded account snapshot and the form hides if the input diverges; deep-link focus keeps the fetched asset even when it is outside loaded pages; bot actions are serialized so a second action cannot clobber or re-enable the first's controls.

## 8. Migration and compatibility

- No database schema migration; no route/DTO change; no new dependency.
- Restore format: `FORMAT_VERSION = 1` unchanged; backup layout unchanged; archives written by older revisions (manifest-first) remain restorable; the new extraction logic accepts any manifest-complete file count under the 64k ceiling and still refuses extra files, traversal, duplicates, non-files, unsupported paths, oversized manifest and total bytes.
- Pet upload: clients see the same success body/status; quota-refused requests return the existing standard `403` quota error shape.
- Coding host protocol unchanged; only the host-side pre-ACK buffering changes; event ordering/usage/progress remains.
- Web: no persisted state change; `libraryState.reset()`, component UI changes, and bot busy serialization are client-only.
- Docs: update only wording affected by restored backup limits and attachment/GC semantics if present; add closure evidence and plan/registry updates.

## 9. Focused and broad tests

- Rust focused: `cargo test -p eggui-server local_ops::tests` (restore/bound/multi-account tests), focused `pets`/`pet_route` tests, focused `blob_ops`/attachment pending tests, `cargo test -p eggui-server coding::` (host flood/pre-ACK tests). Add a regression test for every finding (STO-04, STO-05, STO-06, COD-03).
- Web focused: `npx vitest run web/src/lib/library-focus.test.ts web/src/lib/library-state.test.ts web/src/lib/app-state.auth.test.ts web/src/lib/bots-state.test.ts web/src/lib/components/bots/bots-settings.test.ts web/src/lib/components/admin/AdminProviders.test.ts` (as paths exist), then `npm run check` and `npm run test`.
- Broad: `npm run check`, `npm run test`, `npm run build`, `npm run asset-budget`, `npm run check:client-api-types`; `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --all-targets --locked -- --test-threads=1`.
- E2E focused Chromium on isolated ports 4183–4186 after WAL checkpoint, using temp evidence-redirected copies for specs that write `plans/closure/**` (e.g. library/space/bots/admin specs touched by the web fixes); do not leave temp specs or evidence changes outside `/tmp`.

## 10. Verification commands

```bash
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
cd /Users/davidbowman/projects/eggui/.worktrees/feat-auto-20261224-ac618ae5
# focused while iterating
cargo test -p eggui-server local_ops::tests -- --test-threads=1
cargo test -p eggui-server pet -- --test-threads=1
cargo test -p eggui-server blob_ops -- --test-threads=1
cargo test -p eggui-server coding:: -- --test-threads=1
cd web && npm run check && npm run test && npm run build && npm run asset-budget && npm run check:client-api-types && cd ..
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
```

E2E (after WAL checkpoint; never kill PID 26933 on 4173/4174):

```bash
sqlite3 target/e2e-data/accounts/76f6fb30-a518-4e93-90f8-a8a0ed7ea041/eggui.sqlite3 'PRAGMA wal_checkpoint(TRUNCATE);' >/dev/null
cd web
EGGUI_E2E_PORT=4183 EGGUI_MOCK_PROVIDER_PORT=4184 EGGUI_WIDGET_PORT=4185 EGGUI_FIXTURE_PLUGIN_PORT=4186 EGGUI_E2E_STATE_PATH=./e2e/.auth/state-4183.json npx playwright test --project=chromium e2e/<spec>.spec.ts --reporter=line
```

## 11. Docs

- Update `docs/hosting-deployment.md` and/or `architecture/attachments.md` only where they state restore entry limits, GC pending semantics, or pet storage quota behavior; keep wording accurate for the new manifest-declared bound and pending-aware `delete_meta`.
- Add `plans/closure/foundation/006-status.md` with an eight-finding requirements-to-evidence matrix, exact gate commands/counts, focused E2E results, known limits, and recommendation.
- Update `plans/implementation/foundation/006-bug-hunt-corrective.md` status with the implementation commit/evidence and update `plans/registry.md` Foundation row.
- Delete `bugs.md` after plan creation (already done in this step).

## 12. Acceptance

1. STO-04: a backup of two accounts plus account-root content exceeding 1,056 entries restores successfully; a manifest-complete archive of any valid size under the ceiling restores; an archive with an undeclared extra entry is refused as over the restore limit; traversal/duplicate/allowlist/legacy tests still pass.
2. STO-05: with a storage quota configured, an over-quota pet upload returns 403 `quota_exceeded` and writes no folder; an in-quota upload returns 201 and is readable; replacing the same pet name does not overcount; existing pet validation/owner tests pass.
3. STO-06: GC prune (and `delete_meta` generally) does not delete a bucket object/control row while a same-SHA publication is pending; after the publication completes reads succeed; unreferenced deletion after TTL still works; upload rollback cleanup still removes failed objects; existing pending/GC tests pass.
4. COD-03: a guest emitting more than 64 pre-ACK notifications completes `turn()` promptly with ordered events/terminal result; existing flood/backpressure and close-marker tests pass unchanged.
5. WEB-17: sign-out clears Library assets/storage/selection/uploads/focus and invalidates in-flight loads; next account never sees previous account's assets; teardown tests pass.
6. WEB-18: editing the Account ID after loading quota hides the save form and cannot write to the new account; saving after loading B targets B; component/check tests pass.
7. WEB-19: deep-link focus for a file beyond the 8-page walk selects and renders the fetched asset (not silently empty); existing focus tests pass.
8. WEB-20: a second bot action cannot start while any bot action is busy; all bot action controls disable while busy; the first action's busy state survives another bot's completion; tests pass.
9. Full web gates, Rust fmt/clippy/test, focused Chromium E2E pass; closure record written; changes committed/pushed explicitly without closure screenshots; cycle decision recorded (continue up to 5 cycles or stop when no bugs found).

## 13. Stop conditions

- Stop if restore compatibility would require changing `FORMAT_VERSION` or breaking archives whose manifest is not first; report the compatibility constraint instead.
- Stop if pending-aware deletion cannot be implemented without weakening rollback cleanup or requiring a schema/control-plane change; propose a bounded design before proceeding.
- Stop if the coding host fix would require abandoning the bounded notification channel or changing the host protocol/close-marker ordering; report the tradeoff.
- Stop if a web fix requires changing an established UX contract not stated here (e.g. allowing concurrent bot actions or changing quota form flow beyond hiding save after input edit); record the decision.
- Stop if new failures appear outside the plan; record them separately instead of masking.

## 14. Closure evidence and handoff

Write `plans/closure/foundation/006-status.md` with an eight-finding requirements-to-evidence matrix (STO-04, STO-05, STO-06, COD-03, WEB-17–WEB-20), exact commands/results, focused E2E results, known risks, and recommendation. Keep the cycle-2 closure commit `e356fbb` and unrelated UI commit `8224980` history intact; commit explicit paths only (never stage `plans/closure/**` screenshots), push to `origin feat/auto-20261224-ac618ae5`, then decide whether cycle 4 is warranted (up to 5 cycles or until no bugs discovered).
