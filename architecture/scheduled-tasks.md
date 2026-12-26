# Scheduled tasks and notifications

Scheduled tasks are durable, owner-editable jobs that run inside the EggUI server process. A task stores a title, self-contained instructions, a bounded recurrence, an IANA timezone, a model reference, a web-search flag, a notification mode and a lifecycle state. Each occurrence becomes one ordinary EggUI run with the same durable event journal, cancellation and terminal truthfulness as an interactive chat, plus a narrower capability surface. The subsystem is specified by [Scheduled Tasks M001](../plans/implementation/scheduled-tasks/001-schedules-background-runs-and-notifications.md) and [ADR-0015](../plans/adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md).

There is no external scheduler, queue, daemon, systemd unit, launch agent, email provider or push service. Tasks run only while the EggUI server runs.

## Data model (schema 19)

- `scheduled_tasks` — the definition and lifecycle. `conversation_id` is nullable and `ON DELETE SET NULL`, with a partial unique index so one chat owns at most one task. `state` is `active`, `paused`, `needs_attention` or `completed`. `next_run_at_ms` is precomputed by the server.
- `scheduled_task_runs` — one row per claimed occurrence with the instruction snapshot, trigger (`schedule`, `manual`, `catch_up`), status (`running`, `completed`, `failed`, `cancelled`, `interrupted`, `skipped`), the linked ordinary `run_id` (unique), bounded findings, error code/message and `missed_count`.
- `notifications` — plain-text local records with an optional HTTP(S) `source_url`, an optional stable `dedupe_key`, read state and nullable links to task, task run, conversation and run. The partial unique index on `(task_id, dedupe_key)` suppresses a repeated event; repeated `NULL` keys remain allowed for owner/system notifications.

Tables are additive; existing conversations, runs, events, attachments, memory, widgets and exports are untouched. Tasks, task runs and notifications are excluded from the portable export (format stays 7); the Local Ops SQLite backup preserves them.

Creating a task and editing one through `PATCH /api/v1/scheduled-tasks/{id}` validate the model binding as one pair: either neither field is sent (the binding is unchanged), or both `model_connection_id` and `model_id` are sent as non-empty trimmed strings and the connection exists. A half binding or empty value returns 400 `invalid_task`; an unknown connection returns 400 `connection_not_found`, matching creation and bot patching. The model id is not discovery-validated, so an offline owner can pin a known model id.

## Recurrence rules

`once`, `hourly`, `daily`, `weekdays` (Monday–Friday), `weekly` (non-empty weekday mask, bit 0 = Monday) and `monthly` (day 1–28). The minimum recurring interval is one hour. There is no cron or RRULE parser and no general expression editor.

- A spring-forward gap resolves to the first valid instant after the gap (02:30 that does not exist runs at 03:00).
- An ambiguous fall-back time uses the earlier occurrence.
- `hourly` advances by one elapsed hour, so a fall-back day does not run the same wall-clock hour twice.
- A recurring schedule may carry an end date (23:59:59.999 local, inclusive).
- The timezone must be an IANA name from `chrono_tz::TZ_VARIANTS`; fixed offsets are rejected.
- `next_run_after(spec, after_ms)` is pure and never reads the wall clock, so tests are deterministic.

`in_minutes` (1–10080) is a creation-time convenience for a one-time task; it is converted to an absolute instant immediately.

## Claim, run and finalize

1. The scheduler ticks every 15 seconds. It reconciles running task runs, applies the watchdog, runs maintenance about every six hours and starts due tasks.
2. Starting is capped at two concurrent task runs and by the existing eight-active-run limit. `claim_scheduled_task` runs in one immediate transaction: it re-checks that the task is active and due, rejects a second running run for the same task, inserts the `running` history row with the instruction snapshot, advances `next_run_at_ms` and increments `run_count`. A crash after the claim can lose one occurrence; it can never duplicate one.
3. The ordinary run is created through `begin_run` with `scheduled_task_run_id`. The task run's `run_id` is written inside the same transaction and the update must match a still-running, unlinked row in the same conversation, so a deleted task or a concurrent purge rolls the whole run back.
4. A task run that cannot start becomes `skipped` with `conversation_busy`, `run_limit`, `connection_not_found` or `begin_run_failed`. `connection_not_found` is the run-time fallback for a stored connection deleted after the task was saved. A skip never counts as a model failure and never retries tightly because the next occurrence was already advanced.
5. The trigger message is a fixed marker such as `Scheduled run · 2026-11-09 14:00 EST America/New_York`. It is never the task title or its instructions, so neither can select deep research or another provider path.
6. The reconciler reads the ordinary run's stored terminal event. `Completed` supplies `final_text` for the findings; when the final text is empty but the run created a notification, the notification's bounded body becomes the findings; a successful run with neither keeps the previous baseline. `Failed` records the code and message, `Interrupted` and a watchdog cancellation count as failures, and an owner `Cancelled` does not.
7. Five consecutive failed, interrupted or watchdog-cancelled runs move the task to `needs_attention` with `pause_reason='failures'`, clear the next run and create one failure notification. A paused task keeps its active run; pausing only prevents the next occurrence. Deleting a task cancels its active run and cascades its runs and notifications.
8. A task run older than ten minutes without a terminal outcome is cancelled by the watchdog, finalized as `cancelled` with `error_code='watchdog'`, and counted as a failure. Coding M003 extends that window: the first `build_software` call sets `coding_deadline_ms = now + 30 minutes`, and the watchdog fires at `max(started_at_ms + 10 minutes, coding_deadline_ms)`. A run that never calls coding keeps the ten-minute window exactly. Finishing, cancelling or failing clears the deadline, so a later run never inherits it, and a deadline survives a restart because it is a column, not a timer.
9. Catch-up: a due occurrence at most 24 hours late runs once with `trigger='catch_up'` and a recorded `missed_count`; a later one inserts a `skipped` row with `error_code='missed_window'` and advances to the next future occurrence without a model call.
10. Maintenance prunes task runs beyond 200 per task while always keeping the most recent successful run (the baseline), prunes read notifications older than 90 days, and pauses an active task with a successful run and no success for 90 days (`pause_reason='inactive'`).

`GET /api/v1/scheduled-tasks/{id}/runs` is the durable history. `POST .../run-now` claims a `manual` occurrence; `POST .../cancel-run` cancels the linked ordinary run.

## Bounded provider context

A scheduled run never replays the task conversation. `branch_messages_for_provider` builds, in order:

1. a system message stating that this is an owner-created scheduled task and that the instructions do not grant attachments, file tools, plugins, code execution or extra tools;
2. a delimited `<<<TASK INSTRUCTIONS>>>` block from the run's instruction snapshot;
3. a system line with the current local time, timezone, scheduled instant, whether a previous successful run exists, web-search availability and the notification policy;
4. the short trigger message;
5. a user-role JSON block containing the most recent successful findings, framed as untrusted prior model output. The baseline is serialized as JSON, never as raw prose, so quotes, newlines and closing tags cannot escape the frame;
6. the normal memory block and selected web evidence.

The stored branch, attachments, attachment profiles, conversation instructions, project instructions and widgets are not read. The task instructions are also the memory-retrieval query and the tool focus. The context size therefore does not grow with run count.

## Capability boundary

A scheduled run uses the ordinary `begin_run`/`dispatch_run` path with these forced restrictions: `model_ui`, `model_plugins` and the regular-search subagent are off; attachment profiles and file tools are skipped; deep research is refused even if the trigger contains a marker; and the only model tools advertised are the web-search tools, `memory_search` when memory applies, `notify_owner` when notifications are enabled and it is a task run, and `build_software` when coding is enabled, the runtime is ready and the coding image is pinned. `schedule_task` is never advertised in a task run, so a task cannot create or chain another task.

`build_software` runs under the same per-run budget as in an ordinary chat: at most three calls (Settings 1–5), 45 minutes of coding wall time and 1,800 seconds per call. Before starting a call the server compares the remaining deadline with the per-call budget; a call that could not finish is refused with `coding_deadline_reached` rather than being killed mid-write. The run then finalizes normally with whatever it has. A coding turn that would exceed the deadline never truncates a file write.

## Model tools

`schedule_task` is advertised in an ordinary chat only when scheduled tasks and model creation are enabled, a model connection exists and the conversation has no task. It uses flat parameters (`title`, `instructions`, `schedule_kind`, `timezone`, `time`, `weekdays`, `day_of_month`, `in_minutes`, `start_date`, `end_date`, `notification_mode`, `web_search`), validates and computes the next run in the server, creates the task in the current conversation and returns JSON with the task id, schedule summary, timezone, next run and an optional `timezone_defaulted` or `web_search_disabled` warning. At most three attempts and one success per run; validation failures are tool results.

When a run completed at least one coding call, the notification body gains one plain-text line inside its existing 2,000-character bound: `Coding: <workspace title> — <first 200 characters of the summary>`. Coding M004 adds one further line per captured artifact: `Artifact: <title> — open the task chat to view it.` The bytes, the workspace path and the artifact path never enter the notification; the conversation link and the persisted `coding_artifact` card remain the durable pointers, so the card survives a restart. A scheduled run uses the same post-turn capture path as an ordinary run. No notification schema changes.

`notify_owner` is advertised only in a scheduled task run when notifications are enabled. It takes `title`, `body`, `dedupe_key` and an optional `source_url`, strips URL credentials, validates HTTP(S), caps the URL at 2,048 characters and creates at most one notification per run. A duplicate `(task_id, dedupe_key)` returns `{"created":false,"reason":"duplicate"}`; a second call in the same run returns `{"created":false,"reason":"already_notified"}`. Neither is an error. When `notification_mode='always'` and the finalizer sees a completed run that created no notification, it posts the final answer as one.

## Notifications and surfaces

`GET /api/v1/notifications` returns the durable list (with the task title), `GET /api/v1/notifications/unread-count` a cheap count, `POST /api/v1/notifications/{id}/read`, `POST /api/v1/notifications/read-all` and `DELETE /api/v1/notifications/{id}` are idempotent mutations. `GET /api/v1/notifications/events` is a change-only SSE stream: an initial `retry: 5000` comment, then `event: changed` on a `workspace_notify` wake-up or a 15-second keepalive. It never replays rows; a reconnect refetches the list.

Notification text is always rendered as plain text. Only absolute `http`/`https` URLs become links, with `rel="noopener noreferrer"`. There is no HTML rendering of a notification body.

The bell appears in the sidebar navigation on desktop and in the top bar on narrow layouts, with an unread badge and a popover of the 20 most recent notifications. Clicking marks it read and opens its chat, or the task detail when the chat is gone. Browser notifications are opt-in from Settings and require `Notification.requestPermission()` from a click, a secure context (loopback qualifies) and an open, hidden page. There is no service worker, push subscription, email or mobile push, and no notification is delivered while EggUI is stopped; the in-app bell is the baseline surface.

## Settings

`scheduled_tasks_enabled`, `scheduled_task_model_creation`, `task_notifications_enabled` and `timezone` round-trip through `GET/PATCH /api/v1/settings`. The master switch stops new runs while keeping existing tasks visible, editable, pausable and deletable. The timezone is an IANA name validated by the server; the UI offers the browser's timezone when it is unset.

## Space page refresh (schema 66)

A scheduled page refresh is an ordinary scheduled-task run scoped by `scheduled_tasks.page_id`, not a second scheduler. Its run appears in the task's durable history and consumes the normal token budget. A failed refresh notifies once. Archiving the page pauses its refresh task; a run that finds an archived page fails closed. The global `space_refresh_enabled` setting gates scheduled refresh only; manual refresh is not gated by it.

Page sources and proposals are not part of portable export (format stays 13); an imported page has no sources and `auto_apply = 0`.

## Lifecycle interactions with chats

A task either adopts the chat where it was created or lazily creates and titles a conversation on its first run. Renaming a task renames that conversation only while the chat still carries the previous task title, so a manually renamed chat is not overwritten. Deleting the chat pauses the task (`pause_reason='conversation_deleted'`) and nulls its conversation link without deleting the task; archiving pauses it with `conversation_archived`. Deleting a task never deletes the chat. Project context is organizational only: project instructions and project files never enter a scheduled run.

## Known limits

- Tasks do not run while the server is stopped. A restart may run one coalesced catch-up occurrence (at most 24 hours late) or record a `skipped` row for a longer gap.
- At-most-once semantics mean a crash can lose an occurrence; it never duplicates a notification.
- A task can own at most one chat and one chat at most one task. There are at most ten active tasks and two concurrent task runs.
- No event triggers, webhooks, chaining, shared links, task attachments, per-task plugins, deep research, portable task export or multi-owner tasks.
- Prompt injection from web content can still influence whether a run notifies. The mitigations are the bounded capability surface, one task creation per run, no destructive task tool, visible instructions, plain-text notifications and owner-editable schedules; injection is not eliminated.
