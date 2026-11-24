ALTER TABLE bot_memory_profiles ADD COLUMN development_last_at_ms INTEGER;
CREATE TABLE memory_harness_candidates (
 id TEXT PRIMARY KEY,
 bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
 base_profile_id TEXT NOT NULL REFERENCES memory_harness_profiles(id) ON DELETE CASCADE,
 candidate_config_json TEXT NOT NULL CHECK(length(candidate_config_json)<=8192),
 model_key TEXT NOT NULL CHECK(length(model_key) BETWEEN 1 AND 240),
 group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
 item_id TEXT REFERENCES task_items(id) ON DELETE SET NULL,
 problem_key TEXT NOT NULL CHECK(length(problem_key) BETWEEN 1 AND 200),
 rationale TEXT NOT NULL CHECK(length(rationale) BETWEEN 1 AND 2000),
 predicted_outcome TEXT NOT NULL CHECK(length(predicted_outcome) BETWEEN 1 AND 2000),
 status TEXT NOT NULL CHECK(status IN ('candidate','evaluating','applied','kept','reverted','rejected','expired')),
 evaluation_run_id TEXT REFERENCES memory_harness_runs(id) ON DELETE SET NULL,
 applied_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
 previous_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
 canary_until_ms INTEGER,
 created_at_ms INTEGER NOT NULL,
 expires_at_ms INTEGER NOT NULL,
 settled_at_ms INTEGER
);
CREATE INDEX memory_harness_candidates_bot ON memory_harness_candidates(bot_id,status,created_at_ms DESC);
CREATE TABLE memory_harness_edits (
 id TEXT PRIMARY KEY,
 candidate_id TEXT REFERENCES memory_harness_candidates(id) ON DELETE SET NULL,
 bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
 profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
 previous_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
 model_key TEXT NOT NULL CHECK(length(model_key) BETWEEN 1 AND 240),
 group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
 item_id TEXT REFERENCES task_items(id) ON DELETE SET NULL,
 problem_key TEXT NOT NULL CHECK(length(problem_key) BETWEEN 1 AND 200),
 rationale TEXT NOT NULL CHECK(length(rationale) BETWEEN 1 AND 2000),
 predicted_outcome TEXT NOT NULL CHECK(length(predicted_outcome) BETWEEN 1 AND 2000),
 observed_outcome TEXT CHECK(observed_outcome IS NULL OR length(observed_outcome)<=2000),
 evaluation_context_json TEXT NOT NULL DEFAULT '{}' CHECK(length(evaluation_context_json)<=8192),
 evidence_json TEXT NOT NULL DEFAULT '{}' CHECK(length(evidence_json)<=16384),
 decision TEXT NOT NULL CHECK(decision IN ('proposed','applied','kept','reverted','rejected','expired')),
 canary_result TEXT CHECK(canary_result IS NULL OR canary_result IN ('pending','passed','regressed')),
 created_at_ms INTEGER NOT NULL,
 applied_at_ms INTEGER,
 settled_at_ms INTEGER
);
CREATE INDEX memory_harness_edits_bot ON memory_harness_edits(bot_id,created_at_ms DESC);
CREATE INDEX memory_harness_edits_problem ON memory_harness_edits(problem_key,created_at_ms DESC);
INSERT OR IGNORE INTO bot_memory_profiles(bot_id,enabled,paused,active_profile_id,previous_profile_id,model_key,updated_at_ms)
SELECT id,1,0,NULL,NULL,CASE WHEN model_connection_id IS NOT NULL AND model_id IS NOT NULL THEN model_connection_id||':'||model_id ELSE '' END,updated_at_ms FROM bots;
PRAGMA user_version=50;
