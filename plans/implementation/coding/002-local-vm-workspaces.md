# Coding M002 — Local workspaces and the workspace manager

Status: **closed** — implemented and verified against a real VM; the probe defect is fixed and re-run. See [closure](../../closure/coding/002-status.md).

Repository baseline: planning at `ed12785` (schema 22). Implementation starts at the Coding M001 closure commit, which owns the `eggui-vm` helper, runtime manager and runtime status/setup routes. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [coding-roadmap](../../subsystems/coding-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md).

Primary class: capability.

## 1. Objective

Give the owner opaque coding workspaces that EggUI provisions and manages without asking for a path. Each workspace is a host directory plus a persistent home image that the M001 `eggui-vm` helper can boot as one Linux VM. The owner can open Settings → Coding, see the runtime status, create a workspace, start or stop its VM, see its size and activity, delete it, clean build artifacts, and set an optional TTL that prunes unused workspaces.

This milestone does not run CodeGG and does not generate code. Its probe starts `/bin/sh` in the VM, writes and reads a file under `/workspace`, and proves mount, isolation, lifecycle and reconciliation. M003 replaces the probe command with CodeGG over ACP.

## 2. Readiness and dependencies

HARD: Coding M001 closed and its closure record recommends `closed`. The M001 helper CLI, runtime manager, manifest, kernel/initfs and runtime status routes are the contract.

INTERFACE: `RuntimeManager::run` and `probe`; the helper `run` arguments from M001; `AppState` and the private data directory (`crates/eggui-server/src/main.rs:461-471`); `app_settings` (`crates/eggui-store/src/lib.rs:2799-2875`); `GET/PATCH /api/v1/settings` (`crates/eggui-server/src/main.rs:570`, `:2339`, `:2474`); the profile menu (`web/src/lib/components/layout/SidebarContent.svelte:446-475`); `SettingsPage.svelte`; `local_ops::backup` (`crates/eggui-server/src/local_ops.rs:50`).

OPERATIONAL: a host where M001's runtime probe passes. CI uses a fake helper and a fake runtime manager; real-helper tests are gated.

SOFT: the coding image and CodeGG binary are M003.

## 3. Inspected current-state evidence

- The server has no workspace concept. Startup creates the private data directory, `attachments/`, the server lock and the attachment lock (`crates/eggui-server/src/main.rs:461-471`). Tool dispatch is `execute_tool_calls` (`:7607`) and the advertised set is built by `ToolAvailability` / `run_tool_definitions` (`:4374`, `:4385`). No existing tool executes code.
- Settings are typed helpers over `app_settings` (`crates/eggui-store/src/lib.rs:2799-2875`). `PATCH /api/v1/settings` validates each field and returns `invalid_settings` on failure (`crates/eggui-server/src/main.rs:2474-2600`).
- The profile menu contains only Settings and Connections (`web/src/lib/components/layout/SidebarContent.svelte:456-475`). The footer is the only place the owner asked for the workspace entry.
- `SettingsPage.svelte` is a sequence of `<section class="card settings-section">` blocks. A Coding section can be added without a new route.
- Local Ops backup archives only the SQLite snapshot plus attachment blobs and sidecars referenced by `message_attachments` (`crates/eggui-server/src/local_ops.rs:100-130`, `:525-534`); it does not walk the data directory. Workspace roots under `coding/` are excluded by construction. A restored database can contain workspace rows whose roots are absent and must reconcile honestly.
- M001 delivers `eggui-vm`: one helper process per workspace, one VM, a virtiofs workspace mount at `/workspace`, a persistent ext4 home, outbound VZ NAT, and stdio relay. It has no daemon, launchd service, XPC name or administrator install. The helper starts the command passed after `--`; M002 uses `/bin/sh`, M003 uses `codegg acp`.
- M001's `RuntimeManager` owns versioned helper/kernel/initfs artifacts, atomic install/rollback, `probe`, and the child-process spawn. M002 must not spawn `eggui-vm` directly outside that manager.
- The M001 runtime status routes are `GET /api/v1/coding/runtime`, `POST /api/v1/coding/runtime/setup`, `POST /api/v1/coding/runtime/rollback` and `GET /api/v1/coding/runtime/versions`. M002 consumes them and does not duplicate them.
- Apple's `container` is no longer a dependency. No `container` CLI, `container-apiserver`, launchd label, XPC service or 160 MB payload is involved.

## 4. Invariants and non-goals

Invariants:

- All workspace commands execute inside the workspace VM. EggUI never runs a workspace command as a host process.
- One helper process and one VM per workspace. M002 never starts a second helper for the same workspace; a start while running is idempotent.
- The workspace root and home live under `<data_dir>/coding/workspaces/<id>/`; the root is mounted at `/workspace` and the home at `/home/agent`. M002 mounts no other path; M003 may add a read-only seed directory at `/run/eggui-seed` for the CodeGG config.
- The API exposes `workspace_id`, title, state, size, timestamps, conversation link and activity; never `root_path` or `home_path`.
- A file API consumes a relative path only, canonicalizes it under the workspace root, rejects `..`, absolute paths and symlink escapes, and never follows a symlink out of the root.
- No secrets are written by this milestone. The home image is empty until M003.
- Deleting a workspace stops its helper, waits for the VM to exit, and removes its directory. A failed stop leaves the row in `error` and never removes files silently.
- A workspace is `active` while a helper start/stop, probe, file operation or measure holds its mutex. An active workspace cannot be deleted, stopped or pruned; the request returns `409 workspace_busy`.
- At most `coding_max_running_workspaces` helpers run at once. Starting another stops the least-recently-used idle workspace first. If every running workspace is active, start returns `409 workspace_limit`.
- An idle helper is stopped after `coding_idle_stop_minutes`; stopping never deletes the workspace, its root, its home or its artifacts.
- The TTL default is `0` (never). A positive TTL prunes only non-active stopped/error workspaces whose `last_used_at_ms` is older than the TTL. Tombstones are purged after 30 days.
- `last_used_at_ms` updates on create, start, stop, probe, file listing, file deletion and measure, and in M003 on each coding call.
- Runtime unavailable is an honest state from M001: the Coding section explains what is missing, the workspace start is refused with `runtime_not_ready`, and no host fallback exists.
- Every helper start has a boot timeout and a bounded stderr ring. A timed-out helper is killed.
- A restart reconciles workspace directories and helpers: a missing root becomes `error`; a running helper without a live server is stopped; no helper survives the server.
- Paths are validated once and never interpolated into a shell string. Helper arguments are passed as an argument vector.

Non-goals:

- CodeGG, ACP, prompts, models, provider credentials or code generation. Those are M003.
- Artifact capture, Library assets, previews or in-chat cards. Those are M004.
- A general file browser, editor, terminal, dev-server proxy or port publishing.
- Running arbitrary host commands, nested virtualization, GPU access or Rosetta for x86 images.
- Workspace export, sharing, sync or backup of workspace bytes.
- Multiple live workspaces per conversation. M002 enforces one; a future milestone may relax it.
- Runtime installation, signing, kernel/initfs builds or version management. M001 owns those.

## 5. Expected changes

### Storage (schema 23)

`crates/eggui-store/migrations/0023_coding_workspaces.sql`:

```sql
CREATE TABLE coding_workspaces (
  id TEXT PRIMARY KEY,
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
  backend TEXT NOT NULL CHECK(backend IN ('eggui_vm')),
  state TEXT NOT NULL CHECK(state IN ('creating','stopped','running','error','deleting','deleted')),
  root_path TEXT NOT NULL,
  home_path TEXT NOT NULL,
  runtime_version TEXT,
  bytes_used INTEGER NOT NULL DEFAULT 0 CHECK(bytes_used >= 0),
  bytes_measured_at_ms INTEGER,
  created_at_ms INTEGER NOT NULL,
  last_used_at_ms INTEGER NOT NULL,
  deleted_at_ms INTEGER,
  last_error TEXT
);
CREATE INDEX coding_workspaces_live
  ON coding_workspaces(deleted_at_ms, last_used_at_ms DESC);
CREATE UNIQUE INDEX coding_workspaces_conversation
  ON coding_workspaces(conversation_id)
  WHERE conversation_id IS NOT NULL AND deleted_at_ms IS NULL;
PRAGMA user_version=23;
```

Add `coding_workspaces` to `table_counts` (`crates/eggui-store/src/lib.rs:2458`). `SCHEMA_VERSION = 23`. The migration is additive and must pass `PRAGMA foreign_key_check`; it inserts no rows.

Store methods: `create_coding_workspace`, `get_coding_workspace`, `list_coding_workspaces(include_deleted)`, `set_coding_workspace_state`, `touch_coding_workspace`, `set_coding_workspace_size`, `soft_delete_coding_workspace`, `purge_deleted_coding_workspaces_before`, `prunable_coding_workspaces(ttl_cutoff_ms)`, `coding_workspace_storage_summary`.

### Settings

New `app_settings` keys, with validation in `patch_settings`:

| Key | Default | Validation |
|---|---|---|
| `coding_workspace_ttl_days` | `0` | 0–3650; 0 means never |
| `coding_max_workspaces` | `8` | 1–32 |
| `coding_max_running_workspaces` | `2` | 1–4 |
| `coding_idle_stop_minutes` | `15` | 0–240; 0 means never stop |
| `coding_workspace_cpus` | `2` | 1–16 |
| `coding_workspace_memory_mb` | `4096` | 1024–65536, multiple of 256 |
| `coding_workspace_home_mb` | `2048` | 512–65536, multiple of 256 |

`coding_enabled` and the runtime fields are M001. `GET /api/v1/settings` returns these plus the M001 runtime summary.

### Workspace supervisor

New `crates/eggui-server/src/coding/workspace.rs` and `supervisor.rs`:

- Allocation: `<data_dir>/coding/workspaces/<id>/{root,home.ext4,seed/}`; create `root` with `0700`; a missing home is created by the M001 helper on first run at `coding_workspace_home_mb` (default 2048). `seed/` is empty in M002; M003 writes the CodeGG config there.
- `WorkspaceSupervisor` holds a map of workspace ID to a running helper child, a per-workspace mutex and the last used time. It enforces the running limit and idle stop.
- `start(workspace, image: &str, seed_dir: Option<&Path>, command: Vec<String>)`:
  - refuses if the runtime is not ready;
  - stops an existing helper for the same workspace if the command changes;
  - stops an LRU idle helper if at the running limit;
  - calls `RuntimeManager::run(RunSpec { image, workspace_root, home, home_size_mb, seed_dir, cpus, memory, network: nat, command })`;
  - waits for a readiness marker on stderr (`eggui-vm: ready`) or a short health probe;
  - marks `running`. The M002 start route passes M001's pinned probe image and `["/bin/sh","-lc","sleep infinity"]`; M003 passes the coding image and `["/usr/local/bin/codegg","acp"]`.
- `stop(workspace)`: closes the helper stdin, waits the grace period, sends SIGTERM, then SIGKILL; removes `seed/`; marks `stopped`.
- `probe(workspace)`: starts the helper with a one-shot command that writes/reads `/workspace/.eggui-probe`, waits for exit, verifies the host file, stops; returns the probe result.
- `measure(workspace)`: host `du -sb` over the root plus the home file size; updates `bytes_used`.
- `delete(workspace)`: stop, remove root, home and seed, soft-delete the row.
- On server shutdown, stop every helper. On startup, reconcile rows and remove stale helper PIDs (helpers are children; a server restart leaves none).

The M001 helper's `--` command is the only guest process. M002 uses `sleep infinity` to keep the VM alive for probe/file operations; M003 replaces it with `codegg acp`.

### HTTP API

M001 runtime routes stay. M002 adds:

- `GET /api/v1/coding/workspaces?include_deleted=`
- `POST /api/v1/coding/workspaces` with `{title?, conversation_id?}`
- `GET /api/v1/coding/workspaces/{id}`
- `POST /api/v1/coding/workspaces/{id}/start`
- `POST /api/v1/coding/workspaces/{id}/stop`
- `DELETE /api/v1/coding/workspaces/{id}`
- `GET /api/v1/coding/workspaces/{id}/files?path=`
- `DELETE /api/v1/coding/workspaces/{id}/files` with `{paths: [...]}`
- `POST /api/v1/coding/workspaces/{id}/measure`
- `POST /api/v1/coding/workspaces/{id}/probe`
- `GET /api/v1/coding/workspaces/storage`

Errors: `404 coding_workspace_not_found`, `409 workspace_busy`, `409 workspace_exists`, `409 workspace_limit`, `409 runtime_not_ready`, `422 invalid_workspace_path`, `422 invalid_workspace_title`, `500 coding_runtime_error`. Create is bounded by `coding_max_workspaces` live rows. Delete is idempotent. The files listing is limited to 500 entries per directory and returns name, kind (`file`/`dir`), bytes and modified time; it does not follow symlinks.

### Frontend

`SettingsPage.svelte` gains the workspace fields in the Coding section after M001's runtime card:

- TTL days, max workspaces, max running workspaces, idle-stop minutes, CPU and memory fields with inline validation;
- link to the workspace manager;
- a short disclosure: “Coding runs in a local Linux VM. Network is allowed unless you change it in the coding settings. Generated code can read files inside its own VM.”

The profile menu gains a `Workspaces` item (icon plus live count) that opens `WorkspaceManagerDialog.svelte`. The dialog:

- header: total bytes, live count, running count, “Open Settings”;
- rows: title, state badge, conversation link, size, last used, actions;
- actions: open conversation, start, stop, delete (confirmation names the title and size; active rows disabled with an explanation), clean artifacts;
- clean artifacts: a bounded file list rooted at the workspace with checkboxes for `node_modules`, `dist`, `build`, `target`, `.venv`, `__pycache__` and `.cache` when present, plus per-file delete; the server re-validates every path;
- empty state: “No coding workspaces yet” with “Create workspace” (no path field);
- deleted tombstones hidden by default; “Show deleted” reveals them for 30 days.

The dialog traps focus, closes on Escape and restores focus to the trigger. No new route is required.

### Maintenance

A coding maintenance task runs at startup, every five minutes for idle stop, and every six hours for TTL pruning. Idle stop selects running, non-active workspaces whose `last_used_at_ms` is older than `coding_idle_stop_minutes` and stops their helpers, leaving `state='stopped'`. With `coding_workspace_ttl_days > 0`, the six-hour pass selects non-active stopped/error workspaces older than the cutoff, soft-deletes them, removes their roots and homes, and records the reason in `last_error` only on failure. It purges `deleted` rows older than 30 days. It never touches an active workspace.

## 6. Ordered work packages

### A — Schema 23 and store

Add the migration, `SCHEMA_VERSION = 23`, the `CodingWorkspace` type, the store methods and `table_counts`. Test on a populated schema-22 replica: migration applies, `foreign_key_check` is empty, deleting a conversation nulls `conversation_id` but keeps the row, soft delete sets `deleted_at_ms`, purge removes only old tombstones, and the unique live conversation index rejects a second live workspace.

Acceptance: migration and store tests pass; no existing row changes.

### B — Workspace supervisor and helper lifecycle

Implement allocation, the supervisor map, per-workspace mutex, start/stop/probe, running limit, LRU stop, idle stop, shutdown and startup reconciliation. Use M001's `RuntimeManager`; do not spawn the helper elsewhere.

Acceptance: create → start → probe → measure → stop → start → delete; idle stop; running-limit LRU; server restart with a running helper; helper crash; boot timeout; no orphan helper.

### C — API and settings

Implement the routes and settings validation. The API never returns a filesystem path. File listing and deletion use a shared path guard.

Acceptance: route tests for success, 404, 409, 422 and idempotency; a path-guard suite covering `..`, absolute paths, symlinks and a sibling prefix (`/workspaces/ab` vs `/workspaces/abc`).

### D — Settings and workspace manager

Add the workspace settings and the `Workspaces` dialog. Use the existing design system and accessible primitives. The manager consumes the API; it never computes sizes or paths client-side.

Acceptance: component tests for validation and states; Playwright for the profile entry, create/start/stop/delete, TTL setting, clean artifacts and keyboard/focus behaviour.

### E — Real-helper qualification

On a host where M001 passes:

1. `GET /api/v1/coding/runtime` is `ready`.
2. Create a workspace; confirm the root exists with `0700`.
3. Start; confirm one `eggui-vm` child and no launchd service.
4. Probe writes `/workspace/.eggui-probe`; the host sees it.
5. Measure size; confirm non-zero.
6. Stop; confirm the helper exits and the VM is gone.
7. Start again; confirm the probe file persists.
8. Restart EggUI; confirm the workspace reconciles to `stopped` and can start.
9. Delete; confirm root/home are removed and the row is a tombstone.
10. TTL 0 and a backdated 1-day case; confirm prune only stale, non-active workspaces.

Acceptance: a written transcript with commands and a screenshot of the manager.

### F — Documentation and handoff

Document the workspace store, supervisor, API, settings, backup exclusion and the M003 handoff (`RuntimeManager::run` with `codegg acp`).

## 7. Crash, cancel, error and concurrency semantics

- Create holds the global workspace semaphore. Failure removes a partial root/home and records `error` with a stable code; the row is retryable and deletable.
- Delete sets `deleting` before stopping. A crash leaves `deleting`; startup treats it as a retryable stop/delete and does not resurrect the workspace.
- A workspace mutex serializes start, stop, probe, measure and file deletion. Delete attempts a non-blocking lock and returns `workspace_busy` if an operation is in flight.
- If the running limit is reached and every running workspace is active, start returns `409 workspace_limit`; it never stops an active workspace.
- A helper that exits unexpectedly marks the workspace `error` with the exit code and bounded stderr; the next start is allowed and reopens the same root/home. Files persist.
- A boot timeout kills the helper and marks `error`; a second failure is surfaced without a retry loop.
- Server shutdown stops every helper within the grace period. A helper that ignores stdin EOF and SIGTERM is SIGKILLed. No helper survives the server.
- Disk-full and permission errors surface with the failing category, never a host path.
- File operations are bounded to 500 entries and 8 MiB of names per response. Symlinks are listed but never followed; deleting a symlink deletes the link, not its target.

## 8. Migration and compatibility

Schema 23 is additive. A database at schema 23 opened by an older binary is refused by the existing version check. Export format 7 is unchanged; workspace metadata is not exported. Local Ops backup excludes workspace bytes because it archives only the database and referenced attachments; after restore, `reconcile` marks rows whose root is missing as `error` with `workspace_files_missing`, and the manager offers delete or recreate. The runtime is M001's versioned artifact; a runtime rollback does not touch workspace rows. Existing chats, tools, settings and Library rows are untouched. The feature is unavailable before macOS 26 and on Intel Macs, and says so. No Apple `container` or launchd state is involved.

## 9. Tests

Focused:

- Rust unit: path guard, TTL cutoff, state transitions, settings validation, LRU selection, probe result parsing.
- Store: schema 23 migration on a schema-22 replica; FK behaviour; unique live conversation; tombstone purge; `table_counts`.
- Server: workspace CRUD, start/stop, busy/limit/not-found errors, file listing/deletion, storage summary, runtime-not-ready.
- Fake supervisor: full lifecycle, idle stop, restart reconciliation, helper crash.

Broad:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace --all-targets -- --test-threads=1`
- `npm --prefix web run check`
- `npm --prefix web run test`
- `npm --prefix web run build`
- `cd web && EGGUI_E2E_PORT=4273 npx playwright test`

Real helper (manual/gated): `EGGUI_VM_IT=1 cargo test -p eggui-server coding_workspace -- --test-threads=1` plus the WP E transcript.

Browser evidence is required for the settings section and the manager dialog at desktop and narrow widths.

## 10. Documentation

- `architecture/coding-workspaces.md`: workspace store, supervisor, helper lifecycle, path rules, idle stop, TTL, backup/restore and known limits.
- `architecture/runtime-and-http.md`: workspace routes; M001 runtime routes.
- `architecture/conversation-storage.md`: schema 23, `table_counts`, backup exclusion.
- `architecture/supported-features.md`: workspace capability and the macOS 26/Apple silicon requirement.
- Settings copy and the manager dialog.

## 11. Acceptance

1. On a host without a ready runtime, the workspace create/start path returns `runtime_not_ready` and the UI points to M001 setup; the server stays healthy.
2. With a ready runtime, a workspace can be created without a path field, started, probed, measured and stopped.
3. The probe writes and reads `/workspace/.eggui-probe`; the host sees the same file.
4. Two workspaces run in separate helpers/VMs and cannot see each other's roots or homes.
5. Size and last-used are visible; an in-flight operation marks the workspace active and blocks delete/stop with `409 workspace_busy`.
6. Idle stop releases the helper after the threshold; start resumes the same root/home.
7. Delete removes the root and home; the row is a tombstone until purge.
8. TTL 0 never prunes; a positive TTL prunes only stale, non-active workspaces; a backdated fixture proves it.
9. Server restart leaves no helper; workspace rows reconcile to `stopped` or `error`.
10. No workspace command runs as a host process; the only child is `eggui-vm` from M001.
11. Local Ops backup does not contain `coding/`; restoring a database with workspace rows produces `error` rows, not a crash.
12. The manager and settings pass keyboard, focus and narrow-width checks; screenshots are recorded.

## 12. Stop conditions

Stop and re-scope if:

- M001's helper cannot keep a VM alive with `sleep infinity` and stdio pipes, or cannot stop it reliably.
- The workspace start is so slow that the first-use experience is unacceptable; measure before accepting.
- Any design requires running generated code as a host process or mounting a host path outside the workspace/home pair.
- The helper contract cannot expose a stable start/stop lifecycle without a daemon.
- The schema slot conflicts with another open migration.
- A path escape, symlink escape or secret in a response is found; treat it as a release blocker.

## 13. Closure evidence and handoff

The closure record must include: implementation commit; migration transcript on a populated schema-22 replica; store and route test results; a real-helper transcript covering create/start/probe/measure/stop/restart/delete/TTL; `ps` evidence showing no helper after shutdown; screenshots of the settings section and manager at two widths; a backup archive listing proving `coding/` is absent; known limits; and the exact commands. M003 starts only after this record recommends `closed`.
