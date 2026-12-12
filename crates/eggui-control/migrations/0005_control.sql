-- Control plane schema 5: durable per-account due-work schedule and content schema inventory.
CREATE TABLE account_schedule (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN ('tasks','bots','maintenance','library','memory','coding')),
  next_at_ms INTEGER NOT NULL,
  lease_owner TEXT,
  lease_until_ms INTEGER,
  updated_at_ms INTEGER NOT NULL,
  PRIMARY KEY(account_id, kind)
);
CREATE INDEX account_schedule_due ON account_schedule(kind, next_at_ms, lease_until_ms);
ALTER TABLE accounts ADD COLUMN content_schema_version INTEGER;
ALTER TABLE accounts ADD COLUMN content_checked_at_ms INTEGER;
PRAGMA user_version = 5;
