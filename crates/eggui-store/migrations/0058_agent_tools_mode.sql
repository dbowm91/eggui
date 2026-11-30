-- A010: a delegated agent inherits its parent tool set unless told otherwise.
--
-- Invariants encoded here:
--   * every historical row reads `restricted`, which is exactly what the
--     delegation subset check produced, so no live child gains a tool by
--     migrating;
--   * an explicit `tools` list still means restrict in either mode, so the
--     column never overrides a parent that named the set.
ALTER TABLE agents ADD COLUMN tools_mode TEXT NOT NULL DEFAULT 'restricted'
  CHECK(tools_mode IN ('inherit','restricted'));
PRAGMA user_version=58;
