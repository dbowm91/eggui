//! Transactional copy of the SQLite control plane into a fresh Postgres schema.
//!
//! The column declarations are explicit because SQLite stores booleans as
//! integers while Postgres requires booleans, and the source accounts table
//! retains a legacy role column that the target no longer has.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    time::Duration,
};

use sqlx::{Row, postgres::PgPoolOptions};

use super::{PostgresControl, connect_options};
use crate::{ControlError, SqliteControl, config::ControlConfig};

/// A content fingerprint for one copied control table.
///
/// The hash is a content fingerprint, not a cryptographic digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableFingerprint {
    pub table: String,
    pub rows: i64,
    pub hash: u64,
}

/// The verification results for a completed control-plane cutover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutoverReport {
    pub tables: Vec<TableFingerprint>,
}

#[derive(Debug, Clone, Copy)]
enum ColumnKind {
    Text,
    Boolean,
    Integer,
    Integer32,
    NullableText,
    NullableInteger,
}

#[derive(Debug, Clone, Copy)]
struct Column {
    name: &'static str,
    kind: ColumnKind,
}

const fn column(name: &'static str, kind: ColumnKind) -> Column {
    Column { name, kind }
}

#[derive(Debug, Clone, Copy)]
struct Table {
    name: &'static str,
    columns: &'static [Column],
    order_by: &'static str,
}

/// The order follows the target's foreign keys and each table's primary key.
const TABLES: &[Table] = &[
    Table {
        name: "roles",
        columns: &[
            column("id", ColumnKind::Text),
            column("name", ColumnKind::Text),
            column("builtin", ColumnKind::Boolean),
            column("permissions_json", ColumnKind::Text),
            column("created_at_ms", ColumnKind::Integer),
            column("updated_at_ms", ColumnKind::Integer),
        ],
        order_by: "id",
    },
    Table {
        name: "accounts",
        columns: &[
            column("id", ColumnKind::Text),
            column("username", ColumnKind::Text),
            column("display_name", ColumnKind::Text),
            column("password_hash", ColumnKind::Text),
            column("state", ColumnKind::Text),
            column("must_change_password", ColumnKind::Boolean),
            column("created_at_ms", ColumnKind::Integer),
            column("updated_at_ms", ColumnKind::Integer),
            column("last_login_at_ms", ColumnKind::NullableInteger),
            column("data_root", ColumnKind::Text),
            column("disabled_at_ms", ColumnKind::NullableInteger),
            column("role_id", ColumnKind::NullableText),
            column("content_schema_version", ColumnKind::NullableInteger),
            column("content_checked_at_ms", ColumnKind::NullableInteger),
        ],
        order_by: "id",
    },
    Table {
        name: "nodes",
        columns: &[
            column("node_id", ColumnKind::Text),
            column("endpoint", ColumnKind::Text),
            column("node_role", ColumnKind::Text),
            column("generation", ColumnKind::Integer),
            column("capacity_runtimes", ColumnKind::Integer),
            column("capacity_streams", ColumnKind::Integer),
            column("open_runtimes", ColumnKind::Integer),
            column("active_streams", ColumnKind::Integer),
            column("state", ColumnKind::Text),
            column("heartbeat_at_ms", ColumnKind::Integer),
            column("release", ColumnKind::Text),
        ],
        order_by: "node_id",
    },
    Table {
        name: "account_placement",
        columns: &[
            column("account_id", ColumnKind::Text),
            column("node_id", ColumnKind::Text),
            column("generation", ColumnKind::Integer),
            column("state", ColumnKind::Text),
            column("updated_at_ms", ColumnKind::Integer),
        ],
        order_by: "account_id",
    },
    Table {
        name: "account_move",
        columns: &[
            column("account_id", ColumnKind::Text),
            column("from_node", ColumnKind::NullableText),
            column("to_node", ColumnKind::NullableText),
            column("state", ColumnKind::Text),
            column("started_at_ms", ColumnKind::NullableInteger),
            column("verified_at_ms", ColumnKind::NullableInteger),
        ],
        order_by: "account_id",
    },
    Table {
        name: "sessions",
        columns: &[
            column("id", ColumnKind::Text),
            column("account_id", ColumnKind::Text),
            column("token_hash", ColumnKind::Text),
            column("created_at_ms", ColumnKind::Integer),
            column("last_seen_at_ms", ColumnKind::Integer),
            column("expires_at_ms", ColumnKind::Integer),
            column("revoked_at_ms", ColumnKind::NullableInteger),
            column("user_agent", ColumnKind::NullableText),
            column("source_addr", ColumnKind::NullableText),
        ],
        order_by: "id",
    },
    Table {
        name: "server_settings",
        columns: &[
            column("key", ColumnKind::Text),
            column("value", ColumnKind::Text),
        ],
        order_by: "key",
    },
    Table {
        name: "audit_log",
        columns: &[
            column("id", ColumnKind::Text),
            column("actor_account_id", ColumnKind::NullableText),
            column("action", ColumnKind::Text),
            column("target", ColumnKind::NullableText),
            column("result", ColumnKind::Text),
            column("detail_json", ColumnKind::NullableText),
            column("source_addr", ColumnKind::NullableText),
            column("created_at_ms", ColumnKind::Integer),
        ],
        order_by: "id",
    },
    Table {
        name: "global_providers",
        columns: &[
            column("id", ColumnKind::Text),
            column("name", ColumnKind::Text),
            column("kind", ColumnKind::Text),
            column("base_url", ColumnKind::Text),
            column("discovery_url", ColumnKind::NullableText),
            column("enabled", ColumnKind::Boolean),
            column("created_by", ColumnKind::NullableText),
            column("created_at_ms", ColumnKind::Integer),
            column("updated_at_ms", ColumnKind::Integer),
        ],
        order_by: "id",
    },
    Table {
        name: "provider_grants",
        columns: &[
            column("id", ColumnKind::Text),
            column("provider_id", ColumnKind::Text),
            column("subject_type", ColumnKind::Text),
            column("subject_id", ColumnKind::Text),
            column("created_at_ms", ColumnKind::Integer),
        ],
        order_by: "id",
    },
    Table {
        name: "account_quotas",
        columns: &[
            column("account_id", ColumnKind::Text),
            column("global_daily_token_budget", ColumnKind::NullableInteger),
            column("storage_bytes", ColumnKind::NullableInteger),
            column("coding_workspaces", ColumnKind::NullableInteger),
            column("updated_at_ms", ColumnKind::Integer),
        ],
        order_by: "account_id",
    },
    Table {
        name: "account_schedule",
        columns: &[
            column("account_id", ColumnKind::Text),
            column("kind", ColumnKind::Text),
            column("next_at_ms", ColumnKind::Integer),
            column("lease_owner", ColumnKind::NullableText),
            column("lease_until_ms", ColumnKind::NullableInteger),
            column("updated_at_ms", ColumnKind::Integer),
        ],
        order_by: "account_id, kind",
    },
    Table {
        name: "session_epoch",
        columns: &[
            column("id", ColumnKind::Integer32),
            column("epoch", ColumnKind::Integer),
        ],
        order_by: "id",
    },
    Table {
        name: "rate_buckets",
        columns: &[
            column("key", ColumnKind::Text),
            column("refilled_at_ms", ColumnKind::Integer),
            column("tokens_milli", ColumnKind::Integer),
            column("updated_at_ms", ColumnKind::Integer),
        ],
        order_by: "key",
    },
    Table {
        name: "stream_leases",
        columns: &[
            column("account_id", ColumnKind::Text),
            column("node_id", ColumnKind::Text),
            column("count", ColumnKind::Integer32),
            column("expires_at_ms", ColumnKind::Integer),
        ],
        order_by: "account_id, node_id",
    },
];

#[derive(Debug, Clone)]
enum Cell {
    Text(String),
    Boolean(bool),
    Integer(i64),
    Integer32(i32),
    NullableText(Option<String>),
    NullableInteger(Option<i64>),
}

impl Cell {
    fn fingerprint_value(&self) -> String {
        match self {
            Self::Text(value) => value.clone(),
            Self::Boolean(value) => value.to_string(),
            Self::Integer(value) => value.to_string(),
            Self::Integer32(value) => value.to_string(),
            Self::NullableText(value) => value.clone().unwrap_or_else(|| "<NULL>".into()),
            Self::NullableInteger(value) => {
                value.map_or_else(|| "<NULL>".into(), |value| value.to_string())
            }
        }
    }
}

fn column_names(table: Table) -> String {
    table
        .columns
        .iter()
        .map(|column| column.name)
        .collect::<Vec<_>>()
        .join(", ")
}

fn select_sql(table: Table) -> String {
    format!(
        "SELECT {} FROM {} ORDER BY {}",
        column_names(table),
        table.name,
        table.order_by
    )
}

fn insert_sql(table: Table) -> String {
    let placeholders = (1..=table.columns.len())
        .map(|index| format!("${index}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "INSERT INTO {}({}) VALUES({placeholders})",
        table.name,
        column_names(table)
    )
}

fn sqlite_cell(row: &rusqlite::Row<'_>, index: usize, kind: ColumnKind) -> rusqlite::Result<Cell> {
    Ok(match kind {
        ColumnKind::Text => Cell::Text(row.get(index)?),
        ColumnKind::Boolean => Cell::Boolean(row.get::<_, i64>(index)? != 0),
        ColumnKind::Integer => Cell::Integer(row.get(index)?),
        ColumnKind::Integer32 => Cell::Integer32(row.get(index)?),
        ColumnKind::NullableText => Cell::NullableText(row.get(index)?),
        ColumnKind::NullableInteger => Cell::NullableInteger(row.get(index)?),
    })
}

fn postgres_cell(
    row: &sqlx::postgres::PgRow,
    index: usize,
    kind: ColumnKind,
) -> Result<Cell, ControlError> {
    Ok(match kind {
        ColumnKind::Text => Cell::Text(row.try_get(index)?),
        ColumnKind::Boolean => Cell::Boolean(row.try_get(index)?),
        ColumnKind::Integer => Cell::Integer(row.try_get(index)?),
        ColumnKind::Integer32 => Cell::Integer32(row.try_get(index)?),
        ColumnKind::NullableText => Cell::NullableText(row.try_get(index)?),
        ColumnKind::NullableInteger => Cell::NullableInteger(row.try_get(index)?),
    })
}

fn row_fingerprint(table: Table, rows: &[Vec<Cell>]) -> Result<TableFingerprint, ControlError> {
    let content = rows
        .iter()
        .map(|row| {
            row.iter()
                .map(Cell::fingerprint_value)
                .collect::<Vec<_>>()
                .join("\u{1f}")
        })
        .collect::<Vec<_>>()
        .join("\u{1e}");
    let mut hasher = DefaultHasher::new();
    content.hash(&mut hasher);
    let rows =
        i64::try_from(rows.len()).map_err(|_| ControlError("copy_row_count_overflow".into()))?;
    Ok(TableFingerprint {
        table: table.name.into(),
        rows,
        hash: hasher.finish(),
    })
}

async fn sqlite_rows(source: &SqliteControl, table: Table) -> Result<Vec<Vec<Cell>>, ControlError> {
    source
        .call(move |connection| {
            let query = select_sql(table);
            let mut statement = connection.prepare(&query)?;
            let rows = statement.query_map([], |row| {
                table
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(index, column)| sqlite_cell(row, index, column.kind))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(ControlError::from)
        })
        .await
}

async fn postgres_rows(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    table: Table,
) -> Result<Vec<Vec<Cell>>, ControlError> {
    let rows = sqlx::query(&select_sql(table))
        .fetch_all(&mut **transaction)
        .await?;
    rows.iter()
        .map(|row| {
            table
                .columns
                .iter()
                .enumerate()
                .map(|(index, column)| postgres_cell(row, index, column.kind))
                .collect()
        })
        .collect()
}

async fn ensure_empty_target(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<(), ControlError> {
    for table in TABLES {
        if table.name == "session_epoch" {
            let baseline_row: bool = sqlx::query_scalar(
                "SELECT COUNT(*) = 1 AND COALESCE(BOOL_AND(id = 1 AND epoch = 0), FALSE) FROM session_epoch",
            )
            .fetch_one(&mut **transaction)
            .await?;
            if !baseline_row {
                return Err(ControlError("target_not_empty".into()));
            }
        } else if table.name == "roles" {
            let baseline_roles: bool = sqlx::query_scalar(
                "SELECT COUNT(*) = 2 AND COALESCE(BOOL_AND(id IN ('admin', 'user') AND name = id AND builtin AND created_at_ms = 0 AND updated_at_ms = 0), FALSE) FROM roles",
            )
            .fetch_one(&mut **transaction)
            .await?;
            if !baseline_roles {
                return Err(ControlError("target_not_empty".into()));
            }
        } else {
            let count: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {}", table.name))
                .fetch_one(&mut **transaction)
                .await?;
            if count != 0 {
                return Err(ControlError("target_not_empty".into()));
            }
        }
    }
    Ok(())
}

/// Refuse an existing control plane before the schema initialiser can create or
/// update anything, then open the new schema and copy the SQLite rows.
pub async fn cutover_to_postgres(
    config: &ControlConfig,
    source: &SqliteControl,
) -> Result<CutoverReport, ControlError> {
    let options = connect_options(config)?;
    let raw_pool = PgPoolOptions::new()
        .max_connections(8)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(options)
        .await
        .map_err(|_| {
            ControlError("control_connect_failed: cannot reach the target database".into())
        })?;
    let preflight = sqlx::query_scalar::<_, bool>("SELECT to_regclass('control_meta') IS NULL")
        .fetch_one(&raw_pool)
        .await;
    raw_pool.close().await;
    let target_is_empty = preflight
        .map_err(|_| ControlError("target_preflight_failed: cannot inspect control_meta".into()))?;
    if !target_is_empty {
        return Err(ControlError("target_not_empty".into()));
    }

    let target = PostgresControl::connect(config).await?;
    target.copy_from_sqlite(source).await
}

impl PostgresControl {
    /// Copy into this already-open, empty control plane in one transaction.
    pub async fn copy_from_sqlite(
        &self,
        source: &SqliteControl,
    ) -> Result<CutoverReport, ControlError> {
        let mut transaction = self.pool().begin().await?;
        ensure_empty_target(&mut transaction).await?;
        // Replace only the schema's default role rows with the source rows.
        sqlx::query("DELETE FROM roles WHERE id IN ('admin', 'user')")
            .execute(&mut *transaction)
            .await?;
        let mut fingerprints = Vec::with_capacity(TABLES.len());

        for table in TABLES {
            let source_rows = sqlite_rows(source, *table).await?;
            let expected = row_fingerprint(*table, &source_rows)?;

            if table.name == "session_epoch" {
                // The Postgres baseline inserts this default row; the source
                // value replaces it so its epoch survives the cutover.
                sqlx::query("DELETE FROM session_epoch WHERE id = 1 AND epoch = 0")
                    .execute(&mut *transaction)
                    .await?;
            }

            let insert = insert_sql(*table);
            for row in &source_rows {
                let mut query = sqlx::query(&insert);
                for cell in row {
                    query = match cell {
                        Cell::Text(value) => query.bind(value.as_str()),
                        Cell::Boolean(value) => query.bind(*value),
                        Cell::Integer(value) => query.bind(*value),
                        Cell::Integer32(value) => query.bind(*value),
                        Cell::NullableText(value) => query.bind(value.as_deref()),
                        Cell::NullableInteger(value) => query.bind(*value),
                    };
                }
                query.execute(&mut *transaction).await?;
            }

            let copied_rows = postgres_rows(&mut transaction, *table).await?;
            let actual = row_fingerprint(*table, &copied_rows)?;
            if actual.rows != expected.rows || actual.hash != expected.hash {
                return Err(ControlError(format!(
                    "copy_verification_failed: {}",
                    table.name
                )));
            }
            fingerprints.push(expected);
        }

        transaction.commit().await?;
        Ok(CutoverReport {
            tables: fingerprints,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Account, AuditEntry, ControlBackend, Node, Role, Session,
        provider_access::{AccountQuota, GlobalProvider},
    };
    use sqlx::{PgPool, Row, postgres::PgPoolOptions};

    async fn source_counts(source: &SqliteControl) -> Vec<i64> {
        source
            .call(|connection| {
                TABLES
                    .iter()
                    .map(|table| {
                        connection
                            .query_row(&format!("SELECT COUNT(*) FROM {}", table.name), [], |row| {
                                row.get(0)
                            })
                            .map_err(ControlError::from)
                    })
                    .collect()
            })
            .await
            .unwrap()
    }

    async fn public_table_snapshot(pool: &PgPool) -> Vec<(String, Option<i64>)> {
        let names = [
            "control_meta",
            "roles",
            "accounts",
            "sessions",
            "server_settings",
            "audit_log",
            "global_providers",
            "provider_grants",
            "account_quotas",
            "account_schedule",
            "session_epoch",
            "rate_buckets",
            "stream_leases",
            "nodes",
            "account_placement",
            "account_move",
        ];
        let mut snapshot = Vec::with_capacity(names.len());
        for name in names {
            let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
                .bind(name)
                .fetch_one(pool)
                .await
                .unwrap();
            let count = if exists {
                Some(
                    sqlx::query_scalar::<_, i64>(&format!("SELECT COUNT(*) FROM {name}"))
                        .fetch_one(pool)
                        .await
                        .unwrap(),
                )
            } else {
                None
            };
            snapshot.push((name.to_owned(), count));
        }
        snapshot
    }

    #[tokio::test]
    async fn copying_a_fixture_verifies_every_table_and_the_rows_round_trip() {
        let Some(target) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("Postgres is not configured");
            return;
        };
        let directory = tempfile::tempdir().unwrap();
        let source = SqliteControl::open_sync(directory.path().join("source.sqlite")).unwrap();
        let now = 1_700_000_000_000_i64;

        source
            .create_role(
                Role {
                    id: "copy-role".into(),
                    name: "copy-role".into(),
                    builtin: false,
                    permissions: vec!["chat.use".into()],
                    created_at_ms: now,
                    updated_at_ms: now + 1,
                    member_count: 0,
                },
                None,
                None,
            )
            .await
            .unwrap();
        let account = Account {
            id: "copy-account".into(),
            username: "copy-user".into(),
            display_name: "Copy User".into(),
            password_hash: "password-hash-for-copy-test".into(),
            role: "user".into(),
            role_id: "copy-role".into(),
            state: "active".into(),
            data_root: directory
                .path()
                .join("accounts")
                .join("copy-account")
                .display()
                .to_string(),
            disabled_at_ms: None,
            must_change_password: true,
            created_at_ms: now,
            updated_at_ms: now + 2,
            last_login_at_ms: Some(now + 3),
        };
        source.insert_account(&account).await.unwrap();
        source
            .insert_session(&Session {
                id: "copy-session".into(),
                account_id: account.id.clone(),
                token_hash: "session-token-hash-for-copy-test".into(),
                created_at_ms: now + 4,
                last_seen_at_ms: now + 5,
                expires_at_ms: now + 60_000,
                revoked_at_ms: None,
                user_agent: Some("copy-fixture-agent".into()),
                source_addr: Some("192.0.2.33".into()),
            })
            .await
            .unwrap();
        source
            .set_server_setting("copy-fixture", "copied")
            .await
            .unwrap();
        source
            .append_audit(AuditEntry {
                id: "copy-audit".into(),
                actor_account_id: Some(account.id.clone()),
                action: "copy.fixture".into(),
                target: Some("copy-target".into()),
                result: "success".into(),
                detail_json: Some("{}".into()),
                source_addr: Some("192.0.2.33".into()),
                created_at_ms: now + 6,
            })
            .await
            .unwrap();
        source
            .save_global_provider(
                GlobalProvider {
                    id: "copy-provider".into(),
                    name: "copy-provider".into(),
                    kind: "openai".into(),
                    base_url: "https://provider.example.test".into(),
                    discovery_url: Some("https://provider.example.test/models".into()),
                    enabled: false,
                    created_by: Some(account.id.clone()),
                    created_at_ms: now + 7,
                    updated_at_ms: now + 8,
                },
                None,
                None,
            )
            .await
            .unwrap();
        source
            .create_provider_grant("copy-provider", "account", &account.id, None, None, now + 9)
            .await
            .unwrap();
        source
            .set_account_quota(
                &account.id,
                AccountQuota {
                    global_daily_token_budget: Some(7_000),
                    storage_bytes: Some(8_000),
                    coding_workspaces: Some(2),
                },
                None,
                None,
                now + 10,
            )
            .await
            .unwrap();
        source.bump_session_epoch().await.unwrap();
        source
            .charge_rate_bucket("copy-rate-bucket", 60, 4, now + 11)
            .await
            .unwrap();
        assert!(
            source
                .acquire_stream_lease(&account.id, "copy-node", 2, now + 60_000, now + 12,)
                .await
                .unwrap()
        );
        // The node registry, the placement and the move journal are part of
        // the shared shape, so the cutover has to carry them too.
        source
            .register_node(&Node {
                node_id: "copy-node".into(),
                endpoint: "http://127.0.0.1:8080/copy-node".into(),
                node_role: "content".into(),
                generation: 1,
                capacity_runtimes: 32,
                capacity_streams: 16,
                open_runtimes: 1,
                active_streams: 1,
                state: "ready".into(),
                heartbeat_at_ms: now + 13,
                release: "copy-fixture".into(),
            })
            .await
            .unwrap();
        source
            .place_account(&account.id, "copy-node", None, now + 14)
            .await
            .unwrap();
        assert!(
            source
                .begin_move(&account.id, "copy-node", "copy-node-two", now + 15)
                .await
                .unwrap()
        );

        let expected_counts = source_counts(&source).await;
        assert!(expected_counts.iter().all(|count| *count > 0));
        let report = target.control.copy_from_sqlite(&source).await.unwrap();
        assert_eq!(report.tables.len(), TABLES.len());
        for ((fingerprint, count), table) in report
            .tables
            .iter()
            .zip(expected_counts.iter())
            .zip(TABLES.iter())
        {
            assert_eq!(fingerprint.table, table.name);
            assert_eq!(fingerprint.rows, *count, "{}", table.name);
        }
        assert!(!format!("{report:?}").contains(&account.password_hash));

        let copied_account = sqlx::query(
            "SELECT username, password_hash, must_change_password, role_id, data_root FROM accounts WHERE id = $1",
        )
        .bind(&account.id)
        .fetch_one(target.control.pool())
        .await
        .unwrap();
        assert_eq!(
            copied_account.get::<String, _>("username"),
            account.username
        );
        assert_eq!(
            copied_account.get::<String, _>("password_hash"),
            account.password_hash
        );
        assert!(copied_account.get::<bool, _>("must_change_password"));
        assert_eq!(copied_account.get::<String, _>("role_id"), account.role_id);
        assert_eq!(
            copied_account.get::<String, _>("data_root"),
            account.data_root
        );

        let copied_session = sqlx::query(
            "SELECT account_id, token_hash, user_agent, source_addr FROM sessions WHERE id = $1",
        )
        .bind("copy-session")
        .fetch_one(target.control.pool())
        .await
        .unwrap();
        assert_eq!(copied_session.get::<String, _>("account_id"), account.id);
        assert_eq!(
            copied_session.get::<String, _>("token_hash"),
            "session-token-hash-for-copy-test"
        );
        assert_eq!(
            copied_session
                .get::<Option<String>, _>("user_agent")
                .as_deref(),
            Some("copy-fixture-agent")
        );
        assert_eq!(
            copied_session
                .get::<Option<String>, _>("source_addr")
                .as_deref(),
            Some("192.0.2.33")
        );
    }

    #[tokio::test]
    async fn a_non_empty_target_is_refused_before_anything_is_created() {
        let Some(dsn) = crate::postgres::tests::configured_dsn() else {
            crate::postgres::tests::skip("Postgres is not configured");
            return;
        };
        let directory = tempfile::tempdir().unwrap();
        let config = ControlConfig {
            backend: ControlBackend::Postgres,
            dsn: Some(dsn),
            password: std::env::var("EGGUI_CONTROL_PASSWORD").ok(),
            local_root: directory.path().to_path_buf(),
        };
        let options = connect_options(&config).unwrap();
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
        let default_schema: String = sqlx::query_scalar("SELECT current_schema()")
            .fetch_one(&pool)
            .await
            .unwrap();
        if default_schema != "public" {
            crate::postgres::tests::skip(
                "the test DSN does not use the shared public default schema; refusing to create control_meta",
            );
            pool.close().await;
            return;
        }
        let target_exists: bool =
            sqlx::query_scalar("SELECT to_regclass('control_meta') IS NOT NULL")
                .fetch_one(&pool)
                .await
                .unwrap();
        if !target_exists {
            crate::postgres::tests::skip(
                "public.control_meta is absent and creating it would pollute the shared test database",
            );
            pool.close().await;
            return;
        }

        let before = public_table_snapshot(&pool).await;
        let source = SqliteControl::open_sync(directory.path().join("source.sqlite")).unwrap();
        let error = cutover_to_postgres(&config, &source).await.unwrap_err();
        assert_eq!(error.0, "target_not_empty");
        assert_eq!(public_table_snapshot(&pool).await, before);
        pool.close().await;
    }
}
