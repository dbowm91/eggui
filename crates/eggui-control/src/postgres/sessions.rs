//! Postgres implementations: sessions.

use sqlx::{Row, postgres::PgRow};

use super::PostgresControl;
use crate::{ControlError, Session};

impl PostgresControl {
    /// Insert a session.
    pub async fn insert_session(&self, session: &Session) -> Result<(), ControlError> {
        sqlx::query(
            "INSERT INTO sessions(id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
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
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Look a session up by the hash of its token.
    pub async fn session_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<Session>, ControlError> {
        let row = sqlx::query(
            "SELECT id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr FROM sessions WHERE token_hash = $1",
        )
        .bind(token_hash)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(session_from_row))
    }

    /// Record that a session was seen.
    pub async fn touch_session(
        &self,
        session_id: &str,
        last_seen_at_ms: i64,
        expires_at_ms: i64,
    ) -> Result<(), ControlError> {
        sqlx::query(
            "UPDATE sessions SET last_seen_at_ms = GREATEST(last_seen_at_ms, $2), expires_at_ms = GREATEST(expires_at_ms, $3) WHERE id = $1 AND revoked_at_ms IS NULL AND expires_at_ms > $2",
        )
            .bind(session_id)
            .bind(last_seen_at_ms)
            .bind(expires_at_ms)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Revoke one session.
    pub async fn revoke_session(
        &self,
        session_id: &str,
        revoked_at_ms: i64,
    ) -> Result<(), ControlError> {
        let mut transaction = self.pool().begin().await?;
        let revoked = sqlx::query(
            "UPDATE sessions SET revoked_at_ms = $2 WHERE id = $1 AND revoked_at_ms IS NULL",
        )
        .bind(session_id)
        .bind(revoked_at_ms)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        if revoked > 0 {
            Self::bump_epoch_in(&mut transaction).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    /// The installation's session epoch.
    ///
    /// Every node reads it at most every five seconds. A revocation moves it
    /// forward, so a node that cached a session stops trusting its copy
    /// without every request reading the sessions table.
    pub async fn session_epoch(&self) -> Result<i64, ControlError> {
        let row = sqlx::query("SELECT epoch FROM session_epoch WHERE id = 1")
            .fetch_one(self.pool())
            .await?;
        Ok(row.get("epoch"))
    }

    /// Move the session epoch forward by one.
    pub async fn bump_session_epoch(&self) -> Result<(), ControlError> {
        let mut transaction = self.pool().begin().await?;
        Self::bump_epoch_in(&mut transaction).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Revoke every session of one account except the named one.
    pub async fn revoke_other_sessions(
        &self,
        account_id: &str,
        keep_session_id: Option<&str>,
        revoked_at_ms: i64,
    ) -> Result<u64, ControlError> {
        let mut transaction = self.pool().begin().await?;
        let revoked = sqlx::query(
            "UPDATE sessions SET revoked_at_ms = $3 WHERE account_id = $1 AND revoked_at_ms IS NULL AND ($2::TEXT IS NULL OR id <> $2)",
        )
        .bind(account_id)
        .bind(keep_session_id)
        .bind(revoked_at_ms)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        if revoked > 0 {
            Self::bump_epoch_in(&mut transaction).await?;
        }
        transaction.commit().await?;
        Ok(revoked)
    }

    /// Revoke every session of one account, including the named one.
    pub async fn revoke_account_sessions(
        &self,
        account_id: &str,
        revoked_at_ms: i64,
    ) -> Result<u64, ControlError> {
        let mut transaction = self.pool().begin().await?;
        let revoked = sqlx::query(
            "UPDATE sessions SET revoked_at_ms = $2 WHERE account_id = $1 AND revoked_at_ms IS NULL",
        )
        .bind(account_id)
        .bind(revoked_at_ms)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        if revoked > 0 {
            Self::bump_epoch_in(&mut transaction).await?;
        }
        transaction.commit().await?;
        Ok(revoked)
    }

    /// Move the epoch forward inside a transaction, so a revocation and its
    /// bump commit together or not at all.
    ///
    /// It is shared with the audited revocations and the password resets,
    /// which live in `roles_audit`.
    pub(super) async fn bump_epoch_in(
        transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Result<(), ControlError> {
        sqlx::query("UPDATE session_epoch SET epoch = epoch + 1 WHERE id = 1")
            .execute(&mut **transaction)
            .await?;
        Ok(())
    }

    /// The live sessions of one account, newest first.
    pub async fn list_account_sessions(
        &self,
        account_id: &str,
    ) -> Result<Vec<Session>, ControlError> {
        let rows = sqlx::query(
            "SELECT id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr FROM sessions WHERE account_id = $1 AND revoked_at_ms IS NULL ORDER BY created_at_ms DESC, id",
        )
        .bind(account_id)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(session_from_row).collect())
    }

    /// The live session count of one account.
    pub async fn active_session_count(&self, account_id: &str) -> Result<i64, ControlError> {
        let row = sqlx::query(
            "SELECT COUNT(*) AS count FROM sessions WHERE account_id = $1 AND revoked_at_ms IS NULL",
        )
        .bind(account_id)
        .fetch_one(self.pool())
        .await?;
        Ok(row.get::<i64, _>("count"))
    }

    /// The oldest live sessions of one account, oldest first. Used to make
    /// room under the per-account session cap.
    pub async fn oldest_live_sessions(
        &self,
        account_id: &str,
        limit: usize,
    ) -> Result<Vec<Session>, ControlError> {
        let rows = sqlx::query(
            "SELECT id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr FROM sessions WHERE account_id = $1 AND revoked_at_ms IS NULL ORDER BY created_at_ms ASC, id LIMIT $2",
        )
        .bind(account_id)
        .bind(limit as i64)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(session_from_row).collect())
    }

    /// Remove sessions that expired before the given moment.
    pub async fn delete_expired_sessions(&self, now_ms: i64) -> Result<u64, ControlError> {
        let result = sqlx::query("DELETE FROM sessions WHERE expires_at_ms < $1")
            .bind(now_ms)
            .execute(self.pool())
            .await?;
        Ok(result.rows_affected())
    }
}

fn session_from_row(row: &PgRow) -> Session {
    Session {
        id: row.get::<String, _>("id"),
        account_id: row.get::<String, _>("account_id"),
        token_hash: row.get::<String, _>("token_hash"),
        created_at_ms: row.get::<i64, _>("created_at_ms"),
        last_seen_at_ms: row.get::<i64, _>("last_seen_at_ms"),
        expires_at_ms: row.get::<i64, _>("expires_at_ms"),
        revoked_at_ms: row.get::<Option<i64>, _>("revoked_at_ms"),
        user_agent: row.get::<Option<String>, _>("user_agent"),
        source_addr: row.get::<Option<String>, _>("source_addr"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn add_account(control: &PostgresControl, id: &str, now_ms: i64) {
        sqlx::query(
            "INSERT INTO accounts(id, username, display_name, password_hash, state, created_at_ms, updated_at_ms) VALUES($1,$1,$1,'test-hash','active',$2,$2)",
        )
        .bind(id)
        .bind(now_ms)
        .execute(control.pool())
        .await
        .unwrap();
    }

    fn session(id: &str, account_id: &str, created_at_ms: i64) -> Session {
        Session {
            id: id.into(),
            account_id: account_id.into(),
            token_hash: format!("hash-{id}"),
            created_at_ms,
            last_seen_at_ms: created_at_ms,
            expires_at_ms: created_at_ms + 60_000,
            revoked_at_ms: None,
            user_agent: Some("test-agent".into()),
            source_addr: Some("127.0.0.1".into()),
        }
    }

    #[tokio::test]
    async fn session_round_trips_and_is_found_by_token_hash() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("session round-trip test");
            return;
        };
        let control = &guard.control;
        add_account(control, "session-round-trip", 100).await;
        let session = session("session-round-trip-1", "session-round-trip", 100);
        control.insert_session(&session).await.unwrap();

        let found = control
            .session_by_token_hash(&session.token_hash)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found.id, session.id);
        assert_eq!(found.account_id, session.account_id);
        assert_eq!(found.token_hash, session.token_hash);
        assert_eq!(found.created_at_ms, session.created_at_ms);
        assert_eq!(found.last_seen_at_ms, session.last_seen_at_ms);
        assert_eq!(found.expires_at_ms, session.expires_at_ms);
        assert_eq!(found.revoked_at_ms, None);
        assert_eq!(found.user_agent.as_deref(), Some("test-agent"));
        assert_eq!(found.source_addr.as_deref(), Some("127.0.0.1"));
    }

    #[tokio::test]
    async fn revoked_sessions_are_not_returned_by_the_live_account_listing() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("revoked session listing test");
            return;
        };
        let control = &guard.control;
        add_account(control, "session-revoked", 100).await;
        let session = session("session-revoked-1", "session-revoked", 100);
        control.insert_session(&session).await.unwrap();
        control.revoke_session(&session.id, 200).await.unwrap();

        assert!(
            control
                .session_by_token_hash(&session.token_hash)
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            control
                .list_account_sessions("session-revoked")
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            control
                .active_session_count("session-revoked")
                .await
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn oldest_live_sessions_are_ordered_and_revoked_sessions_are_omitted() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("oldest live session ordering test");
            return;
        };
        let control = &guard.control;
        add_account(control, "session-oldest", 100).await;
        for (id, created) in [("session-2", 30), ("session-0", 10), ("session-1", 20)] {
            control
                .insert_session(&session(id, "session-oldest", created))
                .await
                .unwrap();
        }
        let mut revoked = session("session-revoked-old", "session-oldest", 1);
        revoked.revoked_at_ms = Some(200);
        control.insert_session(&revoked).await.unwrap();

        let oldest = control
            .oldest_live_sessions("session-oldest", 2)
            .await
            .unwrap();
        assert_eq!(oldest.len(), 2);
        assert_eq!(oldest[0].id, "session-0");
        assert_eq!(oldest[1].id, "session-1");
    }

    #[tokio::test]
    async fn expired_sessions_are_deleted_but_sessions_at_the_cutoff_remain() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("expired session deletion test");
            return;
        };
        let control = &guard.control;
        add_account(control, "session-expiration", 100).await;
        let mut expired = session("session-expired", "session-expiration", 100);
        expired.expires_at_ms = 199;
        let mut cutoff = session("session-cutoff", "session-expiration", 100);
        cutoff.expires_at_ms = 200;
        control.insert_session(&expired).await.unwrap();
        control.insert_session(&cutoff).await.unwrap();

        assert_eq!(control.delete_expired_sessions(200).await.unwrap(), 1);
        assert!(
            control
                .session_by_token_hash(&expired.token_hash)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            control
                .session_by_token_hash(&cutoff.token_hash)
                .await
                .unwrap()
                .is_some()
        );
    }
}
