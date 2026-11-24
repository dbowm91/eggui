-- Memory M020/M027: a playbook's own runs and proposals follow it.
--
-- Invariants encoded here:
--   * `memory_playbook_runs.playbook_id` and
--     `memory_playbook_proposals.playbook_id` cascade with the playbook, so
--     deleting the owning agent (and with it a bot) does not fail on a
--     restricted foreign key and leave the bot permanently retired;
--   * a playbook whose agent lives is still never deleted: retiring or
--     superseding keeps the row, and only the owning agent's own deletion
--     removes it;
--   * every existing row keeps its value, so a row written before this
--     migration reads exactly as it did.
PRAGMA defer_foreign_keys=ON;
CREATE TABLE memory_playbook_runs_new (
 id TEXT PRIMARY KEY,
 playbook_id TEXT NOT NULL REFERENCES memory_playbooks(id) ON DELETE CASCADE,
 run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
 episode_id TEXT REFERENCES memory_episodes(id) ON DELETE SET NULL,
 outcome TEXT NOT NULL CHECK(outcome IN ('success','failure','partial')),
 evidence_json TEXT NOT NULL DEFAULT '[]' CHECK(length(evidence_json) <= 8192),
 idempotency_key TEXT NOT NULL CHECK(length(idempotency_key) BETWEEN 1 AND 240),
 created_at_ms INTEGER NOT NULL,
 UNIQUE(playbook_id, idempotency_key)
);
INSERT INTO memory_playbook_runs_new(
 id,playbook_id,run_id,episode_id,outcome,evidence_json,idempotency_key,created_at_ms)
SELECT id,playbook_id,run_id,episode_id,outcome,evidence_json,idempotency_key,created_at_ms
FROM memory_playbook_runs;
DROP TABLE memory_playbook_runs;
ALTER TABLE memory_playbook_runs_new RENAME TO memory_playbook_runs;
CREATE UNIQUE INDEX memory_playbook_runs_run ON memory_playbook_runs(playbook_id, run_id) WHERE run_id IS NOT NULL;
CREATE INDEX memory_playbook_runs_playbook ON memory_playbook_runs(playbook_id, created_at_ms DESC);

CREATE TABLE memory_playbook_proposals_new (
 id TEXT PRIMARY KEY,
 playbook_id TEXT NOT NULL REFERENCES memory_playbooks(id) ON DELETE CASCADE,
 from_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
 to_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
 destination TEXT NOT NULL CHECK(destination IN ('parent','owner')),
 status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','accepted','rejected')),
 created_at_ms INTEGER NOT NULL
);
INSERT INTO memory_playbook_proposals_new(
 id,playbook_id,from_agent_id,to_agent_id,destination,status,created_at_ms)
SELECT id,playbook_id,from_agent_id,to_agent_id,destination,status,created_at_ms
FROM memory_playbook_proposals;
DROP TABLE memory_playbook_proposals;
ALTER TABLE memory_playbook_proposals_new RENAME TO memory_playbook_proposals;
CREATE INDEX memory_playbook_proposals_playbook ON memory_playbook_proposals(playbook_id, created_at_ms DESC);

PRAGMA user_version=54;
