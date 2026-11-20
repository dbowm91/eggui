-- A004: hierarchical accounting, lifecycle audit, coordination and verification.
-- Keep the A003 call key: a replay of one run event cannot double-charge.
ALTER TABLE agent_usage_calls ADD COLUMN agent_id TEXT REFERENCES agents(id) ON DELETE CASCADE;
ALTER TABLE agent_usage_calls ADD COLUMN root_agent_id TEXT REFERENCES agents(id) ON DELETE CASCADE;
ALTER TABLE agent_usage_calls ADD COLUMN group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL;
ALTER TABLE agent_usage_calls ADD COLUMN work_source TEXT NOT NULL DEFAULT 'run'
  CHECK(work_source IN ('run','subagent','lead','verification','extraction','maintenance'));
ALTER TABLE agent_usage_calls ADD COLUMN day TEXT NOT NULL DEFAULT '';
ALTER TABLE agent_usage_calls ADD COLUMN cached_tokens INTEGER NOT NULL DEFAULT 0 CHECK(cached_tokens >= 0);
ALTER TABLE agent_usage_calls ADD COLUMN usage_source TEXT NOT NULL DEFAULT 'provider'
  CHECK(usage_source IN ('provider','none'));

WITH RECURSIVE ancestry(run_id, id, parent_agent_id) AS (
  SELECT u.run_id, a.id, a.parent_agent_id
  FROM agent_usage_calls u
  JOIN runs r ON r.id=u.run_id
  JOIN agents a ON a.id=r.agent_id
  UNION ALL
  SELECT ancestry.run_id, parent.id, parent.parent_agent_id
  FROM ancestry
  JOIN agents parent ON parent.id=ancestry.parent_agent_id
)
UPDATE agent_usage_calls
SET agent_id=(SELECT a.id FROM runs r JOIN agents a ON a.id=r.agent_id
              WHERE r.id=agent_usage_calls.run_id),
    root_agent_id=(SELECT id FROM ancestry
                   WHERE ancestry.run_id=agent_usage_calls.run_id
                     AND parent_agent_id IS NULL LIMIT 1),
    group_id=(SELECT i.group_id FROM task_items i WHERE i.id=agent_usage_calls.item_id),
    day=strftime('%Y-%m-%d', created_at_ms/1000, 'unixepoch', 'localtime')
WHERE 1;

CREATE TRIGGER agent_usage_attribution_required
BEFORE INSERT ON agent_usage_calls
WHEN NEW.agent_id IS NULL OR NEW.root_agent_id IS NULL OR NEW.day=''
BEGIN
  SELECT RAISE(ABORT, 'agent usage attribution is required');
END;
CREATE INDEX agent_usage_root_day ON agent_usage_calls(root_agent_id, day);

CREATE TABLE agent_lifecycle_events (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  actor_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  action TEXT NOT NULL CHECK(action IN
    ('created','paused','resumed','activated','archived','deleted','repurposed',
     'superseded','retired','moved','budget_changed','slot_changed')),
  from_state TEXT,
  to_state TEXT,
  body TEXT CHECK(body IS NULL OR length(body) <= 2000),
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX agent_lifecycle_agent ON agent_lifecycle_events(agent_id, created_at_ms);

CREATE TABLE agent_notes (
  id TEXT PRIMARY KEY,
  author_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  subject_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 4000),
  tags TEXT NOT NULL DEFAULT '' CHECK(length(tags) <= 400),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX agent_notes_subject ON agent_notes(subject_agent_id, updated_at_ms DESC);

CREATE TABLE blackboard_entries (
  id TEXT PRIMARY KEY,
  group_id TEXT NOT NULL REFERENCES task_groups(id) ON DELETE CASCADE,
  author_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN
    ('finding','claim','decision','question','artifact','status')),
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
  body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 8000),
  tags TEXT NOT NULL DEFAULT '' CHECK(length(tags) <= 400),
  status TEXT NOT NULL DEFAULT 'open'
    CHECK(status IN ('open','resolved','superseded')),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX blackboard_group ON blackboard_entries(group_id, created_at_ms DESC);

ALTER TABLE task_items ADD COLUMN verified_at_ms INTEGER;
ALTER TABLE task_items ADD COLUMN waived_by_owner INTEGER NOT NULL DEFAULT 0
  CHECK(waived_by_owner IN (0,1));

-- Extend notifications without losing AUTOINCREMENT sequence, ids or legacy rows.
CREATE TABLE notifications_new (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL CHECK(kind IN ('task','task_group','agent','failure','system')),
  task_id TEXT REFERENCES scheduled_tasks(id) ON DELETE CASCADE,
  task_run_id TEXT REFERENCES scheduled_task_runs(id) ON DELETE SET NULL,
  agent_id TEXT REFERENCES agents(id) ON DELETE CASCADE,
  group_id TEXT REFERENCES task_groups(id) ON DELETE CASCADE,
  item_id TEXT REFERENCES task_items(id) ON DELETE CASCADE,
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
  body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 2048),
  source_url TEXT,
  dedupe_key TEXT CHECK(dedupe_key IS NULL OR length(dedupe_key) <= 200),
  created_at_ms INTEGER NOT NULL,
  read_at_ms INTEGER
);
INSERT INTO notifications_new
  (seq,id,kind,task_id,task_run_id,conversation_id,run_id,title,body,source_url,
   dedupe_key,created_at_ms,read_at_ms)
SELECT seq,id,kind,task_id,task_run_id,conversation_id,run_id,title,body,source_url,
       dedupe_key,created_at_ms,read_at_ms
FROM notifications;
DROP TABLE notifications;
ALTER TABLE notifications_new RENAME TO notifications;
CREATE UNIQUE INDEX notifications_task_dedupe
  ON notifications(task_id,dedupe_key) WHERE dedupe_key IS NOT NULL;
CREATE INDEX notifications_unread ON notifications(read_at_ms,seq DESC);
CREATE INDEX notifications_agent ON notifications(agent_id) WHERE agent_id IS NOT NULL;
CREATE INDEX notifications_group ON notifications(group_id) WHERE group_id IS NOT NULL;

PRAGMA user_version=42;
