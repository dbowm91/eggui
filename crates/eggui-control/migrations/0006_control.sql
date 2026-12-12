-- Control plane schema 6: the shared session epoch, SSE stream leases and
-- rate-limit buckets H011 makes installation-wide.
--
-- Each row is state two nodes must agree on rather than state one process may
-- cache: an epoch that makes revocation observable everywhere, a lease that
-- bounds a stream by the installation's cap instead of the node's, and a bucket
-- that enforces the configured rate once rather than once per node.
CREATE TABLE session_epoch (
  id INTEGER PRIMARY KEY CHECK(id = 1),
  epoch INTEGER NOT NULL
);
INSERT INTO session_epoch(id, epoch) VALUES (1, 0);
CREATE TABLE stream_leases (
  account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
  node_id TEXT NOT NULL,
  count INTEGER NOT NULL CHECK(count >= 0),
  expires_at_ms INTEGER NOT NULL
);
CREATE TABLE rate_buckets (
  key TEXT PRIMARY KEY,
  window_start_ms INTEGER NOT NULL,
  tokens INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
PRAGMA user_version = 6;
