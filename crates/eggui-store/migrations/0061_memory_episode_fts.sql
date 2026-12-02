-- Memory M028: a derived full-text index over episodes (schema 61).
--
-- `memory_episode_fts` is an external-content FTS5 table: the text stays in
-- `memory_episodes` at the shared rowid, so dropping or rebuilding this table
-- loses no canonical row. The triggers mirror `memory_fts` and run inside the
-- episode's own settlement transaction, so a rolled-back wake indexes nothing.
CREATE VIRTUAL TABLE IF NOT EXISTS memory_episode_fts USING fts5(
  id UNINDEXED, title, summary,
  content='memory_episodes', content_rowid='rowid',
  tokenize='porter unicode61'
);

CREATE TRIGGER IF NOT EXISTS memory_episodes_fts_insert AFTER INSERT ON memory_episodes BEGIN
  INSERT INTO memory_episode_fts(rowid, id, title, summary)
  VALUES(new.rowid, new.id, new.title, new.summary);
END;

CREATE TRIGGER IF NOT EXISTS memory_episodes_fts_update
AFTER UPDATE OF id, title, summary ON memory_episodes BEGIN
  INSERT INTO memory_episode_fts(memory_episode_fts, rowid, id, title, summary)
  VALUES('delete', old.rowid, old.id, old.title, old.summary);
  INSERT INTO memory_episode_fts(rowid, id, title, summary)
  VALUES(new.rowid, new.id, new.title, new.summary);
END;

CREATE TRIGGER IF NOT EXISTS memory_episodes_fts_delete AFTER DELETE ON memory_episodes BEGIN
  INSERT INTO memory_episode_fts(memory_episode_fts, rowid, id, title, summary)
  VALUES('delete', old.rowid, old.id, old.title, old.summary);
END;

-- Index every episode that existed before this migration.
INSERT INTO memory_episode_fts(memory_episode_fts) VALUES('rebuild');

PRAGMA user_version=61;
