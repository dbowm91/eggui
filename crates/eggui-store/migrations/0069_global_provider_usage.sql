-- H004: persist one accounting claim for each global-provider request.
-- A claim remains pending until durable provider usage is appended; pending or
-- incomplete claims make the daily total unavailable rather than undercounting.
CREATE TABLE IF NOT EXISTS global_provider_usage_claims (
    id TEXT PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    started_at_ms INTEGER NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'reported', 'unknown'))
);

CREATE INDEX IF NOT EXISTS global_provider_usage_claims_day
    ON global_provider_usage_claims(started_at_ms, status);

CREATE TABLE IF NOT EXISTS global_provider_usage_events (
    run_id TEXT NOT NULL,
    sequence INTEGER NOT NULL CHECK (sequence > 0),
    claim_id TEXT NOT NULL REFERENCES global_provider_usage_claims(id),
    input_tokens INTEGER CHECK (input_tokens IS NULL OR input_tokens >= 0),
    output_tokens INTEGER CHECK (output_tokens IS NULL OR output_tokens >= 0),
    PRIMARY KEY (run_id, sequence)
);

CREATE INDEX IF NOT EXISTS global_provider_usage_events_claim
    ON global_provider_usage_events(claim_id);

PRAGMA user_version=69;
