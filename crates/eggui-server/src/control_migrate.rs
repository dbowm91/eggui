//! Planning and rollback evidence for the control-plane cutover.
//!
//! The copy itself belongs to `eggui-control`, which owns both dialects and
//! the Postgres transaction: this module decides what may be copied, writes
//! the receipt and flips the configuration. The source SQLite file is opened
//! once, for the last time, and is then retained unchanged as the rollback
//! target for one release.

use std::{
    collections::{BTreeMap, hash_map::DefaultHasher},
    fs::{self, File, OpenOptions},
    hash::{Hash, Hasher},
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use eggui_control::{
    CONTROL_SCHEMA_VERSION, ControlBackend, ControlConfig, ControlError, ControlStore,
    SqliteControl, cutover_to_postgres,
};
use fs2::FileExt;
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use serde::{Deserialize, Serialize};

const TABLES: &[TableSpec] = &[
    TableSpec {
        name: "roles",
        columns: &[
            "id",
            "name",
            "builtin",
            "permissions_json",
            "created_at_ms",
            "updated_at_ms",
        ],
        order_by: "id",
    },
    TableSpec {
        name: "accounts",
        columns: &[
            "id",
            "username",
            "display_name",
            "password_hash",
            "state",
            "must_change_password",
            "created_at_ms",
            "updated_at_ms",
            "last_login_at_ms",
            "data_root",
            "disabled_at_ms",
            "role_id",
            "content_schema_version",
            "content_checked_at_ms",
        ],
        order_by: "id",
    },
    TableSpec {
        name: "sessions",
        columns: &[
            "id",
            "account_id",
            "token_hash",
            "created_at_ms",
            "last_seen_at_ms",
            "expires_at_ms",
            "revoked_at_ms",
            "user_agent",
            "source_addr",
        ],
        order_by: "id",
    },
    TableSpec {
        name: "server_settings",
        columns: &["key", "value"],
        order_by: "key",
    },
    TableSpec {
        name: "audit_log",
        columns: &[
            "id",
            "actor_account_id",
            "action",
            "target",
            "result",
            "detail_json",
            "source_addr",
            "created_at_ms",
        ],
        order_by: "id",
    },
    TableSpec {
        name: "global_providers",
        columns: &[
            "id",
            "name",
            "kind",
            "base_url",
            "discovery_url",
            "enabled",
            "created_by",
            "created_at_ms",
            "updated_at_ms",
        ],
        order_by: "id",
    },
    TableSpec {
        name: "provider_grants",
        columns: &[
            "id",
            "provider_id",
            "subject_type",
            "subject_id",
            "created_at_ms",
        ],
        order_by: "id",
    },
    TableSpec {
        name: "account_quotas",
        columns: &[
            "account_id",
            "global_daily_token_budget",
            "storage_bytes",
            "coding_workspaces",
            "updated_at_ms",
        ],
        order_by: "account_id",
    },
    TableSpec {
        name: "account_schedule",
        columns: &[
            "account_id",
            "kind",
            "next_at_ms",
            "lease_owner",
            "lease_until_ms",
            "updated_at_ms",
        ],
        order_by: "account_id, kind",
    },
    TableSpec {
        name: "session_epoch",
        columns: &["id", "epoch"],
        order_by: "id",
    },
    TableSpec {
        name: "rate_buckets",
        columns: &["key", "refilled_at_ms", "tokens_milli", "updated_at_ms"],
        order_by: "key",
    },
    TableSpec {
        name: "stream_leases",
        columns: &["account_id", "node_id", "count", "expires_at_ms"],
        order_by: "account_id, node_id",
    },
];

#[derive(Clone, Copy)]
struct TableSpec {
    name: &'static str,
    columns: &'static [&'static str],
    order_by: &'static str,
}

/// A 64-bit content fingerprint, not a cryptographic digest or a detector of
/// deliberate forgery. The receipt pairs it with the source file's byte length
/// and modification time as practical rollback evidence.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct TableFingerprint {
    row_count: u64,
    content_hash: String,
}

#[derive(Debug, Clone)]
struct SourceSnapshot {
    source_path: PathBuf,
    source_byte_length: u64,
    source_mtime_unix_ms: u64,
    pragma_user_version: i64,
    tables: BTreeMap<String, TableFingerprint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MigrationReceipt {
    source_path: String,
    source_byte_length: u64,
    source_mtime_unix_ms: u64,
    pragma_user_version: i64,
    tables: BTreeMap<String, TableFingerprint>,
    /// The rows the verified copy reports per table. It is the copy's own
    /// count, kept beside the source's fingerprint so a reader can see that
    /// the two agree without re-reading the target.
    #[serde(default)]
    copied_rows: BTreeMap<String, u64>,
    target_redacted_dsn: String,
    timestamp_unix_ms: u64,
    rollback_instructions: String,
}

/// Acquire the same exclusive data-directory barrier used by the server.
fn lock_data_dir(data_dir: &Path) -> Result<File, ControlError> {
    fs::create_dir_all(data_dir).map_err(|error| {
        ControlError(format!(
            "data_dir_in_use: the data directory could not be prepared: {error}"
        ))
    })?;
    let lock = crate::local_ops::server_lock(data_dir).map_err(|_| {
        ControlError("data_dir_in_use: the data directory could not be locked.".into())
    })?;
    FileExt::try_lock_exclusive(&lock).map_err(|_| {
        ControlError("data_dir_in_use: stop the server before migrating the control plane.".into())
    })?;
    Ok(lock)
}

/// Copy the SQLite control plane into Postgres and, on request, switch to it.
///
/// The copy runs in one Postgres transaction that refuses a non-empty target,
/// and the receipt records the source fingerprint before `--flip` writes the
/// configuration. A failure before the receipt leaves SQLite in place.
pub async fn migrate_to_postgres(
    data_dir: &Path,
    config_dir: &Path,
    dsn: Option<&str>,
    flip: bool,
) -> Result<(), ControlError> {
    let _data_lock = lock_data_dir(data_dir)?;
    let source_path = data_dir.join("control.sqlite3");
    let snapshot = plan_source(&source_path).await?;
    let target = resolve_target(data_dir, config_dir, dsn)?;
    if target.backend != ControlBackend::Postgres {
        return Err(ControlError(
            "control_migrate_target_not_postgres: choose --dsn or set EGGUI_CONTROL_BACKEND=postgres.".into(),
        ));
    }
    let target_dsn = target.dsn.as_deref().ok_or_else(|| {
        ControlError("control_dsn_missing: a Postgres cutover needs a connection string.".into())
    })?;
    // The copy reads the retained SQLite file itself; the plan above only
    // proves the file is at the schema this binary understands.
    let source = SqliteControl::open_sync(snapshot.source_path.clone())
        .map_err(|error| ControlError(format!("control_source_unreadable: {error}")))?;
    let report = cutover_to_postgres(&target, &source).await?;
    let receipt = write_receipt(data_dir, &snapshot, target_dsn, &report)?;
    println!(
        "ok  copied {} tables into the Postgres control plane; receipt {}",
        report.tables.len(),
        receipt.display()
    );
    if flip {
        let path = write_control_env(config_dir, target_dsn)?;
        println!(
            "ok  {} now names the Postgres control plane; restart the server to use it.",
            path.display()
        );
    } else {
        println!(
            "The Postgres control plane holds a verified copy. To switch to it, set {}=postgres and {} to that connection string, or re-run with --flip. SQLite stays the rollback target for one release.",
            ControlConfig::BACKEND_ENV,
            ControlConfig::DSN_ENV
        );
    }
    Ok(())
}

/// Check that a retained source still matches its receipt before rollback.
pub fn rollback_check(
    data_dir: &Path,
    config_dir: &Path,
    receipt_path: Option<&Path>,
) -> Result<(), ControlError> {
    let receipt_path = match receipt_path {
        Some(path) => path.to_path_buf(),
        None => newest_receipt(data_dir)?,
    };
    let contents = fs::read(&receipt_path).map_err(|error| {
        ControlError(format!(
            "control_receipt_unreadable: cannot read {}: {error}",
            receipt_path.display()
        ))
    })?;
    let receipt: MigrationReceipt = serde_json::from_slice(&contents).map_err(|error| {
        ControlError(format!(
            "control_receipt_invalid: {}: {error}",
            receipt_path.display()
        ))
    })?;
    let source_path = PathBuf::from(&receipt.source_path);
    let current = match source_snapshot(&source_path) {
        Ok(snapshot) => snapshot,
        Err(_) => {
            return Err(ControlError(
                "rollback_source_changed: the retained SQLite control file is missing or unreadable.".into(),
            ));
        }
    };
    if current.source_byte_length != receipt.source_byte_length
        || current.source_mtime_unix_ms != receipt.source_mtime_unix_ms
        || current.pragma_user_version != receipt.pragma_user_version
        || current.tables != receipt.tables
    {
        return Err(ControlError(
            "rollback_source_changed: the retained SQLite control file no longer matches its migration receipt.".into(),
        ));
    }
    let config_file = config_dir.join(ControlConfig::CONTROL_ENV_FILE);
    println!(
        "ok  rollback source matches {}\nTo return to SQLite, set EGGUI_CONTROL_BACKEND=sqlite, or remove {}. Writes made after the cutover are lost by rolling back, by design.",
        receipt_path.display(),
        config_file.display()
    );
    Ok(())
}

async fn plan_source(source_path: &Path) -> Result<SourceSnapshot, ControlError> {
    if !source_path.is_file() {
        return Err(ControlError(format!(
            "control_source_missing: {} does not exist; create the SQLite control plane before migrating.",
            source_path.display()
        )));
    }
    // Opening through the public store applies schema 5 -> 6 first; after this
    // call the source file is retained unchanged for the rollback window.
    let source = ControlStore::open_sync(source_path)
        .map_err(|error| ControlError(format!("control_source_unreadable: {error}")))?;
    let schema_version = source.schema_version().await?;
    if schema_version != CONTROL_SCHEMA_VERSION {
        return Err(ControlError(format!(
            "control_source_schema_invalid: SQLite control schema is {schema_version}, expected {CONTROL_SCHEMA_VERSION}."
        )));
    }
    drop(source);
    let snapshot = source_snapshot(source_path)?;
    if snapshot.pragma_user_version != CONTROL_SCHEMA_VERSION {
        return Err(ControlError(format!(
            "control_source_schema_invalid: SQLite PRAGMA user_version is {}, expected {CONTROL_SCHEMA_VERSION}.",
            snapshot.pragma_user_version
        )));
    }
    Ok(snapshot)
}

fn source_snapshot(source_path: &Path) -> Result<SourceSnapshot, ControlError> {
    if !source_path.is_file() {
        return Err(ControlError(
            "control_source_missing: the SQLite control file is missing.".into(),
        ));
    }
    let canonical_path = fs::canonicalize(source_path)
        .map_err(|error| ControlError(format!("control_source_unreadable: {error}")))?;
    let connection = Connection::open_with_flags(
        &canonical_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let pragma_user_version =
        connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let mut tables = BTreeMap::new();
    for table in TABLES {
        tables.insert(
            table.name.to_owned(),
            table_fingerprint(&connection, table)?,
        );
    }
    let metadata = fs::metadata(&canonical_path).map_err(|error| {
        ControlError(format!(
            "control_source_unreadable: cannot stat source: {error}"
        ))
    })?;
    let source_mtime_unix_ms = metadata
        .modified()
        .map_err(|error| {
            ControlError(format!(
                "control_source_unreadable: cannot read source mtime: {error}"
            ))
        })?
        .duration_since(UNIX_EPOCH)
        .map_err(|error| {
            ControlError(format!(
                "control_source_unreadable: invalid source mtime: {error}"
            ))
        })?
        .as_millis()
        .try_into()
        .map_err(|_| {
            ControlError("control_source_unreadable: source mtime is out of range.".into())
        })?;
    Ok(SourceSnapshot {
        source_path: canonical_path,
        source_byte_length: metadata.len(),
        source_mtime_unix_ms,
        pragma_user_version,
        tables,
    })
}

fn table_fingerprint(
    connection: &Connection,
    table: &TableSpec,
) -> Result<TableFingerprint, ControlError> {
    let columns = table.columns.join(", ");
    let query = format!(
        "SELECT {columns} FROM {} ORDER BY {}",
        table.name, table.order_by
    );
    let mut statement = connection.prepare(&query)?;
    let mut rows = statement.query([])?;
    let mut canonical_rows = Vec::new();
    while let Some(row) = rows.next()? {
        let mut values = Vec::with_capacity(table.columns.len());
        for (index, column) in table.columns.iter().enumerate() {
            values.push(sqlite_value_string(row.get_ref(index)?, column));
        }
        canonical_rows.push(values.join("\u{1f}"));
    }
    let content = canonical_rows.join("\u{1e}");
    let mut hasher = DefaultHasher::new();
    content.hash(&mut hasher);
    Ok(TableFingerprint {
        row_count: canonical_rows.len() as u64,
        content_hash: format!("{:016x}", hasher.finish()),
    })
}

fn sqlite_value_string(value: ValueRef<'_>, column: &str) -> String {
    match value {
        ValueRef::Null => "NULL".to_owned(),
        ValueRef::Integer(number)
            if matches!(column, "builtin" | "must_change_password" | "enabled") =>
        {
            (number != 0).to_string()
        }
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => number.to_string(),
        ValueRef::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        ValueRef::Blob(bytes) => {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            let mut encoded = String::from("0x");
            for byte in bytes {
                encoded.push(HEX[(byte >> 4) as usize] as char);
                encoded.push(HEX[(byte & 0x0f) as usize] as char);
            }
            encoded
        }
    }
}

fn write_receipt(
    data_dir: &Path,
    snapshot: &SourceSnapshot,
    target_dsn: &str,
    report: &eggui_control::CutoverReport,
) -> Result<PathBuf, ControlError> {
    let timestamp_unix_ms = now_unix_ms()?;
    let copied_rows = report
        .tables
        .iter()
        .map(|table| (table.table.clone(), table.rows as u64))
        .collect();
    let receipt = MigrationReceipt {
        source_path: snapshot.source_path.to_string_lossy().into_owned(),
        source_byte_length: snapshot.source_byte_length,
        source_mtime_unix_ms: snapshot.source_mtime_unix_ms,
        pragma_user_version: snapshot.pragma_user_version,
        tables: snapshot.tables.clone(),
        copied_rows,
        target_redacted_dsn: redact_dsn(target_dsn),
        timestamp_unix_ms,
        rollback_instructions: format!(
            "Set EGGUI_CONTROL_BACKEND=sqlite, or remove {}. Writes made after the cutover are lost by rolling back, by design.",
            ControlConfig::CONTROL_ENV_FILE
        ),
    };
    let bytes = serde_json::to_vec_pretty(&receipt)
        .map_err(|error| ControlError(format!("control_receipt_write_failed: {error}")))?;
    let path = data_dir.join(format!("control-migrate-{timestamp_unix_ms}.json"));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path).map_err(|error| {
        ControlError(format!(
            "control_receipt_write_failed: cannot create {}: {error}",
            path.display()
        ))
    })?;
    file.write_all(&bytes).map_err(|error| {
        ControlError(format!(
            "control_receipt_write_failed: cannot write {}: {error}",
            path.display()
        ))
    })?;
    file.sync_all().map_err(|error| {
        ControlError(format!(
            "control_receipt_write_failed: cannot sync {}: {error}",
            path.display()
        ))
    })?;
    println!("{}", String::from_utf8_lossy(&bytes));
    Ok(path)
}

/// Write the backend switch the server reads, so the next start uses Postgres.
///
/// The file holds no password: `--dsn` is already refused when it carries
/// one, and the password stays in `EGGUI_CONTROL_PASSWORD`. An existing file
/// that names a different database is refused rather than replaced, because
/// overwriting it would move an installation without a receipt.
fn write_control_env(config_dir: &Path, dsn: &str) -> Result<PathBuf, ControlError> {
    let path = config_dir.join(ControlConfig::CONTROL_ENV_FILE);
    let contents = format!(
        "{}=postgres\n{}={dsn}\n",
        ControlConfig::BACKEND_ENV,
        ControlConfig::DSN_ENV
    );
    if path.exists() {
        let existing = fs::read_to_string(&path).map_err(|error| {
            ControlError(format!(
                "control_env_unreadable: cannot read {}: {error}",
                path.display()
            ))
        })?;
        if existing.trim() == contents.trim() {
            return Ok(path);
        }
        return Err(ControlError(format!(
            "control_env_conflict: {} already names a control plane; remedy: inspect it and re-run with the file removed",
            path.display()
        )));
    }
    fs::create_dir_all(config_dir).map_err(|error| {
        ControlError(format!(
            "control_env_write_failed: cannot create {}: {error}",
            config_dir.display()
        ))
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(config_dir, fs::Permissions::from_mode(0o700)).map_err(|error| {
            ControlError(format!(
                "control_env_write_failed: cannot make {} private: {error}",
                config_dir.display()
            ))
        })?;
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path).map_err(|error| {
        ControlError(format!(
            "control_env_write_failed: cannot create {}: {error}",
            path.display()
        ))
    })?;
    file.write_all(contents.as_bytes()).map_err(|error| {
        ControlError(format!(
            "control_env_write_failed: cannot write {}: {error}",
            path.display()
        ))
    })?;
    file.sync_all().map_err(|error| {
        ControlError(format!(
            "control_env_write_failed: cannot sync {}: {error}",
            path.display()
        ))
    })?;
    Ok(path)
}

fn newest_receipt(data_dir: &Path) -> Result<PathBuf, ControlError> {
    let entries = fs::read_dir(data_dir).map_err(|error| {
        ControlError(format!(
            "control_receipt_missing: cannot scan {}: {error}",
            data_dir.display()
        ))
    })?;
    let mut newest: Option<(u64, PathBuf)> = None;
    for entry in entries {
        let entry = entry.map_err(|error| {
            ControlError(format!(
                "control_receipt_unreadable: cannot inspect receipt: {error}"
            ))
        })?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some(timestamp) = name
            .strip_prefix("control-migrate-")
            .and_then(|name| name.strip_suffix(".json"))
            .and_then(|value| value.parse::<u64>().ok())
        else {
            continue;
        };
        if newest
            .as_ref()
            .is_none_or(|(current, _)| timestamp > *current)
        {
            newest = Some((timestamp, entry.path()));
        }
    }
    newest.map(|(_, path)| path).ok_or_else(|| {
        ControlError(format!(
            "control_receipt_missing: no control-migrate receipt exists in {}.",
            data_dir.display()
        ))
    })
}

fn resolve_target(
    data_dir: &Path,
    config_dir: &Path,
    dsn: Option<&str>,
) -> Result<ControlConfig, ControlError> {
    if let Some(dsn) = dsn {
        let supplied = dsn.to_owned();
        let is_file = Path::new(dsn).exists();
        let password = std::env::var(ControlConfig::PASSWORD_ENV).ok();
        return ControlConfig::resolve_with(data_dir, config_dir, |key| match key {
            ControlConfig::BACKEND_ENV => Some("postgres".into()),
            ControlConfig::DSN_ENV if !is_file => Some(supplied.clone()),
            ControlConfig::DSN_FILE_ENV if is_file => Some(supplied.clone()),
            ControlConfig::PASSWORD_ENV => password.clone(),
            _ => None,
        });
    }
    ControlConfig::resolve_in(data_dir, config_dir)
}

fn redact_dsn(dsn: &str) -> String {
    let mut redacted = dsn.to_owned();
    if let Some(scheme_end) = redacted.find("://") {
        let authority_start = scheme_end + 3;
        let authority_end = redacted[authority_start..]
            .find(['/', '?'])
            .map(|offset| authority_start + offset)
            .unwrap_or(redacted.len());
        let authority = &redacted[authority_start..authority_end];
        if let Some((userinfo, _host)) = authority.rsplit_once('@')
            && let Some((username, _password)) = userinfo.split_once(':')
        {
            let userinfo_end = authority_start + userinfo.len();
            let safe_userinfo = format!("{username}:<redacted>");
            redacted.replace_range(authority_start..userinfo_end, &safe_userinfo);
        }
    }
    loop {
        let lower = redacted.to_ascii_lowercase();
        let Some(key_end) = lower
            .find("password=")
            .map(|index| index + "password=".len())
        else {
            break;
        };
        let value_start = key_end;
        let first = redacted[value_start..].chars().next();
        let (replace_start, replace_end) = match first {
            Some(quote @ ('\'' | '"')) => {
                let inner_start = value_start + quote.len_utf8();
                let inner_end = redacted[inner_start..]
                    .find(quote)
                    .map(|offset| inner_start + offset)
                    .unwrap_or(redacted.len());
                (inner_start, inner_end)
            }
            _ => {
                let end = redacted[value_start..]
                    .find(|character: char| {
                        character.is_whitespace() || character == '&' || character == ';'
                    })
                    .map(|offset| value_start + offset)
                    .unwrap_or(redacted.len());
                (value_start, end)
            }
        };
        if replace_start == replace_end {
            break;
        }
        redacted.replace_range(replace_start..replace_end, "<redacted>");
    }
    redacted
}

fn now_unix_ms() -> Result<u64, ControlError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| ControlError(format!("control_clock_invalid: {error}")))?
        .as_millis()
        .try_into()
        .map_err(|_| ControlError("control_clock_invalid: timestamp is out of range.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ten_account_fixture() -> tempfile::TempDir {
        let directory = tempfile::tempdir().expect("a temporary fixture directory");
        let data_dir = directory.path().join("data");
        fs::create_dir_all(&data_dir).expect("the data directory is created");
        let source = data_dir.join("control.sqlite3");
        ControlStore::open_sync(&source).expect("the fixture control store opens");
        let connection = Connection::open(&source).expect("the fixture database opens");
        connection
            .execute("DELETE FROM roles", [])
            .expect("seed roles are removed");
        connection.execute(
            "INSERT INTO roles(id, name, builtin, permissions_json, created_at_ms, updated_at_ms) VALUES('fixture-role','fixture',0,'[]',1,1)",
            [],
        ).expect("the fixture role is inserted");
        connection.execute(
            "INSERT INTO global_providers(id, name, kind, base_url, discovery_url, enabled, created_by, created_at_ms, updated_at_ms) VALUES('fixture-provider','Fixture provider','openai-compatible','https://example.invalid/v1',NULL,1,NULL,1,1)",
            [],
        ).expect("the fixture provider is inserted");
        for index in 0..10 {
            let id = format!("account-{index:02}");
            connection.execute(
                "INSERT INTO accounts(id, username, display_name, password_hash, state, must_change_password, created_at_ms, updated_at_ms, last_login_at_ms, data_root, disabled_at_ms, role_id, content_schema_version, content_checked_at_ms) VALUES(?1,?1,?1,'fixture-hash','active',0,1,1,NULL,?2,NULL,'fixture-role',NULL,NULL)",
                rusqlite::params![id, format!("/fixture/{index:02}")],
            ).expect("the fixture account is inserted");
            connection.execute(
                "INSERT INTO sessions(id, account_id, token_hash, created_at_ms, last_seen_at_ms, expires_at_ms, revoked_at_ms, user_agent, source_addr) VALUES(?1,?2,?3,1,1,1000,NULL,'fixture-agent',NULL)",
                rusqlite::params![format!("session-{index:02}"), id, format!("token-{index:02}")],
            ).expect("the fixture session is inserted");
            connection.execute(
                "INSERT INTO provider_grants(id, provider_id, subject_type, subject_id, created_at_ms) VALUES(?1,'fixture-provider','account',?2,1)",
                rusqlite::params![format!("grant-{index:02}"), id],
            ).expect("the fixture grant is inserted");
            connection.execute(
                "INSERT INTO audit_log(id, actor_account_id, action, target, result, detail_json, source_addr, created_at_ms) VALUES(?1,?2,'fixture.action',NULL,'ok',NULL,NULL,1)",
                rusqlite::params![format!("audit-{index:02}"), id],
            ).expect("the fixture audit row is inserted");
            connection.execute(
                "INSERT INTO account_quotas(account_id, global_daily_token_budget, storage_bytes, coding_workspaces, updated_at_ms) VALUES(?1,100,200,3,1)",
                [&id],
            ).expect("the fixture quota is inserted");
        }
        connection
            .execute(
                "INSERT INTO server_settings(key, value) VALUES('fixture','ready')",
                [],
            )
            .expect("the fixture setting is inserted");
        directory
    }

    #[tokio::test]
    async fn a_ten_account_fixture_fingerprints_every_table() {
        let directory = ten_account_fixture();
        let source = directory.path().join("data/control.sqlite3");
        let snapshot = plan_source(&source)
            .await
            .expect("the SQLite plan is valid");
        assert_eq!(snapshot.tables.len(), TABLES.len());
        for name in [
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
        ] {
            assert!(snapshot.tables.contains_key(name), "missing table {name}");
        }
        assert_eq!(snapshot.tables["accounts"].row_count, 10);
        assert_eq!(snapshot.tables["sessions"].row_count, 10);
        assert_eq!(snapshot.tables["provider_grants"].row_count, 10);
        assert_eq!(snapshot.tables["audit_log"].row_count, 10);
        assert_eq!(snapshot.tables["account_quotas"].row_count, 10);
    }

    #[tokio::test]
    async fn the_receipt_names_every_table_and_rollback_check_matches_the_source() {
        let directory = ten_account_fixture();
        let data_dir = directory.path().join("data");
        let config_dir = directory.path().join("config");
        fs::create_dir_all(&config_dir).expect("the config directory is created");
        let source = data_dir.join("control.sqlite3");
        let snapshot = plan_source(&source)
            .await
            .expect("the SQLite plan is valid");
        // This test has no Postgres, so the report repeats the source's own
        // counts: it exercises the receipt and the rollback check, not the copy.
        let report = eggui_control::CutoverReport {
            tables: snapshot
                .tables
                .iter()
                .map(|(table, fingerprint)| eggui_control::TableFingerprint {
                    table: table.clone(),
                    rows: fingerprint.row_count as i64,
                    hash: 0,
                })
                .collect(),
        };
        let receipt_path = write_receipt(
            &data_dir,
            &snapshot,
            "postgres://eggui@localhost/control",
            &report,
        )
        .expect("the receipt is written");
        let receipt: MigrationReceipt =
            serde_json::from_slice(&fs::read(&receipt_path).expect("the receipt is readable"))
                .expect("the receipt parses");
        assert_eq!(receipt.tables.len(), TABLES.len());
        assert_eq!(receipt.copied_rows["accounts"], 10);
        assert_eq!(
            receipt.source_path,
            fs::canonicalize(&source)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        );
        rollback_check(&data_dir, &config_dir, Some(&receipt_path))
            .expect("the unchanged source passes rollback check");
        let connection = Connection::open(&source).expect("the fixture database reopens");
        connection
            .execute(
                "UPDATE server_settings SET value='changed' WHERE key='fixture'",
                [],
            )
            .expect("the source row changes");
        let error = rollback_check(&data_dir, &config_dir, Some(&receipt_path))
            .expect_err("a changed source must not pass rollback check");
        assert!(error.to_string().contains("rollback_source_changed"));
    }

    #[cfg(unix)]
    #[test]
    fn the_flip_writes_a_private_file_that_resolves_to_postgres() {
        use std::os::unix::fs::PermissionsExt;
        let directory = ten_account_fixture();
        let config_dir = directory.path().join("config");
        let dsn = "postgres://eggui@localhost/control";
        let path = write_control_env(&config_dir, dsn).expect("the flip writes the file");
        assert_eq!(
            path,
            config_dir.join(eggui_control::ControlConfig::CONTROL_ENV_FILE)
        );
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "mode {mode:04o}");
        let resolved = eggui_control::ControlConfig::resolve_with(
            directory.path().join("data").as_path(),
            &config_dir,
            |_| None,
        )
        .expect("the written file resolves");
        assert_eq!(resolved.backend, ControlBackend::Postgres);
        assert_eq!(resolved.dsn.as_deref(), Some(dsn));
        // The same flip twice is a no-op; a different database is refused.
        write_control_env(&config_dir, dsn).expect("an identical flip is a no-op");
        let error = write_control_env(&config_dir, "postgres://eggui@localhost/other")
            .expect_err("a different database must be refused");
        assert!(error.to_string().contains("control_env_conflict"));
    }

    #[tokio::test]
    async fn the_copy_refuses_a_server_that_holds_the_data_directory() {
        let directory = ten_account_fixture();
        let data_dir = directory.path().join("data");
        let config_dir = directory.path().join("config");
        let _held = lock_data_dir(&data_dir).expect("the test holds the server lock");
        let error = migrate_to_postgres(&data_dir, &config_dir, None, false)
            .await
            .expect_err("a live server lock must refuse the cutover");
        assert!(error.to_string().contains("data_dir_in_use"));
    }
}
