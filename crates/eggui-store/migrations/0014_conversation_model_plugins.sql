-- Tier 3 MCP Apps plugin tools are opt-in per conversation and default off so
-- an existing chat never advertises a third-party tool after an upgrade.
ALTER TABLE conversations
    ADD COLUMN model_plugins INTEGER NOT NULL DEFAULT 0 CHECK(model_plugins IN (0,1));

PRAGMA user_version=14;
