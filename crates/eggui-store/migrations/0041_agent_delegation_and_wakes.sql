-- A003: run attribution, durable internal messages and non-root agent wakes.
ALTER TABLE runs ADD COLUMN agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL;
ALTER TABLE runs ADD COLUMN task_item_id TEXT REFERENCES task_items(id) ON DELETE SET NULL;
CREATE INDEX runs_agent ON runs(agent_id) WHERE agent_id IS NOT NULL;
CREATE INDEX runs_task_item ON runs(task_item_id) WHERE task_item_id IS NOT NULL;

-- Delegation idempotency and attenuated tool allowlists live with the child.
ALTER TABLE agents ADD COLUMN delegation_key TEXT;
ALTER TABLE agents ADD COLUMN tools_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE agents ADD COLUMN delegation_item_id TEXT REFERENCES task_items(id) ON DELETE SET NULL;
CREATE UNIQUE INDEX agents_delegation_key ON agents(parent_agent_id, delegation_key)
  WHERE delegation_key IS NOT NULL;

CREATE TABLE agent_messages (
  id TEXT PRIMARY KEY,
  from_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  to_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  group_id TEXT REFERENCES task_groups(id) ON DELETE CASCADE,
  item_id TEXT REFERENCES task_items(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN
    ('question','answer','report','request','decision','note')),
  body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 16000),
  status TEXT NOT NULL DEFAULT 'open'
    CHECK(status IN ('open','answered','closed')),
  created_at_ms INTEGER NOT NULL,
  read_at_ms INTEGER,
  answered_at_ms INTEGER
);
CREATE INDEX agent_messages_to ON agent_messages(to_agent_id, status, created_at_ms);
CREATE INDEX agent_messages_from ON agent_messages(from_agent_id, created_at_ms);

CREATE TABLE agent_wakes (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  trigger TEXT NOT NULL CHECK(trigger IN
    ('task','question','report','request','timer','owner','manual')),
  reason TEXT NOT NULL CHECK(length(reason) BETWEEN 1 AND 2000),
  state TEXT NOT NULL CHECK(state IN
    ('queued','claimed','running','completed','failed','cancelled','skipped')),
  scheduled_for_ms INTEGER NOT NULL,
  claimed_at_ms INTEGER,
  started_at_ms INTEGER,
  finished_at_ms INTEGER,
  attempts INTEGER NOT NULL DEFAULT 0,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  error_code TEXT,
  error_message TEXT,
  heartbeat_at_ms INTEGER,
  lease_token INTEGER NOT NULL DEFAULT 0,
  productive INTEGER NOT NULL DEFAULT 0,
  created_at_ms INTEGER NOT NULL
);
CREATE UNIQUE INDEX agent_wakes_one_open ON agent_wakes(agent_id)
  WHERE state IN ('queued','claimed','running');
CREATE INDEX agent_wakes_due ON agent_wakes(state, scheduled_for_ms);

-- One idempotent charge per provider Usage event keeps work-item budgets
-- recoverable after a crash between event append and accounting.
CREATE TABLE agent_usage_calls (
  run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
  call_index INTEGER NOT NULL CHECK(call_index > 0),
  item_id TEXT NOT NULL REFERENCES task_items(id) ON DELETE CASCADE,
  input_tokens INTEGER NOT NULL DEFAULT 0 CHECK(input_tokens >= 0),
  output_tokens INTEGER NOT NULL DEFAULT 0 CHECK(output_tokens >= 0),
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY(run_id, call_index)
);
CREATE INDEX agent_usage_item ON agent_usage_calls(item_id, call_index);

PRAGMA user_version=41;
