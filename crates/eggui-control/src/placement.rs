//! Control-plane schema 7: the node registry, the account placement table and
//! the move journal.
//!
//! ADR-0045 decides that a node registry lives in the control plane, that
//! placement is by account with a generation, and that the owning node
//! enforces ownership. These are the rows that make those decisions
//! mechanical instead of conventional: every node sees the same placement,
//! and a write that carries a stale generation is refused.
//!
//! The store methods live here rather than in lib.rs so the file that owns
//! the SQLite control plane does not grow a second schema's worth of code.
//! Both backends implement the same semantics, and the shared contract suite
//! runs every check against each of them.

use rusqlite::OptionalExtension;

use crate::{ControlError, SqliteControl};

/// A content node is ready to receive accounts.
pub const NODE_STATE_READY: &str = "ready";
/// A draining node accepts no new accounts and finishes its runs.
pub const NODE_STATE_DRAINING: &str = "draining";
/// A node that stopped answering within the heartbeat window.
pub const NODE_STATE_UNREACHABLE: &str = "unreachable";
/// The states a node may hold.
pub const NODE_STATES: [&str; 3] = [
    NODE_STATE_READY,
    NODE_STATE_DRAINING,
    NODE_STATE_UNREACHABLE,
];

/// The account is served by the node that owns it.
pub const PLACEMENT_STATE_READY: &str = "ready";
/// The account is moving; new runs are refused while bytes move.
pub const PLACEMENT_STATE_MOVING: &str = "moving";
/// The owning node is gone; the account is unavailable until it is restored.
pub const PLACEMENT_STATE_UNREACHABLE: &str = "unreachable";
/// The states a placement may hold.
pub const PLACEMENT_STATES: [&str; 3] = [
    PLACEMENT_STATE_READY,
    PLACEMENT_STATE_MOVING,
    PLACEMENT_STATE_UNREACHABLE,
];

/// A move is in flight.
pub const MOVE_STATE_MOVING: &str = "moving";
/// A move completed and every hash was verified.
pub const MOVE_STATE_VERIFIED: &str = "verified";
/// A move was abandoned; the account stayed on its source node.
pub const MOVE_STATE_ABORTED: &str = "aborted";
/// A move failed; the account stayed on its source node.
pub const MOVE_STATE_FAILED: &str = "failed";
/// The states a move may hold.
pub const MOVE_STATES: [&str; 4] = [
    MOVE_STATE_MOVING,
    MOVE_STATE_VERIFIED,
    MOVE_STATE_ABORTED,
    MOVE_STATE_FAILED,
];

/// A registered content node.
///
/// generation is monotonic per node and increments when the node restarts, so
/// a lease held by a previous process of the same node cannot be confused
/// with one held now. Capacity_runtimes and capacity_streams are what the
/// node currently holds, which is what the router reads to decide whether the
/// node is full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub node_id: String,
    pub endpoint: String,
    pub node_role: String,
    pub generation: i64,
    pub capacity_runtimes: i64,
    pub capacity_streams: i64,
    pub open_runtimes: i64,
    pub active_streams: i64,
    pub state: String,
    pub heartbeat_at_ms: i64,
    pub release: String,
}

/// Which node owns one account.
///
/// generation increments on every move. A write that changes the placement
/// must carry the generation it observed; the store refuses the write when
/// the stored generation has moved on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountPlacement {
    pub account_id: String,
    pub node_id: String,
    pub generation: i64,
    pub state: String,
    pub updated_at_ms: i64,
}

/// The move in flight, or the last one, for one account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountMove {
    pub account_id: String,
    pub from_node: Option<String>,
    pub to_node: Option<String>,
    pub state: String,
    pub started_at_ms: Option<i64>,
    pub verified_at_ms: Option<i64>,
}

/// The error a stale generation produces.
///
/// The name is the contract: a caller that sees it retries from a fresh read
/// rather than retrying the write, because the write it held is stale by
/// definition.
pub fn stale_generation_error(account_id: &str, expected: i64, actual: i64) -> ControlError {
    ControlError(format!(
        "placement_generation_stale: account {account_id} is at generation {actual}, not {expected}; remedy: re-read the placement and decide again"
    ))
}

/// Read one node.
pub(crate) fn node_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Node> {
    Ok(Node {
        node_id: row.get(0)?,
        endpoint: row.get(1)?,
        node_role: row.get(2)?,
        generation: row.get(3)?,
        capacity_runtimes: row.get(4)?,
        capacity_streams: row.get(5)?,
        open_runtimes: row.get(6)?,
        active_streams: row.get(7)?,
        state: row.get(8)?,
        heartbeat_at_ms: row.get(9)?,
        release: row.get(10)?,
    })
}

/// Read one placement.
pub(crate) fn placement_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AccountPlacement> {
    Ok(AccountPlacement {
        account_id: row.get(0)?,
        node_id: row.get(1)?,
        generation: row.get(2)?,
        state: row.get(3)?,
        updated_at_ms: row.get(4)?,
    })
}

/// Read one move.
pub(crate) fn move_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AccountMove> {
    Ok(AccountMove {
        account_id: row.get(0)?,
        from_node: row.get(1)?,
        to_node: row.get(2)?,
        state: row.get(3)?,
        started_at_ms: row.get(4)?,
        verified_at_ms: row.get(5)?,
    })
}

impl SqliteControl {
    /// Register a node, or refresh the row of a node that already exists.
    ///
    /// The generation is the caller's: a node that restarts reads its own
    /// stored generation, increments it and writes it back, so the increment
    /// is monotonic across restarts without the store inventing one.
    pub async fn register_node(&self, node: &Node) -> Result<(), ControlError> {
        if !NODE_STATES.contains(&node.state.as_str()) {
            return Err(ControlError(format!("Unknown node state: {}", node.state)));
        }
        let node = node.clone();
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO nodes(node_id,endpoint,node_role,generation,capacity_runtimes,capacity_streams,open_runtimes,active_streams,state,heartbeat_at_ms,release) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11) ON CONFLICT(node_id) DO UPDATE SET endpoint=excluded.endpoint,node_role=excluded.node_role,generation=excluded.generation,capacity_runtimes=excluded.capacity_runtimes,capacity_streams=excluded.capacity_streams,open_runtimes=excluded.open_runtimes,active_streams=excluded.active_streams,state=excluded.state,heartbeat_at_ms=excluded.heartbeat_at_ms,release=excluded.release",
                rusqlite::params![
                    node.node_id,
                    node.endpoint,
                    node.node_role,
                    node.generation,
                    node.capacity_runtimes,
                    node.capacity_streams,
                    node.open_runtimes,
                    node.active_streams,
                    node.state,
                    node.heartbeat_at_ms,
                    node.release,
                ],
            )?;
            Ok(())
        })
        .await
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
        let node_id = node_id.to_owned();
        self.call(move |connection| {
            let changed = connection.execute(
                "UPDATE nodes SET heartbeat_at_ms=?2,open_runtimes=?3,active_streams=?4 WHERE node_id=?1",
                rusqlite::params![node_id, heartbeat_at_ms, open_runtimes, active_streams],
            )?;
            Ok(changed == 1)
        })
        .await
    }

    /// Read one node.
    pub async fn node_by_id(&self, node_id: &str) -> Result<Option<Node>, ControlError> {
        let node_id = node_id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT node_id,endpoint,node_role,generation,capacity_runtimes,capacity_streams,open_runtimes,active_streams,state,heartbeat_at_ms,release FROM nodes WHERE node_id=?1",
            )?;
            let node = statement
                .query_row(rusqlite::params![node_id], node_from_row)
                .optional()?;
            Ok(node)
        })
        .await
    }

    /// Every registered node, in node-id order.
    pub async fn list_nodes(&self) -> Result<Vec<Node>, ControlError> {
        self.call(|connection| {
            let mut statement = connection.prepare(
                "SELECT node_id,endpoint,node_role,generation,capacity_runtimes,capacity_streams,open_runtimes,active_streams,state,heartbeat_at_ms,release FROM nodes ORDER BY node_id",
            )?;
            let rows = statement.query_map([], node_from_row)?;
            let mut collected = Vec::new();
            for row in rows {
                collected.push(row?);
            }
            Ok(collected)
        })
        .await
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
        let node_id = node_id.to_owned();
        let state = state.to_owned();
        self.call(move |connection| {
            let changed = connection.execute(
                "UPDATE nodes SET state=?2,heartbeat_at_ms=?3 WHERE node_id=?1",
                rusqlite::params![node_id, state, updated_at_ms],
            )?;
            Ok(changed == 1)
        })
        .await
    }

    /// Read the placement of one account.
    pub async fn placement_for(
        &self,
        account_id: &str,
    ) -> Result<Option<AccountPlacement>, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT account_id,node_id,generation,state,updated_at_ms FROM account_placement WHERE account_id=?1",
            )?;
            let placement = statement
                .query_row(rusqlite::params![account_id], placement_from_row)
                .optional()?;
            Ok(placement)
        })
        .await
    }

    /// Every placement, in account-id order.
    pub async fn list_placements(&self) -> Result<Vec<AccountPlacement>, ControlError> {
        self.call(|connection| {
            let mut statement = connection.prepare(
                "SELECT account_id,node_id,generation,state,updated_at_ms FROM account_placement ORDER BY account_id",
            )?;
            let rows = statement.query_map([], placement_from_row)?;
            let mut collected = Vec::new();
            for row in rows {
                collected.push(row?);
            }
            Ok(collected)
        })
        .await
    }

    /// The placements of one node.
    pub async fn placements_by_node(
        &self,
        node_id: &str,
    ) -> Result<Vec<AccountPlacement>, ControlError> {
        let node_id = node_id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT account_id,node_id,generation,state,updated_at_ms FROM account_placement WHERE node_id=?1 ORDER BY account_id",
            )?;
            let rows = statement.query_map(rusqlite::params![node_id], placement_from_row)?;
            let mut collected = Vec::new();
            for row in rows {
                collected.push(row?);
            }
            Ok(collected)
        })
        .await
    }

    /// One bounded keyset page of placements ordered by account id.
    pub async fn list_placements_page(
        &self,
        limit: usize,
        after: Option<String>,
    ) -> Result<Vec<AccountPlacement>, ControlError> {
        let limit = i64::try_from(limit.saturating_add(1)).unwrap_or(1001);
        self.call(move |connection| {
            let mut collected = Vec::new();
            if let Some(after) = after {
                let mut statement = connection.prepare("SELECT account_id,node_id,generation,state,updated_at_ms FROM account_placement WHERE account_id>?1 ORDER BY account_id LIMIT ?2")?;
                let rows = statement.query_map(rusqlite::params![after, limit], placement_from_row)?;
                collected.extend(rows.collect::<Result<Vec<_>, _>>()?);
            } else {
                let mut statement = connection.prepare("SELECT account_id,node_id,generation,state,updated_at_ms FROM account_placement ORDER BY account_id LIMIT ?1")?;
                let rows = statement.query_map([limit], placement_from_row)?;
                collected.extend(rows.collect::<Result<Vec<_>, _>>()?);
            }
            Ok(collected)
        }).await
    }

    /// One bounded keyset page of ready placements for one node.
    pub async fn list_placements_page_for_node(
        &self,
        node_id: &str,
        limit: usize,
        after: Option<String>,
    ) -> Result<Vec<AccountPlacement>, ControlError> {
        let node_id = node_id.to_owned();
        let limit = i64::try_from(limit.saturating_add(1)).unwrap_or(1001);
        self.call(move |connection| {
            let mut collected = Vec::new();
            if let Some(after) = after {
                let mut statement = connection.prepare(
                    "SELECT account_id,node_id,generation,state,updated_at_ms FROM account_placement WHERE node_id=?1 AND state='ready' AND account_id>?2 ORDER BY account_id LIMIT ?3",
                )?;
                let rows = statement.query_map(
                    rusqlite::params![node_id, after, limit],
                    placement_from_row,
                )?;
                collected.extend(rows.collect::<Result<Vec<_>, _>>()?);
            } else {
                let mut statement = connection.prepare(
                    "SELECT account_id,node_id,generation,state,updated_at_ms FROM account_placement WHERE node_id=?1 AND state='ready' ORDER BY account_id LIMIT ?2",
                )?;
                let rows = statement.query_map(rusqlite::params![node_id, limit], placement_from_row)?;
                collected.extend(rows.collect::<Result<Vec<_>, _>>()?);
            }
            Ok(collected)
        })
        .await
    }

    /// Count placements grouped by node.
    pub async fn placement_count_by_node(
        &self,
    ) -> Result<std::collections::BTreeMap<String, i64>, ControlError> {
        self.call(|connection| {
            let mut statement = connection.prepare(
                "SELECT node_id,COUNT(*) FROM account_placement GROUP BY node_id ORDER BY node_id",
            )?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            rows.collect::<Result<std::collections::BTreeMap<_, _>, _>>()
                .map_err(ControlError::from)
        })
        .await
    }

    /// Count placements assigned to one node.
    pub async fn placement_count_for_node(&self, node_id: &str) -> Result<i64, ControlError> {
        let node_id = node_id.to_owned();
        self.call(move |connection| {
            connection
                .query_row(
                    "SELECT COUNT(*) FROM account_placement WHERE node_id=?1",
                    [node_id],
                    |row| row.get(0),
                )
                .map_err(ControlError::from)
        })
        .await
    }

    /// Read placements for a bounded batch of account ids.
    pub async fn placements_for_accounts(
        &self,
        account_ids: &[String],
    ) -> Result<Vec<AccountPlacement>, ControlError> {
        if account_ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = account_ids.to_vec();
        self.call(move |connection| {
            let placeholders = (1..=ids.len()).map(|index| format!("?{index}")).collect::<Vec<_>>().join(",");
            let sql = format!("SELECT account_id,node_id,generation,state,updated_at_ms FROM account_placement WHERE account_id IN ({placeholders}) ORDER BY account_id");
            let mut statement = connection.prepare(&sql)?;
            let rows = statement.query_map(rusqlite::params_from_iter(ids.iter()), placement_from_row)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(ControlError::from)
        }).await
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
        let account_id = account_id.to_owned();
        let node_id = node_id.to_owned();
        self.call(move |connection| {
            let transaction =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let current = {
                let mut statement = transaction.prepare(
                    "SELECT account_id,node_id,generation,state,updated_at_ms FROM account_placement WHERE account_id=?1",
                )?;
                statement
                    .query_row(rusqlite::params![account_id], placement_from_row)
                    .optional()?
            };
            // A draining or unreachable node keeps the accounts it already
            // owns but accepts no new one, so a placement that would hand it
            // another account is refused here rather than at the router.
            if current
                .as_ref()
                .is_none_or(|placement| placement.node_id != node_id)
            {
                let node_state: Option<String> = {
                    let mut statement =
                        transaction.prepare("SELECT state FROM nodes WHERE node_id=?1")?;
                    statement
                        .query_row(rusqlite::params![node_id], |row| row.get::<_, String>(0))
                        .optional()?
                };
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
                    transaction.execute(
                        "INSERT INTO account_placement(account_id,node_id,generation,state,updated_at_ms) VALUES(?1,?2,1,'ready',?3)",
                        rusqlite::params![account_id, node_id, now_ms],
                    )?;
                    AccountPlacement {
                        account_id: account_id.clone(),
                        node_id: node_id.clone(),
                        generation: 1,
                        state: PLACEMENT_STATE_READY.to_owned(),
                        updated_at_ms: now_ms,
                    }
                }
                (Some(current), Some(expected)) if current.generation != expected => {
                    return Err(stale_generation_error(
                        &account_id,
                        expected,
                        current.generation,
                    ));
                }
                (Some(current), None) => {
                    return Err(stale_generation_error(
                        &account_id,
                        0,
                        current.generation,
                    ));
                }
                (Some(current), Some(_expected)) => {
                    let generation = current.generation + 1;
                    transaction.execute(
                        "UPDATE account_placement SET node_id=?2,generation=?3,state='ready',updated_at_ms=?4 WHERE account_id=?1",
                        rusqlite::params![account_id, node_id, generation, now_ms],
                    )?;
                    AccountPlacement {
                        account_id: account_id.clone(),
                        node_id: node_id.clone(),
                        generation,
                        state: PLACEMENT_STATE_READY.to_owned(),
                        updated_at_ms: now_ms,
                    }
                }
            };
            transaction.commit()?;
            Ok(placement)
        })
        .await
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
        let account_id = account_id.to_owned();
        let state = state.to_owned();
        self.call(move |connection| {
            let changed = connection.execute(
                "UPDATE account_placement SET state=?2,updated_at_ms=?3 WHERE account_id=?1",
                rusqlite::params![account_id, state, now_ms],
            )?;
            Ok(changed == 1)
        })
        .await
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
        let account_id = account_id.to_owned();
        let from_node = from_node.to_owned();
        let to_node = to_node.to_owned();
        self.call(move |connection| {
            let transaction =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let changed = transaction.execute(
                "UPDATE account_placement SET state='moving',updated_at_ms=?3 WHERE account_id=?1 AND node_id=?2",
                rusqlite::params![account_id, from_node, now_ms],
            )?;
            if changed == 1 {
                transaction.execute(
                    "INSERT INTO account_move(account_id,from_node,to_node,state,started_at_ms,verified_at_ms) VALUES(?1,?2,?3,'moving',?4,NULL) ON CONFLICT(account_id) DO UPDATE SET from_node=excluded.from_node,to_node=excluded.to_node,state=excluded.state,started_at_ms=excluded.started_at_ms,verified_at_ms=NULL",
                    rusqlite::params![account_id, from_node, to_node, now_ms],
                )?;
            }
            transaction.commit()?;
            Ok(changed == 1)
        })
        .await
    }

    /// Record that a move finished and every hash was verified.
    pub async fn complete_move(&self, account_id: &str, now_ms: i64) -> Result<bool, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            let transaction =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let changed = transaction.execute(
                "UPDATE account_move SET state='verified',verified_at_ms=?2 WHERE account_id=?1 AND state='moving'",
                rusqlite::params![account_id, now_ms],
            )?;
            if changed == 1 {
                transaction.execute(
                    "UPDATE account_placement SET state='ready',updated_at_ms=?2 WHERE account_id=?1 AND state='moving'",
                    rusqlite::params![account_id, now_ms],
                )?;
            }
            transaction.commit()?;
            Ok(changed == 1)
        })
        .await
    }

    /// Abort a move and leave the account on its source node.
    pub async fn abort_move(&self, account_id: &str) -> Result<bool, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            let transaction =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let changed = transaction.execute(
                "UPDATE account_move SET state='aborted' WHERE account_id=?1 AND state='moving'",
                rusqlite::params![account_id],
            )?;
            if changed == 1 {
                transaction.execute(
                    "UPDATE account_placement SET state='ready' WHERE account_id=?1 AND state='moving'",
                    rusqlite::params![account_id],
                )?;
            }
            transaction.commit()?;
            Ok(changed == 1)
        })
        .await
    }

    /// Read the move of one account.
    pub async fn move_for(&self, account_id: &str) -> Result<Option<AccountMove>, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT account_id,from_node,to_node,state,started_at_ms,verified_at_ms FROM account_move WHERE account_id=?1",
            )?;
            let entry = statement
                .query_row(rusqlite::params![account_id], move_from_row)
                .optional()?;
            Ok(entry)
        })
        .await
    }

    /// Every move row, in account-id order.
    pub async fn list_moves(&self) -> Result<Vec<AccountMove>, ControlError> {
        self.call(|connection| {
            let mut statement = connection.prepare(
                "SELECT account_id,from_node,to_node,state,started_at_ms,verified_at_ms FROM account_move ORDER BY account_id",
            )?;
            let rows = statement.query_map([], move_from_row)?;
            let mut collected = Vec::new();
            for row in rows {
                collected.push(row?);
            }
            Ok(collected)
        })
        .await
    }
}
