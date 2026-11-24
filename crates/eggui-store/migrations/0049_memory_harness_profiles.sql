-- Memory M018: model-keyed, bounded harness profiles and provider-free evaluations.
CREATE TABLE memory_harness_profiles (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 80),
  version INTEGER NOT NULL CHECK(version > 0),
  status TEXT NOT NULL CHECK(status IN
    ('default','draft','candidate','active','previous','reverted','retired')),
  model_key TEXT NOT NULL DEFAULT '*',
  parent_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
  config_json TEXT NOT NULL CHECK(length(config_json) <= 8192),
  created_by TEXT NOT NULL CHECK(created_by IN ('system','owner')),
  created_at_ms INTEGER NOT NULL,
  applied_at_ms INTEGER,
  canary_until_ms INTEGER,
  retired_at_ms INTEGER,
  UNIQUE(name, version, model_key)
);
CREATE INDEX memory_harness_profiles_model
  ON memory_harness_profiles(model_key, status, version DESC);

CREATE TABLE bot_memory_profiles (
  bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
  enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
  paused INTEGER NOT NULL DEFAULT 0 CHECK(paused IN (0,1)),
  active_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE RESTRICT,
  previous_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
  model_key TEXT NOT NULL DEFAULT '',
  updated_at_ms INTEGER NOT NULL
);

CREATE TABLE memory_harness_runs (
  id TEXT PRIMARY KEY,
  profile_id TEXT NOT NULL REFERENCES memory_harness_profiles(id) ON DELETE CASCADE,
  bot_id TEXT REFERENCES bots(id) ON DELETE CASCADE,
  model_key TEXT NOT NULL DEFAULT '',
  kind TEXT NOT NULL CHECK(kind IN ('shadow','canary')),
  window_start_ms INTEGER NOT NULL,
  window_end_ms INTEGER NOT NULL,
  metrics_json TEXT NOT NULL CHECK(length(metrics_json) <= 65536),
  cost_tokens INTEGER NOT NULL DEFAULT 0 CHECK(cost_tokens >= 0),
  status TEXT NOT NULL CHECK(status IN ('queued','running','completed','failed','reverted')),
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX memory_harness_runs_profile
  ON memory_harness_runs(profile_id, created_at_ms DESC);
CREATE INDEX memory_harness_runs_bot
  ON memory_harness_runs(bot_id, created_at_ms DESC);

INSERT INTO memory_harness_profiles
  (id,name,version,status,model_key,config_json,created_by,created_at_ms)
VALUES
  ('default','default',1,'default','*',
   '{"relevance_weight":3.0,"importance_weight":2.0,"recency_weight":0.5,"confidence_weight":1.0,"use_weight":0.5,"pinned_weight":2.0,"profile_weight":1.0,"owner_evidence_weight":0.75,"project_scope_weight":5.0,"candidate_limit":32,"block_bytes":12288,"owner_context_bytes":2048,"owner_context_items":6,"unused_retention_days":180,"consolidation_jaccard":0.85,"episode_rollup_threshold":24,"warm_episode_days":90,"extraction_debounce_seconds":90,"query_expansion_enabled":true,"second_pass_enabled":false}',
   'system',0);

PRAGMA user_version=49;
