-- M012: opt-in retrieval v5 accounting and isolated fact FTS.
ALTER TABLE memories ADD COLUMN injection_count INTEGER NOT NULL DEFAULT 0 CHECK(injection_count >= 0);
ALTER TABLE memories ADD COLUMN citation_count INTEGER NOT NULL DEFAULT 0 CHECK(citation_count >= 0);
ALTER TABLE memories ADD COLUMN last_cited_at_ms INTEGER;
INSERT OR IGNORE INTO app_settings(key,value) VALUES('memory_retrieval_v5','0');
CREATE INDEX memories_recent_important ON memories(scope,folder_id,status,updated_at_ms DESC,id);
CREATE INDEX memory_entities_entity_memory ON memory_entities(entity,memory_id);

CREATE VIRTUAL TABLE memory_fts_v5 USING fts5(
  memory_id UNINDEXED, scope_token, title, content, retrieval_keys, entities,
  tokenize='porter unicode61'
);
INSERT INTO memory_fts_v5(memory_id,scope_token,title,content,retrieval_keys,entities)
SELECT m.id,CASE WHEN m.scope='global' THEN 'scopeglobal' ELSE 'scope'||lower(hex(CAST(m.folder_id AS BLOB))) END,
       m.title,m.content,m.retrieval_keys,
       coalesce((SELECT group_concat(e.entity,' ') FROM memory_entities e WHERE e.memory_id=m.id),'')
FROM memories m;

CREATE TRIGGER memories_fts_v5_insert AFTER INSERT ON memories BEGIN
  INSERT INTO memory_fts_v5(memory_id,scope_token,title,content,retrieval_keys,entities)
  VALUES(new.id,CASE WHEN new.scope='global' THEN 'scopeglobal' ELSE 'scope'||lower(hex(CAST(new.folder_id AS BLOB))) END,
         new.title,new.content,new.retrieval_keys,
         coalesce((SELECT group_concat(e.entity,' ') FROM memory_entities e WHERE e.memory_id=new.id),''));
END;
CREATE TRIGGER memories_fts_v5_update AFTER UPDATE ON memories BEGIN
  DELETE FROM memory_fts_v5 WHERE memory_id=old.id;
  INSERT INTO memory_fts_v5(memory_id,scope_token,title,content,retrieval_keys,entities)
  VALUES(new.id,CASE WHEN new.scope='global' THEN 'scopeglobal' ELSE 'scope'||lower(hex(CAST(new.folder_id AS BLOB))) END,
         new.title,new.content,new.retrieval_keys,
         coalesce((SELECT group_concat(e.entity,' ') FROM memory_entities e WHERE e.memory_id=new.id),''));
END;
CREATE TRIGGER memories_fts_v5_delete AFTER DELETE ON memories BEGIN
  DELETE FROM memory_fts_v5 WHERE memory_id=old.id;
END;
CREATE TRIGGER memory_entities_fts_v5_insert AFTER INSERT ON memory_entities BEGIN
  UPDATE memory_fts_v5 SET entities=coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=new.memory_id),'')
  WHERE memory_id=new.memory_id;
END;
CREATE TRIGGER memory_entities_fts_v5_delete AFTER DELETE ON memory_entities BEGIN
  UPDATE memory_fts_v5 SET entities=coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=old.memory_id),'')
  WHERE memory_id=old.memory_id;
END;
CREATE TRIGGER memory_entities_fts_v5_update AFTER UPDATE ON memory_entities BEGIN
  UPDATE memory_fts_v5 SET entities=coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=new.memory_id),'')
  WHERE memory_id=new.memory_id;
  UPDATE memory_fts_v5 SET entities=coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=old.memory_id),'')
  WHERE memory_id=old.memory_id AND old.memory_id!=new.memory_id;
END;
PRAGMA user_version=48;
