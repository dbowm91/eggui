-- Bots M013: a queue of owner-reviewable memory proposals, so a dream can act
-- on its instructions without memory ever becoming model-writable.
--
-- Invariants encoded here:
--   * a proposal is never applied by a model, a wake, a dream or a background
--     job; only an owner-authenticated request moves it out of `pending`;
--   * a proposal carries a verbatim `evidence_quote` and the message it resolved
--     to, so the owner sees the sentence the claim came from;
--   * the target is optional (a promotion has none) and is `ON DELETE SET NULL`
--     so deleting a memory keeps the proposal auditable instead of destroying
--     the audit trail;
--   * one pending proposal per (bot, action, target, content hash): the partial
--     unique index makes a repeated dream coalesce instead of stacking;
--   * the folder foreign key cascades with the bot's hidden folder, so a deleted
--     bot or project leaves no orphan proposal;
--   * applying inserts a new memory row and supersedes the target. Nothing in
--     this table can delete or rewrite a memory.
CREATE TABLE memory_proposals (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    folder_id TEXT NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    action TEXT NOT NULL CHECK(action IN ('supersede','merge','promote')),
    target_memory_id TEXT REFERENCES memories(id) ON DELETE SET NULL,
    title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 200),
    content TEXT NOT NULL CHECK(length(content) BETWEEN 1 AND 4096),
    kind TEXT NOT NULL,
    retrieval_keys TEXT NOT NULL DEFAULT '',
    entities_json TEXT NOT NULL DEFAULT '[]',
    importance INTEGER NOT NULL DEFAULT 3 CHECK(importance BETWEEN 1 AND 5),
    confidence REAL NOT NULL DEFAULT 0.6 CHECK(confidence BETWEEN 0 AND 1),
    evidence_quote TEXT NOT NULL,
    evidence_message_id TEXT,
    evidence_role TEXT NOT NULL DEFAULT 'unknown'
        CHECK(evidence_role IN ('owner','assistant','mixed','unknown')),
    rationale TEXT NOT NULL CHECK(length(rationale) BETWEEN 1 AND 1000),
    requires_owner INTEGER NOT NULL DEFAULT 0 CHECK(requires_owner IN (0,1)),
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK(status IN ('pending','applied','rejected','expired')),
    content_hash TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    resolved_at_ms INTEGER,
    resolution_note TEXT
);
CREATE INDEX memory_proposals_bot_status ON memory_proposals(bot_id, status, created_at_ms);
CREATE UNIQUE INDEX memory_proposals_pending_dedupe
    ON memory_proposals(bot_id, action, coalesce(target_memory_id,''), content_hash)
    WHERE status='pending';

PRAGMA user_version=36;
