-- Plugin tools are now on by default; turning them off per conversation is the
-- opt-out. Every row created before this change carries the old implicit 0, so
-- enable those too. Explicit 1s are untouched.
UPDATE conversations SET model_plugins=1 WHERE model_plugins=0;

PRAGMA user_version=22;
