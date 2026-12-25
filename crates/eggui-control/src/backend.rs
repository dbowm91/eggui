//! The control-plane store: one contract over two backends.
//!
//! ADR-0046 decision 1 makes the backend a choice. A self-hosted installation
//! keeps one SQLite file per host and needs no database server; a multi-node
//! installation shares one Postgres database so every node authenticates the
//! same account and enforces the same limits. Both backends implement the same
//! contract, so every caller is written against `ControlStore` and never learns
//! which backend it reached.
//!
//! The inner type is an enum rather than a trait object on purpose: the
//! contract is fixed when the crate is compiled, and dynamic dispatch would buy
//! an allocation and nothing else.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::{
    Account, AccountLease, AccountMove, AccountPlacement, AttachmentObject, AuditEntry,
    ContentSchemaCounts, ControlBackend, ControlError, ControlPage, DueSchedule,
    LaggingContentAccount, Node, QueueDepth, Role, Session, SqliteControl, WorkItem,
    WorkItemFilter,
    config::ControlConfig,
    postgres::PostgresControl,
    provider_access::{AccountQuota, GlobalProvider, ProviderAccessRefusal, ProviderGrant},
};

/// The control-plane store on whichever backend this node is configured for.
#[derive(Debug, Clone)]
pub struct ControlStore {
    inner: Inner,
}

#[derive(Debug, Clone)]
enum Inner {
    Sqlite(SqliteControl),
    Postgres(PostgresControl),
}

fn encode_cursor_hex(value: &str) -> String {
    value
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn decode_cursor_hex(value: &str) -> Result<String, ControlError> {
    if value.len() % 2 != 0 || value.len() > 8192 {
        return Err(ControlError("invalid_cursor".into()));
    }
    let bytes = value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let high = (pair[0] as char).to_digit(16);
            let low = (pair[1] as char).to_digit(16);
            match (high, low) {
                (Some(high), Some(low)) => Ok(((high << 4) | low) as u8),
                _ => Err(ControlError("invalid_cursor".into())),
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    String::from_utf8(bytes).map_err(|_| ControlError("invalid_cursor".into()))
}

fn decode_account_cursor(cursor: &str) -> Result<(i64, String), ControlError> {
    let value = cursor
        .strip_prefix("a1:")
        .ok_or_else(|| ControlError("invalid_cursor".into()))?;
    let (timestamp, id) = value
        .split_once(':')
        .ok_or_else(|| ControlError("invalid_cursor".into()))?;
    let timestamp = timestamp
        .parse()
        .map_err(|_| ControlError("invalid_cursor".into()))?;
    Ok((timestamp, decode_cursor_hex(id)?))
}

fn encode_account_cursor(created_at_ms: i64, id: &str) -> String {
    format!("a1:{created_at_ms}:{}", encode_cursor_hex(id))
}

fn decode_placement_cursor(cursor: &str) -> Result<String, ControlError> {
    decode_cursor_hex(
        cursor
            .strip_prefix("p1:")
            .ok_or_else(|| ControlError("invalid_cursor".into()))?,
    )
}

fn encode_placement_cursor(account_id: &str) -> String {
    format!("p1:{}", encode_cursor_hex(account_id))
}

/// Closed categories emitted by the control-store operation observer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlOperation {
    SessionLookup,
    AccountRead,
    PermissionsRead,
    PlacementRead,
    RateCharge,
    SessionTouch,
    NodeRead,
    WorkQueue,
}

static CONTROL_OPERATION_OBSERVER: std::sync::OnceLock<fn(ControlOperation)> =
    std::sync::OnceLock::new();

/// Install the process-wide observer used by the server metrics registry.
pub fn set_control_operation_observer(observer: fn(ControlOperation)) {
    let _ = CONTROL_OPERATION_OBSERVER.set(observer);
}

fn record_control_operation(operation: ControlOperation) {
    if let Some(observer) = CONTROL_OPERATION_OBSERVER.get() {
        observer(operation);
    }
}

impl ControlStore {
    /// Open the backend the configuration names.
    pub async fn open_configured(config: &ControlConfig) -> Result<Self, ControlError> {
        match config.backend {
            ControlBackend::Sqlite => Self::open(config.local_root.join("control.sqlite3")).await,
            ControlBackend::Postgres => Ok(Self::postgres(PostgresControl::connect(config).await?)),
        }
    }

    /// Wrap a SQLite control database, creating and migrating it if needed.
    ///
    /// This is the shipped single-host path, so it stays the constructor a
    /// caller reaches for when it has a data directory and no configuration.
    pub async fn open(path: impl Into<PathBuf>) -> Result<Self, ControlError> {
        Ok(Self::sqlite(SqliteControl::open(path).await?))
    }

    /// Wrap a SQLite control database from a synchronous context.
    pub fn open_sync(path: impl Into<PathBuf>) -> Result<Self, ControlError> {
        Ok(Self::sqlite(SqliteControl::open_sync(path)?))
    }

    /// Wrap an already-open SQLite backend.
    pub fn sqlite(control: SqliteControl) -> Self {
        Self {
            inner: Inner::Sqlite(control),
        }
    }

    /// Wrap an already-connected Postgres backend.
    pub fn postgres(control: PostgresControl) -> Self {
        Self {
            inner: Inner::Postgres(control),
        }
    }

    /// Which backend this store is on, for `readyz` and `doctor`.
    pub fn backend(&self) -> ControlBackend {
        match &self.inner {
            Inner::Sqlite(_) => ControlBackend::Sqlite,
            Inner::Postgres(_) => ControlBackend::Postgres,
        }
    }

    /// The configured upper bound on this process's control connections.
    pub fn connection_pool_size(&self) -> usize {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.connection_pool_size(),
            Inner::Postgres(postgres) => postgres.connection_pool_size(),
        }
    }

    /// The control database file, on the backend that has one.
    ///
    /// A Postgres control plane has no file, so this is `None` rather than a
    /// misleading path. Node-local files that must exist on both backends are
    /// under `local_root`.
    pub fn path(&self) -> Option<&Path> {
        match &self.inner {
            Inner::Sqlite(sqlite) => Some(sqlite.path()),
            Inner::Postgres(_) => None,
        }
    }

    /// The directory holding this node's local control files.
    ///
    /// Provider journals and their locks stay beside the node even when the
    /// control plane itself is shared, so this is the data directory on both
    /// backends.
    pub fn local_root(&self) -> &Path {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite
                .path()
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new(".")),
            Inner::Postgres(postgres) => postgres.local_root(),
        }
    }

    /// The control schema version this store is at.
    pub async fn schema_version(&self) -> Result<i64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.schema_version().await,
            Inner::Postgres(postgres) => postgres.schema_version().await,
        }
    }

    pub async fn account_count(&self) -> Result<i64, ControlError> {
        record_control_operation(ControlOperation::AccountRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.account_count().await,
            Inner::Postgres(postgres) => postgres.account_count().await,
        }
    }
    pub async fn accounts_after(
        &self,
        after_id: Option<String>,
        limit: usize,
    ) -> Result<Vec<Account>, ControlError> {
        record_control_operation(ControlOperation::AccountRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.accounts_after(after_id, limit).await,
            Inner::Postgres(postgres) => postgres.accounts_after(after_id, limit).await,
        }
    }
    pub async fn content_schema_of(&self, account_id: &str) -> Result<Option<i64>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.content_schema_of(account_id).await,
            Inner::Postgres(postgres) => postgres.content_schema_of(account_id).await,
        }
    }
    pub async fn record_content_schema(
        &self,
        account_id: &str,
        version: i64,
        checked_at_ms: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .record_content_schema(account_id, version, checked_at_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .record_content_schema(account_id, version, checked_at_ms)
                    .await
            }
        }
    }
    pub async fn content_schema_counts(
        &self,
        current: i64,
    ) -> Result<ContentSchemaCounts, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.content_schema_counts(current).await,
            Inner::Postgres(postgres) => postgres.content_schema_counts(current).await,
        }
    }
    pub async fn lagging_content_accounts(
        &self,
        current: i64,
    ) -> Result<Vec<LaggingContentAccount>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.lagging_content_accounts(current).await,
            Inner::Postgres(postgres) => postgres.lagging_content_accounts(current).await,
        }
    }
    pub async fn seed_account_schedules(
        &self,
        account_id: &str,
        now_ms: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.seed_account_schedules(account_id, now_ms).await,
            Inner::Postgres(postgres) => postgres.seed_account_schedules(account_id, now_ms).await,
        }
    }

    /// Seed schedule rows for account ids in bounded transactions.
    pub async fn seed_account_schedules_bulk(
        &self,
        account_ids: &[String],
        now_ms: i64,
    ) -> Result<(), ControlError> {
        for chunk in account_ids.chunks(500) {
            match &self.inner {
                Inner::Sqlite(sqlite) => sqlite.seed_account_schedules_bulk(chunk, now_ms).await?,
                Inner::Postgres(postgres) => {
                    postgres.seed_account_schedules_bulk(chunk, now_ms).await?
                }
            }
        }
        Ok(())
    }
    pub async fn accounts_without_schedule(&self, kind: &str) -> Result<Vec<String>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.accounts_without_schedule(kind).await,
            Inner::Postgres(postgres) => postgres.accounts_without_schedule(kind).await,
        }
    }
    pub async fn upsert_schedule(
        &self,
        account_id: &str,
        kind: &str,
        next_at_ms: i64,
        updated_at_ms: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .upsert_schedule(account_id, kind, next_at_ms, updated_at_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .upsert_schedule(account_id, kind, next_at_ms, updated_at_ms)
                    .await
            }
        }
    }
    pub async fn claim_due_schedules(
        &self,
        kinds: Vec<String>,
        owner: String,
        now_ms: i64,
        lease_until_ms: i64,
        limit: usize,
    ) -> Result<Vec<DueSchedule>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .claim_due_schedules(kinds, owner, now_ms, lease_until_ms, limit)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .claim_due_schedules(kinds, owner, now_ms, lease_until_ms, limit)
                    .await
            }
        }
    }
    pub async fn advance_schedule(
        &self,
        account_id: &str,
        kind: &str,
        owner: &str,
        next_at_ms: i64,
        updated_at_ms: i64,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .advance_schedule(account_id, kind, owner, next_at_ms, updated_at_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .advance_schedule(account_id, kind, owner, next_at_ms, updated_at_ms)
                    .await
            }
        }
    }
    pub async fn release_schedule(
        &self,
        account_id: &str,
        kind: &str,
        owner: &str,
        updated_at_ms: i64,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .release_schedule(account_id, kind, owner, updated_at_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .release_schedule(account_id, kind, owner, updated_at_ms)
                    .await
            }
        }
    }
    pub async fn list_accounts(&self) -> Result<Vec<Account>, ControlError> {
        record_control_operation(ControlOperation::AccountRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_accounts().await,
            Inner::Postgres(postgres) => postgres.list_accounts().await,
        }
    }

    /// Read one bounded account page ordered by `(created_at_ms, id)`.
    pub async fn list_accounts_page(
        &self,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<ControlPage<Account>, ControlError> {
        let limit = limit.clamp(1, 1000);
        let after = cursor.map(decode_account_cursor).transpose()?;
        record_control_operation(ControlOperation::AccountRead);
        let mut items = match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_accounts_page(limit, after).await?,
            Inner::Postgres(postgres) => postgres.list_accounts_page(limit, after).await?,
        };
        let has_more = items.len() > limit;
        if has_more {
            items.truncate(limit);
        }
        let next_cursor = if has_more {
            items
                .last()
                .map(|account| encode_account_cursor(account.created_at_ms, &account.id))
        } else {
            None
        };
        Ok(ControlPage { items, next_cursor })
    }
    pub async fn accounts_to_service(&self) -> Result<Vec<Account>, ControlError> {
        record_control_operation(ControlOperation::AccountRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.accounts_to_service().await,
            Inner::Postgres(postgres) => postgres.accounts_to_service().await,
        }
    }
    pub async fn accounts_to_service_among(
        &self,
        ids: &[String],
    ) -> Result<Vec<Account>, ControlError> {
        record_control_operation(ControlOperation::AccountRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.accounts_to_service_among(ids).await,
            Inner::Postgres(postgres) => postgres.accounts_to_service_among(ids).await,
        }
    }
    pub async fn account_by_username(
        &self,
        username: &str,
    ) -> Result<Option<Account>, ControlError> {
        record_control_operation(ControlOperation::AccountRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.account_by_username(username).await,
            Inner::Postgres(postgres) => postgres.account_by_username(username).await,
        }
    }
    pub async fn account_by_id(&self, id: &str) -> Result<Option<Account>, ControlError> {
        record_control_operation(ControlOperation::AccountRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.account_by_id(id).await,
            Inner::Postgres(postgres) => postgres.account_by_id(id).await,
        }
    }
    pub async fn insert_account(&self, account: &Account) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.insert_account(account).await,
            Inner::Postgres(postgres) => postgres.insert_account(account).await,
        }
    }
    pub async fn set_password(
        &self,
        account_id: &str,
        password_hash: &str,
        must_change_password: bool,
        updated_at_ms: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .set_password(
                        account_id,
                        password_hash,
                        must_change_password,
                        updated_at_ms,
                    )
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .set_password(
                        account_id,
                        password_hash,
                        must_change_password,
                        updated_at_ms,
                    )
                    .await
            }
        }
    }
    pub async fn set_role(
        &self,
        account_id: &str,
        role: &str,
        updated_at_ms: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.set_role(account_id, role, updated_at_ms).await,
            Inner::Postgres(postgres) => postgres.set_role(account_id, role, updated_at_ms).await,
        }
    }
    pub async fn set_state(
        &self,
        account_id: &str,
        state: &str,
        updated_at_ms: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.set_state(account_id, state, updated_at_ms).await,
            Inner::Postgres(postgres) => postgres.set_state(account_id, state, updated_at_ms).await,
        }
    }
    pub async fn set_data_root(
        &self,
        account_id: &str,
        data_root: &str,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.set_data_root(account_id, data_root).await,
            Inner::Postgres(postgres) => postgres.set_data_root(account_id, data_root).await,
        }
    }
    pub async fn set_disabled_at(
        &self,
        account_id: &str,
        disabled_at_ms: Option<i64>,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.set_disabled_at(account_id, disabled_at_ms).await,
            Inner::Postgres(postgres) => postgres.set_disabled_at(account_id, disabled_at_ms).await,
        }
    }
    pub async fn touch_last_login(&self, account_id: &str, at_ms: i64) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.touch_last_login(account_id, at_ms).await,
            Inner::Postgres(postgres) => postgres.touch_last_login(account_id, at_ms).await,
        }
    }
    pub async fn insert_session(&self, session: &Session) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.insert_session(session).await,
            Inner::Postgres(postgres) => postgres.insert_session(session).await,
        }
    }
    pub async fn session_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<Session>, ControlError> {
        record_control_operation(ControlOperation::SessionLookup);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.session_by_token_hash(token_hash).await,
            Inner::Postgres(postgres) => postgres.session_by_token_hash(token_hash).await,
        }
    }
    pub async fn touch_session(
        &self,
        session_id: &str,
        last_seen_at_ms: i64,
        expires_at_ms: i64,
    ) -> Result<(), ControlError> {
        record_control_operation(ControlOperation::SessionTouch);
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .touch_session(session_id, last_seen_at_ms, expires_at_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .touch_session(session_id, last_seen_at_ms, expires_at_ms)
                    .await
            }
        }
    }
    pub async fn revoke_session(
        &self,
        session_id: &str,
        revoked_at_ms: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.revoke_session(session_id, revoked_at_ms).await,
            Inner::Postgres(postgres) => postgres.revoke_session(session_id, revoked_at_ms).await,
        }
    }
    pub async fn revoke_other_sessions(
        &self,
        account_id: &str,
        keep_session_id: Option<&str>,
        revoked_at_ms: i64,
    ) -> Result<u64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .revoke_other_sessions(account_id, keep_session_id, revoked_at_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .revoke_other_sessions(account_id, keep_session_id, revoked_at_ms)
                    .await
            }
        }
    }
    pub async fn revoke_account_sessions(
        &self,
        account_id: &str,
        revoked_at_ms: i64,
    ) -> Result<u64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .revoke_account_sessions(account_id, revoked_at_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .revoke_account_sessions(account_id, revoked_at_ms)
                    .await
            }
        }
    }
    pub async fn list_account_sessions(
        &self,
        account_id: &str,
    ) -> Result<Vec<Session>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_account_sessions(account_id).await,
            Inner::Postgres(postgres) => postgres.list_account_sessions(account_id).await,
        }
    }
    pub async fn active_session_count(&self, account_id: &str) -> Result<i64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.active_session_count(account_id).await,
            Inner::Postgres(postgres) => postgres.active_session_count(account_id).await,
        }
    }
    pub async fn oldest_live_sessions(
        &self,
        account_id: &str,
        limit: usize,
    ) -> Result<Vec<Session>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.oldest_live_sessions(account_id, limit).await,
            Inner::Postgres(postgres) => postgres.oldest_live_sessions(account_id, limit).await,
        }
    }
    pub async fn delete_expired_sessions(&self, now_ms: i64) -> Result<u64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.delete_expired_sessions(now_ms).await,
            Inner::Postgres(postgres) => postgres.delete_expired_sessions(now_ms).await,
        }
    }
    pub async fn server_setting(&self, key: &str) -> Result<Option<String>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.server_setting(key).await,
            Inner::Postgres(postgres) => postgres.server_setting(key).await,
        }
    }
    pub async fn set_server_setting(&self, key: &str, value: &str) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.set_server_setting(key, value).await,
            Inner::Postgres(postgres) => postgres.set_server_setting(key, value).await,
        }
    }
    /// Read every server setting whose key starts with the given prefix.
    pub async fn server_settings_with_prefix(
        &self,
        prefix: &str,
    ) -> Result<BTreeMap<String, String>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.server_settings_with_prefix(prefix).await,
            Inner::Postgres(postgres) => postgres.server_settings_with_prefix(prefix).await,
        }
    }

    /// Read exact setting keys in bounded chunks of at most 500 parameters.
    pub async fn server_settings_by_keys(
        &self,
        keys: &[String],
    ) -> Result<BTreeMap<String, String>, ControlError> {
        let mut settings = BTreeMap::new();
        for chunk in keys.chunks(500) {
            let rows = match &self.inner {
                Inner::Sqlite(sqlite) => sqlite.server_settings_by_keys(chunk).await?,
                Inner::Postgres(postgres) => postgres.server_settings_by_keys(chunk).await?,
            };
            settings.extend(rows);
        }
        Ok(settings)
    }
    pub async fn list_roles(&self) -> Result<Vec<Role>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_roles().await,
            Inner::Postgres(postgres) => postgres.list_roles().await,
        }
    }
    pub async fn create_role(
        &self,
        role: Role,
        actor: Option<&str>,
        source: Option<&str>,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.create_role(role, actor, source).await,
            Inner::Postgres(postgres) => postgres.create_role(role, actor, source).await,
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub async fn update_role(
        &self,
        id: &str,
        name: &str,
        permissions: Vec<String>,
        expected_updated_at_ms: i64,
        now: i64,
        actor: Option<&str>,
        source: Option<&str>,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .update_role(
                        id,
                        name,
                        permissions,
                        expected_updated_at_ms,
                        now,
                        actor,
                        source,
                    )
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .update_role(
                        id,
                        name,
                        permissions,
                        expected_updated_at_ms,
                        now,
                        actor,
                        source,
                    )
                    .await
            }
        }
    }
    pub async fn delete_role(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.delete_role(id, actor, source, now).await,
            Inner::Postgres(postgres) => postgres.delete_role(id, actor, source, now).await,
        }
    }
    pub async fn permissions_for_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<String>, ControlError> {
        record_control_operation(ControlOperation::PermissionsRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.permissions_for_account(account_id).await,
            Inner::Postgres(postgres) => postgres.permissions_for_account(account_id).await,
        }
    }
    pub async fn append_audit(&self, entry: AuditEntry) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.append_audit(entry).await,
            Inner::Postgres(postgres) => postgres.append_audit(entry).await,
        }
    }
    pub async fn list_audit(
        &self,
        action: Option<String>,
        actor: Option<String>,
        since: Option<i64>,
        limit: usize,
    ) -> Result<Vec<AuditEntry>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_audit(action, actor, since, limit).await,
            Inner::Postgres(postgres) => postgres.list_audit(action, actor, since, limit).await,
        }
    }
    pub async fn list_live_sessions(&self) -> Result<Vec<Session>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_live_sessions().await,
            Inner::Postgres(postgres) => postgres.list_live_sessions().await,
        }
    }
    pub async fn insert_account_audited(
        &self,
        account: &Account,
        actor: Option<&str>,
        source: Option<&str>,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.insert_account_audited(account, actor, source).await,
            Inner::Postgres(postgres) => {
                postgres
                    .insert_account_audited(account, actor, source)
                    .await
            }
        }
    }
    pub async fn update_account_audited(
        &self,
        id: &str,
        role: Option<&str>,
        state: Option<&str>,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .update_account_audited(id, role, state, actor, source, now)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .update_account_audited(id, role, state, actor, source, now)
                    .await
            }
        }
    }
    pub async fn reset_password_audited(
        &self,
        id: &str,
        hash: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<u64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .reset_password_audited(id, hash, actor, source, now)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .reset_password_audited(id, hash, actor, source, now)
                    .await
            }
        }
    }
    pub async fn change_password_audited(
        &self,
        id: &str,
        hash: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .change_password_audited(id, hash, actor, source, now)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .change_password_audited(id, hash, actor, source, now)
                    .await
            }
        }
    }
    pub async fn set_server_setting_audited(
        &self,
        key: &str,
        value: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .set_server_setting_audited(key, value, actor, source, now)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .set_server_setting_audited(key, value, actor, source, now)
                    .await
            }
        }
    }
    pub async fn set_server_settings_audited(
        &self,
        settings: &[(String, String)],
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .set_server_settings_audited(settings, actor, source, now)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .set_server_settings_audited(settings, actor, source, now)
                    .await
            }
        }
    }
    pub async fn insert_session_audited(
        &self,
        session: &Session,
        source: Option<&str>,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.insert_session_audited(session, source).await,
            Inner::Postgres(postgres) => postgres.insert_session_audited(session, source).await,
        }
    }
    pub async fn logout_session_audited(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.logout_session_audited(id, actor, source, now).await,
            Inner::Postgres(postgres) => {
                postgres
                    .logout_session_audited(id, actor, source, now)
                    .await
            }
        }
    }
    pub async fn revoke_session_audited(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.revoke_session_audited(id, actor, source, now).await,
            Inner::Postgres(postgres) => {
                postgres
                    .revoke_session_audited(id, actor, source, now)
                    .await
            }
        }
    }
    pub async fn revoke_account_sessions_audited(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<u64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .revoke_account_sessions_audited(id, actor, source, now)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .revoke_account_sessions_audited(id, actor, source, now)
                    .await
            }
        }
    }
    pub async fn list_global_providers(&self) -> Result<Vec<GlobalProvider>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_global_providers().await,
            Inner::Postgres(postgres) => postgres.list_global_providers().await,
        }
    }
    pub async fn global_provider(&self, id: &str) -> Result<Option<GlobalProvider>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.global_provider(id).await,
            Inner::Postgres(postgres) => postgres.global_provider(id).await,
        }
    }
    pub async fn save_global_provider(
        &self,
        provider: GlobalProvider,
        actor: Option<&str>,
        source: Option<&str>,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.save_global_provider(provider, actor, source).await,
            Inner::Postgres(postgres) => {
                postgres.save_global_provider(provider, actor, source).await
            }
        }
    }
    pub async fn set_global_provider_enabled(
        &self,
        id: &str,
        enabled: bool,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .set_global_provider_enabled(id, enabled, actor, source, now)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .set_global_provider_enabled(id, enabled, actor, source, now)
                    .await
            }
        }
    }
    pub async fn list_provider_grants(
        &self,
        provider_id: &str,
    ) -> Result<Vec<ProviderGrant>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_provider_grants(provider_id).await,
            Inner::Postgres(postgres) => postgres.list_provider_grants(provider_id).await,
        }
    }
    pub async fn create_provider_grant(
        &self,
        provider_id: &str,
        subject_type: &str,
        subject_id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<ProviderGrant, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .create_provider_grant(
                        provider_id,
                        subject_type,
                        subject_id,
                        actor,
                        source,
                        now,
                    )
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .create_provider_grant(
                        provider_id,
                        subject_type,
                        subject_id,
                        actor,
                        source,
                        now,
                    )
                    .await
            }
        }
    }
    pub async fn revoke_provider_grant(
        &self,
        provider_id: &str,
        grant_id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .revoke_provider_grant(provider_id, grant_id, actor, source, now)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .revoke_provider_grant(provider_id, grant_id, actor, source, now)
                    .await
            }
        }
    }
    pub async fn resolve_global_provider(
        &self,
        account_id: &str,
        provider_id: &str,
    ) -> Result<GlobalProvider, ProviderAccessRefusal> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .resolve_global_provider(account_id, provider_id)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .resolve_global_provider(account_id, provider_id)
                    .await
            }
        }
    }
    pub async fn account_quota(&self, account_id: &str) -> Result<AccountQuota, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.account_quota(account_id).await,
            Inner::Postgres(postgres) => postgres.account_quota(account_id).await,
        }
    }
    pub async fn set_account_quota(
        &self,
        account_id: &str,
        quota: AccountQuota,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .set_account_quota(account_id, quota, actor, source, now)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .set_account_quota(account_id, quota, actor, source, now)
                    .await
            }
        }
    }

    /// The installation's session epoch.
    pub async fn session_epoch(&self) -> Result<i64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.session_epoch().await,
            Inner::Postgres(postgres) => postgres.session_epoch().await,
        }
    }

    /// Move the session epoch forward by one.
    pub async fn bump_session_epoch(&self) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.bump_session_epoch().await,
            Inner::Postgres(postgres) => postgres.bump_session_epoch().await,
        }
    }

    /// Charge one request against the installation's token bucket.
    ///
    /// `None` means the bucket is empty; the caller waits one refill interval.
    pub async fn charge_rate_bucket(
        &self,
        key: &str,
        rate_per_minute: u32,
        burst: u32,
        now_ms: i64,
    ) -> Result<Option<i64>, ControlError> {
        record_control_operation(ControlOperation::RateCharge);
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .charge_rate_bucket(key, rate_per_minute, burst, now_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .charge_rate_bucket(key, rate_per_minute, burst, now_ms)
                    .await
            }
        }
    }

    /// Delete one bounded batch of stale, fully refilled rate buckets.
    pub async fn cleanup_stale_rate_buckets(
        &self,
        older_than_ms: i64,
    ) -> Result<u64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.cleanup_stale_rate_buckets(older_than_ms).await,
            Inner::Postgres(postgres) => postgres.cleanup_stale_rate_buckets(older_than_ms).await,
        }
    }

    /// Take one SSE stream slot for an account.
    pub async fn acquire_stream_lease(
        &self,
        account_id: &str,
        node_id: &str,
        max_streams: u32,
        expires_at_ms: i64,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .acquire_stream_lease(account_id, node_id, max_streams, expires_at_ms, now_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .acquire_stream_lease(account_id, node_id, max_streams, expires_at_ms, now_ms)
                    .await
            }
        }
    }

    /// Return one SSE stream slot.
    pub async fn release_stream_lease(
        &self,
        account_id: &str,
        node_id: &str,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.release_stream_lease(account_id, node_id).await,
            Inner::Postgres(postgres) => postgres.release_stream_lease(account_id, node_id).await,
        }
    }

    /// Renew every live lease this node holds, and reap expired ones.
    pub async fn heartbeat_stream_leases(
        &self,
        node_id: &str,
        expires_at_ms: i64,
        now_ms: i64,
    ) -> Result<u64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .heartbeat_stream_leases(node_id, expires_at_ms, now_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .heartbeat_stream_leases(node_id, expires_at_ms, now_ms)
                    .await
            }
        }
    }

    /// Register a node, or refresh the row of a node that already exists.
    pub async fn register_node(&self, node: &Node) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.register_node(node).await,
            Inner::Postgres(postgres) => postgres.register_node(node).await,
        }
    }

    /// Record that a node is alive and what it is holding.
    pub async fn heartbeat_node(
        &self,
        node_id: &str,
        heartbeat_at_ms: i64,
        open_runtimes: i64,
        active_streams: i64,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .heartbeat_node(node_id, heartbeat_at_ms, open_runtimes, active_streams)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .heartbeat_node(node_id, heartbeat_at_ms, open_runtimes, active_streams)
                    .await
            }
        }
    }

    /// Read one node.
    pub async fn node_by_id(&self, node_id: &str) -> Result<Option<Node>, ControlError> {
        record_control_operation(ControlOperation::NodeRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.node_by_id(node_id).await,
            Inner::Postgres(postgres) => postgres.node_by_id(node_id).await,
        }
    }

    /// Every registered node.
    pub async fn list_nodes(&self) -> Result<Vec<Node>, ControlError> {
        record_control_operation(ControlOperation::NodeRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_nodes().await,
            Inner::Postgres(postgres) => postgres.list_nodes().await,
        }
    }

    /// Set a node's state, for draining or for marking it unreachable.
    pub async fn set_node_state(
        &self,
        node_id: &str,
        state: &str,
        updated_at_ms: i64,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.set_node_state(node_id, state, updated_at_ms).await,
            Inner::Postgres(postgres) => {
                postgres.set_node_state(node_id, state, updated_at_ms).await
            }
        }
    }

    /// Read the placement of one account.
    pub async fn placement_for(
        &self,
        account_id: &str,
    ) -> Result<Option<AccountPlacement>, ControlError> {
        record_control_operation(ControlOperation::PlacementRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.placement_for(account_id).await,
            Inner::Postgres(postgres) => postgres.placement_for(account_id).await,
        }
    }

    /// Every placement.
    pub async fn list_placements(&self) -> Result<Vec<AccountPlacement>, ControlError> {
        record_control_operation(ControlOperation::PlacementRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_placements().await,
            Inner::Postgres(postgres) => postgres.list_placements().await,
        }
    }

    /// The placements of one node.
    pub async fn placements_by_node(
        &self,
        node_id: &str,
    ) -> Result<Vec<AccountPlacement>, ControlError> {
        record_control_operation(ControlOperation::PlacementRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.placements_by_node(node_id).await,
            Inner::Postgres(postgres) => postgres.placements_by_node(node_id).await,
        }
    }

    /// Read one keyset page of placements ordered by account id.
    pub async fn list_placements_page(
        &self,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<ControlPage<AccountPlacement>, ControlError> {
        let limit = limit.clamp(1, 1000);
        let after = cursor.map(decode_placement_cursor).transpose()?;
        record_control_operation(ControlOperation::PlacementRead);
        let mut items = match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_placements_page(limit, after).await?,
            Inner::Postgres(postgres) => postgres.list_placements_page(limit, after).await?,
        };
        let has_more = items.len() > limit;
        if has_more {
            items.truncate(limit);
        }
        let next_cursor = if has_more {
            items
                .last()
                .map(|placement| encode_placement_cursor(&placement.account_id))
        } else {
            None
        };
        Ok(ControlPage { items, next_cursor })
    }

    /// Read one keyset page of ready placements assigned to `node_id`.
    ///
    /// The limit is deliberately validated rather than clamped so callers can
    /// rely on the page bound they requested. The existing node/state index
    /// supplies the node filter; `account_id` remains the stable page key.
    pub async fn list_placements_page_for_node(
        &self,
        node_id: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<ControlPage<AccountPlacement>, ControlError> {
        if !(1..=1000).contains(&limit) {
            return Err(ControlError("invalid_limit".into()));
        }
        let after = cursor.map(decode_placement_cursor).transpose()?;
        record_control_operation(ControlOperation::PlacementRead);
        let mut items = match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .list_placements_page_for_node(node_id, limit, after)
                    .await?
            }
            Inner::Postgres(postgres) => {
                postgres
                    .list_placements_page_for_node(node_id, limit, after)
                    .await?
            }
        };
        let has_more = items.len() > limit;
        if has_more {
            items.truncate(limit);
        }
        let next_cursor = if has_more {
            items
                .last()
                .map(|placement| encode_placement_cursor(&placement.account_id))
        } else {
            None
        };
        Ok(ControlPage { items, next_cursor })
    }

    /// Count placements grouped by node without materializing placement rows.
    pub async fn placement_count_by_node(&self) -> Result<BTreeMap<String, i64>, ControlError> {
        record_control_operation(ControlOperation::PlacementRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.placement_count_by_node().await,
            Inner::Postgres(postgres) => postgres.placement_count_by_node().await,
        }
    }

    /// Count placements assigned to one node.
    pub async fn placement_count_for_node(&self, node_id: &str) -> Result<i64, ControlError> {
        record_control_operation(ControlOperation::PlacementRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.placement_count_for_node(node_id).await,
            Inner::Postgres(postgres) => postgres.placement_count_for_node(node_id).await,
        }
    }

    /// Batch-read the placements for account ids.
    pub async fn placements_for_accounts(
        &self,
        account_ids: &[String],
    ) -> Result<Vec<AccountPlacement>, ControlError> {
        if account_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut result = Vec::new();
        for chunk in account_ids.chunks(500) {
            record_control_operation(ControlOperation::PlacementRead);
            let rows = match &self.inner {
                Inner::Sqlite(sqlite) => sqlite.placements_for_accounts(chunk).await?,
                Inner::Postgres(postgres) => postgres.placements_for_accounts(chunk).await?,
            };
            result.extend(rows);
        }
        Ok(result)
    }

    /// Place an account on a node, or move it to one.
    ///
    /// The write is compare-and-swap on the generation: a write that carries a
    /// stale generation is refused.
    pub async fn place_account(
        &self,
        account_id: &str,
        node_id: &str,
        expected_generation: Option<i64>,
        now_ms: i64,
    ) -> Result<AccountPlacement, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .place_account(account_id, node_id, expected_generation, now_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .place_account(account_id, node_id, expected_generation, now_ms)
                    .await
            }
        }
    }

    /// Set the state of one placement.
    pub async fn set_placement_state(
        &self,
        account_id: &str,
        state: &str,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.set_placement_state(account_id, state, now_ms).await,
            Inner::Postgres(postgres) => {
                postgres
                    .set_placement_state(account_id, state, now_ms)
                    .await
            }
        }
    }

    /// Open a move for one account.
    pub async fn begin_move(
        &self,
        account_id: &str,
        from_node: &str,
        to_node: &str,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .begin_move(account_id, from_node, to_node, now_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .begin_move(account_id, from_node, to_node, now_ms)
                    .await
            }
        }
    }

    /// Record that a move finished and every hash was verified.
    pub async fn complete_move(&self, account_id: &str, now_ms: i64) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.complete_move(account_id, now_ms).await,
            Inner::Postgres(postgres) => postgres.complete_move(account_id, now_ms).await,
        }
    }

    /// Abort a move and leave the account on its source node.
    pub async fn abort_move(&self, account_id: &str) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.abort_move(account_id).await,
            Inner::Postgres(postgres) => postgres.abort_move(account_id).await,
        }
    }

    /// Read the move of one account.
    pub async fn move_for(&self, account_id: &str) -> Result<Option<AccountMove>, ControlError> {
        record_control_operation(ControlOperation::PlacementRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.move_for(account_id).await,
            Inner::Postgres(postgres) => postgres.move_for(account_id).await,
        }
    }

    /// Every move row.
    pub async fn list_moves(&self) -> Result<Vec<AccountMove>, ControlError> {
        record_control_operation(ControlOperation::PlacementRead);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_moves().await,
            Inner::Postgres(postgres) => postgres.list_moves().await,
        }
    }

    /// Insert or replace a projected work item.
    pub async fn enqueue_work_item(&self, item: &WorkItem) -> Result<(), ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.enqueue_work_item(item).await,
            Inner::Postgres(postgres) => postgres.enqueue_work_item(item).await,
        }
    }

    /// Atomically enqueue a projection batch without replacing queued or leased rows.
    pub async fn enqueue_work_items(&self, items: &[WorkItem]) -> Result<(), ControlError> {
        if items.is_empty() {
            return Ok(());
        }
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.enqueue_work_items(items).await,
            Inner::Postgres(postgres) => postgres.enqueue_work_items(items).await,
        }
    }

    /// Read work items by stable ids in parameter-bounded chunks.
    pub async fn work_items_by_ids(&self, ids: &[String]) -> Result<Vec<WorkItem>, ControlError> {
        let mut items = Vec::new();
        for chunk in ids.chunks(500) {
            record_control_operation(ControlOperation::WorkQueue);
            let rows = match &self.inner {
                Inner::Sqlite(sqlite) => sqlite.work_items_by_ids(chunk).await?,
                Inner::Postgres(postgres) => postgres.work_items_by_ids(chunk).await?,
            };
            items.extend(rows);
        }
        Ok(items)
    }

    /// Atomically claim due items assigned to this node.
    pub async fn claim_work_items(
        &self,
        node_id: &str,
        owner: &str,
        kinds: &[String],
        limit: i64,
        now_ms: i64,
        lease_ms: i64,
    ) -> Result<Vec<WorkItem>, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .claim_work_items(node_id, owner, kinds, limit, now_ms, lease_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .claim_work_items(node_id, owner, kinds, limit, now_ms, lease_ms)
                    .await
            }
        }
    }

    /// Renew a live claim only while the caller still owns this attempt.
    #[allow(clippy::too_many_arguments)]
    pub async fn renew_work_item_lease(
        &self,
        id: &str,
        owner: &str,
        attempts: i64,
        now_ms: i64,
        lease_ms: i64,
    ) -> Result<bool, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .renew_work_item_lease(id, owner, attempts, now_ms, lease_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .renew_work_item_lease(id, owner, attempts, now_ms, lease_ms)
                    .await
            }
        }
    }

    /// Complete an item only when the caller still owns this claim generation.
    pub async fn complete_work_item(
        &self,
        id: &str,
        owner: &str,
        attempts: i64,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.complete_work_item(id, owner, attempts, now_ms).await,
            Inner::Postgres(postgres) => {
                postgres
                    .complete_work_item(id, owner, attempts, now_ms)
                    .await
            }
        }
    }

    /// Retry a claimed attempt with bounded exponential backoff, or mark it failed.
    pub async fn fail_work_item(
        &self,
        id: &str,
        owner: &str,
        attempts: i64,
        error: &str,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .fail_work_item(id, owner, attempts, error, now_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .fail_work_item(id, owner, attempts, error, now_ms)
                    .await
            }
        }
    }

    /// Return a claimed item to the queue at a caller-selected due time.
    pub async fn reschedule_work_item(
        &self,
        id: &str,
        owner: &str,
        attempts: i64,
        due_at_ms: i64,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .reschedule_work_item(id, owner, attempts, due_at_ms, now_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .reschedule_work_item(id, owner, attempts, due_at_ms, now_ms)
                    .await
            }
        }
    }

    /// Re-arm a claimed item after a recorded failure, resetting attempts while
    /// keeping the failure reason on the row.
    #[allow(clippy::too_many_arguments)]
    pub async fn rearm_work_item(
        &self,
        id: &str,
        owner: &str,
        attempts: i64,
        due_at_ms: i64,
        error: &str,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .rearm_work_item(id, owner, attempts, due_at_ms, error, now_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .rearm_work_item(id, owner, attempts, due_at_ms, error, now_ms)
                    .await
            }
        }
    }

    /// Return a leased item to the queue on its owning node, fenced by the
    /// claim generation.
    pub async fn redirect_work_item(
        &self,
        id: &str,
        owner: &str,
        attempts: i64,
        node_id: &str,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .redirect_work_item(id, owner, attempts, node_id, now_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .redirect_work_item(id, owner, attempts, node_id, now_ms)
                    .await
            }
        }
    }

    /// Cancel an item and clear any lease it holds.
    pub async fn cancel_work_item(&self, id: &str) -> Result<bool, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.cancel_work_item(id).await,
            Inner::Postgres(postgres) => postgres.cancel_work_item(id).await,
        }
    }

    /// List work items matching the supplied equality filters.
    pub async fn list_work_items(
        &self,
        filter: &WorkItemFilter,
    ) -> Result<Vec<WorkItem>, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_work_items(filter).await,
            Inner::Postgres(postgres) => postgres.list_work_items(filter).await,
        }
    }

    /// Count queued, leased, and failed items by kind.
    ///
    /// `oldest_due_at_ms` covers queued items and leased items whose lease has
    /// expired by `now_ms`.
    pub async fn queue_depth(&self, now_ms: i64) -> Result<Vec<QueueDepth>, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.queue_depth(now_ms).await,
            Inner::Postgres(postgres) => postgres.queue_depth(now_ms).await,
        }
    }

    /// Node-scoped queue depth for readiness.
    pub async fn queue_depth_for_node(
        &self,
        node_id: &str,
        now_ms: i64,
    ) -> Result<Vec<QueueDepth>, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.queue_depth_for_node(node_id, now_ms).await,
            Inner::Postgres(postgres) => postgres.queue_depth_for_node(node_id, now_ms).await,
        }
    }

    /// Kinds with an unexpired lease on one node.
    pub async fn leased_kinds_with_live_lease(
        &self,
        node_id: &str,
        now_ms: i64,
    ) -> Result<Vec<String>, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.leased_kinds_with_live_lease(node_id, now_ms).await,
            Inner::Postgres(postgres) => {
                postgres.leased_kinds_with_live_lease(node_id, now_ms).await
            }
        }
    }

    /// Delete a bounded batch of old done/cancelled items for a node.
    pub async fn delete_terminal_work_items(
        &self,
        node_id: &str,
        cutoff_ms: i64,
        limit: usize,
    ) -> Result<usize, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .delete_terminal_work_items(node_id, cutoff_ms, limit)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .delete_terminal_work_items(node_id, cutoff_ms, limit)
                    .await
            }
        }
    }

    /// Take or renew an account lease unless another owner holds a live one.
    pub async fn acquire_account_lease(
        &self,
        account_id: &str,
        owner: &str,
        now_ms: i64,
        lease_ms: i64,
    ) -> Result<bool, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => {
                sqlite
                    .acquire_account_lease(account_id, owner, now_ms, lease_ms)
                    .await
            }
            Inner::Postgres(postgres) => {
                postgres
                    .acquire_account_lease(account_id, owner, now_ms, lease_ms)
                    .await
            }
        }
    }

    /// Release an account lease only when the caller owns it.
    pub async fn release_account_lease(
        &self,
        account_id: &str,
        owner: &str,
    ) -> Result<bool, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.release_account_lease(account_id, owner).await,
            Inner::Postgres(postgres) => postgres.release_account_lease(account_id, owner).await,
        }
    }

    /// Read one account lease.
    pub async fn account_lease(
        &self,
        account_id: &str,
    ) -> Result<Option<AccountLease>, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.account_lease(account_id).await,
            Inner::Postgres(postgres) => postgres.account_lease(account_id).await,
        }
    }

    /// List all account leases in account-id order.
    pub async fn list_account_leases(&self) -> Result<Vec<AccountLease>, ControlError> {
        record_control_operation(ControlOperation::WorkQueue);
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_account_leases().await,
            Inner::Postgres(postgres) => postgres.list_account_leases().await,
        }
    }

    /// Insert or update attachment metadata.
    pub async fn record_attachment_object(
        &self,
        object: &AttachmentObject,
    ) -> Result<(), ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.record_attachment_object(object).await,
            Inner::Postgres(postgres) => postgres.record_attachment_object(object).await,
        }
    }

    /// Read one attachment object.
    pub async fn attachment_object(
        &self,
        account_id: &str,
        sha256: &str,
    ) -> Result<Option<AttachmentObject>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.attachment_object(account_id, sha256).await,
            Inner::Postgres(postgres) => postgres.attachment_object(account_id, sha256).await,
        }
    }

    /// List an account's objects in hash order.
    pub async fn list_attachment_objects(
        &self,
        account_id: &str,
    ) -> Result<Vec<AttachmentObject>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.list_attachment_objects(account_id).await,
            Inner::Postgres(postgres) => postgres.list_attachment_objects(account_id).await,
        }
    }

    /// Delete one attachment object.
    pub async fn delete_attachment_object(
        &self,
        account_id: &str,
        sha256: &str,
    ) -> Result<bool, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.delete_attachment_object(account_id, sha256).await,
            Inner::Postgres(postgres) => {
                postgres.delete_attachment_object(account_id, sha256).await
            }
        }
    }

    /// Count attachment objects for one account.
    pub async fn attachment_object_count(&self, account_id: &str) -> Result<i64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.attachment_object_count(account_id).await,
            Inner::Postgres(postgres) => postgres.attachment_object_count(account_id).await,
        }
    }

    /// Sum the stored object sizes for one account.
    pub async fn attachment_object_bytes(&self, account_id: &str) -> Result<i64, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.attachment_object_bytes(account_id).await,
            Inner::Postgres(postgres) => postgres.attachment_object_bytes(account_id).await,
        }
    }

    /// Count objects grouped by their storage backend.
    pub async fn attachment_backend_counts(&self) -> Result<Vec<(String, i64)>, ControlError> {
        match &self.inner {
            Inner::Sqlite(sqlite) => sqlite.attachment_backend_counts().await,
            Inner::Postgres(postgres) => postgres.attachment_backend_counts().await,
        }
    }
}
