//! H012: the administrator's view of the cluster topology.
//!
//! ADR-0045 gives one control plane a node registry and an account
//! placement table. An administrator needs to see that topology: which
//! nodes exist, which account lives on which node, why an account cannot
//! be placed, and how to drain a node that is going away.
//!
//! The view reads the control plane and nothing else. It never opens an
//! account database, so listing a thousand placements costs one query and
//! no content.
//!
//! A drain stops a node taking new accounts. It does not move the
//! accounts it already holds: moving bytes is the explicit export,
//! transfer, import and place procedure, and doing it quietly from an
//! HTTP call would put two writers on one account. A drain therefore
//! reports the accounts that still need moving.

use axum::{
    Json,
    extract::{Extension, Path as AxumPath, Query},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};

use crate::{AppState, account_move, admin, auth, now_ms};

/// How long a node may stay silent before the admin view calls it gone.
///
/// The plan's window is sixty seconds, which is four missed heartbeats at
/// the fifteen-second interval.
pub const ADMIN_HEARTBEAT_GRACE_MS: i64 = 60_000;

/// The states a node may be put into.
pub const NODE_STATES: [&str; 3] = ["ready", "draining", "unreachable"];

/// One node as the administrator sees it.
#[derive(Debug, Clone, Serialize)]
pub struct AdminNodeView {
    /// The node's id.
    pub node_id: String,
    /// The address other nodes and routers reach it on.
    pub endpoint: String,
    /// What the node does.
    pub node_role: String,
    /// The generation of the node's current process.
    pub generation: i64,
    /// The node's state.
    pub state: String,
    /// How many account runtimes the node may hold.
    pub capacity_runtimes: i64,
    /// How many streams the node may hold.
    pub capacity_streams: i64,
    /// How many account runtimes the node holds now.
    pub open_runtimes: i64,
    /// How many streams the node holds now.
    pub active_streams: i64,
    /// When the node last reported in.
    pub heartbeat_at_ms: i64,
    /// How long ago that was.
    pub heartbeat_age_ms: i64,
    /// Whether the node is inside the heartbeat window.
    pub reachable: bool,
    /// The release the node runs.
    pub release: String,
    /// How many accounts are placed on the node.
    pub placement_count: i64,
}

/// One placement as the administrator sees it.
#[derive(Debug, Clone, Serialize)]
pub struct AdminPlacementView {
    /// The account.
    pub account_id: String,
    /// The node that owns it.
    pub node_id: String,
    /// The placement generation.
    pub generation: i64,
    /// The placement state.
    pub state: String,
    /// When the placement last changed.
    pub updated_at_ms: i64,
    /// Whether the owning node is inside the heartbeat window.
    pub node_reachable: bool,
    /// Why the account cannot be served, when it cannot.
    pub unplaceable_reason: Option<String>,
    /// What that reason means.
    pub unplaceable_detail: Option<String>,
}

/// The node list.
#[derive(Debug, Clone, Serialize)]
pub struct AdminNodeList {
    /// Every registered node.
    pub nodes: Vec<AdminNodeView>,
}

/// The placement list.
#[derive(Debug, Clone, Serialize)]
pub struct AdminPlacementList {
    /// The placements in this bounded keyset page.
    pub placements: Vec<AdminPlacementView>,
    /// Continue after this page when another placement exists.
    pub next_cursor: Option<String>,
}

/// The request that sets a node's state.
#[derive(Debug, Clone, Deserialize)]
pub struct NodeStateRequest {
    /// The state to put the node into.
    pub state: String,
}

/// The request that moves one account.
#[derive(Debug, Clone, Deserialize)]
pub struct MoveAccountRequest {
    /// The node that should own the account.
    pub node_id: String,
    /// The generation the caller observed.
    ///
    /// A stale generation is refused, so no sequence of retries can put an
    /// account on two nodes.
    pub expected_generation: Option<i64>,
}

/// The answer to a drain.
#[derive(Debug, Clone, Serialize)]
pub struct DrainReport {
    /// The node that was drained.
    pub node_id: String,
    /// The accounts that are still on it and still need moving.
    pub accounts_needing_move: Vec<String>,
    /// What the operator has to do next.
    pub next_step: String,
}

/// Query parameters for the bounded admin placement listing.
#[derive(Debug, Deserialize)]
pub struct AdminPlacementListQuery {
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

const PLACEMENT_PAGE_DEFAULT: usize = 500;
const PLACEMENT_PAGE_MAX: usize = 1000;

/// List nodes using SQL placement aggregates, without materializing placements.
pub async fn list_nodes(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
) -> Response {
    if let Some(refusal) = admin::refuse_permission(&context, "server.read") {
        return refusal;
    }
    let control = &state.auth.control;
    let (nodes, counts) = match (
        control.list_nodes().await,
        control.placement_count_by_node().await,
    ) {
        (Ok(nodes), Ok(counts)) => (nodes, counts),
        (Err(error), _) | (_, Err(error)) => return admin::control_failure(&error),
    };
    let now = now_ms();
    let nodes = nodes
        .into_iter()
        .map(|node| {
            let count = counts.get(&node.node_id).copied().unwrap_or(0);
            let reachable = node_reachable(node.heartbeat_at_ms, now);
            AdminNodeView {
                node_id: node.node_id,
                endpoint: node.endpoint,
                node_role: node.node_role,
                generation: node.generation,
                state: node.state,
                capacity_runtimes: node.capacity_runtimes,
                capacity_streams: node.capacity_streams,
                open_runtimes: node.open_runtimes,
                active_streams: node.active_streams,
                heartbeat_at_ms: node.heartbeat_at_ms,
                heartbeat_age_ms: (now - node.heartbeat_at_ms).max(0),
                reachable,
                release: node.release,
                placement_count: count,
            }
        })
        .collect();
    (StatusCode::OK, Json(AdminNodeList { nodes })).into_response()
}

/// List a bounded placement page and why each account may be unserviceable.
pub async fn list_placements(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    Query(query): Query<AdminPlacementListQuery>,
) -> Response {
    if let Some(refusal) = admin::refuse_permission(&context, "server.read") {
        return refusal;
    }
    let limit = query.limit.unwrap_or(PLACEMENT_PAGE_DEFAULT);
    if !(1..=PLACEMENT_PAGE_MAX).contains(&limit) {
        return admin::bad_request(
            "invalid_limit",
            &format!("The placement page limit must be between 1 and {PLACEMENT_PAGE_MAX}."),
        );
    }
    let control = &state.auth.control;
    let page = match control
        .list_placements_page(limit, query.cursor.as_deref())
        .await
    {
        Ok(page) => page,
        Err(error) if error.0 == "invalid_cursor" => {
            return admin::bad_request("invalid_cursor", "The placement page cursor is invalid.");
        }
        Err(error) => return admin::control_failure(&error),
    };
    let nodes = match control.list_nodes().await {
        Ok(nodes) => nodes,
        Err(error) => return admin::control_failure(&error),
    };
    let now = now_ms();
    let placements = page
        .items
        .into_iter()
        .map(|placement| {
            let node = nodes.iter().find(|node| node.node_id == placement.node_id);
            let reachable = node.is_some_and(|node| node_reachable(node.heartbeat_at_ms, now));
            let reason = explain_placement(&placement, node, now);
            AdminPlacementView {
                account_id: placement.account_id,
                node_id: placement.node_id,
                generation: placement.generation,
                state: placement.state,
                updated_at_ms: placement.updated_at_ms,
                node_reachable: reachable,
                unplaceable_reason: reason.as_ref().map(|reason| reason.code.clone()),
                unplaceable_detail: reason.map(|reason| reason.detail),
            }
        })
        .collect();
    (
        StatusCode::OK,
        Json(AdminPlacementList {
            placements,
            next_cursor: page.next_cursor,
        }),
    )
        .into_response()
}

/// Put a node into a state.
///
/// A node that is not ready accepts no new accounts, which is what makes
/// a drain safe.
pub async fn set_node_state(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    AxumPath(node_id): AxumPath<String>,
    Json(payload): Json<NodeStateRequest>,
) -> Response {
    if let Some(refusal) = admin::refuse_permission(&context, "server.manage") {
        return refusal;
    }
    let wanted = payload.state.trim().to_ascii_lowercase();
    if !NODE_STATES.contains(&wanted.as_str()) {
        return admin::bad_request(
            "invalid_node_state",
            &format!("A node state must be one of: {}.", NODE_STATES.join(", ")),
        );
    }
    let control = &state.auth.control;
    match control.node_by_id(&node_id).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return admin::not_found("unknown_node", "No node with that id is registered.");
        }
        Err(error) => return admin::control_failure(&error),
    }
    match control.set_node_state(&node_id, &wanted, now_ms()).await {
        Ok(true) => {
            tracing::info!(node_id = %node_id, state = %wanted, "node state changed");
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "node_id": node_id,
                    "state": wanted,
                })),
            )
                .into_response()
        }
        Ok(false) => admin::not_found("unknown_node", "No node with that id is registered."),
        Err(error) => admin::control_failure(&error),
    }
}

/// Drain a node.
///
/// The node stops accepting new accounts at once. The accounts it already
/// holds are reported, because moving them is the operator's explicit
/// export, transfer, import and place procedure.
pub async fn drain_node(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    AxumPath(node_id): AxumPath<String>,
) -> Response {
    if let Some(refusal) = admin::refuse_permission(&context, "server.manage") {
        return refusal;
    }
    let control = &state.auth.control;
    if let Err(error) = control.node_by_id(&node_id).await {
        return admin::control_failure(&error);
    }
    match control.set_node_state(&node_id, "draining", now_ms()).await {
        Ok(true) => {}
        Ok(false) => {
            return admin::not_found("unknown_node", "No node with that id is registered.");
        }
        Err(error) => return admin::control_failure(&error),
    }
    let accounts = match control.placements_by_node(&node_id).await {
        Ok(placements) => placements
            .into_iter()
            .map(|placement| placement.account_id)
            .collect::<Vec<_>>(),
        Err(error) => return admin::control_failure(&error),
    };
    tracing::info!(node_id = %node_id, accounts = accounts.len(), "node drained");
    (
        StatusCode::OK,
        Json(DrainReport {
            node_id,
            accounts_needing_move: accounts,
            next_step: "Export each account from this node, transfer the bundle, import it on the target node, then place the account there. A drain never moves bytes by itself.".to_owned(),
        }),
    )
        .into_response()
}

/// Move one account to a node.
///
/// The write is a compare-and-swap on the placement generation, so a
/// caller working from a stale view is refused instead of putting the
/// account on two nodes.
pub async fn move_account(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    AxumPath(account_id): AxumPath<String>,
    Json(payload): Json<MoveAccountRequest>,
) -> Response {
    if let Some(refusal) = admin::refuse_permission(&context, "server.manage") {
        return refusal;
    }
    let node_id = payload.node_id.trim().to_owned();
    if node_id.is_empty() {
        return admin::bad_request("invalid_node", "The target node id is required.");
    }
    let control = &state.auth.control;
    match control.node_by_id(&node_id).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return admin::not_found("unknown_node", "No node with that id is registered.");
        }
        Err(error) => return admin::control_failure(&error),
    }
    match account_move::place_account(control, &account_id, &node_id, payload.expected_generation)
        .await
    {
        Ok(placement) => {
            tracing::info!(
                account_id = %placement.account_id,
                node_id = %placement.node_id,
                generation = placement.generation,
                "account placement changed"
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "account_id": placement.account_id,
                    "node_id": placement.node_id,
                    "generation": placement.generation,
                    "state": placement.state,
                })),
            )
                .into_response()
        }
        Err(error) => admin::control_failure(&error),
    }
}

/// Whether a heartbeat is inside the grace window.
fn node_reachable(heartbeat_at_ms: i64, now_ms: i64) -> bool {
    now_ms.saturating_sub(heartbeat_at_ms) <= ADMIN_HEARTBEAT_GRACE_MS
}

/// Why an account cannot be served, when it cannot.
fn explain_placement(
    placement: &eggui_control::AccountPlacement,
    node: Option<&eggui_control::Node>,
    now_ms: i64,
) -> Option<Unplaceable> {
    match placement.state.as_str() {
        "moving" => {
            return Some(Unplaceable {
                code: "account_moving".to_owned(),
                detail: "The account is being moved to another node.".to_owned(),
            });
        }
        "unreachable" => {
            return Some(Unplaceable {
                code: "account_unreachable".to_owned(),
                detail: "The account is marked unreachable.".to_owned(),
            });
        }
        _ => {}
    }
    let node = node?;
    if node.state == "draining" {
        return Some(Unplaceable {
            code: "node_draining".to_owned(),
            detail: "The owning node is draining and will not take new work.".to_owned(),
        });
    }
    if node.state != "ready" {
        return Some(Unplaceable {
            code: "node_unreachable".to_owned(),
            detail: "The owning node is not ready.".to_owned(),
        });
    }
    if !node_reachable(node.heartbeat_at_ms, now_ms) {
        return Some(Unplaceable {
            code: "node_unreachable".to_owned(),
            detail: "The owning node has not reported in inside the heartbeat window.".to_owned(),
        });
    }
    None
}

/// One reason an account cannot be served.
struct Unplaceable {
    /// The named reason.
    code: String,
    /// What the reason means.
    detail: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(state: &str) -> eggui_control::AccountPlacement {
        eggui_control::AccountPlacement {
            account_id: "acct-a".to_owned(),
            node_id: "node-a".to_owned(),
            generation: 1,
            state: state.to_owned(),
            updated_at_ms: 0,
        }
    }

    fn node(state: &str, heartbeat_at_ms: i64) -> eggui_control::Node {
        eggui_control::Node {
            node_id: "node-a".to_owned(),
            endpoint: "http://127.0.0.1:4173".to_owned(),
            node_role: "content".to_owned(),
            generation: 1,
            capacity_runtimes: 32,
            capacity_streams: 16,
            open_runtimes: 0,
            active_streams: 0,
            state: state.to_owned(),
            heartbeat_at_ms,
            release: "test".to_owned(),
        }
    }

    fn reason(
        placement: &eggui_control::AccountPlacement,
        node: Option<&eggui_control::Node>,
        now_ms: i64,
    ) -> Option<String> {
        explain_placement(placement, node, now_ms).map(|unplaceable| unplaceable.code)
    }

    #[test]
    fn a_healthy_placement_has_no_reason() {
        let now = 1_000_000;
        let node = node("ready", now);
        assert_eq!(reason(&placement("ready"), Some(&node), now), None);
    }

    #[test]
    fn a_moving_account_is_reported_as_moving() {
        let now = 1_000_000;
        let node = node("ready", now);
        assert_eq!(
            reason(&placement("moving"), Some(&node), now),
            Some("account_moving".to_owned())
        );
    }

    #[test]
    fn a_draining_node_is_reported_as_draining() {
        let now = 1_000_000;
        let node = node("draining", now);
        assert_eq!(
            reason(&placement("ready"), Some(&node), now),
            Some("node_draining".to_owned())
        );
    }

    #[test]
    fn a_silent_node_is_reported_as_unreachable() {
        let now = 1_000_000;
        let node = node("ready", now - ADMIN_HEARTBEAT_GRACE_MS - 1);
        assert_eq!(
            reason(&placement("ready"), Some(&node), now),
            Some("node_unreachable".to_owned())
        );
    }

    #[test]
    fn transient_node_usage_does_not_make_a_placement_unplaceable() {
        let now = 1_000_000;
        let mut busy = node("ready", now);
        busy.open_runtimes = busy.capacity_runtimes;
        busy.active_streams = busy.capacity_streams;
        assert_eq!(reason(&placement("ready"), Some(&busy), now), None);
        assert_eq!(busy.open_runtimes, busy.capacity_runtimes);
        assert_eq!(busy.active_streams, busy.capacity_streams);
    }
}
