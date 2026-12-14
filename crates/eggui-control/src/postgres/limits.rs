//! Postgres implementations: the installation's rate buckets and SSE leases.
//!
//! Both are state two nodes must agree on. A bucket that lived in a process's
//! memory let two nodes spend the configured minute twice; a lease that lived
//! in a process's memory let two nodes hold twice the stream cap, and never
//! released the slots of a node that was killed.

use sqlx::Row;

use super::PostgresControl;
use crate::ControlError;

impl PostgresControl {
    /// Charge one request against a token bucket shared by the installation.
    ///
    /// `rate_per_minute` refills the bucket and `burst` caps it. One upsert
    /// refills and conditionally spends a token atomically, so concurrent
    /// callers cannot spend the same last token. The level is stored in
    /// thousandths of a token. The returned outcome is tagged in
    /// `updated_at_ms`: refusals use a value distinct from `now_ms` (normally
    /// one millisecond earlier; `i64::MIN` uses `i64::MIN + 1` to avoid
    /// overflow). The column is metadata only here; token and refill state keep
    /// their existing semantics.
    /// `None` means the bucket is empty.
    pub async fn charge_rate_bucket(
        &self,
        key: &str,
        rate_per_minute: u32,
        burst: u32,
        now_ms: i64,
    ) -> Result<Option<i64>, ControlError> {
        let burst_milli = i64::from(burst) * 1_000;
        let denied_updated_at_ms = if now_ms == i64::MIN {
            i64::MIN + 1
        } else {
            now_ms - 1
        };
        let row = sqlx::query(
            "INSERT INTO rate_buckets(key,refilled_at_ms,tokens_milli,updated_at_ms) VALUES($1,$2,CASE WHEN $3 >= 1000 THEN $3 - 1000 ELSE $3 END,CASE WHEN $3 >= 1000 THEN $2 ELSE $5 END) ON CONFLICT(key) DO UPDATE SET tokens_milli=CASE WHEN LEAST($3,rate_buckets.tokens_milli + (GREATEST(0,$2 - rate_buckets.refilled_at_ms) * $4) / 60) >= 1000 THEN LEAST($3,rate_buckets.tokens_milli + (GREATEST(0,$2 - rate_buckets.refilled_at_ms) * $4) / 60) - 1000 ELSE LEAST($3,rate_buckets.tokens_milli + (GREATEST(0,$2 - rate_buckets.refilled_at_ms) * $4) / 60) END,refilled_at_ms=$2,updated_at_ms=CASE WHEN LEAST($3,rate_buckets.tokens_milli + (GREATEST(0,$2 - rate_buckets.refilled_at_ms) * $4) / 60) >= 1000 THEN $2 ELSE $5 END RETURNING tokens_milli,updated_at_ms = $2 AS charged",
        )
        .bind(key)
        .bind(now_ms)
        .bind(burst_milli)
        .bind(i64::from(rate_per_minute))
        .bind(denied_updated_at_ms)
        .fetch_one(self.pool())
        .await?;
        let remaining: i64 = row.get("tokens_milli");
        let charged: bool = row.get("charged");
        if charged {
            Ok(Some(remaining))
        } else {
            Ok(None)
        }
    }

    /// Delete one bounded batch of stale, fully refilled rate buckets.
    pub async fn cleanup_stale_rate_buckets(
        &self,
        older_than_ms: i64,
    ) -> Result<u64, ControlError> {
        let removed = sqlx::query(
            "DELETE FROM rate_buckets WHERE key IN (SELECT key FROM rate_buckets WHERE updated_at_ms <= $1 AND refilled_at_ms <= $1 ORDER BY updated_at_ms,key LIMIT $2 FOR UPDATE SKIP LOCKED)",
        )
        .bind(older_than_ms)
        .bind(i64::from(crate::RATE_BUCKET_CLEANUP_BATCH_SIZE))
        .execute(self.pool())
        .await?;
        Ok(removed.rows_affected())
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
        let mut transaction = self.pool().begin().await?;
        sqlx::query("DELETE FROM stream_leases WHERE expires_at_ms <= $1")
            .bind(now_ms)
            .execute(&mut *transaction)
            .await?;
        let taken = sqlx::query(
            "INSERT INTO stream_leases(account_id,node_id,count,expires_at_ms) SELECT $1,$2,1,$3 WHERE (SELECT COALESCE(SUM(count),0) FROM stream_leases WHERE account_id=$1) < $4 ON CONFLICT(account_id,node_id) DO UPDATE SET count=stream_leases.count+1,expires_at_ms=EXCLUDED.expires_at_ms WHERE (SELECT COALESCE(SUM(count),0) FROM stream_leases WHERE account_id=$1) < $4 RETURNING count",
        )
        .bind(account_id)
        .bind(node_id)
        .bind(expires_at_ms)
        .bind(i64::from(max_streams))
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(taken.is_some())
    }

    /// Return one SSE stream slot. A row at zero is deleted, so the table
    /// does not grow with accounts that stopped streaming.
    pub async fn release_stream_lease(
        &self,
        account_id: &str,
        node_id: &str,
    ) -> Result<(), ControlError> {
        let mut transaction = self.pool().begin().await?;
        sqlx::query(
            "UPDATE stream_leases SET count=count-1 WHERE account_id=$1 AND node_id=$2 AND count>0",
        )
        .bind(account_id)
        .bind(node_id)
        .execute(&mut *transaction)
        .await?;
        sqlx::query("DELETE FROM stream_leases WHERE account_id=$1 AND node_id=$2 AND count<=0")
            .bind(account_id)
            .bind(node_id)
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Renew every live lease this node holds, and reap expired ones.
    ///
    /// One statement per node per heartbeat rather than one per stream: the
    /// row is the node's own, and the cap is read from the share of live
    /// rows.
    pub async fn heartbeat_stream_leases(
        &self,
        node_id: &str,
        expires_at_ms: i64,
        now_ms: i64,
    ) -> Result<u64, ControlError> {
        let mut transaction = self.pool().begin().await?;
        sqlx::query("DELETE FROM stream_leases WHERE expires_at_ms <= $1")
            .bind(now_ms)
            .execute(&mut *transaction)
            .await?;
        let renewed =
            sqlx::query("UPDATE stream_leases SET expires_at_ms=$2 WHERE node_id=$1 AND count>0")
                .bind(node_id)
                .bind(expires_at_ms)
                .execute(&mut *transaction)
                .await?
                .rows_affected();
        transaction.commit().await?;
        Ok(renewed)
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

    #[tokio::test]
    async fn bucket_allows_the_burst_then_refuses_and_refills() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("postgres rate bucket test");
            return;
        };
        let control = &guard.control;
        let window = |now: i64| control.charge_rate_bucket("account:a", 60, 2, now);
        assert!(window(1_000).await.unwrap().is_some());
        assert!(window(1_000).await.unwrap().is_some());
        assert_eq!(window(1_000).await.unwrap(), None);
        // Sixty requests a minute is one a second, and the burst is two.
        assert_eq!(window(1_500).await.unwrap(), None);
        assert!(window(2_000).await.unwrap().is_some());
        assert_eq!(window(2_000).await.unwrap(), None);
    }

    #[tokio::test]
    async fn two_nodes_printing_the_same_key_share_one_budget() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("postgres shared bucket test");
            return;
        };
        let control = &guard.control;
        // The charge names no node: the bucket is the installation's, so a
        // second node's charge lands on the same row and sees the same level.
        let mut allowed = 0;
        for _ in 0..5 {
            if control
                .charge_rate_bucket("address:192.0.2.1", 60, 2, 5_000)
                .await
                .unwrap()
                .is_some()
            {
                allowed += 1;
            }
        }
        assert_eq!(allowed, 2, "the burst is spent once, not once per node");
    }

    #[tokio::test]
    async fn stream_cap_counts_both_nodes_and_release_frees_the_slot() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("postgres stream lease test");
            return;
        };
        let control = &guard.control;
        add_account(control, "lease-account", 100).await;
        assert!(
            control
                .acquire_stream_lease("lease-account", "node-a", 2, 30_000, 1_000)
                .await
                .unwrap()
        );
        assert!(
            control
                .acquire_stream_lease("lease-account", "node-b", 2, 30_000, 1_000)
                .await
                .unwrap()
        );
        assert!(
            !control
                .acquire_stream_lease("lease-account", "node-a", 2, 30_000, 1_000)
                .await
                .unwrap(),
            "the third stream exceeds the installation cap of two"
        );
        control
            .release_stream_lease("lease-account", "node-b")
            .await
            .unwrap();
        assert!(
            control
                .acquire_stream_lease("lease-account", "node-a", 2, 30_000, 1_000)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn a_killed_nodes_lease_expires_for_another_node() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("postgres lease expiry test");
            return;
        };
        let control = &guard.control;
        add_account(control, "lease-expiry", 100).await;
        assert!(
            control
                .acquire_stream_lease("lease-expiry", "node-a", 1, 30_000, 1_000)
                .await
                .unwrap()
        );
        assert!(
            !control
                .acquire_stream_lease("lease-expiry", "node-b", 1, 31_000, 1_000)
                .await
                .unwrap()
        );
        // node-a is killed: no release, no heartbeat, and thirty seconds
        // later its slot is reusable. The heartbeat never ran.
        assert!(
            control
                .acquire_stream_lease("lease-expiry", "node-b", 1, 61_000, 30_001)
                .await
                .unwrap()
        );
        assert!(
            control
                .acquire_stream_lease("lease-expiry", "node-a", 2, 90_000, 60_001)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn heartbeat_extends_a_nodes_leases_and_reaps_expired_rows() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("postgres lease heartbeat test");
            return;
        };
        let control = &guard.control;
        add_account(control, "lease-heartbeat", 100).await;
        assert!(
            control
                .acquire_stream_lease("lease-heartbeat", "node-a", 1, 30_000, 1_000)
                .await
                .unwrap()
        );
        assert_eq!(
            control
                .heartbeat_stream_leases("node-a", 46_000, 16_000)
                .await
                .unwrap(),
            1
        );
        assert!(
            !control
                .acquire_stream_lease("lease-heartbeat", "node-b", 1, 32_000, 31_500)
                .await
                .unwrap(),
            "the heartbeated lease is still live"
        );
        // The heartbeat is missed for longer than the lease: the row
        // expires, is reaped, and reports nothing renewed.
        assert_eq!(
            control
                .heartbeat_stream_leases("node-a", 62_000, 47_000)
                .await
                .unwrap(),
            0
        );
        assert!(
            control
                .acquire_stream_lease("lease-heartbeat", "node-b", 1, 62_000, 47_000)
                .await
                .unwrap(),
            "a missed heartbeat frees the slot"
        );
    }

    #[tokio::test]
    async fn stale_rate_bucket_cleanup_is_bounded_and_keeps_fresh_rows() {
        let Some(guard) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("postgres rate-bucket cleanup test");
            return;
        };
        let control = &guard.control;
        for index in 0..=crate::RATE_BUCKET_CLEANUP_BATCH_SIZE {
            sqlx::query(
                "INSERT INTO rate_buckets(key,refilled_at_ms,tokens_milli,updated_at_ms) VALUES($1,100,1234,100)",
            )
            .bind(format!("stale-{index}"))
            .execute(control.pool())
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO rate_buckets(key,refilled_at_ms,tokens_milli,updated_at_ms) VALUES('fresh',1001,4321,1001),('fresh-refill',1001,2345,100)",
        )
        .execute(control.pool())
        .await
        .unwrap();

        assert_eq!(
            control.cleanup_stale_rate_buckets(1_000).await.unwrap(),
            u64::from(crate::RATE_BUCKET_CLEANUP_BATCH_SIZE)
        );
        assert_eq!(control.cleanup_stale_rate_buckets(1_000).await.unwrap(), 1);
        assert_eq!(control.cleanup_stale_rate_buckets(1_000).await.unwrap(), 0);
        let fresh = sqlx::query("SELECT tokens_milli FROM rate_buckets WHERE key='fresh'")
            .fetch_one(control.pool())
            .await
            .unwrap();
        assert_eq!(fresh.get::<i64, _>("tokens_milli"), 4_321);
        let fresh_refill_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM rate_buckets WHERE key='fresh-refill'")
                .fetch_one(control.pool())
                .await
                .unwrap();
        assert_eq!(fresh_refill_count, 1);
    }
}
