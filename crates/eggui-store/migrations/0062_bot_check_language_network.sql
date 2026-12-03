ALTER TABLE bot_checks ADD COLUMN language TEXT NOT NULL DEFAULT 'sh' CHECK(language IN ('sh','python'));
ALTER TABLE bot_checks ADD COLUMN network TEXT NOT NULL DEFAULT 'none' CHECK(network IN ('none','nat'));

PRAGMA user_version=62;
