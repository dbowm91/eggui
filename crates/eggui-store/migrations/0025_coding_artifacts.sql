-- Coding M004: validated coding artifacts.
--
-- Additive over schema 24. One row records a deliverable the Coding M003
-- `build_software` tool produced and Coding M004 validated, captured and saved
-- to the Library. The bytes live in the attachment store; this row is metadata
-- plus the references that keep the attachment, the Library asset and the
-- workspace discoverable from a chat card.
--
-- Lifecycle rules encoded here:
--   * Every reference is nullable and ON DELETE SET NULL. Deleting a
--     conversation, a run, a workspace tombstone, an attachment or a Library
--     row never deletes the artifact metadata and never raises a foreign key
--     error; the card degrades instead of breaking the message.
--   * `workspace_id` is not required: capture can happen for a workspace whose
--     row was removed, and a deleted workspace sets it to NULL.
--   * The partial unique index is the idempotency guard: the same bytes at the
--     same path in the same workspace are captured once while the row is live.
--     A soft-deleted row does not block a later capture of the same tuple.
--   * `relative_path` is workspace-relative and never returned by the API. It
--     is stored so the preview origin can bound a grant to the artifact's
--     parent directory.
--   * `kind` is the captured display kind; `entrypoint` marks at most one HTML
--     deliverable per capture. Both are validated by the server before insert.
--   * No row is inserted or rewritten by this migration.

CREATE TABLE coding_artifacts (
  id TEXT PRIMARY KEY,
  workspace_id TEXT REFERENCES coding_workspaces(id) ON DELETE SET NULL,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  library_asset_id TEXT REFERENCES library_assets(id) ON DELETE SET NULL,
  attachment_id TEXT REFERENCES attachments(id) ON DELETE SET NULL,
  relative_path TEXT NOT NULL,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
  kind TEXT NOT NULL CHECK(kind IN ('html','image','pdf','file','archive')),
  entrypoint INTEGER NOT NULL DEFAULT 0 CHECK(entrypoint IN (0,1)),
  bytes INTEGER NOT NULL CHECK(bytes >= 0),
  sha256 TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  deleted_at_ms INTEGER
);
CREATE UNIQUE INDEX coding_artifacts_capture
  ON coding_artifacts(workspace_id, relative_path, sha256)
  WHERE deleted_at_ms IS NULL;
CREATE INDEX coding_artifacts_message
  ON coding_artifacts(conversation_id, created_at_ms DESC);
CREATE INDEX coding_artifacts_live
  ON coding_artifacts(deleted_at_ms, created_at_ms DESC);
PRAGMA user_version=25;
