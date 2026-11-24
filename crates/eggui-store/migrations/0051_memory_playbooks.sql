CREATE TABLE memory_playbooks (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  folder_id TEXT NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 120),
  goal TEXT NOT NULL CHECK(length(goal) BETWEEN 1 AND 1000),
  preconditions_json TEXT NOT NULL DEFAULT '[]' CHECK(length(preconditions_json) <= 4096),
  steps_json TEXT NOT NULL CHECK(length(steps_json) BETWEEN 2 AND 8192),
  evidence_json TEXT NOT NULL DEFAULT '[]' CHECK(length(evidence_json) <= 8192),
  version INTEGER NOT NULL CHECK(version > 0),
  status TEXT NOT NULL CHECK(status IN ('draft','active','retired','superseded')),
  success_count INTEGER NOT NULL DEFAULT 0 CHECK(success_count >= 0),
  failure_count INTEGER NOT NULL DEFAULT 0 CHECK(failure_count >= 0),
  last_verified_at_ms INTEGER,
  superseded_by TEXT REFERENCES memory_playbooks(id) ON DELETE SET NULL,
  replay_result_json TEXT NOT NULL DEFAULT '{}' CHECK(length(replay_result_json) <= 8192),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  UNIQUE(agent_id, name, version)
);
CREATE INDEX memory_playbooks_agent ON memory_playbooks(agent_id, status, updated_at_ms DESC);
CREATE INDEX memory_playbooks_folder ON memory_playbooks(folder_id, status, updated_at_ms DESC);

CREATE TABLE memory_playbook_runs (
  id TEXT PRIMARY KEY,
  playbook_id TEXT NOT NULL REFERENCES memory_playbooks(id) ON DELETE RESTRICT,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  episode_id TEXT REFERENCES memory_episodes(id) ON DELETE SET NULL,
  outcome TEXT NOT NULL CHECK(outcome IN ('success','failure','partial')),
  evidence_json TEXT NOT NULL DEFAULT '[]' CHECK(length(evidence_json) <= 8192),
  idempotency_key TEXT NOT NULL CHECK(length(idempotency_key) BETWEEN 1 AND 240),
  created_at_ms INTEGER NOT NULL,
  UNIQUE(playbook_id, idempotency_key)
);
CREATE UNIQUE INDEX memory_playbook_runs_run ON memory_playbook_runs(playbook_id, run_id) WHERE run_id IS NOT NULL;
CREATE INDEX memory_playbook_runs_playbook ON memory_playbook_runs(playbook_id, created_at_ms DESC);

CREATE TABLE memory_playbook_proposals (
  id TEXT PRIMARY KEY,
  playbook_id TEXT NOT NULL REFERENCES memory_playbooks(id) ON DELETE RESTRICT,
  from_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  to_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
  destination TEXT NOT NULL CHECK(destination IN ('parent','owner')),
  status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','accepted','rejected')),
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX memory_playbook_proposals_playbook ON memory_playbook_proposals(playbook_id, created_at_ms DESC);
PRAGMA user_version=51;
