//! The Postgres half of the control contract suite.
//!
//! The suite runs only when `EGGUI_TEST_POSTGRES` names a database, and the
//! closure record states whether it ran. Each test gets its own schema, so the
//! tests may run in parallel and a failure in one cannot move a row another
//! test reads; the schema is dropped when the guard is dropped.

use super::*;

/// The database the suite was pointed at, if any.
pub(crate) fn configured_dsn() -> Option<String> {
    std::env::var("EGGUI_TEST_POSTGRES")
        .ok()
        .filter(|dsn| !dsn.trim().is_empty())
}

/// A schema that is dropped when the test ends.
#[derive(Debug)]
pub(crate) struct SchemaGuard {
    pub(crate) control: PostgresControl,
    schema: String,
}

impl Drop for SchemaGuard {
    fn drop(&mut self) {
        let pool = self.control.pool.clone();
        let schema = self.schema.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                if let Err(error) = drop_schema(&pool, &schema).await {
                    eprintln!("control test schema {schema} was not dropped: {error}");
                }
            });
        }
    }
}

async fn drop_schema(pool: &PgPool, schema: &str) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(&format!("DROP SCHEMA IF EXISTS \"{schema}\" CASCADE"))
        .execute(pool)
        .await?;
    Ok(())
}

/// Open a control plane in a fresh schema, or `None` when the suite has no
/// database to run against.
pub(crate) async fn isolated() -> Option<SchemaGuard> {
    let dsn = configured_dsn()?;
    let schema = format!("eggui_test_{}", uuid::Uuid::new_v4().simple());
    let directory = std::env::temp_dir().join("eggui-control-tests");
    std::fs::create_dir_all(&directory).ok()?;
    // The schema has to exist before a connection can select it as its search
    // path, so the create runs on a connection that has none.
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&dsn)
        .await
        .expect("the control test database should accept a connection");
    sqlx::raw_sql(&format!("CREATE SCHEMA \"{schema}\""))
        .execute(&admin)
        .await
        .expect("the control test schema should be creatable");
    admin.close().await;
    let control = PostgresControl::connect_in_schema(
        &dsn,
        std::env::var("EGGUI_CONTROL_PASSWORD").ok().as_deref(),
        &schema,
        &directory,
    )
    .await
    .expect("the isolated control schema should open");
    Some(SchemaGuard { control, schema })
}

/// Skip a test whose database is not configured, and say so once.
pub(crate) fn skip(reason: &str) {
    eprintln!("skipping: {reason}; set EGGUI_TEST_POSTGRES to run the Postgres half");
}
