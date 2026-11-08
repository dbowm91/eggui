CREATE TABLE message_widget_snapshots (
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    widget_id TEXT NOT NULL,
    spec_sha256 TEXT NOT NULL CHECK(length(spec_sha256) = 64),
    columns_json TEXT NOT NULL,
    rows_json TEXT NOT NULL,
    row_count INTEGER NOT NULL,
    truncated INTEGER NOT NULL,
    computed_at_ms INTEGER NOT NULL,
    PRIMARY KEY(message_id, widget_id)
);

PRAGMA user_version=13;
