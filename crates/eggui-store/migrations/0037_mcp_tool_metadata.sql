-- Integration M015: pinned metadata and approval state for owner-added MCP
-- servers. Server definitions and secrets stay in the 0600 `mcp.toml`; this
-- table stores only what was observed and whether the owner approved it.
--
-- Invariants encoded here:
--   * one row per (server_id, tool_name). A tool is advertised only when its
--     row has `approved_at_ms` and no `disabled_at_ms`, and only when the hash
--     still matches the hash the server reports now;
--   * first sight inserts a row with `approved_at_ms` NULL: quarantined, never
--     advertised, never callable;
--   * a changed description or input schema resets `approved_at_ms` to NULL and
--     records `disabled_at_ms`, so a rug pull is visible before the model sees
--     the new text. An unchanged hash keeps the approval untouched;
--   * approving is conditional on the currently observed hash, so an approval
--     read from a stale review screen cannot pin metadata the server no longer
--     serves;
--   * no secret, environment value, header or endpoint is stored here. The
--     table is local approval state, not conversation data: the portable
--     export never reads it and a backup snapshot scrubs it.
CREATE TABLE mcp_tool_metadata (
    server_id TEXT NOT NULL,
    tool_name TEXT NOT NULL,
    metadata_hash TEXT NOT NULL,
    approved_at_ms INTEGER,
    disabled_at_ms INTEGER,
    PRIMARY KEY (server_id, tool_name)
);

PRAGMA user_version=37;
