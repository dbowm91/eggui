//! Attachment-object verification sweeps.

use std::{collections::HashMap, sync::Arc};

use eggui_control::{AttachmentObject, ControlStore};

use crate::blob::{BlobError, BlobStore, object_key};

use super::account_backend;

/// One object whose bytes fail the recorded digest or byte count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorMismatch {
    pub sha256: String,
    pub actual_sha256: Option<String>,
    pub message: String,
}

/// Verification findings for one account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorAccountReport {
    pub account_id: String,
    pub backend: String,
    pub backend_unreachable: bool,
    pub unreachable_reasons: Vec<String>,
    pub missing: Vec<String>,
    pub mismatched: Vec<DoctorMismatch>,
}

/// The complete verification sweep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorReport {
    pub accounts: Vec<DoctorAccountReport>,
    pub accounts_with_unreachable_backend: usize,
    pub missing_objects: usize,
    pub mismatched_objects: usize,
}

/// Check every registered object for one account.
///
/// Stores are indexed by backend name. Object rows may refer to a different
/// backend from the account setting while an interrupted migration is being
/// resumed, so each row is checked against its recorded destination.
pub async fn doctor_account(
    control: &ControlStore,
    account_id: &str,
    stores: &HashMap<String, Arc<dyn BlobStore>>,
) -> Result<DoctorAccountReport, String> {
    let backend = account_backend(control, account_id)
        .await
        .map_err(|error| error.to_string())?;
    let objects = control
        .list_attachment_objects(account_id)
        .await
        .map_err(|error| error.to_string())?;
    let mut report = DoctorAccountReport {
        account_id: account_id.to_owned(),
        backend: backend.clone(),
        backend_unreachable: false,
        unreachable_reasons: Vec::new(),
        missing: Vec::new(),
        mismatched: Vec::new(),
    };
    if !stores.contains_key(&backend) {
        report.backend_unreachable = true;
        report
            .unreachable_reasons
            .push(format!("account backend {backend:?} is not configured"));
    }

    for object in objects {
        check_object(&mut report, &object, stores).await;
    }
    Ok(report)
}

/// Check every control-plane account, including accounts with no objects.
pub async fn doctor_all(
    control: &ControlStore,
    stores: &HashMap<String, Arc<dyn BlobStore>>,
) -> Result<DoctorReport, String> {
    let accounts = control
        .list_accounts()
        .await
        .map_err(|error| error.to_string())?;
    let mut account_reports = Vec::with_capacity(accounts.len());
    for account in accounts {
        account_reports.push(doctor_account(control, &account.id, stores).await?);
    }
    let accounts_with_unreachable_backend = account_reports
        .iter()
        .filter(|account| account.backend_unreachable)
        .count();
    let missing_objects = account_reports
        .iter()
        .map(|account| account.missing.len())
        .sum();
    let mismatched_objects = account_reports
        .iter()
        .map(|account| account.mismatched.len())
        .sum();
    Ok(DoctorReport {
        accounts: account_reports,
        accounts_with_unreachable_backend,
        missing_objects,
        mismatched_objects,
    })
}

async fn check_object(
    report: &mut DoctorAccountReport,
    object: &AttachmentObject,
    stores: &HashMap<String, Arc<dyn BlobStore>>,
) {
    let Some(store) = stores.get(&object.backend) else {
        report.backend_unreachable = true;
        report.unreachable_reasons.push(format!(
            "object {} backend {:?} is not configured",
            object.sha256, object.backend
        ));
        return;
    };
    let key = object_key(&object.account_id, &object.sha256);
    match store.get_verified(&key).await {
        Ok(bytes) if bytes.len() as i64 == object.bytes => {}
        Ok(bytes) => report.mismatched.push(DoctorMismatch {
            sha256: object.sha256.clone(),
            actual_sha256: Some(crate::blob::sha256_hex(&bytes)),
            message: format!(
                "recorded {} bytes but backend has {}",
                object.bytes,
                bytes.len()
            ),
        }),
        Err(BlobError::NotFound(_)) => report.missing.push(object.sha256.clone()),
        Err(BlobError::HashMismatch {
            expected, actual, ..
        }) => {
            report.mismatched.push(DoctorMismatch {
                sha256: expected,
                actual_sha256: Some(actual),
                message: "stored bytes do not match the recorded object hash".to_owned(),
            });
        }
        Err(error) => {
            report.backend_unreachable = true;
            report.unreachable_reasons.push(format!(
                "object {} could not be checked: {error}",
                object.sha256
            ));
        }
    }
}
