//! Bounded private-file staging for attachment request bodies.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use axum::body::Body;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::{
    io::AsyncWriteExt,
    sync::{OwnedSemaphorePermit, Semaphore},
};
use uuid::Uuid;

const STAGING_CONCURRENCY_ENV: &str = "EGGUI_UPLOAD_STAGING_CONCURRENCY";
const DEFAULT_STAGING_CONCURRENCY: usize = 4;
pub(crate) const ATTACHMENT_MAX_BYTES: usize = 25 * 1024 * 1024;
pub(crate) const REQUEST_MAX_BYTES: usize = 64 * 1024 * 1024;
const STAGING_DIRECTORY: &str = ".upload-staging";
static UPLOAD_SEMAPHORE: OnceLock<Arc<Semaphore>> = OnceLock::new();

/// Parse the configured number of simultaneous body stages.
pub(crate) fn concurrency_from_env(value: Option<&str>) -> usize {
    match value.and_then(|raw| raw.parse::<usize>().ok()) {
        Some(value @ 1..=32) => value,
        None => DEFAULT_STAGING_CONCURRENCY,
        Some(_) => {
            tracing::warn!(
                variable = STAGING_CONCURRENCY_ENV,
                value = value.unwrap_or_default(),
                default = DEFAULT_STAGING_CONCURRENCY,
                "Invalid upload staging concurrency; using the default."
            );
            DEFAULT_STAGING_CONCURRENCY
        }
    }
}

fn process_semaphore() -> Arc<Semaphore> {
    UPLOAD_SEMAPHORE
        .get_or_init(|| {
            let concurrency =
                concurrency_from_env(std::env::var(STAGING_CONCURRENCY_ENV).ok().as_deref());
            Arc::new(Semaphore::new(concurrency))
        })
        .clone()
}

/// Try to acquire a staging slot without waiting or reading a request body.
fn try_acquire_from(semaphore: Arc<Semaphore>) -> Option<OwnedSemaphorePermit> {
    semaphore.try_acquire_owned().ok()
}

pub(crate) fn try_acquire() -> Option<OwnedSemaphorePermit> {
    try_acquire_from(process_semaphore())
}

/// The private node staging directory.
pub(crate) fn staging_directory(data_dir: &Path) -> PathBuf {
    data_dir.join(STAGING_DIRECTORY)
}

/// Remove stale staged files before the content node accepts requests.
pub(crate) fn sweep_stale(data_dir: &Path) -> io::Result<usize> {
    let directory = staging_directory(data_dir);
    let metadata = match fs::symlink_metadata(&directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "upload staging path is not a private directory",
        ));
    }
    let mut removed = 0;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let metadata = fs::symlink_metadata(entry.path())?;
        if metadata.is_file() && !metadata.file_type().is_symlink() {
            fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[derive(Debug)]
pub(crate) enum StageError {
    Empty,
    TooLarge,
    Body,
    Io,
}

/// A finished staged upload. Dropping it removes the file and releases its slot.
pub(crate) struct StagedUpload {
    pub(crate) path: PathBuf,
    pub(crate) bytes: usize,
    pub(crate) sha256: String,
    _permit: OwnedSemaphorePermit,
}

impl StagedUpload {
    /// H033 test seam: wrap an existing staged file and hold a staging slot.
    #[cfg(test)]
    pub(crate) fn for_test(
        path: PathBuf,
        bytes: usize,
        sha256: String,
    ) -> Result<Self, StageError> {
        let permit = try_acquire().ok_or(StageError::Io)?;
        Ok(Self {
            path,
            bytes,
            sha256,
            _permit: permit,
        })
    }
}

impl Drop for StagedUpload {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Stream a request body into a mode-0600 temporary file without collecting it.
pub(crate) async fn stage_body(
    data_dir: &Path,
    body: Body,
    permit: OwnedSemaphorePermit,
) -> Result<StagedUpload, StageError> {
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use tokio::fs::OpenOptions;

    let directory = staging_directory(data_dir);
    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|_| StageError::Io)?;
    let metadata = tokio::fs::symlink_metadata(&directory)
        .await
        .map_err(|_| StageError::Io)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(StageError::Io);
    }
    #[cfg(unix)]
    tokio::fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
        .await
        .map_err(|_| StageError::Io)?;

    let path = directory.join(format!("{}.part", Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut staged = StagedUpload {
        path,
        bytes: 0,
        sha256: String::new(),
        _permit: permit,
    };
    // Declare the file after its cleanup guard so cancellation closes it
    // before Drop removes the path (required on platforms that forbid
    // unlinking an open file).
    let mut file = options
        .open(&staged.path)
        .await
        .map_err(|_| StageError::Io)?;
    let mut stream = body.into_data_stream();
    let mut hasher = Sha256::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| StageError::Body)?;
        let next = staged
            .bytes
            .checked_add(chunk.len())
            .ok_or(StageError::TooLarge)?;
        if next > REQUEST_MAX_BYTES || next > ATTACHMENT_MAX_BYTES {
            return Err(StageError::TooLarge);
        }
        file.write_all(&chunk).await.map_err(|_| StageError::Io)?;
        hasher.update(&chunk);
        staged.bytes = next;
    }
    if staged.bytes == 0 {
        return Err(StageError::Empty);
    }
    file.flush().await.map_err(|_| StageError::Io)?;
    file.sync_all().await.map_err(|_| StageError::Io)?;
    staged.sha256 = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(staged)
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc, task::Poll};

    use axum::body::Body;
    use tokio::sync::Semaphore;

    use super::{
        ATTACHMENT_MAX_BYTES, StageError, StagedUpload, concurrency_from_env, stage_body,
        staging_directory, sweep_stale, try_acquire_from,
    };

    #[test]
    fn concurrency_configuration_is_bounded_and_defaults_safely() {
        assert_eq!(concurrency_from_env(None), 4);
        assert_eq!(concurrency_from_env(Some("1")), 1);
        assert_eq!(concurrency_from_env(Some("32")), 32);
        assert_eq!(concurrency_from_env(Some("0")), 4);
        assert_eq!(concurrency_from_env(Some("33")), 4);
        assert_eq!(concurrency_from_env(Some("bad")), 4);
    }

    #[tokio::test]
    async fn staging_hashes_stream_and_drop_removes_file_and_permit() {
        let directory = tempfile::tempdir().unwrap();
        let semaphore = Arc::new(Semaphore::new(1));
        let permit = semaphore.clone().try_acquire_owned().unwrap();
        let staged = stage_body(directory.path(), Body::from("staged bytes"), permit)
            .await
            .unwrap();
        assert_eq!(staged.bytes, 12);
        assert_eq!(staged.sha256, crate::blob::sha256_hex(b"staged bytes"));
        assert!(staged.path.exists());
        drop(staged);
        assert_eq!(semaphore.available_permits(), 1);
        assert!(
            fs::read_dir(staging_directory(directory.path()))
                .unwrap()
                .next()
                .is_none()
        );
    }

    #[tokio::test]
    async fn over_limit_and_empty_bodies_are_refused_and_cleaned() {
        let directory = tempfile::tempdir().unwrap();
        let semaphore = Arc::new(Semaphore::new(1));
        let permit = semaphore.clone().try_acquire_owned().unwrap();
        let too_large = vec![b'x'; ATTACHMENT_MAX_BYTES + 1];
        assert!(matches!(
            stage_body(directory.path(), Body::from(too_large), permit).await,
            Err(StageError::TooLarge)
        ));
        assert_eq!(semaphore.available_permits(), 1);
        let permit = semaphore.clone().try_acquire_owned().unwrap();
        assert!(matches!(
            stage_body(directory.path(), Body::empty(), permit).await,
            Err(StageError::Empty)
        ));
        assert_eq!(semaphore.available_permits(), 1);
        assert!(
            fs::read_dir(staging_directory(directory.path()))
                .unwrap()
                .next()
                .is_none()
        );
    }

    #[test]
    fn permit_acquisition_is_immediate_and_bounded() {
        let semaphore = Arc::new(Semaphore::new(4));
        let mut permits = (0..4)
            .map(|_| try_acquire_from(semaphore.clone()).expect("available slot"))
            .collect::<Vec<_>>();
        assert!(try_acquire_from(semaphore.clone()).is_none());
        drop(permits.pop());
        assert!(try_acquire_from(semaphore).is_some());
    }

    #[tokio::test]
    async fn cancellation_removes_partial_file_and_releases_the_permit() {
        let directory = tempfile::tempdir().unwrap();
        let semaphore = Arc::new(Semaphore::new(1));
        let permit = semaphore.clone().try_acquire_owned().unwrap();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let mut started_tx = Some(started_tx);
        let stream = futures_util::stream::poll_fn(move |_| {
            if let Some(started_tx) = started_tx.take() {
                let _ = started_tx.send(());
            }
            Poll::<Option<Result<bytes::Bytes, std::io::Error>>>::Pending
        });
        let data_dir = directory.path().to_path_buf();
        let task =
            tokio::spawn(
                async move { stage_body(&data_dir, Body::from_stream(stream), permit).await },
            );
        started_rx.await.expect("body stream was polled");
        task.abort();
        assert!(matches!(task.await, Err(error) if error.is_cancelled()));
        assert_eq!(semaphore.available_permits(), 1);
        assert!(
            fs::read_dir(staging_directory(directory.path()))
                .unwrap()
                .next()
                .is_none()
        );
    }

    #[tokio::test]
    async fn a_body_read_error_removes_partial_file_and_releases_the_permit() {
        let directory = tempfile::tempdir().unwrap();
        let semaphore = Arc::new(Semaphore::new(1));
        let permit = semaphore.clone().try_acquire_owned().unwrap();
        let stream = futures_util::stream::iter(vec![
            Ok::<_, std::io::Error>(bytes::Bytes::from_static(b"partial")),
            Err(std::io::Error::other("injected body failure")),
        ]);
        assert!(matches!(
            stage_body(directory.path(), Body::from_stream(stream), permit).await,
            Err(StageError::Body)
        ));
        assert_eq!(semaphore.available_permits(), 1);
        assert!(
            fs::read_dir(staging_directory(directory.path()))
                .unwrap()
                .next()
                .is_none()
        );
    }

    #[test]
    fn startup_sweep_removes_stale_files() {
        let directory = tempfile::tempdir().unwrap();
        let staging = staging_directory(directory.path());
        fs::create_dir(&staging).unwrap();
        fs::write(staging.join("stale.part"), b"stale").unwrap();
        assert_eq!(sweep_stale(directory.path()).unwrap(), 1);
        assert!(fs::read_dir(staging).unwrap().next().is_none());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn staged_directory_and_file_are_private() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().unwrap();
        let staged = stage_body(
            directory.path(),
            Body::from("private"),
            Arc::new(Semaphore::new(1)).try_acquire_owned().unwrap(),
        )
        .await
        .unwrap();
        let dir_mode = fs::metadata(staging_directory(directory.path()))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        let file_mode = fs::metadata(&staged.path).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);
        drop(staged);
    }

    #[allow(dead_code)]
    fn _guard_is_send(_: StagedUpload) {}
}
