-- Agents 003: private, bounded excerpts of successful tool results for exact-quote memory writes.
CREATE TABLE run_tool_evidence (
    id TEXT PRIMARY KEY,
    agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    tool_name TEXT NOT NULL CHECK(length(tool_name) BETWEEN 1 AND 120),
    call_id TEXT,
    excerpt TEXT NOT NULL CHECK(length(CAST(excerpt AS BLOB)) BETWEEN 1 AND 4096),
    created_at_ms INTEGER NOT NULL,
    expires_at_ms INTEGER NOT NULL,
    UNIQUE(run_id, call_id)
);
CREATE INDEX run_tool_evidence_agent_run_created ON run_tool_evidence(agent_id,run_id,created_at_ms);
CREATE INDEX run_tool_evidence_expiry ON run_tool_evidence(expires_at_ms);
PRAGMA user_version=51;
