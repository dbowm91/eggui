//! Postgres implementations: accounts.

use std::collections::BTreeMap;

use sqlx::{Row, postgres::PgRow};

use super::PostgresControl;
use crate::{Account, ContentSchemaCounts, ControlError, LaggingContentAccount};

fn account_from_row(row: &PgRow) -> Account {
    Account {
        id: row.get::<String, _>("id"),
        username: row.get::<String, _>("username"),
        display_name: row.get::<String, _>("display_name"),
        password_hash: row.get::<String, _>("password_hash"),
        role: row.get::<String, _>("role_name"),
        role_id: row.get::<String, _>("role_id"),
        state: row.get::<String, _>("state"),
        data_root: row.get::<String, _>("data_root"),
        disabled_at_ms: row.get::<Option<i64>, _>("disabled_at_ms"),
        must_change_password: row.get::<bool, _>("must_change_password"),
        created_at_ms: row.get::<i64, _>("created_at_ms"),
        updated_at_ms: row.get::<i64, _>("updated_at_ms"),
        last_login_at_ms: row.get::<Option<i64>, _>("last_login_at_ms"),
    }
}

impl PostgresControl {
    /// The number of accounts. Zero means a fresh install.
    pub async fn account_count(&self) -> Result<i64, ControlError> {
        let row = sqlx::query("SELECT COUNT(*) AS count FROM accounts")
            .fetch_one(self.pool())
            .await?;
        Ok(row.get::<i64, _>("count"))
    }

    /// Return a bounded slice of accounts whose content inventory is unknown.
    pub async fn accounts_after(
        &self,
        after_id: Option<String>,
        limit: usize,
    ) -> Result<Vec<Account>, ControlError> {
        let rows = sqlx::query(
            "SELECT a.id, a.username, a.display_name, a.password_hash, r.name AS role_name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.content_checked_at_ms IS NULL AND ($1 IS NULL OR a.id > $1) ORDER BY a.id LIMIT $2",
        )
        .bind(after_id)
        .bind(limit.clamp(1, 128) as i64)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(account_from_row).collect())
    }

    /// H009: the content schema recorded for one account, if it was checked.
    pub async fn content_schema_of(&self, account_id: &str) -> Result<Option<i64>, ControlError> {
        let row = sqlx::query("SELECT content_schema_version FROM accounts WHERE id = $1")
            .bind(account_id)
            .fetch_one(self.pool())
            .await?;
        Ok(row.get::<Option<i64>, _>("content_schema_version"))
    }

    /// Persist the content schema known after an account database was opened.
    pub async fn record_content_schema(
        &self,
        account_id: &str,
        version: i64,
        checked_at_ms: i64,
    ) -> Result<(), ControlError> {
        sqlx::query(
            "UPDATE accounts SET content_schema_version = $2, content_checked_at_ms = $3 WHERE id = $1",
        )
        .bind(account_id)
        .bind(version)
        .bind(checked_at_ms)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Aggregate current, lagging and not-yet-checked content schemas.
    pub async fn content_schema_counts(
        &self,
        current: i64,
    ) -> Result<ContentSchemaCounts, ControlError> {
        let row = sqlx::query(
            "SELECT SUM(CASE WHEN content_checked_at_ms IS NOT NULL AND content_schema_version >= $1 THEN 1 ELSE 0 END) AS current_count, SUM(CASE WHEN content_checked_at_ms IS NOT NULL AND content_schema_version < $1 THEN 1 ELSE 0 END) AS lagging_count, SUM(CASE WHEN content_checked_at_ms IS NULL OR content_schema_version IS NULL THEN 1 ELSE 0 END) AS unknown_count FROM accounts",
        )
        .bind(current)
        .fetch_one(self.pool())
        .await?;
        Ok(ContentSchemaCounts {
            current: row.get::<Option<i64>, _>("current_count").unwrap_or(0),
            lagging: row.get::<Option<i64>, _>("lagging_count").unwrap_or(0),
            unknown: row.get::<Option<i64>, _>("unknown_count").unwrap_or(0),
        })
    }

    /// List known lagging accounts without reading their content.
    pub async fn lagging_content_accounts(
        &self,
        current: i64,
    ) -> Result<Vec<LaggingContentAccount>, ControlError> {
        let rows = sqlx::query(
            "SELECT id, username, content_schema_version FROM accounts WHERE content_checked_at_ms IS NOT NULL AND content_schema_version < $1 ORDER BY username, id",
        )
        .bind(current)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .iter()
            .map(|row| LaggingContentAccount {
                id: row.get::<String, _>("id"),
                username: row.get::<String, _>("username"),
                content_schema_version: row.get::<i64, _>("content_schema_version"),
            })
            .collect())
    }

    /// Every account, oldest first.
    pub async fn list_accounts(&self) -> Result<Vec<Account>, ControlError> {
        let rows = sqlx::query(
            "SELECT a.id, a.username, a.display_name, a.password_hash, r.name AS role_name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id ORDER BY a.created_at_ms, a.id",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(account_from_row).collect())
    }

    /// The accounts that are eligible to serve content.
    pub async fn accounts_to_service(&self) -> Result<Vec<Account>, ControlError> {
        let rows = sqlx::query(
            "SELECT a.id, a.username, a.display_name, a.password_hash, r.name AS role_name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.state = 'active' AND a.disabled_at_ms IS NULL ORDER BY a.created_at_ms, a.id",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(account_from_row).collect())
    }

    /// A bounded account page ordered by the stable (created_at_ms, id) key.
    pub async fn list_accounts_page(
        &self,
        limit: usize,
        after: Option<(i64, String)>,
    ) -> Result<Vec<Account>, ControlError> {
        let limit = i64::try_from(limit.saturating_add(1)).unwrap_or(1001);
        let rows = if let Some((created_at_ms, id)) = after {
            sqlx::query("SELECT a.id, a.username, a.display_name, a.password_hash, r.name AS role_name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id WHERE (a.created_at_ms > $1 OR (a.created_at_ms = $1 AND a.id > $2)) ORDER BY a.created_at_ms, a.id LIMIT $3")
                .bind(created_at_ms).bind(id).bind(limit).fetch_all(self.pool()).await?
        } else {
            sqlx::query("SELECT a.id, a.username, a.display_name, a.password_hash, r.name AS role_name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id ORDER BY a.created_at_ms, a.id LIMIT $1")
                .bind(limit).fetch_all(self.pool()).await?
        };
        Ok(rows.iter().map(account_from_row).collect())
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
        let rows = sqlx::query(
            "SELECT a.id, a.username, a.display_name, a.password_hash, r.name AS role_name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.state = 'active' AND a.disabled_at_ms IS NULL AND a.id = ANY($1)",
        )
        .bind(ids)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(account_from_row).collect())
    }

    /// Look an account up by username.
    pub async fn account_by_username(
        &self,
        username: &str,
    ) -> Result<Option<Account>, ControlError> {
        let row = sqlx::query(
            "SELECT a.id, a.username, a.display_name, a.password_hash, r.name AS role_name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.username = $1",
        )
        .bind(username)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(account_from_row))
    }

    /// Look an account up by id.
    pub async fn account_by_id(&self, id: &str) -> Result<Option<Account>, ControlError> {
        let row = sqlx::query(
            "SELECT a.id, a.username, a.display_name, a.password_hash, r.name AS role_name, a.state, a.must_change_password, a.created_at_ms, a.updated_at_ms, a.last_login_at_ms, a.data_root, a.disabled_at_ms, a.role_id FROM accounts a JOIN roles r ON r.id = a.role_id WHERE a.id = $1",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(account_from_row))
    }

    /// Insert an account.
    pub async fn insert_account(&self, account: &Account) -> Result<(), ControlError> {
        let data_root = if account.data_root.is_empty() {
            crate::default_data_root(self.local_root(), &account.id)
        } else {
            account.data_root.clone()
        };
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
        .bind(data_root)
        .bind(account.disabled_at_ms)
        .execute(&mut *tx)
        .await?;

        for kind in crate::SCHEDULE_KINDS {
            sqlx::query(
                "INSERT INTO account_schedule(account_id, kind, next_at_ms, lease_owner, lease_until_ms, updated_at_ms) VALUES($1, $2, $3, NULL, NULL, $3) ON CONFLICT (account_id, kind) DO NOTHING",
            )
            .bind(&account.id)
            .bind(kind)
            .bind(account.created_at_ms)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Replace an account's password hash and its forced-change flag.
    pub async fn set_password(
        &self,
        account_id: &str,
        password_hash: &str,
        must_change_password: bool,
        updated_at_ms: i64,
    ) -> Result<(), ControlError> {
        sqlx::query(
            "UPDATE accounts SET password_hash = $2, must_change_password = $3, updated_at_ms = $4 WHERE id = $1",
        )
        .bind(account_id)
        .bind(password_hash)
        .bind(must_change_password)
        .bind(updated_at_ms)
        .execute(self.pool())
        .await?;
        Ok(())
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
        let result = sqlx::query("UPDATE accounts SET data_root = $2 WHERE id = $1")
            .bind(account_id)
            .bind(data_root)
            .execute(self.pool())
            .await?;
        if result.rows_affected() == 0 {
            return Err(ControlError(format!("Account {account_id} was not found.")));
        }
        Ok(())
    }

    /// Set an account's disabled timestamp.
    pub async fn set_disabled_at(
        &self,
        account_id: &str,
        disabled_at_ms: Option<i64>,
    ) -> Result<(), ControlError> {
        sqlx::query("UPDATE accounts SET disabled_at_ms = $2 WHERE id = $1")
            .bind(account_id)
            .bind(disabled_at_ms)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Record a successful login.
    pub async fn touch_last_login(&self, account_id: &str, at_ms: i64) -> Result<(), ControlError> {
        sqlx::query("UPDATE accounts SET last_login_at_ms = $2 WHERE id = $1")
            .bind(account_id)
            .bind(at_ms)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Read a server setting.
    pub async fn server_setting(&self, key: &str) -> Result<Option<String>, ControlError> {
        let row = sqlx::query("SELECT value FROM server_settings WHERE key = $1")
            .bind(key)
            .fetch_optional(self.pool())
            .await?;
        Ok(row.map(|row| row.get::<String, _>("value")))
    }

    /// Read every server setting whose key starts with the given prefix.
    ///
    /// The prefix is compared as a literal, not as a wildcard pattern, so an
    /// account id can never widen the match.
    pub async fn server_settings_with_prefix(
        &self,
        prefix: &str,
    ) -> Result<BTreeMap<String, String>, ControlError> {
        let rows = sqlx::query(
            "SELECT key, value FROM server_settings WHERE substr(key, 1, length($1)) = $1 ORDER BY key",
        )
        .bind(prefix)
        .fetch_all(self.pool())
        .await?;
        let mut settings = BTreeMap::new();
        for row in rows {
            let key: String = row.get("key");
            let value: String = row.get("value");
            settings.insert(key, value);
        }
        Ok(settings)
    }

    /// Read exact server setting keys; callers cap each query at 500 keys.
    pub async fn server_settings_by_keys(
        &self,
        keys: &[String],
    ) -> Result<BTreeMap<String, String>, ControlError> {
        if keys.is_empty() {
            return Ok(BTreeMap::new());
        }
        let rows = sqlx::query("SELECT key,value FROM server_settings WHERE key=ANY($1)")
            .bind(keys.to_vec())
            .fetch_all(self.pool())
            .await?;
        let mut settings = BTreeMap::new();
        for row in rows {
            settings.insert(row.get::<String, _>("key"), row.get::<String, _>("value"));
        }
        Ok(settings)
    }

    /// Write a server setting.
    pub async fn set_server_setting(&self, key: &str, value: &str) -> Result<(), ControlError> {
        sqlx::query(
            "INSERT INTO server_settings(key, value) VALUES($1, $2) ON CONFLICT(key) DO UPDATE SET value = EXCLUDED.value",
        )
        .bind(key)
        .bind(value)
        .execute(self.pool())
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Row;

    async fn seed_roles(control: &PostgresControl) {
        for (id, name) in [("role-admin", "admin"), ("role-user", "user")] {
            sqlx::query(
                "INSERT INTO roles(id, name, builtin, permissions_json, created_at_ms, updated_at_ms) VALUES($1, $2, TRUE, '[]', 1, 1) ON CONFLICT DO NOTHING",
            )
            .bind(id)
            .bind(name)
            .execute(control.pool())
            .await
            .unwrap();
        }
    }

    fn account(id: &str, username: &str, role_id: &str, role: &str, created_at_ms: i64) -> Account {
        Account {
            id: id.into(),
            username: username.into(),
            display_name: username.into(),
            password_hash: format!("hash-{username}"),
            role: role.into(),
            role_id: role_id.into(),
            state: "active".into(),
            data_root: format!("/accounts/{id}"),
            disabled_at_ms: None,
            must_change_password: username == "beta",
            created_at_ms,
            updated_at_ms: created_at_ms,
            last_login_at_ms: None,
        }
    }

    #[tokio::test]
    async fn inserting_accounts_round_trips_and_seeds_schedules() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("account round-trip and schedule test");
            return;
        };
        seed_roles(&guard.control).await;

        let alpha = account("account-a", "alpha", "role-admin", "admin", 10);
        let beta = account("account-b", "beta", "missing-role-id", "user", 20);
        guard.control.insert_account(&alpha).await.unwrap();
        guard.control.insert_account(&beta).await.unwrap();

        assert_eq!(guard.control.account_count().await.unwrap(), 2);
        let by_username = guard
            .control
            .account_by_username("alpha")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(by_username.id, alpha.id);
        assert_eq!(by_username.role, "admin");
        let by_id = guard
            .control
            .account_by_id("account-b")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(by_id.username, "beta");
        assert_eq!(by_id.role_id, "user");
        assert!(by_id.must_change_password);

        let listed = guard.control.list_accounts().await.unwrap();
        assert_eq!(
            listed.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["account-a", "account-b"]
        );
        assert_eq!(
            guard.control.accounts_after(None, 0).await.unwrap().len(),
            1
        );
        assert_eq!(
            guard
                .control
                .accounts_after(Some("account-a".into()), 128)
                .await
                .unwrap()[0]
                .id,
            "account-b"
        );
        let among = guard
            .control
            .accounts_to_service_among(&["account-a".into(), "account-b".into(), "missing".into()])
            .await
            .unwrap();
        assert_eq!(among.len(), 2);

        for id in [&alpha.id, &beta.id] {
            let row =
                sqlx::query("SELECT COUNT(*) AS count FROM account_schedule WHERE account_id = $1")
                    .bind(id)
                    .fetch_one(guard.control.pool())
                    .await
                    .unwrap();
            assert_eq!(
                row.get::<i64, _>("count"),
                crate::SCHEDULE_KINDS.len() as i64
            );
        }
    }

    #[tokio::test]
    async fn content_schema_counts_separate_current_lagging_and_unknown() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("content-schema counts test");
            return;
        };
        seed_roles(&guard.control).await;
        for (id, name, version) in [
            ("current", "current", Some(6)),
            ("lagging", "lagging", Some(4)),
            ("unknown", "unknown", None),
        ] {
            let row = account(id, name, "role-user", "user", 10);
            guard.control.insert_account(&row).await.unwrap();
            if let Some(version) = version {
                guard
                    .control
                    .record_content_schema(id, version, 100)
                    .await
                    .unwrap();
            }
        }
        let counts = guard.control.content_schema_counts(6).await.unwrap();
        assert_eq!(
            counts,
            ContentSchemaCounts {
                current: 1,
                lagging: 1,
                unknown: 1,
            }
        );
        let lagging = guard.control.lagging_content_accounts(6).await.unwrap();
        assert_eq!(lagging.len(), 1);
        assert_eq!(lagging[0].id, "lagging");
        assert_eq!(lagging[0].content_schema_version, 4);
        assert_eq!(
            guard.control.content_schema_of("current").await.unwrap(),
            Some(6)
        );
    }

    #[tokio::test]
    async fn account_mutations_preserve_named_errors() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("account mutation error test");
            return;
        };
        seed_roles(&guard.control).await;

        let missing_role = guard
            .control
            .set_role("absent", "user", 30)
            .await
            .unwrap_err();
        assert_eq!(missing_role.0, "account_not_found");
        let missing_state = guard
            .control
            .set_state("absent", "disabled", 30)
            .await
            .unwrap_err();
        assert_eq!(missing_state.0, "account_not_found");

        let existing = account("account-existing", "existing", "role-user", "user", 10);
        guard.control.insert_account(&existing).await.unwrap();
        let unknown_role = guard
            .control
            .set_role("account-existing", "not-a-role", 30)
            .await
            .unwrap_err();
        assert_eq!(unknown_role.0, "role_not_found");
        assert_eq!(
            guard
                .control
                .set_data_root("absent", "/new-root")
                .await
                .unwrap_err()
                .0,
            "Account absent was not found."
        );
    }
}
