//! Postgres implementations: the node registry, the account placement table
//! and the move journal.
//!
//! These are the rows ADR-0045 puts in the shared plane so every node sees
//! the same answer to "who owns this account". The generation on a placement
//! is compare-and-swap, so a write that carries a stale generation is
//! refused rather than moving an account a second time.

use sqlx::Row;

use super::PostgresControl;
use crate::{
    ControlError,
    placement::{
        AccountMove, AccountPlacement, MOVE_STATE_MOVING, MOVE_STATE_VERIFIED, NODE_STATES, Node,
        PLACEMENT_STATE_MOVING, PLACEMENT_STATE_READY, PLACEMENT_STATES, stale_generation_error,
    },
};

/// Lock the placement of one account for the length of the transaction.
///
/// The lock is advisory and keyed on the account id, so two nodes writing
/// placements for the same account serialize while writes for different
/// accounts do not. It is taken before the row is read, which is what makes
/// the compare-and-swap on the generation atomic.
pub(super) async fn lock_account(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    account_id: &str,
) -> Result<(), ControlError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(account_id)
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

fn node_from_row(row: &sqlx::postgres::PgRow) -> Node {
    Node {
        node_id: row.get("node_id"),
        endpoint: row.get("endpoint"),
        node_role: row.get("node_role"),
        generation: row.get("generation"),
        capacity_runtimes: row.get("capacity_runtimes"),
        capacity_streams: row.get("capacity_streams"),
        open_runtimes: row.get("open_runtimes"),
        active_streams: row.get("active_streams"),
        state: row.get("state"),
        heartbeat_at_ms: row.get("heartbeat_at_ms"),
        release: row.get("release"),
    }
}

fn placement_from_row(row: &sqlx::postgres::PgRow) -> AccountPlacement {
    AccountPlacement {
        account_id: row.get("account_id"),
        node_id: row.get("node_id"),
        generation: row.get("generation"),
        state: row.get("state"),
        updated_at_ms: row.get("updated_at_ms"),
    }
}

fn move_from_row(row: &sqlx::postgres::PgRow) -> AccountMove {
    AccountMove {
        account_id: row.get("account_id"),
        from_node: row.get("from_node"),
        to_node: row.get("to_node"),
        state: row.get("state"),
        started_at_ms: row.get("started_at_ms"),
        verified_at_ms: row.get("verified_at_ms"),
    }
}

const NODE_COLUMNS: &str = "node_id,endpoint,node_role,generation,capacity_runtimes,capacity_streams,open_runtimes,active_streams,state,heartbeat_at_ms,release";
const PLACEMENT_COLUMNS: &str = "account_id,node_id,generation,state,updated_at_ms";
const MOVE_COLUMNS: &str = "account_id,from_node,to_node,state,started_at_ms,verified_at_ms";

impl PostgresControl {
    /// Register a node, or refresh the row of a node that already exists.
    ///
    /// The generation is the caller's: a node that restarts reads its own
    /// stored generation, increments it and writes it back, so the increment
    /// is monotonic across restarts without the store inventing one.
    pub async fn register_node(&self, node: &Node) -> Result<(), ControlError> {
        if !NODE_STATES.contains(&node.state.as_str()) {
            return Err(ControlError(format!("Unknown node state: {}", node.state)));
        }
        sqlx::query(
            "INSERT INTO nodes(node_id,endpoint,node_role,generation,capacity_runtimes,capacity_streams,open_runtimes,active_streams,state,heartbeat_at_ms,release) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT(node_id) DO UPDATE SET endpoint=EXCLUDED.endpoint,node_role=EXCLUDED.node_role,generation=EXCLUDED.generation,capacity_runtimes=EXCLUDED.capacity_runtimes,capacity_streams=EXCLUDED.capacity_streams,open_runtimes=EXCLUDED.open_runtimes,active_streams=EXCLUDED.active_streams,state=EXCLUDED.state,heartbeat_at_ms=EXCLUDED.heartbeat_at_ms,release=EXCLUDED.release",
        )
        .bind(&node.node_id)
        .bind(&node.endpoint)
        .bind(&node.node_role)
        .bind(node.generation)
        .bind(node.capacity_runtimes)
        .bind(node.capacity_streams)
        .bind(node.open_runtimes)
        .bind(node.active_streams)
        .bind(&node.state)
        .bind(node.heartbeat_at_ms)
        .bind(&node.release)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Record that a node is alive and what it is holding.
    ///
    /// false means the node is unknown to the control plane, which is how a
    /// node that lost its row learns to register again.
    pub async fn heartbeat_node(
        &self,
        node_id: &str,
        heartbeat_at_ms: i64,
        open_runtimes: i64,
        active_streams: i64,
    ) -> Result<bool, ControlError> {
        let result = sqlx::query(
            "UPDATE nodes SET heartbeat_at_ms=$2,open_runtimes=$3,active_streams=$4 WHERE node_id=$1",
        )
        .bind(node_id)
        .bind(heartbeat_at_ms)
        .bind(open_runtimes)
        .bind(active_streams)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Read one node.
    pub async fn node_by_id(&self, node_id: &str) -> Result<Option<Node>, ControlError> {
        let row = sqlx::query(&format!(
            "SELECT {NODE_COLUMNS} FROM nodes WHERE node_id=$1"
        ))
        .bind(node_id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(node_from_row))
    }

    /// Every registered node, in node-id order.
    pub async fn list_nodes(&self) -> Result<Vec<Node>, ControlError> {
        let rows = sqlx::query(&format!(
            "SELECT {NODE_COLUMNS} FROM nodes ORDER BY node_id"
        ))
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(node_from_row).collect())
    }

    /// Set a node's state, for draining or for marking it unreachable.
    pub async fn set_node_state(
        &self,
        node_id: &str,
        state: &str,
        updated_at_ms: i64,
    ) -> Result<bool, ControlError> {
        if !NODE_STATES.contains(&state) {
            return Err(ControlError(format!("Unknown node state: {state}")));
        }
        let result = sqlx::query("UPDATE nodes SET state=$2,heartbeat_at_ms=$3 WHERE node_id=$1")
            .bind(node_id)
            .bind(state)
            .bind(updated_at_ms)
            .execute(self.pool())
            .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Read the placement of one account.
    pub async fn placement_for(
        &self,
        account_id: &str,
    ) -> Result<Option<AccountPlacement>, ControlError> {
        let row = sqlx::query(&format!(
            "SELECT {PLACEMENT_COLUMNS} FROM account_placement WHERE account_id=$1"
        ))
        .bind(account_id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(placement_from_row))
    }

    /// Every placement, in account-id order.
    pub async fn list_placements(&self) -> Result<Vec<AccountPlacement>, ControlError> {
        let rows = sqlx::query(&format!(
            "SELECT {PLACEMENT_COLUMNS} FROM account_placement ORDER BY account_id"
        ))
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(placement_from_row).collect())
    }

    /// The placements of one node.
    pub async fn placements_by_node(
        &self,
        node_id: &str,
    ) -> Result<Vec<AccountPlacement>, ControlError> {
        let rows = sqlx::query(&format!(
            "SELECT {PLACEMENT_COLUMNS} FROM account_placement WHERE node_id=$1 ORDER BY account_id"
        ))
        .bind(node_id)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(placement_from_row).collect())
    }

    /// One bounded keyset page of placements ordered by account id.
    pub async fn list_placements_page(
        &self,
        limit: usize,
        after: Option<String>,
    ) -> Result<Vec<AccountPlacement>, ControlError> {
        let limit = i64::try_from(limit.saturating_add(1)).unwrap_or(1001);
        let rows = if let Some(after) = after {
            sqlx::query(&format!("SELECT {PLACEMENT_COLUMNS} FROM account_placement WHERE account_id>$1 ORDER BY account_id LIMIT $2"))
                .bind(after).bind(limit).fetch_all(self.pool()).await?
        } else {
            sqlx::query(&format!(
                "SELECT {PLACEMENT_COLUMNS} FROM account_placement ORDER BY account_id LIMIT $1"
            ))
            .bind(limit)
            .fetch_all(self.pool())
            .await?
        };
        Ok(rows.iter().map(placement_from_row).collect())
    }

    /// One bounded keyset page of ready placements for one node.
    pub async fn list_placements_page_for_node(
        &self,
        node_id: &str,
        limit: usize,
        after: Option<String>,
    ) -> Result<Vec<AccountPlacement>, ControlError> {
        let limit = i64::try_from(limit.saturating_add(1)).unwrap_or(1001);
        let rows = if let Some(after) = after {
            sqlx::query(&format!("SELECT {PLACEMENT_COLUMNS} FROM account_placement WHERE node_id=$1 AND state=$2 AND account_id>$3 ORDER BY account_id LIMIT $4"))
                .bind(node_id)
                .bind(PLACEMENT_STATE_READY)
                .bind(after)
                .bind(limit)
                .fetch_all(self.pool())
                .await?
        } else {
            sqlx::query(&format!("SELECT {PLACEMENT_COLUMNS} FROM account_placement WHERE node_id=$1 AND state=$2 ORDER BY account_id LIMIT $3"))
                .bind(node_id)
                .bind(PLACEMENT_STATE_READY)
                .bind(limit)
                .fetch_all(self.pool())
                .await?
        };
        Ok(rows.iter().map(placement_from_row).collect())
    }

    /// Count placements grouped by node.
    pub async fn placement_count_by_node(
        &self,
    ) -> Result<std::collections::BTreeMap<String, i64>, ControlError> {
        let rows = sqlx::query("SELECT node_id,COUNT(*) AS placement_count FROM account_placement GROUP BY node_id ORDER BY node_id")
            .fetch_all(self.pool()).await?;
        let mut counts = std::collections::BTreeMap::new();
        for row in rows {
            counts.insert(row.try_get("node_id")?, row.try_get("placement_count")?);
        }
        Ok(counts)
    }

    /// Count placements assigned to one node.
    pub async fn placement_count_for_node(&self, node_id: &str) -> Result<i64, ControlError> {
        sqlx::query_scalar("SELECT COUNT(*) FROM account_placement WHERE node_id=$1")
            .bind(node_id)
            .fetch_one(self.pool())
            .await
            .map_err(Into::into)
    }

    /// Read placements for a bounded batch of account ids.
    pub async fn placements_for_accounts(
        &self,
        account_ids: &[String],
    ) -> Result<Vec<AccountPlacement>, ControlError> {
        if account_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(&format!("SELECT {PLACEMENT_COLUMNS} FROM account_placement WHERE account_id=ANY($1) ORDER BY account_id"))
            .bind(account_ids.to_vec()).fetch_all(self.pool()).await?;
        Ok(rows.iter().map(placement_from_row).collect())
    }

    /// Place an account on a node, or move it to one.
    ///
    /// The write is compare-and-swap on the generation: the caller passes the
    /// generation it observed, and the write is refused when the stored
    /// generation has moved on. A caller with no observation (None) may only
    /// place an account that has no placement yet, so a retry can never move
    /// an account another actor already moved.
    pub async fn place_account(
        &self,
        account_id: &str,
        node_id: &str,
        expected_generation: Option<i64>,
        now_ms: i64,
    ) -> Result<AccountPlacement, ControlError> {
        let mut transaction = self.pool().begin().await?;
        lock_account(&mut transaction, account_id).await?;
        let current = sqlx::query(&format!(
            "SELECT {PLACEMENT_COLUMNS} FROM account_placement WHERE account_id=$1"
        ))
        .bind(account_id)
        .fetch_optional(&mut *transaction)
        .await?
        .as_ref()
        .map(placement_from_row);

        // A draining or unreachable node keeps the accounts it already
        // owns but accepts no new one, so a placement that would hand it
        // another account is refused here rather than at the router.
        if current
            .as_ref()
            .is_none_or(|placement| placement.node_id != node_id)
        {
            let node_state: Option<String> =
                sqlx::query_scalar("SELECT state FROM nodes WHERE node_id=$1")
                    .bind(node_id)
                    .fetch_optional(&mut *transaction)
                    .await?;
            match node_state.as_deref() {
                None => {
                    return Err(ControlError(format!(
                        "placement_node_unknown: no node {node_id} is registered"
                    )));
                }
                Some(state) if state != crate::placement::NODE_STATE_READY => {
                    return Err(ControlError(format!(
                        "placement_node_not_ready: node {node_id} is {state} and accepts no new accounts"
                    )));
                }
                Some(_) => {}
            }
        }
        let placement = match (&current, expected_generation) {
            (None, _) => {
                sqlx::query(
                    "INSERT INTO account_placement(account_id,node_id,generation,state,updated_at_ms) VALUES($1,$2,1,$3,$4)",
                )
                .bind(account_id)
                .bind(node_id)
                .bind(PLACEMENT_STATE_READY)
                .bind(now_ms)
                .execute(&mut *transaction)
                .await?;
                AccountPlacement {
                    account_id: account_id.to_owned(),
                    node_id: node_id.to_owned(),
                    generation: 1,
                    state: PLACEMENT_STATE_READY.to_owned(),
                    updated_at_ms: now_ms,
                }
            }
            (Some(current), Some(expected)) if current.generation != expected => {
                return Err(stale_generation_error(
                    account_id,
                    expected,
                    current.generation,
                ));
            }
            (Some(current), None) => {
                return Err(stale_generation_error(account_id, 0, current.generation));
            }
            (Some(current), Some(_expected)) => {
                let generation = current.generation + 1;
                sqlx::query(
                    "UPDATE account_placement SET node_id=$2,generation=$3,state=$4,updated_at_ms=$5 WHERE account_id=$1",
                )
                .bind(account_id)
                .bind(node_id)
                .bind(generation)
                .bind(PLACEMENT_STATE_READY)
                .bind(now_ms)
                .execute(&mut *transaction)
                .await?;
                AccountPlacement {
                    account_id: account_id.to_owned(),
                    node_id: node_id.to_owned(),
                    generation,
                    state: PLACEMENT_STATE_READY.to_owned(),
                    updated_at_ms: now_ms,
                }
            }
        };
        transaction.commit().await?;
        Ok(placement)
    }

    /// Set the state of one placement, for moving and for unreachable nodes.
    pub async fn set_placement_state(
        &self,
        account_id: &str,
        state: &str,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        if !PLACEMENT_STATES.contains(&state) {
            return Err(ControlError(format!("Unknown placement state: {state}")));
        }
        let result = sqlx::query(
            "UPDATE account_placement SET state=$2,updated_at_ms=$3 WHERE account_id=$1",
        )
        .bind(account_id)
        .bind(state)
        .bind(now_ms)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Open a move for one account.
    ///
    /// The placement moves to moving in the same transaction, so there is no
    /// instant in which the account looks placed and ready while its bytes
    /// are in flight.
    pub async fn begin_move(
        &self,
        account_id: &str,
        from_node: &str,
        to_node: &str,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        let mut transaction = self.pool().begin().await?;
        lock_account(&mut transaction, account_id).await?;
        let result = sqlx::query(
            "UPDATE account_placement SET state=$3,updated_at_ms=$4 WHERE account_id=$1 AND node_id=$2",
        )
        .bind(account_id)
        .bind(from_node)
        .bind(PLACEMENT_STATE_MOVING)
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        if result.rows_affected() == 1 {
            sqlx::query(
                "INSERT INTO account_move(account_id,from_node,to_node,state,started_at_ms,verified_at_ms) VALUES($1,$2,$3,$4,$5,NULL) ON CONFLICT(account_id) DO UPDATE SET from_node=EXCLUDED.from_node,to_node=EXCLUDED.to_node,state=EXCLUDED.state,started_at_ms=EXCLUDED.started_at_ms,verified_at_ms=NULL",
            )
            .bind(account_id)
            .bind(from_node)
            .bind(to_node)
            .bind(MOVE_STATE_MOVING)
            .bind(now_ms)
            .execute(&mut *transaction)
            .await?;
        }
        transaction.commit().await?;
        Ok(result.rows_affected() == 1)
    }

    /// Record that a move finished and every hash was verified.
    pub async fn complete_move(&self, account_id: &str, now_ms: i64) -> Result<bool, ControlError> {
        let mut transaction = self.pool().begin().await?;
        lock_account(&mut transaction, account_id).await?;
        let result = sqlx::query(
            "UPDATE account_move SET state=$2,verified_at_ms=$3 WHERE account_id=$1 AND state=$4",
        )
        .bind(account_id)
        .bind(MOVE_STATE_VERIFIED)
        .bind(now_ms)
        .bind(MOVE_STATE_MOVING)
        .execute(&mut *transaction)
        .await?;
        if result.rows_affected() == 1 {
            sqlx::query(
                "UPDATE account_placement SET state=$2,updated_at_ms=$3 WHERE account_id=$1 AND state=$4",
            )
            .bind(account_id)
            .bind(PLACEMENT_STATE_READY)
            .bind(now_ms)
            .bind(PLACEMENT_STATE_MOVING)
            .execute(&mut *transaction)
            .await?;
        }
        transaction.commit().await?;
        Ok(result.rows_affected() == 1)
    }

    /// Abort a move and leave the account on its source node.
    pub async fn abort_move(&self, account_id: &str) -> Result<bool, ControlError> {
        let mut transaction = self.pool().begin().await?;
        lock_account(&mut transaction, account_id).await?;
        let result =
            sqlx::query("UPDATE account_move SET state='aborted' WHERE account_id=$1 AND state=$2")
                .bind(account_id)
                .bind(MOVE_STATE_MOVING)
                .execute(&mut *transaction)
                .await?;
        if result.rows_affected() == 1 {
            sqlx::query("UPDATE account_placement SET state=$2 WHERE account_id=$1 AND state=$3")
                .bind(account_id)
                .bind(PLACEMENT_STATE_READY)
                .bind(PLACEMENT_STATE_MOVING)
                .execute(&mut *transaction)
                .await?;
        }
        transaction.commit().await?;
        Ok(result.rows_affected() == 1)
    }

    /// Read the move of one account.
    pub async fn move_for(&self, account_id: &str) -> Result<Option<AccountMove>, ControlError> {
        let row = sqlx::query(&format!(
            "SELECT {MOVE_COLUMNS} FROM account_move WHERE account_id=$1"
        ))
        .bind(account_id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.as_ref().map(move_from_row))
    }

    /// Every move row, in account-id order.
    pub async fn list_moves(&self) -> Result<Vec<AccountMove>, ControlError> {
        let rows = sqlx::query(&format!(
            "SELECT {MOVE_COLUMNS} FROM account_move ORDER BY account_id"
        ))
        .fetch_all(self.pool())
        .await?;
        Ok(rows.iter().map(move_from_row).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::postgres::tests::{isolated, skip};

    #[tokio::test]
    async fn advisory_lock_failure_is_returned_instead_of_panicking() {
        let Some(guard) = isolated().await else {
            skip("advisory lock failure propagation");
            return;
        };
        let mut transaction = guard.control.pool().begin().await.unwrap();
        let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
        let terminated: bool = sqlx::query_scalar("SELECT pg_terminate_backend($1)")
            .bind(pid)
            .fetch_one(guard.control.pool())
            .await
            .unwrap();
        assert!(terminated);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let error = lock_account(&mut transaction, "account-lock")
            .await
            .expect_err("a terminated backend makes advisory lock acquisition fail");
        assert!(!error.0.is_empty());
        let _ = transaction.rollback().await;
        guard.close().await;
    }
}
