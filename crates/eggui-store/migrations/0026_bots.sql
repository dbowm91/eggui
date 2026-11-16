-- Bots M001: a bot is an owner object with one conversation and one hidden
-- project folder that acts as its memory scope (ADR-0019).
--
-- Invariants encoded here:
--   * one bot owns exactly one conversation (`conversation_id` is unique and
--     cascades with the chat);
--   * one bot owns at most one folder (`folders.bot_id` is unique among
--     non-NULL values), and that folder disappears with the bot;
--   * names are 1-60 characters; uniqueness among non-retired bots is enforced
--     by the store because a retired bot may share a name with a live one;
--   * a retired bot is a state, never a delete.
CREATE TABLE bots (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 60),
    icon TEXT NOT NULL DEFAULT 'sparkles'
        CHECK(length(CAST(icon AS BLOB)) BETWEEN 1 AND 32),
    color TEXT NOT NULL DEFAULT 'slate'
        CHECK(length(CAST(color AS BLOB)) BETWEEN 1 AND 32),
    conversation_id TEXT NOT NULL UNIQUE REFERENCES conversations(id) ON DELETE CASCADE,
    instructions TEXT
        CHECK(instructions IS NULL OR length(CAST(instructions AS BLOB)) <= 8000),
    onboarding TEXT NOT NULL DEFAULT 'pending'
        CHECK(onboarding IN ('pending','complete')),
    state TEXT NOT NULL CHECK(state IN ('active','paused','retired')),
    pause_reason TEXT,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    retired_at_ms INTEGER
);
CREATE INDEX bots_state_created ON bots(state, created_at_ms);

ALTER TABLE folders ADD COLUMN bot_id TEXT REFERENCES bots(id) ON DELETE CASCADE;
CREATE UNIQUE INDEX folders_bot ON folders(bot_id) WHERE bot_id IS NOT NULL;

PRAGMA user_version=26;
