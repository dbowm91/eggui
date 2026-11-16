# Bots M010 — Identity and lifecycle corrections: closure record

Status: **closed**, 2026-11-14. The bot's model binding is explicit and
owner-visible: the owner can see and change the pair a wake will use, a half pair
or an unknown connection is refused, a bot with no binding still skips its wake
with `no_model`, a rename supersedes the previous live profile note instead of
appending, and the generic conversation delete refuses a bot conversation so the
bot delete route remains the only path that stops the workspace and removes its
files. No schema change.

Plan: [010-model-binding-and-identity-corrections](../../implementation/bots/010-model-binding-and-identity-corrections.md).
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
ADR: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).

## What changed

| Area | Change |
|---|---|
| Record and route | `BotRecord` exposes `model_connection_id`/`model_id` (nullable). `PATCH /api/v1/bots/{id}` accepts the pair: both set, both `null` to clear, or both omitted to leave it. A half pair or a model id outside 1–200 characters is `invalid_model_binding`; an unknown connection is `connection_not_found`; no live discovery is required. |
| Delete guard | `DELETE /api/v1/conversations/{id}` refuses a bot conversation with 409 `bot_conversation_locked` and a sentence pointing at the bot delete action. The bot delete route still stops the workspace and removes its files. |
| Rename | `set_bot_name` supersedes every live `kind='profile'`, `status='active'`, title `Bot name` note in the folder (`valid_to_ms`, `superseded_by`) before inserting the new note; old rows are retained, never deleted. The transaction uses `PRAGMA defer_foreign_keys`. |
| Web | The Settings model row shows the bound connection/model or "No model bound yet — send the bot a message or choose one here.", with a picker that reuses discovery without changing the composer selection; Save PATCHes the pair. Details shows the same binding read-only. No credential is rendered. |
| Storage | No schema change; the model columns exist since schema 28 and the memory supersession fields since schema 17. |

## Evidence

### Final line gates

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | 840 passed: core 14, integrations 27, server 631, store 168 |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 813 passed (67 files) |
| `npm --prefix web run build` | built |
| `npm --prefix web run test:e2e -- bots.spec.ts` | 8 passed (4 existing M001–M004 + 4 new), screenshots 10–13 |

These are the corrective line's final totals at M010's closure; the M010-specific
coverage is the test set named below.

### Tests added

Server routes (`crates/eggui-server/src/bots/mod.rs`):
`bots_patch_sets_clears_and_validates_the_model_binding` (set, clear, omitted,
half pair, unknown connection, 201-character model id),
`a_patched_model_binding_survives_a_restart_and_drives_the_next_wake`,
`a_cleared_model_binding_skips_the_next_wake_with_no_model`,
`the_model_binding_payload_carries_no_credential`,
`deleting_a_bot_conversation_is_refused_and_an_ordinary_chat_still_deletes` and
`bot_delete_removes_conversation_folder_workspace_and_rows`. Wake path:
`a_due_wake_starts_one_run_with_the_bot_model_binding` and
`a_due_wake_without_a_model_is_skipped_and_tells_the_owner`. Store:
`bot_rename_supersedes_the_previous_profile_note` (rename twice, one live note,
both rows retained). Web (`bot-model-editor.test.ts` and `context-panel.test.ts`):
the bound pair, the empty state, the save round-trip, the refused binding keeping
the previous pair, the read-only Details binding and the no-credential render.

### Browser gates

`the model a wake will use is visible and changeable in Settings and Details`
binds a model through the first owner message, asserts the generic conversation
delete is refused with `bot_conversation_locked`, shows the bound pair in
Settings, changes it through the picker to a different model, saves and sees the
round-trip, then opens the conversation Details and asserts the same binding
read-only. The API confirms `model_connection_id` and `model_id`.
Screenshot: `screenshots/13-bot-model-binding.png`.

## Defects found and fixed

- **The owner-run binding was persisted but never announced.** The first owner
  message wrote the model pair, but Settings kept showing "No model bound yet"
  until a reload, because the write path did not signal the workspace. It now
  notifies after a successful binding write
  (`crates/eggui-server/src/main.rs`, the owner-run binding path), so the Settings
  row and Details show the binding immediately.

## Requirements to evidence

| Acceptance criterion (§12) | Evidence |
|---|---|
| The owner can see and change the model a wake will use. | `bots_patch_sets_clears_and_validates_the_model_binding`, `a_patched_model_binding_survives_a_restart_and_drives_the_next_wake`, the model-editor web tests and screenshot 13; Details shows the same pair read-only. |
| A bot with no binding still refuses to wake. | `a_cleared_model_binding_skips_the_next_wake_with_no_model` and `a_due_wake_without_a_model_is_skipped_and_tells_the_owner`. |
| A rename leaves one live profile note and a superseded history. | `bot_rename_supersedes_the_previous_profile_note`: after two renames exactly one `Bot name` note is active, the older ones keep their content with `valid_to_ms` and `superseded_by`, and no row is deleted. |
| Deleting a bot conversation through the generic route is refused, and the bot delete route removes the workspace files. | `deleting_a_bot_conversation_is_refused_and_an_ordinary_chat_still_deletes` and `bot_delete_removes_conversation_folder_workspace_and_rows`; screenshot 13 exercises the refusal against the live server. |
| No secret appears in any payload. | `the_model_binding_payload_carries_no_credential` and the Details test asserting no credential render; the payload carries only the connection id and model id. |

## Known limits and deviations

- The unchanged owner-run path can record a model id up to 512 characters, while
  `PATCH` limits the pair to 200. `PATCH` can still replace or clear such a
  binding, so the bot is never stuck with an unchangeable model.
- The model picker reuses provider discovery but does not alter the composer's
  selection; the two are independent by design.
