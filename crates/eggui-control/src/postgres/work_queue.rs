//! Postgres work queue and account lease operations.

use sqlx::{Row, postgres::PgRow};

use super::PostgresControl;
use crate::{
    ControlError,
    work_queue::{AccountLease, QueueDepth, WorkItem, WorkItemFilter, WorkItemState},
};

const WORK_ITEM_COLUMNS: &str = "id,kind,account_id,node_id,due_at_ms,state,attempts,lease_owner,lease_until_ms,payload_json,last_error,updated_at_ms";

fn work_item_from_row(row: &PgRow) -> Result<WorkItem, ControlError> {
    let raw_state: String = row.try_get("state")?;
    let state = WorkItemState::parse(&raw_state)
        .ok_or_else(|| ControlError(format!("work_item_state_unknown: {raw_state}")))?;
    Ok(WorkItem {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        account_id: row.try_get("account_id")?,
        node_id: row.try_get("node_id")?,
        due_at_ms: row.try_get("due_at_ms")?,
        state,
        attempts: row.try_get("attempts")?,
        lease_owner: row.try_get("lease_owner")?,
        lease_until_ms: row.try_get("lease_until_ms")?,
        payload_json: row.try_get("payload_json")?,
        last_error: row.try_get("last_error")?,
        updated_at_ms: row.try_get("updated_at_ms")?,
    })
}

fn account_lease_from_row(row: &PgRow) -> Result<AccountLease, ControlError> {
    Ok(AccountLease {
        account_id: row.try_get("account_id")?,
        owner: row.try_get("owner")?,
        until_ms: row.try_get("until_ms")?,
    })
}

fn retry_backoff_ms(attempts: i64) -> i64 {
    let exponent = attempts.saturating_sub(1).clamp(0, 12) as u32;
    (1_000_i64 * (1_i64 << exponent)).min(3_600_000)
}

fn sort_work_items(items: &mut [WorkItem]) {
    items.sort_by(|left, right| {
        left.due_at_ms
            .cmp(&right.due_at_ms)
            .then_with(|| left.id.cmp(&right.id))
    });
}

impl PostgresControl {
    /// Insert or replace a projected work item.
    pub async fn enqueue_work_item(&self, item: &WorkItem) -> Result<(), ControlError> {
        sqlx::query(
            "INSERT INTO work_items(id,kind,account_id,node_id,due_at_ms,state,attempts,lease_owner,lease_until_ms,payload_json,last_error,updated_at_ms) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT(id) DO UPDATE SET kind=EXCLUDED.kind,account_id=EXCLUDED.account_id,node_id=EXCLUDED.node_id,due_at_ms=EXCLUDED.due_at_ms,state=EXCLUDED.state,attempts=EXCLUDED.attempts,lease_owner=EXCLUDED.lease_owner,lease_until_ms=EXCLUDED.lease_until_ms,payload_json=EXCLUDED.payload_json,last_error=EXCLUDED.last_error,updated_at_ms=EXCLUDED.updated_at_ms",
        )
        .bind(&item.id)
        .bind(&item.kind)
        .bind(&item.account_id)
        .bind(&item.node_id)
        .bind(item.due_at_ms)
        .bind(item.state.as_str())
        .bind(item.attempts)
        .bind(item.lease_owner.as_deref())
        .bind(item.lease_until_ms)
        .bind(item.payload_json.as_deref())
        .bind(item.last_error.as_deref())
        .bind(item.updated_at_ms)
        .execute(self.pool())
        .await?;
        Ok(())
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
        let mut transaction = self.pool().begin().await?;
        let kind_clause = if kinds.is_empty() {
            String::new()
        } else {
            " AND kind=ANY($5)".to_owned()
        };
        let limit_parameter = if kinds.is_empty() { "$5" } else { "$6" };
        let sql = format!(
            "WITH eligible AS (SELECT id FROM work_items WHERE node_id=$4 AND ((state='queued' AND due_at_ms<=$3) OR (state='leased' AND lease_until_ms IS NOT NULL AND lease_until_ms<=$3)){kind_clause} ORDER BY due_at_ms ASC,id ASC LIMIT {limit_parameter} FOR UPDATE SKIP LOCKED) UPDATE work_items AS item SET state='leased',lease_owner=$1,lease_until_ms=$2,attempts=item.attempts+1,updated_at_ms=$3 FROM eligible WHERE item.id=eligible.id RETURNING item.id,item.kind,item.account_id,item.node_id,item.due_at_ms,item.state,item.attempts,item.lease_owner,item.lease_until_ms,item.payload_json,item.last_error,item.updated_at_ms"
        );
        let mut query = sqlx::query(&sql)
            .bind(owner)
            .bind(now_ms.saturating_add(lease_ms))
            .bind(now_ms)
            .bind(node_id);
        if !kinds.is_empty() {
            query = query.bind(kinds.to_vec());
        }
        let rows = query
            .bind(limit.max(0))
            .fetch_all(&mut *transaction)
            .await?;
        let mut claimed = rows
            .iter()
            .map(work_item_from_row)
            .collect::<Result<Vec<_>, _>>()?;
        sort_work_items(&mut claimed);
        transaction.commit().await?;
        Ok(claimed)
    }

    /// Atomically insert projected items without changing queued/leased rows or fencing attempts.
    pub async fn enqueue_work_items(&self, items: &[WorkItem]) -> Result<(), ControlError> {
        if items.is_empty() {
            return Ok(());
        }
        let mut tx = self.pool().begin().await?;
        for item in items {
            sqlx::query("INSERT INTO work_items(id,kind,account_id,node_id,due_at_ms,state,attempts,lease_owner,lease_until_ms,payload_json,last_error,updated_at_ms) VALUES($1,$2,$3,$4,$5,'queued',$6,NULL,NULL,$7,NULL,$8) ON CONFLICT(id) DO UPDATE SET kind=EXCLUDED.kind,account_id=EXCLUDED.account_id,node_id=EXCLUDED.node_id,due_at_ms=EXCLUDED.due_at_ms,state='queued',attempts=EXCLUDED.attempts,lease_owner=NULL,lease_until_ms=NULL,payload_json=EXCLUDED.payload_json,last_error=NULL,updated_at_ms=EXCLUDED.updated_at_ms WHERE work_items.state IN ('failed','done','cancelled')")
                .bind(&item.id).bind(&item.kind).bind(&item.account_id).bind(&item.node_id).bind(item.due_at_ms).bind(item.attempts).bind(item.payload_json.as_deref()).bind(item.updated_at_ms).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Read a bounded batch by stable work-item ids.
    pub async fn work_items_by_ids(&self, ids: &[String]) -> Result<Vec<WorkItem>, ControlError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(&format!(
            "SELECT {WORK_ITEM_COLUMNS} FROM work_items WHERE id=ANY($1) ORDER BY id"
        ))
        .bind(ids.to_vec())
        .fetch_all(self.pool())
        .await?;
        rows.iter().map(work_item_from_row).collect()
    }

    /// Node-scoped readiness depth; expired leased rows remain due.
    pub async fn queue_depth_for_node(
        &self,
        node_id: &str,
        now_ms: i64,
    ) -> Result<Vec<QueueDepth>, ControlError> {
        let rows = sqlx::query("SELECT kind,SUM(CASE WHEN state='queued' THEN 1 ELSE 0 END) AS queued,SUM(CASE WHEN state='leased' THEN 1 ELSE 0 END) AS leased,SUM(CASE WHEN state='failed' THEN 1 ELSE 0 END) AS failed,MIN(CASE WHEN state='queued' OR (state='leased' AND lease_until_ms IS NOT NULL AND lease_until_ms<=$2) THEN due_at_ms END) AS oldest_due_at_ms FROM work_items WHERE node_id=$1 AND state IN ('queued','leased','failed') GROUP BY kind ORDER BY kind")
            .bind(node_id).bind(now_ms).fetch_all(self.pool()).await?;
        rows.iter()
            .map(|row| {
                Ok(QueueDepth {
                    kind: row.try_get("kind")?,
                    queued: row.try_get("queued")?,
                    leased: row.try_get("leased")?,
                    failed: row.try_get("failed")?,
                    oldest_due_at_ms: row.try_get("oldest_due_at_ms")?,
                })
            })
            .collect()
    }

    /// Kinds with a live lease on one node, without materializing queue rows.
    pub async fn leased_kinds_with_live_lease(
        &self,
        node_id: &str,
        now_ms: i64,
    ) -> Result<Vec<String>, ControlError> {
        sqlx::query_scalar("SELECT DISTINCT kind FROM work_items WHERE node_id=$1 AND state='leased' AND lease_until_ms>$2 ORDER BY kind")
            .bind(node_id).bind(now_ms).fetch_all(self.pool()).await.map_err(Into::into)
    }

    /// Delete at most limit old terminal items for one node.
    pub async fn delete_terminal_work_items(
        &self,
        node_id: &str,
        cutoff_ms: i64,
        limit: usize,
    ) -> Result<usize, ControlError> {
        let limit = i64::try_from(limit.clamp(1, 1000)).unwrap_or(1000);
        let result = sqlx::query("DELETE FROM work_items WHERE id IN (SELECT id FROM work_items WHERE node_id=$1 AND state IN ('done','cancelled') AND due_at_ms<$2 ORDER BY due_at_ms,id LIMIT $3) AND node_id=$1 AND state IN ('done','cancelled') AND due_at_ms<$2")
            .bind(node_id).bind(cutoff_ms).bind(limit).execute(self.pool()).await?;
        Ok(usize::try_from(result.rows_affected()).unwrap_or(usize::MAX))
    }

    /// Renew a live claim only while the caller still owns this attempt.
    pub async fn renew_work_item_lease(
        &self,
        id: &str,
        owner: &str,
        attempts: i64,
        now_ms: i64,
        lease_ms: i64,
    ) -> Result<bool, ControlError> {
        let result = sqlx::query(
            "UPDATE work_items SET lease_until_ms=$4,updated_at_ms=$3 WHERE id=$1 AND state='leased' AND lease_owner=$2 AND attempts=$5 AND lease_until_ms IS NOT NULL AND lease_until_ms>$3",
        )
        .bind(id)
        .bind(owner)
        .bind(now_ms)
        .bind(now_ms.saturating_add(lease_ms))
        .bind(attempts)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Complete an item only when the caller still owns this claim generation.
    pub async fn complete_work_item(
        &self,
        id: &str,
        owner: &str,
        attempts: i64,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        let result = sqlx::query(
            "UPDATE work_items SET state='done',lease_owner=NULL,lease_until_ms=NULL,updated_at_ms=$4 WHERE id=$1 AND state='leased' AND lease_owner=$2 AND attempts=$3",
        )
        .bind(id)
        .bind(owner)
        .bind(attempts)
        .bind(now_ms)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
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
        let (state, due_at_ms) = if attempts >= 5 {
            ("failed", None)
        } else {
            (
                "queued",
                Some(now_ms.saturating_add(retry_backoff_ms(attempts))),
            )
        };
        let error: String = error.chars().take(512).collect();
        let result = sqlx::query(
            "UPDATE work_items SET state=$4,due_at_ms=COALESCE($5,due_at_ms),lease_owner=NULL,lease_until_ms=NULL,last_error=$6,updated_at_ms=$7 WHERE id=$1 AND state='leased' AND lease_owner=$2 AND attempts=$3",
        )
        .bind(id)
        .bind(owner)
        .bind(attempts)
        .bind(state)
        .bind(due_at_ms)
        .bind(error)
        .bind(now_ms)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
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
        let result = sqlx::query(
            "UPDATE work_items SET state='queued',due_at_ms=$4,lease_owner=NULL,lease_until_ms=NULL,updated_at_ms=$5 WHERE id=$1 AND state='leased' AND lease_owner=$2 AND attempts=$3",
        )
        .bind(id)
        .bind(owner)
        .bind(attempts)
        .bind(due_at_ms)
        .bind(now_ms)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Re-arm a claimed item after a recorded failure, resetting attempts while
    /// keeping the failure reason on the row.
    pub async fn rearm_work_item(
        &self,
        id: &str,
        owner: &str,
        attempts: i64,
        due_at_ms: i64,
        error: &str,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        let error: String = error.chars().take(512).collect();
        let result = sqlx::query(
            "UPDATE work_items SET state='queued',due_at_ms=$4,attempts=0,lease_owner=NULL,lease_until_ms=NULL,last_error=$5,updated_at_ms=$6 WHERE id=$1 AND state='leased' AND lease_owner=$2 AND attempts=$3",
        )
        .bind(id)
        .bind(owner)
        .bind(attempts)
        .bind(due_at_ms)
        .bind(error)
        .bind(now_ms)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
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
        let result = sqlx::query(
            "UPDATE work_items SET node_id=$4,state='queued',attempts=CASE WHEN attempts>0 THEN attempts-1 ELSE 0 END,lease_owner=NULL,lease_until_ms=NULL,last_error=NULL,updated_at_ms=$5 WHERE id=$1 AND state='leased' AND lease_owner=$2 AND attempts=$3",
        )
        .bind(id)
        .bind(owner)
        .bind(attempts)
        .bind(node_id)
        .bind(now_ms)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Cancel an item and clear any lease it holds.
    pub async fn cancel_work_item(&self, id: &str) -> Result<bool, ControlError> {
        let result = sqlx::query(
            "UPDATE work_items SET state='cancelled',lease_owner=NULL,lease_until_ms=NULL WHERE id=$1 AND state<>'cancelled'",
        )
        .bind(id)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// List work items by equality filters, in due-time order.
    pub async fn list_work_items(
        &self,
        filter: &WorkItemFilter,
    ) -> Result<Vec<WorkItem>, ControlError> {
        let limit = filter.limit.map(|value| value.max(0)).unwrap_or(i64::MAX);
        let rows = sqlx::query(&format!(
            "SELECT {WORK_ITEM_COLUMNS} FROM work_items WHERE ($1::TEXT IS NULL OR node_id=$1) AND ($2::TEXT IS NULL OR kind=$2) AND ($3::TEXT IS NULL OR account_id=$3) AND ($4::TEXT IS NULL OR state=$4) ORDER BY due_at_ms ASC,id ASC LIMIT $5"
        ))
        .bind(filter.node_id.as_deref())
        .bind(filter.kind.as_deref())
        .bind(filter.account_id.as_deref())
        .bind(filter.state.map(|state| state.as_str()))
        .bind(limit)
        .fetch_all(self.pool())
        .await?;
        rows.iter().map(work_item_from_row).collect()
    }

    /// Count queued, leased, and failed items by kind.
    ///
    /// `oldest_due_at_ms` covers queued items and leased items whose lease has
    /// expired by `now_ms`, so a dead worker's only item counts as due work.
    pub async fn queue_depth(&self, now_ms: i64) -> Result<Vec<QueueDepth>, ControlError> {
        let rows = sqlx::query(
            "SELECT kind,SUM(CASE WHEN state='queued' THEN 1 ELSE 0 END) AS queued,SUM(CASE WHEN state='leased' THEN 1 ELSE 0 END) AS leased,SUM(CASE WHEN state='failed' THEN 1 ELSE 0 END) AS failed,MIN(CASE WHEN state='queued' OR (state='leased' AND lease_until_ms IS NOT NULL AND lease_until_ms<=$1) THEN due_at_ms END) AS oldest_due_at_ms FROM work_items GROUP BY kind ORDER BY kind",
        )
        .bind(now_ms)
        .fetch_all(self.pool())
        .await?;
        rows.iter()
            .map(|row| {
                Ok(QueueDepth {
                    kind: row.try_get("kind")?,
                    queued: row.try_get("queued")?,
                    leased: row.try_get("leased")?,
                    failed: row.try_get("failed")?,
                    oldest_due_at_ms: row.try_get("oldest_due_at_ms")?,
                })
            })
            .collect()
    }

    /// Take or renew an account lease unless another owner holds a live one.
    pub async fn acquire_account_lease(
        &self,
        account_id: &str,
        owner: &str,
        now_ms: i64,
        lease_ms: i64,
    ) -> Result<bool, ControlError> {
        let result = sqlx::query(
            "INSERT INTO account_lease(account_id,owner,until_ms) VALUES($1,$2,$3) ON CONFLICT(account_id) DO UPDATE SET owner=EXCLUDED.owner,until_ms=EXCLUDED.until_ms WHERE account_lease.until_ms<=$4 OR account_lease.owner=EXCLUDED.owner",
        )
        .bind(account_id)
        .bind(owner)
        .bind(now_ms.saturating_add(lease_ms))
        .bind(now_ms)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Release an account lease only when the caller owns it.
    pub async fn release_account_lease(
        &self,
        account_id: &str,
        owner: &str,
    ) -> Result<bool, ControlError> {
        let result = sqlx::query("DELETE FROM account_lease WHERE account_id=$1 AND owner=$2")
            .bind(account_id)
            .bind(owner)
            .execute(self.pool())
            .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Read one account lease.
    pub async fn account_lease(
        &self,
        account_id: &str,
    ) -> Result<Option<AccountLease>, ControlError> {
        let row =
            sqlx::query("SELECT account_id,owner,until_ms FROM account_lease WHERE account_id=$1")
                .bind(account_id)
                .fetch_optional(self.pool())
                .await?;
        row.as_ref().map(account_lease_from_row).transpose()
    }

    /// List all account leases in account-id order.
    pub async fn list_account_leases(&self) -> Result<Vec<AccountLease>, ControlError> {
        let rows =
            sqlx::query("SELECT account_id,owner,until_ms FROM account_lease ORDER BY account_id")
                .fetch_all(self.pool())
                .await?;
        rows.iter().map(account_lease_from_row).collect()
    }
}
