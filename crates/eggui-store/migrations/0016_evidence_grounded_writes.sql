-- Memory M006: evidence-grounded writes.
--
-- Additive only: no canonical column is dropped or renamed. `evidence_role`
-- records whether a memory item can be attributed to an owner statement
-- ('owner'), to assistant text alone ('assistant'), to both ('mixed'), or
-- cannot be verified ('unknown'). Historical inferred items cannot be
-- re-verified, so they become 'unknown' rather than claiming owner
-- attribution; manual, explicit and imported rows keep the 'owner' default.
--
-- `memory_fts` is recreated with the `porter` stemmer over `unicode61`, which
-- normalises inflection (`deployments` -> `deploy`, `deployed` -> `deploi`).
-- Porter alone does not join `deploy` and `deployment`: the verb stems to
-- `deploi` while the noun stems to `deploy`, so `memory_fts_query` carries two
-- narrow query-side alternatives for that pair. Memory content is assumed
-- English: porter is an English-only stemmer. The declared column order is
-- preserved so the positional
-- `bm25(memory_fts, 0.0, 3.0, 1.0, 2.0, 1.5)` call in
-- `collect_memory_candidates` stays valid. No `prefix='5'` index is added:
-- M005 measured prefix expansion at roughly 0.2 ms and this plan makes the
-- prefix index conditional on a measurement that does not call for it.
--
-- Dropping `memory_fts` leaves the five triggers that write it dangling, so
-- all five are dropped and recreated against the new table, then the index is
-- rebuilt from canonical rows exactly as `rebuild_memory_fts` does.

ALTER TABLE memories ADD COLUMN evidence_role TEXT NOT NULL DEFAULT 'owner'
    CHECK(evidence_role IN ('owner','assistant','mixed','unknown'));

UPDATE memories SET evidence_role='unknown' WHERE origin='inferred';

DROP TRIGGER IF EXISTS memories_fts_insert;
DROP TRIGGER IF EXISTS memories_fts_update;
DROP TRIGGER IF EXISTS memories_fts_delete;
DROP TRIGGER IF EXISTS memory_entities_fts_insert;
DROP TRIGGER IF EXISTS memory_entities_fts_delete;

DROP TABLE memory_fts;

CREATE VIRTUAL TABLE memory_fts USING fts5(
    memory_id UNINDEXED,
    title,
    content,
    retrieval_keys,
    entities,
    tokenize='porter unicode61'
);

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

INSERT INTO memory_fts(memory_id, title, content, retrieval_keys, entities)
SELECT m.id, m.title, m.content, m.retrieval_keys,
       coalesce((SELECT group_concat(entity, ' ') FROM memory_entities WHERE memory_id = m.id), '')
FROM memories m;

PRAGMA user_version=16;
