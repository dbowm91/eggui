-- The main agent of a bot is autonomous by default: it decides what it
-- needs and what the agents under it may use, so work carried out on the
-- owner's behalf never waits for an owner decision. The owner keeps the last
-- word per bot by denying one tool or plugin, and the global capability
-- switch still stops everything.
ALTER TABLE bot_capability_settings
  ADD COLUMN autonomous INTEGER NOT NULL DEFAULT 1 CHECK (autonomous IN (0,1));

CREATE TABLE bot_capability_denials (
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  capability TEXT NOT NULL CHECK(length(capability) BETWEEN 1 AND 200),
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY (bot_id, capability)
);

-- The owner raised the defaults: a main bot gets twenty agent slots and a
-- billion tokens a day. Only bots still on the old default move, so a budget
-- the owner set by hand stays as it is.
UPDATE bots SET daily_token_budget=1000000000 WHERE daily_token_budget=500000000;
UPDATE agents SET slot_budget=20 WHERE kind='main' AND slot_budget=0;

PRAGMA user_version=46;
