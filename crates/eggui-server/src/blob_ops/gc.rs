//! Coordinated removal of an unreferenced attachment object and its row.

use eggui_control::ControlStore;
use eggui_store::Store;

use crate::blob::{BlobStore, object_key};
use crate::blob_ops::cache::BlobReadCache;

/// Result of an object/metadata deletion attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteObjectReport {
    pub object_deleted: bool,
    pub row_deleted: bool,
    pub skipped_referenced: bool,
    pub failure: Option<String>,
}

/// Count the content attachment rows naming one SHA and whether any of them
/// is still referenced by a message, Library row or page.
///
/// H020: the content database is authoritative. Duplicate bytes are content
/// addressed to one object, so a SHA still named by any attachment row must
/// keep its object even when that row is not yet linked to a message.
async fn attachment_reference_status(
    control: &ControlStore,
    account_id: &str,
    sha256: &str,
) -> Result<(usize, bool), String> {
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
    let attachment_rows = content
        .attachment_count_by_sha(sha256.to_owned())
        .await
        .map_err(|error| format!("cannot count account {account_id} attachments: {error}"))?;
    if attachment_rows == 0 {
        return Ok((0, false));
    }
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
            return Ok((attachment_rows, true));
        }
    }
    Ok((attachment_rows, false))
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
    cache: &BlobReadCache,
) -> Result<DeleteObjectReport, String> {
    // Keep the control read as the first check so an unreadable catalogue
    // refuses deletion before any object is removed.
    let _objects = control
        .list_attachment_objects(account_id)
        .await
        .map_err(|error| error.to_string())?;
    let (attachment_rows, referenced) =
        attachment_reference_status(control, account_id, sha256).await?;
    if attachment_rows > 0 || referenced {
        return Ok(DeleteObjectReport {
            object_deleted: false,
            row_deleted: false,
            skipped_referenced: true,
            failure: None,
        });
    }
    let key = object_key(account_id, sha256);
    let object_deleted = match store.delete(&key).await {
        Ok(deleted) => {
            // H033: the cached bytes are stale after a successful delete
            // attempt, whether or not the object still existed. The short
            // cache lock is taken after the backend call returns, never while
            // backend I/O is in flight.
            cache.remove(account_id, sha256).await;
            deleted
        }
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
