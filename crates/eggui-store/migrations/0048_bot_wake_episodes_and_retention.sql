-- Memory M016: bot-wake episodes, retention classes and per-bot quotas.
--
-- Invariants encoded here:
--   * a quota row is optional; a missing row means the bounded defaults, so a
--     bot created before this migration needs no backfill;
--   * retention_class is a retrieval-eligibility label, not a deletion state;
--     existing rows default to warm and stay visible to the first context;
--   * the folder/time indexes make the rollup and quota passes bounded without
--     scanning every episode or summary node.
CREATE TABLE bot_memory_policy (
  bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
  quota_items INTEGER NOT NULL DEFAULT 5000 CHECK(quota_items > 0),
  quota_episodes INTEGER NOT NULL DEFAULT 20000 CHECK(quota_episodes > 0),
  quota_nodes INTEGER NOT NULL DEFAULT 2000 CHECK(quota_nodes > 0),
  quota_bytes INTEGER NOT NULL DEFAULT 52428800 CHECK(quota_bytes > 0),
  warm_episode_days INTEGER NOT NULL DEFAULT 90 CHECK(warm_episode_days > 0),
  cold_episode_days INTEGER NOT NULL DEFAULT 365
    CHECK(cold_episode_days >= warm_episode_days),
  updated_at_ms INTEGER NOT NULL
);

ALTER TABLE memory_episodes ADD COLUMN retention_class TEXT NOT NULL DEFAULT 'warm'
  CHECK(retention_class IN ('hot','warm','cold','archive'));
ALTER TABLE memory_summary_nodes ADD COLUMN retention_class TEXT NOT NULL DEFAULT 'warm'
  CHECK(retention_class IN ('hot','warm','cold','archive'));

CREATE INDEX memory_episodes_folder_time
  ON memory_episodes(folder_id, ended_at_ms DESC);
CREATE INDEX memory_summary_folder_level
  ON memory_summary_nodes(folder_id, level, updated_at_ms DESC);

PRAGMA user_version=48;
