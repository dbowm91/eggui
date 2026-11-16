-- Bots M003: the autonomous wake queue and the bot's model binding (ADR-0019).
--
-- Invariants encoded here:
--   * one open wake per bot (queued, claimed or running) through the partial
--     unique index; a later trigger coalesces into that row instead of
--     queueing a second;
--   * a wake is one ordinary run with one terminal outcome, linked by run_id;
--   * `next_wake_at_ms` is display state for the next wake the bot scheduled,
--     never the claim source (the queue is);
--   * the wake cap is bounded so a runaway configuration cannot wake forever;
--   * the model binding is nullable: a bot that the owner has never engaged has
--     no model and its wakes are skipped rather than guessed.
ALTER TABLE bots ADD COLUMN next_wake_at_ms INTEGER;
ALTER TABLE bots ADD COLUMN wake_cap_per_day INTEGER NOT NULL DEFAULT 48
    CHECK(wake_cap_per_day BETWEEN 1 AND 288);
ALTER TABLE bots ADD COLUMN model_connection_id TEXT;
ALTER TABLE bots ADD COLUMN model_id TEXT;
-- A wake schedules its successor while it is still `running`, and the partial
-- unique index below allows only one open row per bot. The successor is parked
-- here and materialized as a queued wake when the running wake settles.
ALTER TABLE bots ADD COLUMN next_wake_reason TEXT
    CHECK(next_wake_reason IS NULL OR length(next_wake_reason) BETWEEN 1 AND 2000);
ALTER TABLE bots ADD COLUMN next_wake_trigger TEXT
    CHECK(next_wake_trigger IS NULL OR next_wake_trigger IN ('timer','standing','task','notification','owner','manual','dream'));

CREATE TABLE bot_wakes (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    trigger TEXT NOT NULL
        CHECK(trigger IN ('timer','standing','task','notification','owner','manual','dream')),
    reason TEXT NOT NULL CHECK(length(reason) BETWEEN 1 AND 2000),
    state TEXT NOT NULL
        CHECK(state IN ('queued','claimed','running','completed','failed','cancelled','skipped')),
    scheduled_for_ms INTEGER NOT NULL,
    claimed_at_ms INTEGER,
    started_at_ms INTEGER,
    finished_at_ms INTEGER,
    attempts INTEGER NOT NULL DEFAULT 0,
    run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
    error_code TEXT,
    error_message TEXT,
    created_at_ms INTEGER NOT NULL
);
CREATE INDEX bot_wakes_due ON bot_wakes(state, scheduled_for_ms);
CREATE UNIQUE INDEX bot_wakes_one_open ON bot_wakes(bot_id)
    WHERE state IN ('queued','claimed','running');
CREATE INDEX bot_wakes_bot_created ON bot_wakes(bot_id, created_at_ms);

PRAGMA user_version=28;
