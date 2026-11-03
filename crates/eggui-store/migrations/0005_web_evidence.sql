CREATE TABLE web_evidence (
    id TEXT NOT NULL,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    title TEXT NOT NULL CHECK(length(title) <= 500),
    url TEXT NOT NULL CHECK(length(url) <= 2048),
    snippet TEXT NOT NULL CHECK(length(snippet) <= 2000),
    trust TEXT NOT NULL CHECK(trust = 'external_untrusted'),
    content_snapshot TEXT,
    snapshot_sha256 TEXT,
    created_at_ms INTEGER NOT NULL,
    fetched_at_ms INTEGER,
    PRIMARY KEY(conversation_id,id)
);
CREATE TABLE run_evidence (
    run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    conversation_id TEXT NOT NULL,
    evidence_id TEXT NOT NULL,
    PRIMARY KEY(run_id,evidence_id),
    FOREIGN KEY(conversation_id,evidence_id) REFERENCES web_evidence(conversation_id,id) ON DELETE CASCADE
);
PRAGMA user_version=5;
