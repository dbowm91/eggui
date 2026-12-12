//! H013: the administrator's view of the durable work queue.
//!
//! The queue is the control plane's record of what the background workers
//! have to do. An administrator needs to see its depth, the items that
//! failed, and to retry or cancel one of them. The view reads the control
//! plane and never opens an account database, so listing a thousand items
//! costs one query and no content.

use axum::{
    Json,
    extract::{Path as AxumPath, Query},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_control::{WorkItem, WorkItemFilter, WorkItemState};
use serde::{Deserialize, Serialize};

use crate::{AppState, api_error, worker_fleet};

/// How many rows one list call may return.
const MAX_LIST_ROWS: i64 = 500;

/// The filters the list route accepts.
#[derive(Debug, Default, Deserialize)]
pub struct WorkItemQuery {
    pub node_id: Option<String>,
    pub kind: Option<String>,
    pub account_id: Option<String>,
    pub state: Option<String>,
    pub limit: Option<i64>,
}

/// One work item as the administrator sees it.
#[derive(Debug, Clone, Serialize)]
pub struct WorkItemView {
    pub id: String,
    pub kind: String,
    pub account_id: String,
    pub node_id: String,
    pub due_at_ms: i64,
    pub state: String,
    pub attempts: i64,
    pub lease_owner: Option<String>,
    pub lease_until_ms: Option<i64>,
    pub last_error: Option<String>,
    pub updated_at_ms: i64,
}

impl From<&WorkItem> for WorkItemView {
    fn from(item: &WorkItem) -> Self {
        Self {
            id: item.id.clone(),
            kind: item.kind.clone(),
            account_id: item.account_id.clone(),
            node_id: item.node_id.clone(),
            due_at_ms: item.due_at_ms,
            state: item.state.as_str().to_owned(),
            attempts: item.attempts,
            lease_owner: item.lease_owner.clone(),
            lease_until_ms: item.lease_until_ms,
            last_error: item.last_error.clone(),
            updated_at_ms: item.updated_at_ms,
        }
    }
}

/// One kind's queue depth.
#[derive(Debug, Clone, Serialize)]
pub struct QueueDepthView {
    pub kind: String,
    pub queued: i64,
    pub leased: i64,
    pub failed: i64,
    pub oldest_due_at_ms: Option<i64>,
}

/// List the queue, newest update first.
pub async fn list_work_items(state: AppState, Query(query): Query<WorkItemQuery>) -> Response {
    let filter = WorkItemFilter {
        node_id: query.node_id,
        kind: query.kind,
        account_id: query.account_id,
        state: query.state.as_deref().and_then(WorkItemState::parse),
        limit: Some(query.limit.unwrap_or(MAX_LIST_ROWS).clamp(1, MAX_LIST_ROWS)),
    };
    match worker_fleet::list_items(&state.auth.control, &filter).await {
        Ok(items) => {
            let views = items.iter().map(WorkItemView::from).collect::<Vec<_>>();
            Json(views).into_response()
        }
        Err(_) => api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "work_items_unavailable",
            "The work queue could not be read.",
        ),
    }
}

/// The queue's depth by kind.
pub async fn work_item_depth(state: AppState) -> Response {
    match worker_fleet::queue_depth(&state.auth.control).await {
        Ok(depths) => {
            let views = depths
                .into_iter()
                .map(|depth| QueueDepthView {
                    kind: depth.kind,
                    queued: depth.queued,
                    leased: depth.leased,
                    failed: depth.failed,
                    oldest_due_at_ms: depth.oldest_due_at_ms,
                })
                .collect::<Vec<_>>();
            Json(views).into_response()
        }
        Err(_) => api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "work_items_unavailable",
            "The work queue could not be read.",
        ),
    }
}

/// Put a failed item back on the queue.
pub async fn retry_work_item(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match worker_fleet::retry(&state.auth.control, &id).await {
        Ok(true) => Json(serde_json::json!({"id": id, "state": "queued"})).into_response(),
        Ok(false) => api_error(
            StatusCode::NOT_FOUND,
            "work_item_not_found",
            "No failed work item has this id.",
        ),
        Err(_) => api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "work_items_unavailable",
            "The work queue could not be written.",
        ),
    }
}

/// Cancel a queued item.
pub async fn cancel_work_item(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match worker_fleet::cancel(&state.auth.control, &id).await {
        Ok(true) => Json(serde_json::json!({"id": id, "state": "cancelled"})).into_response(),
        Ok(false) => api_error(
            StatusCode::NOT_FOUND,
            "work_item_not_found",
            "No queued work item has this id.",
        ),
        Err(_) => api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "work_items_unavailable",
            "The work queue could not be written.",
        ),
    }
}
