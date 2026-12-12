//! Postgres implementations: providers.

use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

use crate::{
    AuditEntry, ControlError,
    provider_access::{AccountQuota, GlobalProvider, ProviderAccessRefusal, ProviderGrant},
};

use super::PostgresControl;

const PROVIDER_COLUMNS: &str =
    "id,name,kind,base_url,discovery_url,enabled,created_by,created_at_ms,updated_at_ms";

fn provider_from_row(row: &PgRow) -> Result<GlobalProvider, sqlx::Error> {
    Ok(GlobalProvider {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        kind: row.try_get("kind")?,
        base_url: row.try_get("base_url")?,
        discovery_url: row.try_get("discovery_url")?,
        enabled: row.try_get("enabled")?,
        created_by: row.try_get("created_by")?,
        created_at_ms: row.try_get("created_at_ms")?,
        updated_at_ms: row.try_get("updated_at_ms")?,
    })
}

fn grant_from_row(row: &PgRow) -> Result<ProviderGrant, sqlx::Error> {
    Ok(ProviderGrant {
        id: row.try_get("id")?,
        provider_id: row.try_get("provider_id")?,
        subject_type: row.try_get("subject_type")?,
        subject_id: row.try_get("subject_id")?,
        created_at_ms: row.try_get("created_at_ms")?,
    })
}

impl PostgresControl {
    pub async fn list_global_providers(&self) -> Result<Vec<GlobalProvider>, ControlError> {
        let rows = sqlx::query(&format!(
            "SELECT {PROVIDER_COLUMNS} FROM global_providers ORDER BY name,id"
        ))
        .fetch_all(self.pool())
        .await?;
        rows.iter()
            .map(provider_from_row)
            .collect::<Result<Vec<_>, _>>()
            .map_err(ControlError::from)
    }

    pub async fn global_provider(&self, id: &str) -> Result<Option<GlobalProvider>, ControlError> {
        let row = sqlx::query(&format!(
            "SELECT {PROVIDER_COLUMNS} FROM global_providers WHERE id=$1"
        ))
        .bind(id)
        .fetch_optional(self.pool())
        .await?;
        row.as_ref()
            .map(provider_from_row)
            .transpose()
            .map_err(ControlError::from)
    }

    pub async fn save_global_provider(
        &self,
        provider: GlobalProvider,
        actor: Option<&str>,
        source: Option<&str>,
    ) -> Result<bool, ControlError> {
        let mut tx = self.pool().begin().await?;
        let inserted: bool = sqlx::query(
            "INSERT INTO global_providers(id,name,kind,base_url,discovery_url,enabled,created_by,created_at_ms,updated_at_ms) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) \
             ON CONFLICT(id) DO UPDATE SET name=EXCLUDED.name,kind=EXCLUDED.kind,base_url=EXCLUDED.base_url,discovery_url=EXCLUDED.discovery_url,enabled=EXCLUDED.enabled,updated_at_ms=EXCLUDED.updated_at_ms \
             RETURNING (xmax = 0) AS inserted",
        )
        .bind(&provider.id)
        .bind(&provider.name)
        .bind(&provider.kind)
        .bind(&provider.base_url)
        .bind(provider.discovery_url.as_deref())
        .bind(provider.enabled)
        .bind(provider.created_by.as_deref())
        .bind(provider.created_at_ms)
        .bind(provider.updated_at_ms)
        .fetch_one(&mut *tx)
        .await?
        .try_get("inserted")?;

        PostgresControl::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor.map(str::to_owned),
                action: if inserted {
                    "provider.global.create"
                } else {
                    "provider.global.update"
                }
                .into(),
                target: Some(provider.id),
                result: "success".into(),
                detail_json: Some(serde_json::json!({"enabled":provider.enabled}).to_string()),
                source_addr: source.map(str::to_owned),
                created_at_ms: provider.updated_at_ms,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(inserted)
    }

    pub async fn set_global_provider_enabled(
        &self,
        id: &str,
        enabled: bool,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<bool, ControlError> {
        let mut tx = self.pool().begin().await?;
        let changed =
            sqlx::query("UPDATE global_providers SET enabled=$2,updated_at_ms=$3 WHERE id=$1")
                .bind(id)
                .bind(enabled)
                .bind(now)
                .execute(&mut *tx)
                .await?
                .rows_affected()
                > 0;
        if changed {
            PostgresControl::audit_in(
                &mut *tx,
                &AuditEntry {
                    id: Uuid::new_v4().to_string(),
                    actor_account_id: actor.map(str::to_owned),
                    action: if enabled {
                        "provider.global.enable"
                    } else {
                        "provider.global.disable"
                    }
                    .into(),
                    target: Some(id.to_owned()),
                    result: "success".into(),
                    detail_json: Some("{}".into()),
                    source_addr: source.map(str::to_owned),
                    created_at_ms: now,
                },
            )
            .await?;
        }
        tx.commit().await?;
        Ok(changed)
    }

    pub async fn list_provider_grants(
        &self,
        provider_id: &str,
    ) -> Result<Vec<ProviderGrant>, ControlError> {
        let rows = sqlx::query(
            "SELECT id,provider_id,subject_type,subject_id,created_at_ms FROM provider_grants WHERE provider_id=$1 ORDER BY subject_type,subject_id",
        )
        .bind(provider_id)
        .fetch_all(self.pool())
        .await?;
        rows.iter()
            .map(grant_from_row)
            .collect::<Result<Vec<_>, _>>()
            .map_err(ControlError::from)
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
        let mut tx = self.pool().begin().await?;
        let subject_exists: bool = if grant.subject_type == "account" {
            sqlx::query("SELECT EXISTS(SELECT 1 FROM accounts WHERE id=$1) AS subject_exists")
                .bind(&grant.subject_id)
                .fetch_one(&mut *tx)
                .await?
                .try_get("subject_exists")?
        } else {
            sqlx::query("SELECT EXISTS(SELECT 1 FROM roles WHERE id=$1) AS subject_exists")
                .bind(&grant.subject_id)
                .fetch_one(&mut *tx)
                .await?
                .try_get("subject_exists")?
        };
        if !subject_exists {
            return Err(ControlError("grant_subject_not_found".into()));
        }
        sqlx::query(
            "INSERT INTO provider_grants(id,provider_id,subject_type,subject_id,created_at_ms) VALUES($1,$2,$3,$4,$5)",
        )
        .bind(&grant.id)
        .bind(&grant.provider_id)
        .bind(&grant.subject_type)
        .bind(&grant.subject_id)
        .bind(grant.created_at_ms)
        .execute(&mut *tx)
        .await?;
        PostgresControl::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor.map(str::to_owned),
                action: "provider.grant".into(),
                target: Some(grant.provider_id.clone()),
                result: "success".into(),
                detail_json: Some(
                    serde_json::json!({
                        "subject_type":grant.subject_type,
                        "subject_id":grant.subject_id,
                        "grant_id":grant.id
                    })
                    .to_string(),
                ),
                source_addr: source.map(str::to_owned),
                created_at_ms: grant.created_at_ms,
            },
        )
        .await?;
        tx.commit().await?;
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
        let mut tx = self.pool().begin().await?;
        let subject = sqlx::query(
            "SELECT subject_type,subject_id FROM provider_grants WHERE provider_id=$1 AND id=$2",
        )
        .bind(provider_id)
        .bind(grant_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(subject) = subject else {
            tx.commit().await?;
            return Ok(false);
        };
        let subject_type: String = subject.try_get("subject_type")?;
        let subject_id: String = subject.try_get("subject_id")?;
        sqlx::query("DELETE FROM provider_grants WHERE provider_id=$1 AND id=$2")
            .bind(provider_id)
            .bind(grant_id)
            .execute(&mut *tx)
            .await?;
        PostgresControl::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor.map(str::to_owned),
                action: "provider.revoke".into(),
                target: Some(provider_id.to_owned()),
                result: "success".into(),
                detail_json: Some(
                    serde_json::json!({
                        "subject_type":subject_type,
                        "subject_id":subject_id,
                        "grant_id":grant_id
                    })
                    .to_string(),
                ),
                source_addr: source.map(str::to_owned),
                created_at_ms: now,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn resolve_global_provider(
        &self,
        account_id: &str,
        provider_id: &str,
    ) -> Result<GlobalProvider, ProviderAccessRefusal> {
        let result: Result<GlobalProvider, ControlError> = async {
            let account = sqlx::query(
                "SELECT role_id,disabled_at_ms,state FROM accounts WHERE id=$1",
            )
            .bind(account_id)
            .fetch_optional(self.pool())
            .await?;
            let Some(account) = account else {
                return Err(ControlError("provider_access:account_inactive".into()));
            };
            let role_id: Option<String> = account.try_get("role_id")?;
            let disabled_at_ms: Option<i64> = account.try_get("disabled_at_ms")?;
            let state: String = account.try_get("state")?;
            if state != "active" || disabled_at_ms.is_some() {
                return Err(ControlError("provider_access:account_inactive".into()));
            }

            let provider = sqlx::query(&format!(
                "SELECT {PROVIDER_COLUMNS} FROM global_providers WHERE id=$1"
            ))
            .bind(provider_id)
            .fetch_optional(self.pool())
            .await?;
            let Some(provider) = provider else {
                return Err(ControlError("provider_access:provider_not_allowed".into()));
            };
            let provider = provider_from_row(&provider)?;
            if !provider.enabled {
                return Err(ControlError("provider_access:provider_disabled".into()));
            }

            let granted: bool = sqlx::query(
                "SELECT EXISTS(SELECT 1 FROM provider_grants WHERE provider_id=$1 AND ((subject_type='account' AND subject_id=$2) OR (subject_type='role' AND subject_id=$3))) AS granted",
            )
            .bind(provider_id)
            .bind(account_id)
            .bind(role_id)
            .fetch_one(self.pool())
            .await?
            .try_get("granted")?;
            if !granted {
                return Err(ControlError("provider_access:provider_not_allowed".into()));
            }
            Ok(provider)
        }
        .await;
        result.map_err(|error| match error.0.as_str() {
            "provider_access:account_inactive" => ProviderAccessRefusal::AccountInactive,
            "provider_access:provider_disabled" => ProviderAccessRefusal::ProviderDisabled,
            _ => ProviderAccessRefusal::ProviderNotAllowed,
        })
    }

    pub async fn account_quota(&self, account_id: &str) -> Result<AccountQuota, ControlError> {
        let row = sqlx::query(
            "SELECT global_daily_token_budget,storage_bytes,coding_workspaces FROM account_quotas WHERE account_id=$1",
        )
        .bind(account_id)
        .fetch_optional(self.pool())
        .await?;
        let Some(row) = row else {
            return Ok(AccountQuota::default());
        };
        Ok(AccountQuota {
            global_daily_token_budget: row.try_get("global_daily_token_budget")?,
            storage_bytes: row.try_get("storage_bytes")?,
            coding_workspaces: row.try_get("coding_workspaces")?,
        })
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
        let mut tx = self.pool().begin().await?;
        sqlx::query(
            "INSERT INTO account_quotas(account_id,global_daily_token_budget,storage_bytes,coding_workspaces,updated_at_ms) VALUES($1,$2,$3,$4,$5) ON CONFLICT(account_id) DO UPDATE SET global_daily_token_budget=EXCLUDED.global_daily_token_budget,storage_bytes=EXCLUDED.storage_bytes,coding_workspaces=EXCLUDED.coding_workspaces,updated_at_ms=EXCLUDED.updated_at_ms",
        )
        .bind(account_id)
        .bind(quota.global_daily_token_budget)
        .bind(quota.storage_bytes)
        .bind(quota.coding_workspaces)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        PostgresControl::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor.map(str::to_owned),
                action: "account.quota.update".into(),
                target: Some(account_id.to_owned()),
                result: "success".into(),
                detail_json: Some(
                    serde_json::json!({
                        "global_daily_token_budget":quota.global_daily_token_budget,
                        "storage_bytes":quota.storage_bytes,
                        "coding_workspaces":quota.coding_workspaces
                    })
                    .to_string(),
                ),
                source_addr: source.map(str::to_owned),
                created_at_ms: now,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn fixture(enabled: bool) -> Option<crate::postgres::tests::SchemaGuard> {
        let guard = crate::postgres::tests::isolated().await?;
        sqlx::query(
            "INSERT INTO roles(id,name,permissions_json,created_at_ms,updated_at_ms) VALUES($1,$2,$3,$4,$5)",
        )
        .bind("role-member")
        .bind("member")
        .bind("[]")
        .bind(1_i64)
        .bind(1_i64)
        .execute(guard.control.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO roles(id,name,permissions_json,created_at_ms,updated_at_ms) VALUES($1,$2,$3,$4,$5)",
        )
        .bind("role-other")
        .bind("other")
        .bind("[]")
        .bind(1_i64)
        .bind(1_i64)
        .execute(guard.control.pool())
        .await
        .unwrap();
        for (id, username, role_id) in [
            ("account-member", "member", "role-member"),
            ("account-other", "other", "role-other"),
        ] {
            sqlx::query(
                "INSERT INTO accounts(id,username,display_name,password_hash,state,created_at_ms,updated_at_ms,data_root,role_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(id)
            .bind(username)
            .bind(username)
            .bind("test-hash")
            .bind("active")
            .bind(1_i64)
            .bind(1_i64)
            .bind(format!("/accounts/{id}"))
            .bind(role_id)
            .execute(guard.control.pool())
            .await
            .unwrap();
        }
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
        guard
            .control
            .save_global_provider(provider, None, None)
            .await
            .unwrap();
        Some(guard)
    }

    #[tokio::test]
    async fn role_grant_resolves_for_its_member() {
        let Some(guard) = fixture(true).await else {
            crate::postgres::tests::skip("provider access tests");
            return;
        };
        guard
            .control
            .create_provider_grant("provider-a", "role", "role-member", None, None, 2)
            .await
            .unwrap();
        let provider = guard
            .control
            .resolve_global_provider("account-member", "provider-a")
            .await
            .unwrap();
        assert_eq!(provider.id, "provider-a");
    }

    #[tokio::test]
    async fn another_accounts_grant_does_not_resolve() {
        let Some(guard) = fixture(true).await else {
            crate::postgres::tests::skip("provider access tests");
            return;
        };
        guard
            .control
            .create_provider_grant("provider-a", "account", "account-member", None, None, 2)
            .await
            .unwrap();
        assert_eq!(
            guard
                .control
                .resolve_global_provider("account-other", "provider-a")
                .await
                .unwrap_err(),
            ProviderAccessRefusal::ProviderNotAllowed
        );
    }

    #[tokio::test]
    async fn disabled_provider_is_refused_before_grant_lookup() {
        let Some(guard) = fixture(false).await else {
            crate::postgres::tests::skip("provider access tests");
            return;
        };
        assert_eq!(
            guard
                .control
                .resolve_global_provider("account-member", "provider-a")
                .await
                .unwrap_err(),
            ProviderAccessRefusal::ProviderDisabled
        );
    }

    #[tokio::test]
    async fn revoking_a_grant_removes_access() {
        let Some(guard) = fixture(true).await else {
            crate::postgres::tests::skip("provider access tests");
            return;
        };
        let grant = guard
            .control
            .create_provider_grant("provider-a", "account", "account-member", None, None, 2)
            .await
            .unwrap();
        assert!(
            guard
                .control
                .resolve_global_provider("account-member", "provider-a")
                .await
                .is_ok()
        );
        assert!(
            guard
                .control
                .revoke_provider_grant("provider-a", &grant.id, None, None, 3)
                .await
                .unwrap()
        );
        assert_eq!(
            guard
                .control
                .resolve_global_provider("account-member", "provider-a")
                .await
                .unwrap_err(),
            ProviderAccessRefusal::ProviderNotAllowed
        );
    }

    #[tokio::test]
    async fn quota_round_trips_and_missing_quota_is_unlimited() {
        let Some(guard) = fixture(true).await else {
            crate::postgres::tests::skip("provider access tests");
            return;
        };
        assert_eq!(
            guard.control.account_quota("account-member").await.unwrap(),
            AccountQuota::default()
        );
        let quota = AccountQuota {
            global_daily_token_budget: Some(20),
            storage_bytes: Some(100),
            coding_workspaces: Some(2),
        };
        guard
            .control
            .set_account_quota("account-member", quota, None, None, 5)
            .await
            .unwrap();
        assert_eq!(
            guard.control.account_quota("account-member").await.unwrap(),
            quota
        );
    }
}
