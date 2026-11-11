-- Attachments M002: raise the per-object cap to 25 MiB and add the stored kind.
-- `message_attachments.attachment_id` is ON DELETE RESTRICT, so deferring
-- foreign keys alone cannot let the old table be dropped. Back up and restore
-- the reference rows around the rebuild; the migration runs in one transaction.
PRAGMA defer_foreign_keys=ON;
CREATE TABLE message_attachments_backup AS SELECT * FROM message_attachments;
DELETE FROM message_attachments;
CREATE TABLE attachments_new (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 120),
    media_type TEXT NOT NULL CHECK(length(media_type) BETWEEN 1 AND 128),
    byte_length INTEGER NOT NULL CHECK(byte_length BETWEEN 1 AND 26214400),
    sha256 TEXT NOT NULL CHECK(length(sha256) = 64),
    created_at_ms INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('image_png','image_jpeg','image_gif','image_webp','pdf','text','docx','xlsx','pptx','opaque'))
);
INSERT INTO attachments_new(id,name,media_type,byte_length,sha256,created_at_ms,kind)
SELECT id,name,media_type,byte_length,sha256,created_at_ms,
    CASE media_type
        WHEN 'image/png' THEN 'image_png'
        WHEN 'image/jpeg' THEN 'image_jpeg'
        WHEN 'image/gif' THEN 'image_gif'
        WHEN 'image/webp' THEN 'image_webp'
        WHEN 'application/pdf' THEN 'pdf'
        WHEN 'text/plain' THEN 'text'
        ELSE 'opaque'
    END
FROM attachments;
DROP TABLE attachments;
ALTER TABLE attachments_new RENAME TO attachments;
INSERT INTO message_attachments SELECT * FROM message_attachments_backup;
DROP TABLE message_attachments_backup;
CREATE INDEX attachments_created ON attachments(created_at_ms);
PRAGMA user_version=18;
