-- A002: canonical agent hierarchy and work objects (additive over schema 39).
CREATE TABLE agents (
  id TEXT PRIMARY KEY,
  bot_id TEXT UNIQUE REFERENCES bots(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN ('main','lead','subagent')),
  parent_agent_id TEXT REFERENCES agents(id) ON DELETE CASCADE,
  depth INTEGER NOT NULL DEFAULT 0,
  lifetime TEXT NOT NULL CHECK(lifetime IN ('ephemeral','persistent')),
  state TEXT NOT NULL CHECK(state IN
    ('provisioning','active','paused','blocked','retired','archived','deleted')),
  name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 60),
  instructions TEXT CHECK(instructions IS NULL OR length(instructions) <= 8000),
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  folder_id TEXT REFERENCES folders(id) ON DELETE SET NULL,
  workspace_id TEXT REFERENCES coding_workspaces(id) ON DELETE SET NULL,
  model_connection_id TEXT,
  model_id TEXT,
  slot_budget INTEGER NOT NULL DEFAULT 0 CHECK(slot_budget >= 0),
  daily_token_budget INTEGER NOT NULL DEFAULT 0 CHECK(daily_token_budget >= 0),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  retired_at_ms INTEGER,
  archived_at_ms INTEGER,
  superseded_by TEXT REFERENCES agents(id) ON DELETE SET NULL,
  CHECK((kind = 'main' AND bot_id IS NOT NULL AND parent_agent_id IS NULL
         AND lifetime = 'persistent')
     OR (kind = 'lead' AND bot_id IS NULL AND parent_agent_id IS NOT NULL
         AND lifetime = 'persistent' AND folder_id IS NOT NULL)
     OR (kind = 'subagent' AND bot_id IS NULL AND parent_agent_id IS NOT NULL
         AND ((lifetime = 'ephemeral' AND folder_id IS NULL)
           OR (lifetime = 'persistent' AND folder_id IS NOT NULL))))
);
CREATE UNIQUE INDEX agents_root_bot ON agents(bot_id) WHERE bot_id IS NOT NULL;
CREATE INDEX agents_parent ON agents(parent_agent_id);
CREATE INDEX agents_state ON agents(state);

CREATE TABLE task_groups (
  id TEXT PRIMARY KEY,
  lead_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  parent_group_id TEXT REFERENCES task_groups(id) ON DELETE CASCADE,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
  goal TEXT NOT NULL CHECK(length(goal) BETWEEN 1 AND 8000),
  state TEXT NOT NULL CHECK(state IN
    ('proposed','active','paused','blocked','review','done','archived','cancelled','failed')),
  priority INTEGER NOT NULL DEFAULT 3 CHECK(priority BETWEEN 1 AND 5),
  budget_tokens INTEGER NOT NULL DEFAULT 0 CHECK(budget_tokens >= 0),
  spent_tokens INTEGER NOT NULL DEFAULT 0 CHECK(spent_tokens >= 0),
  deadline_ms INTEGER,
  repurposed_from_group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX task_groups_lead ON task_groups(lead_agent_id, state);

CREATE TABLE task_items (
  id TEXT PRIMARY KEY,
  group_id TEXT NOT NULL REFERENCES task_groups(id) ON DELETE CASCADE,
  parent_item_id TEXT REFERENCES task_items(id) ON DELETE CASCADE,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
  goal TEXT NOT NULL CHECK(length(goal) BETWEEN 1 AND 8000),
  acceptance TEXT NOT NULL CHECK(length(acceptance) BETWEEN 1 AND 4000),
  state TEXT NOT NULL CHECK(state IN
    ('proposed','queued','running','blocked','review','done','cancelled','failed')),
  assignee_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  budget_tokens INTEGER NOT NULL DEFAULT 0 CHECK(budget_tokens >= 0),
  spent_tokens INTEGER NOT NULL DEFAULT 0 CHECK(spent_tokens >= 0),
  deadline_ms INTEGER,
  result_json TEXT CHECK(result_json IS NULL OR length(result_json) <= 32768),
  verification TEXT NOT NULL DEFAULT 'unverified'
    CHECK(verification IN ('unverified','verified','rejected')),
  verified_by_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  blocked_reason TEXT CHECK(blocked_reason IS NULL OR length(blocked_reason) <= 500),
  attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts >= 0),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX task_items_group ON task_items(group_id, state);

CREATE TABLE task_events (
  id TEXT PRIMARY KEY,
  group_id TEXT NOT NULL REFERENCES task_groups(id) ON DELETE CASCADE,
  item_id TEXT REFERENCES task_items(id) ON DELETE CASCADE,
  agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  kind TEXT NOT NULL CHECK(kind IN
    ('created','state','delegated','started','completed','failed','verified',
     'rejected','blocked','note','lifecycle','moved')),
  body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 4000),
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX task_events_group ON task_events(group_id, id);

-- Keep the root projection aligned with the bot record; descendants are paused
-- when their root is paused or retired and remain paused on re-enlistment.
CREATE TRIGGER agents_sync_bot_update
AFTER UPDATE OF name, instructions, state, daily_token_budget, model_connection_id, model_id ON bots
BEGIN
  UPDATE agents
  SET name=NEW.name,
      instructions=NEW.instructions,
      state=CASE NEW.state WHEN 'active' THEN 'active' WHEN 'paused' THEN 'paused' ELSE 'retired' END,
      daily_token_budget=NEW.daily_token_budget,
      model_connection_id=NEW.model_connection_id,
      model_id=NEW.model_id,
      updated_at_ms=NEW.updated_at_ms
  WHERE bot_id=NEW.id;
  UPDATE agents
  SET state='paused', updated_at_ms=NEW.updated_at_ms
  WHERE id IN (
    WITH RECURSIVE descendants(id) AS (
      SELECT id FROM agents WHERE bot_id=NEW.id
      UNION ALL SELECT a.id FROM agents a JOIN descendants d ON a.parent_agent_id=d.id
    ) SELECT id FROM descendants
  ) AND parent_agent_id IS NOT NULL
    AND NEW.state IN ('paused','retired')
    AND state NOT IN ('paused','retired','archived','deleted');
END;

-- Coding workspaces are created lazily, after the root row. Link the root and
-- every descendant to the same workspace without mounting agent memory there.
CREATE TRIGGER agents_inherit_root_workspace
AFTER INSERT ON coding_workspaces
WHEN NEW.conversation_id IS NOT NULL AND NEW.deleted_at_ms IS NULL
BEGIN
  UPDATE agents SET workspace_id=NEW.id
  WHERE id IN (
    WITH RECURSIVE descendants(id) AS (
      SELECT a.id FROM agents a JOIN bots b ON b.id=a.bot_id
      WHERE b.conversation_id=NEW.conversation_id
      UNION ALL SELECT a.id FROM agents a JOIN descendants d ON a.parent_agent_id=d.id
    ) SELECT id FROM descendants
  );
END;

-- A deleted subtree removes only the conversations and folders owned by its
-- non-root nodes; the root's resources remain owned by the existing bot path.
CREATE TRIGGER agents_cleanup_owned_resources
AFTER DELETE ON agents
WHEN OLD.bot_id IS NULL
BEGIN
  DELETE FROM conversations WHERE id=OLD.conversation_id;
  DELETE FROM folders WHERE id=OLD.folder_id;
END;

-- Backfill every existing bot as a root. Conversations and folders remain
-- resolved through bots; only the shared workspace is projected here.
INSERT INTO agents(
  id,bot_id,kind,parent_agent_id,depth,lifetime,state,name,instructions,
  conversation_id,folder_id,workspace_id,model_connection_id,model_id,
  slot_budget,daily_token_budget,created_at_ms,updated_at_ms,retired_at_ms
)
SELECT
  'agent-root-' || b.id,b.id,'main',NULL,0,'persistent',
  CASE b.state WHEN 'active' THEN 'active' WHEN 'paused' THEN 'paused' ELSE 'retired' END,
  b.name,b.instructions,NULL,NULL,
  (SELECT cw.id FROM coding_workspaces cw
   WHERE cw.conversation_id=b.conversation_id AND cw.deleted_at_ms IS NULL
   ORDER BY cw.created_at_ms DESC LIMIT 1),
  b.model_connection_id,b.model_id,0,b.daily_token_budget,b.created_at_ms,b.updated_at_ms,b.retired_at_ms
FROM bots b;

PRAGMA user_version=40;
