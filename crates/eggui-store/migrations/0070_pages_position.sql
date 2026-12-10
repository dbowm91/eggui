ALTER TABLE pages ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
UPDATE pages SET position = (
  SELECT COUNT(*) FROM pages AS sibling
  WHERE COALESCE(sibling.parent_id,'') = COALESCE(pages.parent_id,'')
    AND (sibling.created_at_ms < pages.created_at_ms
      OR (sibling.created_at_ms = pages.created_at_ms AND sibling.id > pages.id))
);
PRAGMA user_version=70;
