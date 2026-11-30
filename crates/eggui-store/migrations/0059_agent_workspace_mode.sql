-- A011: a delegated agent gets its own tree unless the parent says otherwise.
--
-- Invariants encoded here:
--   * every historical row reads `share`, which is what the copied root
--     workspace id and the `agents_inherit_root_workspace` trigger already
--     meant, so no existing agent is rebound by migrating;
--   * the mode is declared on the agent, while the binding stays
--     `agents.workspace_id`, so an override is a rebind and never a second row.
ALTER TABLE agents ADD COLUMN workspace_mode TEXT NOT NULL DEFAULT 'share'
  CHECK(workspace_mode IN ('own','share','none'));
PRAGMA user_version=59;
