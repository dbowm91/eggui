//! Postgres implementations: roles, audit and audited mutations.

use crate::{Account, AuditEntry, ControlError, Role, SCHEDULE_KINDS, Session, default_data_root};
use sqlx::Row;
use uuid::Uuid;

const PERMISSIONS: &[&str] = &[
    "server.read",
    "server.manage",
    "accounts.read",
    "accounts.write",
    "roles.read",
    "roles.write",
    "sessions.read",
    "sessions.revoke",
    "audit.read",
    "providers.global.read",
    "providers.global.write",
    "providers.global.use",
    "chat.use",
    "memory.use",
    "bots.use",
    "agents.use",
    "coding.use",
    "space.use",
    "library.use",
    "schedules.use",
    "mcp.use",
    "tools.configure",
];

fn validate_role(name: &str, permissions: &[String]) -> Result<(), ControlError> {
    if name.trim().is_empty() || name.trim().len() > 64 {
        return Err(ControlError("invalid_role_name".into()));
    }
    if permissions
        .iter()
        .any(|permission| !PERMISSIONS.contains(&permission.as_str()))
    {
        return Err(ControlError("unknown_permission".into()));
    }
    let mut seen = std::collections::HashSet::new();
    if permissions
        .iter()
        .any(|permission| !seen.insert(permission))
    {
        return Err(ControlError("duplicate_permission".into()));
    }
    Ok(())
}

impl super::PostgresControl {
    pub async fn list_roles(&self) -> Result<Vec<Role>, ControlError> {
        let rows = sqlx::query(
            "SELECT r.id AS id, r.name AS name, r.builtin AS builtin, r.permissions_json AS permissions_json, r.created_at_ms AS created_at_ms, r.updated_at_ms AS updated_at_ms, COUNT(a.id) AS member_count FROM roles r LEFT JOIN accounts a ON a.role_id = r.id GROUP BY r.id ORDER BY r.builtin DESC, r.name",
        )
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|row| {
                let json: String = row.get("permissions_json");
                let permissions = serde_json::from_str(&json).map_err(|_| {
                    ControlError("Control database operation failed: Invalid query".into())
                })?;
                Ok(Role {
                    id: row.get("id"),
                    name: row.get("name"),
                    builtin: row.get("builtin"),
                    permissions,
                    created_at_ms: row.get("created_at_ms"),
                    updated_at_ms: row.get("updated_at_ms"),
                    member_count: row.get("member_count"),
                })
            })
            .collect()
    }

    pub async fn create_role(
        &self,
        role: Role,
        actor: Option<&str>,
        source: Option<&str>,
    ) -> Result<(), ControlError> {
        validate_role(&role.name, &role.permissions)?;
        let permissions_json = serde_json::to_string(&role.permissions)
            .map_err(|error| ControlError(error.to_string()))?;
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        sqlx::query(
            "INSERT INTO roles(id, name, builtin, permissions_json, created_at_ms, updated_at_ms) VALUES($1, $2, FALSE, $3, $4, $5)",
        )
        .bind(&role.id)
        .bind(&role.name)
        .bind(permissions_json)
        .bind(role.created_at_ms)
        .bind(role.updated_at_ms)
        .execute(&mut *tx)
        .await?;
        Self::bump_epoch_in(&mut tx).await?;
        Self::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor,
                action: "role.create".into(),
                target: Some(role.id),
                result: "success".into(),
                detail_json: Some("{}".into()),
                source_addr: source,
                created_at_ms: role.created_at_ms,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    // The role write carries its own audit context, so the argument list
    // is longer than the lint's default bound.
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
        validate_role(name, &permissions)?;
        let permissions_json =
            serde_json::to_string(&permissions).map_err(|error| ControlError(error.to_string()))?;
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        let row = sqlx::query(
            "SELECT builtin AS builtin, updated_at_ms AS updated_at_ms, name AS name FROM roles WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            return Err(ControlError("role_not_found".into()));
        };
        let builtin: bool = row.get("builtin");
        let updated: i64 = row.get("updated_at_ms");
        let old_name: String = row.get("name");
        if builtin {
            return Err(ControlError("builtin_role_immutable".into()));
        }
        if updated != expected_updated_at_ms {
            return Err(ControlError("conflict".into()));
        }
        sqlx::query(
            "UPDATE roles SET name = $2, permissions_json = $3, updated_at_ms = $4 WHERE id = $1 AND updated_at_ms = $5",
        )
        .bind(id)
        .bind(name)
        .bind(permissions_json)
        .bind(now)
        .bind(expected_updated_at_ms)
        .execute(&mut *tx)
        .await?;
        Self::bump_epoch_in(&mut tx).await?;
        Self::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor,
                action: "role.update".into(),
                target: Some(id.to_owned()),
                result: "success".into(),
                detail_json: Some(serde_json::json!({"previous_name": old_name}).to_string()),
                source_addr: source,
                created_at_ms: now,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn delete_role(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        let row = sqlx::query("SELECT builtin AS builtin FROM roles WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(row) = row else {
            return Err(ControlError("role_not_found".into()));
        };
        let builtin: bool = row.get("builtin");
        if builtin {
            return Err(ControlError("builtin_role_immutable".into()));
        }
        let members: i64 =
            sqlx::query("SELECT COUNT(*) AS member_count FROM accounts WHERE role_id = $1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?
                .get("member_count");
        if members > 0 {
            return Err(ControlError("role_has_members".into()));
        }
        sqlx::query("DELETE FROM roles WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        Self::bump_epoch_in(&mut tx).await?;
        Self::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor,
                action: "role.delete".into(),
                target: Some(id.to_owned()),
                result: "success".into(),
                detail_json: Some("{}".into()),
                source_addr: source,
                created_at_ms: now,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn permissions_for_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<String>, ControlError> {
        let raw: String = sqlx::query(
            "SELECT r.permissions_json AS permissions_json FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.id = $1",
        )
        .bind(account_id)
        .fetch_one(self.pool())
        .await?
        .get("permissions_json");
        serde_json::from_str(&raw)
            .map_err(|error| ControlError(format!("Invalid stored permissions: {error}")))
    }

    pub async fn append_audit(&self, entry: AuditEntry) -> Result<(), ControlError> {
        Self::audit_in(self.pool(), &entry).await
    }

    pub async fn list_audit(
        &self,
        action: Option<String>,
        actor: Option<String>,
        since: Option<i64>,
        limit: usize,
    ) -> Result<Vec<AuditEntry>, ControlError> {
        let rows = sqlx::query(
            "SELECT id AS id, actor_account_id AS actor_account_id, action AS action, target AS target, result AS result, detail_json AS detail_json, source_addr AS source_addr, created_at_ms AS created_at_ms FROM audit_log WHERE ($1::text IS NULL OR action = $1) AND ($2::text IS NULL OR actor_account_id = $2) AND ($3::bigint IS NULL OR created_at_ms >= $3) ORDER BY created_at_ms DESC, id DESC LIMIT $4",
        )
        .bind(action)
        .bind(actor)
        .bind(since)
        .bind(limit.min(500) as i64)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| AuditEntry {
                id: row.get("id"),
                actor_account_id: row.get("actor_account_id"),
                action: row.get("action"),
                target: row.get("target"),
                result: row.get("result"),
                detail_json: row.get("detail_json"),
                source_addr: row.get("source_addr"),
                created_at_ms: row.get("created_at_ms"),
            })
            .collect())
    }

    pub async fn list_live_sessions(&self) -> Result<Vec<Session>, ControlError> {
        let rows = sqlx::query(
            "SELECT id AS id, account_id AS account_id, token_hash AS token_hash, created_at_ms AS created_at_ms, last_seen_at_ms AS last_seen_at_ms, expires_at_ms AS expires_at_ms, revoked_at_ms AS revoked_at_ms, user_agent AS user_agent, source_addr AS source_addr FROM sessions WHERE revoked_at_ms IS NULL ORDER BY created_at_ms DESC",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| Session {
                id: row.get("id"),
                account_id: row.get("account_id"),
                token_hash: row.get("token_hash"),
                created_at_ms: row.get("created_at_ms"),
                last_seen_at_ms: row.get("last_seen_at_ms"),
                expires_at_ms: row.get("expires_at_ms"),
                revoked_at_ms: row.get("revoked_at_ms"),
                user_agent: row.get("user_agent"),
                source_addr: row.get("source_addr"),
            })
            .collect())
    }

    pub async fn insert_account_audited(
        &self,
        account: &Account,
        actor: Option<&str>,
        source: Option<&str>,
    ) -> Result<(), ControlError> {
        let account = account.clone();
        let root = if account.data_root.is_empty() {
            default_data_root(self.local_root(), &account.id)
        } else {
            account.data_root.clone()
        };
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        sqlx::query(
            "INSERT INTO accounts(id, username, display_name, password_hash, role_id, state, must_change_password, created_at_ms, updated_at_ms, last_login_at_ms, data_root, disabled_at_ms) VALUES($1, $2, $3, $4, COALESCE((SELECT id FROM roles WHERE id = $5), (SELECT id FROM roles WHERE name = $6)), $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(&account.id)
        .bind(&account.username)
        .bind(&account.display_name)
        .bind(&account.password_hash)
        .bind(&account.role_id)
        .bind(&account.role)
        .bind(&account.state)
        .bind(account.must_change_password)
        .bind(account.created_at_ms)
        .bind(account.updated_at_ms)
        .bind(account.last_login_at_ms)
        .bind(&root)
        .bind(account.disabled_at_ms)
        .execute(&mut *tx)
        .await?;
        for kind in SCHEDULE_KINDS {
            sqlx::query(
                "INSERT INTO account_schedule(account_id, kind, next_at_ms, lease_owner, lease_until_ms, updated_at_ms) VALUES($1, $2, $3, NULL, NULL, $3) ON CONFLICT(account_id, kind) DO NOTHING",
            )
            .bind(&account.id)
            .bind(kind)
            .bind(account.created_at_ms)
            .execute(&mut *tx)
            .await?;
        }
        Self::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor,
                action: "account.create".into(),
                target: Some(account.id),
                result: "success".into(),
                detail_json: Some("{}".into()),
                source_addr: source,
                created_at_ms: account.created_at_ms,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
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
        let role = role.map(str::to_owned);
        let state = state.map(str::to_owned);
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        // Serialize admin-membership changes before reading the membership count;
        // locking only the account being edited would allow two demotions to pass.
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(5_191_001_147_i64)
            .fetch_one(&mut *tx)
            .await?;
        let current = sqlx::query(
            "SELECT r.name AS role_name, a.state AS state FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.id = $1 FOR UPDATE OF a",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(current) = current else {
            return Err(ControlError("account_not_found".into()));
        };
        let old_role: String = current.get("role_name");
        let old_state: String = current.get("state");
        let target_role = role.clone().unwrap_or_else(|| old_role.clone());
        let target_state = state.clone().unwrap_or_else(|| old_state.clone());
        if old_role == "admin"
            && old_state == "active"
            && (target_role != "admin" || target_state != "active")
        {
            let count: i64 = sqlx::query(
                "SELECT COUNT(*) AS active_admins FROM accounts a JOIN roles r ON r.id = a.role_id WHERE r.name = 'admin' AND a.state = 'active' AND a.disabled_at_ms IS NULL",
            )
            .fetch_one(&mut *tx)
            .await?
            .get("active_admins");
            if count <= 1 {
                return Err(ControlError("last_admin".into()));
            }
        }
        if let Some(name) = role.as_deref() {
            let exists: bool =
                sqlx::query("SELECT EXISTS(SELECT 1 FROM roles WHERE name = $1) AS role_exists")
                    .bind(name)
                    .fetch_one(&mut *tx)
                    .await?
                    .get("role_exists");
            if !exists {
                return Err(ControlError("role_not_found".into()));
            }
        }
        sqlx::query(
            "UPDATE accounts SET role_id = COALESCE((SELECT id FROM roles WHERE name = $2), role_id), state = COALESCE($3, state), updated_at_ms = $4, disabled_at_ms = CASE WHEN COALESCE($3, state) = 'disabled' THEN $4 ELSE NULL END WHERE id = $1",
        )
        .bind(id)
        .bind(role.as_deref())
        .bind(state.as_deref())
        .bind(now)
        .execute(&mut *tx)
        .await?;
        Self::bump_epoch_in(&mut tx).await?;
        let action = if target_state != old_state {
            if target_state == "disabled" {
                "account.disable"
            } else {
                "account.enable"
            }
        } else {
            "account.update"
        };
        Self::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor,
                action: action.into(),
                target: Some(id.to_owned()),
                result: "success".into(),
                detail_json: Some(
                    serde_json::json!({
                        "role_changed": target_role != old_role,
                        "state_changed": target_state != old_state
                    })
                    .to_string(),
                ),
                source_addr: source,
                created_at_ms: now,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn reset_password_audited(
        &self,
        id: &str,
        hash: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<u64, ControlError> {
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        let changed = sqlx::query(
            "UPDATE accounts SET password_hash = $2, must_change_password = TRUE, updated_at_ms = $3 WHERE id = $1",
        )
        .bind(id)
        .bind(hash)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if changed == 0 {
            return Err(ControlError("account_not_found".into()));
        }
        let revoked = sqlx::query(
            "UPDATE sessions SET revoked_at_ms = $2 WHERE account_id = $1 AND revoked_at_ms IS NULL",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        Self::bump_epoch_in(&mut tx).await?;
        Self::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor,
                action: "password.reset".into(),
                target: Some(id.to_owned()),
                result: "success".into(),
                detail_json: Some(serde_json::json!({"sessions_revoked": revoked}).to_string()),
                source_addr: source,
                created_at_ms: now,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(revoked)
    }

    pub async fn change_password_audited(
        &self,
        id: &str,
        hash: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        sqlx::query(
            "UPDATE accounts SET password_hash = $2, must_change_password = FALSE, updated_at_ms = $3 WHERE id = $1",
        )
        .bind(id)
        .bind(hash)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        Self::bump_epoch_in(&mut tx).await?;
        let _revoked = sqlx::query(
            "UPDATE sessions SET revoked_at_ms = $2 WHERE account_id = $1 AND revoked_at_ms IS NULL",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        Self::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor,
                action: "password.change".into(),
                target: Some(id.to_owned()),
                result: "success".into(),
                detail_json: Some("{}".into()),
                source_addr: source,
                created_at_ms: now,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn set_server_setting_audited(
        &self,
        key: &str,
        value: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        self.set_server_settings_audited(&[(key.to_owned(), value.to_owned())], actor, source, now)
            .await
    }

    pub async fn set_server_settings_audited(
        &self,
        settings: &[(String, String)],
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        for (key, value) in settings {
            sqlx::query(
                "INSERT INTO server_settings(key, value) VALUES($1, $2) ON CONFLICT(key) DO UPDATE SET value = EXCLUDED.value",
            )
            .bind(key)
            .bind(value)
            .execute(&mut *tx)
            .await?;
            Self::audit_in(
                &mut *tx,
                &AuditEntry {
                    id: Uuid::new_v4().to_string(),
                    actor_account_id: actor.clone(),
                    action: "server.settings.write".into(),
                    target: Some(key.clone()),
                    result: "success".into(),
                    detail_json: Some("{}".into()),
                    source_addr: source.clone(),
                    created_at_ms: now,
                },
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn insert_session_audited(
        &self,
        session: &Session,
        source: Option<&str>,
    ) -> Result<(), ControlError> {
        let session = session.clone();
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        sqlx::query(
            "INSERT INTO sessions(id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr) VALUES($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(&session.id)
        .bind(&session.account_id)
        .bind(&session.token_hash)
        .bind(session.created_at_ms)
        .bind(session.last_seen_at_ms)
        .bind(session.expires_at_ms)
        .bind(session.revoked_at_ms)
        .bind(session.user_agent.as_deref())
        .bind(session.source_addr.as_deref())
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE accounts SET last_login_at_ms = $2 WHERE id = $1")
            .bind(&session.account_id)
            .bind(session.created_at_ms)
            .execute(&mut *tx)
            .await?;
        Self::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: Some(session.account_id.clone()),
                action: "login".into(),
                target: Some(session.id),
                result: "success".into(),
                detail_json: Some("{}".into()),
                source_addr: source,
                created_at_ms: session.created_at_ms,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn logout_session_audited(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<bool, ControlError> {
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        let changed = sqlx::query(
            "UPDATE sessions SET revoked_at_ms = $2 WHERE id = $1 AND revoked_at_ms IS NULL",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if changed > 0 {
            Self::bump_epoch_in(&mut tx).await?;
            Self::audit_in(
                &mut *tx,
                &AuditEntry {
                    id: Uuid::new_v4().to_string(),
                    actor_account_id: actor,
                    action: "logout".into(),
                    target: Some(id.to_owned()),
                    result: "success".into(),
                    detail_json: Some("{}".into()),
                    source_addr: source,
                    created_at_ms: now,
                },
            )
            .await?;
        }
        tx.commit().await?;
        Ok(changed > 0)
    }

    pub async fn revoke_session_audited(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<bool, ControlError> {
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        let changed = sqlx::query(
            "UPDATE sessions SET revoked_at_ms = $2 WHERE id = $1 AND revoked_at_ms IS NULL",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if changed > 0 {
            Self::bump_epoch_in(&mut tx).await?;
            Self::audit_in(
                &mut *tx,
                &AuditEntry {
                    id: Uuid::new_v4().to_string(),
                    actor_account_id: actor,
                    action: "session.revoke".into(),
                    target: Some(id.to_owned()),
                    result: "success".into(),
                    detail_json: Some("{}".into()),
                    source_addr: source,
                    created_at_ms: now,
                },
            )
            .await?;
        }
        tx.commit().await?;
        Ok(changed > 0)
    }

    pub async fn revoke_account_sessions_audited(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<u64, ControlError> {
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        let mut tx = self.pool().begin().await?;
        let revoked = sqlx::query(
            "UPDATE sessions SET revoked_at_ms = $2 WHERE account_id = $1 AND revoked_at_ms IS NULL",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if revoked > 0 {
            Self::bump_epoch_in(&mut tx).await?;
        }
        Self::audit_in(
            &mut *tx,
            &AuditEntry {
                id: Uuid::new_v4().to_string(),
                actor_account_id: actor,
                action: "session.revoke_all".into(),
                target: Some(id.to_owned()),
                result: "success".into(),
                detail_json: Some(serde_json::json!({"revoked_count": revoked}).to_string()),
                source_addr: source,
                created_at_ms: now,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(revoked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn seed_role(
        control: &super::super::PostgresControl,
        id: &str,
        name: &str,
        builtin: bool,
    ) {
        sqlx::query(
            "INSERT INTO roles(id, name, builtin, permissions_json, created_at_ms, updated_at_ms) VALUES($1, $2, $3, '[]', 1, 1) ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(name)
        .bind(builtin)
        .execute(control.pool())
        .await
        .unwrap();
    }

    async fn seed_account(control: &super::super::PostgresControl, id: &str, role_id: &str) {
        sqlx::query(
            "INSERT INTO accounts(id, username, display_name, password_hash, state, created_at_ms, updated_at_ms, data_root, role_id) VALUES($1, $2, $2, 'hash', 'active', 1, 1, $3, $4)",
        )
        .bind(id)
        .bind(id)
        .bind(format!("test-root/{id}"))
        .bind(role_id)
        .execute(control.pool())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn builtin_role_cannot_be_deleted() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("EGGUI_TEST_POSTGRES is unset");
            return;
        };
        let error = guard
            .control
            .delete_role("admin", None, None, 2)
            .await
            .unwrap_err();
        assert_eq!(error.0, "builtin_role_immutable");
        assert!(
            guard
                .control
                .list_audit(None, None, None, 500)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn role_with_a_member_cannot_be_deleted() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("EGGUI_TEST_POSTGRES is unset");
            return;
        };
        seed_role(&guard.control, "custom-role", "custom", false).await;
        seed_account(&guard.control, "member-account", "custom-role").await;
        let error = guard
            .control
            .delete_role("custom-role", None, None, 2)
            .await
            .unwrap_err();
        assert_eq!(error.0, "role_has_members");
        assert!(
            guard
                .control
                .list_audit(None, None, None, 500)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn last_active_admin_cannot_be_demoted() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("EGGUI_TEST_POSTGRES is unset");
            return;
        };
        seed_account(&guard.control, "only-admin", "admin").await;
        let error = guard
            .control
            .update_account_audited("only-admin", Some("user"), None, None, None, 2)
            .await
            .unwrap_err();
        assert_eq!(error.0, "last_admin");
        assert!(
            guard
                .control
                .list_audit(None, None, None, 500)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn password_reset_revokes_sessions_and_writes_audit_row() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("EGGUI_TEST_POSTGRES is unset");
            return;
        };
        seed_account(&guard.control, "password-account", "user").await;
        let session = Session {
            id: "password-session".into(),
            account_id: "password-account".into(),
            token_hash: "session-hash".into(),
            created_at_ms: 3,
            last_seen_at_ms: 3,
            expires_at_ms: 10_000,
            revoked_at_ms: None,
            user_agent: Some("test-agent".into()),
            source_addr: Some("192.0.2.1".into()),
        };
        guard
            .control
            .insert_session_audited(&session, Some("192.0.2.2"))
            .await
            .unwrap();
        let revoked = guard
            .control
            .reset_password_audited(
                "password-account",
                "replacement-hash",
                Some("actor"),
                Some("192.0.2.3"),
                4,
            )
            .await
            .unwrap();
        assert_eq!(revoked, 1);
        let session_row =
            sqlx::query("SELECT revoked_at_ms AS revoked_at_ms FROM sessions WHERE id = $1")
                .bind("password-session")
                .fetch_one(guard.control.pool())
                .await
                .unwrap();
        let revoked_at_ms: Option<i64> = session_row.get("revoked_at_ms");
        assert_eq!(revoked_at_ms, Some(4));
        let audit = guard
            .control
            .list_audit(Some("password.reset".into()), None, None, 500)
            .await
            .unwrap();
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0].actor_account_id.as_deref(), Some("actor"));
        assert_eq!(audit[0].target.as_deref(), Some("password-account"));
        assert_eq!(audit[0].result, "success");
        assert_eq!(audit[0].source_addr.as_deref(), Some("192.0.2.3"));
        let detail: serde_json::Value =
            serde_json::from_str(audit[0].detail_json.as_deref().unwrap()).unwrap();
        assert_eq!(detail["sessions_revoked"], 1);
    }

    #[tokio::test]
    async fn list_audit_filters_by_action() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("EGGUI_TEST_POSTGRES is unset");
            return;
        };
        for (id, action, created_at_ms) in [("first", "role.create", 1), ("second", "login", 2)] {
            guard
                .control
                .append_audit(AuditEntry {
                    id: id.into(),
                    actor_account_id: None,
                    action: action.into(),
                    target: None,
                    result: "success".into(),
                    detail_json: Some("{}".into()),
                    source_addr: None,
                    created_at_ms,
                })
                .await
                .unwrap();
        }
        let rows = guard
            .control
            .list_audit(Some("role.create".into()), None, None, 500)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "first");
        assert_eq!(rows[0].action, "role.create");
    }
}
