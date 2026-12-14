//! Transactional copy of the SQLite control plane into a fresh Postgres schema.
//!
//! The column declarations are explicit because SQLite stores booleans as
//! integers while Postgres requires booleans, and the source accounts table
//! retains a legacy role column that the target no longer has.

use std::{
    collections::{BTreeSet, hash_map::DefaultHasher},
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
    Table {
        name: "work_items",
        columns: &[
            column("id", ColumnKind::Text),
            column("kind", ColumnKind::Text),
            column("account_id", ColumnKind::Text),
            column("node_id", ColumnKind::Text),
            column("due_at_ms", ColumnKind::Integer),
            column("state", ColumnKind::Text),
            column("attempts", ColumnKind::Integer),
            column("lease_owner", ColumnKind::NullableText),
            column("lease_until_ms", ColumnKind::NullableInteger),
            column("payload_json", ColumnKind::NullableText),
            column("last_error", ColumnKind::NullableText),
            column("updated_at_ms", ColumnKind::Integer),
        ],
        order_by: "id",
    },
    Table {
        name: "account_lease",
        columns: &[
            column("account_id", ColumnKind::Text),
            column("owner", ColumnKind::Text),
            column("until_ms", ColumnKind::Integer),
        ],
        order_by: "account_id",
    },
    Table {
        name: "attachment_objects",
        columns: &[
            column("account_id", ColumnKind::Text),
            column("sha256", ColumnKind::Text),
            column("bytes", ColumnKind::Integer),
            column("backend", ColumnKind::Text),
            column("created_at_ms", ColumnKind::Integer),
        ],
        order_by: "account_id, sha256",
    },
];

/// Tables the Postgres target owns for schema bookkeeping rather than data.
///
/// They exist in the control schema but are not copied from SQLite, so the
/// completeness guard excludes exactly these names from the target catalogue.
const TARGET_BOOKKEEPING_TABLES: &[&str] = &["control_meta"];

fn declared_table_names() -> BTreeSet<&'static str> {
    TABLES.iter().map(|table| table.name).collect()
}

async fn sqlite_base_tables(source: &SqliteControl) -> Result<BTreeSet<String>, ControlError> {
    source
        .call(|connection| {
            let mut statement = connection.prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
            )?;
            let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<BTreeSet<_>, _>>()
                .map_err(ControlError::from)
        })
        .await
}

async fn postgres_base_tables(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<BTreeSet<String>, ControlError> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables WHERE table_type = 'BASE TABLE' AND table_schema = current_schema() AND table_schema NOT IN ('pg_catalog', 'information_schema') ORDER BY table_name",
    )
    .fetch_all(&mut **transaction)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|name| !TARGET_BOOKKEEPING_TABLES.contains(&name.as_str()))
        .collect())
}

fn verify_schema_coverage(
    source: &BTreeSet<String>,
    target: &BTreeSet<String>,
) -> Result<(), ControlError> {
    let declared = declared_table_names();
    let mut problems = Vec::new();
    for (side, actual) in [("source", source), ("target", target)] {
        let missing_from_list: Vec<&str> = actual
            .iter()
            .filter(|name| !declared.contains(name.as_str()))
            .map(String::as_str)
            .collect();
        let missing_from_schema: Vec<&str> = declared
            .iter()
            .filter(|name| !actual.contains(**name))
            .copied()
            .collect();
        if !missing_from_list.is_empty() || !missing_from_schema.is_empty() {
            problems.push(format!(
                "{side} schema has tables missing from the copy list {missing_from_list:?}; the copy list has tables missing from the {side} schema {missing_from_schema:?}"
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(ControlError(format!(
            "cutover_schema_mismatch: {}",
            problems.join("; ")
        )))
    }
}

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
        let source_tables = sqlite_base_tables(source).await?;
        let target_tables = postgres_base_tables(&mut transaction).await?;
        verify_schema_coverage(&source_tables, &target_tables)?;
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
    use std::collections::BTreeSet;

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
        source
            .call(|connection| {
                connection.execute_batch(
                    r#"INSERT INTO work_items(id, kind, account_id, node_id, due_at_ms, state, attempts, lease_owner, lease_until_ms, payload_json, last_error, updated_at_ms)
                           VALUES('copy-work-item', 'copy.kind', 'copy-account', 'copy-node', 1700000000100, 'queued', 1, 'copy-worker', 1700000060000, '{"copy":true}', NULL, 1700000000101);
                       INSERT INTO account_lease(account_id, owner, until_ms)
                           VALUES('copy-account', 'copy-worker', 1700000060000);
                       INSERT INTO attachment_objects(account_id, sha256, bytes, backend, created_at_ms)
                           VALUES('copy-account', 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb', 4321, 'local', 1700000000102);"#,
                )?;
                Ok(())
            })
            .await
            .unwrap();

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

    const SCHEMA_9_FIXTURE_SQL: &str = r#"
        DELETE FROM roles;
        INSERT INTO roles(id, name, builtin, permissions_json, created_at_ms, updated_at_ms)
            VALUES('fixture-role', 'fixture-role', 0, '["chat.use"]', 1700000000000, 1700000000001);
        UPDATE session_epoch SET epoch = 7 WHERE id = 1;
        INSERT INTO accounts(id, username, display_name, password_hash, state, must_change_password, created_at_ms, updated_at_ms, last_login_at_ms, data_root, disabled_at_ms, role_id, content_schema_version, content_checked_at_ms)
            VALUES('fixture-account', 'fixture-user', 'Fixture User', 'fixture-password-hash', 'active', 1, 1700000000000, 1700000000001, 1700000000002, '/fixture/account-00', NULL, 'fixture-role', 9, 1700000000003);
        INSERT INTO nodes(node_id, endpoint, node_role, generation, capacity_runtimes, capacity_streams, open_runtimes, active_streams, state, heartbeat_at_ms, release)
            VALUES('fixture-node', 'http://127.0.0.1:8080/fixture-node', 'content', 2, 32, 16, 1, 1, 'ready', 1700000000004, 'fixture-release');
        INSERT INTO account_placement(account_id, node_id, generation, state, updated_at_ms)
            VALUES('fixture-account', 'fixture-node', 2, 'ready', 1700000000005);
        INSERT INTO account_move(account_id, from_node, to_node, state, started_at_ms, verified_at_ms)
            VALUES('fixture-account', 'fixture-node-zero', 'fixture-node', 'verified', 1700000000006, 1700000000007);
        INSERT INTO sessions(id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr)
            VALUES('fixture-session', 'fixture-account', 'fixture-token-hash', 1700000000008, 1700000000009, 1700000060000, NULL, 'fixture-agent', '192.0.2.33');
        INSERT INTO server_settings(key, value) VALUES('fixture', 'ready');
        INSERT INTO audit_log(id, actor_account_id, action, target, result, detail_json, source_addr, created_at_ms)
            VALUES('fixture-audit', 'fixture-account', 'fixture.action', 'fixture-target', 'success', '{}', '192.0.2.33', 1700000000010);
        INSERT INTO global_providers(id, name, kind, base_url, discovery_url, enabled, created_by, created_at_ms, updated_at_ms)
            VALUES('fixture-provider', 'Fixture Provider', 'openai', 'https://provider.example.test', 'https://provider.example.test/models', 1, 'fixture-account', 1700000000011, 1700000000012);
        INSERT INTO provider_grants(id, provider_id, subject_type, subject_id, created_at_ms)
            VALUES('fixture-grant', 'fixture-provider', 'account', 'fixture-account', 1700000000013);
        INSERT INTO account_quotas(account_id, global_daily_token_budget, storage_bytes, coding_workspaces, updated_at_ms)
            VALUES('fixture-account', 7000, 8000, 2, 1700000000014);
        INSERT INTO account_schedule(account_id, kind, next_at_ms, lease_owner, lease_until_ms, updated_at_ms)
            VALUES('fixture-account', 'tasks', 1700000000015, 'fixture-scheduler', 1700000060000, 1700000000016);
        INSERT INTO rate_buckets(key, refilled_at_ms, tokens_milli, updated_at_ms)
            VALUES('fixture-bucket', 1700000000017, 1000, 1700000000018);
        INSERT INTO stream_leases(account_id, node_id, count, expires_at_ms)
            VALUES('fixture-account', 'fixture-node', 2, 1700000060000);
        INSERT INTO work_items(id, kind, account_id, node_id, due_at_ms, state, attempts, lease_owner, lease_until_ms, payload_json, last_error, updated_at_ms)
            VALUES('fixture-work-item', 'memory.refresh', 'fixture-account', 'fixture-node', 1700000000019, 'queued', 1, 'fixture-worker', 1700000060000, '{"fixture":true}', 'fixture-error', 1700000000020);
        INSERT INTO account_lease(account_id, owner, until_ms)
            VALUES('fixture-account', 'fixture-worker', 1700000060000);
        INSERT INTO attachment_objects(account_id, sha256, bytes, backend, created_at_ms)
            VALUES('fixture-account', 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 1234, 'local', 1700000000021);
    "#;

    async fn seed_schema_9_rows(source: &SqliteControl) {
        source
            .call(|connection| {
                connection.execute_batch(SCHEMA_9_FIXTURE_SQL)?;
                Ok(())
            })
            .await
            .expect("the schema-9 fixture rows are inserted");
    }

    fn sqlite_schema_tables(path: &std::path::Path) -> Vec<String> {
        let connection =
            rusqlite::Connection::open(path).expect("the fixture control database opens");
        let mut statement = connection
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
            )
            .expect("sqlite_master is readable");
        statement
            .query_map([], |row| row.get::<_, String>(0))
            .expect("schema tables are queryable")
            .collect::<Result<Vec<_>, _>>()
            .expect("schema tables are readable")
    }

    struct SchemaTable {
        name: String,
        columns: Vec<String>,
        order_by: String,
        fingerprint: TableFingerprint,
    }

    fn sqlite_value_fingerprint(value: rusqlite::types::Value, column: &str) -> String {
        let boolean = matches!(column, "builtin" | "must_change_password" | "enabled");
        match value {
            rusqlite::types::Value::Null => "<NULL>".to_owned(),
            rusqlite::types::Value::Integer(number) if boolean => (number != 0).to_string(),
            rusqlite::types::Value::Integer(number) => number.to_string(),
            rusqlite::types::Value::Real(number) => number.to_string(),
            rusqlite::types::Value::Text(value) => value,
            rusqlite::types::Value::Blob(bytes) => {
                let mut encoded = String::from("0x");
                for byte in bytes {
                    encoded.push_str(&format!("{byte:02x}"));
                }
                encoded
            }
        }
    }

    fn sqlite_schema_table(path: &std::path::Path, name: &str) -> SchemaTable {
        let connection =
            rusqlite::Connection::open(path).expect("the fixture control database opens");
        let mut statement = connection
            .prepare(&format!("PRAGMA table_info(\"{name}\")"))
            .expect("table_info is queryable");
        let info = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(1)?, row.get::<_, i64>(5)?))
            })
            .expect("table_info rows are queryable")
            .collect::<Result<Vec<_>, _>>()
            .expect("table_info rows are readable");
        let columns = info
            .iter()
            .map(|(column, _)| column.clone())
            .collect::<Vec<_>>();
        let mut primary_key = info
            .iter()
            .filter(|(_, position)| *position > 0)
            .map(|(column, position)| (*position, column.clone()))
            .collect::<Vec<_>>();
        primary_key.sort_by_key(|(position, _)| *position);
        let order_by = primary_key
            .iter()
            .map(|(_, column)| column.clone())
            .collect::<Vec<_>>()
            .join(", ");
        let select = columns
            .iter()
            .map(|column| format!("\"{column}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let order = order_by
            .split(',')
            .map(|column| format!("\"{}\"", column.trim()))
            .collect::<Vec<_>>()
            .join(", ");
        let query = format!("SELECT {select} FROM \"{name}\" ORDER BY {order}");
        let mut statement = connection
            .prepare(&query)
            .expect("the schema table is queryable");
        let mut rows = statement.query([]).expect("the schema rows are readable");
        let mut canonical_rows = Vec::new();
        while let Some(row) = rows.next().expect("a schema row is readable") {
            let mut values = Vec::with_capacity(columns.len());
            for (index, column) in columns.iter().enumerate() {
                let value: rusqlite::types::Value =
                    row.get(index).expect("a schema cell is readable");
                values.push(sqlite_value_fingerprint(value, column));
            }
            canonical_rows.push(values.join("\u{1f}"));
        }
        let content = canonical_rows.join("\u{1e}");
        let mut hasher = DefaultHasher::new();
        content.hash(&mut hasher);
        let fingerprint = TableFingerprint {
            table: name.to_owned(),
            rows: canonical_rows.len() as i64,
            hash: hasher.finish(),
        };
        SchemaTable {
            name: name.to_owned(),
            columns,
            order_by,
            fingerprint,
        }
    }

    async fn postgres_schema_fingerprint(pool: &PgPool, table: &SchemaTable) -> TableFingerprint {
        let select = table
            .columns
            .iter()
            .map(|column| format!("CAST(\"{column}\" AS TEXT)"))
            .collect::<Vec<_>>()
            .join(", ");
        let order_by = table
            .order_by
            .split(',')
            .map(|column| format!("\"{}\"", column.trim()))
            .collect::<Vec<_>>()
            .join(", ");
        let query = format!(
            "SELECT {select} FROM \"{}\" ORDER BY {order_by}",
            table.name
        );
        let rows = sqlx::query(&query)
            .fetch_all(pool)
            .await
            .expect("the target schema table is readable");
        let mut canonical_rows = Vec::with_capacity(rows.len());
        for row in rows {
            let mut values = Vec::with_capacity(table.columns.len());
            for index in 0..table.columns.len() {
                let value: Option<String> = row.try_get(index).expect("a cast text cell reads");
                values.push(value.unwrap_or_else(|| "<NULL>".into()));
            }
            canonical_rows.push(values.join("\u{1f}"));
        }
        let content = canonical_rows.join("\u{1e}");
        let mut hasher = DefaultHasher::new();
        content.hash(&mut hasher);
        TableFingerprint {
            table: table.name.clone(),
            rows: canonical_rows.len() as i64,
            hash: hasher.finish(),
        }
    }

    #[tokio::test]
    async fn cutover_copies_every_schema_9_table() {
        let Some(target) = crate::postgres::tests::isolated().await else {
            crate::postgres::tests::skip("Postgres is not configured");
            return;
        };
        let directory = tempfile::tempdir().unwrap();
        let source = SqliteControl::open_sync(directory.path().join("source.sqlite")).unwrap();
        seed_schema_9_rows(&source).await;
        let source_path = source.path().to_path_buf();
        let schema_tables = sqlite_schema_tables(&source_path);
        assert_eq!(
            schema_tables.len(),
            18,
            "schema 9 must have eighteen base tables: {schema_tables:?}"
        );
        for newer in [
            "nodes",
            "account_placement",
            "account_move",
            "work_items",
            "account_lease",
            "attachment_objects",
        ] {
            assert!(
                schema_tables.iter().any(|name| name == newer),
                "the schema-9 fixture lacks {newer}"
            );
        }
        let schema = schema_tables
            .iter()
            .map(|name| sqlite_schema_table(&source_path, name))
            .collect::<Vec<_>>();
        let schema_names = schema
            .iter()
            .map(|table| table.name.as_str())
            .collect::<BTreeSet<_>>();

        let report = target
            .control
            .copy_from_sqlite(&source)
            .await
            .expect("the schema-9 cutover succeeds");
        let mut mismatches = Vec::new();
        let declared_names = TABLES
            .iter()
            .map(|table| table.name)
            .collect::<BTreeSet<_>>();
        for table in &schema {
            if !declared_names.contains(table.name.as_str()) {
                mismatches.push(format!("copy list is missing schema table {}", table.name));
                continue;
            }
            let spec = TABLES
                .iter()
                .find(|spec| spec.name == table.name)
                .expect("the matching copy specification exists");
            let declared_columns = spec
                .columns
                .iter()
                .map(|column| column.name)
                .collect::<Vec<_>>();
            if declared_columns != table.columns.iter().map(String::as_str).collect::<Vec<_>>() {
                mismatches.push(format!(
                    "columns for {} differ: copy list {declared_columns:?}, schema {:?}",
                    table.name, table.columns
                ));
            }
            if spec.order_by != table.order_by {
                mismatches.push(format!(
                    "order_by for {} differs: copy list {:?}, schema {:?}",
                    table.name, spec.order_by, table.order_by
                ));
            }
        }
        for spec in TABLES {
            if !schema_names.contains(spec.name) {
                mismatches.push(format!(
                    "copy list names {} which is absent from the schema",
                    spec.name
                ));
            }
        }
        for table in &schema {
            if table.fingerprint.rows == 0 {
                mismatches.push(format!("the fixture did not seed {}", table.name));
            }
            let target_fingerprint =
                postgres_schema_fingerprint(target.control.pool(), table).await;
            if target_fingerprint != table.fingerprint {
                mismatches.push(format!(
                    "copied target {} differs from source: target rows {} hash {:016x}, source rows {} hash {:016x}",
                    table.name,
                    target_fingerprint.rows,
                    target_fingerprint.hash,
                    table.fingerprint.rows,
                    table.fingerprint.hash
                ));
            }
            match report
                .tables
                .iter()
                .find(|fingerprint| fingerprint.table == table.name)
            {
                Some(fingerprint) if *fingerprint == table.fingerprint => {}
                Some(fingerprint) => mismatches.push(format!(
                    "report fingerprint for {} differs: report rows {} hash {:016x}, source rows {} hash {:016x}",
                    table.name,
                    fingerprint.rows,
                    fingerprint.hash,
                    table.fingerprint.rows,
                    table.fingerprint.hash
                )),
                None => mismatches.push(format!(
                    "copy report is missing schema table {} (source had {} rows)",
                    table.name, table.fingerprint.rows
                )),
            }
        }
        for fingerprint in &report.tables {
            if !schema_names.contains(fingerprint.table.as_str()) {
                mismatches.push(format!(
                    "copy report names {} which is absent from the schema",
                    fingerprint.table
                ));
            }
        }
        assert!(
            mismatches.is_empty(),
            "schema-9 cutover coverage mismatch: {mismatches:#?}"
        );
        assert_eq!(report.tables.len(), schema.len());
        assert_eq!(
            report
                .tables
                .iter()
                .map(|fingerprint| fingerprint.table.as_str())
                .collect::<BTreeSet<_>>(),
            schema_names
        );
        target.close().await;
    }

    #[tokio::test]
    async fn cutover_refuses_a_target_non_empty_only_in_a_newer_table() {
        if crate::postgres::tests::configured_dsn().is_none() {
            crate::postgres::tests::skip("Postgres is not configured");
            return;
        }
        let fixtures = [
            (
                "work_items",
                "INSERT INTO work_items(id, kind, account_id, node_id, due_at_ms, state, updated_at_ms) VALUES('target-work-item', 'fixture', 'target-account', 'target-node', 1, 'queued', 1)",
            ),
            (
                "account_lease",
                "INSERT INTO account_lease(account_id, owner, until_ms) VALUES('target-account', 'target-owner', 1)",
            ),
            (
                "attachment_objects",
                "INSERT INTO attachment_objects(account_id, sha256, bytes, backend, created_at_ms) VALUES('target-account', 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 1, 'local', 1)",
            ),
        ];
        for (table, insert_sql) in fixtures {
            let Some(target) = crate::postgres::tests::isolated().await else {
                crate::postgres::tests::skip("Postgres is not configured");
                return;
            };
            sqlx::query(insert_sql)
                .execute(target.control.pool())
                .await
                .expect("the target fixture row inserts");
            let directory = tempfile::tempdir().unwrap();
            let source = SqliteControl::open_sync(directory.path().join("source.sqlite")).unwrap();
            let result = target.control.copy_from_sqlite(&source).await;
            let error = match result {
                Ok(_) => panic!("copy accepted a target that is non-empty only in {table}"),
                Err(error) => error,
            };
            assert_eq!(
                error.0, "target_not_empty",
                "a target non-empty only in {table} must be refused with target_not_empty"
            );
            let count: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}"))
                .fetch_one(target.control.pool())
                .await
                .unwrap();
            assert_eq!(count, 1, "the refusal must leave {table} untouched");
            target.close().await;
        }
    }

    #[tokio::test]
    async fn cutover_refuses_a_schema_table_missing_from_the_copy_list() {
        if crate::postgres::tests::configured_dsn().is_none() {
            crate::postgres::tests::skip("Postgres is not configured");
            return;
        }
        // A source base table outside the copy list must fail closed and name
        // the table before any row is copied.
        {
            let Some(target) = crate::postgres::tests::isolated().await else {
                crate::postgres::tests::skip("Postgres is not configured");
                return;
            };
            let directory = tempfile::tempdir().unwrap();
            let source = SqliteControl::open_sync(directory.path().join("source.sqlite")).unwrap();
            source
                .call(|connection| {
                    connection
                        .execute_batch("CREATE TABLE future_schema_table (id TEXT PRIMARY KEY)")?;
                    Ok(())
                })
                .await
                .unwrap();
            let result = target.control.copy_from_sqlite(&source).await;
            let error = match result {
                Ok(report) => panic!(
                    "copy accepted a source schema table missing from the copy list: future_schema_table ({report:?})"
                ),
                Err(error) => error,
            };
            assert!(
                error.0.contains("cutover_schema_mismatch"),
                "the guard must return a named schema-mismatch error: {error}"
            );
            assert!(
                error.0.contains("future_schema_table"),
                "the guard must name the unlisted source table: {error}"
            );
            let accounts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
                .fetch_one(target.control.pool())
                .await
                .unwrap();
            assert_eq!(accounts, 0, "the guard must fail before copying rows");
            target.close().await;
        }
        // A target base table outside the copy list must also fail closed.
        {
            let Some(target) = crate::postgres::tests::isolated().await else {
                crate::postgres::tests::skip("Postgres is not configured");
                return;
            };
            sqlx::query("CREATE TABLE future_target_table (id TEXT PRIMARY KEY)")
                .execute(target.control.pool())
                .await
                .unwrap();
            let directory = tempfile::tempdir().unwrap();
            let source = SqliteControl::open_sync(directory.path().join("source.sqlite")).unwrap();
            let result = target.control.copy_from_sqlite(&source).await;
            let error = match result {
                Ok(report) => panic!(
                    "copy accepted a target schema table missing from the copy list: future_target_table ({report:?})"
                ),
                Err(error) => error,
            };
            assert!(
                error.0.contains("cutover_schema_mismatch"),
                "the guard must return a named schema-mismatch error: {error}"
            );
            assert!(
                error.0.contains("future_target_table"),
                "the guard must name the unlisted target table: {error}"
            );
            target.close().await;
        }
        // A declared table absent from the source schema must fail closed too.
        {
            let Some(target) = crate::postgres::tests::isolated().await else {
                crate::postgres::tests::skip("Postgres is not configured");
                return;
            };
            let directory = tempfile::tempdir().unwrap();
            let source = SqliteControl::open_sync(directory.path().join("source.sqlite")).unwrap();
            source
                .call(|connection| {
                    connection.execute_batch("DROP TABLE attachment_objects")?;
                    Ok(())
                })
                .await
                .unwrap();
            let result = target.control.copy_from_sqlite(&source).await;
            let error = match result {
                Ok(report) => panic!(
                    "copy accepted a schema missing a declared copy table: attachment_objects ({report:?})"
                ),
                Err(error) => error,
            };
            assert!(
                error.0.contains("cutover_schema_mismatch"),
                "the guard must return a named schema-mismatch error: {error}"
            );
            assert!(
                error.0.contains("attachment_objects"),
                "the guard must name the declared table absent from the schema: {error}"
            );
            target.close().await;
        }
    }
}
