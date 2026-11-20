-- A006: agent grants, access audit, and quarantined autonomous memory.
PRAGMA defer_foreign_keys=ON;

CREATE TABLE agent_grants (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  capability TEXT NOT NULL CHECK(length(capability) BETWEEN 1 AND 200),
  scope_json TEXT NOT NULL DEFAULT '{}'
    CHECK(length(scope_json) <= 4000),
  granted_by_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  granted_at_ms INTEGER NOT NULL,
  expires_at_ms INTEGER,
  revoked_at_ms INTEGER
);
CREATE INDEX agent_grants_agent ON agent_grants(agent_id, revoked_at_ms);

CREATE TABLE agent_audit_log (
  id TEXT PRIMARY KEY,
  agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
  run_id TEXT,
  kind TEXT NOT NULL,
  capability TEXT,
  server_id TEXT,
  tool_id TEXT,
  outcome TEXT NOT NULL,
  detail_json TEXT NOT NULL DEFAULT '{}',
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX agent_audit_agent ON agent_audit_log(agent_id, created_at_ms DESC);
CREATE INDEX agent_audit_kind ON agent_audit_log(kind, created_at_ms DESC);

-- Keep FK targets stable while SQLite swaps the canonical memory table.
CREATE TABLE memory_entities_backup AS
  SELECT memory_id, entity, display FROM memory_entities;
CREATE TABLE memory_fts_backup AS
  SELECT memory_id, title, content, retrieval_keys, entities FROM memory_fts;
CREATE TABLE memory_proposal_targets AS
  SELECT id, target_memory_id FROM memory_proposals;

DROP TRIGGER IF EXISTS memories_fts_insert;
DROP TRIGGER IF EXISTS memories_fts_update;
DROP TRIGGER IF EXISTS memories_fts_delete;
DROP TRIGGER IF EXISTS memory_entities_fts_insert;
DROP TRIGGER IF EXISTS memory_entities_fts_delete;
DROP TABLE memory_fts;
DROP TABLE memory_entities;

CREATE TABLE memories_new (
    id TEXT PRIMARY KEY,
    scope TEXT NOT NULL CHECK(scope IN ('global','project')),
    folder_id TEXT REFERENCES folders(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('profile','preference','fact','relationship','goal','decision','constraint','other')),
    title TEXT NOT NULL CHECK(length(CAST(title AS BLOB)) BETWEEN 1 AND 200),
    content TEXT NOT NULL CHECK(length(CAST(content AS BLOB)) BETWEEN 1 AND 4096),
    retrieval_keys TEXT NOT NULL DEFAULT '' CHECK(length(CAST(retrieval_keys AS BLOB)) <= 1024),
    confidence REAL NOT NULL DEFAULT 0.8 CHECK(confidence >= 0 AND confidence <= 1),
    importance INTEGER NOT NULL DEFAULT 3 CHECK(importance BETWEEN 1 AND 5),
    sensitivity TEXT NOT NULL DEFAULT 'normal' CHECK(sensitivity IN ('normal','sensitive')),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK(pinned IN (0,1)),
    origin TEXT NOT NULL DEFAULT 'manual' CHECK(origin IN ('manual','explicit','import','inferred','autonomous')),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','superseded','quarantined')),
    valid_from_ms INTEGER NOT NULL,
    valid_to_ms INTEGER,
    superseded_by TEXT REFERENCES memories_new(id) ON DELETE SET NULL,
    source_conversation_id TEXT,
    source_message_id TEXT,
    source_run_id TEXT,
    source_label TEXT CHECK(source_label IS NULL OR length(CAST(source_label AS BLOB)) <= 300),
    source_excerpt TEXT CHECK(source_excerpt IS NULL OR length(CAST(source_excerpt AS BLOB)) <= 512),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    last_used_at_ms INTEGER,
    use_count INTEGER NOT NULL DEFAULT 0 CHECK(use_count >= 0),
    user_edited INTEGER NOT NULL DEFAULT 0 CHECK(user_edited IN (0,1)),
    content_hash TEXT NOT NULL DEFAULT '',
    evidence_role TEXT NOT NULL DEFAULT 'owner' CHECK(evidence_role IN ('owner','assistant','mixed','unknown')),
    superseded_reason TEXT CHECK(superseded_reason IS NULL OR superseded_reason IN ('contradicted','duplicate')),
    CHECK ((scope = 'global' AND folder_id IS NULL) OR (scope = 'project' AND folder_id IS NOT NULL)),
    CHECK (status != 'superseded' OR valid_to_ms IS NOT NULL)
);
INSERT INTO memories_new(
    id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,
    sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,
    source_conversation_id,source_message_id,source_run_id,source_label,
    source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,use_count,
    user_edited,content_hash,evidence_role,superseded_reason
)
SELECT
    id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,
    sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,
    source_conversation_id,source_message_id,source_run_id,source_label,
    source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,use_count,
    user_edited,content_hash,evidence_role,superseded_reason
FROM memories;
DROP TABLE memories;
ALTER TABLE memories_new RENAME TO memories;

CREATE INDEX memories_scope_status ON memories(scope, status);
CREATE INDEX memories_folder_status ON memories(folder_id, status);
CREATE INDEX memories_validity ON memories(status, valid_from_ms, valid_to_ms);
CREATE INDEX memories_pinned ON memories(pinned, importance);
CREATE INDEX memories_updated ON memories(updated_at_ms DESC, id);
CREATE INDEX memories_content_hash ON memories(scope, folder_id, content_hash);
CREATE INDEX memories_maintenance ON memories(scope, folder_id, status, importance, updated_at_ms);

CREATE TABLE memory_entities (
    memory_id TEXT NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    entity TEXT NOT NULL CHECK(length(CAST(entity AS BLOB)) BETWEEN 1 AND 200),
    display TEXT NOT NULL CHECK(length(CAST(display AS BLOB)) BETWEEN 1 AND 200),
    PRIMARY KEY(memory_id, entity)
);
INSERT INTO memory_entities(memory_id,entity,display)
SELECT memory_id,entity,display FROM memory_entities_backup;

CREATE VIRTUAL TABLE memory_fts USING fts5(
    memory_id UNINDEXED,
    title,
    content,
    retrieval_keys,
    entities,
    tokenize='porter unicode61'
);
INSERT INTO memory_fts(memory_id,title,content,retrieval_keys,entities)
SELECT memory_id,title,content,retrieval_keys,entities FROM memory_fts_backup;

CREATE TRIGGER memories_fts_insert AFTER INSERT ON memories BEGIN
    INSERT INTO memory_fts(memory_id,title,content,retrieval_keys,entities)
    VALUES(new.id,new.title,new.content,new.retrieval_keys,'');
END;
CREATE TRIGGER memories_fts_update AFTER UPDATE OF title,content,retrieval_keys ON memories BEGIN
    DELETE FROM memory_fts WHERE memory_id=old.id;
    INSERT INTO memory_fts(memory_id,title,content,retrieval_keys,entities)
    VALUES(new.id,new.title,new.content,new.retrieval_keys,
      coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=new.id),''));
END;
CREATE TRIGGER memories_fts_delete AFTER DELETE ON memories BEGIN
    DELETE FROM memory_fts WHERE memory_id=old.id;
END;
CREATE TRIGGER memory_entities_fts_insert AFTER INSERT ON memory_entities BEGIN
    UPDATE memory_fts SET entities=coalesce(
      (SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=new.memory_id),'')
    WHERE memory_id=new.memory_id;
END;
CREATE TRIGGER memory_entities_fts_delete AFTER DELETE ON memory_entities BEGIN
    UPDATE memory_fts SET entities=coalesce(
      (SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=old.memory_id),'')
    WHERE memory_id=old.memory_id;
END;

UPDATE memory_proposals SET target_memory_id=(
  SELECT target_memory_id FROM memory_proposal_targets WHERE id=memory_proposals.id
) WHERE id IN (SELECT id FROM memory_proposal_targets);
DROP TABLE memory_entities_backup;
DROP TABLE memory_fts_backup;
DROP TABLE memory_proposal_targets;

ALTER TABLE memory_proposals ADD COLUMN expires_at_ms INTEGER;
ALTER TABLE memory_proposals ADD COLUMN target_hash TEXT;
ALTER TABLE memory_proposals ADD COLUMN stale_reason TEXT
  CHECK(stale_reason IS NULL OR length(stale_reason) <= 300);
CREATE TRIGGER memory_proposals_expiry_default AFTER INSERT ON memory_proposals
WHEN NEW.expires_at_ms IS NULL BEGIN
  UPDATE memory_proposals SET expires_at_ms=NEW.created_at_ms+1209600000
  WHERE id=NEW.id AND expires_at_ms IS NULL;
END;

ALTER TABLE mcp_tool_metadata ADD COLUMN read_only INTEGER NOT NULL DEFAULT 0 CHECK(read_only IN (0,1));

CREATE TABLE memory_proposal_notices (
  proposal_id TEXT PRIMARY KEY REFERENCES memory_proposals(id) ON DELETE CASCADE,
  notified_at_ms INTEGER NOT NULL
);

PRAGMA user_version=44;
