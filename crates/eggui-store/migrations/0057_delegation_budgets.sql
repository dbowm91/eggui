-- A009: delegation budgets expressed as a share of what the parent has.
--
-- Invariants encoded here:
--   * a historical agent or item keeps a null percent and its absolute budget,
--     so nothing changes for a row written before this migration;
--   * a percent is stored beside the absolute it resolved to, never instead of
--     it, so a later spend never retroactively shrinks a committed budget;
--   * a refused delegation leaves no agent row at all, and the lifecycle table's
--     `action` vocabulary has no refusal member and a required agent id, so the
--     request is recorded in its own table keyed by the parent that refused it.
ALTER TABLE agents ADD COLUMN budget_percent INTEGER
  CHECK(budget_percent IS NULL OR (budget_percent BETWEEN 1 AND 100));
ALTER TABLE task_items ADD COLUMN budget_percent INTEGER
  CHECK(budget_percent IS NULL OR (budget_percent BETWEEN 1 AND 100));
CREATE TABLE agent_delegation_events (
    id TEXT PRIMARY KEY,
    parent_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    requested_kind TEXT NOT NULL,
    requested_title TEXT NOT NULL,
    budget_percent INTEGER,
    resolved_budget INTEGER,
    reason_code TEXT NOT NULL,
    detail TEXT,
    created_at_ms INTEGER NOT NULL
);
CREATE INDEX agent_delegation_events_parent
  ON agent_delegation_events(parent_agent_id, created_at_ms);
PRAGMA user_version=57;
