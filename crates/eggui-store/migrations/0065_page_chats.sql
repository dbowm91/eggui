ALTER TABLE conversations ADD COLUMN page_id TEXT REFERENCES pages(id) ON DELETE SET NULL;
CREATE INDEX IF NOT EXISTS conversations_page ON conversations(page_id);
ALTER TABLE page_revisions ADD COLUMN source_run_id TEXT REFERENCES runs(id) ON DELETE SET NULL;
ALTER TABLE runs ADD COLUMN page_context_snapshot TEXT;
PRAGMA user_version=65;
