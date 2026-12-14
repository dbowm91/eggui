//! Postgres implementations: schedule.

use sqlx::Row;

use super::PostgresControl;
use crate::{ControlError, DueSchedule, SCHEDULE_KINDS};

impl PostgresControl {
    /// Ensure a new account has one due row for every worker kind.
    pub async fn seed_account_schedules(
        &self,
        account_id: &str,
        now_ms: i64,
    ) -> Result<(), ControlError> {
        let mut tx = self.pool().begin().await?;
        for kind in SCHEDULE_KINDS {
            sqlx::query(
                "INSERT INTO account_schedule(account_id,kind,next_at_ms,lease_owner,lease_until_ms,updated_at_ms) VALUES($1,$2,$3,NULL,NULL,$3) ON CONFLICT(account_id,kind) DO NOTHING",
            )
            .bind(account_id)
            .bind(kind)
            .bind(now_ms)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Ensure a bounded batch of accounts has due rows for every worker kind.
    pub async fn seed_account_schedules_bulk(
        &self,
        account_ids: &[String],
        now_ms: i64,
    ) -> Result<(), ControlError> {
        if account_ids.is_empty() {
            return Ok(());
        }
        let mut tx = self.pool().begin().await?;
        for account_id in account_ids {
            for kind in SCHEDULE_KINDS {
                sqlx::query("INSERT INTO account_schedule(account_id,kind,next_at_ms,lease_owner,lease_until_ms,updated_at_ms) VALUES($1,$2,$3,NULL,NULL,$3) ON CONFLICT(account_id,kind) DO NOTHING")
                    .bind(account_id).bind(kind).bind(now_ms).execute(&mut *tx).await?;
            }
        }
        tx.commit().await?;
        Ok(())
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
        let rows = sqlx::query(
            "SELECT a.id AS id FROM accounts a LEFT JOIN account_schedule s ON s.account_id=a.id AND s.kind=$1 WHERE s.account_id IS NULL ORDER BY a.id",
        )
        .bind(kind)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(|row| row.get::<String, _>("id")).collect())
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
        sqlx::query(
            "INSERT INTO account_schedule(account_id,kind,next_at_ms,lease_owner,lease_until_ms,updated_at_ms) VALUES($1,$2,$3,NULL,NULL,$4) ON CONFLICT(account_id,kind) DO UPDATE SET next_at_ms=excluded.next_at_ms,updated_at_ms=excluded.updated_at_ms",
        )
        .bind(account_id)
        .bind(kind)
        .bind(next_at_ms)
        .bind(updated_at_ms)
        .execute(self.pool())
        .await?;
        Ok(())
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

        let mut tx = self.pool().begin().await?;
        let rows = sqlx::query(
            "SELECT s.account_id, s.kind, s.next_at_ms FROM account_schedule s JOIN accounts a ON a.id=s.account_id WHERE s.next_at_ms <= $1 AND (s.lease_until_ms IS NULL OR s.lease_until_ms < $1) AND a.state='active' AND a.disabled_at_ms IS NULL AND s.kind = ANY($2) ORDER BY s.next_at_ms LIMIT $3 FOR UPDATE OF s SKIP LOCKED",
        )
        .bind(now_ms)
        .bind(&kinds)
        .bind(limit.clamp(1, 256) as i64)
        .fetch_all(&mut *tx)
        .await?;
        let due: Vec<DueSchedule> = rows
            .iter()
            .map(|row| DueSchedule {
                account_id: row.get::<String, _>("account_id"),
                kind: row.get::<String, _>("kind"),
                next_at_ms: row.get::<i64, _>("next_at_ms"),
            })
            .collect();
        for row in &due {
            sqlx::query(
                "UPDATE account_schedule SET lease_owner=$3,lease_until_ms=$4,updated_at_ms=$2 WHERE account_id=$1 AND kind=$5 AND next_at_ms <= $2 AND (lease_until_ms IS NULL OR lease_until_ms < $2)",
            )
            .bind(&row.account_id)
            .bind(now_ms)
            .bind(&owner)
            .bind(lease_until_ms)
            .bind(&row.kind)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(due)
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
        let result = sqlx::query(
            "UPDATE account_schedule SET next_at_ms=$4,lease_owner=NULL,lease_until_ms=NULL,updated_at_ms=$5 WHERE account_id=$1 AND kind=$2 AND lease_owner=$3",
        )
        .bind(account_id)
        .bind(kind)
        .bind(owner)
        .bind(next_at_ms)
        .bind(updated_at_ms)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Release a failed tick without advancing it, so it can be retried immediately.
    pub async fn release_schedule(
        &self,
        account_id: &str,
        kind: &str,
        owner: &str,
        updated_at_ms: i64,
    ) -> Result<bool, ControlError> {
        let result = sqlx::query(
            "UPDATE account_schedule SET lease_owner=NULL,lease_until_ms=NULL,updated_at_ms=$4 WHERE account_id=$1 AND kind=$2 AND lease_owner=$3",
        )
        .bind(account_id)
        .bind(kind)
        .bind(owner)
        .bind(updated_at_ms)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn add_account(control: &PostgresControl, id: &str, state: &str, now_ms: i64) {
        sqlx::query(
            "INSERT INTO accounts(id, username, display_name, password_hash, state, created_at_ms, updated_at_ms) VALUES($1,$1,$1,'test-hash',$2,$3,$3)",
        )
        .bind(id)
        .bind(state)
        .bind(now_ms)
        .execute(control.pool())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn schedule_seeding_is_idempotent_and_finds_unseeded_accounts() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("schedule seeding test");
            return;
        };
        let control = &guard.control;
        add_account(control, "schedule-seed", "active", 100).await;
        assert_eq!(
            control.accounts_without_schedule("tasks").await.unwrap(),
            vec!["schedule-seed".to_owned()]
        );
        control
            .seed_account_schedules("schedule-seed", 100)
            .await
            .unwrap();
        control
            .seed_account_schedules("schedule-seed", 200)
            .await
            .unwrap();
        assert!(
            control
                .accounts_without_schedule("tasks")
                .await
                .unwrap()
                .is_empty()
        );
        let row = sqlx::query(
            "SELECT next_at_ms FROM account_schedule WHERE account_id=$1 AND kind='tasks'",
        )
        .bind("schedule-seed")
        .fetch_one(control.pool())
        .await
        .unwrap();
        assert_eq!(row.get::<i64, _>("next_at_ms"), 100);
        assert_eq!(
            control.accounts_without_schedule("memory").await.unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            control
                .accounts_without_schedule("unknown")
                .await
                .unwrap_err()
                .0,
            "Unknown account schedule kind."
        );
    }

    #[tokio::test]
    async fn due_schedule_claim_is_unique_until_the_lease_expires() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("schedule claim lease test");
            return;
        };
        let control = &guard.control;
        add_account(control, "schedule-claim", "active", 100).await;
        control
            .upsert_schedule("schedule-claim", "tasks", 99, 100)
            .await
            .unwrap();

        let first = control
            .claim_due_schedules(vec!["tasks".into()], "owner-a".into(), 100, 200, 10)
            .await
            .unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].account_id, "schedule-claim");
        assert_eq!(first[0].kind, "tasks");
        assert_eq!(first[0].next_at_ms, 99);

        let second = control
            .claim_due_schedules(vec!["tasks".into()], "owner-b".into(), 101, 201, 10)
            .await
            .unwrap();
        assert!(second.is_empty());
        let at_expiry = control
            .claim_due_schedules(vec!["tasks".into()], "owner-b".into(), 200, 300, 10)
            .await
            .unwrap();
        assert!(at_expiry.is_empty());
        let after_expiry = control
            .claim_due_schedules(vec!["tasks".into()], "owner-b".into(), 201, 301, 10)
            .await
            .unwrap();
        assert_eq!(after_expiry, first);
    }

    #[tokio::test]
    async fn advancing_a_schedule_moves_its_due_time_and_releases_the_lease() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("schedule advance test");
            return;
        };
        let control = &guard.control;
        add_account(control, "schedule-advance", "active", 100).await;
        control
            .upsert_schedule("schedule-advance", "tasks", 99, 100)
            .await
            .unwrap();
        assert_eq!(
            control
                .claim_due_schedules(vec!["tasks".into()], "owner-a".into(), 100, 200, 10)
                .await
                .unwrap()
                .len(),
            1
        );
        assert!(
            control
                .advance_schedule("schedule-advance", "tasks", "owner-a", 500, 300)
                .await
                .unwrap()
        );
        assert!(
            !control
                .advance_schedule("schedule-advance", "tasks", "owner-a", 600, 400)
                .await
                .unwrap()
        );

        let row = sqlx::query(
            "SELECT next_at_ms, lease_owner, lease_until_ms FROM account_schedule WHERE account_id=$1 AND kind='tasks'",
        )
        .bind("schedule-advance")
        .fetch_one(control.pool())
        .await
        .unwrap();
        assert_eq!(row.get::<i64, _>("next_at_ms"), 500);
        assert_eq!(row.get::<Option<String>, _>("lease_owner"), None);
        assert_eq!(row.get::<Option<i64>, _>("lease_until_ms"), None);
        assert!(
            control
                .claim_due_schedules(vec!["tasks".into()], "owner-b".into(), 499, 599, 10)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn release_schedule_clears_only_the_matching_owners_lease() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("schedule release test");
            return;
        };
        let control = &guard.control;
        add_account(control, "schedule-release", "active", 100).await;
        control
            .upsert_schedule("schedule-release", "tasks", 99, 100)
            .await
            .unwrap();
        control
            .claim_due_schedules(vec!["tasks".into()], "owner-a".into(), 100, 200, 10)
            .await
            .unwrap();
        assert!(
            !control
                .release_schedule("schedule-release", "tasks", "owner-b", 200)
                .await
                .unwrap()
        );
        assert!(
            control
                .release_schedule("schedule-release", "tasks", "owner-a", 201)
                .await
                .unwrap()
        );
        assert_eq!(
            control
                .claim_due_schedules(vec!["tasks".into()], "owner-b".into(), 202, 302, 10)
                .await
                .unwrap()
                .len(),
            1
        );
    }
}
