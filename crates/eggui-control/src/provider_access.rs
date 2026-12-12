//! H004 metadata, grants and account quota storage. Provider keys are not stored here.
use super::{AuditEntry, ControlError, SqliteControl};
use rusqlite::OptionalExtension;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalProvider {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub discovery_url: Option<String>,
    pub enabled: bool,
    pub created_by: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderGrant {
    pub id: String,
    pub provider_id: String,
    pub subject_type: String,
    pub subject_id: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AccountQuota {
    pub global_daily_token_budget: Option<i64>,
    pub storage_bytes: Option<i64>,
    pub coding_workspaces: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderAccessRefusal {
    AccountInactive,
    ProviderDisabled,
    ProviderNotAllowed,
}

impl ProviderAccessRefusal {
    pub const fn code(self) -> &'static str {
        match self {
            Self::AccountInactive => "account_inactive",
            Self::ProviderDisabled => "provider_disabled",
            Self::ProviderNotAllowed => "provider_not_allowed",
        }
    }
}

fn provider_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<GlobalProvider> {
    Ok(GlobalProvider {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: row.get(2)?,
        base_url: row.get(3)?,
        discovery_url: row.get(4)?,
        enabled: row.get::<_, i64>(5)? != 0,
        created_by: row.get(6)?,
        created_at_ms: row.get(7)?,
        updated_at_ms: row.get(8)?,
    })
}

fn grant_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProviderGrant> {
    Ok(ProviderGrant {
        id: row.get(0)?,
        provider_id: row.get(1)?,
        subject_type: row.get(2)?,
        subject_id: row.get(3)?,
        created_at_ms: row.get(4)?,
    })
}

const PROVIDER_COLUMNS: &str =
    "id,name,kind,base_url,discovery_url,enabled,created_by,created_at_ms,updated_at_ms";

impl SqliteControl {
    pub async fn list_global_providers(&self) -> Result<Vec<GlobalProvider>, ControlError> {
        self.call(|connection| {
            let mut statement = connection.prepare(&format!(
                "SELECT {PROVIDER_COLUMNS} FROM global_providers ORDER BY name,id"
            ))?;
            let rows = statement.query_map([], provider_from_row)?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(ControlError::from)
        })
        .await
    }

    pub async fn global_provider(&self, id: &str) -> Result<Option<GlobalProvider>, ControlError> {
        let id = id.to_owned();
        self.call(move |connection| {
            connection
                .query_row(
                    &format!("SELECT {PROVIDER_COLUMNS} FROM global_providers WHERE id=?1"),
                    [&id],
                    provider_from_row,
                )
                .optional()
                .map_err(ControlError::from)
        })
        .await
    }

    pub async fn save_global_provider(
        &self,
        provider: GlobalProvider,
        actor: Option<&str>,
        source: Option<&str>,
    ) -> Result<bool, ControlError> {
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM global_providers WHERE id=?1)",
                [&provider.id],
                |row| row.get(0),
            )?;
            if exists {
                tx.execute(
                    "UPDATE global_providers SET name=?2,kind=?3,base_url=?4,discovery_url=?5,enabled=?6,updated_at_ms=?7 WHERE id=?1",
                    rusqlite::params![provider.id,provider.name,provider.kind,provider.base_url,provider.discovery_url,if provider.enabled { 1_i64 } else { 0_i64 },provider.updated_at_ms],
                )?;
            } else {
                tx.execute(
                    "INSERT INTO global_providers(id,name,kind,base_url,discovery_url,enabled,created_by,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                    rusqlite::params![provider.id,provider.name,provider.kind,provider.base_url,provider.discovery_url,if provider.enabled { 1_i64 } else { 0_i64 },provider.created_by,provider.created_at_ms,provider.updated_at_ms],
                )?;
            }
            super::role_audit::audit(
                &tx,
                &AuditEntry {
                    id: Uuid::new_v4().to_string(),
                    actor_account_id: actor,
                    action: if exists { "provider.global.update" } else { "provider.global.create" }.into(),
                    target: Some(provider.id),
                    result: "success".into(),
                    detail_json: Some(serde_json::json!({"enabled":provider.enabled}).to_string()),
                    source_addr: source,
                    created_at_ms: provider.updated_at_ms,
                },
            )?;
            tx.commit()?;
            Ok(!exists)
        })
        .await
    }

    pub async fn set_global_provider_enabled(
        &self,
        id: &str,
        enabled: bool,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<bool, ControlError> {
        let id = id.to_owned();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move |connection| {
            let tx =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let changed = tx.execute(
                "UPDATE global_providers SET enabled=?2,updated_at_ms=?3 WHERE id=?1",
                rusqlite::params![id, if enabled { 1_i64 } else { 0_i64 }, now],
            )?;
            if changed > 0 {
                super::role_audit::audit(
                    &tx,
                    &AuditEntry {
                        id: Uuid::new_v4().to_string(),
                        actor_account_id: actor,
                        action: if enabled {
                            "provider.global.enable"
                        } else {
                            "provider.global.disable"
                        }
                        .into(),
                        target: Some(id),
                        result: "success".into(),
                        detail_json: Some("{}".into()),
                        source_addr: source,
                        created_at_ms: now,
                    },
                )?;
            }
            tx.commit()?;
            Ok(changed > 0)
        })
        .await
    }

    pub async fn list_provider_grants(
        &self,
        provider_id: &str,
    ) -> Result<Vec<ProviderGrant>, ControlError> {
        let provider_id = provider_id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT id,provider_id,subject_type,subject_id,created_at_ms FROM provider_grants WHERE provider_id=?1 ORDER BY subject_type,subject_id",
            )?;
            let rows = statement.query_map([provider_id], grant_from_row)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(ControlError::from)
        })
        .await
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
        if !matches!(subject_type, "account" | "role") {
            return Err(ControlError("invalid_grant_subject".into()));
        }
        let grant = ProviderGrant {
            id: Uuid::new_v4().to_string(),
            provider_id: provider_id.to_owned(),
            subject_type: subject_type.to_owned(),
            subject_id: subject_id.to_owned(),
            created_at_ms: now,
        };
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let created = grant.clone();
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let subject_exists: bool = match created.subject_type.as_str() {
                "account" => tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM accounts WHERE id=?1)",
                    [&created.subject_id],
                    |row| row.get(0),
                )?,
                _ => tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM roles WHERE id=?1)",
                    [&created.subject_id],
                    |row| row.get(0),
                )?,
            };
            if !subject_exists {
                return Err(ControlError("grant_subject_not_found".into()));
            }
            tx.execute(
                "INSERT INTO provider_grants(id,provider_id,subject_type,subject_id,created_at_ms) VALUES(?1,?2,?3,?4,?5)",
                rusqlite::params![created.id,created.provider_id,created.subject_type,created.subject_id,created.created_at_ms],
            )?;
            super::role_audit::audit(
                &tx,
                &AuditEntry {
                    id: Uuid::new_v4().to_string(),
                    actor_account_id: actor,
                    action: "provider.grant".into(),
                    target: Some(created.provider_id.clone()),
                    result: "success".into(),
                    detail_json: Some(serde_json::json!({"subject_type":created.subject_type,"subject_id":created.subject_id,"grant_id":created.id}).to_string()),
                    source_addr: source,
                    created_at_ms: created.created_at_ms,
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
        Ok(grant)
    }

    pub async fn revoke_provider_grant(
        &self,
        provider_id: &str,
        grant_id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<bool, ControlError> {
        let provider_id = provider_id.to_owned();
        let grant_id = grant_id.to_owned();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let subject: Option<(String, String)> = tx
                .query_row(
                    "SELECT subject_type,subject_id FROM provider_grants WHERE provider_id=?1 AND id=?2",
                    rusqlite::params![provider_id,grant_id],
                    |row| Ok((row.get(0)?,row.get(1)?)),
                )
                .optional()?;
            let Some((subject_type, subject_id)) = subject else {
                tx.commit()?;
                return Ok(false);
            };
            tx.execute(
                "DELETE FROM provider_grants WHERE provider_id=?1 AND id=?2",
                rusqlite::params![provider_id,grant_id],
            )?;
            super::role_audit::audit(
                &tx,
                &AuditEntry {
                    id: Uuid::new_v4().to_string(),
                    actor_account_id: actor,
                    action: "provider.revoke".into(),
                    target: Some(provider_id),
                    result: "success".into(),
                    detail_json: Some(serde_json::json!({"subject_type":subject_type,"subject_id":subject_id,"grant_id":grant_id}).to_string()),
                    source_addr: source,
                    created_at_ms: now,
                },
            )?;
            tx.commit()?;
            Ok(true)
        })
        .await
    }

    pub async fn resolve_global_provider(
        &self,
        account_id: &str,
        provider_id: &str,
    ) -> Result<GlobalProvider, ProviderAccessRefusal> {
        let account_id = account_id.to_owned();
        let provider_id = provider_id.to_owned();
        self.call(move |connection| {
            let account: Option<(String, Option<i64>, String)> = connection
                .query_row(
                    "SELECT a.role_id,a.disabled_at_ms,a.state FROM accounts a WHERE a.id=?1",
                    [&account_id],
                    |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)),
                )
                .optional()?;
            let Some((role_id, disabled_at, state)) = account else {
                return Err(ControlError("provider_access:account_inactive".into()));
            };
            if state != "active" || disabled_at.is_some() {
                return Err(ControlError("provider_access:account_inactive".into()));
            }
            let provider = connection
                .query_row(
                    &format!("SELECT {PROVIDER_COLUMNS} FROM global_providers WHERE id=?1"),
                    [&provider_id],
                    provider_from_row,
                )
                .optional()?;
            let Some(provider) = provider else {
                return Err(ControlError("provider_access:provider_not_allowed".into()));
            };
            if !provider.enabled {
                return Err(ControlError("provider_access:provider_disabled".into()));
            }
            let granted: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM provider_grants WHERE provider_id=?1 AND ((subject_type='account' AND subject_id=?2) OR (subject_type='role' AND subject_id=?3)))",
                rusqlite::params![provider_id,account_id,role_id],
                |row| row.get(0),
            )?;
            if !granted {
                return Err(ControlError("provider_access:provider_not_allowed".into()));
            }
            Ok(provider)
        })
        .await
        .map_err(|error| match error.0.as_str() {
            "provider_access:account_inactive" => ProviderAccessRefusal::AccountInactive,
            "provider_access:provider_disabled" => ProviderAccessRefusal::ProviderDisabled,
            _ => ProviderAccessRefusal::ProviderNotAllowed,
        })
    }

    pub async fn account_quota(&self, account_id: &str) -> Result<AccountQuota, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            connection
                .query_row(
                    "SELECT global_daily_token_budget,storage_bytes,coding_workspaces FROM account_quotas WHERE account_id=?1",
                    [&account_id],
                    |row| Ok(AccountQuota {
                        global_daily_token_budget: row.get(0)?,
                        storage_bytes: row.get(1)?,
                        coding_workspaces: row.get(2)?,
                    }),
                )
                .optional()
                .map(|quota| quota.unwrap_or_default())
                .map_err(ControlError::from)
        })
        .await
    }

    pub async fn set_account_quota(
        &self,
        account_id: &str,
        quota: AccountQuota,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        if [
            quota.global_daily_token_budget,
            quota.storage_bytes,
            quota.coding_workspaces,
        ]
        .into_iter()
        .flatten()
        .any(|value| value < 0)
        {
            return Err(ControlError("invalid_quota".into()));
        }
        let account_id = account_id.to_owned();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            tx.execute(
                "INSERT INTO account_quotas(account_id,global_daily_token_budget,storage_bytes,coding_workspaces,updated_at_ms) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(account_id) DO UPDATE SET global_daily_token_budget=excluded.global_daily_token_budget,storage_bytes=excluded.storage_bytes,coding_workspaces=excluded.coding_workspaces,updated_at_ms=excluded.updated_at_ms",
                rusqlite::params![account_id,quota.global_daily_token_budget,quota.storage_bytes,quota.coding_workspaces,now],
            )?;
            super::role_audit::audit(
                &tx,
                &AuditEntry {
                    id: Uuid::new_v4().to_string(),
                    actor_account_id: actor,
                    action: "account.quota.update".into(),
                    target: Some(account_id),
                    result: "success".into(),
                    detail_json: Some(serde_json::json!({
                        "global_daily_token_budget":quota.global_daily_token_budget,
                        "storage_bytes":quota.storage_bytes,
                        "coding_workspaces":quota.coding_workspaces
                    }).to_string()),
                    source_addr: source,
                    created_at_ms: now,
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, CONTROL_SCHEMA_VERSION};

    fn account(id: &str, role_id: &str, role: &str, now: i64) -> Account {
        Account {
            id: id.into(),
            username: id.into(),
            display_name: id.into(),
            password_hash: "test-hash".into(),
            role: role.into(),
            role_id: role_id.into(),
            state: "active".into(),
            data_root: format!("/accounts/{id}"),
            disabled_at_ms: None,
            must_change_password: false,
            created_at_ms: now,
            updated_at_ms: now,
            last_login_at_ms: None,
        }
    }

    async fn fixture() -> (tempfile::TempDir, SqliteControl) {
        let directory = tempfile::tempdir().unwrap();
        let store = SqliteControl::open(directory.path().join("control.sqlite3"))
            .await
            .unwrap();
        store
            .insert_account(&account("account-a", "user", "user", 1))
            .await
            .unwrap();
        store
            .insert_account(&account("account-b", "user", "user", 1))
            .await
            .unwrap();
        // The fixture opens the store at the current schema, so the
        // version it reports is the version this binary ships. The number
        // moves with the schema, so the assertion names the constant rather
        // than a literal that a later schema would falsify.
        assert_eq!(
            store.schema_version().await.unwrap(),
            CONTROL_SCHEMA_VERSION
        );
        (directory, store)
    }

    async fn provider(store: &SqliteControl, enabled: bool) -> GlobalProvider {
        let provider = GlobalProvider {
            id: "provider-a".into(),
            name: "Test provider".into(),
            kind: "openai-compatible".into(),
            base_url: "https://models.example/v1".into(),
            discovery_url: None,
            enabled,
            created_by: None,
            created_at_ms: 1,
            updated_at_ms: 1,
        };
        store
            .save_global_provider(provider.clone(), None, None)
            .await
            .unwrap();
        provider
    }

    #[tokio::test]
    async fn grants_resolve_direct_and_by_role_but_not_without_grant_or_after_revoke() {
        let (_directory, store) = fixture().await;
        provider(&store, true).await;
        store
            .create_provider_grant("provider-a", "account", "account-a", None, None, 2)
            .await
            .unwrap();
        assert!(
            store
                .resolve_global_provider("account-a", "provider-a")
                .await
                .is_ok()
        );
        assert_eq!(
            store
                .resolve_global_provider("account-b", "provider-a")
                .await
                .unwrap_err(),
            ProviderAccessRefusal::ProviderNotAllowed
        );
        store
            .create_provider_grant("provider-a", "role", "user", None, None, 3)
            .await
            .unwrap();
        assert!(
            store
                .resolve_global_provider("account-b", "provider-a")
                .await
                .is_ok()
        );
        let grants = store.list_provider_grants("provider-a").await.unwrap();
        for grant in grants {
            store
                .revoke_provider_grant("provider-a", &grant.id, None, None, 4)
                .await
                .unwrap();
        }
        assert_eq!(
            store
                .resolve_global_provider("account-a", "provider-a")
                .await
                .unwrap_err(),
            ProviderAccessRefusal::ProviderNotAllowed
        );
        assert_eq!(
            store
                .resolve_global_provider("account-b", "provider-a")
                .await
                .unwrap_err(),
            ProviderAccessRefusal::ProviderNotAllowed
        );
    }

    #[tokio::test]
    async fn disabled_provider_is_refused_before_grant_lookup_and_grants_are_audited() {
        let (_directory, store) = fixture().await;
        provider(&store, false).await;
        assert_eq!(
            store
                .resolve_global_provider("account-a", "provider-a")
                .await
                .unwrap_err(),
            ProviderAccessRefusal::ProviderDisabled
        );
        store
            .create_provider_grant(
                "provider-a",
                "account",
                "account-a",
                Some("actor"),
                Some("127.0.0.1"),
                2,
            )
            .await
            .unwrap();
        let grant = store
            .list_provider_grants("provider-a")
            .await
            .unwrap()
            .remove(0);
        store
            .revoke_provider_grant("provider-a", &grant.id, Some("actor"), Some("127.0.0.1"), 3)
            .await
            .unwrap();
        let entries = store
            .list_audit(None, Some("actor".into()), None, 20)
            .await
            .unwrap();
        assert!(entries.iter().any(|entry| entry.action == "provider.grant"));
        assert!(
            entries
                .iter()
                .any(|entry| entry.action == "provider.revoke")
        );
        assert!(
            entries
                .iter()
                .all(|entry| entry.source_addr.as_deref() == Some("127.0.0.1"))
        );
    }

    #[tokio::test]
    async fn another_accounts_grant_does_not_cross_the_account_boundary() {
        let (_directory, store) = fixture().await;
        provider(&store, true).await;
        store
            .create_provider_grant("provider-a", "account", "account-a", None, None, 2)
            .await
            .unwrap();
        assert_eq!(
            store
                .resolve_global_provider("account-b", "provider-a")
                .await
                .unwrap_err(),
            ProviderAccessRefusal::ProviderNotAllowed
        );
    }

    #[tokio::test]
    async fn account_quota_defaults_to_unlimited_and_can_be_audited() {
        let (_directory, store) = fixture().await;
        assert_eq!(
            store.account_quota("account-a").await.unwrap(),
            AccountQuota::default()
        );
        let quota = AccountQuota {
            global_daily_token_budget: Some(20),
            storage_bytes: Some(100),
            coding_workspaces: Some(2),
        };
        store
            .set_account_quota("account-a", quota, Some("actor"), Some("127.0.0.1"), 5)
            .await
            .unwrap();
        assert_eq!(store.account_quota("account-a").await.unwrap(), quota);
    }

    #[test]
    fn schema_six_has_provider_tables_and_keeps_builtin_role_permissions() {
        let directory = tempfile::tempdir().unwrap();
        let store = SqliteControl::open_sync(directory.path().join("control.sqlite3")).unwrap();
        let connection = rusqlite::Connection::open(store.path()).unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, CONTROL_SCHEMA_VERSION);
        for table in ["global_providers", "provider_grants", "account_quotas"] {
            let exists: bool = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(exists, "missing {table}");
        }
        let roles = tokio_test_block_on_roles(&store);
        assert_eq!(roles, vec![("admin".into(), 22), ("user".into(), 10)]);
    }

    fn tokio_test_block_on_roles(store: &SqliteControl) -> Vec<(String, usize)> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                store
                    .list_roles()
                    .await
                    .unwrap()
                    .into_iter()
                    .map(|role| (role.name, role.permissions.len()))
                    .collect()
            })
    }
}
