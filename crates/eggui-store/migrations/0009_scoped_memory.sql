-- M001 scoped memory: global/project memory items, entities, FTS, policy flags
-- and run snapshots. Global memory has a null folder; project memory requires a
-- folder and cascades with it. Existing projects default to project_only.

ALTER TABLE folders ADD COLUMN memory_mode TEXT NOT NULL DEFAULT 'project_only'
    CHECK(memory_mode IN ('project_only','inherit_global','off'));
ALTER TABLE conversations ADD COLUMN memory_enabled INTEGER NOT NULL DEFAULT 1
    CHECK(memory_enabled IN (0,1));
ALTER TABLE runs ADD COLUMN memory_snapshot_json TEXT
    CHECK(memory_snapshot_json IS NULL OR length(CAST(memory_snapshot_json AS BLOB)) <= 65536);

CREATE TABLE memories (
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
    origin TEXT NOT NULL DEFAULT 'manual' CHECK(origin IN ('manual','explicit','import')),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','superseded')),
    valid_from_ms INTEGER NOT NULL,
    valid_to_ms INTEGER,
    superseded_by TEXT REFERENCES memories(id) ON DELETE SET NULL,
    source_conversation_id TEXT,
    source_message_id TEXT,
    source_run_id TEXT,
    source_label TEXT CHECK(source_label IS NULL OR length(CAST(source_label AS BLOB)) <= 300),
    source_excerpt TEXT CHECK(source_excerpt IS NULL OR length(CAST(source_excerpt AS BLOB)) <= 512),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    last_used_at_ms INTEGER,
    use_count INTEGER NOT NULL DEFAULT 0 CHECK(use_count >= 0),
    CHECK ((scope = 'global' AND folder_id IS NULL) OR (scope = 'project' AND folder_id IS NOT NULL)),
    CHECK (status != 'superseded' OR valid_to_ms IS NOT NULL)
);

CREATE INDEX memories_scope_status ON memories(scope, status);
CREATE INDEX memories_folder_status ON memories(folder_id, status);
CREATE INDEX memories_validity ON memories(status, valid_from_ms, valid_to_ms);
CREATE INDEX memories_pinned ON memories(pinned, importance);
CREATE INDEX memories_updated ON memories(updated_at_ms DESC, id);

CREATE TABLE memory_entities (
    memory_id TEXT NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    entity TEXT NOT NULL CHECK(length(CAST(entity AS BLOB)) BETWEEN 1 AND 200),
    display TEXT NOT NULL CHECK(length(CAST(display AS BLOB)) BETWEEN 1 AND 200),
    PRIMARY KEY(memory_id, entity)
);

CREATE VIRTUAL TABLE memory_fts USING fts5(
    memory_id UNINDEXED,
    title,
    content,
    retrieval_keys,
    entities,
    tokenize='unicode61'
);

INSERT INTO memory_fts(memory_id, title, content, retrieval_keys, entities)
SELECT id, title, content, retrieval_keys, ''
FROM memories;

CREATE TRIGGER memories_fts_insert AFTER INSERT ON memories BEGIN
    INSERT INTO memory_fts(memory_id, title, content, retrieval_keys, entities)
    VALUES (new.id, new.title, new.content, new.retrieval_keys, '');
END;

CREATE TRIGGER memories_fts_update AFTER UPDATE ON memories BEGIN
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

CREATE TRIGGER memory_entities_fts_insert AFTER INSERT ON memory_entities BEGIN
    UPDATE memory_fts
    SET entities = coalesce((SELECT group_concat(entity, ' ') FROM memory_entities WHERE memory_id = new.memory_id), '')
    WHERE memory_id = new.memory_id;
END;

CREATE TRIGGER memory_entities_fts_delete AFTER DELETE ON memory_entities BEGIN
    UPDATE memory_fts
    SET entities = coalesce((SELECT group_concat(entity, ' ') FROM memory_entities WHERE memory_id = old.memory_id), '')
    WHERE memory_id = old.memory_id;
END;

INSERT INTO app_settings(key, value) VALUES ('memory_enabled', '1');

PRAGMA user_version=9;
