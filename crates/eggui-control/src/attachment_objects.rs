//! Control-plane metadata for attachment objects.

use rusqlite::OptionalExtension;

use crate::{ControlError, SqliteControl};

/// Metadata for one attachment stored by an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentObject {
    pub account_id: String,
    pub sha256: String,
    pub bytes: i64,
    pub backend: String,
    pub created_at_ms: i64,
}

const ATTACHMENT_OBJECT_COLUMNS: &str = "account_id,sha256,bytes,backend,created_at_ms";

fn attachment_object_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AttachmentObject> {
    Ok(AttachmentObject {
        account_id: row.get(0)?,
        sha256: row.get(1)?,
        bytes: row.get(2)?,
        backend: row.get(3)?,
        created_at_ms: row.get(4)?,
    })
}

impl SqliteControl {
    /// Insert or update attachment metadata.
    pub async fn record_attachment_object(
        &self,
        object: &AttachmentObject,
    ) -> Result<(), ControlError> {
        let object = object.clone();
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO attachment_objects(account_id,sha256,bytes,backend,created_at_ms) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(account_id,sha256) DO UPDATE SET bytes=excluded.bytes,backend=excluded.backend,created_at_ms=excluded.created_at_ms",
                rusqlite::params![
                    object.account_id,
                    object.sha256,
                    object.bytes,
                    object.backend,
                    object.created_at_ms,
                ],
            )?;
            Ok(())
        })
        .await
    }

    /// Read one attachment object.
    pub async fn attachment_object(
        &self,
        account_id: &str,
        sha256: &str,
    ) -> Result<Option<AttachmentObject>, ControlError> {
        let account_id = account_id.to_owned();
        let sha256 = sha256.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare(&format!(
                "SELECT {ATTACHMENT_OBJECT_COLUMNS} FROM attachment_objects WHERE account_id=?1 AND sha256=?2"
            ))?;
            statement
                .query_row(rusqlite::params![account_id, sha256], attachment_object_from_row)
                .optional()
                .map_err(ControlError::from)
        })
        .await
    }

    /// List an account's objects in hash order.
    pub async fn list_attachment_objects(
        &self,
        account_id: &str,
    ) -> Result<Vec<AttachmentObject>, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            let mut statement = connection.prepare(&format!(
                "SELECT {ATTACHMENT_OBJECT_COLUMNS} FROM attachment_objects WHERE account_id=?1 ORDER BY sha256"
            ))?;
            let rows = statement.query_map(rusqlite::params![account_id], attachment_object_from_row)?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(ControlError::from)
        })
        .await
    }

    /// Delete one attachment object.
    pub async fn delete_attachment_object(
        &self,
        account_id: &str,
        sha256: &str,
    ) -> Result<bool, ControlError> {
        let account_id = account_id.to_owned();
        let sha256 = sha256.to_owned();
        self.call(move |connection| {
            let changed = connection.execute(
                "DELETE FROM attachment_objects WHERE account_id=?1 AND sha256=?2",
                rusqlite::params![account_id, sha256],
            )?;
            Ok(changed == 1)
        })
        .await
    }

    /// Count attachment objects for one account.
    pub async fn attachment_object_count(&self, account_id: &str) -> Result<i64, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            connection
                .query_row(
                    "SELECT COUNT(*) FROM attachment_objects WHERE account_id=?1",
                    rusqlite::params![account_id],
                    |row| row.get(0),
                )
                .map_err(ControlError::from)
        })
        .await
    }

    /// Sum the stored object sizes for one account.
    pub async fn attachment_object_bytes(&self, account_id: &str) -> Result<i64, ControlError> {
        let account_id = account_id.to_owned();
        self.call(move |connection| {
            connection
                .query_row(
                    "SELECT COALESCE(SUM(bytes),0) FROM attachment_objects WHERE account_id=?1",
                    rusqlite::params![account_id],
                    |row| row.get(0),
                )
                .map_err(ControlError::from)
        })
        .await
    }

    /// Count objects grouped by their storage backend.
    pub async fn attachment_backend_counts(&self) -> Result<Vec<(String, i64)>, ControlError> {
        self.call(|connection| {
            let mut statement = connection.prepare(
                "SELECT backend,COUNT(*) FROM attachment_objects GROUP BY backend ORDER BY backend",
            )?;
            let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(ControlError::from)
        })
        .await
    }
}
