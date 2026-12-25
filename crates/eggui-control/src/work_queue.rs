//! Control-plane work queue and account lease operations.

use std::fmt;

use rusqlite::{OptionalExtension, types::Value};

use crate::{ControlError, SqliteControl};

/// The persisted lifecycle state of a work item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkItemState {
    Queued,
    Leased,
    Done,
    Failed,
    Cancelled,
}

impl WorkItemState {
    /// The lowercase state stored by both control backends.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Leased => "leased",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// Parse a persisted work-item state.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "leased" => Some(Self::Leased),
            "done" => Some(Self::Done),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

impl fmt::Display for WorkItemState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One durable unit of background work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItem {
    pub id: String,
    pub kind: String,
    pub account_id: String,
    pub node_id: String,
    pub due_at_ms: i64,
    pub state: WorkItemState,
    pub attempts: i64,
    pub lease_owner: Option<String>,
    pub lease_until_ms: Option<i64>,
    pub payload_json: Option<String>,
    pub last_error: Option<String>,
    pub updated_at_ms: i64,
}

/// A lease that prevents two workers processing one account at once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountLease {
    pub account_id: String,
    pub owner: String,
    pub until_ms: i64,
}

/// Counts of queued work grouped by kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueDepth {
    pub kind: String,
    pub queued: i64,
    pub leased: i64,
    pub failed: i64,
    pub oldest_due_at_ms: Option<i64>,
}

/// Equality filters for listing work items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkItemFilter {
    pub node_id: Option<String>,
    pub kind: Option<String>,
    pub account_id: Option<String>,
    pub state: Option<WorkItemState>,
    pub limit: Option<i64>,
}

const WORK_ITEM_COLUMNS: &str = "id,kind,account_id,node_id,due_at_ms,state,attempts,lease_owner,lease_until_ms,payload_json,last_error,updated_at_ms";

fn work_item_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkItem> {
    let state: String = row.get(5)?;
    let state = WorkItemState::parse(&state).ok_or_else(|| {
        rusqlite::Error::InvalidColumnType(5, "state".to_owned(), rusqlite::types::Type::Text)
    })?;
    Ok(WorkItem {
        id: row.get(0)?,
        kind: row.get(1)?,
        account_id: row.get(2)?,
        node_id: row.get(3)?,
        due_at_ms: row.get(4)?,
        state,
        attempts: row.get(6)?,
        lease_owner: row.get(7)?,
        lease_until_ms: row.get(8)?,
        payload_json: row.get(9)?,
        last_error: row.get(10)?,
        updated_at_ms: row.get(11)?,
    })
}

fn account_lease_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AccountLease> {
    Ok(AccountLease {
        account_id: row.get(0)?,
        owner: row.get(1)?,
        until_ms: row.get(2)?,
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

impl SqliteControl {
    /// Insert or replace a projected work item.
    pub async fn enqueue_work_item(&self, item: &WorkItem) -> Result<(), ControlError> {
        let item = item.clone();
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO work_items(id,kind,account_id,node_id,due_at_ms,state,attempts,lease_owner,lease_until_ms,payload_json,last_error,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12) ON CONFLICT(id) DO UPDATE SET kind=excluded.kind,account_id=excluded.account_id,node_id=excluded.node_id,due_at_ms=excluded.due_at_ms,state=excluded.state,attempts=excluded.attempts,lease_owner=excluded.lease_owner,lease_until_ms=excluded.lease_until_ms,payload_json=excluded.payload_json,last_error=excluded.last_error,updated_at_ms=excluded.updated_at_ms",
                rusqlite::params![
                    item.id,
                    item.kind,
                    item.account_id,
                    item.node_id,
                    item.due_at_ms,
                    item.state.as_str(),
                    item.attempts,
                    item.lease_owner,
                    item.lease_until_ms,
                    item.payload_json,
                    item.last_error,
                    item.updated_at_ms,
                ],
            )?;
            Ok(())
        })
        .await
    }

    /// Atomically insert projected items without changing queued/leased rows or fencing attempts.
    pub async fn enqueue_work_items(&self, items: &[WorkItem]) -> Result<(), ControlError> {
        let items = items.to_vec();
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            for item in items {
                transaction.execute("INSERT INTO work_items(id,kind,account_id,node_id,due_at_ms,state,attempts,lease_owner,lease_until_ms,payload_json,last_error,updated_at_ms) VALUES(?1,?2,?3,?4,?5,'queued',?6,NULL,NULL,?7,NULL,?8) ON CONFLICT(id) DO UPDATE SET kind=excluded.kind,account_id=excluded.account_id,node_id=excluded.node_id,due_at_ms=excluded.due_at_ms,state='queued',attempts=excluded.attempts,lease_owner=NULL,lease_until_ms=NULL,payload_json=excluded.payload_json,last_error=NULL,updated_at_ms=excluded.updated_at_ms WHERE work_items.state IN ('failed','done','cancelled')",
                    rusqlite::params![item.id,item.kind,item.account_id,item.node_id,item.due_at_ms,item.attempts,item.payload_json,item.updated_at_ms])?;
            }
            transaction.commit()?;
            Ok(())
        }).await
    }

    /// Read a bounded batch by stable work-item ids.
    pub async fn work_items_by_ids(&self, ids: &[String]) -> Result<Vec<WorkItem>, ControlError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = ids.to_vec();
        self.call(move |connection| {
            let placeholders = (1..=ids.len()).map(|index| format!("?{index}")).collect::<Vec<_>>().join(",");
            let sql = format!("SELECT {WORK_ITEM_COLUMNS} FROM work_items WHERE id IN ({placeholders}) ORDER BY id");
            let mut statement = connection.prepare(&sql)?;
            let rows = statement.query_map(rusqlite::params_from_iter(ids.iter()), work_item_from_row)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(ControlError::from)
        }).await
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
        let node_id = node_id.to_owned();
        let owner = owner.to_owned();
        let kinds = kinds.to_vec();
        self.call(move |connection| {
            let transaction = connection
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let mut parameters = vec![
                Value::Text(owner),
                Value::Integer(now_ms.saturating_add(lease_ms)),
                Value::Integer(now_ms),
                Value::Text(node_id),
                Value::Integer(now_ms),
            ];
            let mut sql = String::from(
                "UPDATE work_items SET state='leased',lease_owner=?1,lease_until_ms=?2,attempts=attempts+1,updated_at_ms=?3 WHERE id IN (SELECT id FROM work_items WHERE node_id=?4 AND ((state='queued' AND due_at_ms<=?5) OR (state='leased' AND lease_until_ms IS NOT NULL AND lease_until_ms<=?5))",
            );
            if !kinds.is_empty() {
                sql.push_str(" AND kind IN (");
                for (index, kind) in kinds.iter().enumerate() {
                    if index > 0 {
                        sql.push(',');
                    }
                    let placeholder = parameters.len() + 1;
                    sql.push_str(&format!("?{placeholder}"));
                    parameters.push(Value::Text(kind.clone()));
                }
                sql.push(')');
            }
            let limit_placeholder = parameters.len() + 1;
            sql.push_str(&format!(
                " ORDER BY due_at_ms ASC,id ASC LIMIT ?{limit_placeholder}) RETURNING {WORK_ITEM_COLUMNS}"
            ));
            parameters.push(Value::Integer(limit.max(0)));
            let mut claimed = {
                let mut statement = transaction.prepare(&sql)?;
                let rows = statement.query_map(rusqlite::params_from_iter(parameters.iter()), work_item_from_row)?;
                rows.collect::<Result<Vec<_>, _>>()?
            };
            sort_work_items(&mut claimed);
            transaction.commit()?;
            Ok(claimed)
        })
        .await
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
        let id = id.to_owned();
        let owner = owner.to_owned();
        self.call(move |connection| {
            let changed = connection.execute(
                "UPDATE work_items SET lease_until_ms=?4,updated_at_ms=?3 WHERE id=?1 AND state='leased' AND lease_owner=?2 AND attempts=?5 AND lease_until_ms IS NOT NULL AND lease_until_ms>?3",
                rusqlite::params![
                    id,
                    owner,
                    now_ms,
                    now_ms.saturating_add(lease_ms),
                    attempts
                ],
            )?;
            Ok(changed == 1)
        })
        .await
    }

    /// Complete an item only when the caller still owns this claim generation.
    pub async fn complete_work_item(
        &self,
        id: &str,
        owner: &str,
        attempts: i64,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        let id = id.to_owned();
        let owner = owner.to_owned();
        self.call(move |connection| {
            let changed = connection.execute(
                "UPDATE work_items SET state='done',lease_owner=NULL,lease_until_ms=NULL,updated_at_ms=?4 WHERE id=?1 AND state='leased' AND lease_owner=?2 AND attempts=?3",
                rusqlite::params![id, owner, attempts, now_ms],
            )?;
            Ok(changed == 1)
        })
        .await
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
        let id = id.to_owned();
        let owner = owner.to_owned();
        let error: String = error.chars().take(512).collect();
        self.call(move |connection| {
            let (state, due_at_ms) = if attempts >= 5 {
                ("failed", None)
            } else {
                ("queued", Some(now_ms.saturating_add(retry_backoff_ms(attempts))))
            };
            let changed = connection.execute(
                "UPDATE work_items SET state=?4,due_at_ms=COALESCE(?5,due_at_ms),lease_owner=NULL,lease_until_ms=NULL,last_error=?6,updated_at_ms=?7 WHERE id=?1 AND state='leased' AND lease_owner=?2 AND attempts=?3",
                rusqlite::params![id, owner, attempts, state, due_at_ms, error, now_ms],
            )?;
            Ok(changed == 1)
        })
        .await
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
        let id = id.to_owned();
        let owner = owner.to_owned();
        self.call(move |connection| {
            let changed = connection.execute(
                "UPDATE work_items SET state='queued',due_at_ms=?4,lease_owner=NULL,lease_until_ms=NULL,updated_at_ms=?5 WHERE id=?1 AND state='leased' AND lease_owner=?2 AND attempts=?3",
                rusqlite::params![id, owner, attempts, due_at_ms, now_ms],
            )?;
            Ok(changed == 1)
        })
        .await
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
        let id = id.to_owned();
        let owner = owner.to_owned();
        let error: String = error.chars().take(512).collect();
        self.call(move |connection| {
            let changed = connection.execute(
                "UPDATE work_items SET state='queued',due_at_ms=?4,attempts=0,lease_owner=NULL,lease_until_ms=NULL,last_error=?5,updated_at_ms=?6 WHERE id=?1 AND state='leased' AND lease_owner=?2 AND attempts=?3",
                rusqlite::params![id, owner, attempts, due_at_ms, error, now_ms],
            )?;
            Ok(changed == 1)
        })
        .await
    }

    /// Return a leased item to the queue on its owning node, fenced by the
    /// claim generation.
    ///
    /// Only the caller that still holds the live claim may redirect the item.
    /// The row keeps its due time so the owning node can claim it, and the
    /// attempt is not consumed by the redirect.
    pub async fn redirect_work_item(
        &self,
        id: &str,
        owner: &str,
        attempts: i64,
        node_id: &str,
        now_ms: i64,
    ) -> Result<bool, ControlError> {
        let id = id.to_owned();
        let owner = owner.to_owned();
        let node_id = node_id.to_owned();
        self.call(move |connection| {
            let changed = connection.execute(
                "UPDATE work_items SET node_id=?4,state='queued',attempts=CASE WHEN attempts>0 THEN attempts-1 ELSE 0 END,lease_owner=NULL,lease_until_ms=NULL,last_error=NULL,updated_at_ms=?5 WHERE id=?1 AND state='leased' AND lease_owner=?2 AND attempts=?3",
                rusqlite::params![id, owner, attempts, node_id, now_ms],
            )?;
            Ok(changed == 1)
        })
        .await
    }

    /// Cancel an item and clear any lease it holds.
    pub async fn cancel_work_item(&self, id: &str) -> Result<bool, ControlError> {
        let id = id.to_owned();
        self.call(move |connection| {
            let changed = connection.execute(
                "UPDATE work_items SET state='cancelled',lease_owner=NULL,lease_until_ms=NULL WHERE id=?1 AND state<>'cancelled'",
                rusqlite::params![id],
            )?;
            Ok(changed == 1)
        })
        .await
    }

    /// List work items by equality filters, in due-time order.
    pub async fn list_work_items(
        &self,
        filter: &WorkItemFilter,
    ) -> Result<Vec<WorkItem>, ControlError> {
        let filter = filter.clone();
        self.call(move |connection| {
            let limit = filter.limit.map(|value| value.max(0)).unwrap_or(-1);
            let mut statement = connection.prepare(&format!(
                "SELECT {WORK_ITEM_COLUMNS} FROM work_items WHERE (?1 IS NULL OR node_id=?1) AND (?2 IS NULL OR kind=?2) AND (?3 IS NULL OR account_id=?3) AND (?4 IS NULL OR state=?4) ORDER BY due_at_ms ASC,id ASC LIMIT ?5"
            ))?;
            let rows = statement.query_map(
                rusqlite::params![
                    filter.node_id.as_deref(),
                    filter.kind.as_deref(),
                    filter.account_id.as_deref(),
                    filter.state.map(|state| state.as_str()),
                    limit,
                ],
                work_item_from_row,
            )?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(ControlError::from)
        })
        .await
    }

    /// Count queued, leased, and failed items by kind.
    ///
    /// `oldest_due_at_ms` covers queued items and leased items whose lease has
    /// expired by `now_ms`, so a dead worker's only item counts as due work.
    pub async fn queue_depth(&self, now_ms: i64) -> Result<Vec<QueueDepth>, ControlError> {
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT kind,SUM(CASE WHEN state='queued' THEN 1 ELSE 0 END),SUM(CASE WHEN state='leased' THEN 1 ELSE 0 END),SUM(CASE WHEN state='failed' THEN 1 ELSE 0 END),MIN(CASE WHEN state='queued' OR (state='leased' AND lease_until_ms IS NOT NULL AND lease_until_ms<=?1) THEN due_at_ms END) FROM work_items GROUP BY kind ORDER BY kind",
            )?;
            let rows = statement.query_map(rusqlite::params![now_ms], |row| {
                Ok(QueueDepth {
                    kind: row.get(0)?,
                    queued: row.get(1)?,
                    leased: row.get(2)?,
                    failed: row.get(3)?,
                    oldest_due_at_ms: row.get(4)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(ControlError::from)
        })
        .await
    }

    /// Node-scoped readiness depth; expired leased rows remain due.
    pub async fn queue_depth_for_node(
        &self,
        node_id: &str,
        now_ms: i64,
    ) -> Result<Vec<QueueDepth>, ControlError> {
        let node_id = node_id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT kind,SUM(CASE WHEN state='queued' THEN 1 ELSE 0 END),SUM(CASE WHEN state='leased' THEN 1 ELSE 0 END),SUM(CASE WHEN state='failed' THEN 1 ELSE 0 END),MIN(CASE WHEN state='queued' OR (state='leased' AND lease_until_ms IS NOT NULL AND lease_until_ms<=?2) THEN due_at_ms END) FROM work_items WHERE node_id=?1 AND state IN ('queued','leased','failed') GROUP BY kind ORDER BY kind")?;
            let rows = statement.query_map(rusqlite::params![node_id, now_ms], |row| Ok(QueueDepth { kind: row.get(0)?, queued: row.get(1)?, leased: row.get(2)?, failed: row.get(3)?, oldest_due_at_ms: row.get(4)? }))?;
            rows.collect::<Result<Vec<_>, _>>().map_err(ControlError::from)
        }).await
    }

    /// Kinds with a live lease on one node, without materializing queue rows.
    pub async fn leased_kinds_with_live_lease(
        &self,
        node_id: &str,
        now_ms: i64,
    ) -> Result<Vec<String>, ControlError> {
        let node_id = node_id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT DISTINCT kind FROM work_items WHERE node_id=?1 AND state='leased' AND lease_until_ms>?2 ORDER BY kind")?;
            let rows = statement.query_map(rusqlite::params![node_id, now_ms], |row| row.get(0))?;
            rows.collect::<Result<Vec<_>, _>>().map_err(ControlError::from)
        }).await
    }

    /// Delete at most limit old terminal items for one node.
    pub async fn delete_terminal_work_items(
        &self,
        node_id: &str,
        cutoff_ms: i64,
        limit: usize,
    ) -> Result<usize, ControlError> {
        let node_id = node_id.to_owned();
        let limit = limit.clamp(1, 1000) as i64;
        self.call(move |connection| {
            let removed = connection.execute("DELETE FROM work_items WHERE id IN (SELECT id FROM work_items WHERE node_id=?1 AND state IN ('done','cancelled') AND due_at_ms<?2 ORDER BY due_at_ms,id LIMIT ?3) AND node_id=?1 AND state IN ('done','cancelled') AND due_at_ms<?2", rusqlite::params![node_id, cutoff_ms, limit])?;
            Ok(removed)
        }).await
    }

    /// Take or renew an account lease unless another owner holds a live one.
    pub async fn acquire_account_lease(
        &self,
        account_id: &str,
        owner: &str,
        now_ms: i64,
        lease_ms: i64,
    ) -> Result<bool, ControlError> {
        let account_id = account_id.to_owned();
        let owner = owner.to_owned();
        let until_ms = now_ms.saturating_add(lease_ms);
        self.call(move |connection| {
            let changed = connection.execute(
                "INSERT INTO account_lease(account_id,owner,until_ms) VALUES(?1,?2,?3) ON CONFLICT(account_id) DO UPDATE SET owner=excluded.owner,until_ms=excluded.until_ms WHERE account_lease.until_ms<=?4 OR account_lease.owner=excluded.owner",
                rusqlite::params![account_id, owner, until_ms, now_ms],
            )?;
            Ok(changed == 1)
        })
        .await
    }

    /// Release an account lease only when the caller owns it.
    pub async fn release_account_lease(
        &self,
        account_id: &str,
        owner: &str,
    ) -> Result<bool, ControlError> {
        let account_id = account_id.to_owned();
        let owner = owner.to_owned();
        self.call(move |connection| {
            let changed = connection.execute(
                "DELETE FROM account_lease WHERE account_id=?1 AND owner=?2",
                rusqlite::params![account_id, owner],
            )?;
            Ok(changed == 1)
        })
        .await
    }

    /// Read one account lease.
    pub async fn account_lease(
        &self,
        account_id: &str,
    ) -> Result<Option<AccountLease>, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT account_id,owner,until_ms FROM account_lease WHERE account_id=?1",
            )?;
            statement
                .query_row(rusqlite::params![account_id], account_lease_from_row)
                .optional()
                .map_err(ControlError::from)
        })
        .await
    }

    /// List all account leases in account-id order.
    pub async fn list_account_leases(&self) -> Result<Vec<AccountLease>, ControlError> {
        self.call(|connection| {
            let mut statement = connection.prepare(
                "SELECT account_id,owner,until_ms FROM account_lease ORDER BY account_id",
            )?;
            let rows = statement.query_map([], account_lease_from_row)?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(ControlError::from)
        })
        .await
    }
}
