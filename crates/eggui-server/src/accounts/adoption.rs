//! Hosting H002: the one-time adoption of an existing single-owner
//! install into the bootstrap account's data root.
//!
//! The copy never moves and never deletes the legacy files: the original
//! stays as the rollback until the owner removes it.

use std::path::{Path, PathBuf};

use eggui_control::ControlStore;

use super::paths::{AccountError, AccountPaths};

/// The server setting that records the adopted account. Its presence means
/// the adoption already ran and must not run twice.
pub const ADOPTED_ACCOUNT_SETTING: &str = "adopted_account";

/// The files and directories that belong to an account's content.
const CONTENT_FILES: &[&str] = &[
    "eggui.sqlite3",
    "providers.toml",
    "mcp.toml",
    "plugins.toml",
];
const CONTENT_DIRECTORIES: &[&str] = &["attachments", "coding", "library", "space", "exports"];

/// The tables whose row counts prove the copy carried the content.
const COUNTED_TABLES: &[&str] = &["conversations", "messages", "bots", "agents"];

/// What the adoption copied and proved.
#[derive(Debug, Clone)]
pub struct AdoptionReport {
    /// The account the legacy content now belongs to.
    pub account_id: String,
    /// The account root the content was copied into.
    pub root: PathBuf,
    /// The number of files copied.
    pub files: usize,
    /// The number of bytes copied.
    pub bytes: u64,
    /// The row counts of the counted tables, in the copied database.
    pub rows: Vec<(String, i64)>,
}

/// Copy the legacy content into the bootstrap account root.
///
/// It returns `None` when the adoption already ran. A verification failure
/// is an error and stops startup: an account that serves half the legacy
/// content is worse than a refusal.
pub async fn adopt_legacy_data(
    control: &ControlStore,
    legacy_root: &Path,
    config_root: &Path,
    account_id: &str,
    data_dir: &Path,
) -> Result<Option<AdoptionReport>, AccountError> {
    if control
        .server_setting(ADOPTED_ACCOUNT_SETTING)
        .await
        .map_err(|error| AccountError(format!("The control plane could not be read: {error}")))?
        .is_some()
    {
        return Ok(None);
    }
    let paths = AccountPaths::new(data_dir, account_id)?;
    paths.ensure()?;
    let legacy_database = legacy_root.join("eggui.sqlite3");
    if !legacy_database.is_file() {
        // Nothing to adopt: a fresh install.
        control
            .set_server_setting(ADOPTED_ACCOUNT_SETTING, account_id)
            .await
            .map_err(|error| {
                AccountError(format!("The control plane could not be written: {error}"))
            })?;
        return Ok(None);
    }

    let mut files = 0usize;
    let mut bytes = 0u64;
    for name in CONTENT_FILES {
        // The content database and the directories live in the data
        // directory; the provider and MCP files live in the config
        // directory. Both are copied into the account root.
        let data_source = legacy_root.join(name);
        let config_source = config_root.join(name);
        let source = if data_source.is_file() {
            data_source
        } else if config_source.is_file() {
            config_source
        } else {
            continue;
        };
        let size = copy_file(&source, &paths.root().join(name))?;
        files += 1;
        bytes += size;
    }
    for name in CONTENT_DIRECTORIES {
        let source = legacy_root.join(name);
        if !source.is_dir() {
            continue;
        }
        let (count, size) = copy_tree(&source, &paths.root().join(name))?;
        files += count;
        bytes += size;
    }

    // The copied database has to sit inside the account root. The guard
    // refuses a path that leaves it.
    let _ = paths.resolve_existing_within("eggui.sqlite3")?;
    let rows = count_rows(&paths.database())?;
    let legacy_rows = count_rows(&legacy_database)?;
    if rows != legacy_rows {
        return Err(AccountError(
            "The adopted account does not carry the legacy content; the legacy files were left untouched.".into(),
        ));
    }

    control
        .set_server_setting(ADOPTED_ACCOUNT_SETTING, account_id)
        .await
        .map_err(|error| {
            AccountError(format!("The control plane could not be written: {error}"))
        })?;
    Ok(Some(AdoptionReport {
        account_id: account_id.to_owned(),
        root: paths.root().to_path_buf(),
        files,
        bytes,
        rows,
    }))
}

/// The row counts of the counted tables.
fn count_rows(database: &Path) -> Result<Vec<(String, i64)>, AccountError> {
    let connection = rusqlite::Connection::open_with_flags(
        database,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| AccountError(format!("The account database could not be read: {error}")))?;
    let mut rows = Vec::new();
    for table in COUNTED_TABLES {
        let count: i64 = connection
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .map_err(|error| {
                AccountError(format!("The account database could not be read: {error}"))
            })?;
        rows.push(((*table).to_owned(), count));
    }
    Ok(rows)
}

/// Copy one file and keep it private.
fn copy_file(source: &Path, target: &Path) -> Result<u64, AccountError> {
    let size = std::fs::copy(source, target).map_err(|error| {
        AccountError(format!("The legacy content could not be copied: {error}"))
    })?;
    set_private_file(target)?;
    Ok(size)
}

/// Copy a directory tree and return the file count and the byte count.
fn copy_tree(source: &Path, target: &Path) -> Result<(usize, u64), AccountError> {
    std::fs::create_dir_all(target).map_err(|error| {
        AccountError(format!("The legacy content could not be copied: {error}"))
    })?;
    let mut files = 0usize;
    let mut bytes = 0u64;
    let entries = std::fs::read_dir(source).map_err(|error| {
        AccountError(format!("The legacy content could not be copied: {error}"))
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            AccountError(format!("The legacy content could not be copied: {error}"))
        })?;
        let source_path = entry.path();
        let target_path = target.join(entry.file_name());
        if source_path.is_dir() {
            let (count, size) = copy_tree(&source_path, &target_path)?;
            files += count;
            bytes += size;
        } else if source_path.is_file() {
            bytes += copy_file(&source_path, &target_path)?;
            files += 1;
        }
    }
    Ok((files, bytes))
}

/// Keep a copied file readable only by its owner.
fn set_private_file(path: &Path) -> Result<(), AccountError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(
            |error| AccountError(format!("The adopted file could not be secured: {error}")),
        )?;
    }
    Ok(())
}
