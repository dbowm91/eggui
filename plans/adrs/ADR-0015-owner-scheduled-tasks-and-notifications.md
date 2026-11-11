# ADR-0015 — Owner-scheduled background tasks and local notifications

Status: accepted, 2026-11-09.

Related: [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0008](ADR-0008-owner-controlled-scoped-memory-and-incognito.md), [ADR-0009](ADR-0009-adaptive-web-search-budgets-and-search-subagent.md), [ADR-0014](ADR-0014-local-document-ingestion-and-file-tools.md).

## Context

The owner asked for ChatGPT-style scheduled tasks: a chat can ask the model to set up a recurring or one-time job, the owner can fully edit it, and it runs later without an open browser. The motivating example is an hourly check of a website and an X/Twitter account for Codex reset announcements, comparing each check with the previous successful one and notifying only about a genuinely new announcement.

EggUI already has durable conversations, runs, run events, a tool loop, a background memory-job worker, and per-run SSE. It has no scheduler, no task definition, no notification record, and no way for a model to create a durable future action. ChatGPT's published behavior is the product reference: a **Scheduled** page in the sidebar lists active tasks, a task can be created in chat or on that page, tasks are tied to a chat, deleting or archiving that chat pauses the task, tasks cannot run more than once per hour, unattended tasks may auto-pause, monitoring tasks use previous runs and notify only when there is something worth reporting, and notifications are push/email rather than a local durable inbox.

EggUI is a single-owner, loopback-only, local-first process. It cannot depend on an external scheduler, queue, email provider, or push service. Scheduled work must still be ordinary EggUI generation: durable, replayable, cancellable, and honest about terminal state.

## Decision

1. **Durable task definitions in SQLite.** A scheduled task is a row with a title, self-contained instructions, a recurrence, an IANA timezone, a model reference, a web-search flag, a notification mode, and lifecycle state. Task runs and notifications are separate durable rows. This is schema 19.

2. **A bounded recurrence model, not cron.** The supported schedules are `once`, `hourly`, `daily`, `weekdays`, `weekly` (one or more weekdays) and `monthly` (day 1–28). The minimum interval is one hour, matching ChatGPT's published limit. A full cron or RFC 5545 RRULE parser is deliberately not implemented. Each task stores an IANA timezone and a precomputed UTC `next_run_at_ms`.

3. **DST policy is explicit.** A local time that does not exist during a spring-forward gap runs at the first valid instant after the gap. An ambiguous local time during a fall-back fold uses the earlier occurrence. Hourly schedules advance by one hour of elapsed time, not by wall-clock reconstruction, so they do not duplicate an hour. These rules were probed against `chrono` 0.4.45 and `chrono-tz` 0.10.4.

4. **The scheduler lives in the EggUI server process.** A single loop ticks every 15 seconds, claims due tasks transactionally, starts at most two task runs at a time, and reconciles running task runs against their ordinary generation run. There is no external daemon, systemd unit, launch agent, or queue. Consequently, tasks do not run while the EggUI server is stopped. On restart, a single coalesced catch-up run is allowed when the task is at most 24 hours late; a longer gap is recorded as `skipped` and the next future occurrence is scheduled. Runs are at-most-once per occurrence: a crash can lose an occurrence, never duplicate a notification.

5. **One task per conversation; the conversation is a run log.** A task either adopts the chat where it was created or lazily creates a conversation titled with the task title. It appends one trigger message and one assistant answer per run. Deleting or archiving that conversation pauses the task. A task created in a project chat remains in that project for organization, but project instructions and project files are not part of the scheduled run context. The task conversation is not the model's context: a scheduled run receives a bounded context of the task instructions, the current local time, the most recent successful findings, memory and web evidence. It does not replay the full thread. This keeps an hourly task bounded for years and makes the previous-run baseline explicit.

6. **Scheduled runs are ordinary runs with a narrower capability surface.** They use the existing `begin_run`/`spawn_dispatch_run` path, run events, cancellation and terminal truthfulness. They may use the regular `web_search`/`web_fetch` tools and memory. They do not advertise the regular-search `research` subagent, attachments, attachment grounding, file tools, plugins, in-chat charts/widgets, or deep research. They have no write, shell, network-fetch-beyond-web-search, or task-chaining capability. These exclusions are capability boundaries, not prompt requests.

7. **The model can create a task; the owner can edit everything.** An ordinary chat advertises a `schedule_task` function when scheduled tasks and model creation are enabled. It creates one task, in the current conversation, with model-computed schedule fields and self-contained instructions. There is no model-facing update, pause, resume or delete function. The owner can edit the title, instructions, schedule, timezone, model, web-search flag, notification mode, end date and state from the Scheduled page or the in-chat task banner. This satisfies "allow the model to set them" without granting destructive authority.

8. **Notifications are durable local records plus two local surfaces.** A scheduled run may call `notify_owner` at most once. The tool takes a title, a plain-text body, an optional HTTP(S) source URL, and a required stable dedupe key. A unique `(task_id, dedupe_key)` index suppresses the same event across runs. `notification_mode = always` creates a notification from the final answer if the model did not call the tool; `model_decides` is the default for monitoring tasks. Notifications appear in an in-app bell with unread state and, when the owner grants permission, as browser notifications while the EggUI page is open. There is no email, SMS, mobile push, service-worker push, or notification when EggUI is not running. Notification text is plain text, never HTML.

9. **Failure and inactivity are visible, not silent.** Five consecutive failed, interrupted or watchdog-cancelled runs move the task to `needs_attention` and create one failure notification. A ten-minute watchdog cancels a task run that never settles. An active task with no successful run for 90 days is paused as inactive. A failure never changes the last successful baseline.

10. **Deleting a task cancels its active run.** This deliberately diverges from ChatGPT, which lets an active run finish. A deleted task must not keep spending model or web resources unattended. Pausing a task does not cancel an active run; the task panel offers a separate "Stop current run" action.

11. **Settings and portability.** Settings add a master enable, a model-creation enable, a notification enable, and a default IANA timezone. Tasks, task runs and notifications are excluded from the portable JSON export in this milestone; the Local Ops backup already copies the SQLite database and therefore preserves them. This is documented rather than implied.

## Consequences

- Schema 19 adds `scheduled_tasks`, `scheduled_task_runs` and `notifications`, with due and dedupe indexes.
- The server gains a scheduler module, a bounded schedule calculator, a notification SSE signal, a `schedule_task` tool, a `notify_owner` tool, and task-aware provider context.
- The Scheduled page, task editor, in-chat task banner and notification bell become the owner's trust surface. A model-created task is immediately visible and editable.
- Task runs can consume provider tokens and web-search budget while the owner is away. The one-hour minimum, ten-active-task cap, two-run concurrency cap, ten-minute watchdog and auto-pause bound that cost.
- The largest residual risk is prompt injection from web content influencing the model's tool calls. Mitigations are: one task creation per run, no model-facing destructive task tool, no attachments/plugins/deep research in task runs, visible task instructions, plain-text notifications, and owner-editable schedules. The ADR does not claim injection is eliminated.
- Tasks are not a general agent harness, event-triggered automation, a code-execution facility, a shared-task feature, or a remote scheduling service.

## Affected subsystems

Scheduled tasks (new), Chat UX (Scheduled page, task banner, notification bell), Persistence (schema 19, task-run recovery), Provider connectivity (task-run model invocation and tool calls), Integration (web search inside task runs), Memory (read-only task context), Local Operations (background execution, backup and export limits).

## Alternatives considered

- **External cron/systemd/launchd.** Rejected: per-OS packaging, no task semantics, no application cancellation, and a second lifecycle to secure.
- **Reuse the memory job queue.** Rejected: it has no recurrence, no owner editing, no notifications, and different failure semantics.
- **Browser-only timers.** Rejected: tasks must run while the page is closed.
- **Full RRULE/cron expressions.** Rejected: a large parser and UI for schedules the product does not need; a bounded enum is testable and understandable.
- **Email or mobile push.** Rejected: credentials, identity, and an external dependency contradict the local-first default.
- **Let the model update or delete tasks.** Rejected: destructive tool authority from untrusted web context is not justified. The owner edits; the model creates.
- **Replay the entire task conversation to the model.** Rejected: unbounded context and an implicit, unauditable baseline.

## Compatibility

Schema 19 is additive. A database at schema 19 opened by an older binary is refused by the existing version guard. Existing conversations, runs, events, attachments, memory and exports are unchanged. Export format stays 7; tasks and notifications are local-only in this milestone. The provider protocol is unchanged: `schedule_task` and `notify_owner` are ordinary function definitions. A provider without tool calling can still run a task; it just cannot conditionally notify, and `always` mode posts the final answer. Memory-off task chats stay memory-off. Scheduling adds durable background activity, so no task feature may claim zero-trace behavior.
