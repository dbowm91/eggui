CREATE TABLE conversations (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    selected_branch_id TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1)),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK(pinned IN (0,1)),
    FOREIGN KEY(selected_branch_id,id) REFERENCES branches(id,conversation_id) DEFERRABLE INITIALLY DEFERRED
);
CREATE TABLE branches (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    tip_message_id TEXT,
    created_at_ms INTEGER NOT NULL,
    UNIQUE(id, conversation_id),
    FOREIGN KEY(tip_message_id,conversation_id) REFERENCES messages(id,conversation_id) DEFERRABLE INITIALLY DEFERRED
);
CREATE TABLE messages (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    branch_id TEXT NOT NULL,
    parent_id TEXT,
    role TEXT NOT NULL CHECK(role IN ('user','assistant','system')),
    content_json TEXT NOT NULL CHECK(length(content_json) <= 16777216),
    created_at_ms INTEGER NOT NULL,
    UNIQUE(id, conversation_id),
    FOREIGN KEY(branch_id, conversation_id) REFERENCES branches(id, conversation_id),
    FOREIGN KEY(parent_id, conversation_id) REFERENCES messages(id, conversation_id)
);
CREATE INDEX messages_branch_parent ON messages(branch_id,parent_id);
CREATE TABLE runs (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    branch_id TEXT NOT NULL,
    parent_message_id TEXT,
    model_connection_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('queued','streaming','completed','cancelled','failed','interrupted')),
    last_sequence INTEGER NOT NULL DEFAULT 0 CHECK(last_sequence >= 0),
    partial_text TEXT NOT NULL DEFAULT '',
    partial_reasoning TEXT NOT NULL DEFAULT '',
    checkpoint_sequence INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    FOREIGN KEY(branch_id, conversation_id) REFERENCES branches(id, conversation_id),
    FOREIGN KEY(parent_message_id, conversation_id) REFERENCES messages(id, conversation_id)
);
CREATE INDEX runs_conversation_status ON runs(conversation_id,status);
CREATE TABLE run_events (
    run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    sequence INTEGER NOT NULL CHECK(sequence > 0),
    version INTEGER NOT NULL CHECK(version = 1),
    event_json TEXT NOT NULL,
    terminal INTEGER NOT NULL CHECK(terminal IN (0,1)),
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY(run_id,sequence)
);
CREATE UNIQUE INDEX one_terminal_event_per_run ON run_events(run_id) WHERE terminal = 1;
CREATE INDEX run_events_replay ON run_events(run_id,sequence);
PRAGMA user_version=1;
