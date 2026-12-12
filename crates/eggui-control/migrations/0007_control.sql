-- Control plane schema 7: the node registry, the account placement table and
-- the move journal. ADR-0045 makes these the shared state that lets several
-- content nodes serve disjoint sets of accounts behind one router.
--
-- A node is a content process that owns accounts. Its generation is monotonic
-- and increments when it restarts, so a stale lease can never win (ADR-0045
-- decision 1). Its capacity is what it currently holds, not what it may hold:
-- the router reads the row to decide whether the node is full.
CREATE TABLE nodes (
  node_id TEXT PRIMARY KEY,
  endpoint TEXT NOT NULL,
  node_role TEXT NOT NULL DEFAULT 'content',
  generation INTEGER NOT NULL DEFAULT 1,
  capacity_runtimes INTEGER NOT NULL DEFAULT 0,
  capacity_streams INTEGER NOT NULL DEFAULT 0,
  open_runtimes INTEGER NOT NULL DEFAULT 0,
  active_streams INTEGER NOT NULL DEFAULT 0,
  state TEXT NOT NULL CHECK(state IN ('ready','draining','unreachable')),
  heartbeat_at_ms INTEGER NOT NULL DEFAULT 0,
  release TEXT NOT NULL DEFAULT ''
);
-- Exactly one owning node per account. The generation increments on every
-- move and the write that changes it is compare-and-swap, so a retry that
-- carries a stale generation is refused instead of placing the account twice.
-- A node is not a foreign key: a node may be removed while the placement rows
-- that named it stay, so an operator can see where the accounts went.
CREATE TABLE account_placement (
  account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
  node_id TEXT NOT NULL,
  generation INTEGER NOT NULL DEFAULT 1,
  state TEXT NOT NULL CHECK(state IN ('ready','moving','unreachable')),
  updated_at_ms INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX account_placement_node ON account_placement(node_id, state);
-- The move journal. One row per account records the move in flight, so a
-- crash mid-move leaves evidence rather than silence, and an operator either
-- completes it or aborts it, never both.
CREATE TABLE account_move (
  account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
  from_node TEXT,
  to_node TEXT,
  state TEXT NOT NULL CHECK(state IN ('moving','verified','aborted','failed')),
  started_at_ms INTEGER,
  verified_at_ms INTEGER
);
PRAGMA user_version = 7;
