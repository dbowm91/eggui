-- Library M001: durable assets for files sent in chats and research PDFs.
--
-- Additive only. Existing attachments, messages, runs, events, memory and the
-- portable export format 7 are untouched. Bytes stay in the attachment object
-- store; this table adds display metadata and reference safety.
--
-- Lifecycle rules encoded here:
--   * exactly one Library asset per attachment (`UNIQUE(attachment_id)`);
--   * `attachment_id` is ON DELETE RESTRICT so a saved asset cannot be
--     orphaned by an attachment delete;
--   * source links are ON DELETE SET NULL: deleting a chat, message or run
--     never deletes the asset, it only clears the provenance;
--   * titles are display text with a bounded length, never paths or HTML;
--   * trashed rows keep their attachment reference (and bytes) until purged.
--
-- The two backfills are idempotent. They only insert rows for attachments that
-- already have message references or a completed research-paper event; they
-- never delete or rewrite an attachment.

CREATE TABLE library_assets (
  id TEXT PRIMARY KEY,
  attachment_id TEXT NOT NULL UNIQUE REFERENCES attachments(id) ON DELETE RESTRICT,
  origin TEXT NOT NULL CHECK(origin IN ('uploaded','generated')),
  kind TEXT NOT NULL CHECK(kind IN ('image','pdf','document','spreadsheet','presentation','text','other')),
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
  source_conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  source_message_id TEXT REFERENCES messages(id) ON DELETE SET NULL,
  source_run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  favorite INTEGER NOT NULL DEFAULT 0 CHECK(favorite IN (0,1)),
  saved_at_ms INTEGER NOT NULL,
  deleted_at_ms INTEGER
);
CREATE INDEX library_assets_saved ON library_assets(deleted_at_ms,saved_at_ms DESC);
CREATE INDEX library_assets_kind ON library_assets(deleted_at_ms,kind,saved_at_ms DESC);
CREATE INDEX library_assets_favorite ON library_assets(favorite,deleted_at_ms,saved_at_ms DESC);
CREATE INDEX library_assets_source ON library_assets(source_conversation_id);

INSERT INTO library_assets(id,attachment_id,origin,kind,title,
  source_conversation_id,source_message_id,source_run_id,favorite,saved_at_ms,deleted_at_ms)
SELECT 'lib_'||lower(hex(randomblob(16))), a.id, 'uploaded',
  CASE
    WHEN a.media_type LIKE 'image/%' THEN 'image'
    WHEN a.media_type='application/pdf' THEN 'pdf'
    WHEN a.name LIKE '%.csv' OR a.name LIKE '%.tsv' OR a.name LIKE '%.xlsx' THEN 'spreadsheet'
    WHEN a.name LIKE '%.ppt' OR a.name LIKE '%.pptx' THEN 'presentation'
    WHEN a.name LIKE '%.doc' OR a.name LIKE '%.docx' THEN 'document'
    WHEN a.media_type LIKE 'text/%' THEN 'text'
    ELSE 'other'
  END,
  a.name,
  (SELECT m.conversation_id FROM message_attachments ma
     JOIN messages m ON m.id=ma.message_id
    WHERE ma.attachment_id=a.id ORDER BY m.created_at_ms, m.id LIMIT 1),
  (SELECT ma.message_id FROM message_attachments ma
     JOIN messages m ON m.id=ma.message_id
    WHERE ma.attachment_id=a.id ORDER BY m.created_at_ms, m.id LIMIT 1),
  NULL, 0, a.created_at_ms, NULL
FROM attachments a
WHERE EXISTS (SELECT 1 FROM message_attachments ma WHERE ma.attachment_id=a.id)
  -- A research PDF also receives a message_attachments row on completion, so
  -- the uploaded pass must leave it to the generated pass below; otherwise it
  -- would be saved as an uploaded file with its generated filename instead of
  -- the report title.
  AND NOT EXISTS (SELECT 1 FROM run_events e
    WHERE json_valid(e.event_json)
      AND json_extract(e.event_json,'$.event.type')='completed'
      AND json_extract(e.event_json,'$.event.research_paper.attachment_id')=a.id)
  AND NOT EXISTS (SELECT 1 FROM library_assets la WHERE la.attachment_id=a.id);

INSERT INTO library_assets(id,attachment_id,origin,kind,title,
  source_conversation_id,source_message_id,source_run_id,favorite,saved_at_ms,deleted_at_ms)
SELECT 'lib_'||lower(hex(randomblob(16))), a.id, 'generated', 'pdf',
  substr(CASE
    WHEN json_type(e.event_json,'$.event.research_paper.title')='text'
      AND length(trim(json_extract(e.event_json,'$.event.research_paper.title')))>0
    THEN json_extract(e.event_json,'$.event.research_paper.title')
    ELSE a.name
  END,1,160),
  r.conversation_id, NULL, e.run_id, 0, a.created_at_ms, NULL
FROM run_events e
JOIN runs r ON r.id=e.run_id
JOIN attachments a ON a.id=json_extract(e.event_json,'$.event.research_paper.attachment_id')
WHERE json_valid(e.event_json)
  AND json_extract(e.event_json,'$.event.type')='completed'
  AND json_extract(e.event_json,'$.event.research_paper.attachment_id') IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM library_assets la WHERE la.attachment_id=a.id);

PRAGMA user_version=20;
