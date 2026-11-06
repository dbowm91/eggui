ALTER TABLE conversations ADD COLUMN instructions TEXT;
ALTER TABLE conversations ADD COLUMN model_web_search INTEGER NOT NULL DEFAULT 0 CHECK(model_web_search IN (0,1));
PRAGMA user_version=6;
