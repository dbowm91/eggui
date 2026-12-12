//! Screenshot and download delivery: bytes → attachment → Library asset.
//!
//! The same sink the document tools use. A screenshot is an image attachment;
//! a download is classified by the attachment store's normal rules, which
//! refuse HTML, XHTML and SVG outright — a downloaded page never becomes an
//! inline-executable asset.

use crate::library::capture_generated_asset_with_row_reserved;
use crate::{AppState, AttachmentFailure, StoredKind};

/// A stored browser file. Ids are opaque and no host path is returned.
#[derive(Debug, Clone)]
pub(crate) struct DeliveredFile {
    pub(crate) attachment_id: String,
    pub(crate) library_asset_id: String,
    pub(crate) name: String,
    pub(crate) media_type: String,
    pub(crate) bytes: usize,
}

/// `code` is the tool-result refusal; the message stays one bounded sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DeliveryError {
    pub(crate) code: &'static str,
    pub(crate) message: &'static str,
}

impl DeliveryError {
    const fn storage() -> Self {
        Self {
            code: "attachment_storage_error",
            message: "The file could not be stored as an attachment.",
        }
    }

    const fn too_large() -> Self {
        Self {
            code: "attachment_too_large",
            message: "The file is larger than the attachment limit.",
        }
    }

    fn quota(refusal: crate::quotas::StorageQuotaRefusal) -> Self {
        Self {
            code: refusal.code(),
            message: refusal.message(),
        }
    }
}

impl From<AttachmentFailure> for DeliveryError {
    fn from(failure: AttachmentFailure) -> Self {
        match failure {
            AttachmentFailure::TooLarge => Self::too_large(),
            AttachmentFailure::Quota(message) => {
                // The quota message is server-authored and bounded by the
                // attachment store; it is safe to surface verbatim.
                tracing::warn!(%message, "browser delivery refused: attachment quota");
                Self {
                    code: "attachment_storage_full",
                    message: "Attachment storage is full. Remove unused files in Settings → Storage.",
                }
            }
            AttachmentFailure::Unsupported(_) => Self {
                code: "attachment_unsupported",
                message: "That file type is not accepted as an attachment.",
            },
            AttachmentFailure::Corrupt(_) => Self {
                code: "attachment_invalid",
                message: "The file is incomplete or damaged and was not stored.",
            },
            AttachmentFailure::Empty => Self {
                code: "attachment_empty",
                message: "The browser produced no bytes.",
            },
            AttachmentFailure::Storage => Self::storage(),
            // H014: the object store refused or could not be reached.
            AttachmentFailure::Backend(code) => Self {
                code,
                message: "The attachment store is not available.",
            },
        }
    }
}

/// Stores one browser-produced file and captures it to the Library.
pub(crate) async fn deliver_file(
    state: &AppState,
    run_id: &str,
    conversation_id: &str,
    name: String,
    kind: StoredKind,
    title: &str,
    bytes: &[u8],
) -> Result<DeliveredFile, DeliveryError> {
    let _storage_guard =
        crate::quotas::reserve_storage(state, (bytes.len() as u64).saturating_add(16 * 1024))
            .await
            .map_err(DeliveryError::quota)?;
    let record = state
        .attachments
        .persist(name, kind, bytes)
        .await
        .map_err(DeliveryError::from)?;
    let attachment_id = record.id.clone();
    if state
        .store
        .register_attachment(
            attachment_id.clone(),
            record.name.clone(),
            record.media_type.clone(),
            record.bytes,
            record.sha256.clone(),
            kind.as_str().to_owned(),
        )
        .await
        .is_err()
    {
        let _ = state.attachments.delete(&attachment_id).await;
        return Err(DeliveryError::storage());
    }
    let library_kind = eggui_store::library_kind_for(&record.media_type, &record.name);
    let asset = match capture_generated_asset_with_row_reserved(
        state,
        run_id,
        conversation_id,
        &attachment_id,
        title,
        library_kind,
    )
    .await
    {
        Ok(asset) => asset,
        Err(()) => {
            let _ = state
                .store
                .unregister_attachment(attachment_id.clone())
                .await;
            let _ = state.attachments.delete(&attachment_id).await;
            return Err(DeliveryError::storage());
        }
    };
    Ok(DeliveredFile {
        attachment_id,
        library_asset_id: asset.id,
        name: record.name,
        media_type: record.media_type,
        bytes: record.bytes,
    })
}

/// A download arrives as an opaque byte stream; the store classifies it and
/// refuses active content, so the declared type is only a hint.
pub(crate) async fn deliver_download(
    state: &AppState,
    run_id: &str,
    conversation_id: &str,
    file_name: String,
    bytes: &[u8],
) -> Result<DeliveredFile, DeliveryError> {
    if bytes.is_empty() {
        return Err(DeliveryError {
            code: "browser_download_failed",
            message: "The download produced no bytes.",
        });
    }
    let declared = mime_guess::from_path(&file_name)
        .first_raw()
        .unwrap_or("application/octet-stream")
        .to_owned();
    let _storage_guard =
        crate::quotas::reserve_storage(state, (bytes.len() as u64).saturating_add(16 * 1024))
            .await
            .map_err(DeliveryError::quota)?;
    let record = state
        .attachments
        .put(file_name, declared, bytes)
        .await
        .map_err(DeliveryError::from)?;
    let attachment_id = record.id.clone();
    if state
        .store
        .register_attachment(
            attachment_id.clone(),
            record.name.clone(),
            record.media_type.clone(),
            record.bytes,
            record.sha256.clone(),
            record.kind().as_str().to_owned(),
        )
        .await
        .is_err()
    {
        let _ = state.attachments.delete(&attachment_id).await;
        return Err(DeliveryError::storage());
    }
    let library_kind = eggui_store::library_kind_for(&record.media_type, &record.name);
    let asset = match capture_generated_asset_with_row_reserved(
        state,
        run_id,
        conversation_id,
        &attachment_id,
        &record.name,
        library_kind,
    )
    .await
    {
        Ok(asset) => asset,
        Err(()) => {
            let _ = state
                .store
                .unregister_attachment(attachment_id.clone())
                .await;
            let _ = state.attachments.delete(&attachment_id).await;
            return Err(DeliveryError::storage());
        }
    };
    Ok(DeliveredFile {
        attachment_id,
        library_asset_id: asset.id,
        name: record.name,
        media_type: record.media_type,
        bytes: record.bytes,
    })
}
