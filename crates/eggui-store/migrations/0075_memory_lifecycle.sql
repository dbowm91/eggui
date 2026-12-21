-- M014: reversible cold lifecycle, exact cold awareness counts and maintenance audit.
ALTER TABLE memories ADD COLUMN cold_at_ms INTEGER;
ALTER TABLE memory_episodes ADD COLUMN cold_at_ms INTEGER;
ALTER TABLE memory_summary_nodes ADD COLUMN cold_at_ms INTEGER;
ALTER TABLE memory_awareness_scopes ADD COLUMN cold_count INTEGER NOT NULL DEFAULT 0 CHECK(cold_count >= 0);

CREATE INDEX memories_cold_scan ON memories(scope,folder_id,cold_at_ms,updated_at_ms,id);
CREATE INDEX memory_episodes_cold_scan ON memory_episodes(scope,agent_id,folder_id,cold_at_ms,ended_at_ms,id);
CREATE INDEX memory_summary_cold_scan ON memory_summary_nodes(scope,agent_id,folder_id,level,cold_at_ms,updated_at_ms,id);
CREATE INDEX memories_cold_eligibility ON memories(status,cold_at_ms,last_cited_at_ms,updated_at_ms,scope,folder_id);
CREATE INDEX memory_episodes_cold_eligibility ON memory_episodes(cold_at_ms,ended_at_ms,scope,agent_id,folder_id);
CREATE INDEX memory_summary_cold_eligibility ON memory_summary_nodes(cold_at_ms,scope,level,updated_at_ms,agent_id,folder_id);
CREATE INDEX memories_cold_title_exact ON memories(scope,folder_id,lower(trim(title))) WHERE status='active' AND cold_at_ms IS NOT NULL;
CREATE INDEX memory_episodes_cold_title_exact ON memory_episodes(scope,agent_id,folder_id,lower(trim(title))) WHERE cold_at_ms IS NOT NULL;

CREATE TABLE memory_maintenance_runs (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL CHECK(kind IN ('consolidation','cold','rebuild')),
  scope_key TEXT,
  folder_id TEXT,
  started_at_ms INTEGER NOT NULL,
  finished_at_ms INTEGER,
  scanned INTEGER NOT NULL DEFAULT 0,
  changed INTEGER NOT NULL DEFAULT 0,
  cold_marked INTEGER NOT NULL DEFAULT 0,
  warmed INTEGER NOT NULL DEFAULT 0,
  error TEXT,
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX memory_maintenance_runs_recent ON memory_maintenance_runs(scope_key,folder_id,finished_at_ms DESC,id);
INSERT OR IGNORE INTO app_settings(key,value) VALUES('memory_cold_after_days','180');

-- All legacy rows start warm. Recompute the derived counts before replacing
-- the M011 triggers so the column is exact from the migration boundary onward.
UPDATE memory_awareness_scopes SET cold_count=0;
UPDATE memory_awareness_scopes SET cold_count=COALESCE((
  SELECT count(*) FROM memories m
  WHERE m.status='active' AND m.cold_at_ms IS NOT NULL
    AND (CASE WHEN m.scope='global' THEN 'global' ELSE 'project:'||m.folder_id END)=memory_awareness_scopes.scope_key
    AND memory_awareness_scopes.artifact='fact'
),0) WHERE artifact='fact';
UPDATE memory_awareness_scopes SET cold_count=COALESCE((
  SELECT count(*) FROM memory_episodes e
  WHERE e.cold_at_ms IS NOT NULL AND e.scope='global' AND memory_awareness_scopes.scope_key='global'
    AND memory_awareness_scopes.artifact='episode'
),0) WHERE artifact='episode';
UPDATE memory_awareness_scopes SET cold_count=COALESCE((
  SELECT count(*) FROM memory_episodes e
  WHERE e.cold_at_ms IS NOT NULL AND e.scope='project' AND ('project:'||e.folder_id)=memory_awareness_scopes.scope_key
    AND memory_awareness_scopes.artifact='episode'
),0) WHERE artifact='episode';
UPDATE memory_awareness_scopes SET cold_count=COALESCE((
  SELECT count(*) FROM memory_summary_nodes s
  WHERE s.cold_at_ms IS NOT NULL AND (CASE WHEN s.scope='global' THEN 'global' ELSE 'project:'||s.folder_id END)=memory_awareness_scopes.scope_key
    AND memory_awareness_scopes.artifact='summary'
),0) WHERE artifact='summary';

DROP TRIGGER awareness_memories_insert;
DROP TRIGGER awareness_memories_delete;
DROP TRIGGER awareness_memories_update;
DROP TRIGGER awareness_episodes_insert;
DROP TRIGGER awareness_episodes_delete;
DROP TRIGGER awareness_episodes_update;
DROP TRIGGER awareness_summaries_insert;
DROP TRIGGER awareness_summaries_delete;
DROP TRIGGER awareness_summaries_update;

CREATE TRIGGER awareness_memories_insert AFTER INSERT ON memories BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END AND artifact='fact';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'fact',status,count(*),max(updated_at_ms),max(updated_at_ms),sum(CASE WHEN status='active' AND cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
    FROM memories WHERE scope=new.scope AND folder_id IS new.folder_id GROUP BY status;
  INSERT INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    SELECT CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.updated_at_ms
    WHERE NOT EXISTS (SELECT 1 FROM memory_awareness_state WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.updated_at_ms WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END;
END;
CREATE TRIGGER awareness_memories_delete AFTER DELETE ON memories BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END AND artifact='fact';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'fact',status,count(*),max(updated_at_ms),max(updated_at_ms),sum(CASE WHEN status='active' AND cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
    FROM memories WHERE scope=old.scope AND folder_id IS old.folder_id GROUP BY status;
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=old.updated_at_ms WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END;
END;
CREATE TRIGGER awareness_memories_update AFTER UPDATE ON memories BEGIN
  DELETE FROM memory_awareness_scopes WHERE artifact='fact' AND scope_key IN (CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'fact',status,count(*),max(updated_at_ms),max(updated_at_ms),sum(CASE WHEN status='active' AND cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
    FROM memories WHERE (scope=old.scope AND folder_id IS old.folder_id) OR (scope=new.scope AND folder_id IS new.folder_id) GROUP BY scope,folder_id,status;
  INSERT INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    SELECT CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.updated_at_ms
    WHERE NOT EXISTS (SELECT 1 FROM memory_awareness_state WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.updated_at_ms WHERE scope_key IN (CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
END;

CREATE TRIGGER awareness_episodes_insert AFTER INSERT ON memory_episodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END AND artifact='episode';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'episode','active',count(*),max(ended_at_ms),max(created_at_ms),sum(CASE WHEN cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
    FROM memory_episodes WHERE scope=new.scope AND folder_id IS new.folder_id GROUP BY scope,folder_id;
  INSERT INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    SELECT CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.created_at_ms
    WHERE NOT EXISTS (SELECT 1 FROM memory_awareness_state WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.created_at_ms WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END;
END;
CREATE TRIGGER awareness_episodes_delete AFTER DELETE ON memory_episodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END AND artifact='episode';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'episode','active',count(*),max(ended_at_ms),max(created_at_ms),sum(CASE WHEN cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
    FROM memory_episodes WHERE scope=old.scope AND folder_id IS old.folder_id GROUP BY scope,folder_id;
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=old.created_at_ms WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END;
END;
CREATE TRIGGER awareness_episodes_update AFTER UPDATE ON memory_episodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE artifact='episode' AND scope_key IN (CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'episode','active',count(*),max(ended_at_ms),max(created_at_ms),sum(CASE WHEN cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
    FROM memory_episodes WHERE (scope=old.scope AND folder_id IS old.folder_id) OR (scope=new.scope AND folder_id IS new.folder_id) GROUP BY scope,folder_id;
  INSERT INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    SELECT CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.created_at_ms
    WHERE NOT EXISTS (SELECT 1 FROM memory_awareness_state WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.created_at_ms WHERE scope_key IN (CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
END;

CREATE TRIGGER awareness_summaries_insert AFTER INSERT ON memory_summary_nodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END AND artifact='summary';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'summary','active',count(*),max(updated_at_ms),max(updated_at_ms),sum(CASE WHEN cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
    FROM memory_summary_nodes WHERE scope=new.scope AND folder_id IS new.folder_id GROUP BY scope,folder_id;
  INSERT INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    SELECT CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.updated_at_ms
    WHERE NOT EXISTS (SELECT 1 FROM memory_awareness_state WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.updated_at_ms WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END;
END;
CREATE TRIGGER awareness_summaries_delete AFTER DELETE ON memory_summary_nodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END AND artifact='summary';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'summary','active',count(*),max(updated_at_ms),max(updated_at_ms),sum(CASE WHEN cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
    FROM memory_summary_nodes WHERE scope=old.scope AND folder_id IS old.folder_id GROUP BY scope,folder_id;
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=old.updated_at_ms WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END;
END;
CREATE TRIGGER awareness_summaries_update AFTER UPDATE ON memory_summary_nodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE artifact='summary' AND scope_key IN (CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'summary','active',count(*),max(updated_at_ms),max(updated_at_ms),sum(CASE WHEN cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
    FROM memory_summary_nodes WHERE (scope=old.scope AND folder_id IS old.folder_id) OR (scope=new.scope AND folder_id IS new.folder_id) GROUP BY scope,folder_id;
  INSERT INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    SELECT CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.updated_at_ms
    WHERE NOT EXISTS (SELECT 1 FROM memory_awareness_state WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.updated_at_ms WHERE scope_key IN (CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
END;

PRAGMA user_version=75;
