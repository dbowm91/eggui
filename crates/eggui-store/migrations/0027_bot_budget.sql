-- Bots M002: a per-bot daily token allowance plus the durable usage ledger
-- that makes charging idempotent across replays and restarts (ADR-0019).
--
-- Invariants encoded here:
--   * `budget_paused` is a separate boolean; `state` stays active|paused|retired
--     so a budget pause never has to rebuild the `bots` CHECK constraint;
--   * a charge is keyed by (run_id, call_index), so a replayed usage event or a
--     restart cannot charge the same call twice;
--   * the day row is an aggregate over the charge rows and exists only for days
--     that recorded at least one new charge.
ALTER TABLE bots ADD COLUMN daily_token_budget INTEGER NOT NULL DEFAULT 500000000
    CHECK(daily_token_budget >= 0);
ALTER TABLE bots ADD COLUMN temp_budget_extra INTEGER NOT NULL DEFAULT 0
    CHECK(temp_budget_extra >= 0);
ALTER TABLE bots ADD COLUMN temp_budget_until_ms INTEGER;
ALTER TABLE bots ADD COLUMN budget_paused INTEGER NOT NULL DEFAULT 0
    CHECK(budget_paused IN (0,1));

CREATE TABLE bot_usage_calls (
    bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    run_id TEXT NOT NULL,
    call_index INTEGER NOT NULL,
    day TEXT NOT NULL,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    cached_tokens INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (run_id, call_index)
);
CREATE INDEX bot_usage_calls_bot_day ON bot_usage_calls(bot_id, day);

CREATE TABLE bot_usage_days (
    bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    day TEXT NOT NULL,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    cached_tokens INTEGER NOT NULL DEFAULT 0,
    model_calls INTEGER NOT NULL DEFAULT 0,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (bot_id, day)
);

PRAGMA user_version=27;
