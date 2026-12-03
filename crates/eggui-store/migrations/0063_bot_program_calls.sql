-- Bots M028: durable, replayable calls made by a check program.
--
-- Invariants encoded here:
--   * every call belongs to both its check and the run that executed it; deleting
--     either owner removes the nested call history;
--   * a run's sequence is non-negative and unique, so replay can identify one
--     deterministic call without replacing an earlier record;
--   * pending is the only in-flight state; startup marks abandoned calls unknown
--     rather than executing them again;
--   * terminal result and error details stay on the call row as the audit unit.
--
-- Additive over schema 62: existing check runs are unchanged and the new ledger
-- starts empty.
CREATE TABLE IF NOT EXISTS bot_program_calls (
  id TEXT PRIMARY KEY,
  check_id TEXT NOT NULL REFERENCES bot_checks(id) ON DELETE CASCADE,
  run_id TEXT NOT NULL REFERENCES bot_check_runs(id) ON DELETE CASCADE,
  seq INTEGER NOT NULL CHECK(seq >= 0),
  tool TEXT NOT NULL,
  arguments_json TEXT NOT NULL,
  arguments_digest TEXT NOT NULL,
  state TEXT NOT NULL CHECK(state IN ('pending','completed','failed','unknown')),
  result_json TEXT,
  result_digest TEXT,
  error_code TEXT,
  started_at_ms INTEGER NOT NULL,
  finished_at_ms INTEGER
);
CREATE UNIQUE INDEX IF NOT EXISTS bot_program_calls_seq ON bot_program_calls(run_id, seq);

PRAGMA user_version=63;
