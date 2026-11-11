-- Memory M008: retrospective consolidation and summary drift control.
--
-- Additive only. No canonical column is dropped or renamed and no existing
-- row is rewritten. Historical superseded rows keep a null `superseded_reason`
-- because the historical cause is unknown; they render as
-- "Replaced (reason not recorded)". New rows carry exactly one of the two
-- reasons this line can produce:
--
--   * `contradicted` - the extraction path replaced a row it was told to
--     replace (or that measured as a paraphrase inside the M006 band);
--   * `duplicate`    - the maintenance worker archived a retrospective
--     near-duplicate group.
--
-- Summaries gain one step of history. `previous_summary` holds the text that
-- the most recent accepted replacement overwrote, `previous_updated_at_ms`
-- holds that text's timestamp, and `rejected_updates` counts drift-guarded
-- replacements that were refused. A refused replacement leaves every other
-- summary column untouched.
--
-- `memories_maintenance` bounds the consolidation scan by scope, folder,
-- status and recency; it is an ordinary index and changes no query plan that
-- already existed.

CREATE TABLE memory_maintenance_jobs (
    id TEXT PRIMARY KEY,
    scope TEXT NOT NULL CHECK(scope IN ('global','project')),
    folder_id TEXT REFERENCES folders(id) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK(state IN ('queued','running','done','failed','cancelled')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts >= 0),
    next_attempt_at_ms INTEGER NOT NULL,
    last_error TEXT CHECK(last_error IS NULL OR length(CAST(last_error AS BLOB)) <= 500),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    CHECK ((scope = 'global' AND folder_id IS NULL) OR (scope = 'project' AND folder_id IS NOT NULL))
);

-- At most one live job per scope and folder. Coalescing is enforced by the
-- database, not by a read-then-write check in the store.
CREATE UNIQUE INDEX memory_maintenance_jobs_live
    ON memory_maintenance_jobs(scope, coalesce(folder_id,''))
    WHERE state IN ('queued','running');

CREATE INDEX memory_maintenance_jobs_due
    ON memory_maintenance_jobs(state, next_attempt_at_ms);

ALTER TABLE memories ADD COLUMN superseded_reason TEXT
    CHECK(superseded_reason IS NULL OR superseded_reason IN ('contradicted','duplicate'));

ALTER TABLE conversation_summaries ADD COLUMN previous_summary TEXT;
ALTER TABLE conversation_summaries ADD COLUMN previous_updated_at_ms INTEGER;
ALTER TABLE conversation_summaries ADD COLUMN rejected_updates INTEGER NOT NULL DEFAULT 0
    CHECK(rejected_updates >= 0);

ALTER TABLE project_summaries ADD COLUMN previous_summary TEXT;
ALTER TABLE project_summaries ADD COLUMN previous_updated_at_ms INTEGER;
ALTER TABLE project_summaries ADD COLUMN rejected_updates INTEGER NOT NULL DEFAULT 0
    CHECK(rejected_updates >= 0);

CREATE INDEX memories_maintenance
    ON memories(scope, folder_id, status, importance, updated_at_ms);

PRAGMA user_version=17;
