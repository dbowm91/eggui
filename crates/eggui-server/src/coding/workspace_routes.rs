//! HTTP routes for Coding M002 workspaces.
//!
//! Every response is metadata only. A workspace is addressed by its opaque
//! `id`; `root_path` and `home_path` never leave the server, and a file call
//! takes a relative path that the supervisor re-validates.

use axum::{
    Json,
    extract::{Path as AxumPath, Query},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;

use crate::{AppState, api_error};

use super::supervisor::{MAX_DELETE_PATHS, WorkspaceError};

fn workspace_error(error: WorkspaceError) -> Response {
    let status = match &error {
        WorkspaceError::NotFound => StatusCode::NOT_FOUND,
        WorkspaceError::Busy
        | WorkspaceError::Exists
        | WorkspaceError::Limit
        | WorkspaceError::RuntimeNotReady => StatusCode::CONFLICT,
        WorkspaceError::QuotaExceeded => StatusCode::FORBIDDEN,
        WorkspaceError::InvalidTitle(_)
        | WorkspaceError::InvalidPath(_)
        | WorkspaceError::InvalidConversation => StatusCode::UNPROCESSABLE_ENTITY,
        WorkspaceError::Runtime(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    api_error(status, error.code(), &error.message())
}

#[derive(Deserialize)]
pub struct WorkspaceListQuery {
    #[serde(default)]
    include_deleted: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateWorkspaceRequest {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    conversation_id: Option<String>,
}

#[derive(Deserialize)]
pub struct WorkspaceFilesQuery {
    #[serde(default)]
    path: Option<String>,
}

#[derive(Deserialize)]
pub struct DeleteWorkspaceFilesRequest {
    #[serde(default)]
    paths: Vec<String>,
}

/// `GET /api/v1/coding/workspaces?include_deleted=`
pub async fn list_coding_workspaces(
    state: AppState,
    Query(query): Query<WorkspaceListQuery>,
) -> Response {
    let include_deleted = matches!(query.include_deleted.as_deref(), Some("true" | "1"));
    match state.coding_workspaces.list(include_deleted).await {
        Ok(workspaces) => Json(serde_json::json!({ "workspaces": workspaces })).into_response(),
        Err(error) => workspace_error(error),
    }
}

/// `POST /api/v1/coding/workspaces`
pub async fn create_coding_workspace(
    state: AppState,
    Json(input): Json<CreateWorkspaceRequest>,
) -> Response {
    let _storage_guard = match crate::quotas::reserve_storage(&state, 64 * 1024).await {
        Ok(guard) => guard,
        Err(refusal) => return refusal.response(),
    };
    if crate::quotas::refresh_coding_workspace_quota(&state)
        .await
        .is_err()
    {
        return crate::quotas::WorkspaceQuotaUnavailable.response();
    }
    match state
        .coding_workspaces
        .create(input.title.as_deref(), input.conversation_id.as_deref())
        .await
    {
        Ok(workspace) => (StatusCode::CREATED, Json(workspace)).into_response(),
        Err(error) => workspace_error(error),
    }
}

/// `GET /api/v1/coding/workspaces/{id}`
pub async fn get_coding_workspace(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.coding_workspaces.view(&id).await {
        Ok(workspace) => Json(workspace).into_response(),
        Err(error) => workspace_error(error),
    }
}

/// `POST /api/v1/coding/workspaces/{id}/start`
pub async fn start_coding_workspace(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.coding_workspaces.start(&id).await {
        Ok(workspace) => Json(workspace).into_response(),
        Err(error) => workspace_error(error),
    }
}

/// `POST /api/v1/coding/workspaces/{id}/stop`
pub async fn stop_coding_workspace(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.coding_workspaces.stop(&id).await {
        Ok(workspace) => Json(workspace).into_response(),
        Err(error) => workspace_error(error),
    }
}

/// `DELETE /api/v1/coding/workspaces/{id}`
pub async fn delete_coding_workspace(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.coding_workspaces.delete(&id).await {
        Ok(true) => {
            // Deleting a workspace removes its root, so every preview grant
            // bound to it is dead. Revoke immediately rather than waiting for
            // the next request to fail on a missing directory.
            state.previews.revoke_workspace(&id);
            Json(serde_json::json!({ "deleted": true })).into_response()
        }
        Ok(false) => workspace_error(WorkspaceError::NotFound),
        Err(error) => workspace_error(error),
    }
}

/// `POST /api/v1/coding/workspaces/{id}/measure`
pub async fn measure_coding_workspace(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.coding_workspaces.measure(&id).await {
        Ok(workspace) => Json(workspace).into_response(),
        Err(error) => workspace_error(error),
    }
}

/// `POST /api/v1/coding/workspaces/{id}/probe`
///
/// The response is the refreshed workspace DTO plus a `probe` object. The
/// manager reads the same workspace shape from every action, and the probe
/// result stays available without colliding with the workspace `bytes`.
pub async fn probe_coding_workspace(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    let result = match state.coding_workspaces.probe(&id).await {
        Ok(result) => result,
        Err(error) => return workspace_error(error),
    };
    let workspace = match state.coding_workspaces.view(&id).await {
        Ok(workspace) => workspace,
        Err(error) => return workspace_error(error),
    };
    let mut body = serde_json::to_value(workspace).unwrap_or_else(|_| serde_json::json!({}));
    if let Some(object) = body.as_object_mut() {
        object.insert(
            "probe".to_owned(),
            serde_json::to_value(result).unwrap_or(serde_json::Value::Null),
        );
    }
    Json(body).into_response()
}

/// `GET /api/v1/coding/workspaces/{id}/files?path=`
pub async fn list_coding_workspace_files(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<WorkspaceFilesQuery>,
) -> Response {
    let path = query.path.as_deref().unwrap_or("");
    match state.coding_workspaces.files(&id, path).await {
        Ok(listing) => Json(listing).into_response(),
        Err(error) => workspace_error(error),
    }
}

/// `DELETE /api/v1/coding/workspaces/{id}/files`
pub async fn delete_coding_workspace_files(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<DeleteWorkspaceFilesRequest>,
) -> Response {
    if input.paths.len() > MAX_DELETE_PATHS {
        return api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_workspace_path",
            &format!("Delete at most {MAX_DELETE_PATHS} paths at once."),
        );
    }
    match state
        .coding_workspaces
        .delete_files(&id, &input.paths)
        .await
    {
        Ok(report) => Json(report).into_response(),
        Err(error) => workspace_error(error),
    }
}

/// `GET /api/v1/coding/workspaces/storage`
pub async fn coding_workspace_storage(state: AppState) -> Response {
    match state.coding_workspaces.storage().await {
        Ok(summary) => Json(summary).into_response(),
        Err(error) => workspace_error(error),
    }
}
