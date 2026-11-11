-- Attachments M003: derived document text, page-anchored chunks and a lexical
-- index. Additive over schema 20.
--
-- These tables hold derived data. They are never the authority for an
-- attachment: the object store plus the `attachments` row remain canonical.
-- Everything here is rebuildable from the original bytes by a new extractor
-- version, is excluded from portable export, and cascades when the attachment
-- is deleted.
--
-- `page_anchors` records whether the chunk page numbers are real PDF page
-- numbers. It is false for the non-paginated fallback, and page columns stay
-- NULL in that case; a page number is never inferred from a form feed.
--
-- The FTS table is standalone rather than contentless so a heading and body
-- are weighted separately by `bm25`. Rows are inserted explicitly with
-- CJK-normalized text; the delete trigger keeps the index in step with chunk
-- deletes, including cascade deletes from `attachments`.

CREATE TABLE attachment_documents (
  attachment_id TEXT PRIMARY KEY REFERENCES attachments(id) ON DELETE CASCADE,
  extractor_version INTEGER NOT NULL CHECK(extractor_version >= 1),
  state TEXT NOT NULL CHECK(state IN ('ready','text_unavailable','failed','unsupported')),
  page_count INTEGER NOT NULL DEFAULT 0 CHECK(page_count >= 0),
  char_count INTEGER NOT NULL DEFAULT 0 CHECK(char_count >= 0),
  chunk_count INTEGER NOT NULL DEFAULT 0 CHECK(chunk_count >= 0),
  truncated INTEGER NOT NULL DEFAULT 0 CHECK(truncated IN (0,1)),
  page_anchors INTEGER NOT NULL DEFAULT 0 CHECK(page_anchors IN (0,1)),
  text TEXT NOT NULL DEFAULT '',
  error_code TEXT CHECK(error_code IS NULL OR length(error_code) <= 64),
  extracted_at_ms INTEGER NOT NULL
);

CREATE TABLE attachment_chunks (
  id TEXT PRIMARY KEY,
  attachment_id TEXT NOT NULL REFERENCES attachments(id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
  page_start INTEGER CHECK(page_start IS NULL OR page_start >= 1),
  page_end INTEGER CHECK(page_end IS NULL OR page_end >= 1),
  heading TEXT,
  text TEXT NOT NULL,
  char_count INTEGER NOT NULL CHECK(char_count >= 0),
  UNIQUE(attachment_id, ordinal),
  CHECK(page_start IS NULL OR page_end IS NULL OR page_end >= page_start)
);
CREATE INDEX attachment_chunks_attachment ON attachment_chunks(attachment_id, ordinal);
CREATE INDEX attachment_chunks_page ON attachment_chunks(attachment_id, page_start, page_end);

CREATE VIRTUAL TABLE attachment_chunks_fts USING fts5(
  chunk_id UNINDEXED,
  attachment_id UNINDEXED,
  heading,
  text,
  tokenize='unicode61'
);

CREATE TRIGGER attachment_chunks_fts_delete AFTER DELETE ON attachment_chunks BEGIN
  DELETE FROM attachment_chunks_fts WHERE chunk_id = old.id;
END;

PRAGMA user_version=21;
