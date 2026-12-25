//! The server-side attachment backend switch.
//!
//! An account's attachment bytes live in one of two places: on the node's
//! disk, in the layout the server has always used (the `local` backend), or
//! in an S3-compatible bucket (the `s3` backend). The choice is one
//! control-plane setting per account, so an operator can move one tenant to
//! object storage without touching the others.
//!
//! The bucket is configured by the environment only. The control plane
//! records which backend an account uses and which objects it holds; it
//! never holds a credential, and neither does a log line or an export.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, OnceLock},
};

use fs2::FileExt;

use crate::blob_ops::cache::{BlobReadCache, DEFAULT_CACHE_BUDGET_BYTES};

const BLOB_CACHE_MIB_ENV: &str = "EGGUI_BLOB_CACHE_MIB";
const MAX_BLOB_CACHE_MIB: usize = 65_536;
static NODE_BLOB_CACHE: OnceLock<Arc<BlobReadCache>> = OnceLock::new();

fn blob_cache_budget_bytes(value: Option<&str>) -> usize {
    let Some(value) = value else {
        return DEFAULT_CACHE_BUDGET_BYTES;
    };
    match value.parse::<usize>() {
        Ok(mib) if mib <= MAX_BLOB_CACHE_MIB => mib * 1024 * 1024,
        _ => {
            tracing::warn!(
                variable = BLOB_CACHE_MIB_ENV,
                value,
                default_mib = 1024,
                "Invalid blob read cache budget; using the default."
            );
            DEFAULT_CACHE_BUDGET_BYTES
        }
    }
}

/// The one bounded cache shared by all bucket-backed accounts on this node.
pub fn node_read_cache() -> Arc<BlobReadCache> {
    NODE_BLOB_CACHE
        .get_or_init(|| {
            let budget = blob_cache_budget_bytes(std::env::var(BLOB_CACHE_MIB_ENV).ok().as_deref());
            Arc::new(BlobReadCache::new(budget))
        })
        .clone()
}

use eggui_control::ControlStore;

use crate::blob::{BlobStore, local::LocalBlobStore, s3::S3BlobStore, s3::S3Config};
use crate::blob_ops;

/// The backend that keeps an account's attachment bytes on the node's disk.
pub const BACKEND_LOCAL: &str = "local";
/// The backend that keeps an account's attachment bytes in a bucket.
pub const BACKEND_S3: &str = "s3";

/// Which backend one account's attachment bytes live in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    /// The node's disk, in the shipped layout.
    Shipped,
    /// An S3-compatible bucket.
    S3,
}

impl BackendKind {
    /// Read a recorded backend name.
    ///
    /// An unknown name is an error. An operator's typo must never move
    /// tenant bytes onto the node's disk by falling back to the local store.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name.trim() {
            BACKEND_LOCAL => Ok(Self::Shipped),
            BACKEND_S3 => Ok(Self::S3),
            other => Err(format!(
                "the attachment backend {other:?} is not supported; expected {BACKEND_LOCAL:?} or {BACKEND_S3:?}"
            )),
        }
    }
}

/// The backend one account's attachment bytes live in.
///
/// A failed control-plane read is an error, never a silent switch to
/// the node's disk. The caller builds an unavailable store that fails every
/// attachment operation closed.
pub async fn account_backend(
    control: &ControlStore,
    account_id: &str,
) -> Result<BackendKind, String> {
    let name = blob_ops::account_backend(control, account_id)
        .await
        .map_err(|error| format!("the attachment backend could not be read: {error}"))?;
    BackendKind::parse(&name)
}

/// Build the bucket store this process can use, when the environment names
/// one.
///
/// The credentials come from the environment or from a private file. They
/// never reach the control plane, a log line, an export or a browser
/// response.
pub fn s3_store() -> Result<Option<Arc<dyn BlobStore>>, String> {
    let Some(bucket) = std::env::var("EGGUI_S3_BUCKET")
        .ok()
        .filter(|value| !value.trim().is_empty())
    else {
        return Ok(None);
    };
    let region = std::env::var("EGGUI_S3_REGION")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "us-east-1".to_owned());
    let mut config = S3Config::new(bucket.trim(), region);
    if let Some(endpoint) = std::env::var("EGGUI_S3_ENDPOINT")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        config.endpoint = Some(endpoint.trim().to_owned());
    }
    let (access_key_id, secret_access_key) = read_credentials()?;
    config.access_key_id = access_key_id;
    config.secret_access_key = secret_access_key;
    let store = S3BlobStore::connect(config)
        .map_err(|error| format!("the attachment bucket could not be configured: {error}"))?;
    Ok(Some(Arc::new(store) as Arc<dyn BlobStore>))
}

/// Read the bucket credentials from the environment or from a private file.
///
/// The file holds one `key = value` pair per line; a blank line and a line
/// that starts with `#` are ignored.
fn read_credentials() -> Result<(Option<String>, Option<String>), String> {
    if let Ok(path) = std::env::var("EGGUI_S3_CREDENTIALS_FILE") {
        let path = path.trim();
        if !path.is_empty() {
            // Credentials must be a private regular file, matching the
            // DSN file rule. A group- or world-readable secret is refused
            // instead of being trusted.
            let metadata = std::fs::symlink_metadata(path).map_err(|error| {
                format!("the attachment credentials file could not be read: {error}")
            })?;
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(
                    "the attachment credentials file must be a private regular file".to_owned(),
                );
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = metadata.permissions().mode() & 0o777;
                if mode & 0o077 != 0 {
                    return Err(format!(
                        "the attachment credentials file permissions are not private ({mode:o}); use chmod 600"
                    ));
                }
            }
            #[cfg(not(unix))]
            let _ = &metadata;
            let text = std::fs::read_to_string(path).map_err(|error| {
                format!("the attachment credentials file could not be read: {error}")
            })?;
            let mut access_key_id = None;
            let mut secret_access_key = None;
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let Some((key, value)) = line.split_once('=') else {
                    continue;
                };
                let value = value.trim().to_owned();
                if value.is_empty() {
                    continue;
                }
                match key.trim().to_ascii_lowercase().as_str() {
                    "access_key_id" | "access_key" => access_key_id = Some(value),
                    "secret_access_key" | "secret_key" => secret_access_key = Some(value),
                    _ => {}
                }
            }
            return match (access_key_id, secret_access_key) {
                (Some(access_key_id), Some(secret_access_key)) => {
                    Ok((Some(access_key_id), Some(secret_access_key)))
                }
                _ => Err("the attachment credentials file is incomplete".to_owned()),
            };
        }
    }
    let access_key_id = std::env::var("EGGUI_S3_ACCESS_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let secret_access_key = std::env::var("EGGUI_S3_SECRET_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty());
    Ok((access_key_id, secret_access_key))
}

/// Build the attachment store for one account.
///
/// The account's backend is read from the control plane. An account on the
/// bucket backend gets an object-store-backed store and never touches the
/// node's attachment directory. An account whose bucket cannot be opened
/// keeps every attachment operation failing: its bytes never fall back to
/// the node's disk, because a split account is worse than a broken one.
pub async fn attachment_store(
    directory: std::path::PathBuf,
    account_id: &str,
    content: &eggui_store::Store,
    control: Arc<ControlStore>,
) -> crate::AttachmentStore {
    let backend = match account_backend(&control, account_id).await {
        Ok(backend) => backend,
        Err(error) => {
            tracing::warn!(
                account_id = %account_id,
                error = %error,
                "The attachment backend could not be resolved; attachment operations fail closed."
            );
            return crate::AttachmentStore::unavailable(directory, error);
        }
    };
    if backend != BackendKind::S3 {
        return crate::AttachmentStore::new(directory);
    }
    let store = match s3_store() {
        Ok(store) => store,
        Err(error) => {
            tracing::warn!(
                account_id = %account_id,
                error = %error,
                "The attachment bucket could not be opened."
            );
            None
        }
    };
    if store.is_none() {
        tracing::warn!(
            account_id = %account_id,
            "The account is on the bucket backend, but no bucket is configured."
        );
    }
    crate::AttachmentStore::with_backend(
        directory,
        crate::AttachmentBackend {
            name: BACKEND_S3.to_owned(),
            store,
            account_id: account_id.to_owned(),
            content: content.clone(),
            control,
            cache: node_read_cache(),
            pending: crate::blob_ops::pending::node_registry(),
        },
    )
}

/// The attachment-backend operations an operator can run.
pub enum AttachmentsAction {
    /// Move one account's attachment bytes into the bucket and flip that
    /// account's backend.
    Migrate {
        /// The account to move.
        account: String,
        /// The backend to move it to.
        to: String,
    },
    /// Verify every recorded object against the backend that holds it.
    Doctor {
        /// The account to check, when the operator names one.
        account: Option<String>,
    },
}

/// Hold the data-directory server lock and the attachment barrier for an
/// offline migration.
///
/// A running server holds the exclusive server lock, so migration refuses
/// while it is live; the barrier keeps other offline attachment operations
/// out until the migration finishes. Both locks release when the guards drop,
/// including on every error path.
pub(crate) async fn lock_migration_directory(
    data_dir: &Path,
) -> Result<(std::fs::File, std::fs::File), String> {
    let server = crate::local_ops::server_lock(data_dir)
        .map_err(|_| "data_dir_in_use: the data directory could not be locked.".to_owned())?;
    server.try_lock_exclusive().map_err(|_| {
        "data_dir_in_use: stop the server before running eggui attachments migrate.".to_owned()
    })?;
    let barrier = crate::local_ops::lock_attachments_async(data_dir, false)
        .await
        .map_err(|error| format!("the attachment barrier could not be acquired: {error}"))?;
    Ok((server, barrier))
}

/// Run one attachment-backend operation an operator asked for.
pub async fn run(
    action: &AttachmentsAction,
    data_dir: &Path,
    config_dir: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let control_config = eggui_control::ControlConfig::resolve_in(data_dir, config_dir)
        .map_err(|error| format!("the control plane could not be configured: {error}"))?;
    let control = ControlStore::open_configured(&control_config).await?;
    match action {
        AttachmentsAction::Migrate { account, to } => {
            let to = to.trim().to_ascii_lowercase();
            if to != BACKEND_S3 {
                return Err(format!(
                    "the attachment backend {to:?} is not supported; the only migration target is {BACKEND_S3:?}"
                )
                .into());
            }
            if account.trim().is_empty() {
                return Err("attachments migrate requires --account".into());
            }
            let account = account.trim();
            // The migration CLI runs offline: a live server keeps the
            // account backend cached and may keep writing local rows, so
            // refuse while it holds the data-directory lock.
            let (_server_lock, _attachment_barrier) = lock_migration_directory(data_dir).await?;
            let paths = crate::accounts::paths::AccountPaths::new(data_dir, account)
                .map_err(|error| error.0)?;
            let source = paths
                .resolve_within("attachments")
                .map_err(|error| error.0)?;
            let store = s3_store()?
                .ok_or("the attachment bucket is not configured; set EGGUI_S3_BUCKET")?;
            let report = blob_ops::migrate::migrate_account(
                &control,
                account,
                &source,
                store.as_ref(),
                BACKEND_S3,
            )
            .await?;
            println!(
                "ok  {}: {} object(s) copied and verified, {} skipped, {} failed ({} -> {})",
                report.account_id,
                report.copied,
                report.skipped,
                report.failed,
                report.previous_backend,
                report.target_backend
            );
            for failure in &report.failures {
                println!("error  {}: {}", failure.sha256, failure.message);
            }
            if !report.backend_switched && report.failed == 0 {
                println!("ok  the account was already on {}", report.target_backend);
            }
            if report.failed > 0 {
                return Err(format!(
                    "{} object(s) could not be moved; the account stays on {}",
                    report.failed, report.previous_backend
                )
                .into());
            }
        }
        AttachmentsAction::Doctor { account } => {
            let mut stores: HashMap<String, Arc<dyn BlobStore>> = HashMap::new();
            stores.insert(
                BACKEND_LOCAL.to_owned(),
                Arc::new(LocalBlobStore::new(data_dir.join("blobs"))),
            );
            if let Some(store) = s3_store()? {
                stores.insert(BACKEND_S3.to_owned(), store);
            }
            match account
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                Some(account) => {
                    let report =
                        blob_ops::doctor::doctor_account(&control, account, &stores).await?;
                    print_account_report(&report);
                }
                None => {
                    let report = blob_ops::doctor::doctor_all(&control, &stores).await?;
                    println!(
                        "ok  {} account(s) checked, {} with an unreachable backend, {} missing object(s), {} mismatched object(s)",
                        report.accounts.len(),
                        report.accounts_with_unreachable_backend,
                        report.missing_objects,
                        report.mismatched_objects
                    );
                    for account in &report.accounts {
                        print_account_report(account);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Print what the doctor found for one account.
fn print_account_report(report: &blob_ops::doctor::DoctorAccountReport) {
    println!(
        "ok  {}: backend {}, {} missing object(s), {} mismatched object(s)",
        report.account_id,
        report.backend,
        report.missing.len(),
        report.mismatched.len()
    );
    for reason in &report.unreachable_reasons {
        println!("error  {}: {reason}", report.account_id);
    }
    for sha256 in &report.missing {
        println!("error  {}: object {sha256} is missing", report.account_id);
    }
    for mismatch in &report.mismatched {
        println!(
            "error  {}: object {}: {}",
            report.account_id, mismatch.sha256, mismatch.message
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{lock_migration_directory, read_credentials};
    use fs2::FileExt;
    use std::time::Duration;

    #[tokio::test]
    async fn migration_lock_refuses_while_a_server_holds_the_data_directory() {
        let directory = tempfile::tempdir().expect("data directory");
        let data_dir = directory.path().join("data");
        std::fs::create_dir_all(&data_dir).expect("create data directory");
        let server = crate::local_ops::server_lock(&data_dir).expect("serving lock");
        server.try_lock_exclusive().expect("server holds the lock");

        let error = lock_migration_directory(&data_dir)
            .await
            .expect_err("a running server refuses migration");
        assert!(error.contains("data_dir_in_use"), "{error}");

        drop(server);
        let locks = lock_migration_directory(&data_dir)
            .await
            .expect("the lock is free once the server stops");
        drop(locks);
    }

    #[tokio::test]
    async fn migration_lock_waits_for_and_holds_the_attachment_barrier() {
        let directory = tempfile::tempdir().expect("data directory");
        let data_dir = directory.path().join("data");
        std::fs::create_dir_all(&data_dir).expect("create data directory");
        let held = crate::local_ops::lock_attachments(&data_dir, false).expect("hold barrier");
        let waiter_dir = data_dir.clone();
        let waiter = tokio::spawn(async move { lock_migration_directory(&waiter_dir).await });
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(
            !waiter.is_finished(),
            "migration must wait for the attachment barrier"
        );
        drop(held);
        let locks = tokio::time::timeout(Duration::from_secs(2), waiter)
            .await
            .expect("migration acquires the barrier once it is free")
            .expect("migration lock task joins")
            .expect("migration lock succeeds");
        drop(locks);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn blob_service_credentials_file_must_be_private() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().expect("credentials directory");
        let good = directory.path().join("good.credentials");
        std::fs::write(
            &good,
            "access_key_id = test-access\nsecret_access_key = test-secret\n",
        )
        .expect("write private credentials");
        std::fs::set_permissions(&good, std::fs::Permissions::from_mode(0o600))
            .expect("chmod 600 credentials");

        let bad = directory.path().join("bad.credentials");
        std::fs::write(
            &bad,
            "access_key_id = test-access\nsecret_access_key = test-secret\n",
        )
        .expect("write shared credentials");
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o644))
            .expect("chmod 644 credentials");

        let previous = std::env::var_os("EGGUI_S3_CREDENTIALS_FILE");
        // SAFETY: this test restores the process environment before asserting
        // and no other unit test reads this variable concurrently.
        unsafe {
            std::env::set_var("EGGUI_S3_CREDENTIALS_FILE", &good);
        }
        let accepted = read_credentials();
        unsafe {
            std::env::set_var("EGGUI_S3_CREDENTIALS_FILE", &bad);
        }
        let rejected = read_credentials();
        unsafe {
            match previous {
                Some(value) => std::env::set_var("EGGUI_S3_CREDENTIALS_FILE", value),
                None => std::env::remove_var("EGGUI_S3_CREDENTIALS_FILE"),
            }
        }

        assert!(
            accepted.is_ok(),
            "a 0600 credentials file must be accepted: {accepted:?}"
        );
        assert!(
            rejected.is_err(),
            "a 0644 credentials file must be refused: {rejected:?}"
        );
    }

    #[cfg(not(unix))]
    #[test]
    fn blob_service_credentials_file_permissions_are_unix_specific() {}
}
