-- Bots M004: the continuity note and the dream schedule (ADR-0008, ADR-0019).
--
-- The bot's hidden project folder remains its only memory scope. This
-- migration adds no memory table and rebuilds no `memories` row: it stores the
-- bounded self-model the bot carries between wakes, the dream clock and the
-- per-dream token cap.
--
-- Invariants encoded here:
--   * the continuity note is bounded to 8 KiB in the schema, so a tool or a
--     route cannot store an unbounded prompt for the next wake;
--   * `continuity_version` increments on every accepted update, giving the
--     owner a stable identity for the note;
--   * `dream_hour` is a local hour in 0..23; the server resolves it against
--     the owner's timezone and never against UTC;
--   * `last_dream_at_ms` is set only when a dream completes, so a failed or
--     cancelled dream leaves the previous continuity and schedule intact;
--   * `dream_token_cap` bounds one dream run independently of the daily budget.
ALTER TABLE bots ADD COLUMN continuity TEXT
    CHECK(continuity IS NULL OR length(CAST(continuity AS BLOB)) <= 8192);
ALTER TABLE bots ADD COLUMN continuity_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE bots ADD COLUMN dream_hour INTEGER NOT NULL DEFAULT 3
    CHECK(dream_hour BETWEEN 0 AND 23);
ALTER TABLE bots ADD COLUMN last_dream_at_ms INTEGER;
ALTER TABLE bots ADD COLUMN dream_token_cap INTEGER NOT NULL DEFAULT 5000000
    CHECK(dream_token_cap >= 0);

PRAGMA user_version=29;
