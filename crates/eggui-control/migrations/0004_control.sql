CREATE TABLE global_providers (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL,
  base_url TEXT NOT NULL,
  discovery_url TEXT,
  enabled INTEGER NOT NULL DEFAULT 1,
  created_by TEXT REFERENCES accounts(id),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE TABLE provider_grants (
  id TEXT PRIMARY KEY,
  provider_id TEXT NOT NULL REFERENCES global_providers(id) ON DELETE CASCADE,
  subject_type TEXT NOT NULL CHECK(subject_type IN ('account','role')),
  subject_id TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  UNIQUE(provider_id, subject_type, subject_id)
);
CREATE TABLE account_quotas (
  account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
  global_daily_token_budget INTEGER,
  storage_bytes INTEGER,
  coding_workspaces INTEGER,
  updated_at_ms INTEGER NOT NULL
);
PRAGMA user_version = 4;
