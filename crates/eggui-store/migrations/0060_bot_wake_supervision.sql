-- Bots M023: a failed wake retries with a bounded backoff and one notice.
--
-- Invariants encoded here, mirroring the dream columns of migration 55:
--   * a bot that never failed a wake reads exactly as it did before: zero
--     consecutive failures, no pause and no notice;
--   * the counter can never go negative;
--   * `wake_paused_until_ms` is the earliest instant another work wake may be
--     scheduled after the retry cap, and `wake_notice_at_ms` fences the one
--     owner notice per pause episode.
ALTER TABLE bots ADD COLUMN wake_consecutive_failures INTEGER NOT NULL DEFAULT 0
  CHECK(wake_consecutive_failures >= 0);
ALTER TABLE bots ADD COLUMN wake_paused_until_ms INTEGER;
ALTER TABLE bots ADD COLUMN wake_notice_at_ms INTEGER;
PRAGMA user_version=60;
