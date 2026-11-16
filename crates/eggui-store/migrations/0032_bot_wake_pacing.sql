-- Bots wake pacing: tokens are the cost control, so the daily wake count stops
-- being the binding constraint and a wake loop with no progress fades out
-- instead of dying at a count.
--
-- Invariants encoded here:
--   * the default ceiling becomes 288, the maximum the five-minute wake floor
--     allows in one day; the owner can set it to any value in 1..=288;
--   * `idle_wake_streak` counts consecutive completed wakes that did no work.
--     Only a completed non-dream wake moves it: productive resets it to zero,
--     idle increments it. A failed, cancelled, skipped or interrupted wake and
--     every dream leave it unchanged, so a broken run is never mistaken for a
--     useless one;
--   * `bot_wakes.productive` is the per-wake signal the settle reads: one tool
--     call other than `bot_schedule_wake` marks the wake productive;
--   * the backfill only rewrites the old default 48. There was no owner
--     control before this schema, so every 48 was the default; any other value
--     could only have been written by a fixture or a manual edit and is kept.
ALTER TABLE bots ADD COLUMN idle_wake_streak INTEGER NOT NULL DEFAULT 0
    CHECK(idle_wake_streak >= 0);
ALTER TABLE bot_wakes ADD COLUMN productive INTEGER NOT NULL DEFAULT 0
    CHECK(productive IN (0,1));
UPDATE bots SET wake_cap_per_day = 288 WHERE wake_cap_per_day = 48;

PRAGMA user_version=32;
