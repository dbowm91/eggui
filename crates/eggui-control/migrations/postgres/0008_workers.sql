-- Control plane schema 8: durable background work and account leases.
CREATE TABLE IF NOT EXISTS work_items (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL,
  account_id TEXT NOT NULL,
  node_id TEXT NOT NULL,
  due_at_ms BIGINT NOT NULL,
  state TEXT NOT NULL CHECK(state IN ('queued','leased','done','failed','cancelled')),
  attempts BIGINT NOT NULL DEFAULT 0,
  lease_owner TEXT,
  lease_until_ms BIGINT,
  payload_json TEXT,
  last_error TEXT,
  updated_at_ms BIGINT NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS work_items_node_state_due ON work_items(node_id, state, due_at_ms);
CREATE TABLE IF NOT EXISTS account_lease (
  account_id TEXT PRIMARY KEY,
  owner TEXT NOT NULL,
  until_ms BIGINT NOT NULL
);
UPDATE control_meta SET schema_version = 8;
