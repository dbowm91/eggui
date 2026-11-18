-- Provider M004: the effective thinking level sent with an ordinary chat run.
--
-- One nullable column, no backfill. NULL means the request omitted
-- `reasoning_effort` and the provider used its own default, which is also what
-- every run created before this migration means. The value is the canonical
-- level name that was sent, so a run can be audited without re-deriving the
-- model catalog that was current at the time.
--
-- The portable export keeps format 7: the field is optional and is omitted
-- when NULL, so an older bundle and an older reader both stay valid.
ALTER TABLE runs ADD COLUMN thinking_level TEXT;

PRAGMA user_version=38;
