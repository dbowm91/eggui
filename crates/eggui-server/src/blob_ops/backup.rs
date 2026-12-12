//! Byte-less backup summaries and restore-side object verification.

use eggui_control::ControlStore;

use crate::blob::{BlobError, BlobStore, object_key};

use super::account_backend;

/// Attachment facts written into a backup manifest instead of object bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupAttachmentSummary {
    pub backend: String,
    pub object_count: i64,
    pub total_bytes: i64,
}

/// Restore verification findings for one account.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RestoreVerificationReport {
    pub verified: usize,
    pub missing: Vec<String>,
    pub mismatched: Vec<String>,
    pub unreachable: Vec<String>,
}

/// Summarize an account's registered objects without reading their bytes.
pub async fn backup_attachment_summary(
    control: &ControlStore,
    account_id: &str,
) -> Result<BackupAttachmentSummary, String> {
    let backend = account_backend(control, account_id)
        .await
        .map_err(|error| error.to_string())?;
    let object_count = control
        .attachment_object_count(account_id)
        .await
        .map_err(|error| error.to_string())?;
    let total_bytes = control
        .attachment_object_bytes(account_id)
        .await
        .map_err(|error| error.to_string())?;
    Ok(BackupAttachmentSummary {
        backend,
        object_count,
        total_bytes,
    })
}

/// Whether the backup should include local attachment bytes for this mode.
/// S3-backed backups carry the summary and hashes only.
pub fn backup_carries_attachment_bytes(backend: &str) -> bool {
    backend != "s3"
}

/// Verify that the restore target contains each object recorded for the account.
pub async fn verify_restore(
    store: &dyn BlobStore,
    control: &ControlStore,
    account_id: &str,
) -> Result<RestoreVerificationReport, String> {
    let objects = control
        .list_attachment_objects(account_id)
        .await
        .map_err(|error| error.to_string())?;
    let mut report = RestoreVerificationReport::default();
    for object in objects {
        let key = object_key(account_id, &object.sha256);
        match store.get_verified(&key).await {
            Ok(bytes) if bytes.len() as i64 == object.bytes => report.verified += 1,
            Ok(_) => report.mismatched.push(object.sha256),
            Err(BlobError::NotFound(_)) => report.missing.push(object.sha256),
            Err(BlobError::HashMismatch { .. }) => report.mismatched.push(object.sha256),
            Err(error) => report
                .unreachable
                .push(format!("{}: {error}", object.sha256)),
        }
    }
    Ok(report)
}
