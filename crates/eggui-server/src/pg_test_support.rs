//! A real Postgres control plane for the server crate cross-process proofs.
//!
//! The proofs in this crate need a control plane that two operating system
//! processes can both reach, so they run against a real Postgres database
//! named by EGGUI_TEST_POSTGRES. Every proof takes its own schema inside that
//! database, so the proofs may run in parallel and a row written by one proof
//! cannot be read by another.
//!
//! When the variable is absent the proofs skip and say so, the way the control
//! crate own Postgres half does. The schema name is prefixed like the control
//! crate schemas, so a leftover is reclaimed by the same prune.

use eggui_control::{ControlStore, PostgresControl};
use sqlx::{Row, postgres::PgPoolOptions};

/// The database the proofs were pointed at, if any.
pub(crate) fn configured_dsn() -> Option<String> {
    std::env::var("EGGUI_TEST_POSTGRES")
        .ok()
        .filter(|dsn| !dsn.trim().is_empty())
}

/// The password for that database, when it needs one.
pub(crate) fn configured_password() -> Option<String> {
    std::env::var("EGGUI_CONTROL_PASSWORD")
        .ok()
        .filter(|value| !value.is_empty())
}

/// Say that a proof did not run because no database was configured.
pub(crate) fn skip(reason: &str) {
    eprintln!("skipping: {reason}; set EGGUI_TEST_POSTGRES to run this proof");
}

/// One control plane in its own schema, with the handle a second process
/// needs to open the same plane.
pub(crate) struct IsolatedPlane {
    pub(crate) dsn: String,
    pub(crate) schema: String,
    pub(crate) control: Option<ControlStore>,
    closed: bool,
}

impl IsolatedPlane {
    /// Create a schema, open the control plane in it, and keep the handle.
    pub(crate) async fn create() -> Result<Self, String> {
        let dsn = configured_dsn().ok_or_else(|| "EGGUI_TEST_POSTGRES is not set".to_owned())?;
        let schema = unique_schema_name();
        let admin = admin_pool(&dsn).await?;
        sqlx::raw_sql(&format!("CREATE SCHEMA \"{schema}\""))
            .execute(&admin)
            .await
            .map_err(|error| format!("the control test schema should be creatable: {error}"))?;
        admin.close().await;
        let control = open_plane(&dsn, &schema).await?;
        Ok(Self {
            dsn,
            schema,
            control: Some(control),
            closed: false,
        })
    }

    /// The control plane this proof owns.
    pub(crate) fn store(&self) -> &ControlStore {
        self.control.as_ref().expect("the control plane is open")
    }

    /// Open a plane another process already created.
    pub(crate) async fn reopen(dsn: &str, schema: &str) -> Result<ControlStore, String> {
        open_plane(dsn, schema).await
    }

    /// Release the plane: drop the control pool and then the schema.
    ///
    /// The drop is awaited, so a run that opens and closes many planes does
    /// not pile up schemas and hold the database past its connection limit.
    pub(crate) async fn close(mut self) -> Result<(), String> {
        self.closed = true;
        let dsn = self.dsn.clone();
        let schema = self.schema.clone();
        drop(self.control.take());
        let admin = admin_pool(&dsn).await?;
        sqlx::raw_sql(&format!("DROP SCHEMA IF EXISTS \"{schema}\" CASCADE"))
            .execute(&admin)
            .await
            .map_err(|error| format!("the control test schema should be droppable: {error}"))?;
        admin.close().await;
        Ok(())
    }
}

impl Drop for IsolatedPlane {
    fn drop(&mut self) {
        if self.closed {
            return;
        }
        let dsn = self.dsn.clone();
        let schema = self.schema.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                if let Ok(admin) = admin_pool(&dsn).await {
                    let _ = sqlx::raw_sql(&format!("DROP SCHEMA IF EXISTS \"{schema}\" CASCADE"))
                        .execute(&admin)
                        .await;
                    admin.close().await;
                }
            });
        }
    }
}

/// A short-lived administrative connection to the proof database.
async fn admin_pool(dsn: &str) -> Result<sqlx::PgPool, String> {
    PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect(dsn)
        .await
        .map_err(|error| format!("the control test database should accept a connection: {error}"))
}

/// Open the production control plane inside one schema.
async fn open_plane(dsn: &str, schema: &str) -> Result<ControlStore, String> {
    let directory = std::env::temp_dir().join("eggui-server-proofs");
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("the proof directory should be creatable: {error}"))?;
    let password = configured_password();
    let control = PostgresControl::connect_in_schema(dsn, password.as_deref(), schema, directory)
        .await
        .map_err(|error| format!("the isolated control schema should open: {error}"))?;
    Ok(ControlStore::postgres(control))
}

/// A schema name no other proof uses.
fn unique_schema_name() -> String {
    let epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    format!("eggui_test_{epoch}_{}", uuid::Uuid::new_v4().simple())
}

/// Dump one schema with pg_dump, so a proof can read the text an operator
/// would hand to a restore.
pub(crate) fn dump_schema(dsn: &str, schema: &str) -> Result<String, String> {
    let mut failures = Vec::new();
    let candidates = [
        std::env::var("EGGUI_TEST_PG_DUMP").ok(),
        Some("pg_dump".to_owned()),
        Some("/opt/homebrew/bin/pg_dump".to_owned()),
    ];
    for candidate in candidates.into_iter().flatten() {
        let output = std::process::Command::new(&candidate)
            .arg("--schema")
            .arg(schema)
            .arg("--no-owner")
            .arg("--no-privileges")
            .arg(dsn)
            .output();
        let output = match output {
            Ok(output) => output,
            Err(error) => {
                failures.push(format!("{candidate}: {error}"));
                continue;
            }
        };
        if !output.status.success() {
            failures.push(format!(
                "{candidate}: {}",
                String::from_utf8_lossy(&output.stderr).trim().to_owned()
            ));
            continue;
        }
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(format!("pg_dump did not run: {}", failures.join("; ")))
}

/// The names of every base table in one schema.
pub(crate) async fn table_names(dsn: &str, schema: &str) -> Result<Vec<String>, String> {
    let admin = admin_pool(dsn).await?;
    let rows = sqlx::query(
        "SELECT table_name FROM information_schema.tables WHERE table_schema = $1 AND table_type = 'BASE TABLE' ORDER BY table_name"
    )
    .bind(schema)
    .fetch_all(&admin)
    .await
    .map_err(|error| format!("the schema tables should be listable: {error}"))?;
    admin.close().await;
    Ok(rows
        .into_iter()
        .map(|row| row.get::<String, _>(0))
        .collect())
}

/// Every value in one table, rendered as text.
///
/// A value that cannot be rendered as text still counts: the proof is about
/// the bytes a restore would carry, so nothing is skipped.
pub(crate) async fn table_cells(
    dsn: &str,
    schema: &str,
    table: &str,
) -> Result<Vec<String>, String> {
    let admin = admin_pool(dsn).await?;
    let columns = sqlx::query(
        "SELECT column_name FROM information_schema.columns WHERE table_schema = $1 AND table_name = $2 ORDER BY ordinal_position"
    )
    .bind(schema)
    .bind(table)
    .fetch_all(&admin)
    .await
    .map_err(|error| format!("the table columns should be listable: {error}"))?;
    let names: Vec<String> = columns
        .into_iter()
        .map(|row| row.get::<String, _>(0))
        .collect();
    if names.is_empty() {
        admin.close().await;
        return Ok(Vec::new());
    }
    let projection = names
        .iter()
        .map(|name| format!("\"{name}\"::text AS \"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let statement = format!("SELECT {projection} FROM \"{schema}\".\"{table}\"");
    let rows = sqlx::query(&statement)
        .fetch_all(&admin)
        .await
        .map_err(|error| format!("the table rows should be readable: {error}"))?;
    let mut cells = Vec::new();
    for row in rows {
        for index in 0..names.len() {
            let value: Option<String> = row
                .try_get(index)
                .unwrap_or_else(|_| Some("<unreadable>".to_owned()));
            cells.push(value.unwrap_or_default());
        }
    }
    admin.close().await;
    Ok(cells)
}
