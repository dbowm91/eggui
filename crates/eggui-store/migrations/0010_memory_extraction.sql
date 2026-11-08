-- M002 derived summaries, durable extraction jobs, capture settings, the
-- owner-edit lock and an explicit `inferred` origin for automatic memory.
-- Memory items remain portable; summaries and jobs do not.
PRAGMA defer_foreign_keys=ON;

CREATE TABLE conversation_summaries (
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    branch_id TEXT NOT NULL,
    through_message_id TEXT,
    summary TEXT NOT NULL CHECK(length(CAST(summary AS BLOB)) <= 4096),
    version INTEGER NOT NULL DEFAULT 1 CHECK(version > 0),
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY(conversation_id, branch_id),
    FOREIGN KEY(branch_id, conversation_id) REFERENCES branches(id, conversation_id) ON DELETE CASCADE
);

CREATE TABLE project_summaries (
    folder_id TEXT PRIMARY KEY REFERENCES folders(id) ON DELETE CASCADE,
    summary TEXT NOT NULL CHECK(length(CAST(summary AS BLOB)) <= 6144),
    source_version INTEGER NOT NULL DEFAULT 0 CHECK(source_version >= 0),
    updated_at_ms INTEGER NOT NULL
);

CREATE TABLE memory_jobs (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    branch_id TEXT NOT NULL,
    through_message_id TEXT NOT NULL,
    run_id TEXT,
    model_connection_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('queued','running','failed','done','cancelled')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts >= 0),
    idempotency_key TEXT NOT NULL UNIQUE,
    next_attempt_at_ms INTEGER NOT NULL,
    first_queued_at_ms INTEGER NOT NULL,
    last_error TEXT CHECK(last_error IS NULL OR length(CAST(last_error AS BLOB)) <= 500),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX memory_jobs_due ON memory_jobs(state, next_attempt_at_ms);
CREATE INDEX memory_jobs_conversation ON memory_jobs(conversation_id, state);

-- Rebuild the memory table to extend the closed origin set and add the
-- owner-edit lock plus an exact normalized-content hash. Entities are preserved
-- through a constraint-free backup while the canonical table is replaced.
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
    origin TEXT NOT NULL DEFAULT 'manual' CHECK(origin IN ('manual','explicit','import','inferred')),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','superseded')),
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
    CHECK ((scope = 'global' AND folder_id IS NULL) OR (scope = 'project' AND folder_id IS NOT NULL)),
    CHECK (status != 'superseded' OR valid_to_ms IS NOT NULL)
);

INSERT INTO memories_new(
    id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,
    sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,
    source_conversation_id,source_message_id,source_run_id,source_label,
    source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,use_count,
    user_edited,content_hash
)
SELECT
    id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,
    sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,
    source_conversation_id,source_message_id,source_run_id,source_label,
    source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,use_count,
    0,''
FROM memories;

CREATE TABLE memory_entities_backup AS SELECT memory_id,entity,display FROM memory_entities;
DROP TABLE memories;
ALTER TABLE memories_new RENAME TO memories;

CREATE INDEX memories_scope_status ON memories(scope, status);
CREATE INDEX memories_folder_status ON memories(folder_id, status);
CREATE INDEX memories_validity ON memories(status, valid_from_ms, valid_to_ms);
CREATE INDEX memories_pinned ON memories(pinned, importance);
CREATE INDEX memories_updated ON memories(updated_at_ms DESC, id);
CREATE INDEX memories_content_hash ON memories(scope, folder_id, content_hash);

CREATE TRIGGER memories_fts_insert AFTER INSERT ON memories BEGIN
    INSERT INTO memory_fts(memory_id, title, content, retrieval_keys, entities)
    VALUES (new.id, new.title, new.content, new.retrieval_keys, '');
END;

CREATE TRIGGER memories_fts_update AFTER UPDATE OF title, content, retrieval_keys ON memories BEGIN
    DELETE FROM memory_fts WHERE memory_id = old.id;
    INSERT INTO memory_fts(memory_id, title, content, retrieval_keys, entities)
    VALUES (
        new.id,
        new.title,
        new.content,
        new.retrieval_keys,
        coalesce((SELECT group_concat(entity, ' ') FROM memory_entities WHERE memory_id = new.id), '')
    );
END;

CREATE TRIGGER memories_fts_delete AFTER DELETE ON memories BEGIN
    DELETE FROM memory_fts WHERE memory_id = old.id;
END;

-- Entity FTS triggers already exist from migration 0009 and remain attached
-- to memory_entities while the canonical memory table is rebuilt.

INSERT INTO memory_entities(memory_id,entity,display)
SELECT memory_id,entity,display FROM memory_entities_backup;
DROP TABLE memory_entities_backup;

DELETE FROM memory_fts;
INSERT INTO memory_fts(memory_id,title,content,retrieval_keys,entities)
SELECT m.id,m.title,m.content,m.retrieval_keys,coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=m.id),'')
FROM memories m;

INSERT INTO app_settings(key, value) VALUES ('memory_auto_capture', '1');
INSERT INTO app_settings(key, value) VALUES ('memory_sensitive_auto_capture', '0');

PRAGMA user_version=10;
