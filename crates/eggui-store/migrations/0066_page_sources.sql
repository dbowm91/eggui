CREATE TABLE IF NOT EXISTS page_sources (
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN ('library_asset','mcp_tool','url')),
  ref TEXT NOT NULL CHECK(length(ref) BETWEEN 1 AND 2048),
  label TEXT CHECK(label IS NULL OR length(label) <= 160),
  added_at_ms INTEGER NOT NULL,
  PRIMARY KEY(page_id, kind, ref)
);

CREATE TABLE IF NOT EXISTS page_proposals (
  id TEXT PRIMARY KEY,
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  base_revision INTEGER NOT NULL CHECK(base_revision >= 1),
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
  body_md TEXT NOT NULL CHECK(length(body_md) <= 131072),
  rationale TEXT CHECK(rationale IS NULL OR length(rationale) <= 2048),
  created_by_run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  status TEXT NOT NULL CHECK(status IN ('pending','applied','rejected','superseded')),
  created_at_ms INTEGER NOT NULL,
  decided_at_ms INTEGER
);
CREATE INDEX IF NOT EXISTS page_proposals_pending ON page_proposals(page_id, status, created_at_ms DESC);

ALTER TABLE pages ADD COLUMN auto_apply INTEGER NOT NULL DEFAULT 0 CHECK(auto_apply IN (0,1));
ALTER TABLE pages ADD COLUMN last_refresh_at_ms INTEGER;
ALTER TABLE scheduled_tasks ADD COLUMN page_id TEXT REFERENCES pages(id) ON DELETE SET NULL;

PRAGMA user_version=66;
