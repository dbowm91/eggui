-- Control plane schema 2: account content roots and explicit disable timestamps.
ALTER TABLE accounts ADD COLUMN data_root TEXT NOT NULL DEFAULT '';
ALTER TABLE accounts ADD COLUMN disabled_at_ms INTEGER;
UPDATE accounts SET data_root = __DATA_DIR_SQL_LITERAL__ || '/accounts/' || id;
CREATE UNIQUE INDEX accounts_data_root ON accounts(data_root);
PRAGMA user_version = 2;
