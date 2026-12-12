//! Postgres metadata operations for attachment objects.

use sqlx::{Row, postgres::PgRow};

use super::PostgresControl;
use crate::{ControlError, attachment_objects::AttachmentObject};

const ATTACHMENT_OBJECT_COLUMNS: &str = "account_id,sha256,bytes,backend,created_at_ms";

fn attachment_object_from_row(row: &PgRow) -> Result<AttachmentObject, ControlError> {
    Ok(AttachmentObject {
        account_id: row.try_get("account_id")?,
        sha256: row.try_get("sha256")?,
        bytes: row.try_get("bytes")?,
        backend: row.try_get("backend")?,
        created_at_ms: row.try_get("created_at_ms")?,
    })
}

impl PostgresControl {
    /// Insert or update attachment metadata.
    pub async fn record_attachment_object(
        &self,
        object: &AttachmentObject,
    ) -> Result<(), ControlError> {
        sqlx::query(
            "INSERT INTO attachment_objects(account_id,sha256,bytes,backend,created_at_ms) VALUES($1,$2,$3,$4,$5) ON CONFLICT(account_id,sha256) DO UPDATE SET bytes=EXCLUDED.bytes,backend=EXCLUDED.backend,created_at_ms=EXCLUDED.created_at_ms",
        )
        .bind(&object.account_id)
        .bind(&object.sha256)
        .bind(object.bytes)
        .bind(&object.backend)
        .bind(object.created_at_ms)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Read one attachment object.
    pub async fn attachment_object(
        &self,
        account_id: &str,
        sha256: &str,
    ) -> Result<Option<AttachmentObject>, ControlError> {
        let row = sqlx::query(&format!(
            "SELECT {ATTACHMENT_OBJECT_COLUMNS} FROM attachment_objects WHERE account_id=$1 AND sha256=$2"
        ))
        .bind(account_id)
        .bind(sha256)
        .fetch_optional(self.pool())
        .await?;
        row.as_ref().map(attachment_object_from_row).transpose()
    }

    /// List an account's objects in hash order.
    pub async fn list_attachment_objects(
        &self,
        account_id: &str,
    ) -> Result<Vec<AttachmentObject>, ControlError> {
        let rows = sqlx::query(&format!(
            "SELECT {ATTACHMENT_OBJECT_COLUMNS} FROM attachment_objects WHERE account_id=$1 ORDER BY sha256"
        ))
        .bind(account_id)
        .fetch_all(self.pool())
        .await?;
        rows.iter().map(attachment_object_from_row).collect()
    }

    /// Delete one attachment object.
    pub async fn delete_attachment_object(
        &self,
        account_id: &str,
        sha256: &str,
    ) -> Result<bool, ControlError> {
        let result =
            sqlx::query("DELETE FROM attachment_objects WHERE account_id=$1 AND sha256=$2")
                .bind(account_id)
                .bind(sha256)
                .execute(self.pool())
                .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Count attachment objects for one account.
    pub async fn attachment_object_count(&self, account_id: &str) -> Result<i64, ControlError> {
        sqlx::query_scalar("SELECT COUNT(*) FROM attachment_objects WHERE account_id=$1")
            .bind(account_id)
            .fetch_one(self.pool())
            .await
            .map_err(ControlError::from)
    }

    /// Sum the stored object sizes for one account.
    pub async fn attachment_object_bytes(&self, account_id: &str) -> Result<i64, ControlError> {
        sqlx::query_scalar(
            "SELECT COALESCE(SUM(bytes),0)::BIGINT FROM attachment_objects WHERE account_id=$1",
        )
        .bind(account_id)
        .fetch_one(self.pool())
        .await
        .map_err(ControlError::from)
    }

    /// Count objects grouped by their storage backend.
    pub async fn attachment_backend_counts(&self) -> Result<Vec<(String, i64)>, ControlError> {
        let rows = sqlx::query(
            "SELECT backend,COUNT(*) AS count FROM attachment_objects GROUP BY backend ORDER BY backend",
        )
        .fetch_all(self.pool())
        .await?;
        rows.iter()
            .map(|row| Ok((row.try_get("backend")?, row.try_get("count")?)))
            .collect()
    }
}
