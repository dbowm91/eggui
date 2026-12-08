-- Control plane schema 3: named roles and metadata-only audit.
CREATE TABLE roles (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  builtin INTEGER NOT NULL DEFAULT 0,
  permissions_json TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE TABLE audit_log (
  id TEXT PRIMARY KEY,
  actor_account_id TEXT,
  action TEXT NOT NULL,
  target TEXT,
  result TEXT NOT NULL,
  detail_json TEXT,
  source_addr TEXT,
  created_at_ms INTEGER NOT NULL
);
INSERT INTO roles(id, name, builtin, permissions_json, created_at_ms, updated_at_ms) VALUES
  ('admin','admin',1,'["server.read","server.manage","accounts.read","accounts.write","roles.read","roles.write","sessions.read","sessions.revoke","audit.read","providers.global.read","providers.global.write","providers.global.use","chat.use","memory.use","bots.use","agents.use","coding.use","space.use","library.use","schedules.use","mcp.use","tools.configure"]',0,0),
  ('user','user',1,'["chat.use","memory.use","bots.use","agents.use","coding.use","space.use","library.use","schedules.use","mcp.use","tools.configure"]',0,0);
ALTER TABLE accounts ADD COLUMN role_id TEXT REFERENCES roles(id);
UPDATE accounts SET role_id = role;
CREATE TABLE accounts_v3 (
  id TEXT PRIMARY KEY,
  username TEXT NOT NULL UNIQUE,
  display_name TEXT NOT NULL,
  password_hash TEXT NOT NULL,
  state TEXT NOT NULL CHECK(state IN ('active','disabled')),
  must_change_password INTEGER NOT NULL DEFAULT 0,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  last_login_at_ms INTEGER,
  data_root TEXT NOT NULL DEFAULT '',
  disabled_at_ms INTEGER,
  role_id TEXT REFERENCES roles(id)
);
INSERT INTO accounts_v3(id, username, display_name, password_hash, state, must_change_password, created_at_ms, updated_at_ms, last_login_at_ms, data_root, disabled_at_ms, role_id)
  SELECT id, username, display_name, password_hash, state, must_change_password, created_at_ms, updated_at_ms, last_login_at_ms, data_root, disabled_at_ms, role_id FROM accounts;
DROP TABLE accounts;
ALTER TABLE accounts_v3 RENAME TO accounts;
CREATE UNIQUE INDEX accounts_data_root ON accounts(data_root);
CREATE INDEX IF NOT EXISTS sessions_account ON sessions(account_id, revoked_at_ms, expires_at_ms);
PRAGMA user_version = 3;
