-- Control plane schema 9: attachment object metadata.
CREATE TABLE IF NOT EXISTS attachment_objects (
  account_id TEXT NOT NULL,
  sha256 TEXT NOT NULL,
  bytes BIGINT NOT NULL,
  backend TEXT NOT NULL DEFAULT 'local',
  created_at_ms BIGINT NOT NULL DEFAULT 0,
  PRIMARY KEY(account_id, sha256)
);
CREATE INDEX IF NOT EXISTS attachment_objects_backend ON attachment_objects(backend);
UPDATE control_meta SET schema_version = 9;
