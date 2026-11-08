# Memory M001 — closure record

Status: **closed** — all acceptance gates pass. Implementation commit
`293ec07` on `feat/auto-20261108-d00a2f2b`; browser evidence is recorded under
`plans/closure/memory/001/`.

Note (2026-11-08): the per-message "Remember this" action described below was
removed; memory is written only by automatic capture after a completed run, or
explicitly in Settings → Memory. The rest of this record is historical.

## Implementation scope

Implementation commit `293ec07` (implementation) and the follow-up closure
commit. Store: migration `0009_scoped_memory.sql`, schema v9, canonical memory items,
  entities, FTS triggers and rebuild, global/project scope constraints, folder
  `memory_mode`, conversation `memory_enabled`, run memory snapshots, CRUD,
  clear, retrieval, provenance-nulling deletion and export format 3.
- Server: memory routes, settings extension, conversation memory flag, deletion
  option, deterministic retrieval/ranking and a bounded labelled prompt block
  inserted after instructions/deep context and before history.
- Web: Memory settings manager/editor, "Remember this", sensitive confirmation,
  credential-refusal copy, assistant memory disclosure, conversation
  memory-off indicator, derived-memory deletion option and project context.
- Docs: `architecture/memory.md`, chat flow, conversation storage, supported
  features and README.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| Global memory has null folder; project memory requires a folder; mixed/dangling scope is unrepresentable | `0009` check constraint; `memory_scope_crud_fts_retrieval_and_cascade_are_enforced` |
| Global chat reads only global memory; project chat only its project; project never appears outside its project | Store retrieval scope tests; `retrieval_is_scoped_labeled_and_records_status`; eval corpus (0 leaks) |
| Project chats write project memory only; global chats write global memory only | API/store scope validation; `memory_scope_crud...` |
| Memory retrieval failure never fails chat and never fabricates memory | `memory.rs` fail-open statuses; `retrieval_is_scoped_labeled_and_records_status` |
| 8 KiB labelled reference block excludes provider instructions and is inserted after instructions before history | `render_budget_is_bounded_and_never_empty_silently`; `memory_prompt_follows_instructions_and_memory_parts_never_reach_providers` |
| Memory parts/snapshots are display/audit metadata and never sent as provider memory | `provider_content` ignores non-text parts; `memory_prompt_follows...` |
| User deletion is immediate and removes FTS; superseded items remain listable | CRUD/FTS tests; UI delete |
| Conversation deletion nulls provenance unless explicit derived deletion is chosen | `conversation_deletion_retains_memory_provenance_unless_requested`; API delete option |
| Pausing memory stops retrieval/writes but keeps items | `memory_pause_flag_and_conversation_scope_stay_honest`; Settings pause |
| Manual create/edit/pin/delete/clear | Store + API tests; browser Memory card |
| "Remember this" defaults to current project and never creates global memory from a project chat | Web scope locking; component/API tests |
| Sensitive warning and credential refusal | Store credential detector; API `credential_like_memory`; web confirmation |
| Memory sources visible under completed assistant responses | Store commit adds `memory_sources` part; `memory_snapshot_backs_assistant_sources_and_usage_without_entering_fts`; browser evidence |
| Export format 3 round-trips scope/provenance/snapshots; replace clears global memory; v2 remains importable | `memory_export_import_round_trips_scope_provenance_and_snapshots` |
| v8→v9 migration preserves data and sets defaults | `schema_eight_upgrades_to_scoped_memory_defaults_without_data_loss` |
| Existing chat/search/export/attachments/deep research remain green | Workspace and browser gates |

## Commands executed

```text
cargo fmt --all -- --check                          -> clean
cargo clippy --workspace --all-targets --locked -- -D warnings -> clean
cargo test --workspace --all-targets --locked -- --test-threads=1
  -> eggui-core 1 passed; eggui-integrations 20 passed; eggui-server 49 passed;
     eggui-store 38 passed; 0 failed
npm --prefix web run check                          -> 0 errors, 0 warnings
npm --prefix web run test                           -> 8 files, 71 tests passed
npm --prefix web run build                          -> success (pre-existing chunk-size warning)
EGGUI_E2E_PORT=<free> npm --prefix web run test:e2e -> 28 passed (Chromium, one worker; repeated on reused e2e data)
```

## Migration and portability evidence

- Schema ladder is monotonic 1→9; no earlier migration was edited.
- The v8 fixture preserves conversations, branches, folders and search; folders
  default `project_only`, conversations default memory enabled.
- Format 3 export includes memory items/entities, folder modes, conversation
  flags and run snapshots; import accepts 1–3.
- Replace import deletes memory explicitly before conversations/folders,
  including folder-less global items.
- Merge import remaps memory/folder/source/supersession identifiers and rebuilds
  FTS; unresolved sources become null with label retained.

## Browser and keyboard evidence

Playwright (Chromium) covers the full memory path:

- `memory.spec.ts` — *scoped memory can be taught, used, edited, remembered and
  deleted*: keyboard-opened Add memory, global item display, project
  `inherit_global` mode, project chat using project + inherited global memory
  ("Used 2 memories" + inherited badge), "Remember this" keeping project scope,
  global-chat isolation, owner edit (`Owner-edited`), delete with confirmation,
  pause/resume, index rebuild and an axe scan of the Settings memory card.
- *memory settings survive a mobile viewport and expose project policy*: no
  horizontal overflow at 390 px with project mode select reachable.
- Screenshots: `001/screenshots/memory-disclosure-desktop.png`,
  `memory-owner-edited-desktop.png`, `memory-settings-mobile.png`;
  `002/screenshots/memory-settings-desktop.png` captures the project modes.
- Keyboard: Add memory is opened with focus + Enter; chat send uses Enter.

## Known limits / risks

- No live provider memory-quality smoke was run; retrieval quality is measured
  lexically by the deterministic M002 corpus, not by a live model.
