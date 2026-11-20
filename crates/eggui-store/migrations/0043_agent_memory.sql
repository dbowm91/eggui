-- A005: agent-scoped episodic and summary memory, plus optional derived vectors.
CREATE TABLE memory_episodes (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  scope TEXT NOT NULL CHECK(scope IN ('global','project')),
  folder_id TEXT REFERENCES folders(id) ON DELETE CASCADE,
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
  title TEXT NOT NULL CHECK(length(CAST(title AS BLOB)) BETWEEN 1 AND 200),
  summary TEXT NOT NULL CHECK(length(CAST(summary AS BLOB)) BETWEEN 1 AND 4096),
  source TEXT NOT NULL CHECK(source IN ('task','wake','chat','import')),
  started_at_ms INTEGER NOT NULL,
  ended_at_ms INTEGER NOT NULL,
  through_message_id TEXT,
  created_at_ms INTEGER NOT NULL,
  CHECK((scope = 'global' AND folder_id IS NULL)
     OR (scope = 'project' AND folder_id IS NOT NULL))
);
CREATE INDEX memory_episodes_agent ON memory_episodes(agent_id, ended_at_ms DESC);

CREATE TABLE memory_summary_nodes (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  scope TEXT NOT NULL CHECK(scope IN ('global','project')),
  folder_id TEXT REFERENCES folders(id) ON DELETE CASCADE,
  parent_id TEXT REFERENCES memory_summary_nodes(id) ON DELETE CASCADE,
  level INTEGER NOT NULL CHECK(level BETWEEN 0 AND 3),
  title TEXT NOT NULL CHECK(length(CAST(title AS BLOB)) BETWEEN 1 AND 200),
  summary TEXT NOT NULL CHECK(length(CAST(summary AS BLOB)) BETWEEN 1 AND 4096),
  through_message_id TEXT,
  version INTEGER NOT NULL CHECK(version > 0),
  updated_at_ms INTEGER NOT NULL,
  CHECK((scope = 'global' AND folder_id IS NULL)
     OR (scope = 'project' AND folder_id IS NOT NULL))
);
CREATE INDEX memory_summary_agent ON memory_summary_nodes(agent_id, level, updated_at_ms DESC);

CREATE TABLE memory_embeddings (
  kind TEXT NOT NULL CHECK(kind IN ('memory','episode','summary')),
  ref_id TEXT NOT NULL,
  model TEXT NOT NULL CHECK(length(model) BETWEEN 1 AND 120),
  dim INTEGER NOT NULL CHECK(dim BETWEEN 8 AND 8192),
  vector BLOB NOT NULL CHECK(length(vector) = dim * 4),
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY (kind, ref_id, model)
);

-- Vectors are derived data; remove them when their host-side source is deleted.
CREATE TRIGGER memory_episodes_embeddings_delete AFTER DELETE ON memory_episodes BEGIN
  DELETE FROM memory_embeddings WHERE kind='episode' AND ref_id=old.id;
END;
CREATE TRIGGER memory_summary_embeddings_delete AFTER DELETE ON memory_summary_nodes BEGIN
  DELETE FROM memory_embeddings WHERE kind='summary' AND ref_id=old.id;
END;
CREATE TRIGGER memories_embeddings_delete AFTER DELETE ON memories BEGIN
  DELETE FROM memory_embeddings WHERE kind='memory' AND ref_id=old.id;
END;

INSERT OR IGNORE INTO app_settings(key,value) VALUES
  ('memory_hybrid_enabled','0'),
  ('memory_embedding_model',''),
  ('memory_second_pass_enabled','1');

PRAGMA user_version=43;
