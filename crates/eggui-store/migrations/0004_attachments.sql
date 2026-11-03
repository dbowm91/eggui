CREATE TABLE attachments (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 120),
    media_type TEXT NOT NULL CHECK(length(media_type) BETWEEN 1 AND 128),
    byte_length INTEGER NOT NULL CHECK(byte_length BETWEEN 1 AND 786432),
    sha256 TEXT NOT NULL CHECK(length(sha256) = 64),
    created_at_ms INTEGER NOT NULL
);
CREATE TABLE message_attachments (
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    attachment_id TEXT NOT NULL REFERENCES attachments(id) ON DELETE RESTRICT,
    PRIMARY KEY(message_id, attachment_id)
);
PRAGMA user_version=4;
