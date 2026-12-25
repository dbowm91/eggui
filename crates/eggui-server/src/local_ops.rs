use eggui_store::SCHEMA_VERSION;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use fs2::FileExt;
use rusqlite::{Connection, OptionalExtension, backup::Backup};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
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
/// Hard ceiling on archive entries before a manifest has been read.
///
/// A format-v1 backup writes `manifest.json` first and caps it at 4 MiB. Every
/// manifest file entry needs at least an `accounts/<id>/<path>` key plus JSON
/// size and sha256 fields, so a valid manifest declares well under 64k files.
/// Once the manifest is read, the effective bound is the manifest itself plus
/// one entry per declared file.
const MAX_RESTORE_ENTRIES: usize = 64 * 1024;
const RESTORE_JOURNAL_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum RestoreState {
    Prepared,
    OldMoved,
    Installed,
}

#[derive(Debug, Serialize, Deserialize)]
struct RestoreJournal {
    version: u32,
    state: RestoreState,
    token: String,
    staging: String,
    rollback: String,
    had_target: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RestoreHookPoint {
    PreparedJournal,
    OldMovedRename,
    OldMovedJournal,
    InstallRename,
    InstalledJournal,
    DirectorySync,
}

struct BackupArtifacts {
    snapshot_dir: PathBuf,
    temp_archive: PathBuf,
}

impl BackupArtifacts {
    fn cleanup(&self) {
        let _ = fs::remove_file(&self.temp_archive);
        let _ = fs::remove_dir_all(&self.snapshot_dir);
    }
}

impl Drop for BackupArtifacts {
    fn drop(&mut self) {
        self.cleanup();
    }
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format_version: u32,
    app_version: String,
    schema_version: i64,
    created_at_ms: i64,
    files: BTreeMap<String, FileRecord>,
    #[serde(default)]
    attachment_summaries: BTreeMap<String, AttachmentSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout: Option<ArchiveLayout>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    directories: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
struct AttachmentSummary {
    backend: String,
    object_count: i64,
    total_bytes: i64,
}

#[derive(Serialize, Deserialize)]
struct ArchiveLayout {
    control_database: Option<String>,
    account_roots: BTreeMap<String, String>,
    legacy_root: bool,
}

#[derive(Serialize, Deserialize)]
struct FileRecord {
    size: u64,
    sha256: String,
}

pub fn server_lock(data_dir: &Path) -> Result<File, String> {
    open_lock(&control_lock_path(data_dir, "server"))
}

/// The worker lock.
///
/// A worker opens the account stores of the node it serves, so it shares the
/// data directory with the content node. The content node keeps its exclusive
/// server lock; the worker takes its own lock file and locks it shared,
/// because two workers on one node are allowed and the account lease is what
/// serialises them.
pub fn worker_lock(data_dir: &Path) -> Result<File, String> {
    let file = open_lock(&control_lock_path(data_dir, "worker"))?;
    file.lock_shared()
        .map_err(|_| "Could not lock worker storage.")?;
    Ok(file)
}

/// The one canonical node-wide attachment/backup barrier root.
///
/// A hosted node roots every account under `<data_dir>/accounts/<id>`, so an
/// account content store's parent is the per-account root and must never be
/// used as the barrier. The registry supplies the node base directory. A
/// single-owner layout has no registry and keeps the content store's parent.
pub fn attachment_barrier_root(
    accounts: Option<&crate::accounts::AccountRegistry>,
    store: &eggui_store::Store,
) -> PathBuf {
    if let Some(registry) = accounts {
        return registry.data_dir().to_path_buf();
    }
    store
        .path()
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_path_buf()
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

const ATTACHMENT_LOCK_WAIT: Duration = Duration::from_secs(10);

/// Waits for the attachment barrier without blocking an async runtime worker.
pub async fn lock_attachments_async(data_dir: &Path, shared: bool) -> Result<File, String> {
    let deadline = tokio::time::Instant::now() + ATTACHMENT_LOCK_WAIT;
    lock_attachments_until(data_dir, shared, deadline).await
}

async fn lock_attachments_until(
    data_dir: &Path,
    shared: bool,
    deadline: tokio::time::Instant,
) -> Result<File, String> {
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
                if tokio::time::Instant::now() >= deadline {
                    return Err(format!("{message} The lock stayed busy; retry."));
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Err(_) => return Err(message.into()),
        }
    }
}

pub fn backup(data_dir: &Path, archive_path: &Path) -> Result<(), String> {
    backup_with_hook(data_dir, archive_path, |_, _| Ok(()))
}

fn backup_with_hook<F>(data_dir: &Path, archive_path: &Path, mut hook: F) -> Result<(), String>
where
    F: FnMut(&Path, &Path) -> Result<(), String>,
{
    let data_meta =
        fs::symlink_metadata(data_dir).map_err(|_| "Local data directory was not found.")?;
    if data_meta.file_type().is_symlink() || !data_meta.is_dir() {
        return Err("Local data directory must be a real directory.".into());
    }
    let parent = parent_or_dot(archive_path);
    fs::create_dir_all(parent).map_err(|_| "Backup destination directory could not be created.")?;
    if archive_path.exists() {
        return Err("Backup destination already exists; choose a new path.".into());
    }
    // The provider pair is snapshotted under the same cross-process lock the
    // provider write path holds, so a backup never catches a half-written
    // global provider. The in-process mutation mutex cannot do this: the
    // backup command runs in its own process.
    let _global_provider_barrier = crate::global_providers::GlobalProviderFileLock::acquire(
        &crate::global_providers::global_provider_lock_path_in_data_dir(data_dir),
    )
    .map_err(|error| format!("{error} Retry the private backup."))?;
    let _attachment_barrier = lock_attachments(data_dir, true)?;
    let token = Uuid::new_v4();
    let scratch = parent.join(format!(".eggui-snapshot-{token}"));
    let temp_archive = parent.join(format!(".eggui-backup-{token}.tmp"));
    fs::create_dir(&scratch).map_err(|_| "Database snapshot directory could not be created.")?;
    if let Err(error) = set_private_dir(&scratch) {
        let _ = fs::remove_dir_all(&scratch);
        return Err(error);
    }
    let artifacts = BackupArtifacts {
        snapshot_dir: scratch.clone(),
        temp_archive: temp_archive.clone(),
    };

    let result = (|| {
        let mut payloads = BTreeMap::<String, PathBuf>::new();
        let mut directories = BTreeSet::new();
        let mut account_roots = BTreeMap::new();
        let mut sequence = 0usize;
        let control_path = data_dir.join("control.sqlite3");
        let mut adopted_account = None;
        let control_database = if path_exists(&control_path)? {
            require_regular_file(&control_path, "Control database")?;
            let snapshot = scratch.join("control.sqlite3");
            snapshot_database(
                &control_path,
                &snapshot,
                eggui_control::CONTROL_SCHEMA_VERSION,
                false,
            )?;
            adopted_account = read_adopted_account(&snapshot)?;
            payloads.insert("control.sqlite3".into(), snapshot);
            Some("control.sqlite3".into())
        } else {
            None
        };
        let control_connection = if control_database.is_some() {
            Some(
                Connection::open_with_flags(
                    scratch.join("control.sqlite3"),
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )
                .map_err(|_| "Control database snapshot could not be read.")?,
            )
        } else {
            None
        };
        let mut attachment_summaries = BTreeMap::new();

        let accounts_dir = data_dir.join("accounts");
        if path_exists(&accounts_dir)? {
            require_real_directory(&accounts_dir, "Accounts directory")?;
            let entries =
                fs::read_dir(&accounts_dir).map_err(|_| "Account roots could not be scanned.")?;
            for entry in entries {
                let entry = entry.map_err(|_| "Account root could not be inspected.")?;
                let id = entry.file_name().to_string_lossy().into_owned();
                let root = entry.path();
                require_real_directory(&root, "Account root")?;
                crate::accounts::paths::AccountPaths::new(data_dir, &id)
                    .map_err(|_| format!("Account root {id} has an invalid id."))?;
                let prefix = format!("accounts/{id}");
                let summary = match &control_connection {
                    Some(connection) => read_attachment_summary(connection, &id)?,
                    None => AttachmentSummary {
                        backend: "local".into(),
                        object_count: 0,
                        total_bytes: 0,
                    },
                };
                collect_tree(
                    &root,
                    &prefix,
                    &scratch,
                    &mut payloads,
                    &mut directories,
                    &mut sequence,
                    summary.backend != "s3",
                )?;
                if summary.backend == "s3" {
                    omit_account_attachment_files(&id, &mut payloads, &mut directories);
                }
                attachment_summaries.insert(id.clone(), summary);
                account_roots.insert(id, prefix);
            }
            if !account_roots.is_empty() {
                directories.insert("accounts".into());
            }
        }

        let adoption_verified = adopted_account.as_deref().is_some_and(|id| {
            account_roots.get(id).is_some_and(|prefix| {
                let database = data_dir.join(prefix).join("eggui.sqlite3");
                fs::symlink_metadata(&database)
                    .is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink())
            })
        });
        let has_legacy_content = legacy_content_exists(data_dir)?;
        let legacy_root = has_legacy_content && !adoption_verified;
        let mut legacy_schema = None;
        if legacy_root {
            legacy_schema = collect_legacy_root(
                data_dir,
                &scratch,
                &mut payloads,
                &mut directories,
                &mut sequence,
            )?;
        }
        let global_provider_secrets = data_dir.join("global-providers.toml");
        if path_exists(&global_provider_secrets)? {
            if control_database.is_none() {
                return Err("Global provider secrets require a control database.".into());
            }
            require_regular_file(&global_provider_secrets, "Global provider secrets file")?;
            add_archive_file(
                &global_provider_secrets,
                "global-providers.toml",
                &scratch,
                &mut payloads,
                &mut sequence,
            )?;
        }
        let global_provider_journal =
            data_dir.join(crate::global_providers::GLOBAL_PROVIDER_JOURNAL_FILENAME);
        if path_exists(&global_provider_journal)? {
            if control_database.is_none() {
                return Err("Global provider recovery journal requires a control database.".into());
            }
            require_regular_file(&global_provider_journal, "Global provider recovery journal")?;
            add_archive_file(
                &global_provider_journal,
                crate::global_providers::GLOBAL_PROVIDER_JOURNAL_FILENAME,
                &scratch,
                &mut payloads,
                &mut sequence,
            )?;
        }
        if control_database.is_none() && account_roots.is_empty() && legacy_schema.is_none() {
            return Err(format!(
                "Conversation database was not found at {}.",
                data_dir.join("eggui.sqlite3").display()
            ));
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
            schema_version: legacy_schema.unwrap_or(SCHEMA_VERSION),
            created_at_ms: now_ms(),
            files,
            attachment_summaries,
            layout: Some(ArchiveLayout {
                control_database,
                account_roots,
                legacy_root,
            }),
            directories,
        };

        let mut output = create_private_new(&temp_archive)?;
        let hook_snapshot = payloads
            .get("eggui.sqlite3")
            .or_else(|| payloads.get("control.sqlite3"))
            .or_else(|| {
                payloads
                    .iter()
                    .find(|(name, _)| name.ends_with(".sqlite3"))
                    .map(|(_, path)| path)
            })
            .ok_or_else(|| "Backup database snapshot was not created.".to_owned())?;
        hook(hook_snapshot, &temp_archive)?;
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
        sync_directory(parent)?;
        Ok(())
    })();
    artifacts.cleanup();
    result
}

/// Which control plane the doctor read, and what it listed.
///
/// The two are told apart because the retained SQLite file is the rollback
/// target after a cutover: reading it as the live plane would report the
/// installation's old state as current.
pub enum DoctorControl {
    /// The local SQLite file is the live plane and is read in place.
    Sqlite,
    /// A shared plane listed these accounts before the doctor ran.
    Shared(BTreeSet<String>),
    /// A shared plane was configured but could not be read, with the
    /// failures that stopped it; keeping them here means an unreachable
    /// plane cannot be reported as a healthy install.
    Unreachable(Vec<String>),
}

/// Probe a shared control plane for the doctor.
///
/// The doctor is a separate process, so it opens the plane it is configured
/// for. Failures travel back in the variant, so the local checks still run
/// and the operator sees every problem in one pass.
pub async fn probe_shared_control(config: &eggui_control::ControlConfig) -> DoctorControl {
    let started = std::time::Instant::now();
    let control = match eggui_control::ControlStore::open_configured(config).await {
        Ok(control) => control,
        Err(error) => {
            return DoctorControl::Unreachable(vec![format!(
                "control backend postgres could not be opened ({error}); remedy: check {} and the database",
                eggui_control::ControlConfig::DSN_ENV
            )]);
        }
    };
    let round_trip_ms = started.elapsed().as_millis();
    println!(
        "ok  control backend: postgres; connect, migrate and schema read in {round_trip_ms} ms"
    );
    match control.schema_version().await {
        Ok(version) if version > eggui_control::CONTROL_SCHEMA_VERSION => {
            DoctorControl::Unreachable(vec![format!(
                "control schema version v{version} is newer than this binary (supports v{}); remedy: run a binary that supports this control schema.",
                eggui_control::CONTROL_SCHEMA_VERSION
            )])
        }
        Ok(version) => {
            println!(
                "ok  control schema version v{version}; binary supports v{}",
                eggui_control::CONTROL_SCHEMA_VERSION
            );
            match control.list_accounts().await {
                Ok(accounts) => {
                    let ids = accounts
                        .into_iter()
                        .map(|account| account.id)
                        .collect::<BTreeSet<_>>();
                    println!("ok  control account count: {}", ids.len());
                    DoctorControl::Shared(ids)
                }
                Err(error) => DoctorControl::Unreachable(vec![format!(
                    "control account count could not be read ({error}); remedy: check the control database permissions."
                )]),
            }
        }
        Err(error) => DoctorControl::Unreachable(vec![format!(
            "control schema version could not be read ({error}); remedy: check the control database permissions."
        )]),
    }
}

fn doctor_control_accounts(
    data_dir: &Path,
    control: DoctorControl,
    failures: &mut Vec<String>,
    reports: &mut Vec<String>,
) {
    let control_path = data_dir.join("control.sqlite3");
    let inventory_known = !matches!(control, DoctorControl::Unreachable(_));
    let mut accounts = match &control {
        DoctorControl::Shared(accounts) => accounts.clone(),
        DoctorControl::Sqlite | DoctorControl::Unreachable(_) => BTreeSet::new(),
    };
    if let DoctorControl::Unreachable(problems) = &control {
        failures.extend(problems.iter().cloned());
    }
    if matches!(control, DoctorControl::Sqlite) {
        if !control_path.exists() {
            failures.push(
            "control schema version unavailable: control.sqlite3 is missing; remedy: restore the control database or complete account provisioning.".into(),
        );
        } else if let Err(error) = require_regular_file(&control_path, "Control database") {
            failures.push(format!(
            "control schema version unavailable: {error}; remedy: restore a regular control.sqlite3."
        ));
        } else {
            check_private_file(&control_path, failures);
            match Connection::open_with_flags(&control_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        {
            Ok(connection) => {
                let mut read_accounts = true;
                match connection
                    .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                {
                    Ok(version) if version > eggui_control::CONTROL_SCHEMA_VERSION => {
                        let failure = format!(
                            "control schema version v{version} is newer than this binary (supports v{}); remedy: run a binary that supports this control schema.",
                            eggui_control::CONTROL_SCHEMA_VERSION
                        );
                        println!("error  {failure}");
                        failures.push(failure);
                        reports.push(format!("control schema version v{version}"));
                        println!(
                            "ok  account count unavailable because the control schema is newer"
                        );
                        read_accounts = false;
                    }
                    Ok(version) => {
                        let report = format!("control schema version v{version}");
                        println!(
                            "ok  {report}; binary supports v{}",
                            eggui_control::CONTROL_SCHEMA_VERSION
                        );
                        reports.push(report);
                        if version < eggui_control::CONTROL_SCHEMA_VERSION {
                            println!("ok  control schema migration will run at startup");
                        }
                    }
                    Err(_) => {
                        failures.push(
                            "control schema version could not be read; remedy: restore a readable control.sqlite3.".into(),
                        );
                        read_accounts = false;
                    }
                }
                if read_accounts {
                    let result = connection
                        .prepare("SELECT id FROM accounts ORDER BY id")
                        .and_then(|mut statement| {
                            statement
                                .query_map([], |row| row.get::<_, String>(0))?
                                .collect::<Result<Vec<_>, _>>()
                        });
                    match result {
                        Ok(ids) => {
                            accounts = ids.into_iter().collect();
                            let report = format!("control account count: {}", accounts.len());
                            println!("ok  {report}");
                            reports.push(report);
                        }
                        Err(_) => failures.push(
                            "control account count could not be read; remedy: repair or restore control.sqlite3.".into(),
                        ),
                    }
                    // An account that has not been opened since an upgrade
                    // still runs on the old content schema. Name it here, so a
                    // deploy can finish the job before the loops reach it.
                    match connection
                        .prepare("SELECT username, content_schema_version FROM accounts WHERE content_checked_at_ms IS NOT NULL AND content_schema_version < ?1 ORDER BY username, id")
                        .and_then(|mut statement| {
                            statement
                                .query_map([eggui_store::SCHEMA_VERSION], |row| {
                                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                                })?
                                .collect::<Result<Vec<_>, _>>()
                        })
                    {
                        Ok(lagging) if lagging.is_empty() => println!(
                            "ok  every checked account content schema is current (v{})",
                            eggui_store::SCHEMA_VERSION
                        ),
                        Ok(lagging) => {
                            let names = lagging
                                .iter()
                                .map(|(username, version)| format!("{username} (v{version})"))
                                .collect::<Vec<_>>()
                                .join(", ");
                            println!(
                                "ok  content schema lags this binary on {} account(s): {names}; remedy: run `eggui migrate --accounts all`.",
                                lagging.len()
                            );
                            reports.push(format!(
                                "content schema lagging on {} account(s)",
                                lagging.len()
                            ));
                        }
                        Err(_) => {}
                    }
                }
            }
            Err(_) => failures.push(
                "control database could not be opened; remedy: restore a readable control.sqlite3."
                    .into(),
            ),
        }
        }
    }

    let accounts_dir = data_dir.join("accounts");
    let mut disk_roots = BTreeSet::new();
    if accounts_dir.exists() {
        match require_real_directory(&accounts_dir, "Accounts directory") {
            Ok(()) => match fs::read_dir(&accounts_dir) {
                Ok(entries) => {
                    for entry in entries {
                        match entry {
                            Ok(entry) => {
                                let id = entry.file_name().to_string_lossy().into_owned();
                                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                                    disk_roots.insert(id);
                                }
                            }
                            Err(_) => failures.push(
                                "an account root could not be inspected; remedy: repair the accounts directory permissions.".into(),
                            ),
                        }
                    }
                }
                Err(_) => failures.push(
                    "account roots could not be scanned; remedy: repair the accounts directory permissions.".into(),
                ),
            },
            Err(error) => failures.push(format!(
                "account roots are unavailable: {error}; remedy: replace accounts with a real directory."
            )),
        }
    }
    let capacity = crate::capacity::NodeCapacityConfig::from_env();
    let bound = capacity.max_open_accounts;
    let pool = store_pool_size();
    let cache_kib = eggui_store::pool::configured_cache_size_kib() as u64;
    let page_cache_kib = u64::try_from(bound)
        .unwrap_or(u64::MAX)
        .saturating_mul(pool)
        .saturating_mul(cache_kib);
    let report = format!(
        "node capacity: EGGUI_MAX_OPEN_ACCOUNTS={bound} (1..=256), EGGUI_NODE_MAX_STREAMS={} (1..=4096), EGGUI_STORE_CACHE_KIB={cache_kib} (512..=65536 KiB), EGGUI_STORE_POOL={pool}; estimated maximum SQLite page-cache footprint: {page_cache_kib} KiB ({bound} × {pool} × {cache_kib}); excludes per-runtime overhead and other memory; on-disk account roots: {}",
        capacity.node_max_streams,
        disk_roots.len()
    );
    println!("ok  {report}");
    reports.push(report);
    // The doctor reports the descriptor budget. The doctor
    // is a separate process, so it cannot see the running server's open
    // descriptors; it reports the host limit and the worst-case footprint
    // of the bound instead.
    if let Some(limit) = descriptor_limit() {
        let per_runtime = descriptors_per_runtime();
        let footprint = u64::try_from(bound).unwrap_or(u64::MAX) * per_runtime;
        let report = format!(
            "open descriptor limit: {limit}; worst-case footprint at the runtime bound: {footprint} descriptors (an estimate of {per_runtime} per open runtime: {DESCRIPTORS_PER_RUNTIME_BASE} files plus {pool} content-database connections)",
            pool = store_pool_size()
        );
        println!("ok  {report}");
        reports.push(report);
        if limit < footprint {
            failures.push(format!(
                "the descriptor limit ({limit}) is below the worst-case runtime footprint ({footprint}); remedy: raise the limit or lower the open-runtime bound."
            ));
        }
    }
    for id in &accounts {
        if crate::accounts::paths::AccountPaths::new(data_dir, id).is_err() {
            failures.push(format!(
                "account {id} has an invalid id; remedy: repair its control-plane account record."
            ));
            continue;
        }
        let root = data_dir.join("accounts").join(id);
        if let Err(error) = require_real_directory(&root, "Account root") {
            failures.push(format!(
                "account {id} failed to open: {error}; remedy: restore its account root."
            ));
            continue;
        }
        let database = root.join("eggui.sqlite3");
        if let Err(error) = require_regular_file(&database, "Account database") {
            failures.push(format!(
                "account {id} failed to open: {error}; remedy: restore its content database."
            ));
            continue;
        }
        match Connection::open_with_flags(&database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) {
            Ok(connection) => {
                match connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0)) {
                    Ok(version) => {
                        let report = format!("account {id} content schema version v{version}");
                        println!("ok  {report}");
                        reports.push(report);
                        if version != SCHEMA_VERSION {
                            let remedy = if version < SCHEMA_VERSION {
                                "restart EggUI to apply the supported content migrations"
                            } else {
                                "run a binary that supports this newer content schema"
                            };
                            failures.push(format!(
                                "account {id} content schema version v{version} does not match supported v{SCHEMA_VERSION}; remedy: {remedy}."
                            ));
                        }
                    }
                    Err(_) => failures.push(format!(
                        "account {id} content schema version could not be read; remedy: restore a readable account database."
                    )),
                }
                match connection.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0)) {
                    Ok(integrity) if integrity == "ok" => {}
                    _ => failures.push(format!(
                        "account {id} database integrity check failed; remedy: restore the account from a verified backup."
                    )),
                }
            }
            Err(_) => failures.push(format!(
                "account {id} failed to open: database is unreadable; remedy: restore its content database."
            )),
        }
    }
    if !inventory_known {
        // A plane that could not be read lists nothing, and comparing would
        // report every local root as an orphan: the comparison is skipped.
        accounts.extend(disk_roots.iter().cloned());
    }
    for id in disk_roots.difference(&accounts) {
        failures.push(format!(
            "account root {id} is not registered in control.sqlite3; remedy: reconcile the root with the control-plane account records."
        ));
    }
}

fn path_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("Local data path could not be inspected.".into()),
    }
}

fn require_real_directory(path: &Path, label: &str) -> Result<(), String> {
    let meta =
        fs::symlink_metadata(path).map_err(|_| format!("{label} could not be inspected."))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(format!("{label} must be a real directory."));
    }
    Ok(())
}

/// The descriptor cost of one open account runtime, excluding its pooled
/// database connections. A runtime holds a provider file, an MCP
/// configuration and the attachment, coding and library directories.
const DESCRIPTORS_PER_RUNTIME_BASE: u64 = 16;

/// How many content-database connections one open runtime holds.
fn store_pool_size() -> u64 {
    u64::try_from(eggui_store::pool::configured_pool_size()).unwrap_or(1)
}

/// The descriptor cost of one open account runtime, estimated.
fn descriptors_per_runtime() -> u64 {
    DESCRIPTORS_PER_RUNTIME_BASE + store_pool_size()
}

/// The host's open-descriptor limit, when the platform reports one.
/// The cast is needed where `rlim_t` is narrower than `u64`; it is redundant
/// on the platforms where the two are the same width.
#[allow(clippy::unnecessary_cast)]
fn descriptor_limit() -> Option<u64> {
    #[cfg(unix)]
    {
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: the limit structure is a plain value and the call only
        // writes into it.
        if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
            return None;
        }
        Some(limit.rlim_cur as u64)
    }
    #[cfg(not(unix))]
    {
        None
    }
}

fn require_regular_file(path: &Path, label: &str) -> Result<(), String> {
    let meta =
        fs::symlink_metadata(path).map_err(|_| format!("{label} could not be inspected."))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("{label} must be a regular file."));
    }
    Ok(())
}

fn snapshot_database(
    source_path: &Path,
    snapshot_path: &Path,
    max_schema: i64,
    scrub_mcp_state: bool,
) -> Result<i64, String> {
    let source = Connection::open_with_flags(
        source_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "Database could not be opened for backup.")?;
    source
        .busy_timeout(Duration::from_secs(10))
        .map_err(|_| "Database busy timeout could not be set.")?;
    let mut destination =
        Connection::open(snapshot_path).map_err(|_| "Database snapshot could not be created.")?;
    let backup = Backup::new(&source, &mut destination)
        .map_err(|_| "Consistent database snapshot could not be started.")?;
    backup
        .run_to_completion(128, Duration::from_millis(25), None)
        .map_err(|_| "Consistent database snapshot failed.")?;
    drop(backup);
    drop(destination);

    let snapshot_db = Connection::open_with_flags(
        snapshot_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "Database snapshot could not be verified.")?;
    let integrity: String = snapshot_db
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|_| "Database integrity check failed.")?;
    if integrity != "ok" {
        return Err("Database integrity check failed.".into());
    }
    let schema: i64 = snapshot_db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|_| "Database schema version could not be read.")?;
    if schema > max_schema {
        return Err("Database schema is newer than this EggUI binary supports.".into());
    }
    if scrub_mcp_state {
        scrub_snapshot_mcp_state(&snapshot_db)?;
    }
    drop(snapshot_db);
    set_snapshot_files_private(snapshot_path)?;
    Ok(schema)
}

fn scrub_snapshot_mcp_state(snapshot_db: &Connection) -> Result<(), String> {
    // Approval rows are machine-local capability state and must not survive a restore.
    let has_mcp_metadata: bool = snapshot_db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='mcp_tool_metadata')",
            [],
            |row| row.get(0),
        )
        .map_err(|_| "Database schema could not be inspected.")?;
    if has_mcp_metadata {
        snapshot_db
            .execute_batch("DELETE FROM mcp_tool_metadata; VACUUM;")
            .map_err(|_| "MCP metadata could not be removed from the snapshot.")?;
    }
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
    Ok(())
}

fn read_attachment_summary(
    connection: &Connection,
    account_id: &str,
) -> Result<AttachmentSummary, String> {
    let backend = read_account_backend(connection, account_id)?;
    let (object_count, total_bytes) = if table_exists(connection, "attachment_objects") {
        connection
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(bytes), 0) FROM attachment_objects WHERE account_id = ?1",
                [account_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| {
                "Attachment object facts could not be read; repair control.sqlite3 and retry the backup."
            })?
    } else {
        (0, 0)
    };
    Ok(AttachmentSummary {
        backend,
        object_count,
        total_bytes,
    })
}

fn read_account_backend(connection: &Connection, account_id: &str) -> Result<String, String> {
    if !table_exists(connection, "server_settings") {
        return Ok("local".into());
    }
    let key = crate::blob_ops::backend_setting_key(account_id);
    connection
        .query_row(
            "SELECT value FROM server_settings WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()
        .map(|backend| backend.unwrap_or_else(|| "local".into()))
        .map_err(|_| {
            "Attachment backend could not be read; repair control.sqlite3 and retry the operation."
                .into()
        })
}

fn omit_account_attachment_files(
    account_id: &str,
    payloads: &mut BTreeMap<String, PathBuf>,
    directories: &mut BTreeSet<String>,
) {
    let prefix = format!("accounts/{account_id}/attachments");
    payloads.retain(|path, _| path != &prefix && !path.starts_with(&format!("{prefix}/")));
    directories.retain(|path| path != &prefix && !path.starts_with(&format!("{prefix}/")));
}

fn read_adopted_account(control_database: &Path) -> Result<Option<String>, String> {
    let connection =
        Connection::open_with_flags(control_database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| "Control database snapshot could not be read.")?;
    if !table_exists(&connection, "server_settings") {
        return Ok(None);
    }
    connection
        .query_row(
            "SELECT value FROM server_settings WHERE key = 'adopted_account'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| "Adoption status could not be read from the control database.".into())
}

fn legacy_content_exists(data_dir: &Path) -> Result<bool, String> {
    for name in [
        "eggui.sqlite3",
        "providers.toml",
        "mcp.toml",
        "plugins.toml",
        "attachments",
        "coding",
        "library",
        "space",
        "exports",
    ] {
        if path_exists(&data_dir.join(name))? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn collect_legacy_root(
    data_dir: &Path,
    scratch: &Path,
    payloads: &mut BTreeMap<String, PathBuf>,
    directories: &mut BTreeSet<String>,
    sequence: &mut usize,
) -> Result<Option<i64>, String> {
    let database = data_dir.join("eggui.sqlite3");
    let mut schema = None;
    let mut attachment_ids = BTreeSet::new();
    if path_exists(&database)? {
        require_regular_file(&database, "Legacy conversation database")?;
        let (version, ids) = add_content_database(
            &database,
            data_dir,
            "eggui.sqlite3",
            scratch,
            payloads,
            sequence,
            true,
        )?;
        schema = Some(version);
        attachment_ids = ids;
    }
    for name in ["providers.toml", "mcp.toml", "plugins.toml"] {
        let path = data_dir.join(name);
        if path_exists(&path)? {
            require_regular_file(&path, "Legacy configuration file")?;
            add_archive_file(&path, name, scratch, payloads, sequence)?;
        }
    }
    for name in ["coding", "library", "space", "exports"] {
        let path = data_dir.join(name);
        if path_exists(&path)? {
            collect_tree(&path, name, scratch, payloads, directories, sequence, true)?;
        }
    }
    let attachment_dir = data_dir.join("attachments");
    if path_exists(&attachment_dir)? {
        require_real_directory(&attachment_dir, "Legacy attachment directory")?;
        directories.insert("attachments".into());
        if schema.is_none() {
            collect_tree(
                &attachment_dir,
                "attachments",
                scratch,
                payloads,
                directories,
                sequence,
                true,
            )?;
        } else {
            for id in attachment_ids {
                validate_attachment(data_dir, &id).map_err(|error| {
                    format!(
                        "Referenced attachment {id} is invalid ({error}); backup was not published."
                    )
                })?;
                for extension in ["blob", "json"] {
                    let filename = format!("{id}.{extension}");
                    let path = attachment_dir.join(&filename);
                    add_archive_file(
                        &path,
                        &format!("attachments/{filename}"),
                        scratch,
                        payloads,
                        sequence,
                    )?;
                }
            }
        }
    } else if !attachment_ids.is_empty() {
        return Err("Referenced attachment directory is missing; backup was not published.".into());
    }
    Ok(schema)
}

fn collect_tree(
    root: &Path,
    archive_prefix: &str,
    scratch: &Path,
    payloads: &mut BTreeMap<String, PathBuf>,
    directories: &mut BTreeSet<String>,
    sequence: &mut usize,
    validate_attachments: bool,
) -> Result<(), String> {
    require_real_directory(root, "Content directory")?;
    directories.insert(archive_prefix.to_owned());
    collect_tree_entries(
        root,
        root,
        archive_prefix,
        scratch,
        payloads,
        directories,
        sequence,
        validate_attachments,
    )
}

#[allow(clippy::too_many_arguments)]
fn collect_tree_entries(
    root: &Path,
    directory: &Path,
    archive_prefix: &str,
    scratch: &Path,
    payloads: &mut BTreeMap<String, PathBuf>,
    directories: &mut BTreeSet<String>,
    sequence: &mut usize,
    validate_attachments: bool,
) -> Result<(), String> {
    let entries = fs::read_dir(directory).map_err(|_| "Content directory could not be scanned.")?;
    for entry in entries {
        let entry = entry.map_err(|_| "Content entry could not be inspected.")?;
        let path = entry.path();
        let meta =
            fs::symlink_metadata(&path).map_err(|_| "Content entry could not be inspected.")?;
        if meta.file_type().is_symlink() {
            return Err("Backup input contains a symbolic link.".into());
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| "Content path escaped its root.")?;
        let relative = archive_relative_path(relative)?;
        let archive_name = format!("{archive_prefix}/{relative}");
        if meta.is_dir() {
            directories.insert(archive_name.clone());
            collect_tree_entries(
                root,
                &path,
                archive_prefix,
                scratch,
                payloads,
                directories,
                sequence,
                validate_attachments,
            )?;
        } else if meta.is_file() {
            let root_database = relative == "eggui.sqlite3";
            if root_database {
                let _ = add_content_database(
                    &path,
                    root,
                    &archive_name,
                    scratch,
                    payloads,
                    sequence,
                    validate_attachments,
                )?;
            } else if !is_sqlite_sidecar(&relative) {
                add_archive_file(&path, &archive_name, scratch, payloads, sequence)?;
            }
        } else {
            return Err("Backup input contains a non-regular file.".into());
        }
    }
    Ok(())
}

fn archive_relative_path(path: &Path) -> Result<String, String> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(value) => {
                let value = value
                    .to_str()
                    .ok_or_else(|| "Backup input path is not valid UTF-8.".to_owned())?;
                if value.contains('\\') || value.is_empty() {
                    return Err("Backup input contains an unsafe path.".into());
                }
                parts.push(value);
            }
            _ => return Err("Backup input contains an unsafe path.".into()),
        }
    }
    if parts.is_empty() {
        return Err("Backup input contains an empty path.".into());
    }
    Ok(parts.join("/"))
}

pub(crate) fn is_sqlite_sidecar(relative: &str) -> bool {
    matches!(
        relative,
        "eggui.sqlite3-wal" | "eggui.sqlite3-shm" | "eggui.sqlite3-journal"
    )
}

fn add_content_database(
    source: &Path,
    data_root: &Path,
    archive_name: &str,
    scratch: &Path,
    payloads: &mut BTreeMap<String, PathBuf>,
    sequence: &mut usize,
    validate_attachments: bool,
) -> Result<(i64, BTreeSet<String>), String> {
    preflight_backup_schema(source)?;
    let snapshot = scratch.join(format!("content-db-{}.sqlite3", *sequence));
    *sequence += 1;
    let schema = snapshot_database(source, &snapshot, SCHEMA_VERSION, true)?;
    let connection =
        Connection::open_with_flags(&snapshot, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| "Database snapshot could not be inspected.")?;
    let ids = referenced_ids(&connection)?;
    drop(connection);
    for id in &ids {
        if Uuid::parse_str(id).is_err() {
            return Err("Database contains an invalid attachment reference.".into());
        }
        if validate_attachments {
            validate_attachment(data_root, id).map_err(|error| {
                format!(
                    "Referenced attachment {id} is invalid ({error}); backup was not published."
                )
            })?;
        }
    }
    payloads.insert(archive_name.to_owned(), snapshot);
    Ok((schema, ids))
}

fn add_archive_file(
    source: &Path,
    archive_name: &str,
    scratch: &Path,
    payloads: &mut BTreeMap<String, PathBuf>,
    sequence: &mut usize,
) -> Result<(), String> {
    require_regular_file(source, "Backup input file")?;
    let archived_path = if Path::new(archive_name)
        .file_name()
        .is_some_and(|name| name == "providers.toml")
    {
        let output = scratch.join(format!("providers-{}.toml", *sequence));
        *sequence += 1;
        scrub_provider_file(source, &output)?;
        output
    } else {
        source.to_path_buf()
    };
    payloads.insert(archive_name.to_owned(), archived_path);
    Ok(())
}

fn scrub_provider_file(source: &Path, destination: &Path) -> Result<(), String> {
    let text =
        fs::read_to_string(source).map_err(|_| "Provider configuration could not be read.")?;
    let mut value: toml::Value = toml::from_str(&text)
        .map_err(|_| "Provider configuration could not be safely scrubbed.")?;
    if let Some(connections) = value
        .get_mut("connections")
        .and_then(toml::Value::as_array_mut)
    {
        for connection in connections {
            if let Some(fields) = connection.as_table_mut() {
                fields.remove("api_key");
            }
        }
    }
    let scrubbed = toml::to_string_pretty(&value)
        .map_err(|_| "Provider configuration could not be safely scrubbed.")?;
    fs::write(destination, scrubbed)
        .map_err(|_| "Provider configuration snapshot could not be created.")?;
    set_private(&File::open(destination).map_err(|_| "Provider snapshot could not be secured.")?)?;
    Ok(())
}

pub fn restore(archive_path: &Path, data_dir: &Path) -> Result<PathBuf, String> {
    restore_inner(archive_path, data_dir, |_| Ok(()), true)
}

#[cfg(test)]
fn restore_with_hook<F>(archive_path: &Path, data_dir: &Path, hook: F) -> Result<PathBuf, String>
where
    F: FnMut(RestoreHookPoint) -> Result<(), String>,
{
    restore_inner(archive_path, data_dir, hook, false)
}

fn restore_inner<F>(
    archive_path: &Path,
    data_dir: &Path,
    mut hook: F,
    recover_on_error: bool,
) -> Result<PathBuf, String>
where
    F: FnMut(RestoreHookPoint) -> Result<(), String>,
{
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
    recover_interrupted_restore(data_dir)?;

    let token = Uuid::new_v4().to_string();
    let stage = parent.join(format!(
        "{}{token}",
        restore_artifact_prefix(data_dir, "restore")
    ));
    let rollback = parent.join(format!(
        "{}{token}",
        restore_artifact_prefix(data_dir, "rollback")
    ));
    fs::create_dir(&stage).map_err(|_| "Restore staging directory could not be created.")?;
    if let Err(error) = set_private_dir(&stage) {
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }
    let journal_path = restore_journal_path(data_dir);
    let result = (|| {
        extract_archive(archive_path, &stage)?;
        validate_staged(&stage)?;
        fs::remove_file(stage.join("manifest.json"))
            .map_err(|_| "Validated backup manifest could not be removed from restored data.")?;
        hook(RestoreHookPoint::DirectorySync)?;
        sync_staged_tree(&stage)?;

        let had_target = match fs::symlink_metadata(data_dir) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
                return Err("Restore destination must be a real directory.".into());
            }
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => return Err("Restore destination could not be inspected.".into()),
        };
        let mut journal = RestoreJournal {
            version: RESTORE_JOURNAL_VERSION,
            state: RestoreState::Prepared,
            token: token.clone(),
            staging: stage.file_name().unwrap().to_string_lossy().into_owned(),
            rollback: rollback.file_name().unwrap().to_string_lossy().into_owned(),
            had_target,
        };
        write_restore_journal(&journal_path, &journal, true)?;
        hook(RestoreHookPoint::PreparedJournal)?;

        if had_target {
            fs::rename(data_dir, &rollback)
                .map_err(|_| "Existing data could not be preserved before restore.".to_owned())?;
            set_private_dir(&rollback)?;
            hook(RestoreHookPoint::OldMovedRename)?;
            sync_directory(parent)?;
        }
        journal.state = RestoreState::OldMoved;
        write_restore_journal(&journal_path, &journal, false)?;
        hook(RestoreHookPoint::OldMovedJournal)?;

        fs::rename(&stage, data_dir).map_err(|_| {
            "Validated restore could not be installed; previous data was preserved.".to_owned()
        })?;
        sync_directory(parent)?;
        hook(RestoreHookPoint::InstallRename)?;
        journal.state = RestoreState::Installed;
        write_restore_journal(&journal_path, &journal, false)?;
        hook(RestoreHookPoint::InstalledJournal)?;
        remove_restore_journal(&journal_path, parent)?;
        if had_target {
            Ok(rollback)
        } else {
            Ok(PathBuf::new())
        }
    })();

    match result {
        Ok(rollback) => Ok(rollback),
        Err(original) => {
            if journal_path.exists() && recover_on_error {
                if let Err(recovery) = recover_interrupted_restore(data_dir) {
                    return Err(format!("{original} Recovery is still required: {recovery}"));
                }
            } else if !journal_path.exists() && stage.exists() {
                let _ = fs::remove_dir_all(&stage);
            }
            Err(original)
        }
    }
}

/// Verify all S3-backed attachment references after restoring a data directory.
pub async fn verify_restored_bucket(data_dir: &Path) -> Result<(), String> {
    let control = open_restored_control(data_dir).await?;
    let s3_accounts = restored_s3_accounts(&control).await?;
    if s3_accounts.is_empty() {
        return Ok(());
    }
    let store = match crate::blob_service::s3_store() {
        Ok(Some(store)) => store,
        Ok(None) => {
            let (account_id, hash) = &s3_accounts[0];
            return Err(format!(
                "Account {account_id} attachment {hash}: EGGUI_S3_BUCKET is not configured; configure the S3 bucket and retry restore verification."
            ));
        }
        Err(_) => {
            let (account_id, hash) = &s3_accounts[0];
            return Err(format!(
                "Account {account_id} attachment {hash}: the S3 bucket could not be reached; check the EGGUI_S3_* configuration and retry restore verification."
            ));
        }
    };
    verify_restored_bucket_with_store(data_dir, store.as_ref()).await
}

/// Verify a restored data directory against a supplied bucket store.
///
/// The shipped restore command resolves the configured bucket and then
/// verifies the restored tree; the gate supplies a test store so a complete,
/// missing and tampered bucket are covered without environment configuration.
pub(crate) async fn verify_restored_bucket_with_store(
    data_dir: &Path,
    store: &dyn crate::blob::BlobStore,
) -> Result<(), String> {
    let control = open_restored_control(data_dir).await?;
    let s3_accounts = restored_s3_accounts(&control).await?;
    if s3_accounts.is_empty() {
        return Ok(());
    }
    verify_accounts_in_bucket(&control, &s3_accounts, store).await
}

async fn open_restored_control(data_dir: &Path) -> Result<eggui_control::ControlStore, String> {
    let control_path = data_dir.join("control.sqlite3");
    require_regular_file(&control_path, "Restored control database")?;
    eggui_control::ControlStore::open(&control_path)
        .await
        .map_err(|_| {
            "Restored control database could not be opened; repair control.sqlite3 and retry bucket verification."
                .to_owned()
        })
}

async fn restored_s3_accounts(
    control: &eggui_control::ControlStore,
) -> Result<Vec<(String, String)>, String> {
    let accounts = control.list_accounts().await.map_err(|_| {
        "Restored control accounts could not be read; repair control.sqlite3 and retry bucket verification."
            .to_owned()
    })?;
    let mut s3_accounts = Vec::new();
    for account in accounts {
        let backend = crate::blob_ops::account_backend(control, &account.id)
            .await
            .map_err(|_| {
                format!(
                    "Account {} attachment <unknown hash>: backend could not be read; repair control.sqlite3 and retry bucket verification.",
                    account.id
                )
            })?;
        if backend == "s3" {
            let hash = control
                .list_attachment_objects(&account.id)
                .await
                .ok()
                .and_then(|objects| objects.first().map(|object| object.sha256.clone()))
                .unwrap_or_else(|| "<no referenced hash>".into());
            s3_accounts.push((account.id, hash));
        }
    }
    Ok(s3_accounts)
}

async fn verify_accounts_in_bucket(
    control: &eggui_control::ControlStore,
    s3_accounts: &[(String, String)],
    store: &dyn crate::blob::BlobStore,
) -> Result<(), String> {
    for (account_id, _) in s3_accounts {
        let report = crate::blob_ops::backup::verify_restore(store, control, account_id)
            .await
            .map_err(|_| {
                format!(
                    "Account {account_id} attachment <unknown hash> could not be checked; repair attachment metadata and retry bucket verification."
                )
            })?;
        let mut problems = Vec::new();
        problems.extend(report.missing.into_iter().map(|hash| {
            format!("Account {account_id} attachment {hash} is missing from the S3 bucket.")
        }));
        problems.extend(report.mismatched.into_iter().map(|hash| {
            format!("Account {account_id} attachment {hash} does not match its recorded hash.")
        }));
        problems.extend(report.unreachable.into_iter().map(|entry| {
            let hash = entry
                .split_once(':')
                .map(|(hash, _)| hash)
                .unwrap_or(entry.as_str());
            format!("Account {account_id} attachment {hash} could not be reached in the S3 bucket.")
        }));
        if !problems.is_empty() {
            return Err(problems.join(" "));
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn doctor(data_dir: &Path, config_dir: &Path, bundled_assets: bool) -> Result<(), String> {
    let config = crate::hosting::PublicConfig {
        bind: "127.0.0.1:4173".parse().expect("static loopback address"),
        public_url: None,
        trust_proxy: None,
    };
    doctor_with_hosting(
        data_dir,
        config_dir,
        bundled_assets,
        &config,
        DoctorControl::Sqlite,
    )
}

pub fn doctor_with_hosting(
    data_dir: &Path,
    config_dir: &Path,
    bundled_assets: bool,
    hosting: &crate::hosting::PublicConfig,
    control: DoctorControl,
) -> Result<(), String> {
    let mut failures = Vec::new();
    let mut reports = Vec::new();
    check_dir(data_dir, "data directory", &mut failures);
    check_dir(config_dir, "config directory", &mut failures);
    if bundled_assets {
        println!("ok  compiled web assets are embedded in this binary");
    } else {
        failures.push("compiled web assets are missing from this binary".into());
    }
    let journal_path = restore_journal_path(data_dir);
    match restore_artifacts(data_dir) {
        Ok(artifacts) => {
            for artifact in artifacts {
                if artifact == journal_path {
                    println!(
                        "warning  interrupted restore journal at {} (serve or restore will reconcile it)",
                        artifact.display()
                    );
                    failures.push("interrupted restore journal needs reconciliation".into());
                } else {
                    println!(
                        "warning  preserved restore rollback at {}; verify restored data before manual removal",
                        artifact.display()
                    );
                }
            }
        }
        Err(_) => failures.push("restore recovery artifacts could not be inspected".into()),
    }
    let shared_control = matches!(control, DoctorControl::Shared(_));
    if shared_control
        || data_dir.join("control.sqlite3").exists()
        || data_dir.join("accounts").exists()
    {
        doctor_control_accounts(data_dir, control, &mut failures, &mut reports);
    } else {
        let database = data_dir.join("eggui.sqlite3");
        if database.exists() {
            let version = eggui_store::preflight_schema(&database);
            match Connection::open_with_flags(&database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            {
                Ok(connection) => {
                    check_private_file(&database, &mut failures);
                    match connection
                        .query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))
                    {
                        Ok(result) if result == "ok" => println!("ok  database integrity"),
                        _ => failures.push("database integrity check failed".into()),
                    }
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
                            Err(_) => {
                                failures.push("attachment references could not be read".into())
                            }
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
    doctor_global_provider_secrets(data_dir, &mut failures);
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
    doctor_hosting(data_dir, hosting, &mut failures);
    if failures.is_empty() {
        println!("EggUI doctor: all checks passed");
        Ok(())
    } else {
        for failure in &failures {
            eprintln!("error  {failure}");
        }
        let details = reports
            .into_iter()
            .chain(failures)
            .collect::<Vec<_>>()
            .join("; ");
        Err(format!("EggUI doctor found problems: {details}"))
    }
}

#[derive(Deserialize)]
struct DoctorGlobalProviderCatalog {
    #[serde(default = "default_global_provider_catalog_version")]
    version: u32,
    #[serde(default)]
    connections: Vec<eggui_integrations::catalog::ProviderConnection>,
}

fn default_global_provider_catalog_version() -> u32 {
    1
}

/// Verify that enabled global-provider metadata has a matching private
/// credential entry. Never print credential values; environment variable names
/// are safe to identify because they are configuration keys, not secrets.
fn doctor_global_provider_secrets(data_dir: &Path, failures: &mut Vec<String>) {
    let control_path = data_dir.join("control.sqlite3");
    let secrets_path = data_dir.join("global-providers.toml");
    let journal_path = data_dir.join(crate::global_providers::GLOBAL_PROVIDER_JOURNAL_FILENAME);
    match path_exists(&journal_path) {
        Ok(false) => {}
        Ok(true) => {
            let readable = match fs::symlink_metadata(&journal_path) {
                Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
                    #[cfg(unix)]
                    let private = metadata.permissions().mode() & 0o777 == 0o600;
                    #[cfg(not(unix))]
                    let private = true;
                    private && File::open(&journal_path).is_ok()
                }
                _ => false,
            };
            let state = if readable { "is pending" } else { "is unreadable" };
            failures.push(format!(
                "global provider write-ahead journal {} {state}; remedy: restart EggUI to replay it; if it remains, restore the matching private server backup or repair the provider in Admin → Providers.",
                crate::global_providers::GLOBAL_PROVIDER_JOURNAL_FILENAME
            ));
        }
        Err(_) => failures.push(format!(
            "global provider write-ahead journal {} could not be inspected; remedy: repair data-directory permissions and rerun doctor.",
            crate::global_providers::GLOBAL_PROVIDER_JOURNAL_FILENAME
        )),
    }
    let control_exists = match path_exists(&control_path) {
        Ok(exists) => exists,
        Err(error) => {
            failures.push(format!(
                "global provider metadata could not be checked: {error}"
            ));
            return;
        }
    };
    let secrets_exist = match path_exists(&secrets_path) {
        Ok(exists) => exists,
        Err(error) => {
            failures.push(format!(
                "global provider secrets could not be checked: {error}"
            ));
            return;
        }
    };
    if !control_exists {
        if secrets_exist {
            failures.push("global-providers.toml exists without control.sqlite3; remedy: restore the matching private control database or remove the orphaned secrets file.".into());
        }
        return;
    }
    let connection = match Connection::open_with_flags(
        &control_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) {
        Ok(connection) => connection,
        Err(_) => {
            failures.push("global provider metadata could not be read; remedy: restore control.sqlite3 and rerun doctor.".into());
            return;
        }
    };
    if !table_exists(&connection, "global_providers") {
        if secrets_exist {
            failures.push("global-providers.toml exists but the control database has no global provider table; remedy: restore the matching control database.".into());
        }
        return;
    }
    let providers = match connection
        .prepare(
            "SELECT id, name, base_url, discovery_url, enabled FROM global_providers ORDER BY id",
        )
        .and_then(|mut statement| {
            let rows = statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, i64>(4)? != 0,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        }) {
        Ok(providers) => providers,
        Err(_) => {
            failures.push("global provider metadata could not be read; remedy: restore a valid control.sqlite3.".into());
            return;
        }
    };
    if secrets_exist {
        check_private_file(&secrets_path, failures);
    }
    let catalog = if secrets_exist {
        let regular_file = fs::symlink_metadata(&secrets_path)
            .is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink());
        if !regular_file {
            None
        } else {
            match fs::read_to_string(&secrets_path)
                .ok()
                .and_then(|text| toml::from_str::<DoctorGlobalProviderCatalog>(&text).ok())
            {
                Some(catalog) if catalog.version == 1 => Some(catalog),
                _ => {
                    failures.push("global provider secrets are not a valid provider catalog; remedy: restore global-providers.toml or re-enter credentials in Admin → Providers.".into());
                    None
                }
            }
        }
    } else {
        None
    };
    let metadata_ids = providers
        .iter()
        .map(|(id, _, _, _, _)| id.clone())
        .collect::<BTreeSet<_>>();
    if let Some(catalog) = catalog.as_ref() {
        for provider in &catalog.connections {
            if !metadata_ids.contains(&provider.id) {
                failures.push(format!("global provider secret entry {} has no control metadata row; remedy: restore the matching control database or remove the stale private entry.", provider.id));
            }
        }
    }
    for (id, name, base_url, discovery_url, enabled) in providers {
        if !enabled {
            continue;
        }
        let Some(provider) = catalog
            .as_ref()
            .and_then(|catalog| catalog.connections.iter().find(|entry| entry.id == id))
        else {
            failures.push(format!("global provider {id} has no credential entry in global-providers.toml; remedy: restore that private file or re-enter the credential in Admin → Providers."));
            continue;
        };
        if provider.name != name
            || provider.base_url != base_url
            || provider.models_url != discovery_url
        {
            failures.push(format!("global provider {id} metadata does not match its private catalog entry; remedy: restore the matching private file or update the provider in Admin → Providers."));
            continue;
        }
        let has_inline_key = provider
            .api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty());
        let env_name = provider
            .api_key_env
            .as_deref()
            .filter(|name| !name.trim().is_empty());
        if !has_inline_key && env_name.is_none() {
            failures.push(format!("global provider {id} has no configured credential; remedy: add a key or disable the provider in Admin → Providers."));
        } else if let Some(name) = env_name
            && std::env::var_os(name).is_none()
        {
            eprintln!(
                "warning  global provider {id} secret environment variable {name} is not set"
            );
        }
    }
}

const MIN_DOCTOR_DISK_HEADROOM_BYTES: u64 = 1024 * 1024 * 1024;

fn doctor_hosting(
    data_dir: &Path,
    config: &crate::hosting::PublicConfig,
    failures: &mut Vec<String>,
) {
    let control_path = data_dir.join("control.sqlite3");
    let must_change_password = if control_path.exists() {
        Connection::open_with_flags(&control_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .ok()
            .and_then(|connection| {
                connection
                    .query_row(
                        "SELECT COUNT(*) FROM accounts WHERE must_change_password != 0",
                        [],
                        |row| row.get::<_, i64>(0),
                    )
                    .ok()
            })
            .map(|count| count > 0)
    } else {
        // A fresh install creates the default administrator with a forced change.
        Some(true)
    };
    let password_must_change = must_change_password.unwrap_or(true);
    let url = config.public_url.as_deref().unwrap_or("not configured");
    println!(
        "ok  hosted bind configuration: {} ; public URL: {}; trusted proxy: {}",
        config.bind,
        url,
        if config.trust_proxy.is_some() {
            "enabled"
        } else {
            "disabled"
        }
    );
    if let Some(must_change) = must_change_password {
        if must_change {
            println!("warning  bootstrap administrator password change is still required");
        } else {
            println!("ok  bootstrap administrator password has been changed");
        }
    } else {
        failures.push(
            "bootstrap password state could not be read; remedy: repair or restore control.sqlite3 before enabling remote access.".into(),
        );
    }
    if let Err(refusal) = crate::hosting::validate_startup(config, password_must_change) {
        failures.push(format!(
            "hosting startup {}: {}; remedy: {}.",
            refusal.code(),
            refusal.message(),
            refusal.remedy_message()
        ));
    }

    match server_lock(data_dir) {
        Ok(lock) => match lock.try_lock_exclusive() {
            Ok(()) => {
                println!("ok  data-directory server lock is available");
                drop(lock);
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => failures.push(
                "data_dir_in_use: another server holds the data-directory lock; remedy: stop that server before running maintenance or starting another instance.".into(),
            ),
            Err(_) => failures.push(
                "data-directory lock state could not be checked; remedy: repair permissions on the lock-file parent directory.".into(),
            ),
        },
        Err(_) => failures.push(
            "data-directory lock file could not be opened; remedy: make the lock-file parent directory writable by the EggUI user.".into(),
        ),
    }

    match std::process::Command::new("df")
        .arg("-Pk")
        .arg(nearest_existing_path(data_dir))
        .output()
    {
        Ok(output) if output.status.success() => {
            let available_kib = String::from_utf8_lossy(&output.stdout)
                .lines()
                .last()
                .and_then(|line| line.split_whitespace().nth(3))
                .and_then(|value| value.parse::<u64>().ok());
            match available_kib {
                Some(kib) => {
                    let available = kib.saturating_mul(1024);
                    println!(
                        "ok  disk headroom: {} MiB available (recommended minimum: 1024 MiB)",
                        available / (1024 * 1024)
                    );
                    if available < MIN_DOCTOR_DISK_HEADROOM_BYTES {
                        failures.push(
                            "disk headroom is below 1024 MiB; remedy: free space or move the data directory to a filesystem with at least 1 GiB available.".into(),
                        );
                    }
                }
                None => failures.push(
                    "disk headroom could not be parsed; remedy: verify that df -Pk reports filesystem availability for the data directory.".into(),
                ),
            }
        }
        _ => failures.push(
            "disk headroom could not be measured; remedy: install or restore the POSIX df utility and rerun doctor.".into(),
        ),
    }
}

fn preflight_backup_schema(path: &Path) -> Result<i64, String> {
    eggui_store::preflight_schema(path).map_err(|error| {
        if error.0 == "Conversation database is newer than this EggUI version." {
            "Database schema is newer than this EggUI backup tool supports.".into()
        } else {
            "Conversation database could not be opened for backup.".into()
        }
    })
}

fn preflight_restore_schema(path: &Path) -> Result<i64, String> {
    eggui_store::preflight_schema(path).map_err(|error| {
        if error.0 == "Conversation database is newer than this EggUI version." {
            "Backup format or database schema is not supported by this EggUI version.".into()
        } else {
            "Restored database schema could not be read.".into()
        }
    })
}

fn create_private_new(path: &Path) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(path)
        .map_err(|_| "Private temporary file could not be created.")?;
    set_private(&file)?;
    Ok(file)
}

fn set_snapshot_files_private(snapshot: &Path) -> Result<(), String> {
    for suffix in ["", "-journal", "-wal", "-shm"] {
        let mut name = snapshot.as_os_str().to_os_string();
        name.push(suffix);
        let path = PathBuf::from(name);
        if path.exists() {
            let file =
                File::open(path).map_err(|_| "Database snapshot file could not be secured.")?;
            set_private(&file)?;
        }
    }
    Ok(())
}

fn sync_extracted_file(path: &Path) -> Result<(), String> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|_| "Restored file could not be opened for sync.")?;
    set_private(&file)?;
    file.sync_all()
        .map_err(|_| "Restored file could not be synced to storage.".to_owned())
}

fn sync_staged_tree(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| "Restore staging directory could not be inspected.")?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err("Restore staging path is not a real directory.".into());
    }
    for entry in
        fs::read_dir(path).map_err(|_| "Restore staging directory could not be scanned.")?
    {
        let entry = entry.map_err(|_| "Restore staging entry could not be inspected.")?;
        let entry_path = entry.path();
        let meta = fs::symlink_metadata(&entry_path)
            .map_err(|_| "Restore staging entry could not be inspected.")?;
        if meta.file_type().is_symlink() {
            return Err("Restore staging contains a symbolic link.".into());
        }
        if meta.is_dir() {
            sync_staged_tree(&entry_path)?;
        } else if meta.is_file() {
            sync_extracted_file(&entry_path)?;
        } else {
            return Err("Restore staging contains a non-regular entry.".into());
        }
    }
    sync_directory(path)
}

fn restore_artifact_prefix(data_dir: &Path, kind: &str) -> String {
    let name = data_dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("eggui-data");
    format!(".eggui-{kind}-{name}-")
}

fn restore_journal_path(data_dir: &Path) -> PathBuf {
    let name = data_dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("eggui-data");
    parent_or_dot(data_dir).join(format!(".{name}.restore-journal.json"))
}

/// Caller must hold the exclusive server lock for this data directory.
pub fn recover_interrupted_restore(data_dir: &Path) -> Result<(), String> {
    let journal_path = restore_journal_path(data_dir);
    match fs::symlink_metadata(&journal_path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err("Restore journal could not be inspected.".into()),
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
            return Err(
                "Restore journal is not a regular file; refusing ambiguous recovery.".into(),
            );
        }
        Ok(_) => {}
    }
    let journal: RestoreJournal = serde_json::from_slice(
        &fs::read(&journal_path).map_err(|_| "Restore journal could not be read.".to_owned())?,
    )
    .map_err(|_| "Restore journal is invalid; refusing ambiguous recovery.".to_owned())?;
    let token = Uuid::parse_str(&journal.token)
        .map_err(|_| "Restore journal token is invalid; refusing ambiguous recovery.".to_owned())?;
    if journal.version != RESTORE_JOURNAL_VERSION
        || journal.staging != format!("{}{}", restore_artifact_prefix(data_dir, "restore"), token)
        || journal.rollback != format!("{}{}", restore_artifact_prefix(data_dir, "rollback"), token)
    {
        return Err(
            "Restore journal version or paths are unsupported; refusing ambiguous recovery.".into(),
        );
    }
    let parent = parent_or_dot(data_dir);
    let stage = parent.join(&journal.staging);
    let rollback = parent.join(&journal.rollback);
    let target_exists = real_directory_or_absent(data_dir)?;
    let stage_exists = real_directory_or_absent(&stage)?;
    let rollback_exists = real_directory_or_absent(&rollback)?;

    let finish = |remove_stage: bool| -> Result<(), String> {
        if remove_stage && stage_exists {
            fs::remove_dir_all(&stage)
                .map_err(|_| "Restore staging directory could not be removed during recovery.")?;
        }
        remove_restore_journal(&journal_path, parent)
    };
    let restore_rollback = || -> Result<(), String> {
        fs::rename(&rollback, data_dir).map_err(|_| {
            "Previous data could not be restored from rollback; recovery remains pending."
                .to_owned()
        })?;
        sync_directory(parent)?;
        finish(true)
    };
    let install_stage = || -> Result<(), String> {
        fs::rename(&stage, data_dir).map_err(|_| {
            "Validated staging directory could not be installed during recovery.".to_owned()
        })?;
        sync_directory(parent)?;
        remove_restore_journal(&journal_path, parent)
    };

    match journal.state {
        RestoreState::Prepared if journal.had_target => match (target_exists, rollback_exists, stage_exists) {
            (true, false, true) => finish(true),
            (false, true, true) | (false, true, false) => restore_rollback(),
            _ => Err("Restore journal and directory state are ambiguous; preserve all paths and inspect them manually.".into()),
        },
        RestoreState::Prepared if !journal.had_target => match (target_exists, rollback_exists, stage_exists) {
            (false, false, true) => install_stage(),
            (true, false, false) => remove_restore_journal(&journal_path, parent),
            _ => Err("Restore journal and directory state are ambiguous; preserve all paths and inspect them manually.".into()),
        },
        RestoreState::OldMoved if journal.had_target => match (target_exists, rollback_exists, stage_exists) {
            (false, true, true) | (false, true, false) => restore_rollback(),
            (true, true, false) => remove_restore_journal(&journal_path, parent),
            _ => Err("Restore journal and directory state are ambiguous; preserve all paths and inspect them manually.".into()),
        },
        RestoreState::OldMoved if !journal.had_target => match (target_exists, rollback_exists, stage_exists) {
            (false, false, true) => install_stage(),
            (true, false, false) => remove_restore_journal(&journal_path, parent),
            _ => Err("Restore journal and directory state are ambiguous; preserve all paths and inspect them manually.".into()),
        },
        RestoreState::Installed => match (target_exists, rollback_exists, stage_exists) {
            (true, _, false) => remove_restore_journal(&journal_path, parent),
            (false, true, _) => restore_rollback(),
            _ => Err("Restore journal and directory state are ambiguous; preserve all paths and inspect them manually.".into()),
        },
        RestoreState::Prepared | RestoreState::OldMoved => Err(
            "Restore journal and directory state are ambiguous; preserve all paths and inspect them manually.".into(),
        ),
    }
}

fn real_directory_or_absent(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => Err(format!(
            "Restore path {} is not a real directory; refusing ambiguous recovery.",
            path.display()
        )),
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(format!(
            "Restore path {} could not be inspected.",
            path.display()
        )),
    }
}

fn restore_artifacts(data_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let parent = parent_or_dot(data_dir);
    let journal = restore_journal_path(data_dir);
    let rollback_prefix = restore_artifact_prefix(data_dir, "rollback");
    let mut artifacts = Vec::new();
    let entries = match fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(artifacts),
        Err(_) => return Err("Restore artifacts could not be inspected.".into()),
    };
    for entry in entries {
        let entry = entry.map_err(|_| "Restore artifact could not be inspected.")?;
        let path = entry.path();
        let name = entry.file_name();
        if path == journal || name.to_string_lossy().starts_with(&rollback_prefix) {
            artifacts.push(path);
        }
    }
    artifacts.sort();
    Ok(artifacts)
}

fn write_restore_journal(
    journal_path: &Path,
    journal: &RestoreJournal,
    create: bool,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(journal).map_err(|_| "Restore journal could not be encoded.")?;
    let parent = parent_or_dot(journal_path);
    let temp = parent.join(format!(".eggui-restore-journal-{}.tmp", journal.token));
    let mut file = create_private_new(&temp)
        .map_err(|_| "Restore journal temporary file could not be created.")?;
    let result = (|| {
        file.write_all(&bytes)
            .map_err(|_| "Restore journal could not be written.")?;
        file.sync_all()
            .map_err(|_| "Restore journal could not be synced to storage.")?;
        drop(file);
        if create {
            fs::hard_link(&temp, journal_path)
                .map_err(|_| "Restore journal could not be published safely.")?;
            fs::remove_file(&temp)
                .map_err(|_| "Restore journal temporary file could not be removed.")?;
        } else {
            fs::rename(&temp, journal_path)
                .map_err(|_| "Restore journal update could not be published.")?;
        }
        sync_directory(parent)
    })();
    if temp.exists() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn remove_restore_journal(journal_path: &Path, parent: &Path) -> Result<(), String> {
    match fs::remove_file(journal_path) {
        Ok(()) => sync_directory(parent),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Restore journal could not be removed.".into()),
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
    let mut limit = MAX_RESTORE_ENTRIES;
    let mut declared: Option<BTreeSet<String>> = None;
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
        if name != "manifest.json" && !supported_archive_file(&path) {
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
            || count > limit
            || (name == "manifest.json" && entry.size() > 4 * 1024 * 1024)
        {
            return Err("Backup archive exceeds the restore limits.".into());
        }
        // Once the manifest is known, an undeclared extra entry is refused
        // before it is unpacked rather than left to the staged-tree check.
        if name != "manifest.json"
            && let Some(declared) = &declared
            && !declared.contains(&name)
        {
            return Err("Backup archive exceeds the restore limits.".into());
        }
        if !entry
            .unpack_in(stage)
            .map_err(|_| "Backup archive could not be extracted.")?
        {
            return Err("Backup archive path escaped its staging directory.".into());
        }
        sync_extracted_file(&stage.join(&name))?;
        if name == "manifest.json" {
            // Format-v1 writers put the manifest first, so the archive may hold
            // only its manifest plus the declared files. A malformed manifest
            // keeps the hard ceiling here and fails in validate_staged with the
            // existing manifest error.
            if let Ok(bytes) = fs::read(stage.join("manifest.json"))
                && let Ok(manifest) = serde_json::from_slice::<Manifest>(&bytes)
            {
                limit = MAX_RESTORE_ENTRIES.min(manifest.files.len().saturating_add(1));
                if count > limit {
                    return Err("Backup archive exceeds the restore limits.".into());
                }
                declared = Some(manifest.files.into_keys().collect());
            }
        }
    }
    Ok(())
}

fn supported_archive_file(path: &Path) -> bool {
    let parts = path
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>();
    if parts.len() == 1 {
        return matches!(
            parts[0],
            "control.sqlite3"
                | "eggui.sqlite3"
                | "providers.toml"
                | "global-providers.toml"
                | "global-providers.pending.json"
                | "mcp.toml"
                | "plugins.toml"
        );
    }
    if parts.first() == Some(&"accounts") {
        return parts.len() >= 3
            && crate::accounts::paths::AccountPaths::new(Path::new("."), parts[1]).is_ok();
    }
    matches!(
        parts.first(),
        Some(&"attachments" | &"coding" | &"library" | &"space" | &"exports")
    )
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
    if let Some(layout) = &manifest.layout {
        validate_layout_paths(layout, &manifest.files, &manifest.directories)?;
        for directory in &manifest.directories {
            let path = safe_stage_path(stage, directory)?;
            fs::create_dir_all(&path)
                .map_err(|_| "Restored content directory could not be created.")?;
            set_private_dir(&path)?;
        }
        let (actual_files, actual_directories) = staged_tree(stage)?;
        let expected_files: BTreeSet<String> = manifest.files.keys().cloned().collect();
        let mut expected_directories = manifest.directories.clone();
        for path in expected_files.iter().chain(manifest.directories.iter()) {
            add_parent_directories(path, &mut expected_directories);
        }
        if actual_files != expected_files || actual_directories != expected_directories {
            return Err("Backup manifest does not match archive contents.".into());
        }
        for (relative, record) in &manifest.files {
            let path = safe_stage_path(stage, relative)?;
            require_regular_file(&path, "Restored backup file")?;
            let (size, hash) = file_digest(&path)?;
            if size != record.size || hash != record.sha256 {
                return Err(format!("Backup checksum failed for {relative}."));
            }
            set_private(&File::open(&path).map_err(|_| "Restored file could not be secured.")?)?;
        }
        validate_new_layout(stage, layout, &manifest)?;
        for directory in expected_directories {
            set_private_dir(&safe_stage_path(stage, &directory)?)?;
        }
    } else {
        // Older archives have only one implicit legacy root and no layout table.
        let expected: BTreeSet<String> = manifest.files.keys().cloned().collect();
        let (actual, _) = staged_tree(stage)?;
        if actual != expected {
            return Err("Backup manifest does not match archive contents.".into());
        }
        let database = stage.join("eggui.sqlite3");
        let preflight = preflight_restore_schema(&database)?;
        let connection =
            Connection::open_with_flags(&database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|_| "Restored database could not be opened.")?;
        let schema =
            validate_database_connection(&connection, manifest.schema_version, SCHEMA_VERSION)?;
        if preflight != manifest.schema_version || schema != manifest.schema_version {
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
        }
        let attachment_files: BTreeSet<String> = expected
            .iter()
            .filter(|name| name.starts_with("attachments/"))
            .cloned()
            .collect();
        let required_attachments: BTreeSet<String> = required
            .iter()
            .filter(|name| name.starts_with("attachments/"))
            .cloned()
            .collect();
        if attachment_files != required_attachments {
            return Err(
                "Backup attachment objects do not match referenced database attachments.".into(),
            );
        }
        for (relative, record) in &manifest.files {
            let path = safe_stage_path(stage, relative)?;
            let (size, hash) = file_digest(&path)?;
            if size != record.size || hash != record.sha256 {
                return Err(format!("Backup checksum failed for {relative}."));
            }
            set_private(&File::open(&path).map_err(|_| "Restored file could not be secured.")?)?;
        }
        if stage.join("attachments").exists() {
            set_private_dir(&stage.join("attachments"))?;
        }
    }
    Ok(())
}

fn validate_layout_paths(
    layout: &ArchiveLayout,
    files: &BTreeMap<String, FileRecord>,
    directories: &BTreeSet<String>,
) -> Result<(), String> {
    if let Some(control) = &layout.control_database
        && control != "control.sqlite3"
    {
        return Err("Backup manifest names an unsupported control database path.".into());
    }
    if layout.control_database.is_some() != files.contains_key("control.sqlite3") {
        return Err("Backup manifest does not match its control database.".into());
    }
    for (id, root) in &layout.account_roots {
        crate::accounts::paths::AccountPaths::new(Path::new("."), id)
            .map_err(|_| "Backup manifest contains an invalid account id.")?;
        if root != &format!("accounts/{id}") || !directories.contains(root) {
            return Err("Backup manifest contains an invalid account root.".into());
        }
    }
    for path in files.keys().chain(directories.iter()) {
        let parsed = Path::new(path);
        if archive_relative_path(parsed)? != *path || path == "manifest.json" {
            return Err("Backup manifest contains an unsafe path.".into());
        }
        let parts = path.split('/').collect::<Vec<_>>();
        let is_control = path == "control.sqlite3" && layout.control_database.is_some();
        let is_global_provider_secrets =
            path == "global-providers.toml" && layout.control_database.is_some();
        let is_global_provider_journal = path
            == crate::global_providers::GLOBAL_PROVIDER_JOURNAL_FILENAME
            && layout.control_database.is_some();
        let is_account = parts.first() == Some(&"accounts")
            && parts
                .get(1)
                .is_some_and(|id| layout.account_roots.contains_key(*id))
            && (parts.len() >= 3 || (parts.len() == 2 && directories.contains(path)));
        let is_accounts_parent = path == "accounts" && !layout.account_roots.is_empty();
        let is_legacy = layout.legacy_root
            && (matches!(
                parts.first(),
                Some(&"eggui.sqlite3" | &"providers.toml" | &"mcp.toml" | &"plugins.toml")
            ) || matches!(
                parts.first(),
                Some(&"attachments" | &"coding" | &"library" | &"space" | &"exports")
            ) && (parts.len() >= 2 || directories.contains(path)));
        if !(is_control
            || is_global_provider_secrets
            || is_global_provider_journal
            || is_account
            || is_accounts_parent
            || is_legacy)
        {
            return Err("Backup manifest contains an unclassified payload path.".into());
        }
    }
    Ok(())
}

fn safe_stage_path(stage: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    if archive_relative_path(path)? != relative {
        return Err("Backup manifest contains an unsafe path.".into());
    }
    Ok(stage.join(path))
}

fn add_parent_directories(path: &str, directories: &mut BTreeSet<String>) {
    let mut parent = Path::new(path).parent();
    while let Some(path) = parent {
        if path.as_os_str().is_empty() {
            break;
        }
        directories.insert(path.to_string_lossy().replace('\\', "/"));
        parent = path.parent();
    }
}

fn staged_tree(stage: &Path) -> Result<(BTreeSet<String>, BTreeSet<String>), String> {
    let mut files = BTreeSet::new();
    let mut directories = BTreeSet::new();
    collect_staged_tree(stage, stage, &mut files, &mut directories)?;
    Ok((files, directories))
}

fn collect_staged_tree(
    root: &Path,
    directory: &Path,
    files: &mut BTreeSet<String>,
    directories: &mut BTreeSet<String>,
) -> Result<(), String> {
    for entry in fs::read_dir(directory).map_err(|_| "Restored data could not be scanned.")? {
        let entry = entry.map_err(|_| "Restored path could not be inspected.")?;
        let path = entry.path();
        let meta =
            fs::symlink_metadata(&path).map_err(|_| "Restored path could not be inspected.")?;
        if meta.file_type().is_symlink() {
            return Err("Backup contains a non-regular file.".into());
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| "Restored path escaped its staging directory.")?;
        let relative = archive_relative_path(relative)?;
        if relative == "manifest.json" {
            continue;
        }
        if meta.is_dir() {
            directories.insert(relative);
            collect_staged_tree(root, &path, files, directories)?;
        } else if meta.is_file() {
            files.insert(relative);
        } else {
            return Err("Backup contains a non-regular file.".into());
        }
    }
    Ok(())
}

fn validate_new_layout(
    stage: &Path,
    layout: &ArchiveLayout,
    manifest: &Manifest,
) -> Result<(), String> {
    let control = if let Some(control_path) = &layout.control_database {
        let connection = Connection::open_with_flags(
            stage.join(control_path),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(|_| "Restored control database could not be opened.")?;
        validate_database_connection(
            &connection,
            eggui_control::CONTROL_SCHEMA_VERSION,
            eggui_control::CONTROL_SCHEMA_VERSION,
        )?;
        Some(connection)
    } else {
        None
    };
    for (id, root) in &layout.account_roots {
        let root_path = stage.join(root);
        let database = root_path.join("eggui.sqlite3");
        if !database.exists() {
            continue;
        }
        require_regular_file(&database, "Restored account database")?;
        preflight_restore_schema(&database)?;
        let connection =
            Connection::open_with_flags(&database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|_| format!("Restored account {id} database could not be opened."))?;
        validate_database_connection(&connection, SCHEMA_VERSION, SCHEMA_VERSION)
            .map_err(|error| format!("Restored account {id}: {error}"))?;
        let attachment_backend = match &control {
            Some(control) => read_account_backend(control, id)?,
            None => "local".into(),
        };
        for attachment_id in referenced_ids(&connection)? {
            if Uuid::parse_str(&attachment_id).is_err() {
                return Err(format!(
                    "Account {id} contains an invalid attachment reference."
                ));
            }
            if attachment_backend != "s3" {
                validate_attachment(&root_path, &attachment_id).map_err(|error| {
                    format!(
                        "Account {id} referenced attachment {attachment_id} is invalid ({error})."
                    )
                })?;
            }
        }
    }
    if layout.legacy_root {
        let database = stage.join("eggui.sqlite3");
        if database.exists() {
            preflight_restore_schema(&database)?;
            let connection =
                Connection::open_with_flags(&database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .map_err(|_| "Restored legacy database could not be opened.")?;
            let schema = validate_database_connection(&connection, SCHEMA_VERSION, SCHEMA_VERSION)?;
            if schema != manifest.schema_version {
                return Err("Backup manifest and legacy database schema do not match.".into());
            }
            let ids = referenced_ids(&connection)?;
            let mut required = BTreeSet::new();
            for id in ids {
                if Uuid::parse_str(&id).is_err() {
                    return Err("Database contains an invalid attachment reference.".into());
                }
                validate_attachment(stage, &id)?;
                required.insert(format!("attachments/{id}.blob"));
                required.insert(format!("attachments/{id}.json"));
            }
            let present: BTreeSet<String> = manifest
                .files
                .keys()
                .filter(|name| name.starts_with("attachments/"))
                .cloned()
                .collect();
            if present != required {
                return Err(
                    "Backup attachment objects do not match referenced database attachments."
                        .into(),
                );
            }
        }
    }
    Ok(())
}

fn validate_database_connection(
    connection: &Connection,
    max_schema: i64,
    supported_schema: i64,
) -> Result<i64, String> {
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|_| "Restored database integrity check failed.")?;
    if integrity != "ok" {
        return Err("Restored database integrity check failed.".into());
    }
    let schema: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|_| "Restored database schema could not be read.")?;
    if schema > max_schema || schema > supported_schema {
        return Err("Restored database schema is newer than this EggUI binary supports.".into());
    }
    Ok(schema)
}

/// Every attachment the backup must include. Unions three
/// sources: a message reference, a Library asset (which may be a standalone
/// generated research PDF or a coding deliverable) and a coding artifact.
/// The fourth is a page asset reference. A message-referenced
/// attachment still appears once because the set is deduplicated.
///
/// The sources are read one table at a time, and only where the table is
/// there. A backup or a restore reads a database this build may be newer
/// than: an archive made before that point has no `page_assets` table, and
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

fn nearest_existing_path(path: &Path) -> &Path {
    let mut current = path;
    while !current.exists() {
        let Some(parent) = current.parent() else {
            return Path::new(".");
        };
        if parent.as_os_str().is_empty() || parent == current {
            return Path::new(".");
        }
        current = parent;
    }
    current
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

fn sync_directory(path: &Path) -> Result<(), String> {
    let file = File::open(path).map_err(|error| {
        format!(
            "Directory {} could not be opened for sync: {error}",
            path.display()
        )
    })?;
    file.sync_all()
        .map_err(|error| format!("Directory {} could not be synced: {error}", path.display()))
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
    use eggui_control::{Account, ControlStore};
    use eggui_store::{ATTACHMENT_MAX_OBJECTS, BeginRun, Store};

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
    /// archive made before that point has no `page_assets` table. Reading the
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

    fn write_test_archive(
        archive_path: &Path,
        declared: &BTreeMap<String, Vec<u8>>,
        payloads: &BTreeMap<String, Vec<u8>>,
    ) {
        let files = declared
            .iter()
            .map(|(name, bytes)| {
                (
                    name.clone(),
                    FileRecord {
                        size: bytes.len() as u64,
                        sha256: format!("{:x}", Sha256::digest(bytes)),
                    },
                )
            })
            .collect();
        let manifest = Manifest {
            format_version: FORMAT_VERSION,
            app_version: "test".into(),
            schema_version: SCHEMA_VERSION,
            created_at_ms: 0,
            files,
            attachment_summaries: BTreeMap::new(),
            layout: None,
            directories: BTreeSet::new(),
        };
        let encoder = GzEncoder::new(File::create(archive_path).unwrap(), Compression::default());
        let mut archive = tar::Builder::new(encoder);
        append_bytes(
            &mut archive,
            "manifest.json",
            &serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        for (name, bytes) in payloads {
            append_bytes(&mut archive, name, bytes).unwrap();
        }
        archive.finish().unwrap();
        archive.into_inner().unwrap().finish().unwrap();
    }

    async fn restore_fixture() -> (tempfile::TempDir, PathBuf, PathBuf, String) {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let store = Store::open(source.join("eggui.sqlite3")).await.unwrap();
        let conversation = store.create_conversation().await.unwrap();
        drop(store);
        let archive = root.path().join("backup.tar.gz");
        backup(&source, &archive).unwrap();
        let data = root.path().join("target");
        fs::create_dir(&data).unwrap();
        fs::write(data.join("sentinel"), b"old-data").unwrap();
        (root, archive, data, conversation.id)
    }

    fn recover_restore_for_test(data_dir: &Path) {
        let lock = server_lock(data_dir).unwrap();
        lock.lock_exclusive().unwrap();
        recover_interrupted_restore(data_dir).unwrap();
    }

    fn assert_no_restore_staging(data_dir: &Path) {
        let prefix = restore_artifact_prefix(data_dir, "restore");
        for entry in fs::read_dir(parent_or_dot(data_dir)).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.starts_with(&prefix),
                "staging artifact remains: {name}"
            );
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn waiting_for_attachment_lock_gives_up_at_its_deadline() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let held = lock_attachments(&data, false).unwrap();
        let result = lock_attachments_until(&data, false, tokio::time::Instant::now()).await;
        assert!(
            matches!(result, Err(message) if message.contains("stayed busy")),
            "the barrier reports a retryable busy error"
        );
        drop(held);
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
    async fn backup_failure_cleans_private_snapshot_and_archive_temporaries() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let store = Store::open(data.join("eggui.sqlite3")).await.unwrap();
        store.create_conversation().await.unwrap();
        drop(store);
        let archive = root.path().join("failed.tar.gz");
        let mut artifacts = None;
        let error = backup_with_hook(&data, &archive, |snapshot, temp_archive| {
            assert!(snapshot.is_file());
            assert!(temp_archive.is_file());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    fs::metadata(snapshot).unwrap().permissions().mode() & 0o777,
                    0o600
                );
                assert_eq!(
                    fs::metadata(temp_archive).unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
            artifacts = Some((snapshot.to_path_buf(), temp_archive.to_path_buf()));
            Err("injected backup failure".into())
        })
        .unwrap_err();
        assert_eq!(error, "injected backup failure");
        let (snapshot, temp_archive) = artifacts.expect("the hook ran after creating both files");
        assert!(!snapshot.exists());
        assert!(!snapshot.parent().unwrap().exists());
        assert!(!temp_archive.exists());
        assert!(!archive.exists());
        for entry in fs::read_dir(root.path()).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.starts_with(".eggui-snapshot-"),
                "snapshot remains: {name}"
            );
            assert!(
                !name.starts_with(".eggui-backup-"),
                "archive temp remains: {name}"
            );
        }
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

    #[tokio::test]
    async fn near_quota_archive_restores_all_attachment_pairs() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let database_path = data.join("eggui.sqlite3");
        let store = Store::open(&database_path).await.unwrap();
        let conversation = store.create_conversation().await.unwrap();
        drop(store);

        let attachment_dir = data.join("attachments");
        fs::create_dir_all(&attachment_dir).unwrap();
        let mut database = Connection::open(&database_path).unwrap();
        eggui_store::register_sql_functions(&database).unwrap();
        let transaction = database.transaction().unwrap();
        let mut attachments = Vec::new();
        for index in 0..ATTACHMENT_MAX_OBJECTS as usize {
            let id = Uuid::new_v4().to_string();
            let message_id = Uuid::new_v4().to_string();
            let name = format!("quota-{index}.txt");
            let bytes = format!("payload-{index}").into_bytes();
            let hash = format!("{:x}", Sha256::digest(&bytes));
            let metadata = serde_json::json!({
                "id": id,
                "name": name,
                "media_type": "text/plain",
                "bytes": bytes.len(),
                "sha256": hash,
            });
            let metadata_bytes = serde_json::to_vec(&metadata).unwrap();
            fs::write(attachment_dir.join(format!("{id}.blob")), &bytes).unwrap();
            fs::write(attachment_dir.join(format!("{id}.json")), &metadata_bytes).unwrap();
            transaction
                .execute(
                    "INSERT INTO attachments(id,name,media_type,byte_length,sha256,created_at_ms,kind) VALUES(?1,?2,'text/plain',?3,?4,?5,'text')",
                    rusqlite::params![id, name, bytes.len() as i64, hash, index as i64],
                )
                .unwrap();
            transaction
                .execute(
                    "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,NULL,'user','[]',?4)",
                    rusqlite::params![message_id, conversation.id, conversation.selected_branch_id, index as i64],
                )
                .unwrap();
            transaction
                .execute(
                    "INSERT INTO message_attachments(message_id,attachment_id) VALUES(?1,?2)",
                    rusqlite::params![message_id, id],
                )
                .unwrap();
            attachments.push((id, bytes, metadata_bytes));
        }
        transaction.commit().unwrap();
        drop(database);

        let archive = root.path().join("near-quota.tar.gz");
        backup(&data, &archive).unwrap();
        let mut tar = tar::Archive::new(GzDecoder::new(File::open(&archive).unwrap()));
        let entries = tar.entries().unwrap().count();
        assert_eq!(entries, ATTACHMENT_MAX_OBJECTS as usize * 2 + 2);

        let restored = root.path().join("restored");
        restore(&archive, &restored).unwrap();
        let restored_store = Store::open(restored.join("eggui.sqlite3")).await.unwrap();
        assert!(restored_store.integrity_check().await.unwrap());
        assert_eq!(
            restored_store
                .list_conversations(10, 0)
                .await
                .unwrap()
                .len(),
            1
        );
        drop(restored_store);
        for (id, bytes, metadata) in attachments {
            assert_eq!(
                fs::read(restored.join("attachments").join(format!("{id}.blob"))).unwrap(),
                bytes
            );
            assert_eq!(
                fs::read(restored.join("attachments").join(format!("{id}.json"))).unwrap(),
                metadata
            );
        }
    }

    #[test]
    fn archive_with_undeclared_extra_entry_is_refused_over_the_manifest_bound() {
        let root = tempfile::tempdir().unwrap();
        let declared = BTreeMap::from([
            ("eggui.sqlite3".into(), b"not a database".to_vec()),
            ("attachments/0.blob".into(), vec![0]),
            ("attachments/1.blob".into(), vec![1]),
        ]);
        let mut payloads = declared.clone();
        payloads.insert("attachments/2.blob".into(), vec![2]);
        let archive = root.path().join("undeclared-extra.tar.gz");
        write_test_archive(&archive, &declared, &payloads);
        let target = root.path().join("target");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("sentinel"), b"preserve").unwrap();

        let error = restore(&archive, &target).unwrap_err();
        assert!(error.contains("restore limits"), "{error}");
        assert_eq!(fs::read(target.join("sentinel")).unwrap(), b"preserve");
        assert_no_restore_staging(&target);
        assert!(!restore_journal_path(&target).exists());

        // Even when the entry count matches the manifest, an undeclared entry
        // is refused before it is unpacked.
        let swapped = BTreeMap::from([
            ("eggui.sqlite3".into(), b"not a database".to_vec()),
            ("attachments/0.blob".into(), vec![0]),
            ("attachments/3.blob".into(), vec![3]),
        ]);
        let archive = root.path().join("undeclared-swapped.tar.gz");
        write_test_archive(&archive, &declared, &swapped);
        let target = root.path().join("swapped-target");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("sentinel"), b"preserve").unwrap();

        let error = restore(&archive, &target).unwrap_err();
        assert!(error.contains("restore limits"), "{error}");
        assert_eq!(fs::read(target.join("sentinel")).unwrap(), b"preserve");
        assert_no_restore_staging(&target);
        assert!(!restore_journal_path(&target).exists());
    }

    /// Every declared file under a manifest-complete archive is bounded by the
    /// manifest, not by the old single-account 1,056 entry cap.
    #[tokio::test]
    async fn backup_restores_multi_account_roots_above_the_old_entry_cap() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let control = ControlStore::open(data.join("control.sqlite3"))
            .await
            .unwrap();
        let accounts = ["multi-one", "multi-two"];
        for id in accounts {
            create_test_account(&control, &data, id).await;
        }
        drop(control);

        let per_account = 540;
        let mut expected = Vec::new();
        for id in accounts {
            let exports = data.join("accounts").join(id).join("exports");
            fs::create_dir_all(&exports).unwrap();
            for index in 0..per_account {
                let name = format!("export-{index:03}.txt");
                let bytes = format!("{id}-{index}").into_bytes();
                fs::write(exports.join(&name), &bytes).unwrap();
                expected.push((id, name, bytes));
            }
        }
        // Control database, two account databases and the manifest.
        let total_entries = accounts.len() * per_account + 4;
        assert!(
            total_entries > 1_056,
            "the archive must exceed the old single-account restore cap: {total_entries}"
        );

        let archive = root.path().join("multi-account.tar.gz");
        backup(&data, &archive).unwrap();
        let mut tar = tar::Archive::new(GzDecoder::new(File::open(&archive).unwrap()));
        let entries = tar.entries().unwrap().count();
        assert_eq!(entries, total_entries);
        let unpacked = unpack_archive(&archive);
        let manifest: Manifest = serde_json::from_slice(&unpacked["manifest.json"]).unwrap();
        assert_eq!(manifest.files.len(), total_entries - 1);

        let restored = root.path().join("restored");
        restore(&archive, &restored).unwrap();
        let restored_control = ControlStore::open(restored.join("control.sqlite3"))
            .await
            .unwrap();
        let restored_accounts = restored_control.list_accounts().await.unwrap();
        assert_eq!(
            restored_accounts
                .iter()
                .map(|account| account.id.as_str())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(accounts)
        );
        drop(restored_control);
        for id in accounts {
            assert!(
                restored
                    .join("accounts")
                    .join(id)
                    .join("eggui.sqlite3")
                    .is_file()
            );
        }
        for (id, name, bytes) in expected {
            let path = restored
                .join("accounts")
                .join(id)
                .join("exports")
                .join(&name);
            assert_eq!(fs::read(&path).unwrap(), bytes, "{}", path.display());
        }
    }

    /// Backup closure: a standalone generated Library asset and a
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

    /// An attachment referenced only by a page is still a live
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
    async fn restore_orders_sync_and_journal_transitions_and_retains_rollback() {
        let (_root, archive, data, conversation_id) = restore_fixture().await;
        let mut points = Vec::new();
        let rollback = restore_with_hook(&archive, &data, |point| {
            points.push(point);
            Ok(())
        })
        .unwrap();
        assert_eq!(
            points,
            [
                RestoreHookPoint::DirectorySync,
                RestoreHookPoint::PreparedJournal,
                RestoreHookPoint::OldMovedRename,
                RestoreHookPoint::OldMovedJournal,
                RestoreHookPoint::InstallRename,
                RestoreHookPoint::InstalledJournal,
            ]
        );
        assert!(rollback.is_dir());
        assert_eq!(fs::read(rollback.join("sentinel")).unwrap(), b"old-data");
        let artifacts = restore_artifacts(&data).unwrap();
        assert_eq!(artifacts, [rollback]);
        let restored = Store::open(data.join("eggui.sqlite3")).await.unwrap();
        assert_eq!(
            restored.list_conversations(10, 0).await.unwrap()[0].id,
            conversation_id
        );
    }

    #[tokio::test]
    async fn restore_failure_boundaries_reconcile_to_old_or_complete_new_data() {
        let failure_points = [
            RestoreHookPoint::DirectorySync,
            RestoreHookPoint::PreparedJournal,
            RestoreHookPoint::OldMovedRename,
            RestoreHookPoint::OldMovedJournal,
            RestoreHookPoint::InstallRename,
            RestoreHookPoint::InstalledJournal,
        ];
        for failure_point in failure_points {
            let (_root, archive, data, conversation_id) = restore_fixture().await;
            let error = restore_with_hook(&archive, &data, |point| {
                if point == failure_point {
                    Err("injected restore failure".into())
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
            assert_eq!(error, "injected restore failure");

            if failure_point == RestoreHookPoint::DirectorySync {
                assert_eq!(fs::read(data.join("sentinel")).unwrap(), b"old-data");
                assert!(!restore_journal_path(&data).exists());
                assert_no_restore_staging(&data);
                continue;
            }

            assert!(restore_journal_path(&data).exists());
            recover_restore_for_test(&data);
            assert!(!restore_journal_path(&data).exists());
            assert_no_restore_staging(&data);
            let installed_new = matches!(
                failure_point,
                RestoreHookPoint::InstallRename | RestoreHookPoint::InstalledJournal
            );
            if installed_new {
                let restored = Store::open(data.join("eggui.sqlite3")).await.unwrap();
                assert_eq!(
                    restored.list_conversations(10, 0).await.unwrap()[0].id,
                    conversation_id
                );
                let artifacts = restore_artifacts(&data).unwrap();
                assert_eq!(artifacts.len(), 1);
                assert_eq!(
                    fs::read(artifacts[0].join("sentinel")).unwrap(),
                    b"old-data"
                );
            } else {
                assert_eq!(fs::read(data.join("sentinel")).unwrap(), b"old-data");
                assert!(restore_artifacts(&data).unwrap().is_empty());
            }
        }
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

    /// MCP approvals are local configuration state. A backup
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

    async fn create_test_account(control: &ControlStore, data_dir: &Path, id: &str) {
        let now = now_ms();
        control
            .insert_account(&Account {
                id: id.into(),
                username: format!("{id}@example.test"),
                display_name: id.into(),
                password_hash: "test-hash".into(),
                role: "admin".into(),
                role_id: "admin".into(),
                state: "active".into(),
                data_root: String::new(),
                disabled_at_ms: None,
                must_change_password: false,
                created_at_ms: now,
                updated_at_ms: now,
                last_login_at_ms: None,
            })
            .await
            .unwrap();
        let paths = crate::accounts::paths::AccountPaths::new(data_dir, id).unwrap();
        let store = Store::open(paths.database()).await.unwrap();
        drop(store);
    }

    fn unpack_archive(archive_path: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut archive = tar::Archive::new(GzDecoder::new(File::open(archive_path).unwrap()));
        let mut entries = BTreeMap::new();
        for entry in archive.entries().unwrap() {
            let mut entry = entry.unwrap();
            let name = entry.path().unwrap().to_string_lossy().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            entries.insert(name, bytes);
        }
        entries
    }

    async fn register_page_attachment(
        data_dir: &Path,
        account_id: &str,
        attachment_id: &str,
        bytes: &[u8],
    ) -> String {
        let paths = crate::accounts::paths::AccountPaths::new(data_dir, account_id).unwrap();
        let store = Store::open(paths.database()).await.unwrap();
        let hash = format!("{:x}", Sha256::digest(bytes));
        store
            .register_attachment(
                attachment_id.to_owned(),
                "fixture.txt".into(),
                "text/plain".into(),
                bytes.len(),
                hash.clone(),
                "text".into(),
            )
            .await
            .unwrap();
        let page = store
            .create_page(
                Uuid::new_v4().to_string(),
                None,
                "Attachment fixture".into(),
                String::new(),
            )
            .await
            .unwrap();
        store
            .attach_page_asset(page.id, attachment_id.to_owned(), 0, None)
            .await
            .unwrap();
        hash
    }

    fn write_account_attachment(data_dir: &Path, account_id: &str, id: &str, bytes: &[u8]) {
        let hash = format!("{:x}", Sha256::digest(bytes));
        let directory = data_dir
            .join("accounts")
            .join(account_id)
            .join("attachments");
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join(format!("{id}.blob")), bytes).unwrap();
        fs::write(
            directory.join(format!("{id}.json")),
            serde_json::to_vec(&serde_json::json!({
                "id": id,
                "name": "fixture.txt",
                "media_type": "text/plain",
                "bytes": bytes.len(),
                "sha256": hash,
            }))
            .unwrap(),
        )
        .unwrap();
    }

    fn pack_test_archive(path: &Path, entries: &BTreeMap<String, Vec<u8>>) {
        let encoder = GzEncoder::new(File::create(path).unwrap(), Compression::default());
        let mut archive = tar::Builder::new(encoder);
        for (name, bytes) in entries {
            append_bytes(&mut archive, name, bytes).unwrap();
        }
        archive.finish().unwrap();
        archive.into_inner().unwrap().finish().unwrap();
    }

    #[tokio::test]
    async fn backup_s3_account_omits_attachment_bytes_and_records_summary() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let account_id = "backup-s3-account";
        let control = ControlStore::open(data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&control, &data, account_id).await;
        control
            .set_server_setting(&crate::blob_ops::backend_setting_key(account_id), "s3")
            .await
            .unwrap();
        let attachment_id = Uuid::new_v4().to_string();
        let bytes = b"bucket-owned attachment bytes";
        let hash = register_page_attachment(&data, account_id, &attachment_id, bytes).await;
        control
            .record_attachment_object(&eggui_control::AttachmentObject {
                account_id: account_id.into(),
                sha256: hash,
                bytes: bytes.len() as i64,
                backend: "s3".into(),
                created_at_ms: now_ms(),
            })
            .await
            .unwrap();
        // A stale local copy must not leak into an S3-backed archive.
        write_account_attachment(&data, account_id, &attachment_id, bytes);
        drop(control);

        let archive = root.path().join("s3-backup.tar.gz");
        backup(&data, &archive).unwrap();
        let entries = unpack_archive(&archive);
        let attachment_prefix = format!("accounts/{account_id}/attachments/");
        assert!(
            !entries
                .keys()
                .any(|name| name.starts_with(&attachment_prefix))
        );
        let manifest: Manifest = serde_json::from_slice(&entries["manifest.json"]).unwrap();
        let summary = manifest
            .attachment_summaries
            .get(account_id)
            .expect("S3 account summary is recorded");
        assert_eq!(summary.backend, "s3");
        assert_eq!(summary.object_count, 1);
        assert_eq!(summary.total_bytes, bytes.len() as i64);
    }

    #[tokio::test]
    async fn restore_accepts_s3_attachmentless_account_and_rejects_missing_local_bytes() {
        let s3_root = tempfile::tempdir().unwrap();
        let s3_data = s3_root.path().join("data");
        let s3_account = "restore-s3-account";
        let s3_control = ControlStore::open(s3_data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&s3_control, &s3_data, s3_account).await;
        s3_control
            .set_server_setting(&crate::blob_ops::backend_setting_key(s3_account), "s3")
            .await
            .unwrap();
        let s3_attachment_id = Uuid::new_v4().to_string();
        let s3_bytes = b"referenced only in bucket";
        let s3_hash =
            register_page_attachment(&s3_data, s3_account, &s3_attachment_id, s3_bytes).await;
        s3_control
            .record_attachment_object(&eggui_control::AttachmentObject {
                account_id: s3_account.into(),
                sha256: s3_hash,
                bytes: s3_bytes.len() as i64,
                backend: "s3".into(),
                created_at_ms: now_ms(),
            })
            .await
            .unwrap();
        drop(s3_control);

        let s3_archive = s3_root.path().join("s3.tar.gz");
        backup(&s3_data, &s3_archive).unwrap();
        let restored_s3 = s3_root.path().join("restored-s3");
        restore(&s3_archive, &restored_s3).unwrap();
        assert!(
            !restored_s3
                .join("accounts")
                .join(s3_account)
                .join("attachments")
                .exists()
        );
        let restored_control = ControlStore::open(restored_s3.join("control.sqlite3"))
            .await
            .unwrap();
        assert_eq!(
            restored_control
                .server_setting(&crate::blob_ops::backend_setting_key(s3_account))
                .await
                .unwrap()
                .as_deref(),
            Some("s3")
        );
        drop(restored_control);

        let local_root = tempfile::tempdir().unwrap();
        let local_data = local_root.path().join("data");
        let local_account = "restore-local-account";
        let local_control = ControlStore::open(local_data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&local_control, &local_data, local_account).await;
        let local_attachment_id = Uuid::new_v4().to_string();
        let local_bytes = b"local attachment bytes";
        register_page_attachment(
            &local_data,
            local_account,
            &local_attachment_id,
            local_bytes,
        )
        .await;
        write_account_attachment(
            &local_data,
            local_account,
            &local_attachment_id,
            local_bytes,
        );
        drop(local_control);
        let local_archive = local_root.path().join("local.tar.gz");
        backup(&local_data, &local_archive).unwrap();

        let mut entries = unpack_archive(&local_archive);
        let mut manifest: Manifest = serde_json::from_slice(&entries["manifest.json"]).unwrap();
        let attachment_prefix = format!("accounts/{local_account}/attachments");
        manifest
            .files
            .retain(|path, _| !path.starts_with(&format!("{attachment_prefix}/")));
        manifest.directories.retain(|path| {
            path != &attachment_prefix && !path.starts_with(&format!("{attachment_prefix}/"))
        });
        entries.retain(|path, _| {
            path != "manifest.json" && !path.starts_with(&format!("{attachment_prefix}/"))
        });
        entries.insert(
            "manifest.json".into(),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        );
        let missing_local_archive = local_root.path().join("local-missing-attachment.tar.gz");
        pack_test_archive(&missing_local_archive, &entries);

        let error = restore(
            &missing_local_archive,
            &local_root.path().join("restored-local"),
        )
        .unwrap_err();
        assert_eq!(
            error,
            format!(
                "Account {local_account} referenced attachment {local_attachment_id} is invalid (attachment directory is missing)."
            )
        );
    }

    /// Whole-install restore verification accepts a complete bucket,
    /// names the account and hash for a missing or tampered object, and a
    /// failed verification leaves the previous data recoverable.
    #[tokio::test]
    async fn restore_bucket_verification_covers_complete_missing_tampered_and_rollback() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let account_id = "restore-bucket-gate";
        let control = ControlStore::open(data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&control, &data, account_id).await;
        control
            .set_server_setting(&crate::blob_ops::backend_setting_key(account_id), "s3")
            .await
            .unwrap();
        let attachment_id = Uuid::new_v4().to_string();
        let bytes = b"whole install bucket attachment";
        let hash = register_page_attachment(&data, account_id, &attachment_id, bytes).await;
        control
            .record_attachment_object(&eggui_control::AttachmentObject {
                account_id: account_id.into(),
                sha256: hash.clone(),
                bytes: bytes.len() as i64,
                backend: "s3".into(),
                created_at_ms: now_ms(),
            })
            .await
            .unwrap();
        drop(control);
        let archive = root.path().join("s3-backup.tar.gz");
        backup(&data, &archive).unwrap();

        // A complete bucket satisfies restore verification.
        let restored = root.path().join("restored-complete");
        restore(&archive, &restored).unwrap();
        let bucket_root = root.path().join("bucket");
        fs::create_dir_all(&bucket_root).unwrap();
        let bucket = crate::blob::local::LocalBlobStore::new(&bucket_root);
        use crate::blob::BlobStore;
        bucket
            .put(&crate::blob::object_key(account_id, &hash), bytes, &hash)
            .await
            .unwrap();
        verify_restored_bucket_with_store(&restored, &bucket)
            .await
            .expect("a complete bucket verifies");

        // A missing object names the account and hash.
        let empty_root = root.path().join("empty-bucket");
        fs::create_dir_all(&empty_root).unwrap();
        let empty = crate::blob::local::LocalBlobStore::new(&empty_root);
        let missing = verify_restored_bucket_with_store(&restored, &empty)
            .await
            .expect_err("a missing object fails verification");
        assert!(
            missing.contains(&format!("Account {account_id} attachment {hash}")),
            "the missing-object error must name the account and hash: {missing}"
        );
        assert!(
            missing.contains("missing from the S3 bucket"),
            "the missing-object error must name the condition: {missing}"
        );

        // A tampered object names the account and hash.
        let tampered_root = root.path().join("tampered-bucket");
        let tampered_path = tampered_root.join(crate::blob::object_key(account_id, &hash));
        fs::create_dir_all(tampered_path.parent().unwrap()).unwrap();
        fs::write(&tampered_path, b"tampered bytes").unwrap();
        let tampered = crate::blob::local::LocalBlobStore::new(&tampered_root);
        let mismatch = verify_restored_bucket_with_store(&restored, &tampered)
            .await
            .expect_err("a tampered object fails verification");
        assert!(
            mismatch.contains(&format!("Account {account_id} attachment {hash}")),
            "the tampered-object error must name the account and hash: {mismatch}"
        );
        assert!(
            mismatch.contains("does not match its recorded hash"),
            "the tampered-object error must name the condition: {mismatch}"
        );

        // A failed verification leaves the previous data directory recoverable.
        let live = root.path().join("live-data");
        fs::create_dir_all(&live).unwrap();
        fs::write(live.join("previous-marker.txt"), b"previous data").unwrap();
        let rollback = restore(&archive, &live).unwrap();
        assert!(rollback.is_dir(), "restore preserves the previous tree");
        assert_eq!(
            fs::read(rollback.join("previous-marker.txt")).unwrap(),
            b"previous data"
        );
        let failed = verify_restored_bucket_with_store(&live, &empty)
            .await
            .expect_err("an empty bucket fails verification");
        let message = crate::restore_bucket_verification_error(&failed, &rollback, &live);
        assert!(
            message.starts_with("restore_bucket_verification_failed:"),
            "the command error is named: {message}"
        );
        assert!(
            message.contains(account_id) && message.contains(&hash),
            "the command error names the account and hash: {message}"
        );
        assert!(
            message.contains(&rollback.display().to_string()),
            "the command error names the rollback directory: {message}"
        );
        assert!(
            rollback.join("previous-marker.txt").is_file(),
            "the previous data remains recoverable"
        );
    }

    #[tokio::test]
    async fn backup_refuses_while_a_global_provider_write_holds_the_lock() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let control = ControlStore::open(data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&control, &data, "account-one").await;
        drop(control);
        let lock = crate::global_providers::GlobalProviderFileLock::acquire(
            &crate::global_providers::global_provider_lock_path_in_data_dir(&data),
        )
        .unwrap();

        let archive = root.path().join("accounts.tar.gz");
        let error = backup(&data, &archive).unwrap_err();
        assert!(
            error.contains("being updated by another process"),
            "the backup must refuse while a provider write holds the lock: {error}"
        );
        assert!(!archive.exists(), "a refused backup publishes no archive");

        drop(lock);
        backup(&data, &archive).unwrap();
        assert!(archive.exists());
    }

    #[tokio::test]
    async fn backup_contains_control_accounts_and_private_global_provider_secrets() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let control = ControlStore::open(data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&control, &data, "account-one").await;
        create_test_account(&control, &data, "account-two").await;
        drop(control);
        fs::write(
            data.join("accounts/account-one/providers.toml"),
            r#"[[connections]]
id = "one"
api_key = "sk-backup-secret"
"#,
        )
        .unwrap();
        let global_provider_path = data.join("global-providers.toml");
        fs::write(
            &global_provider_path,
            "version = 1\n[[connections]]\nid = \"global-one\"\nname = \"Global one\"\nbase_url = \"https://example.test/v1\"\napi_key = \"sk-global-backup-secret\"\n",
        )
        .unwrap();
        set_private(&File::open(&global_provider_path).unwrap()).unwrap();
        let journal_path = data.join(crate::global_providers::GLOBAL_PROVIDER_JOURNAL_FILENAME);
        let journal_bytes = b"{\"api_key\":\"sk-pending-backup-secret\"}";
        fs::write(&journal_path, journal_bytes).unwrap();
        set_private(&File::open(&journal_path).unwrap()).unwrap();

        let archive = root.path().join("accounts.tar.gz");
        backup(&data, &archive).unwrap();
        let entries = unpack_archive(&archive);

        assert!(entries.contains_key("control.sqlite3"));
        assert!(entries.contains_key("accounts/account-one/eggui.sqlite3"));
        assert!(entries.contains_key("accounts/account-two/eggui.sqlite3"));
        let provider_copy =
            String::from_utf8(entries["accounts/account-one/providers.toml"].clone()).unwrap();
        assert!(!provider_copy.contains("sk-backup-secret"));
        let global_provider_copy =
            String::from_utf8(entries["global-providers.toml"].clone()).unwrap();
        assert!(global_provider_copy.contains("sk-global-backup-secret"));
        let journal_copy =
            entries[crate::global_providers::GLOBAL_PROVIDER_JOURNAL_FILENAME].clone();
        assert!(String::from_utf8_lossy(&journal_copy).contains("sk-pending-backup-secret"));

        let restored_dir = root.path().join("restored-global-provider");
        restore(&archive, &restored_dir).unwrap();
        assert_eq!(
            fs::read_to_string(restored_dir.join("global-providers.toml")).unwrap(),
            global_provider_copy
        );
        let restored_journal_path =
            restored_dir.join(crate::global_providers::GLOBAL_PROVIDER_JOURNAL_FILENAME);
        assert_eq!(fs::read(&restored_journal_path).unwrap(), journal_copy);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(restored_dir.join("global-providers.toml"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert_eq!(
                fs::metadata(&restored_journal_path)
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }

    #[tokio::test]
    async fn restore_returns_both_account_roots_and_their_control_records() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let control = ControlStore::open(data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&control, &data, "restore-one").await;
        create_test_account(&control, &data, "restore-two").await;
        drop(control);

        let archive = root.path().join("restore.tar.gz");
        backup(&data, &archive).unwrap();
        let restored_dir = root.path().join("restored");
        restore(&archive, &restored_dir).unwrap();

        let restored_control = ControlStore::open(restored_dir.join("control.sqlite3"))
            .await
            .unwrap();
        let accounts = restored_control.list_accounts().await.unwrap();
        assert_eq!(
            accounts
                .iter()
                .map(|account| account.id.as_str())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["restore-one", "restore-two"])
        );
        for id in ["restore-one", "restore-two"] {
            assert!(
                restored_dir
                    .join("accounts")
                    .join(id)
                    .join("eggui.sqlite3")
                    .is_file()
            );
        }
    }

    #[tokio::test]
    async fn backup_excludes_legacy_root_after_adoption_is_recorded() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let control = ControlStore::open(data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&control, &data, "adopted-one").await;
        control
            .set_server_setting("adopted_account", "adopted-one")
            .await
            .unwrap();
        let legacy = Store::open(data.join("eggui.sqlite3")).await.unwrap();
        legacy.create_conversation().await.unwrap();
        drop(legacy);
        fs::write(
            data.join("providers.toml"),
            "connections = []
",
        )
        .unwrap();
        drop(control);

        let archive = root.path().join("adopted.tar.gz");
        backup(&data, &archive).unwrap();
        let entries = unpack_archive(&archive);

        assert!(entries.contains_key("control.sqlite3"));
        assert!(entries.contains_key("accounts/adopted-one/eggui.sqlite3"));
        assert!(!entries.contains_key("eggui.sqlite3"));
        assert!(!entries.contains_key("providers.toml"));
    }

    #[test]
    fn disk_headroom_walks_to_the_nearest_existing_directory() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("not-yet").join("data");
        assert_eq!(nearest_existing_path(&missing), root.path());
        assert_eq!(nearest_existing_path(root.path()), root.path());
    }

    #[test]
    fn server_lock_is_exclusive_and_released_on_drop() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let first = server_lock(&data).unwrap();
        first.try_lock_exclusive().unwrap();
        let second = server_lock(&data).unwrap();
        assert_eq!(
            second.try_lock_exclusive().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        drop(first);
        second.try_lock_exclusive().unwrap();
    }

    #[tokio::test]
    async fn doctor_names_enabled_global_providers_missing_private_credentials() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let config = root.path().join("config");
        fs::create_dir(&config).unwrap();
        set_private_dir(&config).unwrap();
        let control = ControlStore::open(data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&control, &data, "doctor-admin").await;
        control
            .save_global_provider(
                eggui_control::provider_access::GlobalProvider {
                    id: "doctor-global-provider".into(),
                    name: "Doctor global provider".into(),
                    kind: "openai-compatible".into(),
                    base_url: "https://example.test/v1".into(),
                    discovery_url: Some("https://example.test/models".into()),
                    enabled: true,
                    created_by: Some("doctor-admin".into()),
                    created_at_ms: now_ms(),
                    updated_at_ms: now_ms(),
                },
                Some("doctor-admin"),
                None,
            )
            .await
            .unwrap();
        drop(control);

        let journal_path = data.join(crate::global_providers::GLOBAL_PROVIDER_JOURNAL_FILENAME);
        fs::write(
            &journal_path,
            b"malformed pending journal sk-doctor-journal-secret",
        )
        .unwrap();
        set_private(&File::open(&journal_path).unwrap()).unwrap();
        let journal_problem = doctor(&data, &config, true).unwrap_err();
        assert!(journal_problem.contains("global provider write-ahead journal"));
        assert!(journal_problem.contains("restart EggUI to replay it"));
        assert!(!journal_problem.contains("sk-doctor-journal-secret"));
        fs::remove_file(&journal_path).unwrap();

        let missing = doctor(&data, &config, true).unwrap_err();
        assert!(missing.contains("doctor-global-provider"));
        assert!(missing.contains("global-providers.toml"));
        assert!(!missing.contains("sk-global-doctor-secret"));

        let secret_path = data.join("global-providers.toml");
        let matching_catalog = "version = 1\n[[connections]]\nid = \"doctor-global-provider\"\nname = \"Doctor global provider\"\nbase_url = \"https://example.test/v1\"\nmodels_url = \"https://example.test/models\"\napi_key = \"sk-global-doctor-secret\"\n";
        fs::write(&secret_path, matching_catalog).unwrap();
        set_private(&File::open(&secret_path).unwrap()).unwrap();
        doctor(&data, &config, true).expect("the matching private secret catalog passes doctor");

        for (stored, drifted) in [
            (
                "name = \"Doctor global provider\"",
                "name = \"Drifted provider name\"",
            ),
            (
                "base_url = \"https://example.test/v1\"",
                "base_url = \"https://drifted.example.test/v1\"",
            ),
            (
                "models_url = \"https://example.test/models\"",
                "models_url = \"https://drifted.example.test/models\"",
            ),
        ] {
            fs::write(&secret_path, matching_catalog.replace(stored, drifted)).unwrap();
            set_private(&File::open(&secret_path).unwrap()).unwrap();
            let drift = doctor(&data, &config, true).unwrap_err();
            assert!(drift.contains("doctor-global-provider"));
            assert!(drift.contains("metadata does not match"));
            assert!(!drift.contains("sk-global-doctor-secret"));
        }

        let catalog_with_orphan = format!(
            "{matching_catalog}\n[[connections]]\nid = \"orphan-global-secret\"\nname = \"Orphan\"\nbase_url = \"https://orphan.example.test/v1\"\napi_key = \"sk-orphan-secret\"\n"
        );
        fs::write(&secret_path, catalog_with_orphan).unwrap();
        set_private(&File::open(&secret_path).unwrap()).unwrap();
        let orphan = doctor(&data, &config, true).unwrap_err();
        assert!(orphan.contains("orphan-global-secret"));
        assert!(!orphan.contains("sk-orphan-secret"));
    }

    #[tokio::test]
    async fn doctor_reports_control_schema_account_count_and_account_schema_remedy() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let config = root.path().join("config");
        fs::create_dir(&config).unwrap();
        set_private_dir(&config).unwrap();
        let control = ControlStore::open(data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&control, &data, "doctor-one").await;
        drop(control);
        let account_database = data.join("accounts/doctor-one/eggui.sqlite3");
        let db = Connection::open(&account_database).unwrap();
        db.pragma_update(None, "user_version", SCHEMA_VERSION - 1)
            .unwrap();
        drop(db);

        let error = doctor(&data, &config, true).unwrap_err();

        assert!(error.contains(&format!(
            "control schema version v{}",
            eggui_control::CONTROL_SCHEMA_VERSION
        )));
        assert!(error.contains("control account count: 1"));
        assert!(error.contains("doctor-one content schema version"));
        assert!(error.contains("remedy: restart EggUI to apply the supported content migrations"));
    }

    #[tokio::test]
    async fn doctor_reports_an_account_whose_control_inventory_lags() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let control = ControlStore::open(data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&control, &data, "lagging-one").await;
        control
            .record_content_schema("lagging-one", SCHEMA_VERSION - 1, now_ms())
            .await
            .unwrap();
        drop(control);

        let mut failures = Vec::new();
        let mut reports = Vec::new();
        doctor_control_accounts(&data, DoctorControl::Sqlite, &mut failures, &mut reports);

        assert!(
            reports
                .iter()
                .any(|report| report == "content schema lagging on 1 account(s)"),
            "the laggard must be reported: {reports:?}"
        );
        assert!(
            failures.is_empty(),
            "a lagging inventory is a report, not a failure: {failures:?}"
        );
    }

    #[tokio::test]
    async fn doctor_reports_the_runtime_bound_and_the_descriptor_budget() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let config = root.path().join("config");
        fs::create_dir(&config).unwrap();
        set_private_dir(&config).unwrap();
        let control = ControlStore::open(data.join("control.sqlite3"))
            .await
            .unwrap();
        create_test_account(&control, &data, "doctor-bound").await;
        drop(control);

        // A healthy install passes the doctor; the bound, the on-disk roots
        // and the descriptor budget are reported on stdout.
        doctor(&data, &config, true).expect("a healthy install passes the doctor");
        let bound = crate::accounts::registry::MAX_OPEN_ACCOUNTS as u64;
        assert_eq!(bound, 32);
        // The base footprint plus the content-database pool.
        assert_eq!(
            bound * descriptors_per_runtime(),
            32 * (16 + store_pool_size())
        );
        assert!(store_pool_size() >= 1);
        #[cfg(unix)]
        {
            let limit = descriptor_limit().expect("unix reports a descriptor limit");
            assert!(limit > 0, "the descriptor limit is a real number: {limit}");
        }
    }
}
