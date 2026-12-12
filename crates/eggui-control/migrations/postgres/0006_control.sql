-- Control plane schema 6 for Postgres: the baseline one shared database
-- starts from.
--
-- The SQLite migrations 0001-0005 are history, not shape: a Postgres control
-- plane is only ever created at the version this binary supports, because there
-- is no earlier Postgres installation to upgrade and the cutover copies rows
-- into a database that already has the final shape. Keeping the history here
-- would mean shipping five statements that only ever run in a test.
CREATE TABLE control_meta (
  only_row BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (only_row),
  schema_version BIGINT NOT NULL
);
CREATE TABLE roles (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  builtin BOOLEAN NOT NULL DEFAULT FALSE,
  permissions_json TEXT NOT NULL,
  created_at_ms BIGINT NOT NULL,
  updated_at_ms BIGINT NOT NULL
);
CREATE TABLE accounts (
  id TEXT PRIMARY KEY,
  username TEXT NOT NULL UNIQUE,
  display_name TEXT NOT NULL,
  password_hash TEXT NOT NULL,
  state TEXT NOT NULL CHECK(state IN ('active','disabled')),
  must_change_password BOOLEAN NOT NULL DEFAULT FALSE,
  created_at_ms BIGINT NOT NULL,
  updated_at_ms BIGINT NOT NULL,
  last_login_at_ms BIGINT,
  data_root TEXT NOT NULL DEFAULT '',
  disabled_at_ms BIGINT,
  role_id TEXT REFERENCES roles(id),
  content_schema_version BIGINT,
  content_checked_at_ms BIGINT
);
CREATE UNIQUE INDEX accounts_data_root ON accounts(data_root);
CREATE TABLE sessions (
  id TEXT PRIMARY KEY,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  token_hash TEXT NOT NULL UNIQUE,
  created_at_ms BIGINT NOT NULL,
  last_seen_at_ms BIGINT NOT NULL,
  expires_at_ms BIGINT NOT NULL,
  revoked_at_ms BIGINT,
  user_agent TEXT,
  source_addr TEXT
);
CREATE INDEX sessions_account ON sessions(account_id, revoked_at_ms, expires_at_ms);
CREATE TABLE server_settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
CREATE TABLE audit_log (
  id TEXT PRIMARY KEY,
  actor_account_id TEXT,
  action TEXT NOT NULL,
  target TEXT,
  result TEXT NOT NULL,
  detail_json TEXT,
  source_addr TEXT,
  created_at_ms BIGINT NOT NULL
);
CREATE TABLE global_providers (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL,
  base_url TEXT NOT NULL,
  discovery_url TEXT,
  enabled BOOLEAN NOT NULL DEFAULT TRUE,
  created_by TEXT REFERENCES accounts(id),
  created_at_ms BIGINT NOT NULL,
  updated_at_ms BIGINT NOT NULL
);
CREATE TABLE provider_grants (
  id TEXT PRIMARY KEY,
  provider_id TEXT NOT NULL REFERENCES global_providers(id) ON DELETE CASCADE,
  subject_type TEXT NOT NULL CHECK(subject_type IN ('account','role')),
  subject_id TEXT NOT NULL,
  created_at_ms BIGINT NOT NULL,
  UNIQUE(provider_id, subject_type, subject_id)
);
CREATE TABLE account_quotas (
  account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
  global_daily_token_budget BIGINT,
  storage_bytes BIGINT,
  coding_workspaces BIGINT,
  updated_at_ms BIGINT NOT NULL
);
CREATE TABLE account_schedule (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN ('tasks','bots','maintenance','library','memory','coding')),
  next_at_ms BIGINT NOT NULL,
  lease_owner TEXT,
  lease_until_ms BIGINT,
  updated_at_ms BIGINT NOT NULL,
  PRIMARY KEY(account_id, kind)
);
CREATE INDEX account_schedule_due ON account_schedule(kind, next_at_ms, lease_until_ms);
CREATE TABLE session_epoch (
  id INTEGER PRIMARY KEY CHECK(id = 1),
  epoch BIGINT NOT NULL
);
INSERT INTO session_epoch(id, epoch) VALUES (1, 0);
-- A lease is per account *and* node: one row per account would let a live
-- node block a reconnecting client on another node, or keep a dead node's
-- streams counted until expiry. The installation cap is the SUM over the
-- account's rows, so the two-node gate reads one account across both.
CREATE TABLE stream_leases (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  node_id TEXT NOT NULL,
  count INTEGER NOT NULL CHECK(count >= 0),
  expires_at_ms BIGINT NOT NULL,
  PRIMARY KEY(account_id, node_id)
);
CREATE INDEX stream_leases_expiry ON stream_leases(expires_at_ms);
-- The shipped limiter is a token bucket, not a fixed-window counter: the
-- configured requests-per-minute is the refill rate and the burst is the cap,
-- and they are separate settings. The row therefore records the instant the
-- bucket was last refilled, and the level is stored in thousandths of a token
-- so a refill that is a fraction of one token is not lost between nodes.
CREATE TABLE rate_buckets (
  key TEXT PRIMARY KEY,
  refilled_at_ms BIGINT NOT NULL,
  tokens_milli BIGINT NOT NULL CHECK(tokens_milli >= 0),
  updated_at_ms BIGINT NOT NULL
);
INSERT INTO control_meta(schema_version) VALUES (6);
