# Scheduled Tasks M001 Closure — Durable schedules, background runs and notifications

Status: **closed**

Implementation is committed. `d1eae2b` carries the schema 19 core and the scheduler, and `827717d` carries the in-chat toast rework that replaced the task banner. SQLite schema moved 18 → **19**; `MEMORY_RETRIEVAL_VERSION` stays 4; the portable export format stays **7**. Attachments M002 and all Memory closure records were left untouched.

Recommendation: **closed**. All ten acceptance criteria are met with server, unit, browser and restart evidence; the three stop conditions that were testable were checked and none triggered.

## Implementation scope

- **A — Schema 19 and store.** `crates/eggui-store/migrations/0019_scheduled_tasks.sql` adds `scheduled_tasks`, `scheduled_task_runs` and `notifications` with the due index, the one-task-per-conversation partial unique index, the `notifications_task_dedupe` partial unique index and `PRAGMA user_version=19`. `SCHEMA_VERSION = 19`. Store types and methods cover create/update/delete/get/list, conversation lookup, due listing, transactional claim, idempotent finish, recovery, run lookup by task or ordinary run, findings baseline, retention pruning, notification create/list/count/mark/delete/prune, `run_terminal_event`, conversation attach/title, and `table_counts`. The ten-active-task cap is enforced transactionally on create **and** on resume, so pausing, filling the freed slots and resuming cannot exceed it. `BeginRun` gained `scheduled_task_run_id`; the task-run link is written inside the `begin_run` transaction and must match a still-running, unlinked row in the same conversation, otherwise the whole run rolls back. Conversation delete and archive pause a linked task first. A populated-replica test applies 0001–0018, inserts a conversation, message, run, event, attachment reference and memory, then migrates and asserts `foreign_key_check` is empty, data is preserved, the partial dedupe index rejects a repeat and conversation deletion nulls links without deleting the task. `scheduled_task_active_limit_and_one_task_per_conversation` also proves the resume-cap rejection.
- **B — Schedule computation.** `crates/eggui-server/src/schedule.rs` adds bounded `ScheduleKind`/`ScheduleSpec`, validation, a pure `next_run_after(spec, after_ms)`, `describe`, `parse_time_of_day`, `parse_date_bound_ms`, `weekday_mask_from`, `format_local` and the shared `ScheduleRequest` builder. `chrono 0.4` (`clock`, `std`) and `chrono-tz 0.10` were added; the locked versions are 0.4.45 and 0.10.4. DST gap → first valid instant after the gap; fold → earlier occurrence; hourly advances by one elapsed hour; timezones are IANA-only. The plan's probe table is a test.
- **C — Scheduler loop and task-run lifecycle.** `crates/eggui-server/src/scheduled_tasks.rs` spawns one 15-second loop after `AppState::new`. It reconciles running task runs against the ordinary run's stored terminal event, applies a 10-minute watchdog, runs bounded maintenance (200-run history but never the latest successful baseline, read-notification retention, 90-day inactivity pause), and starts due tasks under the two-task-run and global eight-run limits. Catch-up coalesces a ≤24-hour-late occurrence once with `missed_count`; a later one is a `skipped/missed_window` row without a model call. Five consecutive failed/interrupted/watchdog runs move the task to `needs_attention` and create one failure notification. Startup recovery marks an orphaned claim `interrupted`, finalizes crashes and recomputes a missing next run. The trigger message is a fixed `Scheduled run · …` marker, never the title or instructions.
- **D — Scheduled-run context and capability narrowing.** `ScheduledContext` replaces the stored branch for task runs: a capability-boundary system message, delimited task instructions, a current-time/timezone/baseline-availability line, the fixed trigger, a JSON-escaped user-role baseline of the most recent successful findings, then memory and selected evidence. The stored thread, attachments, attachment profiles, conversation/project instructions and widgets are not read. Task instructions are the memory query and tool focus. `narrowed_capabilities` forces `model_ui`, `model_plugins` and the search subagent off, and deep research is refused even with a marker in the trigger.
- **E — Model tools.** `schedule_task` (ordinary chat only, flat parameters, server-side validation and next-run computation, one success in at most three attempts, JSON result with an optional `timezone_defaulted`/`web_search_disabled` warning) and `notify_owner` (scheduled runs only, one per run, stable dedupe key, HTTP(S) source with credentials stripped, `duplicate`/`already_notified` results that are not errors, `scheduled_task`/`notification` work-trace labels). `ToolRunState` gained `schedule_allowed`, `task_creation_attempts`, `task_created`, `notify_allowed`, `notify_calls` and `scheduled_task_run_id`; `run_tool_definitions` threads both flags.
- **F — Notifications API and SSE.** All list/count/mark/delete routes plus `GET /api/v1/notifications/events`. `AppState.workspace_notify` is woken after every task/notification/run-state commit; the stream sends `retry: 5000`, then `event: changed`, with a 15-second keepalive, no row replay and no held database connection. Mark-read and delete are idempotent. Deleting a task cascades notifications; deleting a conversation or pruning a task run nulls links and keeps the text.
- **G — Scheduled page, editor, run history and banner.** `#/scheduled` and `#/scheduled/<id>` with parser/round-trip tests; a `CalendarClock` sidebar row with a `needs_attention` dot; `ScheduledTasksPage`, `ScheduledTaskEditor`, `ScheduledTaskRunList` and `TaskBanner`; filters, detail panel, kebab actions, create/edit every field, pause/resume, run now, stop, delete confirmation that names the cancellation, read-only completed one-time tasks, and a disabled master switch that keeps tasks visible and editable. The in-chat banner appears from `GET /scheduled-tasks?conversation_id=…` on conversation open and after a model-created task; it states that scheduled runs do not use the chat's earlier messages or attachments. A first-use timezone banner offers the browser zone when the setting is unset.
- **H — Bell, browser notifications and Settings.** `NotificationBell` in the sidebar footer and the mobile top bar, one root-level `NotificationPanel` with unread badge, 20 most recent notifications, mark-all-read, plain-text bodies with only HTTP(S) links, click-through to the chat or the task detail, empty state and Manage tasks. Browser notifications are opt-in, requested from the button click, require a secure context and an open hidden page, and have granted/denied/default/unsupported states plus a test notification. Settings adds master/model-creation/notification/timezone controls and the accurate limitation copy.
- **I — Tests, docs and closure.** Server tests for the schedule table, store lifecycle, claim exclusivity, link atomicity, finalization, recovery, watchdog, five-failure pause, catch-up/missed window, retention, notification dedupe/unread/delete, tool budgets and results, the bounded context and JSON escaping, `always` mode, pause/delete mid-run, a page-created task adopting a chat, and Settings validation. Web tests for routes, schedule formatting, the editor validation matrix, notification plain-text/link safety, bell state/refetch, permission states and banner loading. Browser gates cover create-from-chat, banner, list, detail, run-now → `notify_owner` → bell, click-through, edit (kind/time/timezone), pause/resume, reload persistence, delete keeping the chat, manual creation with validation, stop a running run, delete, and the mobile drawer. Documentation: new `architecture/scheduled-tasks.md`; updates to `chat-flow`, `conversation-storage`, `runtime-and-http`, `supported-features`, `README.md` and `docs/local-operations.md`.

## Requirements and evidence

| Requirement (plan §12) | Evidence |
|---|---|
| 1. A chat request produces a visible, active task with a next run in the owner timezone; the model can create it with `schedule_task`. | Server `scheduled_task_tool_creates_one_task_per_run_in_three_attempts` (JSON `task_id`, `state=active`, timezone, numeric next run) and `scheduled_task_scheduler_starts_one_run_per_due_occurrence` (fixed trigger, no title/instructions). Browser `scheduled.spec.ts` sends a chat request; the fixture streams `schedule_task`; the banner and the Scheduled row appear. Capture `01-chat-banner-desktop.png`. |
| 2. The owner edits title, instructions, schedule, timezone, model, web search, notification mode and end date, and pauses, resumes, runs now, stops and deletes. | Server `scheduled_task_patch_pauses_resumes_and_edits_without_losing_the_next_run`. Browser edits the name, repeat kind, time and timezone, pauses, resumes, runs now, stops a run and deletes with confirmation; a create whose connection is deleted before the save keeps every field on screen and shows the server message (`That provider connection was not found`). Captures `02-task-detail-desktop.png`, `04-scheduled-empty-desktop.png`. |
| 3. A task run is an ordinary durable run; completed/failed/cancelled/interrupted are truthful; a crash does not duplicate. | Server `scheduled_task_finish_tracks_success_failure_and_needs_attention`, `scheduled_task_recovery_marks_an_orphaned_claim_interrupted_once`, `scheduled_task_watchdog_cancels_a_run_older_than_ten_minutes`. Restart run: the killed run became exactly one `interrupted` ordinary run and one `interrupted` task run; no duplicate history or notification. |
| 4. A scheduled run sees the instructions and last successful findings, not the thread or attachments; context does not grow with run count. | Server `scheduled_task_context_is_bounded_and_json_escapes_the_baseline` inserts older chat messages and an attachment profile, asserts neither leaks, parses the JSON baseline back to the exact escaped string, and bounds the message count. The captured provider request from a live run shows exactly the three system blocks, the trigger, the JSON baseline and no history. |
| 5. `notify_owner` creates one deduplicated notification with a source link; repeats are suppressed; `always` mode notifies a silent reminder. | Server `scheduled_task_notify_owner_is_one_per_run_and_dedupes_across_runs` (created, already_notified, cross-run duplicate, `javascript:` rejected) and `scheduled_task_always_mode_posts_the_final_answer_when_the_model_is_silent`. Browser run-now shows the notification and source link. Capture `03-notification-bell-desktop.png`. |
| 6. The bell shows unread state; clicking opens the result; browser notifications work only with permission and an open page; the limits are stated. | Web `scheduled-state.test.ts` (unread load/refetch, mark one/all, delete, click-through, task fallback, granted/denied/unsupported) and `scheduled.test.ts` (link safety). Browser opens the bell, marks read, clicks through to the chat. Settings states the server-running and open-page limits. |
| 7. Deleting/archiving the task chat pauses the task; deleting the task keeps the chat; deleting a task cancels an active run. | Store `scheduled_task_migration_applies_over_a_populated_schema_18_replica` (delete pauses, links null), `one_time_task_completes_and_archive_pauses`; server `scheduled_task_pausing_mid_run_prevents_a_next_run_and_delete_cancels`; browser delete asserts the chat still exists and the confirmation names the cancellation. |
| 8. Five failures pause with one failure notification; a 10-minute watchdog and 24-hour catch-up behave as specified. | Server `scheduled_task_five_failed_runs_pause_the_task_with_one_notification`, `scheduled_task_catches_up_three_hours_and_skips_thirty_hours`, `scheduled_task_watchdog_cancels_a_run_older_than_ten_minutes`. Restart run: one `catch_up` completed with `missed_count=1`, one `failure` notification, one due-task run total. |
| 9. Task runs cannot use attachments, file tools, plugins, charts/widgets or deep research. | `narrowed_capabilities` test, the bounded-context test passing an attachment profile and asserting it is absent, `run_tool_definitions` tests showing only `notify_owner` (never `schedule_task` or research) in a task run, and the ADR/written capability boundary. No file tool exists in this baseline, so none is advertised. |
| 10. Schema 19 applies over a populated schema-18 database with no foreign-key violations; existing chats, attachments and memory are unchanged. | Rust `scheduled_task_migration_applies_over_a_populated_schema_18_replica`. Real fixture migration (below): 18 → 19 with both memories, the conversation, both messages, all ten attachments, the reference and zero foreign-key violations preserved. |

## Verification

The e2e suite ran on `EGGUI_E2E_PORT=4273` because loopback port 4173 is held by an unrelated `ssh` process on this machine; the mock-provider port stayed at its default 4174. Rust commands were run offline (`CARGO_NET_OFFLINE=true` / `--offline`) because the environment notes allow the local cargo cache; the locked chrono/chrono-tz versions resolve from it.

```text
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
  passed (no output)

cargo clippy --workspace --all-targets -- -D warnings
  passed (no warnings)

cargo test --workspace --all-targets -- --test-threads=1
  eggui-core unittests: 11 passed; 0 failed
  eggui-integrations unittests: 25 passed; 0 failed
  eggui-server unittests: 307 passed; 0 failed
  eggui-store unittests: 120 passed; 0 failed
  total 463 passed; 0 failed

cargo test -p eggui-server schedule -- --test-threads=1
  30 passed; 0 failed (277 filtered)

cargo test -p eggui-server scheduled_task -- --test-threads=1
  15 passed; 0 failed (292 filtered)

cargo test -p eggui-store scheduled_task -- --test-threads=1
  6 passed; 0 failed (114 filtered)

npm --prefix web run check
  svelte-check found 0 errors and 0 warnings

npm --prefix web run test
  41 files passed; 482 tests passed

npm --prefix web run build
  built (vite)

EGGUI_E2E_PORT=4273 npx playwright test
  clean data directory: 73 passed (2.6m)
  migrated schema-18 fixture: 73 passed (2.6m)
  restart-seeded data directory: 73 passed (2.6m)
```

Observed non-reproducible failures (reported, not hidden):

- An early clean run recorded `71 passed / 2 failed` while an unrelated debug EggUI process from this session still held the widget sandbox port 4175. After it was killed the gate passed. That run was environment contamination, not a product result.
- A clean run recorded `72 passed / 1 failed` in `plugins.spec.ts` with one CSP console message (`Framing 'http://127.0.0.1:4175/' violates … frame-ancestors 'none'`). The same spec then passed 3/3 in isolation and the next full clean run passed 73/73.
- A migrated-fixture run recorded `72 passed / 1 failed`: `ui-milestones.spec.ts` "the sixth link from one widget within a minute is refused and displayed" timed out inside the sandboxed widget waiting for its link counter. `ui-milestones.spec.ts` then passed 14/14 in isolation and the migrated gate rerun passed 73/73.

All three failures are in the pre-existing plugin/widget sandbox path, none reproduces in isolation, and no scheduled-task code path is involved. They are recorded as residual environmental flakes rather than fixed defects; the scheduled-task specs passed in every full run.

The full gate was run three times as the plan requires:

1. **Clean data directory.** `target/e2e-data` was absent; the server created schema 19 from scratch. `73 passed`. Afterward the database reported `user_version = 19` and zero `PRAGMA foreign_key_check` rows.
2. **Restored schema-18 fixture with conversations/attachments/memory.** The fixture was a copy of a real schema-18 data directory, populated with one conversation, two messages, ten attachments, one message reference and two global memories (`schema=18, conversations=1, messages=2, attachments=10, message_attachments=1, memories=2, fk_violations=0`). The suite migrated it on startup and passed `73 passed`. A separate isolated start of the same fixture, with no tests running, observed `schema=19, memories=2 (Release day, Tone, both active), conversations=1, messages=2, attachments=10, message_attachments=1, fk_violations=0`, proving the migration preserved the fixture and left no foreign-key violations.
3. **Restart with a due task and a running task.** First, a direct restart run: one task was made overdue by 5 minutes while the server was stopped, another was started with `run-now` and a slow fixture model and the server was killed (`kill -9`) mid-run. Before restart: the task run was `running` with a linked run and the ordinary run was `streaming`. After restart and 30 seconds: the running task became `interrupted` with `error_code=interrupted` and one counted failure; the ordinary run was `interrupted`; the due task produced exactly **one** `catch_up` run (`missed_count=1`) that completed; the due task's run count was exactly 1; the notification table held one `failure` and one `task` notification (no duplicates); `PRAGMA foreign_key_check` was empty. Second, the full browser gate was run on a data directory seeded with an active task 60 s overdue and a `running` task run with no linked ordinary run: `73 passed` (2.6m). The seeded due task used an unavailable connection, so its start path recorded a skip rather than a model call; the live catch-up path is covered by the direct restart run above.

## Browser captures

Stored under `plans/closure/scheduled-tasks/001/screenshots/` (a new directory; no earlier capture was overwritten):

- `01-chat-banner-desktop.png` — in-chat task banner after the model created a task.
- `02-task-detail-desktop.png` — Scheduled detail panel with instructions, facts and run history.
- `03-notification-bell-desktop.png` — bell popover with an unread notification and its HTTP(S) source link.
- `04-scheduled-empty-desktop.png` — empty state after deletion.
- `05-scheduled-mobile-drawer.png` — 390 px drawer with the Scheduled row.

## Migration impact

- Additive schema 19: three tables, two partial unique indexes and two ordinary indexes. No existing table is rebuilt and no existing row is rewritten. `PRAGMA user_version` moves 18 → 19 inside the existing single migration transaction.
- Existing conversations, runs, events, attachments, memory, widgets and exports are unchanged; the populated-replica test and the real fixture migration above prove the preserved row counts and values.
- A schema-19 database opened by an older binary is refused by the existing version guard; `older_binaries_refuse_a_schema_eighteen_database` writes `SCHEMA_VERSION + 1` and proves the refusal.
- Tasks, task runs and notifications are excluded from the portable export, which stays format 7; `eggui backup` copies `eggui.sqlite3`, so a local backup preserves them. Import into a fresh directory leaves the Scheduled page empty (documented in the ADR and `docs/local-operations.md`).
- `table_counts` now includes the three tables so diagnostics and zero-trace-style tests see them.
- SQLite schema 19 cannot be rolled back automatically; restore the previous data directory from a backup to downgrade.

## Deviations from the plan text

- **Provider smoke.** The plan's closure section asks for a "real provider tool-call smoke". This session's binding constraints forbid calling a real model provider, so the `schedule_task` and `notify_owner` tool-call smoke used the repository's fixture provider (`web/e2e/mock-provider.mjs`, model `task-model`) through the real server, store, run journal and scheduler. No external provider, credential or network egress was used. A live-provider smoke remains a residual, explicitly unclaimed step.
- **Dependency resolution.** `chrono 0.4.45` and `chrono-tz 0.10.4` resolved from the local cargo cache with `CARGO_NET_OFFLINE=true`; the lock file is updated.
- **Port workaround.** Loopback port 4173 is held by an unrelated `ssh` process, so every browser gate used `EGGUI_E2E_PORT=4273` with the default mock-provider port 4174.

## Known limits and residual risks

- Tasks run only while `eggui serve` runs. A restart may run one coalesced catch-up (≤24 hours late) or record `skipped/missed_window` for a longer gap; at-most-once semantics can lose one occurrence but never duplicate a notification.
- One chat per task and one task per chat; ten active tasks and two concurrent task runs; 200 runs retained per task plus the latest successful baseline; no portable task export.
- No event triggers, webhooks, chaining, shared links, task attachments, per-task plugins, deep research, email, SMS, mobile push or service-worker push.
- Browser notifications need permission, a secure context (loopback qualifies) and an open, hidden page; the in-app bell is the baseline and nothing is delivered while EggUI is stopped.
- Prompt injection from web content can still influence whether a run notifies. Mitigations are the narrowed capability surface, one task creation per run, no model-facing update/delete/pause tool, visible instructions, plain-text notifications and owner-editable schedules; injection is not eliminated.
- The task title renames its chat only while that chat still carries the previous task title. A chat titled from the owner's first message is preserved (browser test 1 asserts this), so a chat-created task can have a different chat title.
- The mobile drawer opens with the Scheduled row visible; the bell popover is one root-level panel, so it is not clipped by the sidebar's backdrop-filter containing block.
