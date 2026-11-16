-- Bots M012: keep one previous continuity note and count refused rewrites, so a
-- bad dream can never destroy the bot's self-model without a rollback point.
--
-- Invariants encoded here:
--   * every accepted write rotates the current note into `previous_continuity`
--     and records when that note was written in `previous_continuity_at_ms`, in
--     the same immediate transaction that writes the new text;
--   * a refused write changes neither text and only increments
--     `continuity_refusals`;
--   * existing bots start with no previous note and no refusals, so the first
--     write after the upgrade has nothing to shrink from and is always accepted;
--   * the note stays one bounded text field (`continuity`, 8 KiB). There is no
--     section parser and no history table.
ALTER TABLE bots ADD COLUMN previous_continuity TEXT;
ALTER TABLE bots ADD COLUMN previous_continuity_at_ms INTEGER;
ALTER TABLE bots ADD COLUMN continuity_refusals INTEGER NOT NULL DEFAULT 0
    CHECK(continuity_refusals >= 0);

PRAGMA user_version=35;
