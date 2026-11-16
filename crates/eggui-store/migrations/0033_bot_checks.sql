-- Bots M011: deterministic bot checks that wake the bot only on a signal.
--
-- Invariants encoded here:
--   * a check belongs to exactly one bot and is removed with it; its runs and
--     the bot's check-workspace mapping cascade, so a deleted bot leaves no
--     check rows behind;
--   * `(bot_id, name)` is unique, so the owner and the bot address one check
--     by one name;
--   * `interval_seconds` is bounded to 5 minutes .. 24 hours, the range the
--     five-minute maintenance pass can honour without a general cron syntax;
--   * `condition` is one of the three deterministic rules; the check itself
--     makes no model call;
--   * `next_run_at_ms` is the only claim source. A runner advances it inside
--     the same conditional update that claims the check, so two passes cannot
--     run the same check and a crash cannot duplicate a run;
--   * `script_path` is workspace-relative and derived from the check id
--     (`checks/<id>.sh`); the store refuses anything else, so a script can
--     never point outside its workspace;
--   * a run row is inserted before the VM command starts. `finished_at_ms IS
--     NULL` marks an in-flight run; startup rewrites one to `failed`/
--     `interrupted` exactly once;
--   * `wake_id` links the one wake a matched run enqueued; the wake's deletion
--     clears the link rather than deleting history;
--   * a check workspace is an ordinary `coding_workspaces` row with
--     `kind='check'`. The mapping has one workspace per bot and the coding
--     manager filters it out of the coding list.
--
-- Additive over schema 32: every existing coding workspace reads back as
-- `kind='coding'`, and the three new tables are empty. No existing row is
-- rewritten.
ALTER TABLE coding_workspaces ADD COLUMN kind TEXT NOT NULL DEFAULT 'coding'
  CHECK(kind IN ('coding','check'));

CREATE TABLE bot_checks (
  id TEXT PRIMARY KEY,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 60),
  script_path TEXT NOT NULL,          -- relative, derived: checks/<id>.sh
  interval_seconds INTEGER NOT NULL CHECK(interval_seconds BETWEEN 300 AND 86400),
  condition TEXT NOT NULL CHECK(condition IN ('nonzero','changed','always')),
  state TEXT NOT NULL DEFAULT 'active' CHECK(state IN ('active','paused')),
  next_run_at_ms INTEGER,
  last_run_at_ms INTEGER,
  last_exit_code INTEGER,
  last_output_digest TEXT,
  consecutive_failures INTEGER NOT NULL DEFAULT 0,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  UNIQUE(bot_id, name)
);
CREATE INDEX bot_checks_due ON bot_checks(state, next_run_at_ms);

CREATE TABLE bot_check_runs (
  id TEXT PRIMARY KEY,
  check_id TEXT NOT NULL REFERENCES bot_checks(id) ON DELETE CASCADE,
  started_at_ms INTEGER NOT NULL,
  finished_at_ms INTEGER,
  exit_code INTEGER,
  output_digest TEXT,
  output_excerpt TEXT,
  outcome TEXT NOT NULL CHECK(outcome IN ('matched','quiet','failed','skipped')),
  wake_id TEXT REFERENCES bot_wakes(id) ON DELETE SET NULL,
  error_code TEXT,
  error_message TEXT
);
CREATE INDEX bot_check_runs_check ON bot_check_runs(check_id, started_at_ms);

CREATE TABLE bot_check_workspaces (
  bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
  workspace_id TEXT NOT NULL REFERENCES coding_workspaces(id) ON DELETE CASCADE,
  created_at_ms INTEGER NOT NULL
);

PRAGMA user_version=33;
