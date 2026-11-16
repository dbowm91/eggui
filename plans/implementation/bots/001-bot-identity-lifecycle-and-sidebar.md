# Bots M001 — Bot identity, lifecycle and the sidebar

Status: **ready**. [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) accepted 2026-11-13. No implementation started.

Repository baseline: planning at `1ddadd3` (merge of the Coding 008 host transport) with 18 uncommitted files in the tree (helper 0.1.1 and the base-clone change, the coding-turn fixes, the re-pinned coding image, the 2 GiB/1–8 settings defaults). Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md), [ADR-0012](../../adrs/ADR-0012-project-identity-and-project-instructions.md), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).

Primary class: capability.

## 1. Objective

Let the owner create one named assistant that owns a conversation, a hidden memory project and (lazily) a coding workspace, appears as a first-class sidebar row under "Show archive", asks to be named on first start, records its name and the owner's profile in memory, and can be paused, retired and re-enlisted without losing anything.

This milestone covers identity, storage, lifecycle routes, onboarding, the rename tool and the UI surfaces. It does not add budgets (M002), autonomous wakes (M003), context compaction or dreaming (M004), or any capability to change settings or install code (M005).

## 2. Readiness and dependencies

HARD: ADR-0019 accepted; schema 25 is current (`crates/eggui-store/src/lib.rs:21`); no migration is in flight.

INTERFACE: `create_conversation` (`crates/eggui-server/src/main.rs:4474`); `conversation_folders` and `folders` (project identity, `folders.memory_mode`, `folders.instructions`); `MEMORY_SCOPES` (`crates/eggui-store/src/lib.rs:931`); the memory extractor's folder-scoped writes; `create_notification` (`:7741`) and `list_notifications` (`:7841`); `run_tool_definitions` (`crates/eggui-server/src/main.rs:5082`) and `ToolRunState` (`:259`); `get_settings`/`patch_settings` (`:2642`, `:2889`); the sidebar (`web/src/lib/components/layout/SidebarContent.svelte:320-343`); `SettingsPage.svelte`.

SOFT: M002–M004 are separate passes that consume this schema.

OPERATIONAL: a Playwright fixture provider that can stream a `set_bot_name` tool call; a browser for the sidebar visual and keyboard gates.

## 3. Inspected current-state evidence

- There is no bot, agent or assistant table. The store's objects are conversations, branches, messages, runs, folders, memories, tasks, notifications, coding workspaces and library assets (`sqlite3 .tables` at the current data dir).
- A conversation belongs to at most one project: `conversation_folders` has `PRIMARY KEY(conversation_id)` and `folder_id REFERENCES folders(id)`. `folders` carries `name` (unique), `memory_mode` (`project_only|inherit_global|off`), `icon`, `color` and `instructions` (`plans/registry.md` project identity work; schema at the live DB).
- Project memory is keyed by `memories.folder_id`; `MEMORY_SCOPES` is `["global","project"]` and `memories.scope` is CHECK-constrained, so a new `bot` scope would force a table rebuild. A hidden project folder avoids that.
- A coding workspace is created lazily per conversation by `ensure_coding_workspace` (`crates/eggui-server/src/main.rs:8429`) and `coding_workspaces` has a unique index on `conversation_id`, so the bot needs no workspace column.
- Conversations are created by `create_conversation` (`:4474`) and titled by `begin_run` unless `title_is_manual` is set (`crates/eggui-store/src/lib.rs:4075` region). A bot's onboarding must set its title explicitly.
- The sidebar renders a fixed nav block (Library, Scheduled, `NotificationBell`, "Show archive") at `web/src/lib/components/layout/SidebarContent.svelte:320-343`, then Pinned, Projects and Recent sections. `app.showArchived` gates the Archived section at `:433`. There is no bot surface and no per-conversation notification indicator; the bell is global.
- Settings is one page with subsections (`SettingsPage.svelte`, coding block around `:660-730`); there is no Bots subsection.
- `notifications` has `conversation_id`, `run_id`, `read_at_ms` and kinds `task|failure|system`, so an unread count per bot conversation is a query, not a schema change.
- Tools are declared in `run_tool_definitions` (`:5082`) and dispatched by name in `execute_tool_calls` (`:8820` region). A bot-only tool needs both the availability gate and the dispatch branch.
- There is no SSE signal for bots. Workspaces and notifications each have a notify primitive (`state.workspace_notify`); the sidebar already refreshes on conversation changes.

## 4. Invariants and non-goals

Invariants: at most three active (non-retired) bots, refused with a typed error above the cap; one bot owns exactly one conversation and one hidden folder; `folders.bot_id` is unique and NULL for ordinary projects; a bot conversation is in exactly the bot's folder; a retired bot keeps its conversation, workspace and memories; names are 1–60 characters and unique among non-retired bots; only the owner's explicit action creates, pauses, resumes, retires or deletes a bot; `set_bot_name` is available only in a bot run and never grants another capability; onboarding never leaves a bot without a conversation; the bot's folder is excluded from the Projects UI and from project pickers.

Non-goals: budgets and pause-on-exhaustion (M002); autonomous wakes, scheduling and continuation (M003); context compaction, memory scoping changes and dreaming (M004); settings/MCP/skill mutation (M005); multi-owner or shared bots; bot-to-bot messaging; a bot-specific model transport; an always-on VM; renaming via free-text sidebar editing.

## 5. Expected changes

Storage (schema 26):

```sql
CREATE TABLE bots (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 60),
  icon TEXT NOT NULL DEFAULT 'sparkles' CHECK(length(CAST(icon AS BLOB)) BETWEEN 1 AND 32),
  color TEXT NOT NULL DEFAULT 'slate' CHECK(length(CAST(color AS BLOB)) BETWEEN 1 AND 32),
  conversation_id TEXT NOT NULL UNIQUE REFERENCES conversations(id) ON DELETE CASCADE,
  instructions TEXT CHECK(instructions IS NULL OR length(CAST(instructions AS BLOB)) <= 8000),
  onboarding TEXT NOT NULL DEFAULT 'pending' CHECK(onboarding IN ('pending','complete')),
  state TEXT NOT NULL CHECK(state IN ('active','paused','retired')),
  pause_reason TEXT,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  retired_at_ms INTEGER
);
ALTER TABLE folders ADD COLUMN bot_id TEXT REFERENCES bots(id) ON DELETE CASCADE;
CREATE UNIQUE INDEX folders_bot ON folders(bot_id) WHERE bot_id IS NOT NULL;
```

Server: a `bots` module with store accessors (create with conversation + folder in one transaction, list active/retired, rename, pause, resume, retire, re-enlist, delete), routes `GET/POST /api/v1/bots` and `GET/PATCH/DELETE /api/v1/bots/{id}` plus `POST /api/v1/bots/{id}/{pause|resume|retire|re-enlist}`, a `set_bot_name` tool gated to bot runs, and a `bot_notify` change signal for the sidebar.

Onboarding: creating a bot creates the conversation (manual title), the folder (`Bot · <name>`, `memory_mode = 'inherit_global'`), the `conversation_folders` link and the bot row; then appends one assistant message that asks for a name, a short profile and the kinds of tasks the owner wants help with. The owner's reply is an ordinary run; when the model calls `set_bot_name` the row, the folder name and a memory note (`kind = 'profile'`) are updated and `onboarding` becomes `complete`.

Web: `app-state` loads bots, exposes `bots`, `activeBots`, `retiredBots`, `createBot`, `renameBot`, `pauseBot`, `resumeBot`, `retireBot`, `reenlistBot`, `deleteBot`; `SidebarContent.svelte` renders a Bots block immediately after the "Show archive" control, separated by a rule, with no collapsible header, one row per bot (icon, name, unread dot); `SettingsPage.svelte` gains a Bots subsection listing active and retired bots with re-enlist and delete; `routes.ts` gains no new page (a bot opens as a conversation).

Security: bot creation is an owner-only local action; no new network surface; `set_bot_name` validates length and characters and cannot touch other bots; deleting a bot requires a confirmation that names the conversation, workspace files and memory to be removed.

## 6. Ordered work packages

- WP1 — Store and migration: `bots` table, `folders.bot_id`, accessors, transactional create, tests for uniqueness and cascade.
- WP2 — Routes: create/list/get/patch/pause/resume/retire/re-enlist/delete with typed errors and an owner-facing message per refusal.
- WP3 — Onboarding: conversation + folder + link + seeded assistant message + manual title; `set_bot_name` tool with a memory note; `onboarding` transition.
- WP4 — Sidebar: bot rows under "Show archive", divider, icon/name/unread dot, pause and budget-pause icon state (state styling only; M002 supplies `budget_paused`), open-on-click.
- WP5 — Settings: Bots subsection with active and retired lists, re-enlist and permanent delete with confirmation.
- WP6 — Change signal and app state: `bots` SSE, refresh on create/rename/retire, optimistic update rules.
- WP7 — Docs and closure evidence.

## 7. Crash, cancel, error and concurrency semantics

Creation is one transaction: a crash between the conversation and the bot row leaves nothing half-created. Onboarding can be abandoned: a bot with `onboarding = 'pending'` still has a usable conversation, and a second creation attempt is allowed. Rename is idempotent and last-write-wins; a rename from chat and from the API in the same second must not produce two folder names. Retire while a run is active marks the row retired and lets the run finish; the sidebar drops the row on the change signal. Delete while a workspace VM is running stops the helper first, then deletes rows and files; a failure leaves the bot retired rather than half-deleted. Deleting a conversation deletes the bot by cascade and the folder by `bot_id` cascade; the plan's delete route is the only path that also removes workspace files.

## 8. Migration and compatibility

Schema 26 is additive. Existing conversations, folders and memories are untouched; `folders.bot_id` is NULL for every existing row and the unique index is partial. A downgrade is not supported, as elsewhere. No API shape changes for existing routes; `GET /api/v1/settings` is unchanged.

## 9. Focused tests

Store: create with conversation/folder/link; name uniqueness among non-retired; retire keeps rows; re-enlist restores; delete cascades folder and memory; `folders.bot_id` NULL for ordinary projects. Routes: each lifecycle action and its refusal (wrong state, unknown id, name too long, duplicate name). Tool: `set_bot_name` refused outside a bot run; accepted in a bot run; writes the memory note; updates the folder name. Web: sidebar renders bots under the archive control, no collapsible header, dot from unread count; Settings lists retired and re-enlists; rename updates the row. Playwright: create a bot, complete onboarding with a fixture tool call, see the name in the sidebar, retire, re-enlist from Settings.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace --all-targets -- --test-threads=1`; `npm --prefix web run check`; `npm --prefix web run build`; `npm --prefix web run test`; the Playwright suite for the bot flows. Browser visual and keyboard evidence is required for the sidebar block and the Settings subsection.

## 11. Documentation

`plans/subsystems/bots-roadmap.md` and this plan; `architecture/coding-workspaces.md` is untouched; a new `architecture/bots.md` section (or a section in an existing architecture doc) describing the bot object, its folder-as-memory-scope and the lifecycle; registry rows; the Settings and sidebar copy in the web app.

## 12. Acceptance criteria

An owner can create one bot, see it under "Show archive" with an icon and a name, be asked on first start for a name/profile/task interests, reply, and see the name reflected in the sidebar and in the bot's memory. Pause and resume work; retire removes it from the sidebar and it appears in Settings; re-enlist restores it; delete permanently removes the conversation, workspace and memory after a confirmation. A second bot can be created and both are listed; a fourth active bot is refused with a clear message. No budget, wake, compaction or capability behavior is present.

## 13. Stop conditions

Stop for a violated invariant (a bot without a conversation or folder, a visible retired bot, a duplicate folder), an unsafe deletion path, a schema incompatibility, a missing hard dependency, scope drift toward budgets/wakes/capabilities, or any secret crossing the frontend boundary.

## 14. Closure and handoff

Closure requires a `plans/closure/bots/001-status.md` with implementation commit, a requirements-to-evidence matrix, exact commands and results, browser evidence for the sidebar and Settings, restart evidence (bots survive), and known risks. Then update the roadmap (M001 closed, M002 promoted), the registry, and inspect M002 for readiness.
