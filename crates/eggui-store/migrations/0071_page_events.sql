CREATE TABLE IF NOT EXISTS page_events (
  id TEXT PRIMARY KEY,
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN
    ('checkbox_checked','checkbox_unchecked','page_written','proposal_applied','proposal_rejected')),
  revision INTEGER NOT NULL CHECK(revision >= 1),
  actor_kind TEXT NOT NULL CHECK(actor_kind IN ('owner','agent','bot')),
  actor_run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  item_hash TEXT CHECK(item_hash IS NULL OR length(item_hash) = 64),
  excerpt TEXT CHECK(excerpt IS NULL OR length(excerpt) <= 200),
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS page_events_page ON page_events(page_id, created_at_ms DESC);

CREATE TABLE IF NOT EXISTS page_watches (
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY(page_id, bot_id)
);

-- Keep the check-run links while bot_wakes is rebuilt. Dropping the parent
-- applies ON DELETE SET NULL, so restore those links after the replacement is
-- installed.
DROP TABLE IF EXISTS temp.m009_bot_check_run_wakes;
CREATE TEMP TABLE m009_bot_check_run_wakes AS
  SELECT id,wake_id FROM bot_check_runs WHERE wake_id IS NOT NULL;

DROP TABLE IF EXISTS bot_wakes_new;
CREATE TABLE bot_wakes_new (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    trigger TEXT NOT NULL
        CHECK(trigger IN ('timer','standing','task','notification','owner','manual','dream','page_event')),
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
    created_at_ms INTEGER NOT NULL,
    heartbeat_at_ms INTEGER,
    lease_token INTEGER NOT NULL DEFAULT 0 CHECK(lease_token >= 0),
    productive INTEGER NOT NULL DEFAULT 0 CHECK(productive IN (0,1))
);
INSERT INTO bot_wakes_new(
    id,bot_id,trigger,reason,state,scheduled_for_ms,claimed_at_ms,started_at_ms,
    finished_at_ms,attempts,run_id,error_code,error_message,created_at_ms,
    heartbeat_at_ms,lease_token,productive
)
SELECT
    id,bot_id,trigger,reason,state,scheduled_for_ms,claimed_at_ms,started_at_ms,
    finished_at_ms,attempts,run_id,error_code,error_message,created_at_ms,
    heartbeat_at_ms,lease_token,productive
FROM bot_wakes;
DROP TABLE bot_wakes;
ALTER TABLE bot_wakes_new RENAME TO bot_wakes;
CREATE INDEX IF NOT EXISTS bot_wakes_due ON bot_wakes(state, scheduled_for_ms);
CREATE UNIQUE INDEX IF NOT EXISTS bot_wakes_one_open ON bot_wakes(bot_id)
    WHERE state IN ('queued','claimed','running');
CREATE INDEX IF NOT EXISTS bot_wakes_bot_created ON bot_wakes(bot_id, created_at_ms);
CREATE INDEX IF NOT EXISTS bot_wakes_lease ON bot_wakes(state, heartbeat_at_ms);
UPDATE bot_check_runs
SET wake_id=(SELECT wake_id FROM m009_bot_check_run_wakes WHERE id=bot_check_runs.id)
WHERE id IN (SELECT id FROM m009_bot_check_run_wakes);
DROP TABLE m009_bot_check_run_wakes;

PRAGMA foreign_key_check;
PRAGMA user_version=71;
