-- Scheduled tasks M001: durable task definitions, task runs and notifications.
--
-- Additive only. Existing conversations, runs, events, attachments, memory,
-- widgets and exports are untouched. Tasks, task runs and notifications are
-- local-only in this milestone: the portable export format stays 7.
--
-- Lifecycle rules encoded here:
--   * `scheduled_tasks.conversation_id` is nullable and ON DELETE SET NULL so a
--     deleted chat never destroys the task definition; the store pauses the
--     task before the delete.
--   * A conversation owns at most one task (partial unique index).
--   * `scheduled_task_runs.run_id` is unique and ON DELETE SET NULL: one
--     ordinary run maps to at most one task run, and pruning a run keeps the
--     task history row.
--   * `(task_id, dedupe_key)` is unique when a key is present; multiple NULL
--     keys stay allowed so owner/API notifications need no dedupe key.
--   * Notification text is plain text. `source_url` is validated HTTP(S) by
--     the server, never HTML.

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
