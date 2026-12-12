//! The EggUI control plane: accounts, sessions and server settings.
//!
//! This database is separate from the content database on purpose. The
//! content database holds one account's conversations, memories and files; the
//! control plane holds who may reach it. Keeping them apart means a content
//! backup never carries credentials and a control-plane change never has to
//! migrate 91 content tables.

pub mod config;
pub mod password;
mod postgres;
pub use postgres::{CutoverReport, PostgresControl, TableFingerprint, cutover_to_postgres};
pub mod provider_access;
pub use config::{ControlBackend, ControlConfig};
mod backend;
pub use backend::ControlStore;
mod role_audit;
pub mod token;

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};
use tokio::task;

/// The control schema version this binary understands.
pub const CONTROL_SCHEMA_VERSION: i64 = 6;

/// The maximum number of live sessions one account may hold.
pub const MAX_SESSIONS_PER_ACCOUNT: usize = 10;

/// The default session lifetime in milliseconds.
pub const DEFAULT_SESSION_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// The idle window after which a session is treated as expired.
pub const DEFAULT_SESSION_IDLE_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// The minimum length of a replacement password.
pub const MIN_PASSWORD_LENGTH: usize = 12;

/// A failure in the control plane.
#[derive(Debug, Clone)]
pub struct ControlError(pub String);

impl std::fmt::Display for ControlError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl std::error::Error for ControlError {}

impl From<rusqlite::Error> for ControlError {
    fn from(error: rusqlite::Error) -> Self {
        ControlError(format!("Control database operation failed: {error}"))
    }
}

/// One account.
#[derive(Debug, Clone)]
pub struct Account {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub password_hash: String,
    pub role: String,
    pub role_id: String,
    pub state: String,
    pub data_root: String,
    pub disabled_at_ms: Option<i64>,
    pub must_change_password: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub last_login_at_ms: Option<i64>,
}

/// Return the default content root for an account under the server data directory.
pub fn default_data_root(data_dir: &Path, account_id: &str) -> String {
    data_dir
        .join("accounts")
        .join(account_id)
        .to_string_lossy()
        .into_owned()
}

/// Schedule kinds persisted in the control plane.
pub const SCHEDULE_KINDS: [&str; 6] = [
    "tasks",
    "bots",
    "maintenance",
    "library",
    "memory",
    "coding",
];

/// One leased account-work row selected by a scheduler tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueSchedule {
    pub account_id: String,
    pub kind: String,
    pub next_at_ms: i64,
}

/// Read-only aggregate of account content schema state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentSchemaCounts {
    pub current: i64,
    pub lagging: i64,
    pub unknown: i64,
}

/// Account whose known content schema trails this binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaggingContentAccount {
    pub id: String,
    pub username: String,
    pub content_schema_version: i64,
}

/// One live or revoked session.
#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub account_id: String,
    pub token_hash: String,
    pub created_at_ms: i64,
    pub last_seen_at_ms: i64,
    pub expires_at_ms: i64,
    pub revoked_at_ms: Option<i64>,
    pub user_agent: Option<String>,
    pub source_addr: Option<String>,
}

/// One named role and its effective member count.
#[derive(Debug, Clone)]
pub struct Role {
    pub id: String,
    pub name: String,
    pub builtin: bool,
    pub permissions: Vec<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub member_count: i64,
}

/// One metadata-only audit row.
#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub id: String,
    pub actor_account_id: Option<String>,
    pub action: String,
    pub target: Option<String>,
    pub result: String,
    pub detail_json: Option<String>,
    pub source_addr: Option<String>,
    pub created_at_ms: i64,
}

/// The control-plane store.
#[derive(Debug, Clone)]
pub struct SqliteControl {
    path: PathBuf,
}

impl SqliteControl {
    /// Open the control database, creating and migrating it when needed.
    pub async fn open(path: impl Into<PathBuf>) -> Result<Self, ControlError> {
        let path = path.into();
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            ensure_private_dir(parent)
                .map_err(|_| ControlError("Cannot prepare the control data directory.".into()))?;
        }
        let migration_path = path.clone();
        task::spawn_blocking(move || initialize(&migration_path))
            .await
            .map_err(|_| ControlError("Control database initialization task failed.".into()))??;
        set_private_file(&path)
            .map_err(|_| ControlError("Cannot secure the control database.".into()))?;
        Ok(Self { path })
    }

    /// Open the control database synchronously.
    ///
    /// The server builds its state once at startup, where a blocking open is
    /// simpler than another await. The async `open` stays the default for
    /// callers that already are in an async context.
    pub fn open_sync(path: impl Into<PathBuf>) -> Result<Self, ControlError> {
        let path = path.into();
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            ensure_private_dir(parent)
                .map_err(|_| ControlError("Cannot prepare the control data directory.".into()))?;
        }
        initialize(&path)?;
        set_private_file(&path)
            .map_err(|_| ControlError("Cannot secure the control database.".into()))?;
        Ok(Self { path })
    }

    /// The path of the control database.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The number of accounts. Zero means a fresh install.
    pub async fn account_count(&self) -> Result<i64, ControlError> {
        self.call(|connection| {
            let count: i64 =
                connection.query_row("SELECT COUNT(*) FROM accounts", [], |row| row.get(0))?;
            Ok(count)
        })
        .await
    }

    /// Return a bounded slice of accounts whose content inventory is unknown.
    pub async fn accounts_after(
        &self,
        after_id: Option<String>,
        limit: usize,
    ) -> Result<Vec<Account>, ControlError> {
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT a.id, a.username, a.display_name, a.password_hash, r.name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.content_checked_at_ms IS NULL AND (?1 IS NULL OR a.id > ?1) ORDER BY a.id LIMIT ?2")?;
            let rows = statement.query_map(rusqlite::params![after_id, limit.clamp(1, 128) as i64], account_from_row)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(ControlError::from)
        }).await
    }

    /// H009: the content schema recorded for one account, if it was checked.
    pub async fn content_schema_of(&self, account_id: &str) -> Result<Option<i64>, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            connection
                .query_row(
                    "SELECT content_schema_version FROM accounts WHERE id=?1",
                    [account_id],
                    |row| row.get::<_, Option<i64>>(0),
                )
                .map_err(ControlError::from)
        })
        .await
    }

    /// Persist the content schema known after an account database was opened.
    pub async fn record_content_schema(
        &self,
        account_id: &str,
        version: i64,
        checked_at_ms: i64,
    ) -> Result<(), ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            connection.execute("UPDATE accounts SET content_schema_version=?2, content_checked_at_ms=?3 WHERE id=?1", rusqlite::params![account_id, version, checked_at_ms])?;
            Ok(())
        }).await
    }

    /// Aggregate current, lagging and not-yet-checked content schemas.
    pub async fn content_schema_counts(
        &self,
        current: i64,
    ) -> Result<ContentSchemaCounts, ControlError> {
        self.call(move |connection| {
            connection
                .query_row(
                    "SELECT SUM(CASE WHEN content_checked_at_ms IS NOT NULL AND content_schema_version >= ?1 THEN 1 ELSE 0 END), SUM(CASE WHEN content_checked_at_ms IS NOT NULL AND content_schema_version < ?1 THEN 1 ELSE 0 END), SUM(CASE WHEN content_checked_at_ms IS NULL OR content_schema_version IS NULL THEN 1 ELSE 0 END) FROM accounts",
                    [current],
                    |row| {
                        Ok(ContentSchemaCounts {
                            current: row.get::<_, Option<i64>>(0)?.unwrap_or(0),
                            lagging: row.get::<_, Option<i64>>(1)?.unwrap_or(0),
                            unknown: row.get::<_, Option<i64>>(2)?.unwrap_or(0),
                        })
                    },
                )
                .map_err(ControlError::from)
        })
        .await
    }

    /// List known lagging accounts without reading their content.
    pub async fn lagging_content_accounts(
        &self,
        current: i64,
    ) -> Result<Vec<LaggingContentAccount>, ControlError> {
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT id, username, content_schema_version FROM accounts WHERE content_checked_at_ms IS NOT NULL AND content_schema_version < ?1 ORDER BY username, id")?;
            let rows = statement.query_map([current], |row| Ok(LaggingContentAccount { id: row.get(0)?, username: row.get(1)?, content_schema_version: row.get(2)? }))?;
            rows.collect::<Result<Vec<_>, _>>().map_err(ControlError::from)
        }).await
    }

    /// Ensure a new account has one due row for every worker kind.
    pub async fn seed_account_schedules(
        &self,
        account_id: &str,
        now_ms: i64,
    ) -> Result<(), ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            insert_schedule_rows(connection, &account_id, now_ms)?;
            Ok(())
        })
        .await
    }

    /// H009: accounts with no schedule row for one kind.
    ///
    /// It drives the first-start seeding pass, so an installation whose accounts
    /// predate the index is visited instead of stranded: a due query can only
    /// return rows that exist.
    pub async fn accounts_without_schedule(&self, kind: &str) -> Result<Vec<String>, ControlError> {
        if !SCHEDULE_KINDS.contains(&kind) {
            return Err(ControlError("Unknown account schedule kind.".into()));
        }
        let kind = kind.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT a.id FROM accounts a LEFT JOIN account_schedule s ON s.account_id=a.id AND s.kind=?1 WHERE s.account_id IS NULL ORDER BY a.id")?;
            let rows = statement.query_map([kind], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>().map_err(ControlError::from)
        }).await
    }

    /// Upsert a due instant after an account's work or schedule changes.
    pub async fn upsert_schedule(
        &self,
        account_id: &str,
        kind: &str,
        next_at_ms: i64,
        updated_at_ms: i64,
    ) -> Result<(), ControlError> {
        if !SCHEDULE_KINDS.contains(&kind) {
            return Err(ControlError("Unknown account schedule kind.".into()));
        }
        let (account_id, kind) = (account_id.to_owned(), kind.to_owned());
        self.call(move |connection| {
            connection.execute("INSERT INTO account_schedule(account_id,kind,next_at_ms,lease_owner,lease_until_ms,updated_at_ms) VALUES(?1,?2,?3,NULL,NULL,?4) ON CONFLICT(account_id,kind) DO UPDATE SET next_at_ms=excluded.next_at_ms,updated_at_ms=excluded.updated_at_ms", rusqlite::params![account_id, kind, next_at_ms, updated_at_ms])?;
            Ok(())
        }).await
    }

    /// Claim due rows in timestamp order under an expiring owner lease. The due selection is one bounded query.
    pub async fn claim_due_schedules(
        &self,
        kinds: Vec<String>,
        owner: String,
        now_ms: i64,
        lease_until_ms: i64,
        limit: usize,
    ) -> Result<Vec<DueSchedule>, ControlError> {
        if kinds.is_empty()
            || kinds
                .iter()
                .any(|kind| !SCHEDULE_KINDS.contains(&kind.as_str()))
        {
            return Err(ControlError("Unknown account schedule kind.".into()));
        }
        let kind_list = kinds
            .iter()
            .map(|kind| format!("'{}'", kind))
            .collect::<Vec<_>>()
            .join(",");
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let sql = format!("SELECT s.account_id,s.kind,s.next_at_ms FROM account_schedule s JOIN accounts a ON a.id=s.account_id WHERE s.next_at_ms<=?1 AND (s.lease_until_ms IS NULL OR s.lease_until_ms<?1) AND a.state='active' AND a.disabled_at_ms IS NULL AND s.kind IN ({kind_list}) ORDER BY s.next_at_ms LIMIT ?2");
            let due = {
                let mut statement = transaction.prepare(&sql)?;
                let rows = statement.query_map(rusqlite::params![now_ms, limit.clamp(1, 256) as i64], |row| Ok(DueSchedule { account_id: row.get(0)?, kind: row.get(1)?, next_at_ms: row.get(2)? }))?;
                rows.collect::<Result<Vec<_>, _>>()?
            };
            for row in &due {
                transaction.execute("UPDATE account_schedule SET lease_owner=?3,lease_until_ms=?4,updated_at_ms=?2 WHERE account_id=?1 AND kind=?5 AND next_at_ms<=?2 AND (lease_until_ms IS NULL OR lease_until_ms<?2)", rusqlite::params![row.account_id, now_ms, owner, lease_until_ms, row.kind])?;
            }
            transaction.commit()?;
            Ok(due)
        }).await
    }

    /// Complete a successful tick and release its lease.
    pub async fn advance_schedule(
        &self,
        account_id: &str,
        kind: &str,
        owner: &str,
        next_at_ms: i64,
        updated_at_ms: i64,
    ) -> Result<bool, ControlError> {
        let (account_id, kind, owner) = (account_id.to_owned(), kind.to_owned(), owner.to_owned());
        self.call(move |connection| {
            let changed = connection.execute("UPDATE account_schedule SET next_at_ms=?4,lease_owner=NULL,lease_until_ms=NULL,updated_at_ms=?5 WHERE account_id=?1 AND kind=?2 AND lease_owner=?3", rusqlite::params![account_id, kind, owner, next_at_ms, updated_at_ms])?;
            Ok(changed == 1)
        }).await
    }

    /// Release a failed tick without advancing it, so it can be retried immediately.
    pub async fn release_schedule(
        &self,
        account_id: &str,
        kind: &str,
        owner: &str,
        updated_at_ms: i64,
    ) -> Result<bool, ControlError> {
        let (account_id, kind, owner) = (account_id.to_owned(), kind.to_owned(), owner.to_owned());
        self.call(move |connection| {
            let changed = connection.execute("UPDATE account_schedule SET lease_owner=NULL,lease_until_ms=NULL,updated_at_ms=?4 WHERE account_id=?1 AND kind=?2 AND lease_owner=?3", rusqlite::params![account_id, kind, owner, updated_at_ms])?;
            Ok(changed == 1)
        }).await
    }

    /// The schema version currently stored in the control database.
    pub async fn schema_version(&self) -> Result<i64, ControlError> {
        self.call(|connection| {
            let version = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
            Ok(version)
        })
        .await
    }

    /// Every account, oldest first.
    pub async fn list_accounts(&self) -> Result<Vec<Account>, ControlError> {
        self.call(|connection| {
            let mut statement = connection
                .prepare("SELECT a.id, a.username, a.display_name, a.password_hash, r.name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id ORDER BY a.created_at_ms, a.id")?;
            let rows = statement.query_map([], account_from_row)?;
            let mut accounts = Vec::new();
            for row in rows {
                accounts.push(row?);
            }
            Ok(accounts)
        })
        .await
    }

    /// The accounts that are eligible to serve content.
    pub async fn accounts_to_service(&self) -> Result<Vec<Account>, ControlError> {
        self.call(|connection| {
            let mut statement = connection.prepare("SELECT a.id, a.username, a.display_name, a.password_hash, r.name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.state = 'active' AND a.disabled_at_ms IS NULL ORDER BY a.created_at_ms, a.id")?;
            let rows = statement.query_map([], account_from_row)?;
            let mut accounts = Vec::new();
            for row in rows {
                accounts.push(row?);
            }
            Ok(accounts)
        })
        .await
    }

    /// H009: the accounts among one claimed batch that may still serve content.
    ///
    /// The scheduler has already chosen its batch, so it must not read the whole
    /// account list to learn whether a row's account is still active: that read is
    /// O(accounts) on every tick, which is the cost the due index removes. The
    /// filter is the same one the periodic passes use.
    pub async fn accounts_to_service_among(
        &self,
        ids: &[String],
    ) -> Result<Vec<Account>, ControlError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = ids.to_vec();
        self.call(move |connection| {
            let placeholders = (1..=ids.len())
                .map(|index| format!("?{index}"))
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!("SELECT a.id, a.username, a.display_name, a.password_hash, r.name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.state = 'active' AND a.disabled_at_ms IS NULL AND a.id IN ({placeholders})");
            let mut statement = connection.prepare(&sql)?;
            let rows = statement.query_map(rusqlite::params_from_iter(ids.iter()), account_from_row)?;
            let mut accounts = Vec::new();
            for row in rows {
                accounts.push(row?);
            }
            Ok(accounts)
        })
        .await
    }

    /// Look an account up by username.
    pub async fn account_by_username(
        &self,
        username: &str,
    ) -> Result<Option<Account>, ControlError> {
        let username = username.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT a.id, a.username, a.display_name, a.password_hash, r.name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.username = ?1")?;
            let mut rows = statement.query([username])?;
            let mut found = None;
            if let Some(row) = rows.next()? {
                found = Some(account_from_row(row)?);
            }
            Ok(found)
        })
        .await
    }

    /// Look an account up by id.
    pub async fn account_by_id(&self, id: &str) -> Result<Option<Account>, ControlError> {
        let id = id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT a.id, a.username, a.display_name, a.password_hash, r.name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.id = ?1")?;
            let mut rows = statement.query([id])?;
            let mut found = None;
            if let Some(row) = rows.next()? {
                found = Some(account_from_row(row)?);
            }
            Ok(found)
        })
        .await
    }

    /// Insert an account.
    pub async fn insert_account(&self, account: &Account) -> Result<(), ControlError> {
        let account = account.clone();
        let data_root = if account.data_root.is_empty() {
            default_data_root(
                self.path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new(".")),
                &account.id,
            )
        } else {
            account.data_root.clone()
        };
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO accounts(id, username, display_name, password_hash, role_id, state, must_change_password, created_at_ms, updated_at_ms, last_login_at_ms, data_root, disabled_at_ms) VALUES(?1,?2,?3,?4,COALESCE((SELECT id FROM roles WHERE id = ?5),(SELECT id FROM roles WHERE name = ?6)),?7,?8,?9,?10,?11,?12,?13)",
                rusqlite::params![
                    account.id,
                    account.username,
                    account.display_name,
                    account.password_hash,
                    account.role_id,
                    account.role,
                    account.state,
                    i64::from(account.must_change_password),
                    account.created_at_ms,
                    account.updated_at_ms,
                    account.last_login_at_ms,
                    data_root,
                    account.disabled_at_ms,
                ],
            )?;
            insert_schedule_rows(connection, &account.id, account.created_at_ms)?;
            Ok(())
        })
        .await
    }

    /// Replace an account's password hash and its forced-change flag.
    pub async fn set_password(
        &self,
        account_id: &str,
        password_hash: &str,
        must_change_password: bool,
        updated_at_ms: i64,
    ) -> Result<(), ControlError> {
        let account_id = account_id.to_owned();
        let password_hash = password_hash.to_owned();
        self.call(move |connection| {
            connection.execute(
                "UPDATE accounts SET password_hash = ?2, must_change_password = ?3, updated_at_ms = ?4 WHERE id = ?1",
                rusqlite::params![
                    account_id,
                    password_hash,
                    i64::from(must_change_password),
                    updated_at_ms
                ],
            )?;
            Ok(())
        })
        .await
    }

    /// Set an account's role.
    pub async fn set_role(
        &self,
        account_id: &str,
        role: &str,
        updated_at_ms: i64,
    ) -> Result<(), ControlError> {
        self.update_account_audited(account_id, Some(role), None, None, None, updated_at_ms)
            .await
    }

    /// Set an account's state.
    pub async fn set_state(
        &self,
        account_id: &str,
        state: &str,
        updated_at_ms: i64,
    ) -> Result<(), ControlError> {
        self.update_account_audited(account_id, None, Some(state), None, None, updated_at_ms)
            .await
    }

    /// Set an account's content data root.
    pub async fn set_data_root(
        &self,
        account_id: &str,
        data_root: &str,
    ) -> Result<(), ControlError> {
        if data_root.is_empty() {
            return Err(ControlError("Account data root cannot be empty.".into()));
        }
        let account_id = account_id.to_owned();
        let data_root = data_root.to_owned();
        self.call(move |connection| {
            let updated = connection.execute(
                "UPDATE accounts SET data_root = ?2 WHERE id = ?1",
                rusqlite::params![account_id, data_root],
            )?;
            if updated == 0 {
                return Err(ControlError(format!("Account {account_id} was not found.")));
            }
            Ok(())
        })
        .await
    }

    /// Set an account's disabled timestamp.
    pub async fn set_disabled_at(
        &self,
        account_id: &str,
        disabled_at_ms: Option<i64>,
    ) -> Result<(), ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            connection.execute(
                "UPDATE accounts SET disabled_at_ms = ?2 WHERE id = ?1",
                rusqlite::params![account_id, disabled_at_ms],
            )?;
            Ok(())
        })
        .await
    }

    /// Record a successful login.
    pub async fn touch_last_login(&self, account_id: &str, at_ms: i64) -> Result<(), ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            connection.execute(
                "UPDATE accounts SET last_login_at_ms = ?2 WHERE id = ?1",
                rusqlite::params![account_id, at_ms],
            )?;
            Ok(())
        })
        .await
    }

    /// Insert a session.
    pub async fn insert_session(&self, session: &Session) -> Result<(), ControlError> {
        let session = session.clone();
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO sessions(id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                rusqlite::params![
                    session.id,
                    session.account_id,
                    session.token_hash,
                    session.created_at_ms,
                    session.last_seen_at_ms,
                    session.expires_at_ms,
                    session.revoked_at_ms,
                    session.user_agent,
                    session.source_addr,
                ],
            )?;
            Ok(())
        })
        .await
    }

    /// Look a session up by the hash of its token.
    pub async fn session_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<Session>, ControlError> {
        let token_hash = token_hash.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr FROM sessions WHERE token_hash = ?1")?;
            let mut rows = statement.query([token_hash])?;
            let mut found = None;
            if let Some(row) = rows.next()? {
                found = Some(session_from_row(row)?);
            }
            Ok(found)
        })
        .await
    }

    /// Record that a session was seen.
    pub async fn touch_session(
        &self,
        session_id: &str,
        last_seen_at_ms: i64,
        expires_at_ms: i64,
    ) -> Result<(), ControlError> {
        let session_id = session_id.to_owned();
        self.call(move |connection| {
            connection.execute(
                "UPDATE sessions SET last_seen_at_ms = ?2, expires_at_ms = ?3 WHERE id = ?1",
                rusqlite::params![session_id, last_seen_at_ms, expires_at_ms],
            )?;
            Ok(())
        })
        .await
    }

    /// Revoke one session.
    pub async fn revoke_session(
        &self,
        session_id: &str,
        revoked_at_ms: i64,
    ) -> Result<(), ControlError> {
        let session_id = session_id.to_owned();
        self.call(move |connection| {
            let transaction =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let revoked = transaction.execute(
                "UPDATE sessions SET revoked_at_ms = ?2 WHERE id = ?1 AND revoked_at_ms IS NULL",
                rusqlite::params![session_id, revoked_at_ms],
            )?;
            if revoked > 0 {
                bump_session_epoch_in(&transaction)?;
            }
            transaction.commit()?;
            Ok(())
        })
        .await
    }

    /// Revoke every session of one account except the named one.
    pub async fn revoke_other_sessions(
        &self,
        account_id: &str,
        keep_session_id: Option<&str>,
        revoked_at_ms: i64,
    ) -> Result<u64, ControlError> {
        let account_id = account_id.to_owned();
        let keep = keep_session_id.map(|value| value.to_owned());
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let ids: Vec<String> = {
                let mut statement = transaction.prepare(
                    "SELECT id FROM sessions WHERE account_id = ?1 AND revoked_at_ms IS NULL",
                )?;
                statement
                    .query_map([account_id], |row| row.get(0))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            let mut revoked = 0u64;
            for id in ids {
                if keep.as_deref() == Some(id.as_str()) {
                    continue;
                }
                revoked += transaction.execute(
                    "UPDATE sessions SET revoked_at_ms = ?2 WHERE id = ?1 AND revoked_at_ms IS NULL",
                    rusqlite::params![id, revoked_at_ms],
                )? as u64;
            }
            if revoked > 0 {
                bump_session_epoch_in(&transaction)?;
            }
            transaction.commit()?;
            Ok(revoked)
        })
        .await
    }

    /// Revoke every session of one account, including the named one.
    pub async fn revoke_account_sessions(
        &self,
        account_id: &str,
        revoked_at_ms: i64,
    ) -> Result<u64, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let revoked = transaction.execute(
                "UPDATE sessions SET revoked_at_ms = ?2 WHERE account_id = ?1 AND revoked_at_ms IS NULL",
                rusqlite::params![account_id, revoked_at_ms],
            )?;
            if revoked > 0 {
                bump_session_epoch_in(&transaction)?;
            }
            transaction.commit()?;
            Ok(revoked as u64)
        })
        .await
    }

    /// The live sessions of one account, newest first.
    pub async fn list_account_sessions(
        &self,
        account_id: &str,
    ) -> Result<Vec<Session>, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr FROM sessions WHERE account_id = ?1 AND revoked_at_ms IS NULL ORDER BY created_at_ms DESC, id")?;
            let rows = statement.query_map([account_id], session_from_row)?;
            let mut sessions = Vec::new();
            for row in rows {
                sessions.push(row?);
            }
            Ok(sessions)
        })
        .await
    }

    /// The live session count of one account.
    pub async fn active_session_count(&self, account_id: &str) -> Result<i64, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            let count: i64 = connection.query_row(
                "SELECT COUNT(*) FROM sessions WHERE account_id = ?1 AND revoked_at_ms IS NULL",
                [account_id],
                |row| row.get(0),
            )?;
            Ok(count)
        })
        .await
    }

    /// The oldest live sessions of one account, oldest first. Used to make
    /// room under the per-account session cap.
    pub async fn oldest_live_sessions(
        &self,
        account_id: &str,
        limit: usize,
    ) -> Result<Vec<Session>, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr FROM sessions WHERE account_id = ?1 AND revoked_at_ms IS NULL ORDER BY created_at_ms ASC, id LIMIT ?2")?;
            let rows = statement.query_map(rusqlite::params![account_id, limit as i64], session_from_row)?;
            let mut sessions = Vec::new();
            for row in rows {
                sessions.push(row?);
            }
            Ok(sessions)
        })
        .await
    }

    /// Remove sessions that expired before the given moment.
    pub async fn delete_expired_sessions(&self, now_ms: i64) -> Result<u64, ControlError> {
        self.call(move |connection| {
            let removed =
                connection.execute("DELETE FROM sessions WHERE expires_at_ms < ?1", [now_ms])?;
            Ok(removed as u64)
        })
        .await
    }

    /// Read a server setting.
    pub async fn server_setting(&self, key: &str) -> Result<Option<String>, ControlError> {
        let key = key.to_owned();
        self.call(move |connection| {
            let value: Option<String> = connection
                .query_row(
                    "SELECT value FROM server_settings WHERE key = ?1",
                    [key],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(value)
        })
        .await
    }

    /// Write a server setting.
    pub async fn set_server_setting(&self, key: &str, value: &str) -> Result<(), ControlError> {
        let key = key.to_owned();
        let value = value.to_owned();
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO server_settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                rusqlite::params![key, value],
            )?;
            Ok(())
        })
        .await
    }

    pub(crate) async fn call<T, F>(&self, operation: F) -> Result<T, ControlError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, ControlError> + Send + 'static,
    {
        let path = self.path.clone();
        task::spawn_blocking(move || {
            let mut connection = open_connection(&path)?;
            operation(&mut connection)
        })
        .await
        .map_err(|_| ControlError("Control database worker task failed.".into()))?
    }

    /// The installation's session epoch.
    ///
    /// Every node reads it at most every five seconds. A revocation moves it
    /// forward, so a node that cached a session stops trusting its copy without
    /// every request reading the sessions table.
    pub async fn session_epoch(&self) -> Result<i64, ControlError> {
        self.call(|connection| {
            connection
                .query_row("SELECT epoch FROM session_epoch WHERE id = 1", [], |row| {
                    row.get(0)
                })
                .map_err(Into::into)
        })
        .await
    }

    /// Move the session epoch forward by one.
    pub async fn bump_session_epoch(&self) -> Result<(), ControlError> {
        self.call(|connection| {
            bump_session_epoch_in(connection)?;
            Ok(())
        })
        .await
    }

    /// Charge one request against a token bucket shared by the installation.
    ///
    /// `rate_per_minute` refills the bucket and `burst` caps it: the two
    /// settings the server already exposes. The refill and the charge are one
    /// immediate transaction, so two processes cannot both spend the last
    /// token. The level is in thousandths of a token, and refills are capped
    /// at the burst exactly as the in-process limiter capped them.
    /// `None` means the bucket is empty.
    pub async fn charge_rate_bucket(
        &self,
        key: &str,
        rate_per_minute: u32,
        burst: u32,
        now_ms: i64,
    ) -> Result<Option<i64>, ControlError> {
        let key = key.to_owned();
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let burst_milli = i64::from(burst) * 1_000;
            let remaining = transaction.query_row(
                "INSERT INTO rate_buckets(key,refilled_at_ms,tokens_milli,updated_at_ms) VALUES(?1,?2,?3,?2) ON CONFLICT(key) DO UPDATE SET tokens_milli=MIN(?3,rate_buckets.tokens_milli + (MAX(0,?2 - rate_buckets.refilled_at_ms) * ?4) / 60),refilled_at_ms=?2,updated_at_ms=?2 RETURNING tokens_milli",
                rusqlite::params![key, now_ms, burst_milli, i64::from(rate_per_minute)],
                |row| row.get::<_, i64>(0),
            )?;
            if remaining < 1_000 {
                // The refill instant is kept: the caller waits for one token
                // to accumulate from this instant, not from the last charge.
                transaction.commit()?;
                return Ok(None);
            }
            let remaining = transaction.query_row(
                "UPDATE rate_buckets SET tokens_milli=tokens_milli-1000,updated_at_ms=?2 WHERE key=?1 RETURNING tokens_milli",
                rusqlite::params![key, now_ms],
                |row| row.get::<_, i64>(0),
            )?;
            transaction.commit()?;
            Ok(Some(remaining))
        })
        .await
    }

    /// Take one SSE stream slot for an account, or refuse when the
    /// installation-wide cap is reached.
    ///
    /// A node that dies cannot release its slots, so its rows expire instead;
    /// expired rows are reaped before the total is read. The insert and the
    /// increment run in one transaction, so two nodes cannot both take the
    /// last slot.
    pub async fn acquire_stream_lease(
        &self,
        account_id: &str,
        node_id: &str,
        max_streams: u32,
        expires_at_ms: i64,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        let account_id = account_id.to_owned();
        let node_id = node_id.to_owned();
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(
                rusqlite::TransactionBehavior::Immediate,
            )?;
            transaction.execute(
                "DELETE FROM stream_leases WHERE expires_at_ms <= ?1",
                [now_ms],
            )?;
            let taken = transaction
                .query_row(
                    "INSERT INTO stream_leases(account_id,node_id,count,expires_at_ms) SELECT ?1,?2,1,?3 WHERE (SELECT COALESCE(SUM(count),0) FROM stream_leases WHERE account_id=?1) < ?4 ON CONFLICT(account_id,node_id) DO UPDATE SET count=stream_leases.count+1,expires_at_ms=EXCLUDED.expires_at_ms WHERE (SELECT COALESCE(SUM(count),0) FROM stream_leases WHERE account_id=?1) < ?4 RETURNING count",
                    rusqlite::params![account_id, node_id, expires_at_ms, i64::from(max_streams)],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?;

            transaction.commit()?;
            Ok(taken.is_some())
        })
        .await
    }

    /// Return one SSE stream slot. A row at zero is deleted, so the account
    /// table does not grow with accounts that stopped streaming.
    pub async fn release_stream_lease(
        &self,
        account_id: &str,
        node_id: &str,
    ) -> Result<(), ControlError> {
        let account_id = account_id.to_owned();
        let node_id = node_id.to_owned();
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(
                rusqlite::TransactionBehavior::Immediate,
            )?;
            transaction.execute(
                "UPDATE stream_leases SET count=count-1 WHERE account_id=?1 AND node_id=?2 AND count>0",
                rusqlite::params![account_id, node_id],
            )?;
            transaction.execute(
                "DELETE FROM stream_leases WHERE account_id=?1 AND node_id=?2 AND count<=0",
                rusqlite::params![account_id, node_id],
            )?;
            transaction.commit()?;
            Ok(())
        })
        .await
    }

    /// Renew every live lease this node holds, and reap expired ones.
    ///
    /// One statement per node per heartbeat rather than one per stream: the row
    /// is the node's own, and the cap is read from the share of live rows.
    pub async fn heartbeat_stream_leases(
        &self,
        node_id: &str,
        expires_at_ms: i64,
        now_ms: i64,
    ) -> Result<u64, ControlError> {
        let node_id = node_id.to_owned();
        self.call(move |connection| {
            let transaction =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            transaction.execute(
                "DELETE FROM stream_leases WHERE expires_at_ms <= ?1",
                [now_ms],
            )?;
            let renewed = transaction.execute(
                "UPDATE stream_leases SET expires_at_ms=?2 WHERE node_id=?1 AND count>0",
                rusqlite::params![node_id, expires_at_ms],
            )?;
            transaction.commit()?;
            Ok(renewed as u64)
        })
        .await
    }
}

/// Move the epoch forward inside a transaction, so a revocation and its epoch
/// bump commit together or not at all.
pub(crate) fn bump_session_epoch_in(connection: &rusqlite::Connection) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE session_epoch SET epoch = epoch + 1 WHERE id = 1",
        [],
    )?;
    Ok(())
}

fn account_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Account> {
    Ok(Account {
        id: row.get(0)?,
        username: row.get(1)?,
        display_name: row.get(2)?,
        password_hash: row.get(3)?,
        role: row.get(4)?,
        role_id: row.get(12)?,
        state: row.get(5)?,
        must_change_password: row.get::<_, i64>(6)? != 0,
        created_at_ms: row.get(7)?,
        updated_at_ms: row.get(8)?,
        last_login_at_ms: row.get(9)?,
        data_root: row.get(10)?,
        disabled_at_ms: row.get(11)?,
    })
}

pub(crate) fn insert_account_row(
    connection: &Connection,
    account: &Account,
    data_root: &str,
) -> Result<(), ControlError> {
    connection.execute(
        "INSERT INTO accounts(id, username, display_name, password_hash, role_id, state, must_change_password, created_at_ms, updated_at_ms, last_login_at_ms, data_root, disabled_at_ms) VALUES(?1,?2,?3,?4,COALESCE((SELECT id FROM roles WHERE id=?5),(SELECT id FROM roles WHERE name=?6)),?7,?8,?9,?10,?11,?12,?13)",
        rusqlite::params![account.id,account.username,account.display_name,account.password_hash,account.role_id,account.role,account.state,i64::from(account.must_change_password),account.created_at_ms,account.updated_at_ms,account.last_login_at_ms,data_root,account.disabled_at_ms],
    )?;
    // H009: every account that exists has one schedule row per kind, so a new
    // account is due on the next tick. Both insert paths go through this row
    // writer, and the audited one is the admin route's, so seeding here is what
    // keeps a newly created account from waiting for a restart.
    insert_schedule_rows(connection, &account.id, account.created_at_ms)?;
    Ok(())
}

pub(crate) fn session_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Session> {
    Ok(Session {
        id: row.get(0)?,
        account_id: row.get(1)?,
        token_hash: row.get(2)?,
        created_at_ms: row.get(3)?,
        last_seen_at_ms: row.get(4)?,
        expires_at_ms: row.get(5)?,
        revoked_at_ms: row.get(6)?,
        user_agent: row.get(7)?,
        source_addr: row.get(8)?,
    })
}

/// Seed one due row per kind for an account. Idempotent: an existing row keeps
/// its due instant, so a re-run of the seeding pass never advances work.
fn insert_schedule_rows(
    connection: &Connection,
    account_id: &str,
    now_ms: i64,
) -> Result<(), ControlError> {
    let mut statement = connection.prepare(
        "INSERT INTO account_schedule(account_id,kind,next_at_ms,lease_owner,lease_until_ms,updated_at_ms) VALUES(?1,?2,?3,NULL,NULL,?3) ON CONFLICT(account_id,kind) DO NOTHING",
    )?;
    for kind in SCHEDULE_KINDS {
        statement.execute(rusqlite::params![account_id, kind, now_ms])?;
    }
    Ok(())
}

fn open_connection(path: &Path) -> Result<Connection, ControlError> {
    let connection = Connection::open(path)
        .map_err(|error| ControlError(format!("Cannot open the control database: {error}")))?;
    connection
        .busy_timeout(std::time::Duration::from_secs(5))
        .map_err(|error| ControlError(format!("Cannot set the control busy timeout: {error}")))?;
    connection
        .pragma_update(None, "foreign_keys", "ON")
        .map_err(|error| ControlError(format!("Cannot enable control foreign keys: {error}")))?;
    connection
        .pragma_update(None, "secure_delete", "ON")
        .map_err(|error| ControlError(format!("Cannot enable control secure delete: {error}")))?;
    Ok(connection)
}

fn initialize(path: &Path) -> Result<(), ControlError> {
    initialize_for_version(path, CONTROL_SCHEMA_VERSION)
}

fn initialize_for_version(path: &Path, supported_version: i64) -> Result<(), ControlError> {
    let mut connection = open_connection(path)?;
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .map_err(|error| ControlError(format!("Cannot set the control journal mode: {error}")))?;
    connection
        .pragma_update(None, "synchronous", "FULL")
        .map_err(|error| {
            ControlError(format!("Cannot set the control synchronous mode: {error}"))
        })?;
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|error| {
            ControlError(format!("Cannot read the control schema version: {error}"))
        })?;
    if version > supported_version {
        return Err(ControlError(format!(
            "Control database schema version {version} is newer than this EggUI binary (supports up to {supported_version})."
        )));
    }
    if version < supported_version {
        connection.pragma_update(None, "foreign_keys", "OFF")?;
        let transaction = connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|error| {
                ControlError(format!("Cannot begin the control migration: {error}"))
            })?;
        if version < 1 {
            transaction
                .execute_batch(include_str!("../migrations/0001_control.sql"))
                .map_err(|error| ControlError(format!("Control migration failed: {error}")))?;
        }
        if version < 2 {
            let data_dir = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .to_string_lossy();
            let sql_literal = sql_string_literal(&data_dir);
            let migration = include_str!("../migrations/0002_control.sql")
                .replace("__DATA_DIR_SQL_LITERAL__", &sql_literal);
            transaction
                .execute_batch(&migration)
                .map_err(|error| ControlError(format!("Control migration failed: {error}")))?;
        }
        if version < 3 && supported_version >= 3 {
            transaction
                .execute_batch(include_str!("../migrations/0003_control.sql"))
                .map_err(|error| ControlError(format!("Control migration failed: {error}")))?;
        }
        if version < 4 && supported_version >= 4 {
            transaction
                .execute_batch(include_str!("../migrations/0004_control.sql"))
                .map_err(|error| ControlError(format!("Control migration failed: {error}")))?;
        }
        if version < 5 && supported_version >= 5 {
            transaction
                .execute_batch(include_str!("../migrations/0005_control.sql"))
                .map_err(|error| ControlError(format!("Control migration failed: {error}")))?;
        }
        if version < 6 && supported_version >= 6 {
            transaction
                .execute_batch(include_str!("../migrations/0006_control.sql"))
                .map_err(|error| ControlError(format!("Control migration failed: {error}")))?;
        }
        transaction.commit().map_err(|error| {
            ControlError(format!("Cannot commit the control migration: {error}"))
        })?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        let violations: i64 =
            connection.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })?;
        if violations != 0 {
            return Err(ControlError(
                "Control migration left foreign-key violations.".into(),
            ));
        }
    }
    Ok(())
}

fn sql_string_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn ensure_private_dir(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        std::fs::create_dir_all(path)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(path)?.permissions();
        permissions.set_mode(0o700);
        std::fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

fn set_private_file(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if path.exists() {
            let mut permissions = std::fs::metadata(path)?.permissions();
            permissions.set_mode(0o600);
            std::fs::set_permissions(path, permissions)?;
        }
    }
    Ok(())
}

/// The current time in milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn store() -> (ControlStore, tempfile::TempDir) {
        let directory = tempfile::tempdir().unwrap();
        let store = ControlStore::open(directory.path().join("control.sqlite3"))
            .await
            .unwrap();
        (store, directory)
    }

    fn account(username: &str, hash: &str) -> Account {
        let now = now_ms();
        Account {
            id: format!("id-{username}"),
            username: username.to_owned(),
            display_name: username.to_owned(),
            password_hash: hash.to_owned(),
            role: "admin".into(),
            role_id: "admin".into(),
            state: "active".into(),
            data_root: String::new(),
            disabled_at_ms: None,
            must_change_password: true,
            created_at_ms: now,
            updated_at_ms: now,
            last_login_at_ms: None,
        }
    }

    #[tokio::test]
    async fn a_tick_claims_only_due_rows_and_an_expired_lease_is_reclaimable() {
        let (store, _directory) = store().await;
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        store
            .insert_account(&account("beta", "hash"))
            .await
            .unwrap();
        let now = now_ms();
        // Only alpha is due; beta is parked a day out.
        store
            .upsert_schedule("id-alpha", "tasks", now - 1, now)
            .await
            .unwrap();
        store
            .upsert_schedule("id-beta", "tasks", now + 86_400_000, now)
            .await
            .unwrap();

        let claimed = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-a".into(),
                now,
                now + 60_000,
                10,
            )
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].account_id, "id-alpha");

        // A second tick cannot claim the same row while its lease is live, so the
        // same occurrence is never claimed twice.
        let second = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-b".into(),
                now + 1,
                now + 60_001,
                10,
            )
            .await
            .unwrap();
        assert!(second.is_empty());

        // After the lease expires a crashed owner's row is claimable again.
        let expired = now + 60_001;
        let third = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-b".into(),
                expired,
                expired + 60_000,
                10,
            )
            .await
            .unwrap();
        assert_eq!(third.len(), 1);
        assert_eq!(third[0].account_id, "id-alpha");
    }

    #[tokio::test]
    async fn advancing_clears_the_lease_and_a_stale_owner_cannot_advance_it() {
        let (store, _directory) = store().await;
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        let now = now_ms();
        store
            .upsert_schedule("id-alpha", "tasks", now - 1, now)
            .await
            .unwrap();
        let claimed = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-a".into(),
                now,
                now + 60_000,
                10,
            )
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);

        assert!(
            store
                .advance_schedule("id-alpha", "tasks", "owner-a", now + 3_600_000, now)
                .await
                .unwrap()
        );
        // A stale owner whose lease is gone cannot advance the row a second time.
        assert!(
            !store
                .advance_schedule("id-alpha", "tasks", "owner-a", now + 7_200_000, now)
                .await
                .unwrap()
        );

        // The advanced row is no longer due, so the next tick claims nothing.
        let next = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-b".into(),
                now + 1,
                now + 60_001,
                10,
            )
            .await
            .unwrap();
        assert!(next.is_empty());
    }

    #[tokio::test]
    async fn a_failed_tick_releases_its_lease_and_is_retried_immediately() {
        let (store, _directory) = store().await;
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        let now = now_ms();
        store
            .upsert_schedule("id-alpha", "tasks", now - 1, now)
            .await
            .unwrap();
        store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-a".into(),
                now,
                now + 60_000,
                10,
            )
            .await
            .unwrap();
        assert!(
            store
                .release_schedule("id-alpha", "tasks", "owner-a", now)
                .await
                .unwrap()
        );
        let retried = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-b".into(),
                now + 1,
                now + 60_001,
                10,
            )
            .await
            .unwrap();
        assert_eq!(retried.len(), 1);
    }

    #[tokio::test]
    async fn a_new_account_is_seeded_with_one_due_row_per_kind_and_reseeding_keeps_it() {
        let (store, _directory) = store().await;
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        let now = now_ms();
        let kinds = SCHEDULE_KINDS
            .iter()
            .map(|kind| kind.to_string())
            .collect::<Vec<_>>();
        let all = store
            .claim_due_schedules(kinds, "owner-a".into(), now + 1, now + 60_001, 32)
            .await
            .unwrap();
        assert_eq!(all.len(), 6);
        for row in &all {
            store
                .release_schedule(&row.account_id, &row.kind, "owner-a", now)
                .await
                .unwrap();
        }

        // Re-seeding must not move an existing due instant, or the seeding pass
        // would re-run work that is already scheduled.
        store
            .upsert_schedule("id-alpha", "tasks", now + 86_400_000, now)
            .await
            .unwrap();
        store.seed_account_schedules("id-alpha", now).await.unwrap();
        let due = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-b".into(),
                now + 1,
                now + 60_001,
                10,
            )
            .await
            .unwrap();
        assert!(due.is_empty());
    }

    #[tokio::test]
    async fn a_disabled_account_is_skipped_without_starving_the_others() {
        let (store, _directory) = store().await;
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        let mut disabled = account("beta", "hash");
        disabled.state = "disabled".into();
        disabled.disabled_at_ms = Some(now_ms());
        store.insert_account(&disabled).await.unwrap();
        let now = now_ms();
        let claimed = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-a".into(),
                now + 1,
                now + 60_001,
                10,
            )
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].account_id, "id-alpha");
    }

    #[tokio::test]
    async fn content_schema_counts_separate_current_lagging_and_unknown() {
        let (store, _directory) = store().await;
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        store
            .insert_account(&account("beta", "hash"))
            .await
            .unwrap();
        store
            .insert_account(&account("gamma", "hash"))
            .await
            .unwrap();

        // Nothing has been opened, so all three are unknown rather than lagging.
        assert_eq!(
            store.content_schema_counts(23).await.unwrap(),
            ContentSchemaCounts {
                current: 0,
                lagging: 0,
                unknown: 3
            }
        );

        store
            .record_content_schema("id-alpha", 23, now_ms())
            .await
            .unwrap();
        store
            .record_content_schema("id-beta", 22, now_ms())
            .await
            .unwrap();
        assert_eq!(
            store.content_schema_counts(23).await.unwrap(),
            ContentSchemaCounts {
                current: 1,
                lagging: 1,
                unknown: 1
            }
        );

        let lagging = store.lagging_content_accounts(23).await.unwrap();
        assert_eq!(lagging.len(), 1);
        assert_eq!(lagging[0].username, "beta");
        assert_eq!(lagging[0].content_schema_version, 22);
    }

    #[tokio::test]
    async fn a_fresh_database_has_no_accounts_and_reports_its_schema_version() {
        let (store, _directory) = store().await;
        assert_eq!(store.account_count().await.unwrap(), 0);
        assert_eq!(
            store.schema_version().await.unwrap(),
            CONTROL_SCHEMA_VERSION
        );
        let connection = Connection::open(store.path().expect("a sqlite fixture")).unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, CONTROL_SCHEMA_VERSION);
    }

    #[tokio::test]
    async fn an_account_round_trips_and_is_found_by_username_and_id() {
        let (store, _directory) = store().await;
        let hash = password::hash_password("admin").unwrap();
        let mut account = account("admin", &hash);
        account.data_root = "configured/admin-root".into();
        store.insert_account(&account).await.unwrap();
        assert_eq!(store.account_count().await.unwrap(), 1);
        let found = store.account_by_username("admin").await.unwrap().unwrap();
        assert_eq!(found.id, "id-admin");
        assert!(found.must_change_password);
        assert_eq!(found.role, "admin");
        assert_eq!(found.data_root, "configured/admin-root");
        assert_eq!(found.disabled_at_ms, None);
        let by_id = store.account_by_id("id-admin").await.unwrap().unwrap();
        assert_eq!(by_id.username, "admin");
        assert!(
            store
                .account_by_username("missing")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn a_duplicate_username_is_refused() {
        let (store, _directory) = store().await;
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        let second = store.insert_account(&account("admin", &hash)).await;
        assert!(second.is_err());
    }

    #[tokio::test]
    async fn schema_six_creates_the_epoch_lease_and_bucket_tables() {
        let (store, _directory) = store().await;
        let connection = Connection::open(store.path().expect("a sqlite fixture")).unwrap();
        let epoch: i64 = connection
            .query_row("SELECT epoch FROM session_epoch WHERE id = 1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(epoch, 0, "a fresh control plane starts at epoch zero");
        for table in ["stream_leases", "rate_buckets"] {
            let found: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(found, 1, "schema 6 should create {table}");
        }
    }

    /// One account with `count` live sessions, and the epoch they start at.
    async fn sessions(store: &ControlStore, count: usize) {
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        let now = now_ms();
        for index in 0..count {
            store
                .insert_session(&Session {
                    id: format!("session-{index}"),
                    account_id: "id-admin".into(),
                    token_hash: format!("hash-{index}"),
                    created_at_ms: now + index as i64,
                    last_seen_at_ms: now,
                    expires_at_ms: now + 60_000,
                    revoked_at_ms: None,
                    user_agent: None,
                    source_addr: None,
                })
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn a_revocation_moves_the_session_epoch_once() {
        let (store, _directory) = store().await;
        sessions(&store, 3).await;
        assert_eq!(store.session_epoch().await.unwrap(), 0);
        // Revoking a session that is already revoked is not a new fact, so
        // it does not clear every other node's cache.
        store.revoke_session("session-0", 10).await.unwrap();
        assert_eq!(store.session_epoch().await.unwrap(), 1);
        store.revoke_session("session-0", 11).await.unwrap();
        assert_eq!(store.session_epoch().await.unwrap(), 1);
        assert_eq!(
            store
                .revoke_other_sessions("id-admin", Some("session-2"), 20)
                .await
                .unwrap(),
            1
        );
        assert_eq!(store.session_epoch().await.unwrap(), 2);
        assert!(
            store
                .logout_session_audited("session-2", Some("id-admin"), None, 30)
                .await
                .unwrap()
        );
        assert_eq!(store.session_epoch().await.unwrap(), 3);
        store.bump_session_epoch().await.unwrap();
        assert_eq!(store.session_epoch().await.unwrap(), 4);
    }

    #[tokio::test]
    async fn the_epoch_is_at_zero_on_a_fresh_control_plane() {
        let (store, _directory) = store().await;
        assert_eq!(store.session_epoch().await.unwrap(), 0);
    }

    #[tokio::test]
    async fn the_bucket_allows_the_burst_then_refuses_and_refills() {
        let (store, _directory) = store().await;
        assert!(
            store
                .charge_rate_bucket("account:a", 60, 2, 1_000)
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            store
                .charge_rate_bucket("account:a", 60, 2, 1_000)
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(
            store
                .charge_rate_bucket("account:a", 60, 2, 1_000)
                .await
                .unwrap(),
            None
        );
        // Sixty requests a minute is one a second, and the burst is two.
        assert_eq!(
            store
                .charge_rate_bucket("account:a", 60, 2, 1_500)
                .await
                .unwrap(),
            None
        );
        assert!(
            store
                .charge_rate_bucket("account:a", 60, 2, 2_000)
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(
            store
                .charge_rate_bucket("account:a", 60, 2, 2_000)
                .await
                .unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn the_stream_cap_counts_nodes_and_a_killed_nodes_lease_expires() {
        let (store, _directory) = store().await;
        sessions(&store, 0).await;
        assert!(
            store
                .acquire_stream_lease("id-admin", "node-a", 2, 30_000, 1_000)
                .await
                .unwrap()
        );
        assert!(
            store
                .acquire_stream_lease("id-admin", "node-b", 2, 60_000, 1_000)
                .await
                .unwrap()
        );
        assert!(
            !store
                .acquire_stream_lease("id-admin", "node-a", 2, 30_000, 1_000)
                .await
                .unwrap(),
            "the third stream exceeds the installation cap of two"
        );
        // node-a is killed at the first instant and never heartbeats, while
        // node-b's lease is renewed past it: at 30_001 only node-a's slot is
        // reaped, so a third node takes the freed slot and only that one.
        assert!(
            store
                .acquire_stream_lease("id-admin", "node-c", 2, 61_000, 30_001)
                .await
                .unwrap(),
            "the killed node's slot expired, so a third is inside the cap"
        );
        assert!(
            !store
                .acquire_stream_lease("id-admin", "node-c", 2, 61_000, 30_001)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn the_heartbeat_extends_this_nodes_leases_and_reaps_expired_rows() {
        let (store, _directory) = store().await;
        sessions(&store, 0).await;
        assert!(
            store
                .acquire_stream_lease("id-admin", "node-a", 1, 31_000, 1_000)
                .await
                .unwrap()
        );
        assert_eq!(
            store
                .heartbeat_stream_leases("node-a", 46_000, 16_000)
                .await
                .unwrap(),
            1
        );
        assert!(
            !store
                .acquire_stream_lease("id-admin", "node-b", 1, 32_000, 31_500)
                .await
                .unwrap(),
            "the heartbeated lease is still live"
        );
        // The heartbeat is missed past the lease, so the row is reaped.
        assert_eq!(
            store
                .heartbeat_stream_leases("node-a", 62_000, 47_000)
                .await
                .unwrap(),
            0
        );
        assert!(
            store
                .acquire_stream_lease("id-admin", "node-b", 1, 62_000, 47_000)
                .await
                .unwrap(),
            "a missed heartbeat frees the slot"
        );
    }

    #[tokio::test]
    async fn a_newer_control_database_is_refused() {
        let (store, directory) = store().await;
        drop(store);
        let path = directory.path().join("control.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection
            .pragma_update(None, "user_version", CONTROL_SCHEMA_VERSION + 1)
            .unwrap();
        drop(connection);
        let refused = ControlStore::open(path).await.unwrap_err();
        assert!(refused.to_string().contains("newer"));
        assert!(refused.to_string().contains("schema version 7"));
        assert!(refused.to_string().contains("supports up to 6"));
    }

    #[tokio::test]
    async fn schema_one_control_database_migrates_preserving_rows_and_backfilling_roots() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("control.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(include_str!("../migrations/0001_control.sql"))
            .unwrap();
        connection
            .execute_batch(
                "INSERT INTO accounts(id, username, display_name, password_hash, role, state, must_change_password, created_at_ms, updated_at_ms, last_login_at_ms) VALUES ('id-one','one','One','hash','admin','active',0,10,10,NULL), ('id-two','two','Two','hash','user','active',0,20,20,NULL);
                 INSERT INTO sessions(id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr) VALUES ('session-one','id-one','token-one',10,10,100,NULL,NULL,NULL);
                 INSERT INTO server_settings(key, value) VALUES ('public_url','https://example.test');
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        drop(connection);

        let store = ControlStore::open(&path).await.unwrap();
        let accounts = store.list_accounts().await.unwrap();
        assert_eq!(accounts.len(), 2);
        assert_eq!(
            accounts[0].data_root,
            default_data_root(directory.path(), "id-one")
        );
        assert_eq!(
            accounts[1].data_root,
            default_data_root(directory.path(), "id-two")
        );
        assert_eq!(accounts[0].disabled_at_ms, None);

        let connection = Connection::open(&path).unwrap();
        let columns: Vec<String> = connection
            .prepare("PRAGMA table_info(accounts)")
            .unwrap()
            .query_map([], |row| row.get(1))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(columns.iter().any(|column| column == "data_root"));
        assert!(columns.iter().any(|column| column == "disabled_at_ms"));
        let index_count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'accounts_data_root'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(index_count, 1);
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, CONTROL_SCHEMA_VERSION);
        let sessions: i64 = connection
            .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(sessions, 1);
        assert_eq!(
            store.server_setting("public_url").await.unwrap().as_deref(),
            Some("https://example.test")
        );
    }

    #[tokio::test]
    async fn account_roots_and_disable_state_round_trip_and_filter_service_accounts() {
        let (store, directory) = store().await;
        let hash = password::hash_password("account password").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        store.insert_account(&account("user", &hash)).await.unwrap();

        let initial = store.account_by_id("id-admin").await.unwrap().unwrap();
        assert_eq!(
            initial.data_root,
            default_data_root(directory.path(), "id-admin")
        );
        store
            .set_data_root("id-admin", "/custom/accounts/admin")
            .await
            .unwrap();
        assert_eq!(
            store
                .account_by_username("admin")
                .await
                .unwrap()
                .unwrap()
                .data_root,
            "/custom/accounts/admin"
        );
        assert!(store.set_data_root("id-admin", "").await.is_err());
        assert!(store.set_data_root("missing", "/new/root").await.is_err());

        store.set_disabled_at("id-admin", Some(123)).await.unwrap();
        assert_eq!(
            store
                .account_by_id("id-admin")
                .await
                .unwrap()
                .unwrap()
                .disabled_at_ms,
            Some(123)
        );
        let serviceable = store.accounts_to_service().await.unwrap();
        assert_eq!(serviceable.len(), 1);
        assert_eq!(serviceable[0].id, "id-user");

        store.set_disabled_at("id-admin", None).await.unwrap();
        store.set_state("id-admin", "disabled", 200).await.unwrap();
        let disabled = store.account_by_id("id-admin").await.unwrap().unwrap();
        assert_eq!(disabled.state, "disabled");
        assert_eq!(disabled.disabled_at_ms, Some(200));
        assert_eq!(store.accounts_to_service().await.unwrap().len(), 1);

        store.set_state("id-admin", "active", 300).await.unwrap();
        let active = store.account_by_id("id-admin").await.unwrap().unwrap();
        assert_eq!(active.state, "active");
        assert_eq!(active.disabled_at_ms, None);
        assert_eq!(store.accounts_to_service().await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_session_round_trips_by_token_hash_and_can_be_revoked() {
        let (store, _directory) = store().await;
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        let now = now_ms();
        let token = token::generate_session_token();
        let session = Session {
            id: "session-1".into(),
            account_id: "id-admin".into(),
            token_hash: token::hash_session_token(&token),
            created_at_ms: now,
            last_seen_at_ms: now,
            expires_at_ms: now + 60_000,
            revoked_at_ms: None,
            user_agent: Some("test".into()),
            source_addr: Some("127.0.0.1".into()),
        };
        store.insert_session(&session).await.unwrap();
        let found = store
            .session_by_token_hash(&session.token_hash)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found.id, "session-1");
        assert_eq!(found.account_id, "id-admin");
        assert_eq!(store.active_session_count("id-admin").await.unwrap(), 1);
        store.revoke_session("session-1", now).await.unwrap();
        let revoked = store
            .session_by_token_hash(&session.token_hash)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(revoked.revoked_at_ms, Some(now));
        assert_eq!(store.active_session_count("id-admin").await.unwrap(), 0);
    }

    #[tokio::test]
    async fn revoking_other_sessions_keeps_the_named_one() {
        let (store, _directory) = store().await;
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        let now = now_ms();
        for index in 0..3 {
            let token = token::generate_session_token();
            store
                .insert_session(&Session {
                    id: format!("session-{index}"),
                    account_id: "id-admin".into(),
                    token_hash: token::hash_session_token(&token),
                    created_at_ms: now + index,
                    last_seen_at_ms: now,
                    expires_at_ms: now + 60_000,
                    revoked_at_ms: None,
                    user_agent: None,
                    source_addr: None,
                })
                .await
                .unwrap();
        }
        let revoked = store
            .revoke_other_sessions("id-admin", Some("session-1"), now)
            .await
            .unwrap();
        assert_eq!(revoked, 2);
        assert_eq!(store.active_session_count("id-admin").await.unwrap(), 1);
    }

    #[tokio::test]
    async fn expired_sessions_are_removed() {
        let (store, _directory) = store().await;
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        let now = now_ms();
        let token = token::generate_session_token();
        store
            .insert_session(&Session {
                id: "session-old".into(),
                account_id: "id-admin".into(),
                token_hash: token::hash_session_token(&token),
                created_at_ms: now,
                last_seen_at_ms: now,
                expires_at_ms: now - 1,
                revoked_at_ms: None,
                user_agent: None,
                source_addr: None,
            })
            .await
            .unwrap();
        assert_eq!(store.delete_expired_sessions(now).await.unwrap(), 1);
        assert_eq!(store.active_session_count("id-admin").await.unwrap(), 0);
    }

    #[tokio::test]
    async fn the_oldest_sessions_are_listed_first_for_the_session_cap() {
        let (store, _directory) = store().await;
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        let now = now_ms();
        for index in 0..3 {
            let token = token::generate_session_token();
            store
                .insert_session(&Session {
                    id: format!("session-{index}"),
                    account_id: "id-admin".into(),
                    token_hash: token::hash_session_token(&token),
                    created_at_ms: now + index,
                    last_seen_at_ms: now,
                    expires_at_ms: now + 60_000,
                    revoked_at_ms: None,
                    user_agent: None,
                    source_addr: None,
                })
                .await
                .unwrap();
        }
        let oldest = store.oldest_live_sessions("id-admin", 2).await.unwrap();
        assert_eq!(oldest.len(), 2);
        assert_eq!(oldest[0].id, "session-0");
        assert_eq!(oldest[1].id, "session-1");
    }

    #[tokio::test]
    async fn server_settings_round_trip() {
        let (store, _directory) = store().await;
        assert_eq!(store.server_setting("public_url").await.unwrap(), None);
        store
            .set_server_setting("public_url", "https://eggui.example")
            .await
            .unwrap();
        assert_eq!(
            store.server_setting("public_url").await.unwrap().as_deref(),
            Some("https://eggui.example")
        );
        store
            .set_server_setting("public_url", "https://other.example")
            .await
            .unwrap();
        assert_eq!(
            store.server_setting("public_url").await.unwrap().as_deref(),
            Some("https://other.example")
        );
    }

    #[tokio::test]
    async fn a_password_hash_is_argon2id_and_verifies_only_the_right_password() {
        let hash = password::hash_password("correct horse battery").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(password::verify_password(&hash, "correct horse battery"));
        assert!(!password::verify_password(&hash, "wrong horse battery"));
        assert!(!password::verify_password(
            "not-a-hash",
            "correct horse battery"
        ));
    }

    #[test]
    fn two_hashes_of_the_same_password_differ_by_salt() {
        let first = password::hash_password("same").unwrap();
        let second = password::hash_password("same").unwrap();
        assert_ne!(first, second);
        assert!(password::verify_password(&first, "same"));
        assert!(password::verify_password(&second, "same"));
    }

    #[test]
    fn a_session_token_is_random_and_only_its_hash_is_stored() {
        let first = token::generate_session_token();
        let second = token::generate_session_token();
        assert_ne!(first, second);
        assert_eq!(first.len(), 64);
        assert!(first.chars().all(|value| value.is_ascii_hexdigit()));
        let hash = token::hash_session_token(&first);
        assert_eq!(hash.len(), 64);
        assert_ne!(hash, first);
        assert_eq!(hash, token::hash_session_token(&first));
    }

    #[test]
    fn schema_six_is_refused_by_a_version_two_binary() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("control.sqlite3");
        let _store = ControlStore::open_sync(path.clone()).unwrap();
        let refused = initialize_for_version(&path, 2).unwrap_err();
        assert!(refused.to_string().contains("schema version 6"));
        assert!(refused.to_string().contains("supports up to 2"));
    }

    #[tokio::test]
    async fn schema_two_migration_preserves_account_roles_and_sessions() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("control.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(include_str!("../migrations/0001_control.sql"))
            .unwrap();
        let data_dir = directory.path().to_string_lossy();
        let migration = include_str!("../migrations/0002_control.sql")
            .replace("__DATA_DIR_SQL_LITERAL__", &sql_string_literal(&data_dir));
        connection.execute_batch(&migration).unwrap();
        connection.execute_batch("INSERT INTO accounts(id,username,display_name,password_hash,role,state,must_change_password,created_at_ms,updated_at_ms,last_login_at_ms,data_root,disabled_at_ms) VALUES ('id-admin','admin','Admin','hash','admin','active',0,10,10,NULL,'/admin',NULL),('id-user','user','User','hash','user','active',0,20,20,NULL,'/user',NULL); INSERT INTO sessions(id,account_id,token_hash,created_at_ms,last_seen_at_ms,expires_at_ms,revoked_at_ms,user_agent,source_addr) VALUES('session-one','id-admin','opaque-hash',10,10,100,NULL,NULL,NULL);").unwrap();
        drop(connection);
        let store = ControlStore::open_sync(path.clone()).unwrap();
        let accounts = store.list_accounts().await.unwrap();
        let admin = accounts
            .iter()
            .find(|account| account.id == "id-admin")
            .unwrap();
        let user = accounts
            .iter()
            .find(|account| account.id == "id-user")
            .unwrap();
        assert_eq!(
            (admin.role.as_str(), admin.role_id.as_str()),
            ("admin", "admin")
        );
        // The migrated administrator keeps the effective permissions of the
        // builtin role, not an empty set: the console reads them per request.
        let admin_permissions = store.permissions_for_account(&admin.id).await.unwrap();
        assert!(
            admin_permissions
                .iter()
                .any(|value| value == "accounts.read"),
            "the migrated administrator lost the accounts permission: {admin_permissions:?}"
        );
        assert!(
            admin_permissions.iter().any(|value| value == "server.read"),
            "the migrated administrator lost the server permission: {admin_permissions:?}"
        );
        assert_eq!(
            (user.role.as_str(), user.role_id.as_str()),
            ("user", "user")
        );
        let session_count: i64 = Connection::open(&path)
            .unwrap()
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(session_count, 1);
        let columns: Vec<String> = Connection::open(&path)
            .unwrap()
            .prepare("PRAGMA table_info(accounts)")
            .unwrap()
            .query_map([], |r| r.get(1))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(!columns.iter().any(|column| column == "role"));
        assert!(columns.iter().any(|column| column == "role_id"));
    }

    #[tokio::test]
    async fn builtin_roles_are_seeded_with_explicit_permission_sets() {
        let (store, _directory) = store().await;
        let roles = store.list_roles().await.unwrap();
        let admin = roles.iter().find(|role| role.name == "admin").unwrap();
        let user = roles.iter().find(|role| role.name == "user").unwrap();
        assert!(admin.builtin);
        assert!(admin.permissions.contains(&"accounts.read".to_owned()));
        assert_eq!(admin.permissions.len(), 22);
        assert!(user.builtin);
        assert_eq!(user.permissions.len(), 10);
        assert!(!user.permissions.contains(&"accounts.read".to_owned()));
    }

    #[tokio::test]
    async fn the_last_enabled_admin_cannot_be_demoted_or_disabled() {
        let (store, _directory) = store().await;
        store
            .insert_account(&account("admin", "test-hash"))
            .await
            .unwrap();
        let demote = store
            .update_account_audited("id-admin", Some("user"), None, None, None, now_ms())
            .await;
        assert_eq!(demote.unwrap_err().0, "last_admin");
        let disable = store
            .update_account_audited("id-admin", None, Some("disabled"), None, None, now_ms())
            .await;
        assert_eq!(disable.unwrap_err().0, "last_admin");
        let admin = store.account_by_id("id-admin").await.unwrap().unwrap();
        assert_eq!(
            (admin.role.as_str(), admin.state.as_str()),
            ("admin", "active")
        );
    }

    #[tokio::test]
    async fn stale_role_updates_are_rejected_without_changing_the_role() {
        let (store, _directory) = store().await;
        let now = now_ms();
        let role = Role {
            id: "role-custom".into(),
            name: "custom".into(),
            builtin: false,
            permissions: vec!["chat.use".into()],
            created_at_ms: now,
            updated_at_ms: now,
            member_count: 0,
        };
        store.create_role(role, None, None).await.unwrap();
        let result = store
            .update_role(
                "role-custom",
                "renamed",
                vec!["chat.use".into()],
                now - 1,
                now + 1,
                None,
                None,
            )
            .await;
        assert_eq!(result.unwrap_err().0, "conflict");
        let current = store
            .list_roles()
            .await
            .unwrap()
            .into_iter()
            .find(|role| role.id == "role-custom")
            .unwrap();
        assert_eq!(current.name, "custom");
        assert_eq!(current.updated_at_ms, now);
    }

    #[tokio::test]
    async fn audited_admin_transitions_are_recorded_without_credentials() {
        let (store, _directory) = store().await;
        let actor = account("admin", "stored-admin-hash");
        store.insert_account(&actor).await.unwrap();
        let mut worker = account("worker", "worker-password-hash");
        worker.role = "user".into();
        worker.role_id = "user".into();
        store
            .insert_account_audited(&worker, Some(&actor.id), Some("192.0.2.4"))
            .await
            .unwrap();
        let now = now_ms();
        let role = Role {
            id: "role-custom".into(),
            name: "custom".into(),
            builtin: false,
            permissions: vec!["chat.use".into()],
            created_at_ms: now,
            updated_at_ms: now,
            member_count: 0,
        };
        store
            .create_role(role, Some(&actor.id), Some("192.0.2.4"))
            .await
            .unwrap();
        store
            .update_role(
                "role-custom",
                "custom",
                vec!["chat.use".into()],
                now,
                now + 1,
                Some(&actor.id),
                Some("192.0.2.4"),
            )
            .await
            .unwrap();
        store
            .update_account_audited(
                "id-worker",
                Some("custom"),
                Some("disabled"),
                Some(&actor.id),
                Some("192.0.2.4"),
                now + 2,
            )
            .await
            .unwrap();
        store
            .reset_password_audited(
                "id-worker",
                "replacement-password-hash",
                Some(&actor.id),
                Some("192.0.2.4"),
                now + 3,
            )
            .await
            .unwrap();
        store
            .set_server_setting_audited(
                "registration_policy",
                "closed",
                Some(&actor.id),
                Some("192.0.2.4"),
                now + 4,
            )
            .await
            .unwrap();
        let session = Session {
            id: "session-audit".into(),
            account_id: actor.id.clone(),
            token_hash: "secret-session-token-hash".into(),
            created_at_ms: now + 5,
            last_seen_at_ms: now + 5,
            expires_at_ms: now + 60_000,
            revoked_at_ms: None,
            user_agent: Some("test-agent".into()),
            source_addr: Some("192.0.2.4".into()),
        };
        store
            .insert_session_audited(&session, Some("192.0.2.4"))
            .await
            .unwrap();
        store
            .logout_session_audited(&session.id, Some(&actor.id), Some("192.0.2.4"), now + 6)
            .await
            .unwrap();
        let rows = store.list_audit(None, None, None, 500).await.unwrap();
        let actions: Vec<_> = rows.iter().map(|row| row.action.as_str()).collect();
        for action in [
            "account.create",
            "role.create",
            "role.update",
            "account.disable",
            "password.reset",
            "server.settings.write",
            "login",
            "logout",
        ] {
            assert!(
                actions.contains(&action),
                "missing audit action {action:?}: {actions:?}"
            );
        }
        assert!(
            rows.iter()
                .all(|row| row.actor_account_id.as_deref() == Some(actor.id.as_str()))
        );
        assert!(
            rows.iter()
                .all(|row| row.source_addr.as_deref() == Some("192.0.2.4"))
        );
        for row in rows {
            let detail = row.detail_json.unwrap_or_default();
            assert!(!detail.contains("stored-admin-hash"));
            assert!(!detail.contains("worker-password-hash"));
            assert!(!detail.contains("replacement-password-hash"));
            assert!(!detail.contains("secret-session-token-hash"));
        }
    }

    #[tokio::test]
    async fn a_role_with_an_unknown_permission_name_is_refused() {
        let (store, _directory) = store().await;
        let now = now_ms();
        let result = store
            .create_role(
                Role {
                    id: "role-custom".into(),
                    name: "custom".into(),
                    builtin: false,
                    permissions: vec!["not.a.permission".into()],
                    created_at_ms: now,
                    updated_at_ms: now,
                    member_count: 0,
                },
                None,
                None,
            )
            .await;
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("unknown_permission")
        );
    }
}
