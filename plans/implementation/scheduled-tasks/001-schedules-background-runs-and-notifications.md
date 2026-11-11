# Scheduled Tasks M001 — Durable schedules, background runs and notifications

Status: **closed** — implemented and verified; see the [closure record](../../closure/scheduled-tasks/001-status.md). [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md) accepted.

Repository baseline: planning at `87c3c58` with the uncommitted Memory M005–M008 work in the tree (schema 17); implementation at the Attachments M002 closure commit (schema 18). Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [scheduled-tasks-roadmap](../../subsystems/scheduled-tasks-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md), [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md).

Primary class: capability.

## 1. Objective

Make a chat request like "check these two sources every hour, compare with the previous successful check, and notify me only about a genuinely new Codex reset announcement" into a durable, owner-editable task that runs without an open browser. The owner can see every task, edit every field, pause/resume, run now, stop a current run, delete, and inspect the result and notification history. A task run is an ordinary EggUI run with the same terminal truthfulness; it receives a bounded context with the task instructions and the most recent successful findings, and it can notify the owner at most once per run through a deduplicated local notification.

This milestone covers task definitions, the scheduler, task runs, the model tools, notifications and the complete UI. It does not add event triggers, email/push, task attachments, plugins, deep research or shared tasks.

## 2. Readiness and dependencies

HARD: Attachments M002 closed (schema 18 and the migration slot); ADR-0015 accepted. INTERFACE: `BeginRun`/`RunRecord`/`spawn_dispatch_run`; `ToolDefinition`/`ToolCallReady`/`tool_message`; the existing per-run SSE and `Notify` pattern; `app_settings`; conversation organization/deletion. SOFT: Library M001 is independent except that it consumes schema 20, so it cannot start until this milestone closes. OPERATIONAL: a Playwright fixture provider that can stream `tool_calls` for `schedule_task` and `notify_owner`; a browser that can grant or deny notification permission.

Library M001 hard-depends on this milestone only for the global migration slot. Attachments M003 is renumbered to schema 21 and hard-depends on Library M001 for the preceding slot; it has no functional dependency on tasks.

## 3. Inspected current-state evidence

- There is no scheduler or notification table. The only long-lived server loops are memory extraction and maintenance, spawned at `crates/eggui-server/src/main.rs:422-423`; `crates/eggui-server/src/memory_worker.rs:50-121` shows the durable claim/tick/recovery pattern this milestone should follow, not copy blindly.
- Every ordinary run starts through `start_run` (`crates/eggui-server/src/main.rs:3127-3190`), which calls `Store::begin_run` (`crates/eggui-store/src/lib.rs:4036-4090`) and then `spawn_dispatch_run` (`crates/eggui-server/src/main.rs:6346-6352`). `begin_run` already enforces the 1 MiB user-content cap, eight attachments, five evidence IDs, one active run per conversation and `MAX_ACTIVE_RUNS = 8` (`crates/eggui-store/src/lib.rs:33`). This is the path a task run must reuse.
- `dispatch_run` (`crates/eggui-server/src/main.rs:6457-6545`) reads conversation flags once, builds memory, probes Eggsearch and loads plugin tools. `branch_messages_for_provider` (`:3576-3750`) currently sends the full branch plus optional system blocks; it has no bounded-history or scheduled-run mode.
- Tools are assembled by `run_tool_definitions` (`:3475-3494`) and extended with plugin definitions each round (`:6934-6971`). `execute_tool_calls` (`:5238`) is the single execution seam; `ToolRunState` (`:165-203`) already carries per-run budgets such as `memory_searches` and `plugin_calls`. `tool_message` (`:5105-5113`) is the JSON-contained `tool` result helper.
- The provider context budget is 900 KiB (`:68`). `run_output_text` (`crates/eggui-store/src/lib.rs:3875-3882`) returns text since the checkpoint, so it must not be used to recover a completed answer after the terminal checkpoint. The terminal `Completed` event carries `final_text`, and `commit_assistant_message` (`:4838`) commits the assistant message.
- Run events are streamed by `run_events` (`crates/eggui-server/src/main.rs:8191-8282`) using `AppState.event_notify` (`:250`). There is no global notification stream.
- Settings are a flat key-value table (`app_settings`) exposed by `get_settings`/`patch_settings` (`:1717-1776`, `:1778-`). There is no timezone or notification preference.
- Conversation deletion (`crates/eggui-store/src/lib.rs:3735-3778`) currently deletes only the conversation graph; archiving is one branch of `update_conversation_organization` (`:2949-2965`). Neither knows about tasks.
- A conversation is persisted immediately as `New conversation`, and `begin_run` auto-titles it from the first user text unless `title_is_manual` is set (`crates/eggui-store/src/lib.rs:4075`). A task must create or rename its conversation before the trigger so the title stays the task title.
- There is no notification, task or library route in `web/src/lib/routes.ts`; the sidebar footer (`web/src/lib/components/layout/SidebarContent.svelte:420-450`) is the natural home for the two new pages, and `TopBar.svelte` has room for a notification bell. `App.svelte` dispatches only chat/project/connections/settings.
- `app-state.svelte.ts:1255-1277` handles route changes, `:619-680` applies settings, and `:2100-2140` owns uploads and pending attachments. The composer already has a tools/attachments menu (`Composer.svelte:228-270`) that can host task and library actions.

Measured external facts that shape the design: OpenAI's Scheduled tasks help describes a Scheduled page in the sidebar, creation from chat or the page, a task panel for edit/pause/delete, deletion or archival of the associated chat pausing the task, push/email notification settings, and monitoring tasks that use previous runs and notify only on relevant changes ([Scheduled tasks](https://help.openai.com/en/articles/10291617-scheduled-tasks-in-chatgpt)). The 2026-06-17 release notes add the sidebar Scheduled page, web monitoring that notifies only when there is something worth reporting, a maximum of one run per hour, and automatic pausing of unattended tasks ([release notes](https://help.openai.com/en/articles/6825453-chatgpt-release-notes)). MDN documents that the Notifications API requires permission, displays outside the page, and does not provide background push without a service worker ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/Notifications_API/Using_the_Notifications_API)). `chrono-tz` documents IANA `Tz` parsing and `chrono::LocalResult` ambiguity ([chrono-tz](https://github.com/chronotope/chrono-tz)).

## 4. Invariants and non-goals

Invariants: one task owns at most one conversation; one task run at a time per task; at most ten active tasks and two concurrent task runs; no schedule shorter than one hour; every task run is linked to one ordinary run and one terminal outcome; a failed or interrupted run never overwrites the last successful baseline; notifications are plain text with an optional validated HTTP(S) source; a `(task_id, dedupe_key)` pair is unique; the scheduler never fabricates a completion; task runs never receive attachments, file tools, plugins, charts/widgets or deep research; model-created tasks are visible and editable; the task prompt is not a system-instruction channel that grants tools.

Non-goals: event-triggered tasks/webhooks; email, SMS, mobile push or service-worker push; notifications while EggUI is stopped; shared task links; task attachments, project-file access or project-instruction injection into the task context; per-task plugin/model-tool settings; deep research inside tasks; task chaining; arbitrary code execution; a general cron/RRULE editor; portable export of tasks/notifications; multi-owner or team tasks; a remote scheduling service.

## 5. Expected changes

Storage (schema 19): `scheduled_tasks`, `scheduled_task_runs` and `notifications`.

```sql
CREATE TABLE scheduled_tasks (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
  instructions TEXT NOT NULL CHECK(length(instructions) BETWEEN 1 AND 8000),
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  schedule_kind TEXT NOT NULL CHECK(schedule_kind IN ('once','hourly','daily','weekdays','weekly','monthly')),
  timezone TEXT NOT NULL CHECK(length(timezone) BETWEEN 1 AND 64),
  minute_of_hour INTEGER CHECK(minute_of_hour BETWEEN 0 AND 59),
  time_of_day_minutes INTEGER CHECK(time_of_day_minutes BETWEEN 0 AND 1439),
  weekday_mask INTEGER CHECK(weekday_mask BETWEEN 0 AND 127),
  day_of_month INTEGER CHECK(day_of_month BETWEEN 1 AND 28),
  once_at_ms INTEGER,
  end_at_ms INTEGER,
  next_run_at_ms INTEGER,
  state TEXT NOT NULL CHECK(state IN ('active','paused','needs_attention','completed')),
  pause_reason TEXT,
  model_connection_id TEXT NOT NULL,
  model_id TEXT NOT NULL,
  web_search INTEGER NOT NULL DEFAULT 1 CHECK(web_search IN (0,1)),
  notification_mode TEXT NOT NULL DEFAULT 'model_decides' CHECK(notification_mode IN ('model_decides','always')),
  consecutive_failures INTEGER NOT NULL DEFAULT 0,
  run_count INTEGER NOT NULL DEFAULT 0,
  last_run_at_ms INTEGER,
  last_success_at_ms INTEGER,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX scheduled_tasks_due ON scheduled_tasks(state,next_run_at_ms);
CREATE UNIQUE INDEX scheduled_tasks_one_per_conversation
  ON scheduled_tasks(conversation_id) WHERE conversation_id IS NOT NULL;

CREATE TABLE scheduled_task_runs (
  id TEXT PRIMARY KEY,
  task_id TEXT NOT NULL REFERENCES scheduled_tasks(id) ON DELETE CASCADE,
  scheduled_for_ms INTEGER NOT NULL,
  trigger TEXT NOT NULL CHECK(trigger IN ('schedule','manual','catch_up')),
  status TEXT NOT NULL CHECK(status IN ('running','completed','failed','cancelled','interrupted','skipped')),
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  started_at_ms INTEGER NOT NULL,
  finished_at_ms INTEGER,
  timezone TEXT NOT NULL,
  instructions_snapshot TEXT NOT NULL CHECK(length(instructions_snapshot) BETWEEN 1 AND 8000),
  findings TEXT CHECK(findings IS NULL OR length(findings) <= 8192),
  error_code TEXT,
  error_message TEXT,
  missed_count INTEGER NOT NULL DEFAULT 0,
  created_at_ms INTEGER NOT NULL,
  UNIQUE(run_id)
);
CREATE INDEX scheduled_task_runs_task ON scheduled_task_runs(task_id,started_at_ms DESC);
CREATE INDEX scheduled_task_runs_running ON scheduled_task_runs(status);

CREATE TABLE notifications (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL CHECK(kind IN ('task','failure','system')),
  task_id TEXT REFERENCES scheduled_tasks(id) ON DELETE CASCADE,
  task_run_id TEXT REFERENCES scheduled_task_runs(id) ON DELETE SET NULL,
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
  body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 2048),
  source_url TEXT,
  dedupe_key TEXT CHECK(dedupe_key IS NULL OR length(dedupe_key) <= 200),
  created_at_ms INTEGER NOT NULL,
  read_at_ms INTEGER
);
CREATE UNIQUE INDEX notifications_task_dedupe
  ON notifications(task_id,dedupe_key) WHERE dedupe_key IS NOT NULL;
CREATE INDEX notifications_unread ON notifications(read_at_ms,seq DESC);
PRAGMA user_version=19;
```

Protocol: `POST/GET /api/v1/scheduled-tasks`; `GET/PATCH/DELETE /api/v1/scheduled-tasks/{id}`; `POST /api/v1/scheduled-tasks/{id}/run-now`; `POST /api/v1/scheduled-tasks/{id}/cancel-run`; `GET /api/v1/scheduled-tasks/{id}/runs`; `GET /api/v1/scheduled-tasks?conversation_id=...`. Notifications: `GET /api/v1/notifications`, `GET /api/v1/notifications/unread-count`, `POST /api/v1/notifications/{id}/read`, `POST /api/v1/notifications/read-all`, `DELETE /api/v1/notifications/{id}`, and `GET /api/v1/notifications/events` (SSE). All mutations remain JSON; no new raw-body route is introduced.

Settings: `scheduled_tasks_enabled` (default true), `scheduled_task_model_creation` (default true), `task_notifications_enabled` (default true), `timezone` (IANA name, default unset/UTC). `GET/PATCH /api/v1/settings` round-trips them. The frontend detects `Intl.DateTimeFormat().resolvedOptions().timeZone` on first boot when the setting is unset and offers to save it; the server validates every value against `chrono_tz::TZ_VARIANTS`.

Tools: `schedule_task` in ordinary chat only; `notify_owner` in scheduled task runs only. No model-facing update/delete/pause/resume.

Runtime: a 15-second scheduler tick, a 10-minute task-run watchdog, two concurrent task runs, a 24-hour catch-up window, a 90-day inactivity pause, and a 200-run-per-task history retention.

Security: task instructions are bounded owner-editable text; previous findings and web evidence are untrusted data; notifications are plain text with a validated HTTP(S) source; no task capability bypasses the existing attachment/plugin/deep-research gates; task creation is rate-limited to one success per run and three attempts.

## 6. Ordered work packages

### A — Schema 19 and store

Add `crates/eggui-store/migrations/0019_scheduled_tasks.sql` and the `SCHEMA_VERSION = 19` branch in `crates/eggui-store/src/lib.rs:4248-4354`. Before writing it, re-run the populated-replica check: the three tables must apply over a schema-18 database, `PRAGMA foreign_key_check` must return no rows, the partial dedupe index must allow multiple null keys and reject a repeated `(task_id,dedupe_key)`, and deleting a conversation must null `scheduled_tasks.conversation_id`, `scheduled_task_runs.conversation_id`, `scheduled_task_runs.run_id` and notification links without deleting the task row.

Store types and methods: `ScheduledTask`, `ScheduledTaskRun`, `NotificationRecord`, `NewScheduledTask`, `PatchScheduledTask`; `create_scheduled_task` (transactional ten-active-task limit, unique conversation check), `update_scheduled_task` (recompute `next_run_at_ms` supplied by the caller), `delete_scheduled_task`, `get_scheduled_task`, `list_scheduled_tasks`, `scheduled_task_for_conversation`, `due_scheduled_tasks`, `claim_scheduled_task` (one transaction: re-check due/active, insert a `running` run with the instruction snapshot, advance `next_run_at_ms`, increment `run_count`), `finish_scheduled_task_run` (status, findings, failure counter, last success), `recover_scheduled_task_runs`, `scheduled_task_run_for_run`, `prune_scheduled_task_runs`, `create_notification`, `list_notifications`, `unread_notification_count`, `mark_notification_read`, `mark_all_notifications_read`, `delete_notification`, `run_terminal_event` (the terminal event for finalization, since `run_output_text` is checkpoint-relative).

Extend `BeginRun` with `scheduled_task_run_id: Option<String>` and update `scheduled_task_runs.run_id` inside the `begin_run` transaction before commit, so `dispatch_run` can never observe a started run without its task link. The transaction must require the task-run row to still exist and be `running`; a deleted task or a concurrent purge rolls the whole `begin_run` back rather than starting an unlinked run. Extend `delete_conversation_with_memory` to pause a linked active/paused task (`state='paused'`, `pause_reason='conversation_deleted'`, `next_run_at_ms=NULL`) before the delete; extend `update_conversation_organization` to pause on archive (`conversation_archived`). Add the three tables to `table_counts` (`crates/eggui-store/src/lib.rs:1821`) so diagnostics and zero-trace-style tests see them.

Acceptance: schema 19 applies over a populated schema-18 replica; task limits are transactional; one conversation cannot own two tasks; conversation delete/archive pauses; a task run links to its run atomically; recovery is idempotent.

### B — Schedule computation

Add `chrono = { version = "0.4", default-features = false, features = ["clock", "std"] }` and `chrono-tz = "0.10"` to `crates/eggui-server/Cargo.toml`. Add `crates/eggui-server/src/schedule.rs` with a bounded `ScheduleKind` and `ScheduleSpec`, validation for each kind, and a pure `next_run_after(spec, after_ms) -> Option<i64>`.

Rules: `once` requires a future instant (or `in_minutes` 1–10080); `hourly` uses a minute 0–59 and advances by one elapsed hour; `daily` uses a local `HH:MM`; `weekdays` is Monday–Friday; `weekly` uses a non-empty weekday mask; `monthly` uses day 1–28; recurring schedules may have an end date. A nonexistent local time during a spring-forward gap resolves to the first valid instant after the gap; an ambiguous fall-back time resolves to the earlier occurrence. Iterate at most three times to guarantee a future instant. Validate the IANA name with `chrono_tz::TZ_VARIANTS`; reject fixed offsets and unknown names. The probe against `chrono` 0.4.45 / `chrono-tz` 0.10.4 produced: daily 09:00 after Mon 10:00 → Tue 09:00; weekdays 18:00 after Fri 19:00 → Mon 18:00; weekly Mon/Wed 09:00 after Mon 10:00 → Wed 09:00; monthly 15th after Nov 16 → Dec 15; hourly :00 after 10:00 → 11:00; daily 02:30 before the 2026-03-08 gap → 03:00 EDT; daily 01:30 before the 2026-11-01 fold → 01:30 EDT.

Acceptance: the table above plus end-date, month-boundary, leap-day, invalid-timezone, past-once and `in_minutes` cases. No test depends on the wall clock; every function takes `after_ms`.

### C — Scheduler loop and task-run lifecycle

Add `crates/eggui-server/src/scheduled_tasks.rs` and call `scheduled_tasks::spawn(state.clone())` after `AppState::new` in `main`. The loop ticks every 15 seconds:

1. Recover orphaned `running` task runs at startup: if the linked ordinary run is terminal, finalize; if missing or interrupted, mark interrupted; if the task row still says active, recompute the next future run.
2. Reconcile running task runs: read the ordinary run; on a terminal outcome, finalize the task run (findings from the terminal `Completed` event, not `run_output_text`; if the final text is empty but the run created a notification, use that notification's bounded body as the findings; error code/message from `Failed`), update the task's `last_success_at_ms`/`consecutive_failures`, and leave `next_run_at_ms` as already advanced at claim.
3. Cancel a task run older than 10 minutes with no terminal event, then let the next tick finalize it as `cancelled`/watchdog.
4. Enforce five consecutive failures: `needs_attention`, `pause_reason='failures'`, one failure notification.
5. Start due tasks while fewer than two task runs are active and the global `MAX_ACTIVE_RUNS` has room. Preflight the task conversation and the global limit; claim; ensure a conversation (create and rename to the task title, or pause on failure); call `begin_run` with `scheduled_task_run_id` and a fixed trigger such as `Scheduled run · 2026-11-09 14:00 America/New_York`, never the task title or instructions, so a marker in the title cannot select deep research; `spawn_dispatch_run`. If the run cannot start, mark the task run `skipped` with a stable reason and do not count it as a model failure.
6. Apply the catch-up policy: if `next_run_at_ms` is at most 24 hours late, claim once with `trigger='catch_up'` and record `missed_count`; if older, insert a `skipped` run with `error_code='missed_window'` and advance to the next future occurrence without a model call.
7. Daily maintenance: prune task runs beyond 200 per task but never prune the most recent successful run (it is the baseline), prune read notifications older than 90 days, and pause an active task that has a successful run but no success in 90 days (`pause_reason='inactive'`).

One task run at a time per task is enforced by `claim_scheduled_task`; the task state stays `active` while running, and `scheduled_task_runs.status` says `running`. Pausing while a run is active does not cancel it; the finalizer must not schedule a next run when the task is paused. Deleting a task cancels its active run through the existing cancel path, then deletes the task and cascades its runs/notifications.

Acceptance: a due task starts exactly one run; a second tick while running does not start another; a crash after claim produces one interrupted history row and no duplicate notification; a missed 3-hour window produces one catch-up run; a missed 30-hour window produces a skipped row; a pause survives finalization; delete cancels an active run.

### D — Scheduled-run provider context and capability narrowing

At the top of `dispatch_run`, look up `scheduled_task_run_for_run(run.id)`. When present, load the task and use the snapshot instructions/timezone from the task run. Override `model_web_search` with the task's `web_search`, force `model_ui=false`, `model_plugins=false` and the regular-search subagent off, skip attachment profiles/grounding and file tools, and refuse deep research even if the trigger text contains a marker. Use the snapshot instructions as the memory-retrieval query and as `tool_state.focus` instead of the short trigger.

Extend `branch_messages_for_provider` with an optional scheduled context. It must not iterate the stored branch history, and it does not include the conversation or project instruction snapshots: the saved task instructions are the instruction contract, so an unrelated chat instruction cannot silently change a background run. The context states the notification policy: call `notify_owner` only when the instructions call for it, include the source URL, and finish silently with a short result when no notification is warranted. Build: a system message stating that this is an owner-created scheduled task and that its instructions do not grant attachments, file tools, plugins, code execution or extra tools; a delimited task-instructions system block; a system line with the current local time, timezone, scheduled instant and whether a previous successful run exists; the current trigger user message; a JSON-encoded user-role baseline block containing the most recent successful findings (at most 8 KiB) framed as untrusted prior model output; then memory and selected web evidence as today. Escape the baseline as JSON, never as raw prose. The baseline query selects the most recent completed run with non-empty findings; a successful run that produced neither final text nor a notification does not erase the previous baseline. If no prior success exists, state that explicitly so the model can establish a baseline without notifying about pre-existing items.

When notifications are disabled, the scheduled context says so and `notify_owner` is not advertised, so the model does not promise a notification it cannot create.

Add a small app-owned system line to ordinary chats only when `schedule_task` is advertised: current local date/time and owner timezone. This is app data, not model or web content.

Acceptance: an hourly task's provider messages do not grow with run count; older assistant messages and attachments never appear; the baseline is JSON-escaped; memory uses the task instructions; web evidence still works; image/file grounding and plugin/widget definitions are absent; no file tool is advertised after M004 lands.

### E — Model tools

Add `schedule_task_definition()` and `notify_owner_definition()` to the tool module and thread two flags through `run_tool_definitions`/the per-round assembly. `ToolRunState` gains `schedule_allowed`, `task_creation_attempts`, `task_created`, `notify_allowed`, `notify_calls` and the current scheduled-task-run ID; the existing constructors and test helpers must be updated. `schedule_task` is advertised only in an ordinary chat run when `scheduled_tasks_enabled`, `scheduled_task_model_creation`, there is a model connection, and the current conversation has no task. The existing tool loop already sends function definitions without a separate model-capability flag; a provider that ignores tools simply does not create a task. `notify_owner` is advertised only in a scheduled task run when `task_notifications_enabled`.

The `schedule_task` description tells the model to write self-contained instructions that name the sources, define what counts as new, state the comparison baseline and the notification rule, and avoid immediate work. `schedule_task` uses flat parameters for provider compatibility: `title`, `instructions`, `schedule_kind`, optional `timezone`, `time`, `weekdays`, `day_of_month`, `in_minutes`, `start_date`, `end_date`, `notification_mode`, `web_search`. The handler validates and computes `next_run_at_ms` in the server, creates the task in the current conversation, and returns JSON with `task_id`, `title`, `state`, `schedule`, `timezone`, `next_run_at_ms` and an optional `warning` (`timezone_defaulted` or `web_search_disabled`). Max three attempts, one success per run. Validation failures are tool results, not provider failures.

`notify_owner` takes `title`, `body`, `dedupe_key` and optional `source_url`. The description asks for a stable key under 200 characters (the canonical source URL plus the event date, or a short ID), not the task name. It creates at most one notification per task run. A duplicate `(task_id,dedupe_key)` returns `{"created":false,"reason":"duplicate"}` and is not an error. A second call in the same run returns `{"created":false,"reason":"already_notified"}`. Validate the source URL as HTTP(S), strip credentials, and cap it at 2,048 characters. Append `ToolActivity` labels (`scheduled_task`, `notification`) so the work trace shows what happened.

Acceptance: the tool schema is accepted by the fixture provider; all schedule-kind combinations validate; a task created from chat appears immediately; a second task in the same chat is rejected; no update/delete tool exists; `notify_owner` is absent in ordinary chat and hidden when notifications are off; dedupe works across two runs; `always` mode posts the final answer when the model is silent.

### F — Notifications API and SSE

Add the routes from §5. The list returns `seq`, `id`, `kind`, `title`, `body`, `source_url`, `task_id`, `task_run_id`, `conversation_id`, `run_id`, `created_at_ms`, `read_at_ms`, plus the task title. `unread-count` is a cheap `COUNT`. Mark-read and delete are idempotent. A system notification is allowed only when `task_id` is null or the task exists; the server never trusts a client-supplied task ID.

Add `workspace_notify: Arc<Notify>` to `AppState`. After a task/notification commit, call `notify_waiters()`. `GET /api/v1/notifications/events` is a lightweight SSE stream: send an initial `retry: 5000` comment, wait on `workspace_notify` or a 15-second keepalive, and emit `event: changed` with `{"scope":"tasks"|"notifications"}`. It never replays rows; the durable list API is the source of truth, so a reconnect refetches. The stream closes with the client and holds no database connection.

Retention: read notifications older than 90 days are pruned daily; unread notifications are not silently deleted. Deleting a task cascades its notifications; pruning an old task run nulls `task_run_id` but keeps the notification; deleting a conversation nulls the conversation/run links but keeps the notification text (the task history remains meaningful).

Acceptance: unread count, mark one/all, delete, SSE signal, reconnect refetch, duplicate suppression, deleted-task cascade and deleted-conversation null links.

### G — Scheduled page, task editor and in-chat banner

Add the `scheduled` route in `web/src/lib/routes.ts` (`#/scheduled`, `#/scheduled/<task-id>`), with `parseHash`/`routePath` tests. Add the page to `App.svelte` and a `CalendarClock` row with a `needs_attention` dot to the sidebar footer (`SidebarContent.svelte:420-450`). Library M001 adds its own `/library` route and row; this milestone must not ship a dead Library link. Update `app.onRouteChange` (`app-state.svelte.ts:1255-1277`) to set titles and load the page data.

Create `ScheduledTasksPage.svelte`, `ScheduledTaskEditor.svelte`, `ScheduledTaskRunList.svelte` and a small `scheduled-state.svelte.ts` module (tasks, runs, loading, errors, editor state, notification list, unread count, SSE lifecycle). The page: header with "Scheduled" and "New task"; filters Active/Paused/Needs attention/Completed/All; task rows with title, schedule summary, next run in the task timezone, state badge, last result and a kebab menu (Edit, Pause/Resume, Run now, Stop current run, Delete); empty state with two examples. The detail panel shows instructions read-only with an Edit action, model, web-search flag, notification mode, timezone, next run, last successful run, and run history with status, duration, findings preview, error, notification indicator and "Open chat". The editor is a dialog with title, instructions (8,000 characters), repeat kind, time, weekdays, day of month, timezone (browser `Intl.supportedValuesOf('timeZone')` with a current-zone fallback), end date, model connection/model, web-search toggle and notification mode. Client and server validation agree; no optimistic state survives a failed save. All controls are keyboard reachable with labels and live validation.

The task detail supports full editing, pause/resume, run now, stop current run and delete with a confirmation that states the active run will be cancelled. Saving a new task title renames the linked conversation only when that conversation still carries the previous task title, so a manually renamed chat is not overwritten. A completed one-time task is read-only except delete; a recurring completed task can be reactivated with a new next run. The in-chat banner appears when the conversation belongs to a task (`GET /scheduled-tasks?conversation_id=...` on conversation open), shows "Scheduled task" and the next run, and opens the editor. It also states that scheduled runs do not use this chat's earlier messages or attachments.

When the master `scheduled_tasks_enabled` toggle is off, the page shows a banner and disables creation and Run now while keeping existing tasks visible, editable, pausable and deletable. Acceptance: create, edit every field, pause/resume, run now, stop, delete, run history, timezone display, in-chat banner, deep link and mobile drawer all work; a failed save preserves the form and shows the server error; a task in `needs_attention` is visually distinct.

### H — Notification bell, browser notifications and Settings

Add a bell to `TopBar.svelte` with an unread count and a popover: the 20 most recent notifications, unread dots, title, body snippet, relative time, source-task label, "Mark all read", and "Manage tasks". Clicking an item marks it read, closes the popover, and opens the source conversation (or the task detail if the conversation is unavailable). The popover has an empty state and never renders HTML from the notification body; URLs in the body and `source_url` are linked only for `http`/`https` with `rel="noopener noreferrer"`.

Start one `EventSource` for `/api/v1/notifications/events` in `app.start()` and close it in `dispose()`. On `changed`, refetch notifications and, when the Scheduled page is open, tasks. Browser notifications are opt-in from Settings → Notifications: show the current `Notification.permission`, a "Enable browser notifications" button that calls `requestPermission()` from the click, and a test notification. When permission is granted, the page is hidden, and a new notification arrives, show `new Notification(title, { body, tag, data })`; clicking focuses the window and navigates to the source. If permission is denied or unavailable, keep the in-app bell and explain that browser notifications require a secure context and an open page. This milestone does not add a service worker, push subscription, email or mobile push.

Settings gains a Scheduled section (master enable, model creation, notifications, default timezone with a "Use browser timezone" action) and a notification permission panel. The copy states: tasks run only while the EggUI server is running; no browser/system notification is delivered while the page is closed; the notification and result are waiting in the app on return.

Acceptance: unread badge, mark all, click-through, plain-text safety, permission granted/denied/default states, test notification, SSE reconnect, no duplicate notifications after reconnect, and the Settings copy is accurate.

### I — Tests, documentation and closure

Focused server tests: schedule calculator table (DST, month boundary, end date, past once, in-minutes, invalid zone); store create/update/pause/resume/delete; transactional limits; claim idempotency; one task per conversation; conversation delete/archive pause; begin-run link atomicity; finalization for completed/failed/cancelled/interrupted/skipped; catch-up and missed-window; watchdog; five-failure pause; notification dedupe with null and repeated keys; unread count/mark/delete; retention; tool validation and budgets; scheduled context (no older messages, no attachments/plugins/deep research, baseline escaping, memory focus); `always` fallback.

Focused web tests: route parsing, schedule summary formatting, editor validation matrix, notification plain-text/link safety, bell unread state and refetch, permission state handling.

Browser gates (Chromium desktop and mobile drawer): create a task from chat using a fixture model that streams `schedule_task`; see the banner and the Scheduled row; edit title, instructions, time, timezone and model; pause/resume; run now with a fixture `notify_owner` call and see the bell; open the result; stop a run; delete with confirmation; verify no message or task is lost on reload. A test-only task-run trigger must not require waiting an hour; use "Run now" and an injected clock for schedule unit tests. Screenshots go in a new closure directory and never overwrite prior captures.

## 7. Failure, cancellation and concurrency

- A task run that cannot start (`conversation_busy`, `run_limit`, `connection_not_found`, `begin_run_failed`) becomes `skipped` and does not increment the model-failure streak. `next_run_at_ms` was already advanced at claim, so there is no tight retry loop.
- A provider failure, web-search total failure, or context-build failure settles the ordinary run as `failed`; the finalizer records the error, increments `consecutive_failures`, keeps the last successful findings, and creates one failure notification. Five in a row pauses the task.
- A server crash after claim but before `begin_run` leaves a `running` task run with no linked run; startup recovery marks it `interrupted`, records the failure, and leaves the advanced next run. A crash after `begin_run` leaves an ordinary run that the existing startup recovery marks `interrupted`; the finalizer then records it. No occurrence is retried automatically, so there is no duplicate model call or notification.
- A user cancel (`/runs/{id}/cancel` or "Stop current run") settles the run as `cancelled`. A task run cancelled by the owner is recorded but does not create a failure notification; a watchdog cancellation does.
- Pausing a task while a run is active leaves the run alone and prevents a next run. Deleting a task cancels the active run first, then deletes. Archiving/deleting the task conversation pauses the task and creates no run.
- Two server processes cannot share a data directory (existing server lock); the transactional claim is still written so a future restart cannot double-start a due occurrence.
- Notification creation is idempotent at the database level. Two concurrent `notify_owner` calls for the same task/key cannot both insert; the loser returns `duplicate`.

## 8. Migration and compatibility

Schema 19 is additive over schema 18. The migration runs inside the existing single transaction and sets `user_version=19`. A database at schema 19 opened by an older binary is refused by the existing guard. Existing conversations, runs, events, attachments, memory, widgets and exports are untouched. Tasks, task runs and notifications are excluded from the portable export; export format stays 7. Local Ops backup already copies `eggui.sqlite3`, so a full local backup preserves tasks. Import into a fresh data directory does not restore tasks; the Scheduled page is empty and the ADR states this. The provider protocol is unchanged. A provider that does not support tool calling can still run a task; it cannot conditionally notify, and `always` mode creates the notification from the final answer. Memory-off task chats remain memory-off; scheduled runs are durable, so no zero-trace claim is made.

## 9. Focused tests

- Schedule calculator: all six kinds, DST gap/fold, end date, past once, in-minutes, leap day, month 1–28, invalid zone, fixed offset, empty weekday mask.
- Store: create with limits, update schedule recompute, pause/resume, delete, one task per conversation, claim race, link atomicity, finalization statuses, recovery, retention.
- Scheduler: due start, one-at-a-time, catch-up 24-hour boundary, missed-window skip, watchdog, failure streak, inactive pause, pause/delete mid-run.
- Notifications: dedupe index, null keys, one-per-run, `always`, source URL validation, unread count, mark one/all, delete, task/conversation delete links, retention.
- Tools: `schedule_task` schema/validation, one success/three attempts, no task in a task run, no tool when disabled, `notify_owner` availability, budgets, JSON results.
- Context: bounded history, no attachments/file tools/plugins/deep research, baseline JSON escaping, memory query, current time/timezone line.
- Web/API: route parsing, editor validation, schedule summary, plain-text notification rendering, SSE refetch, permission states.

## 10. Broad tests and verification commands

Planned commands, not claimed results:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
cargo test -p eggui-server schedule -- --test-threads=1
cargo test -p eggui-server scheduled_task -- --test-threads=1
cargo test -p eggui-store scheduled_task -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

The full gate must run on a clean data directory, then after restoring a schema-18 fixture with conversations/attachments/memory, and again after a restart with a due task and a running task.

## 11. Documentation

At closure: a new `architecture/scheduled-tasks.md` (definitions, schedule rules, claim/finalize, notifications, security boundaries, known limits); update `architecture/chat-flow.md` and `architecture/conversation-storage.md` for schema 19 and task runs; update `architecture/runtime-and-http.md` for the scheduler and notification SSE; update `architecture/supported-features.md`, `README.md`, and `docs/local-operations.md` (tasks run only while the server runs; backup/export limits; notification permission). Record a requirements-to-evidence matrix in `plans/closure/scheduled-tasks/001-status.md` with commands, browser captures and known limits. Do not rewrite prior closure records.

## 12. Acceptance criteria

1. A chat request to set up an hourly monitoring task results in a visible, active task with a next-run time in the owner's timezone; the model can create it with `schedule_task`.
2. The owner can edit title, instructions, schedule, timezone, model, web search, notification mode and end date, and can pause, resume, run now, stop a run and delete.
3. A task run is an ordinary durable run; completed/failed/cancelled/interrupted are truthful; a crash does not duplicate it.
4. A scheduled run sees the task instructions and the last successful findings, not the full thread or attachments; an hourly task's context does not grow with run count.
5. `notify_owner` produces one deduplicated notification with a source link; a repeated event is suppressed; `always` mode notifies for a silent reminder.
6. The bell shows unread state; clicking opens the result; browser notifications work only with permission and an open page; the limitations are stated.
7. Deleting/archiving the task chat pauses the task; deleting the task does not delete the chat; deleting a task cancels an active run.
8. Five failures pause the task with one failure notification; a 10-minute watchdog and 24-hour catch-up behave as specified.
9. Task runs cannot use attachments, file tools, plugins, charts/widgets or deep research, even if the originating chat has them.
10. Schema 19 applies over a populated schema-18 database with no foreign-key violations; existing chats, attachments and memory are unchanged.

## 13. Stop conditions

- Stop if the schema-19 migration cannot pass `foreign_key_check` over a populated schema-18 fixture, or if the partial dedupe index behaves differently from the tested SQLite build.
- Stop if the scheduler cannot guarantee one run per due occurrence under restart; do not ship duplicate-prone background work.
- Stop if a task run can inherit attachments, file tools, plugins or deep research from its conversation; that violates the capability boundary.
- Stop if the provider context grows with the number of runs; the bounded baseline is mandatory.
- Stop if notification permission cannot be requested from a user gesture or if the in-app inbox cannot work without it. The inbox is the baseline; browser notifications are optional.
- Stop if the implementation requires email, push credentials or a public callback URL; that is a new planning line.
- Stop if the task conversation cannot be created or titled without breaking Chat M008's persisted-after-first-message behavior.

## 14. Closure and handoff

Closure requires schema-19 migration evidence, scheduler/claim/recovery tests, a real provider tool-call smoke for `schedule_task` and `notify_owner`, browser evidence for create/edit/pause/run/notify/delete, and a requirements-to-evidence matrix in `plans/closure/scheduled-tasks/001-status.md`. Hand off to Library M001 with schema 19 frozen, `AppState.workspace_notify`, the notification list API, and the scheduler maintenance hook. Promote Library M001 only after this closure record exists. Do not begin Attachments M003 (schema 21) until Library M001 closes the schema-20 slot.
