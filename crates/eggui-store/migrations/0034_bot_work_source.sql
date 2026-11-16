-- Memory M009: name the kind of work a bot ledger charge paid for, so the
-- memory worker's provider call is charged once to the bot's budget instead of
-- sitting outside it (ADR-0019, ADR-0008).
--
-- Invariants encoded here:
--   * every row names its work source: `run` for a model call the run made,
--     `extraction` for the memory worker's call, `maintenance` for a future
--     background worker;
--   * the charge key becomes (run_id, work_source, call_index), so a run call
--     and an extraction call that share a run id and index cannot collide;
--   * existing rows become `run`, which is correct for every charge written
--     before this migration: all of them came from a run's own Usage event;
--   * the day aggregate `bot_usage_days` is unchanged, so `usage_today` still
--     sums every work source and the breakdown is a second read over the same
--     rows;
--   * `usage_source` (provider/none) stays the separate M007 concept: a call
--     whose provider reported nothing is recorded with zero tokens and counted
--     as unmetered.
PRAGMA defer_foreign_keys=ON;
CREATE TABLE bot_usage_calls_new (
    bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    run_id TEXT NOT NULL,
    work_source TEXT NOT NULL DEFAULT 'run'
        CHECK(work_source IN ('run','extraction','maintenance')),
    call_index INTEGER NOT NULL,
    day TEXT NOT NULL,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    cached_tokens INTEGER NOT NULL DEFAULT 0,
    usage_source TEXT NOT NULL DEFAULT 'provider'
        CHECK(usage_source IN ('provider','none')),
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (run_id, work_source, call_index)
);
INSERT INTO bot_usage_calls_new(
    bot_id,run_id,work_source,call_index,day,input_tokens,output_tokens,
    cached_tokens,usage_source,created_at_ms
)
SELECT bot_id,run_id,'run',call_index,day,input_tokens,output_tokens,
       cached_tokens,usage_source,created_at_ms
FROM bot_usage_calls;
DROP TABLE bot_usage_calls;
ALTER TABLE bot_usage_calls_new RENAME TO bot_usage_calls;
CREATE INDEX bot_usage_calls_bot_day ON bot_usage_calls(bot_id, day);
CREATE INDEX bot_usage_calls_bot_source ON bot_usage_calls(bot_id, day, usage_source);
CREATE INDEX bot_usage_calls_bot_work ON bot_usage_calls(bot_id, day, work_source);

PRAGMA user_version=34;
