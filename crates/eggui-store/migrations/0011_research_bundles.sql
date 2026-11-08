CREATE TABLE research_bundles (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    question TEXT NOT NULL CHECK(length(CAST(question AS BLOB)) <= 2000),
    aspect TEXT,
    tier TEXT NOT NULL CHECK(tier IN ('standard','thorough')),
    bundle_json TEXT NOT NULL CHECK(length(CAST(bundle_json AS BLOB)) <= 49152),
    created_at_ms INTEGER NOT NULL
);

CREATE INDEX research_bundles_conversation ON research_bundles(conversation_id, created_at_ms);
CREATE INDEX research_bundles_run ON research_bundles(run_id);

PRAGMA user_version=11;
