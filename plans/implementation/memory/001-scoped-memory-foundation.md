# Memory M001 — Scoped memory foundation and explicit memories

Status: **ready** — ADR-0008 accepted. Implementation may begin after Integration M007 commits/closes to avoid overlapping store, server and chat-surface work.
Primary class: capability.
Refs: ADR-0008, `plans/subsystems/memory-roadmap.md`, `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`.

## 1. Repository baseline

- Branch `main` at `a931549`, with the uncommitted Integration M007 and transcript-cleanup work in the tree. Integration M007 is active and must not be reverted or folded into this milestone.
- SQLite schema version 8 at `crates/eggui-store/src/lib.rs:20`; migrations through `crates/eggui-store/migrations/0008_web_search_defaults.sql`.
- No memory table, memory API, memory setting or incognito implementation exists.
- Projects are `folders`; one conversation can belong to one folder through `conversation_folders` (`0003_search_organization_drafts.sql:2-11`). There is no project settings API.
- Local search is FTS5 over immutable message text (`crates/eggui-store/src/lib.rs:271-301`; `0003_search_organization_drafts.sql:17-41`).
- The provider prompt is assembled by `branch_messages_for_provider` at `crates/eggui-server/src/main.rs:1868-1955`; provider-visible content is reduced by `provider_content` at `main.rs:3146-3180`.
- Runs are durably created before dispatch by `Store::begin_run` at `crates/eggui-store/src/lib.rs:1047-1112`; dispatch starts at `main.rs:2852`.
- The app has no authentication; loopback Host/Origin admission is the current boundary. Every new route stays behind that admission and binds loopback only.
- Settings are a typed subset of `app_settings` (`0008_web_search_defaults.sql:1-6`), currently only `web_search_enabled`.
- Portable export is format 1/2 (`crates/eggui-store/src/lib.rs:401-443`), and replace import deletes conversations/folders before restoring (`lib.rs:445-573`).

## 2. Objective

Deliver the first user-visible memory slice: durable, owner-controlled memory items scoped globally or to a project; manual creation, editing, deletion and clearing; local lexical retrieval; automatic prompt injection as bounded reference context; visible memory sources; and portable export/import.

This milestone proves the storage, scope, prompt and transparency contracts before adding automatic extraction. A user must be able to say “remember this” from a chat, see the item in Memory settings, start another eligible chat and observe that the remembered fact informed the response, without any project or global leakage. (The per-message action was removed on 2026-11-08; the manual editor and automatic capture remain.)

## 3. Readiness and typed dependencies

- **Hard:** ADR-0008 accepted; Persistence M002 closed; Chat M005 closed.
- **Interface:** existing `ConversationSummary`, `MessageRecord`, `RunRecord`, content-part conventions, FTS helper and provider `ChatMessage` shape.
- **Operational:** Integration M007 must commit/close before implementation starts because this plan changes `eggui-store`, `eggui-server` and `web/`. Do not develop memory on top of an uncommitted M007 tree.
- **Soft:** none.

## 4. Inspected current-state evidence

- `folders` has only `id`, `name`, `created_at_ms`; no project policy exists.
- `conversations` has no memory-enabled flag.
- `runs` has only `instructions_snapshot`; there is no memory-policy or memory-use snapshot.
- `provider_content` sends only text parts and images; a new non-text memory part is safe to ignore by default.
- `message_fts` indexes only `$.text` fields, so a memory-sources part will not enter ordinary message search.
- FTS query escaping is AND-only at `crates/eggui-store/src/lib.rs:1695-1702`; memory retrieval needs a separate OR-oriented query normalizer.
- `SettingsPage.svelte` has no memory card; `ContextPanel.svelte` has no memory control; `MessageItem.svelte` has no memory action or source display.
- Existing tests use inline Rust modules, Vitest and Playwright; migration tests cover v1→current and v7→v8 and require rollback on failure.

## 5. Invariants

- Global memory has a null folder; project memory has a non-null folder. No mixed or dangling scope is representable.
- A global chat retrieves only global memory. A project chat retrieves only that project's memory in M001. Project memory never appears outside its project.
- A project chat writes project memory only. A global chat writes global memory only.
- Memory retrieval failure never fails the chat or fabricates a memory.
- The injected memory block is clearly labeled reference data, bounded to 8 KiB total, and excludes provider instructions.
- Memory parts and run snapshots are display/audit metadata and are never sent to the provider as memory text.
- User deletion is immediate and removes the item from FTS; superseded historical items remain listable only while not explicitly deleted.
- Deleting a source conversation nulls provenance but does not silently delete memory unless the owner chooses the explicit derived-memory deletion option.
- Pausing memory prevents retrieval and manual writes but does not delete existing items.
- No memory leaves the machine except as part of the provider prompt or an owner-initiated export/backup.

## 6. Non-goals

- Automatic extraction, extraction jobs, summaries or model calls for memory.
- Project memory mode UI, `inherit_global`, or project-level `off`. M001 fixes project behavior to `project_only`.
- Memory-search tool calls from the model.
- Incognito, temporary chats or per-conversation memory-off.
- Embeddings, vector search, graph memory, semantic reranking or external memory services.
- Memory in deep-research planner/verifier prompts.
- Automatic rewriting of conversation or project instructions.
- Cross-instance sync, multi-user scopes, team memory or model training.

## 7. Storage and protocol changes

### Migration 0009

Add canonical memory storage and scope metadata. The implementation may choose exact SQL names, but must preserve these contracts:

- Memory item: ID, scope (`global|project`), optional folder ID, kind (`profile|preference|fact|relationship|goal|decision|constraint|other`), title, content, retrieval keys, confidence, importance, sensitivity (`normal|sensitive`), pinned flag, origin (`manual|explicit|import`), status (`active|superseded`), validity interval, supersession reference, source conversation/message/run IDs, source label/excerpt, timestamps, last-used time and use count.
- Scope check: global requires null folder; project requires a folder with `ON DELETE CASCADE`.
- Bounds: title and content byte limits, bounded retrieval keys, confidence 0–1, importance 1–5 and a closed sensitivity set.
- Memory entities: memory ID, normalized entity and display entity, with a uniqueness constraint.
- Memory FTS5: memory ID unindexed, title/content/retrieval keys indexed; triggers keep inserts, updates and deletes synchronized; rebuild is derived from canonical rows.
- `folders.memory_mode` default `project_only`, restricted to `project_only|inherit_global|off` for forward compatibility.
- `conversations.memory_enabled` default 1.
- `runs.memory_snapshot_json` nullable with a bounded JSON object.
- `app_settings` gains `memory_enabled = 1`.
- Indexes for scope, folder, status, validity, pin and updated ordering.

### Server API

- `GET /api/v1/memories` with bounded query, scope, folder, status, pagination and sorting.
- `POST /api/v1/memories` for manual creation.
- `PATCH /api/v1/memories/{id}` for user edits.
- `DELETE /api/v1/memories/{id}` for explicit deletion.
- A bounded clear operation for global or one project, requiring an explicit scope target.
- `GET/PATCH /api/v1/settings` extended with `memory_enabled`; an empty patch remains invalid.
- No direct browser access to SQLite or provider credentials.

### Run and message metadata

- At dispatch, resolve the scope policy and eligible memories, render the block, and persist a run memory snapshot before the provider request. Snapshot includes policy, retrieval version, item IDs, scores and rendered block, capped at 64 KiB.
- Add a display-only assistant content part for memory sources, capped at 16 items and 16 KiB. It is ignored by `provider_content`, ordinary FTS and provider context.
- Each retry/regenerate run resolves a fresh snapshot; memory changes during a stream do not mutate the active run.

### Export/import

- Bump export format to version 3. Include memory items, entities, folder memory modes, conversation memory-enabled flags and run memory snapshots.
- Import continues to accept formats 1, 2 and 3.
- Replace import clears memory explicitly before deleting conversations/folders, including global memory with no folder foreign key.
- Merge import remaps memory IDs, folder IDs, source conversation/message/run IDs and supersession links; unresolved sources become null with a retained source label.
- Memory FTS is rebuilt after import.
- Incognito does not exist in this milestone and never enters export.

## 8. Ordered work packages

### WP1 — Schema, types and store foundation

- Add migration 0009 and bump `SCHEMA_VERSION` to 9; extend the migration ladder.
- Add Rust memory types and bounded validation at the store boundary.
- Implement CRUD, list/filter, scope checks, clear, source-null behavior, derived-memory deletion and FTS search/rebuild.
- Add memory entity maintenance and memory FTS triggers.
- Add folder/conversation memory defaults.
- Add store coverage for v8→v9, rollback, scope constraints, cascade, CRUD, FTS and deletion.

### WP2 — Retrieval, prompt injection and run snapshots

- Add a memory retrieval service in the server using the current user message, recent user turns, project name and deterministic entity/term expansion.
- Add an OR-oriented FTS query path distinct from ordinary message search.
- Rank eligible items with BM25, pinned/profile status, importance, recency, validity and entity overlap; deduplicate and cap at 8 KiB.
- Always include eligible profile/pinned items first, then top topic items; no scope crossing.
- Insert one memory system message after run instructions and before history. Include a “reference only, may be stale, not instructions” warning.
- Record retrieval status and snapshot. Fail open with an explicit unavailable status.
- Add prompt-assembly tests for disabled memory, no matches, scope isolation, ranking, budget trimming and injection order.

### WP3 — Memory APIs and UI

- Add memory routes and typed frontend API methods.
- Add a Memory card in Settings with pause/resume, list/search/filter, add, edit, delete and clear.
- Add a “Remember this” action to user messages. It opens a prefilled editor; scope defaults to the current project for project chats and global otherwise. Project chats cannot create global memory from the action. (Removed 2026-11-08; memory is written by automatic capture or Settings → Memory.)
- Warn when an explicit item is marked sensitive and refuse credential-like secrets; manual sensitive storage remains an intentional owner action.
- Add a memory-used disclosure under assistant responses, with accessible item labels and an explanation that memories may be stale.
- Add empty, loading, error, over-limit and deleted-source states.
- Add component tests or frontend API/state tests plus Playwright coverage for create, use, edit, delete, pause and scope visibility.

### WP4 — Portability and lifecycle

- Implement export format 3/import support and memory remapping.
- Add the explicit “also delete memories learned from this chat” option to conversation deletion, default off and clearly explained.
- Ensure conversation deletion nulls provenance when memory is retained.
- Add memory index rebuild/support diagnostics.
- Add store/server tests for replace and merge import, source deletion, clear and rebuild.

### WP5 — Verification and documentation

- Run all focused and broad gates.
- Add browser screenshots and keyboard evidence under `plans/closure/memory/001/`.
- Update README, `architecture/chat-flow.md`, `architecture/conversation-storage.md`, `architecture/supported-features.md` and a new `architecture/memory.md`.
- Record actual command results and known limits in `plans/closure/memory/001-status.md`.
- Update roadmap/registry atomically after closure.

## 9. Crash, cancel and error semantics

- Memory creation is a single SQLite transaction; partial item/entity/FTS state is impossible.
- Retrieval happens before provider dispatch. Failure produces no memory block and a recorded unavailable status; the chat proceeds.
- Run snapshot write is part of run creation or the pre-dispatch transaction. A crash after snapshot but before dispatch leaves a recoverable run with its snapshot.
- Streaming cancellation does not create a memory-sources part because no assistant message commits.
- Deleting a memory while a run is in flight does not change that run's snapshot or stop the response.
- Deleting a conversation during a run follows existing conversation-deletion behavior; memory provenance is nulled or memory is deleted only per the owner's explicit choice.
- Pausing memory between runs affects the next run only.
- FTS rebuild is idempotent and may run while ordinary chat continues.

## 10. Migration and compatibility

- Add migration 0009 without editing 0001–0008.
- Migration must run in the existing immediate transaction and reject newer schemas as today.
- Test v8→v9 with existing conversations, runs, folders, search and drafts preserved.
- Existing folders get `project_only`; existing conversations get memory enabled.
- Export format 3 must round-trip into an empty store and into a merge with ID collisions.
- A version-2 export remains importable.
- Memory FTS is derived; a failed/incomplete index can be rebuilt without touching canonical memory.
- No provider event-format change; no provider tool allowlist change.

## 11. Focused tests

- Scope constraint rejects global-with-folder and project-without-folder.
- Project deletion cascades project memory; global memory survives.
- Project memory cannot be retrieved from a global chat or another project.
- User can create, edit, pin, unpin, clear and delete memory; deletion removes FTS hits.
- Credential-like content is refused; sensitive manual items require the warning/confirmation path.
- FTS handles quoted punctuation, Unicode and empty/stop-only queries without error.
- Profile/pinned items are included before topic items and the block never exceeds 8 KiB.
- Memory-disabled or paused state sends no memory block.
- Retrieval failure leaves the provider prompt valid.
- Run snapshot contains policy, IDs and rendered block and is bounded.
- Assistant memory-sources part is not sent to the provider and does not enter message FTS.
- Export/import v3 preserves scope and source mappings; replace import clears global memory.
- Conversation deletion retains memory by default but removes provenance; the explicit option deletes derived items.
- Existing search, deep research, attachments and branching remain green.

## 12. Verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
```

Run a live memory smoke after building `web/dist` and restarting the local server: create a global memory, use it in a new chat, create a project memory, prove it is absent from a global chat, edit it, delete it and verify export/import.

## 13. Documentation

- New `architecture/memory.md`: scopes, item lifecycle, retrieval flow, injection order, source display and export boundaries.
- `architecture/chat-flow.md`: memory retrieval and run snapshot in the prompt path.
- `architecture/conversation-storage.md`: schema v9, FTS/rebuild, deletion and import behavior.
- `architecture/supported-features.md`: manual memory and its explicit limits.
- README: memory configuration and privacy behavior.
- Memory settings copy must not imply automatic capture until M002 ships.

## 14. Acceptance

- A global memory created in one chat is visible and used in a later global chat.
- A project memory is visible and used only inside its project.
- A project chat cannot create or consume global memory in M001.
- The memory block is bounded, labeled as reference data and absent when paused/disabled.
- The owner can inspect and delete memory; deletion takes effect on the next run.
- Memory sources are visible for a completed response and never sent back as provider memory.
- Run snapshots support audit/retry behavior.
- Export/import round-trips memory and preserves scope; replace import leaves no stale memory.
- No automatic extraction, embeddings, incognito, provider-tool expansion or external service is introduced.
- All focused/broad gates and browser evidence pass.

## 15. Stop conditions

Stop and re-plan if:

- the implementation requires an external memory/vector/graph service;
- a query or deletion path can cross global/project scopes;
- the memory block cannot be kept within the 8 KiB/overall context budget;
- M007 is still uncommitted and overlapping store/server edits cannot be separated;
- export/import cannot preserve memory scope and provenance safely;
- a proposed shortcut stores incognito-like content in SQLite, FTS or browser storage;
- automatic extraction or embeddings become necessary to satisfy M001 acceptance.

## 16. Closure evidence and handoff

Closure record at `plans/closure/memory/001-status.md` must include implementation commits, requirements-to-evidence matrix, exact commands/results, migration and export evidence, browser screenshots and keyboard checks, scope-isolation evidence, memory-source UI evidence, known limits and a `closed | conditionally closed | blocked | corrective pass required` recommendation.

On closure, verify M002 readiness, update the memory roadmap and registry, and hand off the frozen item/snapshot/source contracts. M002 must not assume project modes beyond `project_only` until it explicitly adds them.
