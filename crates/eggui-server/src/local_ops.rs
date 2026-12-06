use eggui_store::SCHEMA_VERSION;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use fs2::FileExt;
use rusqlite::{Connection, backup::Backup};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

const FORMAT_VERSION: u32 = 1;
const MAX_ARCHIVE_BYTES: u64 = 16 * 1024 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Manifest {
    format_version: u32,
    app_version: String,
    schema_version: i64,
    created_at_ms: i64,
    files: BTreeMap<String, FileRecord>,
}

#[derive(Serialize, Deserialize)]
struct FileRecord {
    size: u64,
    sha256: String,
}

pub fn server_lock(data_dir: &Path) -> Result<File, String> {
    open_lock(&control_lock_path(data_dir, "server"))
}

pub fn lock_attachments(data_dir: &Path, shared: bool) -> Result<File, String> {
    let file = open_lock(&control_lock_path(data_dir, "attachments"))?;
    if shared {
        file.lock_shared()
            .map_err(|_| "Could not lock attachment storage for backup.")?;
    } else {
        file.lock_exclusive()
            .map_err(|_| "Could not lock attachment storage.")?;
    }
    Ok(file)
}

/// Waits for the attachment barrier without blocking an async runtime worker.
pub async fn lock_attachments_async(data_dir: &Path, shared: bool) -> Result<File, String> {
    let file = open_lock(&control_lock_path(data_dir, "attachments"))?;
    let message = if shared {
        "Could not lock attachment storage for backup."
    } else {
        "Could not lock attachment storage."
    };
    loop {
        let result: std::io::Result<()> = if shared {
            FileExt::try_lock_shared(&file)
        } else {
            FileExt::try_lock_exclusive(&file)
        };
        match result {
            Ok(()) => return Ok(file),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Err(_) => return Err(message.into()),
        }
    }
}

pub fn backup(data_dir: &Path, archive_path: &Path) -> Result<(), String> {
    let data_meta =
        fs::symlink_metadata(data_dir).map_err(|_| "Local data directory was not found.")?;
    if data_meta.file_type().is_symlink() || !data_meta.is_dir() {
        return Err("Local data directory must be a real directory.".into());
    }
    let database = data_dir.join("eggui.sqlite3");
    if !database.is_file() {
        return Err(format!(
            "Conversation database was not found at {}.",
            database.display()
        ));
    }
    let parent = parent_or_dot(archive_path);
    fs::create_dir_all(parent).map_err(|_| "Backup destination directory could not be created.")?;
    if archive_path.exists() {
        return Err("Backup destination already exists; choose a new path.".into());
    }
    let _attachment_barrier = lock_attachments(data_dir, true)?;
    let token = Uuid::new_v4();
    let snapshot = parent.join(format!(".eggui-snapshot-{token}.sqlite3"));
    let temp_archive = parent.join(format!(".eggui-backup-{token}.tmp"));
    let result = (|| {
        let source = Connection::open_with_flags(
            &database,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|_| "Conversation database could not be opened for backup.")?;
        source
            .busy_timeout(Duration::from_secs(10))
            .map_err(|_| "Database busy timeout could not be set.")?;
        let mut destination =
            Connection::open(&snapshot).map_err(|_| "Database snapshot could not be created.")?;
        let backup = Backup::new(&source, &mut destination)
            .map_err(|_| "Consistent database snapshot could not be started.")?;
        backup
            .run_to_completion(128, Duration::from_millis(25), None)
            .map_err(|_| "Consistent database snapshot failed.")?;
        drop(backup);
        drop(destination);

        let snapshot_db = Connection::open_with_flags(
            &snapshot,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|_| "Database snapshot could not be verified.")?;
        let integrity: String = snapshot_db
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .map_err(|_| "Database integrity check failed.")?;
        if integrity != "ok" {
            return Err("Database integrity check failed.".into());
        }
        let schema_version: i64 = snapshot_db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|_| "Database schema version could not be read.")?;
        if schema_version > SCHEMA_VERSION {
            return Err("Database schema is newer than this EggUI backup tool supports.".into());
        }
        // Integration M015: MCP tool metadata is local approval state, exactly
        // like the 0600 `mcp.toml` that lives outside the archived data
        // directory. A restore therefore starts every tool quarantined and the
        // owner re-approves; no approval travels with an archive.
        let has_mcp_metadata: bool = snapshot_db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='mcp_tool_metadata')",
                [],
                |row| row.get(0),
            )
            .map_err(|_| "Database schema could not be inspected.")?;
        if has_mcp_metadata {
            // VACUUM rewrites the snapshot so the deleted rows do not linger in
            // free pages; the archive carries neither the table nor its bytes.
            snapshot_db
                .execute_batch("DELETE FROM mcp_tool_metadata; VACUUM;")
                .map_err(|_| "MCP metadata could not be removed from the snapshot.")?;
        }
        // Bot MCP grants and one-use approvals are machine-local capability
        // state. A restore starts them paused and requires the owner to grant
        // tools again; pending argument payloads are removed from free pages.
        let has_bot_mcp_state: bool = snapshot_db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='bot_mcp_tool_grants')",
                [],
                |row| row.get(0),
            )
            .map_err(|_| "Database schema could not be inspected.")?;
        if has_bot_mcp_state {
            snapshot_db
                .execute_batch("DELETE FROM bot_mcp_tool_grants; DELETE FROM bot_mcp_approvals; UPDATE bot_capability_settings SET capabilities_paused=1; VACUUM;")
                .map_err(|_| "Bot MCP capability state could not be removed from the snapshot.")?;
        }
        // A006: agent grants and the per-root MCP switch are also machine-local
        // capability state. A restored tree has no MCP grant and remains paused
        // until the owner explicitly designates access again.
        let has_agent_grants: bool = snapshot_db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='agent_grants')",
                [],
                |row| row.get(0),
            )
            .map_err(|_| "Database schema could not be inspected.")?;
        if has_agent_grants {
            snapshot_db
                .execute_batch("DELETE FROM agent_grants; UPDATE app_settings SET value='0' WHERE key GLOB 'mcp.agent_root.*.enabled'; INSERT OR REPLACE INTO app_settings(key,value) SELECT 'mcp.agent_root.' || id || '.enabled','0' FROM agents WHERE kind='main' AND parent_agent_id IS NULL; VACUUM;")
                .map_err(|_| "Agent MCP capability state could not be removed from the snapshot.")?;
        }
        let ids = referenced_ids(&snapshot_db)?;
        drop(snapshot_db);

        let mut payloads = BTreeMap::from([("eggui.sqlite3".to_owned(), snapshot.clone())]);
        for id in ids {
            if Uuid::parse_str(&id).is_err() {
                return Err("Database contains an invalid attachment reference.".into());
            }
            validate_attachment(data_dir, &id).map_err(|e| {
                format!("Referenced attachment {id} is invalid ({e}); backup was not published.")
            })?;
            for extension in ["blob", "json"] {
                let name = format!("{id}.{extension}");
                let path = data_dir.join("attachments").join(&name);
                payloads.insert(format!("attachments/{name}"), path);
            }
        }
        let files = payloads
            .iter()
            .map(|(name, path)| {
                let (size, sha256) = file_digest(path)?;
                Ok((name.clone(), FileRecord { size, sha256 }))
            })
            .collect::<Result<BTreeMap<_, _>, String>>()?;
        let manifest = Manifest {
            format_version: FORMAT_VERSION,
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            schema_version,
            created_at_ms: now_ms(),
            files,
        };

        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_archive)
            .map_err(|_| "Temporary backup archive could not be created.")?;
        set_private(&output)?;
        let encoder = GzEncoder::new(&mut output, Compression::default());
        let mut tar = tar::Builder::new(encoder);
        append_bytes(
            &mut tar,
            "manifest.json",
            &serde_json::to_vec_pretty(&manifest)
                .map_err(|_| "Backup manifest could not be encoded.")?,
        )?;
        for (name, path) in &payloads {
            let mut input =
                File::open(path).map_err(|_| "Backup input file could not be opened.")?;
            let size = input
                .metadata()
                .map_err(|_| "Backup input metadata could not be read.")?
                .len();
            let mut header = tar::Header::new_gnu();
            header.set_size(size);
            header.set_mode(0o600);
            header.set_cksum();
            tar.append_data(&mut header, name, &mut input)
                .map_err(|_| "Backup archive could not be written.")?;
        }
        tar.finish()
            .map_err(|_| "Backup archive could not be finalized.")?;
        tar.into_inner()
            .map_err(|_| "Backup archive could not be finalized.")?
            .finish()
            .map_err(|_| "Backup compression could not be finalized.")?;
        output
            .sync_all()
            .map_err(|_| "Backup archive could not be flushed to storage.")?;
        fs::hard_link(&temp_archive, archive_path)
            .map_err(|_| "Backup could not be atomically published (destination may exist).")?;
        if fs::remove_file(&temp_archive).is_err() {
            let _ = fs::remove_file(archive_path);
            return Err("Backup temporary link could not be removed.".into());
        }
        sync_directory(parent);
        Ok(())
    })();
    let _ = fs::remove_file(&snapshot);
    if result.is_err() {
        let _ = fs::remove_file(&temp_archive);
    }
    result
}

pub fn restore(archive_path: &Path, data_dir: &Path) -> Result<PathBuf, String> {
    let archive_meta =
        fs::symlink_metadata(archive_path).map_err(|_| "Backup archive could not be read.")?;
    if archive_meta.file_type().is_symlink() || !archive_meta.is_file() {
        return Err("Backup path must be a regular file.".into());
    }
    let parent = parent_or_dot(data_dir);
    fs::create_dir_all(parent).map_err(|_| "Restore parent directory could not be created.")?;
    let lock = server_lock(data_dir)?;
    lock.try_lock_exclusive()
        .map_err(|_| "EggUI is running against this data directory; stop it before restoring.")?;
    let stage = parent.join(format!(".eggui-restore-{}", Uuid::new_v4()));
    fs::create_dir(&stage).map_err(|_| "Restore staging directory could not be created.")?;
    set_private_dir(&stage)?;
    let result = (|| {
        extract_archive(archive_path, &stage)?;
        validate_staged(&stage)?;
        fs::remove_file(stage.join("manifest.json"))
            .map_err(|_| "Validated backup manifest could not be removed from restored data.")?;
        let rollback = parent.join(format!(".eggui-rollback-{}", Uuid::new_v4()));
        let had_target = data_dir.exists();
        if had_target {
            let meta = fs::symlink_metadata(data_dir)
                .map_err(|_| "Restore destination could not be inspected.")?;
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err("Restore destination must be a real directory.".into());
            }
            fs::rename(data_dir, &rollback)
                .map_err(|_| "Existing data could not be preserved before restore.")?;
        }
        if fs::rename(&stage, data_dir).is_err() {
            if had_target {
                let _ = fs::rename(&rollback, data_dir);
            }
            return Err(
                "Validated restore could not be installed; previous data was preserved.".into(),
            );
        }
        sync_directory(parent);
        if had_target {
            Ok(rollback)
        } else {
            Ok(PathBuf::new())
        }
    })();
    if stage.exists() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

pub fn doctor(data_dir: &Path, config_dir: &Path, bundled_assets: bool) -> Result<(), String> {
    let mut failures = Vec::new();
    check_dir(data_dir, "data directory", &mut failures);
    check_dir(config_dir, "config directory", &mut failures);
    if bundled_assets {
        println!("ok  compiled web assets are embedded in this binary");
    } else {
        failures.push("compiled web assets are missing from this binary".into());
    }
    let database = data_dir.join("eggui.sqlite3");
    if database.exists() {
        match Connection::open_with_flags(&database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) {
            Ok(connection) => {
                check_private_file(&database, &mut failures);
                match connection
                    .query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))
                {
                    Ok(result) if result == "ok" => println!("ok  database integrity"),
                    _ => failures.push("database integrity check failed".into()),
                }
                let version =
                    connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0));
                match &version {
                    Ok(version) if *version > SCHEMA_VERSION => {
                        failures.push("database schema is newer than this EggUI version".into())
                    }
                    Ok(version) if *version < SCHEMA_VERSION => println!(
                        "ok  database schema v{version}; supported migrations will run at startup"
                    ),
                    Ok(_) => {}
                    Err(_) => failures.push("database schema version could not be read".into()),
                }
                if version
                    .as_ref()
                    .is_ok_and(|version| (10..=SCHEMA_VERSION).contains(version))
                {
                    let memories: i64 = connection
                        .query_row("SELECT count(*) FROM memories", [], |row| row.get(0))
                        .unwrap_or(-1);
                    let jobs: i64 = connection
                        .query_row(
                            "SELECT count(*) FROM memory_jobs WHERE state IN ('queued','running','failed')",
                            [],
                            |row| row.get(0),
                        )
                        .unwrap_or(-1);
                    let indexed: i64 = connection
                        .query_row("SELECT count(*) FROM memory_fts", [], |row| row.get(0))
                        .unwrap_or(-1);
                    if memories < 0 || jobs < 0 {
                        failures.push("memory diagnostics could not be read".into());
                    } else {
                        println!(
                            "ok  {memories} memory item(s); {jobs} pending or failed extraction job(s)"
                        );
                        if memories != indexed {
                            failures.push(
                                "memory index is out of sync; rebuild it from Settings → Memory"
                                    .into(),
                            );
                        }
                    }
                }
                if version
                    .as_ref()
                    .is_ok_and(|version| (4..=SCHEMA_VERSION).contains(version))
                {
                    match referenced_ids(&connection) {
                        Ok(ids) => {
                            for id in ids {
                                match validate_attachment(data_dir, &id) {
                                    Ok(()) => println!("ok  attachment {id}"),
                                    Err(reason) => {
                                        failures.push(format!("attachment {id}: {reason}"))
                                    }
                                }
                            }
                        }
                        Err(_) => failures.push("attachment references could not be read".into()),
                    }
                }
            }
            Err(_) => failures.push("database could not be opened".into()),
        }
    } else {
        println!(
            "ok  first run; database will be created at {}",
            database.display()
        );
    }
    let providers = config_dir.join("providers.toml");
    if providers.exists() {
        check_private_file(&providers, &mut failures);
        match fs::read_to_string(&providers)
            .ok()
            .and_then(|text| toml::from_str::<toml::Value>(&text).ok())
        {
            Some(settings) => {
                let connections = settings
                    .get("connections")
                    .and_then(toml::Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                println!(
                    "ok  provider settings contain {} connection(s)",
                    connections.len()
                );
                for connection in connections {
                    if let Some(name) = connection.get("api_key_env").and_then(toml::Value::as_str)
                        && std::env::var_os(name).is_none()
                    {
                        eprintln!(
                            "warning  provider secret environment variable {name} is not set"
                        );
                    }
                }
            }
            None => failures.push("provider configuration is not valid TOML".into()),
        }
    } else {
        println!("ok  no provider configuration; add connections in the UI");
    }
    let endpoint = std::env::var("EGGUI_EGGSEARCH_URL").ok();
    if endpoint.as_deref().is_some_and(crate::is_disabled_endpoint) {
        println!("ok  optional Eggsearch integration is disabled");
    } else {
        let endpoint = crate::resolve_eggsearch_endpoint(endpoint.as_deref());
        match eggui_integrations::eggsearch::EggsearchClient::new(&endpoint) {
            Ok(_) => println!(
                "ok  optional Eggsearch endpoint has a valid loopback configuration ({endpoint})"
            ),
            Err(error) => failures.push(format!("Eggsearch configuration: {error}")),
        }
    }
    if failures.is_empty() {
        println!("EggUI doctor: all checks passed");
        Ok(())
    } else {
        for failure in failures {
            eprintln!("error  {failure}");
        }
        Err("EggUI doctor found problems; see the diagnostics above.".into())
    }
}

fn extract_archive(archive_path: &Path, stage: &Path) -> Result<(), String> {
    let file = File::open(archive_path).map_err(|_| "Backup archive could not be opened.")?;
    let mut archive = tar::Archive::new(GzDecoder::new(file));
    let entries = archive
        .entries()
        .map_err(|_| "Backup archive is malformed.")?;
    let mut total = 0_u64;
    let mut count = 0_usize;
    let mut seen = BTreeSet::new();
    for entry in entries {
        let mut entry = entry.map_err(|_| "Backup archive entry could not be read.")?;
        let path = entry
            .path()
            .map_err(|_| "Backup archive contains an invalid path.")?
            .into_owned();
        if path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err("Backup archive contains an unsafe path.".into());
        }
        let name = path.to_string_lossy().to_string();
        if name != "manifest.json"
            && name != "eggui.sqlite3"
            && !(name.starts_with("attachments/")
                && (name.ends_with(".blob") || name.ends_with(".json")))
        {
            return Err("Backup archive contains an unsupported file.".into());
        }
        if !seen.insert(name.clone()) {
            return Err("Backup archive contains a duplicate path.".into());
        }
        if !entry.header().entry_type().is_file() {
            return Err("Backup archive contains a non-file entry.".into());
        }
        total = total.saturating_add(entry.size());
        count += 1;
        if total > MAX_ARCHIVE_BYTES
            || count > 600
            || (name == "manifest.json" && entry.size() > 4 * 1024 * 1024)
        {
            return Err("Backup archive exceeds the restore limits.".into());
        }
        if !entry
            .unpack_in(stage)
            .map_err(|_| "Backup archive could not be extracted.")?
        {
            return Err("Backup archive path escaped its staging directory.".into());
        }
    }
    Ok(())
}

fn validate_staged(stage: &Path) -> Result<(), String> {
    let manifest: Manifest = serde_json::from_slice(
        &fs::read(stage.join("manifest.json")).map_err(|_| "Backup manifest is missing.")?,
    )
    .map_err(|_| "Backup manifest is invalid.")?;
    if manifest.format_version != FORMAT_VERSION || manifest.schema_version > SCHEMA_VERSION {
        return Err(
            "Backup format or database schema is not supported by this EggUI version.".into(),
        );
    }
    let expected: BTreeSet<String> = manifest.files.keys().cloned().collect();
    let mut actual = BTreeSet::from(["eggui.sqlite3".to_owned()]);
    let attachments = stage.join("attachments");
    if attachments.exists() {
        for entry in
            fs::read_dir(&attachments).map_err(|_| "Restored attachments could not be scanned.")?
        {
            let entry = entry.map_err(|_| "Restored attachment could not be inspected.")?;
            actual.insert(format!(
                "attachments/{}",
                entry.file_name().to_string_lossy()
            ));
        }
    }
    if actual != expected {
        return Err("Backup manifest does not match archive contents.".into());
    }
    for (relative, record) in &manifest.files {
        let path = stage.join(relative);
        let meta = fs::symlink_metadata(&path)
            .map_err(|_| "Backup file listed in manifest is missing.")?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err("Backup contains a non-regular file.".into());
        }
        let (size, hash) = file_digest(&path)?;
        if size != record.size || hash != record.sha256 {
            return Err(format!("Backup checksum failed for {relative}."));
        }
    }
    let database = stage.join("eggui.sqlite3");
    let connection =
        Connection::open_with_flags(&database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| "Restored database could not be opened.")?;
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|_| "Restored database integrity check failed.")?;
    if integrity != "ok" {
        return Err("Restored database integrity check failed.".into());
    }
    let schema: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|_| "Restored database schema could not be read.")?;
    if schema != manifest.schema_version || schema > SCHEMA_VERSION {
        return Err("Backup manifest and database schema do not match.".into());
    }
    let ids = referenced_ids(&connection)?;
    let mut required = BTreeSet::from(["eggui.sqlite3".to_owned()]);
    for id in &ids {
        if Uuid::parse_str(id).is_err() {
            return Err("Database contains an invalid attachment reference.".into());
        }
        required.insert(format!("attachments/{id}.blob"));
        required.insert(format!("attachments/{id}.json"));
        validate_attachment(stage, id)?;
        set_private(
            &File::open(stage.join("attachments").join(format!("{id}.blob")))
                .map_err(|_| "Restored attachment could not be secured.")?,
        )?;
        set_private(
            &File::open(stage.join("attachments").join(format!("{id}.json")))
                .map_err(|_| "Restored attachment metadata could not be secured.")?,
        )?;
    }
    if expected != required {
        return Err(
            "Backup attachment objects do not match referenced database attachments.".into(),
        );
    }
    set_private(&File::open(&database).map_err(|_| "Restored database could not be secured.")?)?;
    if attachments.exists() {
        set_private_dir(&attachments)?;
    }
    Ok(())
}

/// Every attachment the backup must include. Coding M004 unions three
/// sources: a message reference, a Library asset (which may be a standalone
/// generated research PDF or a coding deliverable) and a coding artifact.
/// Space M001 adds a fourth: a page asset reference. A message-referenced
/// attachment still appears once because the set is deduplicated.
///
/// The sources are read one table at a time, and only where the table is
/// there. A backup or a restore reads a database this build may be newer
/// than: an archive made before Space M001 has no `page_assets` table, and
/// that must skip the source rather than fail the whole reference set.
fn referenced_ids(connection: &Connection) -> Result<BTreeSet<String>, String> {
    let mut ids = BTreeSet::new();
    for table in [
        "message_attachments",
        "library_assets",
        "coding_artifacts",
        "page_assets",
    ] {
        if !table_exists(connection, table) {
            continue;
        }
        let mut statement = connection
            .prepare(&format!(
                "SELECT DISTINCT attachment_id FROM {table} WHERE attachment_id IS NOT NULL"
            ))
            .map_err(|_| "Attachment references could not be read.")?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|_| "Attachment references could not be read.")?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "Attachment references could not be read.")?;
        ids.extend(rows);
    }
    Ok(ids)
}

/// Whether the database carries a table. A backup or a restore can read a
/// database from an older schema than this build expects.
fn table_exists(connection: &Connection, table: &str) -> bool {
    connection
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |_| Ok(()),
        )
        .is_ok()
}

fn validate_attachment(data_dir: &Path, id: &str) -> Result<(), String> {
    if Uuid::parse_str(id).is_err() {
        return Err("database contains an invalid attachment ID".into());
    }
    let dir = data_dir.join("attachments");
    let dir_meta =
        fs::symlink_metadata(&dir).map_err(|_| "attachment directory is missing".to_owned())?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err("attachment directory is not a real directory".into());
    }
    let blob = dir.join(format!("{id}.blob"));
    let sidecar = dir.join(format!("{id}.json"));
    for path in [&blob, &sidecar] {
        let meta = fs::symlink_metadata(path)
            .map_err(|_| "attachment object or metadata is missing".to_owned())?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err("attachment object or metadata is not a regular file".into());
        }
    }
    let value: serde_json::Value = serde_json::from_slice(
        &fs::read(sidecar).map_err(|_| "attachment metadata could not be read".to_owned())?,
    )
    .map_err(|_| "attachment metadata is invalid".to_owned())?;
    let (size, hash) = file_digest(&blob)?;
    if value.get("id").and_then(serde_json::Value::as_str) != Some(id)
        || value.get("bytes").and_then(serde_json::Value::as_u64) != Some(size)
        || value.get("sha256").and_then(serde_json::Value::as_str) != Some(hash.as_str())
    {
        return Err("object checksum does not match metadata".into());
    }
    Ok(())
}

fn file_digest(path: &Path) -> Result<(u64, String), String> {
    let mut file = File::open(path).map_err(|_| "Backup input file could not be opened.")?;
    let mut hasher = Sha256::new();
    let mut total = 0_u64;
    let mut buffer = [0_u8; 32 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|_| "Backup input file could not be read.")?;
        if read == 0 {
            break;
        }
        total += read as u64;
        hasher.update(&buffer[..read]);
    }
    Ok((total, format!("{:x}", hasher.finalize())))
}

fn append_bytes<W: Write>(
    tar: &mut tar::Builder<W>,
    name: &str,
    data: &[u8],
) -> Result<(), String> {
    let mut header = tar::Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o600);
    header.set_cksum();
    tar.append_data(&mut header, name, data)
        .map_err(|_| "Backup manifest could not be written.".into())
}

fn open_lock(path: &Path) -> Result<File, String> {
    fs::create_dir_all(parent_or_dot(path))
        .map_err(|_| "Local data directory could not be created.")?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| "Local operation lock file could not be opened.")?;
    set_private(&file)?;
    Ok(file)
}

fn control_lock_path(data_dir: &Path, kind: &str) -> PathBuf {
    let name = data_dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("eggui-data");
    parent_or_dot(data_dir).join(format!(".{name}.{kind}.lock"))
}

fn parent_or_dot(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn set_private(file: &File) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|_| "Local file permissions could not be secured.")?;
    }
    Ok(())
}

fn set_private_dir(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|_| "Local directory could not be created.")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|_| "Local directory permissions could not be secured.")?;
    }
    Ok(())
}

fn check_dir(path: &Path, label: &str, failures: &mut Vec<String>) {
    if !path.exists() {
        println!("ok  {label} will be created at {}", path.display());
        return;
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            failures.push(format!("{label} must be a real directory"))
        }
        Ok(meta) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = meta.permissions().mode() & 0o777;
                if mode & 0o700 == 0o700 && mode & 0o077 == 0 {
                    println!("ok  {label} permissions are private");
                } else {
                    failures.push(format!(
                        "{label} permissions are not private; use chmod 700"
                    ));
                }
            }
            #[cfg(not(unix))]
            println!("ok  {label} exists");
        }
        Err(_) => failures.push(format!("{label} could not be inspected")),
    }
}

fn check_private_file(path: &Path, failures: &mut Vec<String>) {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
            failures.push("protected file must be a regular file".into())
        }
        Ok(meta) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = meta.permissions().mode() & 0o777;
                if mode & 0o600 == 0o600 && mode & 0o077 == 0 {
                    println!("ok  protected file permissions are private");
                } else {
                    failures.push(format!(
                        "{} permissions are not private; use chmod 600",
                        path.display()
                    ));
                }
            }
            #[cfg(not(unix))]
            println!("ok  protected file exists");
        }
        Err(_) => failures.push("protected file could not be inspected".into()),
    }
}

fn sync_directory(path: &Path) {
    if let Ok(file) = File::open(path) {
        let _ = file.sync_all();
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use eggui_store::{BeginRun, Store};

    fn tamper_database_payload(source: &Path, output: &Path) {
        let mut input = tar::Archive::new(GzDecoder::new(File::open(source).unwrap()));
        let encoder = GzEncoder::new(File::create(output).unwrap(), Compression::default());
        let mut rebuilt = tar::Builder::new(encoder);
        for entry in input.entries().unwrap() {
            let mut entry = entry.unwrap();
            let path = entry.path().unwrap().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            if path == Path::new("eggui.sqlite3") {
                bytes[6] ^= 1;
            }
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o600);
            header.set_cksum();
            rebuilt
                .append_data(&mut header, path, bytes.as_slice())
                .unwrap();
        }
        rebuilt.finish().unwrap();
        rebuilt.into_inner().unwrap().finish().unwrap();
    }

    /// A backup or a restore reads a database this build may be newer than: an
    /// archive made before Space M001 has no `page_assets` table. Reading the
    /// attachment references must skip the absent source instead of failing,
    /// so an older archive can still be read and restored.
    #[test]
    fn referenced_ids_reads_a_database_without_the_page_asset_table() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE message_attachments (attachment_id TEXT NOT NULL);
                 CREATE TABLE library_assets (attachment_id TEXT);
                 INSERT INTO message_attachments (attachment_id)
                     VALUES ('11111111-1111-1111-1111-111111111111');
                 INSERT INTO library_assets (attachment_id)
                     VALUES ('22222222-2222-2222-2222-222222222222');
                 INSERT INTO library_assets (attachment_id) VALUES (NULL);",
            )
            .unwrap();

        let ids = referenced_ids(&connection).unwrap();

        assert_eq!(
            ids,
            BTreeSet::from([
                "11111111-1111-1111-1111-111111111111".to_owned(),
                "22222222-2222-2222-2222-222222222222".to_owned(),
            ])
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn waiting_for_attachment_lock_does_not_block_the_runtime() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let held = lock_attachments(&data, false).unwrap();
        let waiter_data = data.clone();
        let waiter = tokio::spawn(async move { lock_attachments_async(&waiter_data, false).await });

        tokio::task::yield_now().await;
        drop(held);

        let acquired = tokio::time::timeout(std::time::Duration::from_secs(1), waiter)
            .await
            .expect("the async runtime should remain responsive while the lock is held")
            .expect("the lock waiter should not panic")
            .expect("the lock should be acquired after the holder releases it");
        drop(acquired);
    }

    #[tokio::test]
    async fn backup_restores_conversation_and_referenced_attachment() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let store = Store::open(data.join("eggui.sqlite3")).await.unwrap();
        let conversation = store.create_conversation().await.unwrap();
        let id = Uuid::new_v4().to_string();
        let bytes = b"backup attachment";
        let hash = format!("{:x}", Sha256::digest(bytes));
        let dir = data.join("attachments");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{id}.blob")), bytes).unwrap();
        fs::write(dir.join(format!("{id}.json")), serde_json::to_vec(&serde_json::json!({"id":id.clone(),"name":"note.txt","media_type":"text/plain","bytes":bytes.len(),"sha256":hash.clone()})).unwrap()).unwrap();
        store
            .register_attachment(
                id.clone(),
                "note.txt".into(),
                "text/plain".into(),
                bytes.len(),
                hash,
                "text".into(),
            )
            .await
            .unwrap();
        store.begin_run(BeginRun {
                            scheduled_task_run_id: None,
            conversation_id: conversation.id.clone(), user_content: "include file".into(),
            tool: None,
            attachments: vec![serde_json::json!({"type":"attachment","attachment_id":id.clone(),"name":"note.txt","media_type":"text/plain","bytes":bytes.len()})],
            evidence_ids: vec![], model_connection_id: "connection".into(), model_id: "model".into(),
        }).await.unwrap();
        drop(store);
        let archive = root.path().join("backup.tar.gz");
        backup(&data, &archive).unwrap();
        let restored_dir = root.path().join("restored");
        restore(&archive, &restored_dir).unwrap();
        let restored = Store::open(restored_dir.join("eggui.sqlite3"))
            .await
            .unwrap();
        assert!(restored.integrity_check().await.unwrap());
        assert_eq!(
            restored.list_conversations(10, 0).await.unwrap()[0].id,
            conversation.id
        );
        assert_eq!(
            fs::read(restored_dir.join("attachments").join(format!("{id}.blob"))).unwrap(),
            bytes
        );
    }

    /// Coding M004 backup closure: a standalone generated Library asset and a
    /// coding artifact are included even though no message references their
    /// bytes, and a message-referenced attachment still appears exactly once.
    #[tokio::test]
    async fn backup_includes_standalone_library_assets_and_coding_artifacts_once() {
        use eggui_store::{NewCodingArtifact, NewLibraryAsset};

        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let store = Store::open(data.join("eggui.sqlite3")).await.unwrap();
        let conversation = store.create_conversation().await.unwrap();
        let dir = data.join("attachments");
        fs::create_dir_all(&dir).unwrap();

        let register_attachment = |name: &str, bytes: &[u8], media: &str| {
            let id = Uuid::new_v4().to_string();
            let hash = format!("{:x}", Sha256::digest(bytes));
            fs::write(dir.join(format!("{id}.blob")), bytes).unwrap();
            fs::write(
                dir.join(format!("{id}.json")),
                serde_json::to_vec(&serde_json::json!({
                    "id": id.clone(),
                    "name": name,
                    "media_type": media,
                    "bytes": bytes.len(),
                    "sha256": hash.clone(),
                }))
                .unwrap(),
            )
            .unwrap();
            (id, hash)
        };

        // A standalone generated Library asset: no message references it.
        let (library_attachment, library_hash) = register_attachment(
            "research.pdf",
            b"%PDF-1.4 standalone %%EOF",
            "application/pdf",
        );
        store
            .register_attachment(
                library_attachment.clone(),
                "research.pdf".into(),
                "application/pdf".into(),
                25,
                library_hash,
                "pdf".into(),
            )
            .await
            .unwrap();
        let (library_asset, _) = store
            .register_library_asset(NewLibraryAsset {
                attachment_id: library_attachment.clone(),
                origin: "generated".into(),
                kind: Some("pdf".into()),
                title: Some("Standalone research".into()),
                source_conversation_id: None,
                source_message_id: None,
                source_run_id: None,
            })
            .await
            .unwrap();

        // A coding artifact: only the artifact row references its bytes.
        let game = b"<!doctype html><html><body>game</body></html>";
        let (artifact_attachment, artifact_hash) =
            register_attachment("index.html", &game[..], "text/plain");
        store
            .register_attachment(
                artifact_attachment.clone(),
                "index.html".into(),
                "text/plain".into(),
                game.len(),
                artifact_hash.clone(),
                "text".into(),
            )
            .await
            .unwrap();
        let (artifact_asset, _) = store
            .register_library_asset(NewLibraryAsset {
                attachment_id: artifact_attachment.clone(),
                origin: "generated".into(),
                kind: Some("text".into()),
                title: Some("Pizza game".into()),
                source_conversation_id: Some(conversation.id.clone()),
                source_message_id: None,
                source_run_id: None,
            })
            .await
            .unwrap();
        let (artifact, _) = store
            .insert_coding_artifact(NewCodingArtifact {
                workspace_id: None,
                run_id: None,
                conversation_id: Some(conversation.id.clone()),
                library_asset_id: Some(artifact_asset.id.clone()),
                attachment_id: Some(artifact_attachment.clone()),
                relative_path: "index.html".into(),
                title: "Pizza game".into(),
                kind: "html".into(),
                entrypoint: true,
                bytes: game.len() as u64,
                sha256: artifact_hash,
            })
            .await
            .unwrap();
        assert_eq!(artifact.kind, "html");

        // A message-referenced attachment, which the union must not duplicate.
        let (message_attachment, message_hash) =
            register_attachment("note.txt", b"a note", "text/plain");
        store
            .register_attachment(
                message_attachment.clone(),
                "note.txt".into(),
                "text/plain".into(),
                6,
                message_hash,
                "text".into(),
            )
            .await
            .unwrap();
        store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id: conversation.id.clone(),
                user_content: "include file".into(),
                tool: None,
                attachments: vec![serde_json::json!({
                    "type": "attachment",
                    "attachment_id": message_attachment.clone(),
                    "name": "note.txt",
                    "media_type": "text/plain",
                    "bytes": 6,
                })],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        drop(store);

        let archive = root.path().join("backup.tar.gz");
        backup(&data, &archive).unwrap();
        let mut entries = Vec::new();
        {
            let mut input = tar::Archive::new(GzDecoder::new(File::open(&archive).unwrap()));
            for entry in input.entries().unwrap() {
                entries.push(entry.unwrap().path().unwrap().into_owned());
            }
        }
        for id in [
            &library_attachment,
            &artifact_attachment,
            &message_attachment,
        ] {
            let blob = Path::new("attachments").join(format!("{id}.blob"));
            assert_eq!(
                entries.iter().filter(|entry| **entry == blob).count(),
                1,
                "{id} appears exactly once"
            );
        }
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry.to_string_lossy().ends_with(".blob"))
                .count(),
            3,
            "no unreferenced attachment is included"
        );

        let restored_dir = root.path().join("restored");
        restore(&archive, &restored_dir).unwrap();
        let restored = Store::open(restored_dir.join("eggui.sqlite3"))
            .await
            .unwrap();
        assert!(restored.integrity_check().await.unwrap());
        assert_eq!(
            restored
                .get_library_asset(library_asset.id)
                .await
                .unwrap()
                .unwrap()
                .title,
            "Standalone research"
        );
        let restored_artifact = restored
            .get_coding_artifact(artifact.id)
            .await
            .unwrap()
            .expect("the coding artifact survives a restore");
        assert_eq!(
            restored_artifact.attachment_id.as_deref(),
            Some(artifact_attachment.as_str())
        );
        assert_eq!(
            restored_artifact.library_asset_id.as_deref(),
            Some(artifact_asset.id.as_str())
        );
        for (id, expected) in [
            (&library_attachment, b"%PDF-1.4 standalone %%EOF".to_vec()),
            (&artifact_attachment, game.to_vec()),
            (&message_attachment, b"a note".to_vec()),
        ] {
            let bytes =
                fs::read(restored_dir.join("attachments").join(format!("{id}.blob"))).unwrap();
            assert_eq!(bytes, expected, "restored bytes for {id}");
            let sidecar: serde_json::Value = serde_json::from_slice(
                &fs::read(restored_dir.join("attachments").join(format!("{id}.json"))).unwrap(),
            )
            .unwrap();
            assert_eq!(
                sidecar["sha256"].as_str().unwrap(),
                format!("{:x}", Sha256::digest(&bytes)),
                "restored sha256 for {id}"
            );
        }
    }

    /// Space M001: an attachment referenced only by a page is still a live
    /// reference. The backup must carry its bytes, otherwise the orphan GC
    /// would delete bytes a page still renders.
    #[tokio::test]
    async fn backup_includes_attachment_bytes_referenced_only_by_a_page() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let store = Store::open(data.join("eggui.sqlite3")).await.unwrap();
        let id = Uuid::new_v4().to_string();
        let bytes = b"page referenced bytes";
        let hash = format!("{:x}", Sha256::digest(bytes));
        let dir = data.join("attachments");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{id}.blob")), bytes).unwrap();
        fs::write(
            dir.join(format!("{id}.json")),
            serde_json::to_vec(&serde_json::json!({
                "id": id.clone(),
                "name": "page.txt",
                "media_type": "text/plain",
                "bytes": bytes.len(),
                "sha256": hash.clone(),
            }))
            .unwrap(),
        )
        .unwrap();
        store
            .register_attachment(
                id.clone(),
                "page.txt".into(),
                "text/plain".into(),
                bytes.len(),
                hash,
                "text".into(),
            )
            .await
            .unwrap();

        // The page reference is the only reference to these bytes.
        let page = store
            .create_page(
                Uuid::new_v4().to_string(),
                None,
                "Page".into(),
                "body".into(),
            )
            .await
            .unwrap();
        store
            .attach_page_asset(page.id.clone(), id.clone(), 0, None)
            .await
            .unwrap();
        assert!(
            store.attachment_is_referenced(id.clone()).await.unwrap(),
            "a page asset is an attachment reference"
        );
        drop(store);

        let archive = root.path().join("backup.tar.gz");
        backup(&data, &archive).unwrap();
        let restored_dir = root.path().join("restored");
        restore(&archive, &restored_dir).unwrap();
        assert_eq!(
            fs::read(restored_dir.join("attachments").join(format!("{id}.blob"))).unwrap(),
            bytes,
            "the backup carries the bytes a page still renders"
        );
    }

    #[tokio::test]
    async fn backup_rejects_missing_referenced_objects_without_publishing() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let store = Store::open(data.join("eggui.sqlite3")).await.unwrap();
        let conversation = store.create_conversation().await.unwrap();
        let id = Uuid::new_v4().to_string();
        let bytes = b"x";
        let hash = format!("{:x}", Sha256::digest(bytes));
        let dir = data.join("attachments");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{id}.blob")), bytes).unwrap();
        fs::write(dir.join(format!("{id}.json")), serde_json::to_vec(&serde_json::json!({"id":id.clone(),"name":"x.txt","media_type":"text/plain","bytes":1,"sha256":hash.clone()})).unwrap()).unwrap();
        store
            .register_attachment(
                id.clone(),
                "x.txt".into(),
                "text/plain".into(),
                1,
                hash,
                "text".into(),
            )
            .await
            .unwrap();
        store.begin_run(BeginRun {
                            scheduled_task_run_id: None,
            conversation_id: conversation.id, user_content: "ref".into(),
            tool: None,
            attachments: vec![serde_json::json!({"type":"attachment","attachment_id":id.clone(),"name":"x.txt","media_type":"text/plain","bytes":1})],
            evidence_ids: vec![], model_connection_id: "connection".into(), model_id: "model".into(),
        }).await.unwrap();
        drop(store);
        fs::remove_file(dir.join(format!("{id}.blob"))).unwrap();
        let archive = root.path().join("failed.tar.gz");
        assert!(backup(&data, &archive).is_err());
        assert!(!archive.exists());
    }

    #[tokio::test]
    async fn online_snapshot_remains_valid_during_concurrent_chat_writes() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let store = Store::open(data.join("eggui.sqlite3")).await.unwrap();
        store.create_conversation().await.unwrap();
        drop(store);
        let writer_path = data.join("eggui.sqlite3");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let writer_barrier = barrier.clone();
        let writer = std::thread::spawn(move || {
            let mut db = Connection::open(writer_path).unwrap();
            db.busy_timeout(Duration::from_secs(5)).unwrap();
            writer_barrier.wait();
            for index in 0..40 {
                let tx = db.transaction().unwrap();
                let conversation = Uuid::new_v4().to_string();
                let branch = Uuid::new_v4().to_string();
                let stamp = index as i64 + 1;
                tx.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned) VALUES(?1,'Concurrent',?2,?2,?3,0,0)", rusqlite::params![conversation,stamp,branch]).unwrap();
                tx.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES(?1,?2,'Main',NULL,?3)", rusqlite::params![branch,conversation,stamp]).unwrap();
                tx.commit().unwrap();
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        barrier.wait();
        let archive = root.path().join("online.tar.gz");
        backup(&data, &archive).unwrap();
        writer.join().unwrap();
        let restored = root.path().join("restored");
        restore(&archive, &restored).unwrap();
        let store = Store::open(restored.join("eggui.sqlite3")).await.unwrap();
        assert!(store.integrity_check().await.unwrap());
        let count = store.list_conversations(100, 0).await.unwrap().len();
        assert!((1..=41).contains(&count));
    }

    #[tokio::test]
    async fn restore_rejects_manifest_checksum_mismatch_before_replacing_data() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let store = Store::open(data.join("eggui.sqlite3")).await.unwrap();
        store.create_conversation().await.unwrap();
        drop(store);
        let archive = root.path().join("valid.tar.gz");
        backup(&data, &archive).unwrap();
        let corrupt = root.path().join("corrupt.tar.gz");
        tamper_database_payload(&archive, &corrupt);
        let target = root.path().join("existing");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("sentinel"), b"preserve").unwrap();
        assert!(restore(&corrupt, &target).unwrap_err().contains("checksum"));
        assert_eq!(fs::read(target.join("sentinel")).unwrap(), b"preserve");
    }

    #[test]
    fn restore_refuses_live_server_and_invalid_archive_preserves_destination() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let lock = server_lock(&data).unwrap();
        lock.lock_exclusive().unwrap();
        let archive = root.path().join("invalid.tar.gz");
        fs::write(&archive, b"not a gzip archive").unwrap();
        assert!(
            restore(&archive, &data)
                .unwrap_err()
                .contains("stop it before restoring")
        );
        drop(lock);
        let target = root.path().join("target");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("sentinel"), b"keep").unwrap();
        assert!(restore(&archive, &target).is_err());
        assert_eq!(fs::read(target.join("sentinel")).unwrap(), b"keep");
    }

    #[cfg(unix)]
    #[test]
    fn backup_rejects_symlink_data_directory() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let real = root.path().join("real");
        fs::create_dir(&real).unwrap();
        let alias = root.path().join("alias");
        symlink(real, &alias).unwrap();
        assert!(backup(&alias, &root.path().join("unsafe.tar.gz")).is_err());
    }

    /// Integration M015: MCP approvals are local configuration state. A backup
    /// must not carry them; a restore starts every tool quarantined.
    #[tokio::test]
    async fn backup_scrubs_mcp_tool_metadata_and_restore_starts_quarantined() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let store = Store::open(data.join("eggui.sqlite3")).await.unwrap();
        store.create_conversation().await.unwrap();
        store
            .observe_mcp_tool("backup-server".into(), "read".into(), "hash-a".into(), 1)
            .await
            .unwrap();
        store
            .approve_mcp_tool("backup-server".into(), "read".into(), "hash-a".into(), 2)
            .await
            .unwrap();
        assert_eq!(
            store
                .mcp_tool_metadata("backup-server".into())
                .await
                .unwrap()[0]
                .metadata_hash,
            "hash-a"
        );

        let bot = store.create_bot(Some("Backup bot".into())).await.unwrap();
        let bot_id = bot.id.clone();
        let metadata_hash = "a".repeat(64);
        store
            .observe_mcp_tool(
                "bot-server".into(),
                "write".into(),
                metadata_hash.clone(),
                3,
            )
            .await
            .unwrap();
        assert!(
            store
                .approve_mcp_tool(
                    "bot-server".into(),
                    "write".into(),
                    metadata_hash.clone(),
                    4
                )
                .await
                .unwrap()
        );
        store
            .grant_bot_mcp_tool(
                bot_id.clone(),
                "bot-server".into(),
                "write".into(),
                metadata_hash.clone(),
                5,
            )
            .await
            .unwrap();
        let args = serde_json::json!({"text":"backup-only argument"});
        let (args_json, args_hash) = crate::mcp::canonical_arguments(&args);
        store
            .request_bot_mcp_approval(eggui_store::BotMcpApprovalRequest {
                bot_id: bot_id.clone(),
                server_id: "bot-server".into(),
                tool_name: "write".into(),
                metadata_hash,
                arguments_json: args_json,
                arguments_hash: args_hash,
                run_id: "backup-run".into(),
                now_ms: 6,
                expires_at_ms: 6 + eggui_store::BOT_MCP_APPROVAL_TTL_MS,
            })
            .await
            .unwrap();
        assert_eq!(
            store
                .list_bot_mcp_grants(bot_id.clone())
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .list_bot_mcp_approvals(bot_id.clone(), 20)
                .await
                .unwrap()
                .len(),
            1
        );
        let root_agent_id = store
            .list_agents(None)
            .await
            .unwrap()
            .into_iter()
            .find(|node| node.agent.bot_id.as_deref() == Some(bot_id.as_str()))
            .expect("the bot has a root agent")
            .agent
            .id;
        store
            .create_agent_grant(eggui_store::AgentGrantRequest {
                agent_id: root_agent_id.clone(),
                capability: "mcp_server:agent-server".into(),
                scope: serde_json::json!({}),
                grantor_agent_id: None,
                expires_at_ms: None,
                owner_configured: true,
                now: 7,
            })
            .await
            .unwrap();
        store
            .set_agent_mcp_enabled(root_agent_id.clone(), true, 8)
            .await
            .unwrap();
        assert!(
            store
                .agent_mcp_enabled(root_agent_id.clone())
                .await
                .unwrap()
        );
        drop(store);

        let archive = root.path().join("backup.tar.gz");
        backup(&data, &archive).unwrap();
        let restored_dir = root.path().join("restored");
        restore(&archive, &restored_dir).unwrap();
        let restored = Store::open(restored_dir.join("eggui.sqlite3"))
            .await
            .unwrap();
        assert!(restored.integrity_check().await.unwrap());
        assert!(
            restored
                .mcp_tool_metadata("backup-server".into())
                .await
                .unwrap()
                .is_empty(),
            "no approval survives a backup"
        );
        assert!(
            restored
                .list_bot_mcp_grants(bot_id.clone())
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            restored
                .list_bot_mcp_approvals(bot_id.clone(), 20)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            restored
                .list_agent_grants(root_agent_id.clone())
                .await
                .unwrap()
                .is_empty(),
            "agent grants do not survive a backup"
        );
        assert!(
            !restored.agent_mcp_enabled(root_agent_id).await.unwrap(),
            "restored agent trees start with MCP capabilities paused"
        );
        assert!(
            restored.bot_capabilities_paused(bot_id).await.unwrap(),
            "restored bots start with MCP capabilities paused"
        );
    }
}
