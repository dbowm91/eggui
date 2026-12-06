CREATE TABLE IF NOT EXISTS pages (
  id TEXT PRIMARY KEY,
  parent_id TEXT REFERENCES pages(id) ON DELETE RESTRICT,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
  body_md TEXT NOT NULL DEFAULT '' CHECK(length(body_md) <= 131072),
  revision INTEGER NOT NULL DEFAULT 1 CHECK(revision >= 1),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  archived_at_ms INTEGER,
  source_conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  source_message_id TEXT REFERENCES messages(id) ON DELETE SET NULL,
  source_run_id TEXT REFERENCES runs(id) ON DELETE SET NULL
);
CREATE INDEX IF NOT EXISTS pages_tree ON pages(archived_at_ms, parent_id, updated_at_ms DESC);
CREATE INDEX IF NOT EXISTS pages_recent ON pages(archived_at_ms, updated_at_ms DESC);

CREATE TABLE IF NOT EXISTS page_revisions (
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  revision INTEGER NOT NULL CHECK(revision >= 1),
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
  body_md TEXT NOT NULL CHECK(length(body_md) <= 131072),
  author_kind TEXT NOT NULL CHECK(author_kind IN ('owner','agent','bot','import')),
  author_id TEXT,
  note TEXT CHECK(note IS NULL OR length(note) <= 500),
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY(page_id, revision)
);

CREATE TABLE IF NOT EXISTS page_assets (
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  attachment_id TEXT NOT NULL REFERENCES attachments(id) ON DELETE RESTRICT,
  position INTEGER NOT NULL DEFAULT 0,
  caption TEXT CHECK(caption IS NULL OR length(caption) <= 200),
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY(page_id, attachment_id)
);
CREATE INDEX IF NOT EXISTS page_assets_attachment ON page_assets(attachment_id);

PRAGMA user_version=64;
