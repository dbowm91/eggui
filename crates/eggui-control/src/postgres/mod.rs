//! The Postgres backend for the control plane.
//!
//! One database serves every node, so the state that used to be one process's
//! memory becomes rows: the session epoch, the SSE stream leases, the rate
//! buckets and the due-work schedule. This module owns the connection, the
//! schema check and the row mapping; the method groups live beside it in
//! `accounts`, `sessions`, `schedule`, `roles_audit` and `providers`.
//!
//! Every statement here is Postgres dialect (`$1` placeholders, `BIGINT`,
//! `BOOLEAN`). The SQLite backend stays the single-host default and is
//! unchanged, so a self-hosted installation needs no database server.

use std::{path::PathBuf, str::FromStr, time::Duration};

use sqlx::{
    Row,
    postgres::{PgConnectOptions, PgPool, PgPoolOptions},
};

use crate::{AuditEntry, ControlError, config::ControlConfig};

mod accounts;
mod attachment_objects;
mod limits;
mod migrate;
mod nodes;
mod providers;
mod roles_audit;
mod schedule;
mod sessions;
mod work_queue;
pub use migrate::{CutoverReport, TableFingerprint, cutover_to_postgres};

/// The advisory lock key that serialises first-time schema creation.
///
/// Two nodes starting at once must not both create the baseline. The lock is
/// transaction-scoped, so a crashed start leaves nothing held.
const SCHEMA_LOCK_KEY: i64 = 5_191_001_146;

/// The baseline script, which creates the control plane at the version this
/// binary supports.
const BASELINE: &str = include_str!("../../migrations/postgres/0006_control.sql");

/// The Postgres increment that carries a plane from one schema to the next.
///
/// The baseline creates the shared shape; every later schema is a delta, so
/// an existing plane upgrades in place instead of being cut over again.
fn postgres_increment(version: i64) -> Option<&'static str> {
    match version {
        7 => Some(include_str!("../../migrations/postgres/0007_control.sql")),
        8 => Some(include_str!("../../migrations/postgres/0008_workers.sql")),
        9 => Some(include_str!(
            "../../migrations/postgres/0009_attachments.sql"
        )),
        _ => None,
    }
}

/// A control plane in one Postgres database shared by every node.
#[derive(Debug, Clone)]
pub struct PostgresControl {
    pool: PgPool,
    max_connections: u32,
    /// The directory holding this node's local control files: provider
    /// journals and their locks stay local even when the plane is shared.
    local_root: PathBuf,
    /// The schema this backend was opened in, when a test isolates itself.
    schema: Option<String>,
}

impl PostgresControl {
    /// Connect to the configured database and bring its schema up to date.
    pub async fn connect(config: &ControlConfig) -> Result<Self, ControlError> {
        let options = connect_options(config)?;
        let max_connections = crate::configured_control_pool_size(8) as u32;
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(options)
            .await
            .map_err(|error| {
                ControlError(format!(
                    "control_connect_failed: cannot reach the control database: {error}; remedy: check the DSN file and that Postgres is running"
                ))
            })?;
        let control = Self {
            pool,
            max_connections,
            local_root: config.local_root.clone(),
            schema: None,
        };
        control.initialize().await?;
        Ok(control)
    }

    /// Connect inside one schema, for a test that must not see another test's
    /// rows. The schema is created and dropped by the caller.
    pub async fn connect_in_schema(
        dsn: &str,
        password: Option<&str>,
        schema: &str,
        local_root: impl Into<PathBuf>,
    ) -> Result<Self, ControlError> {
        let mut options = PgConnectOptions::from_str(dsn)
            .map_err(|error| ControlError(format!("control_dsn_invalid: {error}")))?;
        if let Some(password) = password {
            options = options.password(password);
        }
        options = options.options([("search_path", schema)]);
        let max_connections = crate::configured_control_pool_size(4) as u32;
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(options)
            .await?;
        let control = Self {
            pool,
            max_connections,
            local_root: local_root.into(),
            schema: Some(schema.to_owned()),
        };
        control.initialize().await?;
        Ok(control)
    }

    /// Create the schema when this is the first node to start, then refuse a
    /// database newer than this binary.
    async fn initialize(&self) -> Result<(), ControlError> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(SCHEMA_LOCK_KEY)
            .execute(&mut *transaction)
            .await?;
        let existing: Option<String> =
            sqlx::query("SELECT to_regclass('control_meta')::text AS name")
                .fetch_one(&mut *transaction)
                .await?
                .get("name");
        if existing.is_none() {
            sqlx::raw_sql(BASELINE).execute(&mut *transaction).await?;
        }
        // SQLite seeds these roles in its schema migration; keep new and
        // existing Postgres schema-6 planes equivalent and repair missing rows.
        sqlx::query(
            r#"INSERT INTO roles(id, name, builtin, permissions_json, created_at_ms, updated_at_ms) VALUES
               ('admin', 'admin', TRUE, '["server.read","server.manage","accounts.read","accounts.write","roles.read","roles.write","sessions.read","sessions.revoke","audit.read","providers.global.read","providers.global.write","providers.global.use","chat.use","memory.use","bots.use","agents.use","coding.use","space.use","library.use","schedules.use","mcp.use","tools.configure"]', 0, 0),
               ('user', 'user', TRUE, '["chat.use","memory.use","bots.use","agents.use","coding.use","space.use","library.use","schedules.use","mcp.use","tools.configure"]', 0, 0)
               ON CONFLICT DO NOTHING"#,
        )
        .execute(&mut *transaction)
        .await?;
        let version: i64 = sqlx::query("SELECT schema_version FROM control_meta")
            .fetch_one(&mut *transaction)
            .await
            .map_err(|error| ControlError(format!("control_schema_unreadable: {error}")))?
            .get("schema_version");
        let supported = crate::CONTROL_SCHEMA_VERSION;
        if version > supported {
            transaction.commit().await?;
            return Err(ControlError(format!(
                "Control database schema version {version} is newer than this EggUI binary (supports up to {supported})."
            )));
        }
        // An older plane is upgraded in place, one schema at a time, in the
        // same transaction as the advisory lock. This replaces the old
        // refusal that asked for a cutover: a shared plane that gained a
        // schema must not lose its rows to a re-cutover.
        let mut version = version;
        while version < supported {
            let next = version + 1;
            let script = postgres_increment(next).ok_or_else(|| {
                ControlError(format!(
                    "control_schema_unknown: this binary has no Postgres migration for schema {next}"
                ))
            })?;
            sqlx::raw_sql(script).execute(&mut *transaction).await?;
            version = next;
        }
        transaction.commit().await?;
        Ok(())
    }

    /// The pool every method group queries.
    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// The directory holding this node's local control files.
    pub fn local_root(&self) -> &std::path::Path {
        &self.local_root
    }

    /// The schema this backend was opened in, if a test isolated it.
    pub fn schema(&self) -> Option<&str> {
        self.schema.as_deref()
    }

    /// The configured upper bound for this process's Postgres pool.
    pub fn connection_pool_size(&self) -> usize {
        self.max_connections as usize
    }

    /// The schema version, read through the metadata row.
    pub async fn schema_version(&self) -> Result<i64, ControlError> {
        let row = sqlx::query("SELECT schema_version FROM control_meta")
            .fetch_one(self.pool())
            .await?;
        Ok(row.get("schema_version"))
    }

    /// Append one metadata-only audit row inside a caller's transaction.
    pub(crate) async fn audit_in<'e, E>(executor: E, entry: &AuditEntry) -> Result<(), ControlError>
    where
        E: sqlx::PgExecutor<'e>,
    {
        sqlx::query(
            "INSERT INTO audit_log(id, actor_account_id, action, target, result, detail_json, source_addr, created_at_ms) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(&entry.id)
        .bind(entry.actor_account_id.as_deref())
        .bind(&entry.action)
        .bind(entry.target.as_deref())
        .bind(&entry.result)
        .bind(entry.detail_json.as_deref())
        .bind(entry.source_addr.as_deref())
        .bind(entry.created_at_ms)
        .execute(executor)
        .await?;
        Ok(())
    }
}

/// Build the connect options from a secret-free DSN and a separate password.
fn connect_options(config: &ControlConfig) -> Result<PgConnectOptions, ControlError> {
    let Some(dsn) = config.dsn.as_deref() else {
        return Err(ControlError(
            "control_dsn_missing: the Postgres backend needs a connection string".into(),
        ));
    };
    let mut options = PgConnectOptions::from_str(dsn).map_err(|error| {
        ControlError(format!(
            "control_dsn_invalid: {error}; remedy: check the connection string in the DSN file"
        ))
    })?;
    if let Some(password) = config.password.as_deref() {
        options = options.password(password);
    }
    Ok(options)
}

impl From<sqlx::Error> for ControlError {
    fn from(error: sqlx::Error) -> Self {
        ControlError(format!("Control database operation failed: {error}"))
    }
}

#[cfg(test)]
pub(crate) mod tests;
