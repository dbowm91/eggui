//! HTTP routes for the coding runtime. Every response is metadata only: no
//! host path, no secret and no helper stderr ever leaves the server.

use axum::{
    Json,
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

use crate::{AppState, api_error};

use super::artifacts::PreviewDenied;
use super::runtime_manager::{RuntimeError, RuntimeStatus};

fn runtime_error(error: RuntimeError) -> Response {
    let status = match error {
        RuntimeError::Busy | RuntimeError::NotInstalled => StatusCode::CONFLICT,
        RuntimeError::Unsupported
        | RuntimeError::ManifestInvalid(_)
        | RuntimeError::DigestMismatch(_) => StatusCode::UNPROCESSABLE_ENTITY,
        RuntimeError::UnknownVersion(_) => StatusCode::NOT_FOUND,
        RuntimeError::InstallFailed(_) | RuntimeError::StartFailed(_) => {
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    api_error(status, error.code(), &error.message())
}

/// `GET /api/v1/coding/runtime`
pub async fn coding_runtime_status(State(state): State<AppState>) -> Response {
    let mut status: RuntimeStatus = state.coding.status().await;
    if status.setup_state != "unsupported"
        && let Some(report) = state.coding.probe_summary().await
    {
        status.image_store_ok = report.image_store_ok;
        if !report.errors.is_empty() {
            status.issues = report.errors;
        }
    }
    // Coding M003 adds the coding image identity additively, so the runtime
    // card can show the digest without a second request. It is never a path.
    let image = state.coding_delegate.image();
    let mut payload = serde_json::to_value(status).unwrap_or_else(|_| serde_json::json!({}));
    if let Some(object) = payload.as_object_mut() {
        object.insert(
            "coding_image".into(),
            serde_json::json!({
                "reference": image.reference,
                "digest": image.digest,
                "size_bytes": image.size_bytes,
                "pinned": image.is_pinned(),
            }),
        );
    }
    Json(payload).into_response()
}

/// `POST /api/v1/coding/runtime/setup`
pub async fn coding_runtime_setup(State(state): State<AppState>) -> Response {
    match state.coding.begin_setup().await {
        Ok(status) => Json(status).into_response(),
        Err(error) => runtime_error(error),
    }
}

#[derive(Deserialize)]
pub struct RollbackRequest {
    pub version: String,
}

/// `POST /api/v1/coding/runtime/rollback`
pub async fn coding_runtime_rollback(
    State(state): State<AppState>,
    Json(input): Json<RollbackRequest>,
) -> Response {
    let version = input.version.trim();
    if version.is_empty() {
        return api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "runtime_manifest_invalid",
            "Provide the version to roll back to.",
        );
    }
    match state.coding.rollback(version).await {
        Ok(status) => Json(status).into_response(),
        Err(error) => runtime_error(error),
    }
}

/// `GET /api/v1/coding/runtime/versions`
pub async fn coding_runtime_versions(State(state): State<AppState>) -> Response {
    let status = state.coding.status().await;
    Json(serde_json::json!({
        "current": status.current,
        "versions": status.versions,
        "setup_state": status.setup_state,
        "active_helpers": status.active_helpers,
    }))
    .into_response()
}

fn artifact_not_found() -> Response {
    api_error(
        StatusCode::NOT_FOUND,
        "coding_artifact_not_found",
        "That coding artifact was not found.",
    )
}

fn artifact_source_unavailable() -> Response {
    api_error(
        StatusCode::CONFLICT,
        "coding_artifact_source_unavailable",
        "The workspace source for this artifact is unavailable. Download still works.",
    )
}

/// `POST /api/v1/coding/artifacts/{id}/preview`
///
/// Mints one-hour, per-artifact preview grant. The returned `url` is relative
/// to the sandbox origin, also returned as `origin`; the browser must build the
/// absolute iframe URL from the two. The token is opaque, single-artifact and
/// never shares the app origin.
pub async fn create_coding_artifact_preview(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let artifact = match state.store.get_coding_artifact(id).await {
        Ok(Some(artifact)) => artifact,
        Ok(None) => return artifact_not_found(),
        Err(_) => return crate::store_error(),
    };
    if artifact.deleted_at_ms.is_some() {
        return artifact_not_found();
    }
    if artifact.kind != super::ArtifactKind::Html.as_str() {
        return api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "coding_artifact_not_previewable",
            "Only an HTML artifact can be previewed. Download this file instead.",
        );
    }
    let Some(workspace_id) = artifact.workspace_id.clone() else {
        return artifact_source_unavailable();
    };
    let workspace = match state.store.get_coding_workspace(workspace_id).await {
        Ok(Some(workspace)) if workspace.deleted_at_ms.is_none() => workspace,
        Ok(_) => return artifact_source_unavailable(),
        Err(_) => return crate::store_error(),
    };
    let root =
        super::WorkspaceLayout::new(state.coding_workspaces.workspaces_dir(), &workspace.id).root();
    if !root.is_dir() {
        return artifact_source_unavailable();
    }
    match state.previews.create_grant(
        &artifact.id,
        &workspace.id,
        artifact.library_asset_id.as_deref(),
        artifact.attachment_id.as_deref(),
        &artifact.relative_path,
        &root,
    ) {
        Ok(view) => Json(json!({
            "url": view.url,
            "origin": state.previews.origin(),
            "expires_at_ms": view.expires_at_ms,
        }))
        .into_response(),
        Err(PreviewDenied::NotPreviewable) => api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "coding_artifact_not_previewable",
            "Only an HTML artifact can be previewed. Download this file instead.",
        ),
        Err(PreviewDenied::InvalidPath) => artifact_not_found(),
        Err(PreviewDenied::SourceUnavailable) => artifact_source_unavailable(),
    }
}

/// `DELETE /api/v1/coding/artifacts/{id}`
///
/// Remove a card from the chat. The row is soft-deleted so a retry capture is
/// still possible; the attachment and the Library asset are untouched.
pub async fn remove_coding_artifact(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.store.soft_delete_coding_artifact(id).await {
        Ok(Some(artifact)) => {
            state.previews.revoke_artifact(&artifact.id);
            // Drop the visible card from the message so a reload does not
            // render it again. The row and the Library asset remain.
            if let Some(conversation_id) = artifact.conversation_id.clone() {
                let _ = state
                    .store
                    .remove_coding_artifact_part(conversation_id, artifact.id.clone())
                    .await;
            }
            Json(json!({ "removed": true })).into_response()
        }
        Ok(None) => artifact_not_found(),
        Err(_) => crate::store_error(),
    }
}
