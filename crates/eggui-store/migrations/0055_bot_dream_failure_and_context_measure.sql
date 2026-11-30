-- Bots M015: durable dream failure state and the effective-context measure.
--
-- Invariants encoded here:
--   * a bot that never failed a dream reads exactly as it did before: zero
--     consecutive failures, no pause and no notice;
--   * the counter can never go negative;
--   * `dream_paused_until_ms` is the earliest instant another dream may be
--     scheduled after a failure; five consecutive failures pause dreams;
--   * `dream_notice_at_ms` fences the one owner notice per pause episode;
--   * `runs.context_bytes` records the assembled provider bytes of a run, so
--     the effective-context measure never has to rebuild a prompt to report it.
ALTER TABLE bots ADD COLUMN dream_consecutive_failures INTEGER NOT NULL DEFAULT 0
  CHECK(dream_consecutive_failures >= 0);
ALTER TABLE bots ADD COLUMN dream_paused_until_ms INTEGER;
ALTER TABLE bots ADD COLUMN dream_notice_at_ms INTEGER;
ALTER TABLE runs ADD COLUMN context_bytes INTEGER
  CHECK(context_bytes IS NULL OR context_bytes >= 0);
PRAGMA user_version=55;
