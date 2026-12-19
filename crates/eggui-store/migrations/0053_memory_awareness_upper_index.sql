-- M016: covering indexes for the bounded awareness upper bound and change
-- counters. The previous indexes filter by scope/folder/status but still sort
-- every matching row; these let SQLite read the ordered latest row directly.
-- IF NOT EXISTS lets a database left at version 52 by a locally interrupted
-- build recover on reopen; the migration transaction still records version 53.
CREATE INDEX IF NOT EXISTS memories_awareness_upper ON memories(scope, folder_id, status, updated_at_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS memory_episodes_awareness_upper ON memory_episodes(agent_id, folder_id, ended_at_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS memory_summary_awareness_upper ON memory_summary_nodes(agent_id, folder_id, updated_at_ms DESC, id DESC);
PRAGMA user_version=53;
