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
-- A lease is per account *and* node: one row per account would let a live
-- node block a reconnecting client on another node, or keep a dead node's
-- streams counted until expiry. The installation cap is the SUM over the
-- account's rows, so the two-node gate reads one account across both.
CREATE TABLE stream_leases (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  node_id TEXT NOT NULL,
  count INTEGER NOT NULL CHECK(count >= 0),
  expires_at_ms INTEGER NOT NULL,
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
  refilled_at_ms INTEGER NOT NULL,
  tokens_milli INTEGER NOT NULL CHECK(tokens_milli >= 0),
  updated_at_ms INTEGER NOT NULL
);
PRAGMA user_version = 6;
