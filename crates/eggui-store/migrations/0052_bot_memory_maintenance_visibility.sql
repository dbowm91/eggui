-- Memory M025: persist the latest rollup and quota outcome for each bot.
--
-- Invariants encoded here:
--   * one row per bot is an operational snapshot, replaced by each pass;
--   * the row contains counters only, and follows bot deletion by cascade.
CREATE TABLE bot_memory_maintenance (
  bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
  ran_at_ms INTEGER NOT NULL,
  items INTEGER NOT NULL DEFAULT 0,
  episodes INTEGER NOT NULL DEFAULT 0,
  nodes INTEGER NOT NULL DEFAULT 0,
  bytes INTEGER NOT NULL DEFAULT 0,
  rollups INTEGER NOT NULL DEFAULT 0,
  demoted_episodes INTEGER NOT NULL DEFAULT 0,
  demoted_nodes INTEGER NOT NULL DEFAULT 0,
  quota_exceeded INTEGER NOT NULL DEFAULT 0 CHECK(quota_exceeded IN (0,1)),
  updated_at_ms INTEGER NOT NULL
);
PRAGMA user_version=52;
