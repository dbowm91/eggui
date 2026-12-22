//! The local blob backend.
//!
//! The local backend keeps the shipped on-disk layout, so a self-hosted
//! install is unchanged and every existing attachment stays readable.

use std::fs::{self, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use async_trait::async_trait;

use super::{BlobError, BlobStore, ByteRange, ObjectStat, key_hash, key_is_valid, sha256_hex};

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A blob store over a directory on the node's disk.
#[derive(Debug, Clone)]
pub struct LocalBlobStore {
    root: PathBuf,
}

impl LocalBlobStore {
    /// Build a store rooted at one directory.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn validate_key(key: &str) -> Result<PathBuf, BlobError> {
        let invalid = || BlobError::Invalid(format!("invalid blob key {key:?}"));
        if key.is_empty()
            || key.contains('\\')
            || Path::new(key).is_absolute()
            || !key_is_valid(key)
        {
            return Err(invalid());
        }

        let parts: Vec<_> = key.split('/').collect();
        if parts.len() != 4
            || parts[0] != "accounts"
            || parts[1].is_empty()
            || parts[1] == "."
            || parts[1] == ".."
            || parts[2] != "attachments"
            || parts[3].len() != 64
            || !parts[3]
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            || Path::new(key)
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(invalid());
        }

        Ok(PathBuf::from(key))
    }

    fn canonical_root_for_read(&self, key: &str) -> Result<PathBuf, BlobError> {
        match fs::canonicalize(&self.root) {
            Ok(root) => Ok(root),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(BlobError::NotFound(key.to_owned()))
            }
            Err(error) => Err(BlobError::Io(error.to_string())),
        }
    }

    fn canonical_root_for_write(&self) -> Result<PathBuf, BlobError> {
        fs::create_dir_all(&self.root).map_err(|error| BlobError::Io(error.to_string()))?;
        fs::canonicalize(&self.root).map_err(|error| BlobError::Io(error.to_string()))
    }

    fn checked_parent(
        root: &Path,
        relative: &Path,
        key: &str,
        create: bool,
    ) -> Result<PathBuf, BlobError> {
        let components: Vec<_> = relative
            .components()
            .filter_map(|component| match component {
                Component::Normal(name) => Some(name.to_owned()),
                _ => None,
            })
            .collect();
        let Some((_last, parents)) = components.split_last() else {
            return Err(BlobError::Invalid(format!("invalid blob key {key:?}")));
        };
        let mut parent = root.to_path_buf();

        for name in parents {
            let next = parent.join(name);
            match fs::symlink_metadata(&next) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() || !metadata.is_dir() {
                        return Err(BlobError::Invalid(format!(
                            "blob path component is not a safe directory for key {key:?}"
                        )));
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
                    match fs::create_dir(&next) {
                        Ok(()) => {}
                        Err(create_error)
                            if create_error.kind() == std::io::ErrorKind::AlreadyExists => {}
                        Err(create_error) => {
                            return Err(BlobError::Io(create_error.to_string()));
                        }
                    }
                    let metadata = fs::symlink_metadata(&next)
                        .map_err(|metadata_error| BlobError::Io(metadata_error.to_string()))?;
                    if metadata.file_type().is_symlink() || !metadata.is_dir() {
                        return Err(BlobError::Invalid(format!(
                            "blob path component is not a safe directory for key {key:?}"
                        )));
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Err(BlobError::NotFound(key.to_owned()));
                }
                Err(error) => return Err(BlobError::Io(error.to_string())),
            }

            let resolved = fs::canonicalize(&next).map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    BlobError::NotFound(key.to_owned())
                } else {
                    BlobError::Io(error.to_string())
                }
            })?;
            if !resolved.starts_with(root) {
                return Err(BlobError::Invalid(format!(
                    "blob path escapes its root for key {key:?}"
                )));
            }
            parent = resolved;
        }

        Ok(parent)
    }

    fn resolve_read_path(&self, key: &str) -> Result<PathBuf, BlobError> {
        let relative = Self::validate_key(key)?;
        let root = self.canonical_root_for_read(key)?;
        let parent = Self::checked_parent(&root, &relative, key, false)?;
        let Some(name) = relative.file_name() else {
            return Err(BlobError::Invalid(format!("invalid blob key {key:?}")));
        };
        let candidate = parent.join(name);
        let metadata = match fs::symlink_metadata(&candidate) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(BlobError::NotFound(key.to_owned()));
            }
            Err(error) => return Err(BlobError::Io(error.to_string())),
        };
        if metadata.file_type().is_symlink() {
            return Err(BlobError::Invalid(format!(
                "blob object is a symbolic link for key {key:?}"
            )));
        }
        let resolved = fs::canonicalize(&candidate).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                BlobError::NotFound(key.to_owned())
            } else {
                BlobError::Io(error.to_string())
            }
        })?;
        if !resolved.starts_with(&root) {
            return Err(BlobError::Invalid(format!(
                "blob path escapes its root for key {key:?}"
            )));
        }
        Ok(resolved)
    }

    fn resolve_write_path(&self, key: &str) -> Result<(PathBuf, PathBuf), BlobError> {
        let relative = Self::validate_key(key)?;
        let root = self.canonical_root_for_write()?;
        let parent = Self::checked_parent(&root, &relative, key, true)?;
        let Some(name) = relative.file_name() else {
            return Err(BlobError::Invalid(format!("invalid blob key {key:?}")));
        };
        let target = parent.join(name);
        match fs::symlink_metadata(&target) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() || metadata.is_dir() {
                    return Err(BlobError::Invalid(format!(
                        "blob target is not a regular object path for key {key:?}"
                    )));
                }
                let resolved =
                    fs::canonicalize(&target).map_err(|error| BlobError::Io(error.to_string()))?;
                if !resolved.starts_with(&root) {
                    return Err(BlobError::Invalid(format!(
                        "blob path escapes its root for key {key:?}"
                    )));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(BlobError::Io(error.to_string())),
        }
        Ok((parent, target))
    }

    fn write_file_atomically(parent: &Path, target: &Path, source: &Path) -> Result<(), BlobError> {
        let mut temporary = None;
        for _ in 0..100 {
            let counter = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
            let name = format!(".blobtmp-{}-{counter}", std::process::id());
            let path = parent.join(name);
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            options.mode(0o600);
            match options.open(&path) {
                Ok(file) => {
                    temporary = Some((path, file));
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(BlobError::Io(error.to_string())),
            }
        }
        let Some((temporary_path, mut target_file)) = temporary else {
            return Err(BlobError::Io(
                "could not allocate a unique temporary blob file".to_owned(),
            ));
        };
        let copy_result = (|| {
            let mut source_file = fs::File::open(source)?;
            std::io::copy(&mut source_file, &mut target_file)?;
            target_file.sync_all()
        })();
        drop(target_file);
        if let Err(error) = copy_result {
            let _ = fs::remove_file(&temporary_path);
            return Err(BlobError::Io(error.to_string()));
        }
        if let Err(error) = fs::rename(&temporary_path, target) {
            let _ = fs::remove_file(&temporary_path);
            return Err(BlobError::Io(error.to_string()));
        }
        Ok(())
    }

    fn write_atomically(parent: &Path, target: &Path, bytes: &[u8]) -> Result<(), BlobError> {
        let mut temporary = None;
        for _ in 0..100 {
            let counter = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
            let name = format!(".blobtmp-{}-{counter}", std::process::id());
            let path = parent.join(name);
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            options.mode(0o600);
            match options.open(&path) {
                Ok(file) => {
                    temporary = Some((path, file));
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(BlobError::Io(error.to_string())),
            }
        }
        let Some((temporary_path, mut file)) = temporary else {
            return Err(BlobError::Io(
                "could not allocate a unique temporary blob file".to_owned(),
            ));
        };

        let write_result = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temporary_path);
            return Err(BlobError::Io(error.to_string()));
        }
        if let Err(error) = fs::rename(&temporary_path, target) {
            let _ = fs::remove_file(&temporary_path);
            return Err(BlobError::Io(error.to_string()));
        }
        Ok(())
    }
}

#[async_trait]
impl BlobStore for LocalBlobStore {
    async fn put(&self, key: &str, bytes: &[u8], sha256: &str) -> Result<ObjectStat, BlobError> {
        let relative = Self::validate_key(key)?;
        let actual = sha256_hex(bytes);
        if sha256 != actual {
            return Err(BlobError::HashMismatch {
                key: key.to_owned(),
                expected: sha256.to_owned(),
                actual,
            });
        }
        let Some(named_hash) = key_hash(key) else {
            return Err(BlobError::Invalid(format!("invalid blob key {key:?}")));
        };
        if named_hash != actual {
            return Err(BlobError::HashMismatch {
                key: key.to_owned(),
                expected: named_hash.to_owned(),
                actual,
            });
        }

        let (parent, target) = self.resolve_write_path(key)?;
        Self::write_atomically(&parent, &target, bytes)?;
        Ok(ObjectStat {
            key: relative.to_string_lossy().into_owned(),
            bytes: bytes.len() as u64,
            sha256: Some(named_hash.to_owned()),
        })
    }

    async fn put_file(
        &self,
        key: &str,
        path: &Path,
        sha256: &str,
        len: u64,
    ) -> Result<ObjectStat, BlobError> {
        let relative = Self::validate_key(key)?;
        let named_hash = key_hash(key).expect("validated blob key has a hash");
        if named_hash != sha256 {
            return Err(BlobError::HashMismatch {
                key: key.to_owned(),
                expected: named_hash.to_owned(),
                actual: sha256.to_owned(),
            });
        }
        let (actual, actual_len) = super::sha256_file(path).await?;
        if actual_len != len {
            return Err(BlobError::Invalid("staged blob length changed".to_owned()));
        }
        if actual != sha256 {
            return Err(BlobError::HashMismatch {
                key: key.to_owned(),
                expected: sha256.to_owned(),
                actual,
            });
        }
        let store = self.clone();
        let key_owned = key.to_owned();
        let source = path.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let (parent, target) = store.resolve_write_path(&key_owned)?;
            Self::write_file_atomically(&parent, &target, &source)
        })
        .await
        .map_err(|error| BlobError::Io(error.to_string()))??;
        Ok(ObjectStat {
            key: relative.to_string_lossy().into_owned(),
            bytes: len,
            sha256: Some(named_hash.to_owned()),
        })
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        let path = self.resolve_read_path(key)?;
        fs::read(path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                BlobError::NotFound(key.to_owned())
            } else {
                BlobError::Io(error.to_string())
            }
        })
    }

    async fn get_verified(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        let bytes = self.get(key).await?;
        let expected =
            key_hash(key).ok_or_else(|| BlobError::Invalid(format!("invalid blob key {key:?}")))?;
        let actual = sha256_hex(&bytes);
        if actual != expected {
            return Err(BlobError::HashMismatch {
                key: key.to_owned(),
                expected: expected.to_owned(),
                actual,
            });
        }
        Ok(bytes)
    }

    async fn get_range(&self, key: &str, range: ByteRange) -> Result<Vec<u8>, BlobError> {
        if range.end < range.start {
            return Err(BlobError::Invalid(format!(
                "invalid byte range {}..={} for key {key:?}",
                range.start, range.end
            )));
        }
        let bytes = self.get(key).await?;
        let object_len = u64::try_from(bytes.len()).map_err(|error| {
            BlobError::Io(format!("object length cannot be represented: {error}"))
        })?;
        if range.start >= object_len || range.end >= object_len {
            return Err(BlobError::Invalid(format!(
                "byte range {}..={} is outside object of {object_len} bytes",
                range.start, range.end
            )));
        }
        let start = usize::try_from(range.start)
            .map_err(|error| BlobError::Invalid(format!("invalid range start: {error}")))?;
        let end = usize::try_from(range.end)
            .ok()
            .and_then(|end| end.checked_add(1))
            .ok_or_else(|| BlobError::Invalid("invalid range end".to_owned()))?;
        Ok(bytes[start..end].to_vec())
    }

    async fn delete(&self, key: &str) -> Result<bool, BlobError> {
        match self.resolve_read_path(key) {
            Ok(path) => match fs::remove_file(path) {
                Ok(()) => Ok(true),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(error) => Err(BlobError::Io(error.to_string())),
            },
            Err(BlobError::NotFound(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn stat(&self, key: &str) -> Result<ObjectStat, BlobError> {
        let path = self.resolve_read_path(key)?;
        let metadata = fs::metadata(path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                BlobError::NotFound(key.to_owned())
            } else {
                BlobError::Io(error.to_string())
            }
        })?;
        Ok(ObjectStat {
            key: key.to_owned(),
            bytes: metadata.len(),
            sha256: key_hash(key).map(str::to_owned),
        })
    }

    async fn list_prefix(&self, prefix: &str) -> Result<Vec<ObjectStat>, BlobError> {
        validate_prefix(prefix)?;
        let root = match fs::canonicalize(&self.root) {
            Ok(root) => root,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(BlobError::Io(error.to_string())),
        };

        let mut pending = vec![root.clone()];
        let mut objects = Vec::new();
        while let Some(directory) = pending.pop() {
            for entry in
                fs::read_dir(&directory).map_err(|error| BlobError::Io(error.to_string()))?
            {
                let entry = entry.map_err(|error| BlobError::Io(error.to_string()))?;
                let file_type = entry
                    .file_type()
                    .map_err(|error| BlobError::Io(error.to_string()))?;
                if file_type.is_symlink() {
                    continue;
                }
                let path = entry.path();
                let resolved =
                    fs::canonicalize(&path).map_err(|error| BlobError::Io(error.to_string()))?;
                if !resolved.starts_with(&root) {
                    continue;
                }
                if file_type.is_dir() {
                    pending.push(resolved);
                    continue;
                }
                if !file_type.is_file()
                    || entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| name.starts_with(".blobtmp-"))
                {
                    continue;
                }
                let Some(key) = path.strip_prefix(&root).ok().and_then(Path::to_str) else {
                    continue;
                };
                if key.contains('\\') || !key.starts_with(prefix) {
                    continue;
                }
                let metadata =
                    fs::metadata(&resolved).map_err(|error| BlobError::Io(error.to_string()))?;
                objects.push(ObjectStat {
                    key: key.to_owned(),
                    bytes: metadata.len(),
                    sha256: if key_is_valid(key) {
                        key_hash(key).map(str::to_owned)
                    } else {
                        None
                    },
                });
            }
        }
        objects.sort_by(|left, right| left.key.cmp(&right.key));
        Ok(objects)
    }
}

fn validate_prefix(prefix: &str) -> Result<(), BlobError> {
    if prefix.contains('\\') || Path::new(prefix).is_absolute() {
        return Err(BlobError::Invalid(format!(
            "invalid blob prefix {prefix:?}"
        )));
    }
    let segments: Vec<_> = prefix.split('/').collect();
    if segments
        .iter()
        .any(|segment| *segment == "." || *segment == "..")
        || segments[..segments.len().saturating_sub(1)]
            .iter()
            .any(|segment| segment.is_empty())
    {
        return Err(BlobError::Invalid(format!(
            "invalid blob prefix {prefix:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{BlobError, BlobStore, ByteRange, LocalBlobStore};
    use crate::blob::{contract::run_contract, object_key, sha256_hex};

    #[tokio::test]
    async fn local_blob_store_passes_shared_contract() {
        let root = tempfile::tempdir().expect("temporary directory");
        let store = LocalBlobStore::new(root.path());
        run_contract(&store).await.expect("blob contract passed");
    }

    #[tokio::test]
    async fn staged_put_installs_verified_bytes_and_refuses_a_changed_source() {
        let root = tempfile::tempdir().expect("temporary directory");
        let staged = root.path().join("staged.blob");
        let bytes = b"staged body";
        fs::write(&staged, bytes).expect("write staged bytes");
        let store = LocalBlobStore::new(root.path().join("store"));
        let hash = sha256_hex(bytes);
        let key = object_key("staged-test", &hash);
        let stat = store
            .put_file(&key, &staged, &hash, bytes.len() as u64)
            .await
            .expect("install staged blob");
        assert_eq!(stat.bytes, bytes.len() as u64);
        assert_eq!(store.get_verified(&key).await.unwrap(), bytes);

        fs::write(&staged, b"tamper body").expect("change staged bytes");
        assert!(matches!(
            store
                .put_file(&key, &staged, &hash, bytes.len() as u64)
                .await,
            Err(BlobError::HashMismatch { .. })
        ));
        assert_eq!(store.get_verified(&key).await.unwrap(), bytes);
    }

    #[tokio::test]
    async fn verified_read_refuses_corrupted_object() {
        let root = tempfile::tempdir().expect("temporary directory");
        let store = LocalBlobStore::new(root.path());
        let bytes = b"original blob";
        let hash = sha256_hex(bytes);
        let key = object_key("corruption-test", &hash);
        store.put(&key, bytes, &hash).await.expect("store blob");

        let disk_path = root.path().join(&key);
        fs::write(&disk_path, b"tampered blob").expect("corrupt stored blob");

        assert_eq!(store.get(&key).await.expect("raw read"), b"tampered blob");
        assert!(matches!(
            store.get_verified(&key).await,
            Err(BlobError::HashMismatch { .. })
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stored_bytes_are_private_to_the_owner() {
        use std::os::unix::fs::PermissionsExt as _;

        let root = tempfile::tempdir().expect("temporary directory");
        let store = LocalBlobStore::new(root.path());
        let bytes = b"private blob";
        let hash = sha256_hex(bytes);
        let key = object_key("private-test", &hash);
        store.put(&key, bytes, &hash).await.expect("store blob");
        let mode = fs::metadata(root.path().join(&key))
            .expect("stored blob metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[tokio::test]
    async fn traversal_keys_are_rejected() {
        let root = tempfile::tempdir().expect("temporary directory");
        let store = LocalBlobStore::new(root.path());
        let hash = sha256_hex(b"test");
        for key in ["../../etc/passwd", "/etc/passwd", "accounts/../x"] {
            assert!(matches!(store.get(key).await, Err(BlobError::Invalid(_))));
            assert!(matches!(
                store.put(key, b"test", &hash).await,
                Err(BlobError::Invalid(_))
            ));
            assert!(matches!(
                store.get_range(key, ByteRange::new(0, 0)).await,
                Err(BlobError::Invalid(_))
            ));
            assert!(matches!(
                store.delete(key).await,
                Err(BlobError::Invalid(_))
            ));
            assert!(matches!(store.stat(key).await, Err(BlobError::Invalid(_))));
            assert!(matches!(
                store.get_verified(key).await,
                Err(BlobError::Invalid(_))
            ));
        }
    }
}
