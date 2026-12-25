# Foundation M006 — Bug-hunt corrective: restore bounds, pet quota, pending-aware deletion, coding host pre-ACK drain, and web state races

Status: **closed**, 2026-12-26. No schema or export-format bump; no HTTP route or DTO shape change. Implementation commit: `4721ad94237839eaed8c411f6d69fbfe176a9ed5` on `feat/auto-20261224-ac618ae5` (baseline `e356fbb`; separate prior tabs/agents UI work at `8224980` kept intact). Pre-existing modified and untracked screenshots under `plans/closure/**` (380 entries) were neither changed nor claimed by this work.

Plan: [006-bug-hunt-corrective](../../implementation/foundation/006-bug-hunt-corrective.md). Roadmap: [foundation roadmap](../../subsystems/foundation-roadmap.md). Bug register: `bugs.md` (cycle-3 report; removed after plan creation per process).

## What changed

| Work package | Change and evidence |
|---|---|
| WP1 — Restore bound (STO-04) | `local_ops.rs` `MAX_RESTORE_ENTRIES = 64 * 1024` (`:27`) is the pre-manifest hard ceiling; `extract_archive` (`:2283`) parses the manifest-first entry (already capped at 4 MiB), sets the effective limit to `min(MAX_RESTORE_ENTRIES, manifest.files.len() + 1)`, and refuses undeclared extra entries before unpacking them while keeping duplicate, unsupported-path, non-file and 16 GiB byte-cap checks. Tests: `archive_with_undeclared_extra_entry_is_refused_over_the_manifest_bound` (`:3310`, including a same-count undeclared swap), `backup_restores_multi_account_roots_above_the_old_entry_cap` (`:3354`, two accounts with 540 `exports/` files each, 1,084 entries > the old 1,056 cap, full backup/restore readback), and the updated near-quota test still asserting 1,026 entries and full restore. Docs: `docs/local-operations.md`. |
| WP1 — Pet storage quota (STO-05) | `pets.rs` adds `existing_pet_bytes` (`:170`) and `upload_pet` (`:310`) serializes `pet.json` before writing, reserves sheet plus manifest bytes via `quotas::reserve_storage_replacing` (subtracting the same-id existing two files) before folder creation, holds the guard across both writes, and returns the standard `403` quota refusal response. Tests: `the_pet_route_refuses_an_upload_over_the_storage_quota` (`main.rs:58561`, `quota_exceeded`, no pets folder), `the_pet_route_accepts_an_in_quota_upload_and_replaces_without_double_counting` (`main.rs:58591`, 201, readable sheet, same-name replacement at a one-copy-plus-half quota leaves exactly one copy). Docs: `architecture/bots.md`. |
| WP1 — Pending-aware deletion (STO-06) | `main.rs` `AttachmentStore::delete_meta` (`:4409`) holds the pending registry's exclusive gate for bucket-backed accounts, returns `Ok(false)` while a same-SHA publication is pending, and calls `delete_known` under the gate otherwise; the local (`backend: None`) path and `delete_record` (owned by `PublicationGuard` rollback cleanup) are unchanged. Test: `pending_publication_protects_a_shared_sha_object_from_prune_and_delete_meta` (`:32165`) covers aged-row GC prune with a pending same-SHA mark, object/control-row survival, publication reads, direct `delete_meta` skip while re-marked, and final unreferenced deletion after the mark drops. Docs: `architecture/attachments.md`. |
| WP2 — Coding host pre-ACK drain (COD-03) | `coding/host.rs` adds `is_terminal_event` (`:111`) and reworks `HostSession::turn` (`:1626`) to hold the notification receiver across the `turn/submit` ACK wait and `select!` between the reply, `events.recv()` and the existing deadline. Pre-ACK notifications buffer in a `VecDeque` bounded at `EVENT_CHANNEL_CAPACITY` (oldest non-terminal dropped on overflow, arrival order preserved) with the first terminal event in a separate never-dropped slot; `__host_closed`/channel close forgets the waiter and returns `closed_error`, and buffered events plus terminal replay through `apply_event` before the normal pump. Reader awaited backpressure and close-marker ordering are unchanged. Test: `a_pre_ack_notification_flood_is_drained_during_the_submit_ack_wait` (`host_tests.rs:1509`, 100 pre-ACK notifications then ACK and terminal; completes in 0.07s with ordered suffix, usage, final progress and live session). |
| WP3 — Web state and UI (WEB-17) | `library-state.svelte.ts` adds `reset()` (`:85`) that bumps request/focus tokens and the upload generation and clears assets/storage/view/loading/error/selection/uploads/focus and pinned selection; upload completions/progress are generation-guarded and `loadMore` clears loading only for its token. `app-state.svelte.ts:2744` calls `libraryState.reset()` in `teardownWorkspace()`. Tests: `library-state.test.ts:211` (deferred load resolving after reset leaves state empty), `:255` (signed-out upload neither saves nor loads), and `app-state.auth.test.ts:85` with sign-out teardown assertions for every Library field. |
| WP3 — Admin quota snapshot (WEB-18) | `AdminProviders.svelte` tracks `quotaTargetId` (`:41`) and `quotaMatchesInput` (`:42`); `loadQuota` clears then snapshots the loaded target (`:184`, `:192`); `saveQuota` writes only `quotaTargetId` (`:204`) and the save form plus loaded-account hint appear only while the editable input matches (`:297`–`:303`). Test: `admin-providers.test.ts:53` loads A, edits to B (save hidden, hint shown), loads B, saves and asserts the write targets B. |
| WP3 — Library deep-link pin (WEB-19) | `library-state.svelte.ts` adds pinned `selectedAsset` (`:60`) used by the `selected` getter when `selectedId` is outside loaded pages; `focusAsset` pins the fetched asset when the 8-page walk stops short (`:210`); `select`, `setView`, `trash`, `restore`, `purge`, `reset` and `toggleFavorite` update or clear the pin, and `load()` keeps a pin until the pages carry the row. Test: `library-focus.test.ts:180` exercises a target beyond nine loaded pages, asserts selection/getter, refresh preservation, same-id select and drop on another select. |
| WP3 — Bot action serialization (WEB-20) | `bots-state.svelte.ts` adds early any-busy guards to every lifecycle action and both bulk proposal actions (`:526`, `:544`, `:781`, `:799`, `:858`, `:901`, `:994`, `:1015`, `:1036`, `:1058`, `:1115`; bulk guards compare any busy), so a second action returns `false`/`null` without clobbering `actionBusy`. All bot controls derive busy from any active action (`BotsSettings.svelte:58,107,118,128,168,177`; `BotWakePanel.svelte:23`; `BotModelEditor.svelte:13`; `BotBudgetEditor.svelte:31`; `BotMemoryPanel.svelte:58`; `BotMemoryProposals.svelte:17`), keeping the `Creating…` label. Tests: `bots-state.test.ts:323` (two-bot deferred action, create rejected while busy, busy cleared only by the first) and `bots-settings.test.ts:158` (New bot and another bot's Pause/Retire/Wake controls disabled while busy). |

## Requirements-to-evidence matrix (plan §12)

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | STO-04: multi-account archive over 1,056 entries restores; manifest-complete archives restore; undeclared extra refused; traversal/duplicate/allowlist/legacy tests pass | **Met.** `local_ops.rs:2283`, tests `:3310` and `:3354`; focused `local_ops::tests` 31 passed; full workspace suite confirms. |
| 2 | STO-05: over-quota pet upload returns 403 `quota_exceeded` and writes no folder; in-quota returns 201 and reads; replacement does not double-count; existing pet tests pass | **Met.** `pets.rs:170,310`; `main.rs:58561,58591`; focused pet route tests 4 passed. |
| 3 | STO-06: GC prune/`delete_meta` preserves bucket object and control row while same-SHA publication pending; reads succeed after publication; unreferenced delete after mark still removes; rollback cleanup preserved; existing pending/GC tests pass | **Met.** `main.rs:4409`; test `:32165`; focused regression 1 passed and `blob_ops` 49 passed. |
| 4 | COD-03: guest emitting more than 64 pre-ACK notifications completes `turn()` promptly with ordered events/terminal; existing flood/backpressure and close-marker tests pass unchanged | **Met.** `coding/host.rs:111,1626`; test `host_tests.rs:1509` (0.07s); focused `coding::` 159 passed, 3 ignored; the three existing flood/close-marker tests unchanged and passing. |
| 5 | WEB-17: sign-out clears Library assets/storage/selection/uploads/focus and invalidates in-flight loads; next account cannot see stale state; teardown tests pass | **Met.** `library-state.svelte.ts:85`, `app-state.svelte.ts:2744`; tests `library-state.test.ts:211,255` and `app-state.auth.test.ts:85` plus teardown assertions. |
| 6 | WEB-18: editing Account ID after load hides save and cannot write to the new account; saving after loading B targets B; checks pass | **Met.** `AdminProviders.svelte:41,42,184,192,204,297`; test `admin-providers.test.ts:53`. |
| 7 | WEB-19: deep-link beyond the 8-page walk selects and renders the fetched asset instead of silently empty; existing focus tests pass | **Met.** `library-state.svelte.ts:60,210`; test `library-focus.test.ts:180`; existing focus tests green in the full web suite. |
| 8 | WEB-20: a second bot action cannot start while any bot action is busy; all bot action controls disable while busy; first busy survives another bot's completion; tests pass | **Met.** `bots-state.svelte.ts` guards; component any-busy derived values; tests `bots-state.test.ts:323`, `bots-settings.test.ts:158`. |
| 9 | Full web/Rust gates, focused Chromium E2E pass; closure written; changes committed/pushed explicitly without closure screenshots; cycle decision recorded | **Met.** Results below; implementation commit `4721ad94237839eaed8c411f6d69fbfe176a9ed5`; this record, plan status, registry and behavior docs follow in the closure/docs commit; cycle 4 proceeds under the owner's instruction. |

## Verification gates

| Command | Recorded result |
|---|---|
| `cargo fmt --all -- --check` | pass, exit 0 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass, exit 0 |
| `cargo test --workspace --all-targets --locked -- --test-threads=1` | pass — 10 binaries: **2,355 passed, 0 failed, 13 ignored**, exit 0 (log `/tmp/cycle3-workspace-tests.log`) |
| Focused Rust during implementation | `local_ops::tests` 31 passed; `pet` 4 passed; pending regression 1 passed; `blob_ops` 49 passed; `coding::` 159 passed, 3 ignored; `cargo check` and scoped clippy passed (all re-covered by the full workspace run) |
| `npm run check` (in `web`) | pass — svelte-check 0 errors, 0 warnings; `check:client-api-types` clean |
| `npm run test` (in `web`) | pass — **156 test files, 1,494 tests** (was 155 files / 1,488 tests; +6 cycle-3 regressions) |
| `npm run build` (in `web`) | pass — built in 6.25s, exit 0 |
| `npm run asset-budget` (in `web`) | PASS |
| `npm run check:client-api-types` (in `web`) | pass, exit 0 |
| Focused Chromium E2E — library, bots, bots-m030, bot-memory-line, admin-console, auth, pets on isolated ports 4183–4186 (state `./e2e/.auth/state-4183.json`) | pass — **42 passed (5.5m)**, exit 0 (log `/tmp/cycle3-e2e.log`). Specs that normally write `plans/closure/**` ran from temporary copies redirecting evidence to `/tmp/cycle3-e2e`; temp copies and evidence directory removed. |

## Migration and compatibility

- No database schema migration, no route or DTO shape change, no new dependency.
- Restore format `FORMAT_VERSION = 1` and backup layout are unchanged; manifest-first archives from current and earlier writers remain restorable. Manifest-complete archives with any valid file count under the 65,536-entry ceiling restore; undeclared extra entries, missing/malformed/oversized manifests, traversal, duplicates, non-file entries, unsupported paths and archives over 16 GiB are still refused.
- Pet upload keeps the same validation, success shape and status; quota refusal uses the standard `403 quota_exceeded` response, and same-id replacement subtracts the existing sheet and manifest bytes.
- Coding host protocol is unchanged; only host-side pre-ACK buffering was added, keeping the bounded channel, awaited backpressure and ordered close markers.
- Web changes are client-only with no persisted state change; `libraryState.reset()` runs only in workspace teardown.
- Behavior docs updated in the closure commit: `docs/local-operations.md` (manifest-declared restore bound), `architecture/attachments.md` (pending-aware deletion/GC), `architecture/bots.md` (pet sheet and manifest account storage quota).

## Known limits and risks

- Pre-ACK overflow intentionally drops the oldest non-terminal notifications beyond the 64-event buffer while preserving retained order and the terminal event/usage/final report; this is the bounded-memory tradeoff documented in code and plan.
- Pending-publication tracking remains in-process (as in cycle 2); a `SIGKILL` between bucket PUT and catalogue publication remains the documented window with GC's age check as fallback.
- Restore extracts under the 64k hard ceiling until the manifest entry is read; archives whose manifest is not first are still validated by the manifest-complete count and undeclared-entry checks once it is seen. Format-v1 writers always write the manifest first.
- Focused E2E was Chromium only; cross-browser responsive/axe/media suites were not rerun in this cycle.
- The 380 pre-existing `plans/closure/**` screenshot changes remain untouched and uncommitted; `bugs.md` is absent as required after plan creation.

## Recommendation

**closed.** All nine acceptance items are met. The owner's instruction authorizes continuing bug-hunt cycles up to five or until no bugs are found, so cycle 4 proceeds next.
