//! The Postgres half of the control contract suite.
//!
//! The suite runs only when `EGGUI_TEST_POSTGRES` names a database, and the
//! closure record states whether it ran. Each test gets its own schema, so the
//! tests may run in parallel and a failure in one cannot move a row another
//! test reads; the schema is dropped when the guard is dropped.

use super::*;

use crate::{
    ControlStore,
    contract::{self, ContractPlane},
};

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
    schema: Option<String>,
    dsn: String,
}

impl SchemaGuard {
    /// Close the control pool and synchronously drop this test's schema.
    pub(crate) async fn close(mut self) {
        self.control.pool.close().await;
        if let Some(schema) = self.schema.take() {
            let admin = PgPoolOptions::new()
                .max_connections(1)
                .connect(&self.dsn)
                .await
                .expect("the control test database should accept a cleanup connection");
            drop_schema(&admin, &schema)
                .await
                .expect("the control test schema should be dropped");
            admin.close().await;
        }
    }
}

impl Drop for SchemaGuard {
    fn drop(&mut self) {
        let Some(schema) = self.schema.take() else {
            return;
        };
        let pool = self.control.pool.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                if let Err(error) = drop_schema(&pool, &schema).await {
                    eprintln!("control test schema {schema} was not dropped: {error}");
                }
            });
        }
    }
}

/// How long a test schema may outlive the process that made it.
///
/// Drop is best effort: it spawns the cleanup, and a short-lived test process
/// can exit first. A schema older than this is a leftover, and the next run
/// removes it. The window is well above any single test and well below the
/// gap between two runs, so a concurrent run's live schema is never touched.
const STALE_SCHEMA_SECONDS: u64 = 300;

/// Remove schemas left behind by an earlier run, once per process.
async fn prune_stale(pool: &PgPool) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let mut run = false;
    ONCE.call_once(|| run = true);
    if !run {
        return;
    }
    let cutoff = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
        .saturating_sub(STALE_SCHEMA_SECONDS);
    let Ok(rows) =
        sqlx::query("SELECT nspname FROM pg_namespace WHERE nspname LIKE 'eggui_test_%'")
            .fetch_all(pool)
            .await
    else {
        return;
    };
    for row in rows {
        let name: String = row.get("nspname");
        let stale = name
            .strip_prefix("eggui_test_")
            .and_then(|rest| rest.split('_').next())
            .and_then(|epoch| epoch.parse::<u64>().ok())
            .is_some_and(|epoch| epoch < cutoff);
        if stale {
            let _ = drop_schema(pool, &name).await;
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
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    let schema = format!("eggui_test_{started}_{}", uuid::Uuid::new_v4().simple());
    let directory = std::env::temp_dir().join("eggui-control-tests");
    std::fs::create_dir_all(&directory).ok()?;
    // The schema has to exist before a connection can select it as its search
    // path, so the create runs on a connection that has none.
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&dsn)
        .await
        .expect("the control test database should accept a connection");
    prune_stale(&admin).await;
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
    Some(SchemaGuard {
        control,
        schema: Some(schema),
        dsn,
    })
}

/// Skip a test whose database is not configured, and say so once.
pub(crate) fn skip(reason: &str) {
    eprintln!("skipping: {reason}; set EGGUI_TEST_POSTGRES to run the Postgres half");
}

#[tokio::test]
async fn postgres_runs_shared_control_contract() {
    if configured_dsn().is_none() {
        skip("shared control contract");
        return;
    }

    contract::run_suite(|| async {
        let guard = isolated()
            .await
            .expect("configured Postgres contract should open an isolated schema");
        let store = ControlStore::postgres(guard.control.clone());
        ContractPlane::new(store, async move {
            guard.close().await;
        })
    })
    .await;
}

#[tokio::test]
async fn postgres_node_scoped_page_can_use_the_existing_node_state_index() {
    let Some(guard) = isolated().await else {
        skip("node-scoped placement EXPLAIN");
        return;
    };
    let mut transaction = guard.control.pool().begin().await.unwrap();
    sqlx::query("SET LOCAL enable_seqscan = off")
        .execute(&mut *transaction)
        .await
        .unwrap();
    let rows = sqlx::query(
        "EXPLAIN SELECT account_id,node_id,generation,state,updated_at_ms FROM account_placement WHERE node_id=$1 AND state=$2 AND account_id>$3 ORDER BY account_id LIMIT $4",
    )
    .bind("node-a")
    .bind("ready")
    .bind("id-000")
    .bind(257_i64)
    .fetch_all(&mut *transaction)
    .await
    .unwrap();
    let plan = rows
        .iter()
        .map(|row| row.get::<String, _>(0))
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(
        plan.contains("account_placement_node"),
        "node-scoped page should use the existing index: {plan}"
    );
    assert!(
        plan.contains("Sort") || plan.contains("Index Scan"),
        "{plan}"
    );
    eprintln!("Postgres node-scoped placement EXPLAIN: {plan}");
    transaction.rollback().await.unwrap();
    guard.close().await;
}

/// A plane that predates schema 7 upgrades in place, keeping its rows.
///
/// The older shape is applied by hand so the test exercises the real path: a
/// shared plane that gained a schema must not lose its accounts to a cutover.
#[tokio::test]
async fn a_plane_at_the_older_schema_upgrades_in_place_and_keeps_its_rows() {
    let Some(dsn) = configured_dsn() else {
        skip("schema upgrade");
        return;
    };

    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    let schema = format!("eggui_test_{started}_{}", uuid::Uuid::new_v4().simple());
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&dsn)
        .await
        .expect("the control test database should accept a connection");
    sqlx::raw_sql(&format!("CREATE SCHEMA \"{schema}\""))
        .execute(&admin)
        .await
        .expect("the control test schema should be creatable");

    let options = sqlx::postgres::PgConnectOptions::from_str(&dsn)
        .expect("the test DSN should parse")
        .options([("search_path", &schema)]);
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .expect("the isolated schema should accept a connection");
    sqlx::raw_sql(include_str!("../../migrations/postgres/0006_control.sql"))
        .execute(&pool)
        .await
        .expect("the older baseline should apply");
    sqlx::query("INSERT INTO server_settings(key, value) VALUES('upgrade-proof','kept')")
        .execute(&pool)
        .await
        .expect("the fixture setting should insert");
    let before: i64 = sqlx::query_scalar("SELECT schema_version FROM control_meta")
        .fetch_one(&pool)
        .await
        .expect("the metadata row should read");
    assert_eq!(before, 6, "the fixture starts at the older schema");

    let directory = std::env::temp_dir().join("eggui-control-tests");
    std::fs::create_dir_all(&directory).ok();
    let control = PostgresControl::connect_in_schema(
        &dsn,
        std::env::var("EGGUI_CONTROL_PASSWORD").ok().as_deref(),
        &schema,
        &directory,
    )
    .await
    .expect("the older plane should open and upgrade");

    let after = control.schema_version().await.unwrap();
    // The plane opened at the version this binary ships. The literal moves
    // with the schema, so the assertion names the constant.
    assert_eq!(after, crate::CONTROL_SCHEMA_VERSION);

    let kept: Option<String> =
        sqlx::query_scalar("SELECT value FROM server_settings WHERE key='upgrade-proof'")
            .fetch_optional(&pool)
            .await
            .expect("the setting should read");
    assert_eq!(kept.as_deref(), Some("kept"));

    for table in ["nodes", "account_placement", "account_move"] {
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(table)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(exists, "{table} should exist after the upgrade");
    }

    pool.close().await;
    control.pool.close().await;
    sqlx::raw_sql(&format!("DROP SCHEMA IF EXISTS \"{schema}\" CASCADE"))
        .execute(&admin)
        .await
        .expect("the test schema should drop");
    admin.close().await;
}
