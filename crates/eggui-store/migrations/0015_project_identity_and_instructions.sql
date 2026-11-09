-- Project identity (pin, icon key, color key) and project instructions are
-- additive: existing projects receive neutral defaults and no instructions,
-- and existing runs keep a null project snapshot.
ALTER TABLE folders ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0 CHECK(pinned IN (0,1));
ALTER TABLE folders ADD COLUMN icon TEXT NOT NULL DEFAULT 'folder'
    CHECK(length(CAST(icon AS BLOB)) BETWEEN 1 AND 32);
ALTER TABLE folders ADD COLUMN color TEXT NOT NULL DEFAULT 'slate'
    CHECK(length(CAST(color AS BLOB)) BETWEEN 1 AND 32);
ALTER TABLE folders ADD COLUMN instructions TEXT
    CHECK(instructions IS NULL OR length(CAST(instructions AS BLOB)) <= 8000);
ALTER TABLE runs ADD COLUMN project_instructions_snapshot TEXT
    CHECK(project_instructions_snapshot IS NULL
          OR length(CAST(project_instructions_snapshot AS BLOB)) <= 8000);
PRAGMA user_version=15;
