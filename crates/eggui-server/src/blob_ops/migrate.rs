//! Resumable migration from the shipped AttachmentStore layout.

use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use eggui_control::{AttachmentObject, ControlStore};
use serde::Deserialize;
use tokio::fs;

use super::backend_setting_key;
use crate::blob::{BlobStore, key_hash, object_key, sha256_hex};

#[derive(Debug, Deserialize)]
struct LegacyAttachmentRecord {
    id: String,
    bytes: usize,
    sha256: String,
}

/// One object that could not be copied or verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectMigrationFailure {
    /// The source hash, or the sidecar name if its metadata is invalid.
    pub sha256: String,
    /// Why the object failed.
    pub message: String,
}

/// The result of one account migration attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    pub account_id: String,
    pub previous_backend: String,
    pub target_backend: String,
    pub copied: usize,
    pub skipped: usize,
    pub failed: usize,
    pub failures: Vec<ObjectMigrationFailure>,
    /// True only when the account backend setting was switched after all
    /// discovered objects were copied and verified.
    pub backend_switched: bool,
}

/// Copy and verify an account's legacy attachment files into the target store.
///
/// The source is the existing per-account attachments directory containing
/// UUID-named object files and their JSON metadata sidecars. The source remains
/// intact; deletion belongs to a later verified sweep.
pub async fn migrate_account(
    control: &ControlStore,
    account_id: &str,
    source_directory: &Path,
    target: &dyn BlobStore,
    target_backend: &str,
) -> Result<MigrationReport, String> {
    if !matches!(target_backend, "local" | "s3") {
        return Err(format!("unsupported attachment backend {target_backend:?}"));
    }
    let setting_key = backend_setting_key(account_id);
    let previous_backend = control
        .server_setting(&setting_key)
        .await
        .map_err(|error| error.to_string())?
        .unwrap_or_else(|| "local".to_owned());
    let records = read_legacy_records(source_directory).await?;
    if records.is_empty() {
        return Err(format!(
            "no legacy attachment records were found in {}; the account stays on {previous_backend}",
            source_directory.display()
        ));
    }
    let mut report = MigrationReport {
        account_id: account_id.to_owned(),
        previous_backend,
        target_backend: target_backend.to_owned(),
        copied: 0,
        skipped: 0,
        failed: 0,
        failures: Vec::new(),
        backend_switched: false,
    };

    for (record, source_bytes) in records {
        let hash = record.sha256.clone();
        let source_bytes = match source_bytes {
            Ok(bytes) => bytes,
            Err(message) => {
                push_failure(&mut report, hash, message);
                continue;
            }
        };
        if record.bytes != source_bytes.len() {
            push_failure(
                &mut report,
                hash,
                format!(
                    "metadata says {} bytes but source has {}",
                    record.bytes,
                    source_bytes.len()
                ),
            );
            continue;
        }
        let actual = sha256_hex(&source_bytes);
        if actual != record.sha256 {
            push_failure(
                &mut report,
                record.sha256,
                format!("source hash mismatch; bytes hash to {actual}"),
            );
            continue;
        }
        let key = object_key(account_id, &record.sha256);
        if key_hash(&key) != Some(record.sha256.as_str()) {
            push_failure(
                &mut report,
                record.sha256,
                "invalid SHA-256 object key".to_owned(),
            );
            continue;
        }

        let existing = match control.attachment_object(account_id, &record.sha256).await {
            Ok(object) => object,
            Err(error) => {
                push_failure(&mut report, record.sha256, error.to_string());
                continue;
            }
        };
        let source_byte_count = i64::try_from(source_bytes.len()).ok();
        if existing.as_ref().is_some_and(|object| {
            object.sha256 == record.sha256
                && object.backend == target_backend
                && Some(object.bytes) == source_byte_count
        }) && matches!(target.get_verified(&key).await, Ok(bytes) if bytes == source_bytes)
        {
            report.skipped += 1;
            continue;
        }

        if let Err(error) = target.put(&key, &source_bytes, &record.sha256).await {
            push_failure(
                &mut report,
                record.sha256,
                format!("target put failed: {error}"),
            );
            continue;
        }
        match target.get_verified(&key).await {
            Ok(bytes) if bytes == source_bytes => {}
            Ok(_) => {
                push_failure(
                    &mut report,
                    record.sha256,
                    "target verification returned different bytes".to_owned(),
                );
                continue;
            }
            Err(error) => {
                push_failure(
                    &mut report,
                    record.sha256,
                    format!("target verification failed: {error}"),
                );
                continue;
            }
        }
        let Ok(bytes) = i64::try_from(source_bytes.len()) else {
            push_failure(
                &mut report,
                record.sha256,
                "object length exceeds control-plane range".to_owned(),
            );
            continue;
        };
        let object = AttachmentObject {
            account_id: account_id.to_owned(),
            sha256: record.sha256.clone(),
            bytes,
            backend: target_backend.to_owned(),
            created_at_ms: now_ms(),
        };
        if let Err(error) = control.record_attachment_object(&object).await {
            push_failure(
                &mut report,
                record.sha256,
                format!("control-plane record failed: {error}"),
            );
            continue;
        }
        report.copied += 1;
    }

    report.failed = report.failures.len();
    if report.failed == 0 {
        control
            .set_server_setting(&setting_key, target_backend)
            .await
            .map_err(|error| error.to_string())?;
        report.backend_switched = report.previous_backend != target_backend;
    }
    Ok(report)
}

async fn read_legacy_records(
    directory: &Path,
) -> Result<Vec<(LegacyAttachmentRecord, Result<Vec<u8>, String>)>, String> {
    let mut entries = match fs::read_dir(directory).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!(
                "legacy attachment directory {} does not exist",
                directory.display()
            ));
        }
        Err(error) => return Err(format!("cannot scan attachment directory: {error}")),
    };
    let mut records = Vec::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|error| format!("cannot read attachment directory: {error}"))?
    {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(id) = name.strip_suffix(".json") else {
            continue;
        };
        if uuid::Uuid::parse_str(id).is_err() {
            continue;
        }
        let metadata = fs::symlink_metadata(&path)
            .await
            .map_err(|error| format!("cannot inspect attachment sidecar {name}: {error}"))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(format!("unsafe attachment sidecar {name}"));
        }
        let sidecar = fs::read(&path)
            .await
            .map_err(|error| format!("cannot read attachment sidecar {name}: {error}"))?;
        let record: LegacyAttachmentRecord = serde_json::from_slice(&sidecar)
            .map_err(|error| format!("invalid attachment sidecar {name}: {error}"))?;
        if record.id != id
            || record.sha256.len() != 64
            || !record
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(format!(
                "invalid object hash or id in attachment sidecar {name}"
            ));
        }
        let blob_path = directory.join(format!("{id}.blob"));
        let blob_metadata = match fs::symlink_metadata(&blob_path).await {
            Ok(metadata) => metadata,
            Err(error) => {
                records.push((
                    record,
                    Err(format!("cannot inspect attachment object: {error}")),
                ));
                continue;
            }
        };
        if blob_metadata.file_type().is_symlink() || !blob_metadata.is_file() {
            records.push((record, Err("unsafe attachment object path".to_owned())));
            continue;
        }
        let bytes = match fs::read(blob_path).await {
            Ok(bytes) => bytes,
            Err(error) => {
                records.push((
                    record,
                    Err(format!("cannot read attachment object: {error}")),
                ));
                continue;
            }
        };
        records.push((record, Ok(bytes)));
    }
    records.sort_by(|left, right| left.0.sha256.cmp(&right.0.sha256));
    Ok(records)
}

fn push_failure(report: &mut MigrationReport, sha256: String, message: String) {
    report
        .failures
        .push(ObjectMigrationFailure { sha256, message });
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or_default()
}
