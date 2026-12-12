-- Control plane schema 7 for Postgres: the node registry, the account
-- placement table and the move journal ADR-0045 needs.
--
-- This is an increment, not a baseline. The Postgres baseline (0006) creates
-- the shared shape, and every later schema is applied as a delta so an
-- existing plane upgrades in place instead of being cut over again.
CREATE TABLE IF NOT EXISTS nodes (
  node_id TEXT PRIMARY KEY,
  endpoint TEXT NOT NULL,
  node_role TEXT NOT NULL DEFAULT 'content',
  generation BIGINT NOT NULL DEFAULT 1,
  capacity_runtimes BIGINT NOT NULL DEFAULT 0,
  capacity_streams BIGINT NOT NULL DEFAULT 0,
  open_runtimes BIGINT NOT NULL DEFAULT 0,
  active_streams BIGINT NOT NULL DEFAULT 0,
  state TEXT NOT NULL CHECK(state IN ('ready','draining','unreachable')),
  heartbeat_at_ms BIGINT NOT NULL DEFAULT 0,
  release TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS account_placement (
  account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
  node_id TEXT NOT NULL,
  generation BIGINT NOT NULL DEFAULT 1,
  state TEXT NOT NULL CHECK(state IN ('ready','moving','unreachable')),
  updated_at_ms BIGINT NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS account_placement_node ON account_placement(node_id, state);
CREATE TABLE IF NOT EXISTS account_move (
  account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
  from_node TEXT,
  to_node TEXT,
  state TEXT NOT NULL CHECK(state IN ('moving','verified','aborted','failed')),
  started_at_ms BIGINT,
  verified_at_ms BIGINT
);
UPDATE control_meta SET schema_version = 7;
