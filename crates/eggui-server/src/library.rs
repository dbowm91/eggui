//! Library M001: the asset API, the Library page's maintenance loop and the
//! reference-safe trash/purge contract.
//!
//! Bytes never leave the AttachmentStore. A Library row is an attachment
//! reference: live or trashed, it keeps the object alive until a purge proves
//! that no message still references it. All routes are local and same-origin;
//! no Library route serves active content inline.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path as AxumPath, Query},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_store::{
    LIBRARY_KINDS, LIBRARY_TRASH_RETENTION_MS, LibraryAssetFilter, NewLibraryAsset,
    PurgeLibraryOutcome, PurgedLibraryBatch,
};
use serde::Deserialize;
use serde_json::json;

use crate::{AppState, api_error, now_ms, store_error};

/// The maintenance tick is deliberately coarse: trash retention is 30 days and
/// the repair backfill is cheap when everything is already captured.
pub(crate) const MAINTENANCE_TICK: Duration = Duration::from_secs(6 * 60 * 60);
/// H009: how often the loop asks the due index. One indexed read is cheap enough
/// to run far more often than the six-hour purge it schedules.
const POLL: Duration = Duration::from_secs(60);

const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 100;
const MAX_OFFSET: usize = 1_000_000;

#[derive(Deserialize, Default)]
pub(crate) struct LibraryQuery {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    origin: Option<String>,
    #[serde(default)]
    favorite: Option<bool>,
    #[serde(default)]
    trashed: Option<bool>,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    offset: Option<usize>,
}

fn invalid_filter(message: &str) -> Response {
    api_error(StatusCode::BAD_REQUEST, "invalid_library_filter", message)
}

fn asset_not_found() -> Response {
    api_error(
        StatusCode::NOT_FOUND,
        "library_asset_not_found",
        "That Library file was not found.",
    )
}

pub(crate) async fn list_assets(state: AppState, Query(query): Query<LibraryQuery>) -> Response {
    let kind = query.kind.as_deref().filter(|value| !value.is_empty());
    if let Some(kind) = kind
        && !LIBRARY_KINDS.contains(&kind)
    {
        return invalid_filter("Choose a known Library file type.");
    }
    let origin = query.origin.as_deref().filter(|value| !value.is_empty());
    if let Some(origin) = origin
        && !matches!(origin, "uploaded" | "generated")
    {
        return invalid_filter("Choose uploaded or generated.");
    }
    let filter = LibraryAssetFilter {
        query: query.query,
        kind: kind.map(str::to_owned),
        origin: origin.map(str::to_owned),
        favorite: query.favorite.unwrap_or(false),
        trashed: query.trashed.unwrap_or(false),
        limit: query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT),
        offset: query.offset.unwrap_or(0).min(MAX_OFFSET),
    };
    match state.store.list_library_assets(filter).await {
        Ok(assets) => Json(assets).into_response(),
        Err(_) => store_error(),
    }
}

#[derive(Deserialize)]
pub(crate) struct SaveAssetRequest {
    attachment_id: String,
}

/// Save an existing attachment to Library. Idempotent: the second call returns
/// the stored row with 200. The client never chooses the origin.
pub(crate) async fn save_asset(state: AppState, Json(input): Json<SaveAssetRequest>) -> Response {
    let attachment_id = input.attachment_id.trim().to_owned();
    if attachment_id.is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_attachment_id",
            "Choose a file to save.",
        );
    }
    let meta = match state.store.attachment_meta(attachment_id.clone()).await {
        Ok(Some(meta)) => meta,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                "attachment_not_found",
                "That attachment was not found.",
            );
        }
        Err(_) => return store_error(),
    };
    // The bytes are already stored; verify them without copying. A missing or
    // corrupt object is reported instead of saving a row that cannot download.
    if state.attachments.get(&attachment_id).await.is_err() {
        return api_error(
            StatusCode::CONFLICT,
            "attachment_unavailable",
            "That file's stored bytes are unavailable. Upload it again.",
        );
    }
    if let Ok(Some(asset)) = state
        .store
        .library_asset_for_attachment(attachment_id.clone())
        .await
    {
        return (StatusCode::OK, Json(asset)).into_response();
    }
    let generated = match state
        .store
        .generated_library_source(attachment_id.clone())
        .await
    {
        Ok(source) => source,
        Err(_) => return store_error(),
    };
    let input = match generated {
        Some(source) => NewLibraryAsset {
            attachment_id: attachment_id.clone(),
            origin: "generated".into(),
            kind: Some("pdf".into()),
            title: source.title,
            source_conversation_id: source.conversation_id,
            source_message_id: None,
            source_run_id: Some(source.run_id),
        },
        None => NewLibraryAsset {
            attachment_id: attachment_id.clone(),
            origin: "uploaded".into(),
            kind: None,
            title: Some(meta.name.clone()),
            source_conversation_id: None,
            source_message_id: None,
            source_run_id: None,
        },
    };
    let _storage_guard = match crate::quotas::reserve_storage(&state, 16 * 1024).await {
        Ok(guard) => guard,
        Err(refusal) => return refusal.response(),
    };
    match state.store.register_library_asset(input).await {
        Ok((asset, created)) => {
            let status = if created {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            (status, Json(asset)).into_response()
        }
        Err(_) => store_error(),
    }
}

pub(crate) async fn get_asset(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.store.get_library_asset(id).await {
        Ok(Some(asset)) => Json(asset).into_response(),
        Ok(None) => asset_not_found(),
        Err(_) => store_error(),
    }
}

#[derive(Deserialize)]
pub(crate) struct PatchAssetRequest {
    #[serde(default)]
    favorite: Option<bool>,
}

pub(crate) async fn patch_asset(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<PatchAssetRequest>,
) -> Response {
    let Some(favorite) = input.favorite else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_library_patch",
            "Only the favorite flag can be changed.",
        );
    };
    match state.store.set_library_favorite(id, favorite).await {
        Ok(Some(asset)) => Json(asset).into_response(),
        Ok(None) => asset_not_found(),
        Err(_) => store_error(),
    }
}

/// Soft delete. Repeating it on an already-trashed asset returns the row.
pub(crate) async fn trash_asset(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.store.trash_library_asset(id).await {
        Ok(Some(asset)) => Json(asset).into_response(),
        Ok(None) => asset_not_found(),
        Err(_) => store_error(),
    }
}

pub(crate) async fn restore_asset(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.store.restore_library_asset(id).await {
        Ok(Some(asset)) => Json(asset).into_response(),
        Ok(None) => asset_not_found(),
        Err(_) => store_error(),
    }
}

/// Delete forever. Only a trashed asset can be purged; message-referenced
/// bytes are kept and only the Library row disappears.
pub(crate) async fn purge_asset(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    let data_dir = state
        .store
        .path()
        .parent()
        .unwrap_or(std::path::Path::new("."));
    let _barrier = match crate::local_ops::lock_attachments_async(data_dir, false).await {
        Ok(lock) => lock,
        Err(_) => return store_error(),
    };
    match state.store.purge_library_asset(id.clone()).await {
        Ok(Some(PurgeLibraryOutcome::Purged(purged))) => {
            // A purge unlinks and may delete the attachment; any preview grant
            // that pointed at these bytes must 404 on the next request.
            state.previews.revoke_library_asset(&id);
            if let Some(attachment_id) = &purged.attachment_id {
                state
                    .previews
                    .revoke_attachments(std::slice::from_ref(attachment_id));
            }
            // H020: the purge outcome carries the attachment metadata
            // captured inside the transaction, so the bucket object and its
            // catalogue row are removed by SHA rather than looked up after
            // the content row is already gone.
            if let Some(meta) = &purged.attachment_meta
                && let Err(error) = state.attachments.delete_meta(meta).await
            {
                return error.into_response();
            }
            Json(json!({
                "purged": true,
                "freed_bytes": purged.freed_bytes,
            }))
            .into_response()
        }
        Ok(Some(PurgeLibraryOutcome::NotTrashed)) => api_error(
            StatusCode::CONFLICT,
            "asset_not_trashed",
            "Move this file to trash before deleting it forever.",
        ),
        Ok(None) => asset_not_found(),
        Err(_) => store_error(),
    }
}

pub(crate) async fn empty_trash(state: AppState) -> Response {
    let data_dir = state
        .store
        .path()
        .parent()
        .unwrap_or(std::path::Path::new("."));
    let _barrier = match crate::local_ops::lock_attachments_async(data_dir, false).await {
        Ok(lock) => lock,
        Err(_) => return store_error(),
    };
    match state.store.empty_library_trash().await {
        Ok(batch) => {
            // An empty-trash batch reports attachment ids, not Library asset
            // ids, so drop every grant; a preview is cheap to re-mint.
            state.previews.revoke_all();
            match delete_blobs(&state, &batch).await {
                Ok(()) => Json(json!({
                    "purged": batch.purged,
                    "freed_bytes": batch.freed_bytes,
                }))
                .into_response(),
                Err(error) => error.into_response(),
            }
        }
        Err(_) => store_error(),
    }
}

pub(crate) async fn storage(state: AppState) -> Response {
    match state.store.library_storage_summary().await {
        Ok(summary) => Json(summary).into_response(),
        Err(_) => store_error(),
    }
}

async fn delete_blobs(
    state: &AppState,
    batch: &PurgedLibraryBatch,
) -> Result<(), crate::AttachmentDeleteError> {
    let mut failure = None;
    for meta in &batch.attachment_metas {
        // H020: delete by the metadata captured in the purge transaction.
        // The database reference is already gone; a failed object delete
        // keeps the catalogue row for doctor/GC retry and is reported.
        if let Err(error) = state.attachments.delete_meta(meta).await {
            tracing::warn!(
                attachment_id = %meta.id,
                sha256 = %meta.sha256,
                "A purged Library attachment object could not be deleted."
            );
            if failure.is_none() {
                failure = Some(error);
            }
        }
    }
    match failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Best-effort capture of a generated research report export. Kept here so
/// the completion path and its test exercise the same code.
pub(crate) async fn capture_generated_asset(
    state: &AppState,
    run_id: &str,
    conversation_id: &str,
    attachment_id: &str,
    title: &str,
    kind: &str,
) {
    if capture_generated_asset_with_row(state, run_id, conversation_id, attachment_id, title, kind)
        .await
        .is_err()
    {
        tracing::warn!(%run_id, "research report Library capture failed");
    }
}

/// The returning variant Coding M004 uses: a captured artifact needs the
/// Library row id for its card and its `coding_artifacts` reference. The
/// existing best-effort wrapper keeps the research path unchanged.
pub(crate) async fn capture_generated_asset_with_row(
    state: &AppState,
    run_id: &str,
    conversation_id: &str,
    attachment_id: &str,
    title: &str,
    kind: &str,
) -> Result<eggui_store::LibraryAsset, ()> {
    let storage_lock = crate::quotas::lock_storage(state).await;
    match state
        .store
        .library_asset_for_attachment(attachment_id.to_owned())
        .await
    {
        Ok(Some(asset)) => return Ok(asset),
        Ok(None) => {}
        Err(_) => return Err(()),
    }
    let _storage_guard = crate::quotas::reserve_storage_locked(state, storage_lock, 16 * 1024, 0)
        .await
        .map_err(|_| ())?;
    capture_generated_asset_with_row_reserved(
        state,
        run_id,
        conversation_id,
        attachment_id,
        title,
        kind,
    )
    .await
}

/// Register a generated Library row when the caller already holds the
/// account storage reservation for the enclosing attachment delivery.
pub(crate) async fn capture_generated_asset_with_row_reserved(
    state: &AppState,
    run_id: &str,
    conversation_id: &str,
    attachment_id: &str,
    title: &str,
    kind: &str,
) -> Result<eggui_store::LibraryAsset, ()> {
    state
        .store
        .register_library_asset(NewLibraryAsset {
            attachment_id: attachment_id.to_owned(),
            origin: "generated".into(),
            kind: Some(kind.to_owned()),
            title: Some(title.to_owned()),
            source_conversation_id: Some(conversation_id.to_owned()),
            source_message_id: None,
            source_run_id: Some(run_id.to_owned()),
        })
        .await
        .map(|(asset, _)| asset)
        .map_err(|_| ())
}

/// Startup: repair message-referenced assets (never scans every run event) and
/// drop trashed assets whose 30-day retention already elapsed. Both are
/// idempotent, so a repeated start is a no-op.
pub(crate) async fn startup(state: &AppState) {
    // H002: every account repairs its own library.
    for account in state
        .account_states_timed(eggui_core::metrics::ScheduleLoop::Library)
        .await
    {
        if let Ok(inserted) = account.store.ensure_library_message_backfill().await
            && inserted > 0
        {
            tracing::info!(
                account_id = %account.account_id,
                inserted,
                "Library message backfill repaired assets"
            );
        }
        purge_expired(&account).await;
    }
}

async fn purge_expired(state: &AppState) {
    // The maintenance purge removes blobs, so it takes the same attachment
    // barrier as uploads, deletes and Local Ops backup. A busy barrier skips
    // this tick; the next six-hour tick retries.
    let data_dir = state
        .store
        .path()
        .parent()
        .unwrap_or(std::path::Path::new("."));
    let Ok(_barrier) = crate::local_ops::lock_attachments_async(data_dir, false).await else {
        return;
    };
    let cutoff = now_ms() - LIBRARY_TRASH_RETENTION_MS;
    if let Ok(batch) = state.store.purge_expired_library_assets(cutoff).await {
        if batch.purged > 0 {
            tracing::info!(
                purged = batch.purged,
                freed_bytes = batch.freed_bytes,
                "Library trash retention purged expired assets"
            );
        }
        if delete_blobs(state, &batch).await.is_err() {
            tracing::warn!(
                "A Library retention attachment object could not be deleted; its catalogue row is kept for retry."
            );
        }
    }
}

/// H013: one account's Library maintenance for one claim.
///
/// The worker fleet claims the account's library item and calls this: the
/// trash retention purge and the message backfill repair, which are the two
/// things the in-process loop does for one account.
pub(crate) async fn run_account_maintenance(state: &AppState) {
    purge_expired(state).await;
    if let Ok(inserted) = state.store.ensure_library_message_backfill().await
        && inserted > 0
    {
        tracing::info!(
            account_id = %state.account_id,
            inserted,
            "Library maintenance repaired assets"
        );
    }
}

pub(crate) fn spawn(state: AppState) {
    tokio::spawn(async move {
        loop {
            // H009: the index decides which accounts are due, so the purge stays
            // six-hourly per account without opening every account every six
            // hours.
            tokio::time::sleep(POLL).await;
            let next = now_ms() + MAINTENANCE_TICK.as_millis() as i64;
            for visit in state.due_visits(crate::due_work::KIND_LIBRARY).await {
                let account = visit.state.clone();
                run_account_maintenance(&account).await;
                visit.finish(next).await;
            }
        }
    });
}

/// Shared by the import handler: a bundle carries messages and events, so the
/// full two-statement backfill recreates sent files and research PDFs.
pub(crate) async fn after_import(state: &AppState) -> Result<u64, String> {
    state
        .store
        .ensure_library_backfill()
        .await
        .map_err(|_| "Library assets could not be rebuilt after import.".to_owned())
}
