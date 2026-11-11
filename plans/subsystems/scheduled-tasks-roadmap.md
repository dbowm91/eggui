# Scheduled Tasks Roadmap

Status: M001 closed at schema 19 under [ADR-0015](../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md); see [the closure record](../closure/scheduled-tasks/001-status.md). M002 is future, not authorized.

Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, [ADR-0001](../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0008](../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md), [ADR-0009](../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md), [ADR-0015](../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md).

## Owner / invariants

Own durable task definitions, bounded recurrence, the local scheduler, task-run lifecycle, previous-run baselines and local notifications. A scheduled run is an ordinary durable generation run: it has a stable run ID, an explicit terminal outcome, replayable events and honest cancellation. Never let a task use attachments, plugins, code execution, arbitrary network fetch beyond the existing web-search tools, or deep research. Never let untrusted web content update or delete a task. Never notify for a duplicate event when a dedupe key was supplied. Never run more than one occurrence per task at a time, more than ten active tasks, or more often than once per hour. Tasks do not run while the EggUI server is stopped; that limitation is stated in the UI, not hidden.

## State and milestones

**M001 — Durable schedules, background runs and notifications** (capability; closed). Schema 19. Task definitions with `once`/`hourly`/`daily`/`weekdays`/`weekly`/`monthly` schedules in an IANA timezone; DST gap/fold policy; a server-side scheduler with transactional claim, coalesced catch-up, a ten-minute watchdog and five-failure auto-pause; task conversations and bounded scheduled-run context using the most recent successful findings; a `schedule_task` model tool; a task-only `notify_owner` tool with `(task_id, dedupe_key)` suppression; durable local notifications, an SSE change signal, an in-app bell and optional browser notifications while the page is open; a Scheduled page with full owner editing, pause/resume, run-now, stop-current-run, run history and an in-chat task banner. See [the M001 plan](../implementation/scheduled-tasks/001-schedules-background-runs-and-notifications.md).

**M002 — Deferred parity and integrations** (future; not authorized). Flexible morning/afternoon/evening windows, task templates, shared task links, event-triggered tasks (Gmail/Slack/GitHub-style webhooks), email or mobile push, and per-task tool/plugin settings. Each requires a new ADR and a separate security review. Event triggers in particular introduce credentials, webhook authenticity and remote event delivery, and are not an extension of M001.

## Acceptance / risks

The schedule calculator must be deterministic across DST gaps and folds, timezone changes and month boundaries. The claim/finalize path must be idempotent across restart and must not duplicate a run or a notification. The notification dedupe index must be tested with multiple null keys and repeated keys. Task runs must not inherit attachments, file tools or plugins from the originating chat. The provider context must remain bounded after thousands of runs. Browser notification permission is optional and not a substitute for the durable in-app inbox. Known limits at M001 closure: no notification when EggUI is not running, no email/push, at-most-once run delivery, no event triggers, no shared tasks, and no task attachments.
