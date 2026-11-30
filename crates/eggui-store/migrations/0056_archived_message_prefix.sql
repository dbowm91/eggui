-- Bots M016: a closed prefix stays stored, exportable and searchable.
--
-- Invariants encoded here:
--   * every existing message is live (NULL), so an existing database behaves
--     exactly as before until a compaction archives a prefix;
--   * archiving only sets a timestamp; no message is deleted or rewritten;
--   * the index serves the live branch load and the archived transcript.
ALTER TABLE messages ADD COLUMN archived_at_ms INTEGER;
CREATE INDEX messages_branch_live ON messages(conversation_id, branch_id, archived_at_ms);
PRAGMA user_version=56;
