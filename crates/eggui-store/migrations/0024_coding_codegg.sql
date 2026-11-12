-- Coding M003: CodeGG ACP delegation.
--
-- Additive over schema 23. A workspace gains the CodeGG session it is bound
-- to and the model/agent/network the owner configured for it; a scheduled task
-- run gains the extended watchdog deadline that a coding call requests.
--
-- Rules encoded here:
--   * `codegg_session_id` is the daemon-side session id. It is nullable: a
--     workspace that has never run CodeGG, or whose session was lost, starts a
--     new one. No prompt text, transcript or credential is stored.
--   * `network_mode` records the mode the running VM was started with, so a
--     change is a stop/start rather than a mutation of a live VM.
--   * `scheduled_task_runs.coding_deadline_ms` extends the watchdog only when a
--     coding call is in flight; a NULL keeps the ten-minute watchdog exactly.
--   * `scheduled_task_runs.coding_workspace_id` is the durable pointer to the
--     workspace a run built in. It is ON DELETE SET NULL so deleting the
--     workspace never deletes run history.
--   * No row is inserted or rewritten by this migration.

ALTER TABLE coding_workspaces ADD COLUMN codegg_session_id TEXT;
ALTER TABLE coding_workspaces ADD COLUMN codegg_model TEXT;
ALTER TABLE coding_workspaces ADD COLUMN codegg_agent TEXT;
ALTER TABLE coding_workspaces ADD COLUMN network_mode TEXT;

ALTER TABLE scheduled_task_runs ADD COLUMN coding_deadline_ms INTEGER;
ALTER TABLE scheduled_task_runs ADD COLUMN coding_workspace_id TEXT
  REFERENCES coding_workspaces(id) ON DELETE SET NULL;

PRAGMA user_version=24;
