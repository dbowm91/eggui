-- A002 lifecycle audit: the owner can bring a retired or archived agent
-- back, and the audit trail has to say so. SQLite cannot widen a CHECK
-- constraint in place, so the table is rebuilt the same way migration 0044
-- rebuilt the memories table: new table, copy, drop, rename.
PRAGMA defer_foreign_keys=ON;

CREATE TABLE agent_lifecycle_events_new (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  actor_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  action TEXT NOT NULL CHECK(action IN
    ('created','paused','resumed','activated','archived','deleted','repurposed',
     'superseded','retired','restored','moved','budget_changed','slot_changed')),
  from_state TEXT,
  to_state TEXT,
  body TEXT CHECK(body IS NULL OR length(body) <= 2000),
  created_at_ms INTEGER NOT NULL
);

INSERT INTO agent_lifecycle_events_new(
  id,agent_id,actor_agent_id,action,from_state,to_state,body,created_at_ms)
SELECT
  id,agent_id,actor_agent_id,action,from_state,to_state,body,created_at_ms
FROM agent_lifecycle_events;

DROP TABLE agent_lifecycle_events;
ALTER TABLE agent_lifecycle_events_new RENAME TO agent_lifecycle_events;
CREATE INDEX agent_lifecycle_agent ON agent_lifecycle_events(agent_id, created_at_ms);

PRAGMA user_version=45;
