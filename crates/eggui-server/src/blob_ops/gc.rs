//! Coordinated removal of an unreferenced attachment object and its row.

use eggui_control::ControlStore;
use eggui_store::Store;

use crate::blob::{BlobStore, object_key};

/// Result of an object/metadata deletion attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteObjectReport {
    pub object_deleted: bool,
    pub row_deleted: bool,
    pub skipped_referenced: bool,
    pub failure: Option<String>,
}

async fn hash_is_referenced(
    control: &ControlStore,
    account_id: &str,
    sha256: &str,
) -> Result<bool, String> {
    let account = control
        .account_by_id(account_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("cannot verify references for unknown account {account_id}"))?;
    let database = std::path::Path::new(&account.data_root).join("eggui.sqlite3");
    if !database.is_file() {
        return Err(format!(
            "cannot verify references for account {account_id}: content database is unavailable"
        ));
    }
    let content = Store::open(database)
        .await
        .map_err(|error| format!("cannot open account {account_id} content database: {error}"))?;
    let attachment_ids = content
        .attachment_ids()
        .await
        .map_err(|error| format!("cannot list account {account_id} attachments: {error}"))?;
    for id in attachment_ids {
        let metadata = content
            .attachment_meta(id.clone())
            .await
            .map_err(|error| format!("cannot inspect account {account_id} attachment: {error}"))?;
        if metadata.is_some_and(|metadata| metadata.sha256 == sha256)
            && content
                .attachment_is_referenced(id)
                .await
                .map_err(|error| format!("cannot check account {account_id} references: {error}"))?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Delete one unreferenced object and its control-plane row.
///
/// The content database is authoritative for references. If its account or
/// database cannot be resolved, deletion is refused rather than guessed.
pub async fn delete_object(
    store: &dyn BlobStore,
    control: &ControlStore,
    account_id: &str,
    sha256: &str,
) -> Result<DeleteObjectReport, String> {
    let rows = control
        .list_attachment_objects(account_id)
        .await
        .map_err(|error| error.to_string())?;
    if rows.iter().filter(|row| row.sha256 == sha256).count() > 1
        || hash_is_referenced(control, account_id, sha256).await?
    {
        return Ok(DeleteObjectReport {
            object_deleted: false,
            row_deleted: false,
            skipped_referenced: true,
            failure: None,
        });
    }
    let key = object_key(account_id, sha256);
    let object_deleted = match store.delete(&key).await {
        Ok(deleted) => deleted,
        Err(error) => {
            return Ok(DeleteObjectReport {
                object_deleted: false,
                row_deleted: false,
                skipped_referenced: false,
                failure: Some(format!("object {sha256} delete failed: {error}")),
            });
        }
    };
    let row_deleted = match control.delete_attachment_object(account_id, sha256).await {
        Ok(deleted) => deleted,
        Err(error) => {
            return Ok(DeleteObjectReport {
                object_deleted,
                row_deleted: false,
                skipped_referenced: false,
                failure: Some(format!("object {sha256} row delete failed: {error}")),
            });
        }
    };
    Ok(DeleteObjectReport {
        object_deleted,
        row_deleted,
        skipped_referenced: false,
        failure: None,
    })
}
