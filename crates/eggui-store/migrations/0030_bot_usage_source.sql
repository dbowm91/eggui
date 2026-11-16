-- Bots M007: provenance on every bot usage charge, so a model call whose
-- provider reported no usage is still visible and countable instead of
-- vanishing (ADR-0019).
--
-- Invariants encoded here:
--   * every `bot_usage_calls` row names its source: `provider` when the
--     provider reported at least one token counter, `none` when it reported
--     no usage at all;
--   * a `none` row charges zero and is never upgraded, because the charge key
--     is still (run_id, call_index) and the insert is ignored on replay;
--   * existing rows default to `provider`, which is correct for every charge
--     written before this migration: they all came from provider-reported
--     Usage events;
--   * the (bot_id, day, usage_source) index answers the unmetered count for a
--     day without scanning the whole ledger.
ALTER TABLE bot_usage_calls ADD COLUMN usage_source TEXT NOT NULL DEFAULT 'provider'
    CHECK(usage_source IN ('provider','none'));
CREATE INDEX bot_usage_calls_bot_source ON bot_usage_calls(bot_id, day, usage_source);

PRAGMA user_version=30;
