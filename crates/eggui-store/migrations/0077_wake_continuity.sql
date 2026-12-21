-- Agents 004: bounded retries, durable owner questions, and immutable compaction spans.
ALTER TABLE bot_wakes ADD COLUMN retry_of TEXT REFERENCES bot_wakes(id) ON DELETE SET NULL;
ALTER TABLE bot_wakes ADD COLUMN attempt INTEGER NOT NULL DEFAULT 0 CHECK(attempt BETWEEN 0 AND 4);
CREATE INDEX bot_wakes_bot_created_fairness ON bot_wakes(bot_id,created_at_ms);
INSERT OR IGNORE INTO app_settings(key,value) VALUES('bot_wake_concurrency','2');

CREATE TABLE bot_questions (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
    run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
    wake_id TEXT REFERENCES bot_wakes(id) ON DELETE SET NULL,
    questions_json TEXT NOT NULL CHECK(length(CAST(questions_json AS BLOB)) BETWEEN 1 AND 16384),
    answers_json TEXT CHECK(answers_json IS NULL OR length(CAST(answers_json AS BLOB)) <= 16384),
    status TEXT NOT NULL CHECK(status IN ('pending','answered','expired','cancelled')),
    created_at_ms INTEGER NOT NULL,
    expires_at_ms INTEGER NOT NULL,
    answered_at_ms INTEGER
);
CREATE INDEX bot_questions_bot_status_created ON bot_questions(bot_id,status,created_at_ms);
CREATE INDEX bot_questions_conversation_status ON bot_questions(conversation_id,status);
CREATE UNIQUE INDEX bot_questions_one_pending_per_bot ON bot_questions(bot_id) WHERE status='pending';

CREATE TABLE memory_compaction_spans (
    id TEXT PRIMARY KEY,
    agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    conversation_id TEXT NOT NULL,
    branch_id TEXT NOT NULL,
    through_message_id TEXT NOT NULL,
    message_count INTEGER NOT NULL CHECK(message_count > 0),
    summary_node_id TEXT,
    extraction_job_id TEXT,
    extraction_state TEXT NOT NULL CHECK(extraction_state IN ('queued','done','failed','unextractable')),
    created_at_ms INTEGER NOT NULL,
    UNIQUE(agent_id,conversation_id,branch_id,through_message_id)
);
CREATE INDEX memory_compaction_spans_agent_created ON memory_compaction_spans(agent_id,created_at_ms);
PRAGMA user_version=77;
