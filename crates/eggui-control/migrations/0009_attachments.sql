-- Control plane schema 9: attachment object metadata.
CREATE TABLE attachment_objects (
  account_id TEXT NOT NULL,
  sha256 TEXT NOT NULL,
  bytes INTEGER NOT NULL,
  backend TEXT NOT NULL DEFAULT 'local',
  created_at_ms INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(account_id, sha256)
);
CREATE INDEX attachment_objects_backend ON attachment_objects(backend);
PRAGMA user_version = 9;
