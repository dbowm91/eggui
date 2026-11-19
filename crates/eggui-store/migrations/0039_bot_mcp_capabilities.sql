-- Bots M005 (MCP scope): owner-granted, per-bot/per-tool MCP invocation.
-- The ordinary-chat consent switch is deliberately not consulted here.
CREATE TABLE bot_capability_settings (
  bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
  capabilities_paused INTEGER NOT NULL DEFAULT 0 CHECK (capabilities_paused IN (0,1))
);

INSERT INTO bot_capability_settings(bot_id, capabilities_paused)
SELECT id, 0 FROM bots;

CREATE TRIGGER bots_capability_settings_insert
AFTER INSERT ON bots
BEGIN
  INSERT INTO bot_capability_settings(bot_id, capabilities_paused)
  VALUES (NEW.id, 0);
END;

CREATE TABLE bot_mcp_tool_grants (
  id TEXT PRIMARY KEY,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  server_id TEXT NOT NULL,
  tool_name TEXT NOT NULL,
  metadata_hash TEXT NOT NULL CHECK (length(metadata_hash) = 64),
  granted_at_ms INTEGER NOT NULL,
  revoked_at_ms INTEGER,
  UNIQUE (bot_id, server_id, tool_name, metadata_hash)
);
CREATE INDEX bot_mcp_tool_grants_active
  ON bot_mcp_tool_grants(bot_id, server_id, tool_name, metadata_hash, revoked_at_ms);

CREATE TABLE bot_mcp_approvals (
  id TEXT PRIMARY KEY,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  server_id TEXT NOT NULL,
  tool_name TEXT NOT NULL,
  metadata_hash TEXT NOT NULL CHECK (length(metadata_hash) = 64),
  arguments_json TEXT,
  arguments_hash TEXT NOT NULL CHECK (length(arguments_hash) = 64),
  requesting_run_id TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'pending'
    CHECK (status IN ('pending','consumed','denied','expired','revoked')),
  created_at_ms INTEGER NOT NULL,
  expires_at_ms INTEGER NOT NULL,
  resolved_at_ms INTEGER,
  consumed_at_ms INTEGER,
  CHECK ((status = 'pending' AND arguments_json IS NOT NULL) OR
         (status <> 'pending' AND arguments_json IS NULL))
);
CREATE INDEX bot_mcp_approvals_pending
  ON bot_mcp_approvals(bot_id, status, created_at_ms);

-- Append-only by application contract. Arguments are never copied into audit.
CREATE TABLE bot_mcp_audit (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  bot_id TEXT NOT NULL,
  capability TEXT NOT NULL CHECK (capability = 'mcp.invoke'),
  server_id TEXT,
  tool_name TEXT NOT NULL,
  arguments_hash TEXT,
  run_id TEXT,
  approval_id TEXT,
  decision TEXT NOT NULL CHECK (decision IN ('allowed','denied','expired','revoked')),
  reason TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX bot_mcp_audit_recent ON bot_mcp_audit(bot_id, id DESC);
CREATE TRIGGER bot_mcp_audit_no_update BEFORE UPDATE ON bot_mcp_audit
BEGIN SELECT RAISE(ABORT, 'bot MCP audit is append-only'); END;
CREATE TRIGGER bot_mcp_audit_no_delete BEFORE DELETE ON bot_mcp_audit
BEGIN SELECT RAISE(ABORT, 'bot MCP audit is append-only'); END;

PRAGMA user_version=39;
