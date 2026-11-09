# ADR-0012 — Project identity and project instructions

Status: accepted as a planning decision (2026-11-09) by the owner's direction. This authorizes Chat M007 and the project-instructions work it contains. It does **not** authorize chat-level icons, per-project model or tool defaults, project sharing, project-scoped attachments, automatic instruction rewriting, a new memory scope, a new HTTP route path, or any weakening of the application-shell Content-Security-Policy. [ADR-0003](ADR-0003-frontend-design-system-and-accessible-primitives.md) remains in force.

Related: [`plans/000-long-term-specification.md`](../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../002-long-term-roadmap.md), [`plans/003-planning-process.md`](../003-planning-process.md), [ADR-0003](ADR-0003-frontend-design-system-and-accessible-primitives.md), [ADR-0008](ADR-0008-owner-controlled-scoped-memory-and-incognito.md), [ADR-0011](ADR-0011-incognito-means-memory-off.md), [`plans/subsystems/chat-roadmap.md`](../subsystems/chat-roadmap.md), [`plans/implementation/chat/006-sidebar-navigation-shell.md`](../implementation/chat/006-sidebar-navigation-shell.md), [`plans/implementation/chat/007-projects-as-first-class-workspaces.md`](../implementation/chat/007-projects-as-first-class-workspaces.md), [`architecture/chat-flow.md`](../../architecture/chat-flow.md), [`architecture/conversation-storage.md`](../../architecture/conversation-storage.md), [`architecture/memory.md`](../../architecture/memory.md), [`architecture/search-and-export.md`](../../architecture/search-and-export.md).

## Context

EggUI already calls a `folder` a **Project** in the interface. The canonical terminology says a project is "a self-contained workspace that groups conversations and owns project-specific instructions and memory" (`plans/001-terminology-and-domain-model.md:10`). The memory half is shipped: `folders.memory_mode` supports `project_only`, `inherit_global`, and `off`, project memory is isolated by construction, and Settings → Memory exposes the mode. The instructions half is not implemented: the `folders` table has no instructions column and no run captures project instructions.

Conversation instructions are shipped under Chat M004. They are owner-authored, nullable, bounded to 8,000 bytes after trimming (`crates/eggui-store/src/lib.rs:2214`), snapshotted per run at creation, and rendered as one system message before the transcript (`crates/eggui-server/src/main.rs:3394`). Three run-creation paths read the conversation instructions independently — `regenerate_message`, `generate_for_user_message`, and `begin_run`; `retry_run` copies the prior run's snapshot.

ADR-0008 states that "conversation instructions and project instructions remain explicit user-authored controls" and that memory must never automatically rewrite them (`plans/adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md:52`). The owner has now confirmed that the optional "custom settings" field in project settings means **project instructions only**, and that project identity is limited to a pin, an icon key, and a color key. The owner also confirmed:

- Pinned projects sit in the Pinned section alongside pinned chats, with no separate subgroup.
- Recents is one combined list across projects.
- Deleting a project keeps its chats and moves them to Recents.
- The first slice does not add conversation-list pagination.
- Icons are for projects only, not individual chats, and remain optional.

ChatGPT is the reference for the surface: project settings contains instructions and a memory choice, and a project's icon and color are editable next to its name. EggUI's memory semantics differ and must not be copied blindly: `inherit_global` means a project chat may read eligible global memory after project memory; it never writes global memory, and `memory_mode = off` reads and writes none.

Two constraints shape the storage decision. First, project metadata is user data and must survive export/restore; if it lived only in browser storage it would be lost on another browser or a database restore. Second, the current schema is 14 and export format 5, and the export checksum covers the serialized data object, so adding portable folder fields requires a format bump rather than a silent extension.

## Alternatives

1. **Conversation instructions only.** Keep projects as a grouping feature and require every chat to repeat its own instructions. Rejected: it contradicts the canonical project model, makes project workspaces weak, and forces duplication across every new project chat.
2. **Copy project instructions into each conversation at creation.** Simple to render and no run-schema change, but the copied text goes stale when the project changes, duplicates up to 8,000 bytes per chat, and bloats export. Rejected.
3. **Treat project instructions as memory.** Reuse the memory store and retrieval path. Rejected: memory is reference data, may be inferred, is temporally superseded, and is explicitly forbidden from rewriting instructions. Instructions are authoritative owner text and must be applied deterministically.
4. **Reuse `runs.instructions_snapshot` for both blocks with delimiters.** Avoids one column, but mixes provenance, makes the renderer parse text to decide what it is, and makes a future selective change brittle. Rejected.
5. **Store project instructions on the folder and a separate run snapshot, injected at run time.** Chosen. It keeps one source of truth, gives every run an auditable immutable record, supports retry, and matches the existing conversation-instruction pattern.
6. **Per-project model, tool, or memory-default settings.** Deferred and not authorized here. The only project settings in this decision are name, icon, color, instructions, and the already-shipped memory mode. Per-project defaults would change conversation creation and provider behavior and require their own decision.
7. **Store an emoji or a raw hex color for the project icon.** Rejected. A stable icon key plus a named color key is bounded, validation-friendly, theme-aware, and CSP-safe. Unknown keys fall back to the default instead of failing.

## Decision

### 1. Project identity

- `folders` gains `pinned`, `icon`, and `color`. They are presentation and organization metadata only; they never change retrieval, tools, provider context, memory scope, or authorization.
- `icon` and `color` are stable lowercase keys, not SVG, emoji, HTML, or arbitrary CSS. The server validates the key shape (`^[a-z][a-z0-9-]{0,31}$`) rather than a closed allowlist. The web client owns the icon-component map and the color-token map; an unknown key falls back to the default `folder` icon and `slate` color. This avoids a cross-language allowlist that can drift and lets a future client add an icon without a server change.
- Pinned projects appear in the sidebar's Pinned section in the same mixed list as pinned chats. There is no separate pinned-project subgroup. Pinned projects sort before pinned chats; each group keeps its own stable order (projects by name, chats by updated time). The owner may request pin-time ordering later; that would require a `pinned_at_ms` field and is not part of this decision.
- Project icons are not added to individual conversations. A chat row may show its project's icon as context, but a conversation does not own an icon.

### 2. Project instructions

- `folders.instructions` is nullable owner-authored text, trimmed, with an empty value stored as `NULL`. The bound is 8,000 bytes after trimming, matching conversation instructions. The bound is enforced in the store and at the HTTP boundary; the database carries a length check.
- Project instructions are project-scoped. A chat in project A never receives project B's instructions, and a chat with no project receives none.
- Instructions are not memory. Memory extraction, summarization, retrieval, import, and the memory-search tool never create, edit, or rewrite project instructions. Turning memory off or on does not disable project instructions.
- Project instructions do not grant tools, credentials, network access, or permission to ignore the untrusted-data boundaries. The prompt copy says so explicitly.

### 3. Run snapshot and prompt order

- `runs.project_instructions_snapshot` records the project instructions that applied when the run was created. It is nullable for historical and global runs. It is immutable for that run: editing the project later changes future runs only.
- Retrying a failed run copies both the prior run's `instructions_snapshot` and `project_instructions_snapshot`; a retry must reproduce the original prompt, not pick up current project text.
- The prompt renderer emits project instructions before conversation instructions in **one** system message:
  - When a project snapshot exists, the message contains a delimited `<<<PROJECT INSTRUCTIONS>>>` block and, when present, a delimited `<<<CONVERSATION INSTRUCTIONS>>>` block.
  - When no project snapshot exists, the existing conversation-only wrapper and block stay byte-for-byte unchanged. This avoids a provider-context change for every existing conversation.
- Conversation instructions may add specificity after the project block. The renderer does not attempt to merge or resolve contradictions; both blocks are presented in order and the model is asked to follow them subject to the tool and untrusted-data boundaries.
- The snapshot applies wherever conversation instructions currently apply: ordinary chat runs. Deep research keeps its existing separate prompt path and does not gain project instructions in this milestone.
- Moving a conversation between projects changes future runs only. Existing runs, replay, branches, and exported history keep their snapshots.

### 4. Deletion semantics

- Deleting a project keeps its conversations. The `conversation_folders` rows cascade away, so those chats become unfiled and appear in Recents. This is the owner's confirmed choice and differs from ChatGPT's current deletion language.
- Deleting a project deletes its project-scoped memories and its project summary, as ADR-0008 already requires. Global memory is untouched.
- Deleting a project deletes its instructions with the folder. The surviving conversations keep their own conversation instructions and their historical run snapshots.
- A queued or running memory-extraction job for a conversation whose project has been deleted must skip rather than retry against a missing folder. The worker currently defaults a missing folder to `project_only`; this decision requires treating a missing folder as "project removed" and skipping.

### 5. Storage, export, and compatibility

- Schema version 15 adds the four folder columns and the run snapshot column. The migration is additive; existing projects receive `pinned = 0`, `icon = 'folder'`, `color = 'slate'`, and `instructions = NULL`. Existing runs receive a null project snapshot.
- Export format 6 carries project identity, project instructions, and the run snapshot. The writer selects the lowest format that carries the data, so a bundle with no project metadata still writes 3, 4, or 5 as before; a bundle with any project metadata writes 6.
- Import accepts formats 1–6. A bundle below 6 that contains project metadata or a project run snapshot is rejected with a clear format error rather than silently dropping data. The checksum still covers the whole data object, so an older binary rejects a format 6 bundle rather than importing a partial object.
- Merge import keeps an existing local project's metadata on a name collision. Newly created projects from the bundle carry their imported metadata. Replace import carries all metadata. Drafts remain excluded.
- No generation event, message part, CSP directive, route path, provider tool, or memory scope changes. The only provider-facing change is the bounded system-message text for project chats.

## Consequences

Positive: projects become real workspaces rather than tags; the sidebar can express pinned workspaces and visual identity; project instructions are explicit, auditable, and separate from memory; runs remain reproducible and retryable; export/restore keeps the new metadata; and the design leaves room for future icon keys without a server allowlist migration.

Negative: the schema and export format move to 15 and 6; project instructions consume up to another 8,000 bytes of system context; a changed project instruction set affects future runs without rewriting history, which can surprise an owner who edits mid-conversation; project deletion is more destructive to memory than to chats, which the confirmation must state; and the first slice still caps the sidebar at the 100 most recent conversations.

The decision is reversible in the sense that project instructions can be blanked and the columns can remain unused, but a downgrade to schema 14 or export format 5 is not supported. Backups restore only to a binary that knows schema 15.

## Compatibility and migrations

- Schema 14 → 15 is additive. A binary older than schema 15 refuses to open the database; the store's newer-than-binary guard already enforces this. Backups and restores must use a schema-aware binary.
- Export format 6 is a superset of 5. Older binaries reject it; newer binaries accept 1–6. A format 5 bundle imports unchanged.
- Existing `folders` rows keep working with default identity and no instructions. Existing conversations keep their instructions and run snapshots.
- Existing localStorage keys are untouched; sidebar width and section state are separate client preferences.
- No event envelope, content part, route path, CSP source, provider tool, or memory policy changes.

## Affected subsystems

- **Chat UX:** project rows, project settings, icon/color picker, mixed Pinned section, project new-chat entry, rename/delete flows.
- **Persistence:** schema 15, folder mutations, run snapshot column, export/import format 6.
- **Provider/runtime:** one bounded system message for project chats; no transport or tool change.
- **Memory:** deletion cascade and missing-folder job behavior; no scope or retrieval change.
- **Local operations:** backup/restore compatibility with schema 15 and export format 6.

## Verification

Implementation must prove: the 14 → 15 migration and defaults; per-field and combined folder patches; duplicate-name, invalid-key, oversized-instruction, and missing-folder errors; delete cascade with conversations surviving; new-chat-in-project atomicity; project instructions present before conversation instructions and absent across projects; unchanged conversation-only prompt when no project instructions exist; retry snapshot copying; run snapshot immutability; export/import round trips and the format guard; merge collision behavior; memory-worker skip for a removed folder; and browser evidence for resize, sections, pinning, project settings, icon/color, rename, delete, new chat, and mobile.

No project instruction is considered shipped until the prompt tests and the browser evidence pass. A failed gate leaves Chat M007 blocked or closing, not closed.

## Out of scope

No chat-level icons, per-project model/tool/web-search defaults, project sharing or membership, project files or attachments, project templates, manual project ordering, custom hex colors or custom SVG upload, project-scoped deep-research prompts, automatic instruction rewriting or summarization, a new memory scope, a zero-trace mode, or any CSP relaxation. Reintroducing any of those requires a new decision.
