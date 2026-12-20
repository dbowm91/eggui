-- M013: derived unified lexical index for facts, episodes and summaries.
CREATE TABLE memory_unified_index (
  rowid INTEGER PRIMARY KEY,
  object_kind TEXT NOT NULL CHECK(object_kind IN ('fact','episode','summary')),
  object_id TEXT NOT NULL,
  subject_key TEXT NOT NULL,
  folder_id TEXT REFERENCES folders(id) ON DELETE CASCADE,
  scope_key TEXT NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  UNIQUE(object_kind,object_id)
);
CREATE INDEX memory_unified_subject_page ON memory_unified_index(subject_key,scope_key,updated_at_ms DESC,object_kind,object_id);
CREATE INDEX memory_unified_folder_page ON memory_unified_index(folder_id,updated_at_ms DESC,object_kind,object_id);
CREATE VIRTUAL TABLE memory_unified_fts USING fts5(
  object_kind UNINDEXED,title,body,retrieval_keys,entities,
  tokenize='porter unicode61'
);
CREATE TRIGGER memory_unified_mapping_delete AFTER DELETE ON memory_unified_index BEGIN
  DELETE FROM memory_unified_fts WHERE rowid=old.rowid;
END;

INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms)
SELECT 'fact',m.id,CASE WHEN m.scope='global' THEN 'global' ELSE 'project:'||m.folder_id END,m.folder_id,
       CASE WHEN m.scope='global' THEN 'global' ELSE 'project:'||m.folder_id END,m.updated_at_ms
FROM memories m WHERE m.status!='quarantined';
INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms)
SELECT 'episode',e.id,e.agent_id,e.folder_id,CASE WHEN e.scope='global' THEN 'global' ELSE 'project:'||e.folder_id END,e.ended_at_ms FROM memory_episodes e;
INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms)
SELECT 'summary',s.id,s.agent_id,s.folder_id,CASE WHEN s.scope='global' THEN 'global' ELSE 'project:'||s.folder_id END,s.updated_at_ms FROM memory_summary_nodes s;
INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities)
SELECT i.rowid,'fact',m.title,m.content,m.retrieval_keys,
       coalesce((SELECT group_concat(e.entity,' ') FROM memory_entities e WHERE e.memory_id=m.id),'')
FROM memory_unified_index i JOIN memories m ON m.id=i.object_id WHERE i.object_kind='fact';
INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities)
SELECT i.rowid,'episode',e.title,e.summary,e.source,'' FROM memory_unified_index i JOIN memory_episodes e ON e.id=i.object_id WHERE i.object_kind='episode';
INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities)
SELECT i.rowid,'summary',s.title,s.summary,CAST(s.level AS TEXT),'' FROM memory_unified_index i JOIN memory_summary_nodes s ON s.id=i.object_id WHERE i.object_kind='summary';

CREATE TRIGGER memory_unified_fact_insert AFTER INSERT ON memories WHEN new.status!='quarantined' BEGIN
  INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms)
  VALUES('fact',new.id,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,
         CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.updated_at_ms);
  INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities)
  VALUES((SELECT rowid FROM memory_unified_index WHERE object_kind='fact' AND object_id=new.id),'fact',new.title,new.content,new.retrieval_keys,
         coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=new.id),''));
END;
CREATE TRIGGER memory_unified_fact_update AFTER UPDATE ON memories BEGIN
  DELETE FROM memory_unified_fts WHERE rowid IN (SELECT rowid FROM memory_unified_index WHERE object_kind='fact' AND object_id=old.id);
  DELETE FROM memory_unified_index WHERE object_kind='fact' AND object_id=old.id;
  INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms)
  SELECT 'fact',new.id,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.folder_id,
         CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.updated_at_ms WHERE new.status!='quarantined';
  INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities)
  SELECT i.rowid,'fact',new.title,new.content,new.retrieval_keys,
         coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=new.id),'')
  FROM memory_unified_index i WHERE i.object_kind='fact' AND i.object_id=new.id;
END;
CREATE TRIGGER memory_unified_fact_delete AFTER DELETE ON memories BEGIN
  DELETE FROM memory_unified_fts WHERE rowid IN (SELECT rowid FROM memory_unified_index WHERE object_kind='fact' AND object_id=old.id);
  DELETE FROM memory_unified_index WHERE object_kind='fact' AND object_id=old.id;
END;
CREATE TRIGGER memory_unified_episode_insert AFTER INSERT ON memory_episodes BEGIN
  INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms)
  VALUES('episode',new.id,new.agent_id,new.folder_id,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.ended_at_ms);
  INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities)
  VALUES((SELECT rowid FROM memory_unified_index WHERE object_kind='episode' AND object_id=new.id),'episode',new.title,new.summary,new.source,'');
END;
CREATE TRIGGER memory_unified_episode_update AFTER UPDATE ON memory_episodes BEGIN
  DELETE FROM memory_unified_fts WHERE rowid IN (SELECT rowid FROM memory_unified_index WHERE object_kind='episode' AND object_id=old.id);
  DELETE FROM memory_unified_index WHERE object_kind='episode' AND object_id=old.id;
  INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms)
  VALUES('episode',new.id,new.agent_id,new.folder_id,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.ended_at_ms);
  INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities)
  VALUES((SELECT rowid FROM memory_unified_index WHERE object_kind='episode' AND object_id=new.id),'episode',new.title,new.summary,new.source,'');
END;
CREATE TRIGGER memory_unified_episode_delete AFTER DELETE ON memory_episodes BEGIN
  DELETE FROM memory_unified_fts WHERE rowid IN (SELECT rowid FROM memory_unified_index WHERE object_kind='episode' AND object_id=old.id);
  DELETE FROM memory_unified_index WHERE object_kind='episode' AND object_id=old.id;
END;
CREATE TRIGGER memory_unified_summary_insert AFTER INSERT ON memory_summary_nodes BEGIN
  INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms)
  VALUES('summary',new.id,new.agent_id,new.folder_id,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.updated_at_ms);
  INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities)
  VALUES((SELECT rowid FROM memory_unified_index WHERE object_kind='summary' AND object_id=new.id),'summary',new.title,new.summary,CAST(new.level AS TEXT),'');
END;
CREATE TRIGGER memory_unified_summary_update AFTER UPDATE ON memory_summary_nodes BEGIN
  DELETE FROM memory_unified_fts WHERE rowid IN (SELECT rowid FROM memory_unified_index WHERE object_kind='summary' AND object_id=old.id);
  DELETE FROM memory_unified_index WHERE object_kind='summary' AND object_id=old.id;
  INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms)
  VALUES('summary',new.id,new.agent_id,new.folder_id,CASE WHEN new.scope='global' THEN 'global' ELSE 'project:'||new.folder_id END,new.updated_at_ms);
  INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities)
  VALUES((SELECT rowid FROM memory_unified_index WHERE object_kind='summary' AND object_id=new.id),'summary',new.title,new.summary,CAST(new.level AS TEXT),'');
END;
CREATE TRIGGER memory_unified_summary_delete AFTER DELETE ON memory_summary_nodes BEGIN
  DELETE FROM memory_unified_fts WHERE rowid IN (SELECT rowid FROM memory_unified_index WHERE object_kind='summary' AND object_id=old.id);
  DELETE FROM memory_unified_index WHERE object_kind='summary' AND object_id=old.id;
END;
CREATE TRIGGER memory_unified_entities_insert AFTER INSERT ON memory_entities BEGIN
  UPDATE memory_unified_fts SET entities=coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=new.memory_id),'')
  WHERE rowid=(SELECT rowid FROM memory_unified_index WHERE object_kind='fact' AND object_id=new.memory_id);
END;
CREATE TRIGGER memory_unified_entities_delete AFTER DELETE ON memory_entities BEGIN
  UPDATE memory_unified_fts SET entities=coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=old.memory_id),'')
  WHERE rowid=(SELECT rowid FROM memory_unified_index WHERE object_kind='fact' AND object_id=old.memory_id);
END;
CREATE TRIGGER memory_unified_entities_update AFTER UPDATE ON memory_entities BEGIN
  UPDATE memory_unified_fts SET entities=coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=new.memory_id),'')
  WHERE rowid=(SELECT rowid FROM memory_unified_index WHERE object_kind='fact' AND object_id=new.memory_id);
  UPDATE memory_unified_fts SET entities=coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=old.memory_id),'')
  WHERE rowid=(SELECT rowid FROM memory_unified_index WHERE object_kind='fact' AND object_id=old.memory_id) AND old.memory_id!=new.memory_id;
END;
PRAGMA user_version=49;
