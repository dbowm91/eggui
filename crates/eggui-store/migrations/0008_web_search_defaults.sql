CREATE TABLE app_settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

INSERT INTO app_settings(key, value) VALUES ('web_search_enabled', '1');

UPDATE conversations SET model_web_search=1;

PRAGMA user_version=8;
