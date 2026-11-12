-- Coding M002: local workspaces.
--
-- Additive over schema 22. A workspace is an opaque host directory plus a
-- persistent home image that the M001 `eggui-vm` helper boots as one Linux VM.
-- The owner never supplies a path, so `root_path` and `home_path` are server
-- allocated and never leave the server in a response.
--
-- Lifecycle rules encoded here:
--   * `conversation_id` is nullable and ON DELETE SET NULL so deleting a chat
--     keeps the workspace row (and its files) until the owner deletes it.
--   * A conversation owns at most one live workspace (partial unique index).
--     A tombstone does not block a replacement.
--   * `state` is one of the documented transitions; the store refuses an
--     invalid move rather than leaving an unreachable row.
--   * `deleted_at_ms` is the tombstone marker. Rows stay for 30 days so the
--     manager can show what happened, then the maintenance purge removes them.
--   * No row is inserted by this migration.

CREATE TABLE coding_workspaces (
  id TEXT PRIMARY KEY,
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
  backend TEXT NOT NULL CHECK(backend IN ('eggui_vm')),
  state TEXT NOT NULL CHECK(state IN ('creating','stopped','running','error','deleting','deleted')),
  root_path TEXT NOT NULL,
  home_path TEXT NOT NULL,
  runtime_version TEXT,
  bytes_used INTEGER NOT NULL DEFAULT 0 CHECK(bytes_used >= 0),
  bytes_measured_at_ms INTEGER,
  created_at_ms INTEGER NOT NULL,
  last_used_at_ms INTEGER NOT NULL,
  deleted_at_ms INTEGER,
  last_error TEXT
);
CREATE INDEX coding_workspaces_live
  ON coding_workspaces(deleted_at_ms, last_used_at_ms DESC);
CREATE UNIQUE INDEX coding_workspaces_conversation
  ON coding_workspaces(conversation_id)
  WHERE conversation_id IS NOT NULL AND deleted_at_ms IS NULL;
PRAGMA user_version=23;
