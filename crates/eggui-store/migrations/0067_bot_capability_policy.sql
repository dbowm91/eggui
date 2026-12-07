-- Bots M029: owner policy layered over the already-shipped MCP grants.
-- An absent row is resolved as ask for a currently granted capability and
-- block for an ungranted capability by the executor.
CREATE TABLE IF NOT EXISTS bot_capability_policy (
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  capability TEXT NOT NULL CHECK(length(capability) BETWEEN 1 AND 256),
  mode TEXT NOT NULL CHECK(mode IN ('allow','ask','block')),
  updated_at_ms INTEGER NOT NULL,
  UNIQUE(bot_id, capability)
);
CREATE INDEX IF NOT EXISTS bot_capability_policy_bot_id
  ON bot_capability_policy(bot_id);

PRAGMA user_version=67;
