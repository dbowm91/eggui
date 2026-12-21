-- M011: derived memory awareness counts, bounded facets and owner cursors.
CREATE TABLE memory_awareness_scopes (
  scope_key TEXT NOT NULL,
  folder_id TEXT,
  artifact TEXT NOT NULL CHECK(artifact IN ('fact','episode','summary')),
  status TEXT NOT NULL CHECK(status IN ('active','superseded','quarantined')),
  item_count INTEGER NOT NULL CHECK(item_count >= 0),
  latest_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  PRIMARY KEY(scope_key,artifact,status)
);
CREATE INDEX memory_awareness_scope_lookup ON memory_awareness_scopes(scope_key,artifact,status);

CREATE TABLE memory_awareness_facets (
  scope_key TEXT NOT NULL,
  folder_id TEXT,
  artifact TEXT NOT NULL CHECK(artifact IN ('fact','episode','summary')),
  facet_kind TEXT NOT NULL CHECK(facet_kind IN ('topic','entity')),
  facet TEXT NOT NULL CHECK(length(CAST(facet AS BLOB)) BETWEEN 1 AND 64
    AND instr(facet,char(10))=0 AND instr(facet,char(13))=0),
  item_count INTEGER NOT NULL CHECK(item_count >= 0),
  latest_at_ms INTEGER NOT NULL,
  PRIMARY KEY(scope_key,artifact,facet_kind,facet)
);
CREATE INDEX memory_awareness_facets_top ON memory_awareness_facets(scope_key,artifact,facet_kind,item_count DESC,facet);

CREATE TABLE memory_awareness_cursors (
  owner_kind TEXT NOT NULL CHECK(owner_kind IN ('bot','agent','conversation')),
  owner_id TEXT NOT NULL,
  scope_key TEXT NOT NULL,
  last_seen_at_ms INTEGER NOT NULL,
  last_seen_id TEXT NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  PRIMARY KEY(owner_kind,owner_id,scope_key)
);

CREATE TABLE memory_awareness_state (
  scope_key TEXT PRIMARY KEY,
  folder_id TEXT,
  facets_dirty INTEGER NOT NULL DEFAULT 1 CHECK(facets_dirty IN (0,1)),
  rebuilt_at_ms INTEGER,
  updated_at_ms INTEGER NOT NULL
);

-- Backfill exact artifact/status totals. Episodes and summary nodes are active artifacts.
INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'fact',status,count(*),max(updated_at_ms),max(updated_at_ms)
FROM memories GROUP BY scope,folder_id,status;
INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'episode','active',count(*),max(ended_at_ms),max(created_at_ms)
FROM memory_episodes GROUP BY scope,folder_id;
INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'summary','active',count(*),max(updated_at_ms),max(updated_at_ms)
FROM memory_summary_nodes GROUP BY scope,folder_id;

-- Backfill bounded-safe entity facets; topic facets are populated by reconciliation.
INSERT INTO memory_awareness_facets(scope_key,folder_id,artifact,facet_kind,facet,item_count,latest_at_ms)
SELECT CASE WHEN m.scope='global' THEN 'global' ELSE 'project:'||m.folder_id END,m.folder_id,'fact','entity',lower(trim(e.display)),count(DISTINCT m.id),max(m.updated_at_ms)
FROM memory_entities e JOIN memories m ON m.id=e.memory_id
WHERE m.status!='quarantined' AND length(CAST(trim(e.display) AS BLOB)) BETWEEN 1 AND 64
  AND instr(e.display,char(10))=0 AND instr(e.display,char(13))=0
GROUP BY m.scope,m.folder_id,lower(trim(e.display));
INSERT OR IGNORE INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
SELECT scope_key,folder_id,1,NULL,0 FROM memory_awareness_scopes;
INSERT OR IGNORE INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,1,NULL,0 FROM memories GROUP BY scope,folder_id;
INSERT OR IGNORE INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,1,NULL,0 FROM memory_episodes GROUP BY scope,folder_id;
INSERT OR IGNORE INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,1,NULL,0 FROM memory_summary_nodes GROUP BY scope,folder_id;

CREATE TRIGGER awareness_memories_insert AFTER INSERT ON memories BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END AND artifact='fact';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'fact',status,count(*),max(updated_at_ms),max(updated_at_ms)
    FROM memories WHERE scope=new.scope AND (folder_id IS new.folder_id) GROUP BY status;
  INSERT OR IGNORE INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    VALUES(CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.updated_at_ms);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.updated_at_ms WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END;
END;
CREATE TRIGGER awareness_memories_delete AFTER DELETE ON memories BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END AND artifact='fact';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'fact',status,count(*),max(updated_at_ms),max(updated_at_ms)
    FROM memories WHERE scope=old.scope AND (folder_id IS old.folder_id) GROUP BY status;
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=old.updated_at_ms WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END;
END;
CREATE TRIGGER awareness_memories_update AFTER UPDATE ON memories BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END AND artifact='fact';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'fact',status,count(*),max(updated_at_ms),max(updated_at_ms)
    FROM memories WHERE scope=old.scope AND (folder_id IS old.folder_id) GROUP BY status;
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END AND artifact='fact';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'fact',status,count(*),max(updated_at_ms),max(updated_at_ms)
    FROM memories WHERE scope=new.scope AND (folder_id IS new.folder_id) GROUP BY status;
  INSERT OR IGNORE INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    VALUES(CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.updated_at_ms);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.updated_at_ms WHERE scope_key IN (CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
END;

CREATE TRIGGER awareness_episodes_insert AFTER INSERT ON memory_episodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END AND artifact='episode';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'episode','active',count(*),max(ended_at_ms),max(created_at_ms)
    FROM memory_episodes WHERE scope=new.scope AND folder_id IS new.folder_id HAVING count(*) > 0;
  INSERT OR IGNORE INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    VALUES(CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.created_at_ms);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.created_at_ms WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END;
END;
CREATE TRIGGER awareness_episodes_delete AFTER DELETE ON memory_episodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END AND artifact='episode';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'episode','active',count(*),max(ended_at_ms),max(created_at_ms)
    FROM memory_episodes WHERE scope=old.scope AND folder_id IS old.folder_id HAVING count(*) > 0;
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=old.created_at_ms WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END;
END;
CREATE TRIGGER awareness_episodes_update AFTER UPDATE ON memory_episodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END AND artifact='episode';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'episode','active',count(*),max(ended_at_ms),max(created_at_ms)
    FROM memory_episodes WHERE scope=old.scope AND folder_id IS old.folder_id HAVING count(*) > 0;
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END AND artifact='episode';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'episode','active',count(*),max(ended_at_ms),max(created_at_ms)
    FROM memory_episodes WHERE scope=new.scope AND folder_id IS new.folder_id HAVING count(*) > 0;
  INSERT OR IGNORE INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    VALUES(CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.created_at_ms);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.created_at_ms WHERE scope_key IN (CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
END;

CREATE TRIGGER awareness_summaries_insert AFTER INSERT ON memory_summary_nodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END AND artifact='summary';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'summary','active',count(*),max(updated_at_ms),max(updated_at_ms)
    FROM memory_summary_nodes WHERE scope=new.scope AND folder_id IS new.folder_id HAVING count(*) > 0;
  INSERT OR IGNORE INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    VALUES(CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.updated_at_ms);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.updated_at_ms WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END;
END;
CREATE TRIGGER awareness_summaries_delete AFTER DELETE ON memory_summary_nodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END AND artifact='summary';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'summary','active',count(*),max(updated_at_ms),max(updated_at_ms)
    FROM memory_summary_nodes WHERE scope=old.scope AND folder_id IS old.folder_id HAVING count(*) > 0;
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=old.updated_at_ms WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END;
END;
CREATE TRIGGER awareness_summaries_update AFTER UPDATE ON memory_summary_nodes BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END AND artifact='summary';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'summary','active',count(*),max(updated_at_ms),max(updated_at_ms)
    FROM memory_summary_nodes WHERE scope=old.scope AND folder_id IS old.folder_id HAVING count(*) > 0;
  DELETE FROM memory_awareness_scopes WHERE scope_key=CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END AND artifact='summary';
  INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
    SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'summary','active',count(*),max(updated_at_ms),max(updated_at_ms)
    FROM memory_summary_nodes WHERE scope=new.scope AND folder_id IS new.folder_id HAVING count(*) > 0;
  INSERT OR IGNORE INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
    VALUES(CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,1,NULL,new.updated_at_ms);
  UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=new.updated_at_ms WHERE scope_key IN (CASE WHEN old.scope='global' THEN 'global' ELSE 'project:'||old.folder_id END,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END);
END;

CREATE TRIGGER awareness_entities_insert AFTER INSERT ON memory_entities BEGIN
  UPDATE memory_awareness_state SET facets_dirty=1 WHERE scope_key=(SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END FROM memories WHERE id=new.memory_id);
END;
CREATE TRIGGER awareness_entities_delete AFTER DELETE ON memory_entities BEGIN
  UPDATE memory_awareness_state SET facets_dirty=1 WHERE scope_key=(SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END FROM memories WHERE id=old.memory_id);
END;
CREATE TRIGGER awareness_entities_update AFTER UPDATE ON memory_entities BEGIN
  UPDATE memory_awareness_state SET facets_dirty=1 WHERE scope_key IN
    ((SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END FROM memories WHERE id=old.memory_id),
     (SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END FROM memories WHERE id=new.memory_id));
END;
CREATE TRIGGER awareness_folder_delete AFTER DELETE ON folders BEGIN
  DELETE FROM memory_awareness_scopes WHERE scope_key='project:'||old.id;
  DELETE FROM memory_awareness_facets WHERE scope_key='project:'||old.id;
  DELETE FROM memory_awareness_cursors WHERE scope_key='project:'||old.id;
  DELETE FROM memory_awareness_state WHERE scope_key='project:'||old.id;
END;
PRAGMA user_version=72;
