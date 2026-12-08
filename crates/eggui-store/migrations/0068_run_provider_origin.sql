-- H004: retain each run's provider source and provider identity.
ALTER TABLE runs ADD COLUMN provider_origin TEXT NOT NULL DEFAULT 'own';
ALTER TABLE runs ADD COLUMN provider_id TEXT;
UPDATE runs SET provider_id = model_connection_id;

PRAGMA user_version=68;
