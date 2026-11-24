ALTER TABLE bots ADD COLUMN owner_context_enabled INTEGER NOT NULL DEFAULT 1
  CHECK (owner_context_enabled IN (0,1));

PRAGMA user_version=47;
