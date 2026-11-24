-- Memory M022: let a canary window that cannot be measured record itself.
--
-- Invariants encoded here:
--   * `canary_result` names the observed outcome of a canary window:
--     `pending` before it settles, `passed` when neither the independent
--     fixture nor the production health sample regressed, `regressed` when
--     either did, and `unmeasured` when the production sample was too small
--     or carried no truncation metadata;
--   * an `unmeasured` window is kept, not reverted: noise is not a
--     regression, and the M022 plan settles it as `kept`;
--   * every existing row keeps its value, so a row written before this
--     migration reads exactly as it did.
PRAGMA defer_foreign_keys=ON;
CREATE TABLE memory_harness_edits_new (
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
 canary_result TEXT CHECK(canary_result IS NULL OR canary_result IN ('pending','passed','regressed','unmeasured')),
 created_at_ms INTEGER NOT NULL,
 applied_at_ms INTEGER,
 settled_at_ms INTEGER
);
INSERT INTO memory_harness_edits_new(
 id,candidate_id,bot_id,profile_id,previous_profile_id,model_key,group_id,item_id,
 problem_key,rationale,predicted_outcome,observed_outcome,evaluation_context_json,
 evidence_json,decision,canary_result,created_at_ms,applied_at_ms,settled_at_ms)
SELECT id,candidate_id,bot_id,profile_id,previous_profile_id,model_key,group_id,item_id,
 problem_key,rationale,predicted_outcome,observed_outcome,evaluation_context_json,
 evidence_json,decision,canary_result,created_at_ms,applied_at_ms,settled_at_ms
FROM memory_harness_edits;
DROP TABLE memory_harness_edits;
ALTER TABLE memory_harness_edits_new RENAME TO memory_harness_edits;
CREATE INDEX memory_harness_edits_bot ON memory_harness_edits(bot_id,created_at_ms DESC);
CREATE INDEX memory_harness_edits_problem ON memory_harness_edits(problem_key,created_at_ms DESC);

PRAGMA user_version=53;
