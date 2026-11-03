ALTER TABLE branches ADD COLUMN parent_branch_id TEXT REFERENCES branches(id) ON DELETE SET NULL;
ALTER TABLE branches ADD COLUMN fork_message_id TEXT REFERENCES messages(id) ON DELETE SET NULL;
CREATE INDEX branches_conversation ON branches(conversation_id,created_at_ms);
PRAGMA user_version=2;
