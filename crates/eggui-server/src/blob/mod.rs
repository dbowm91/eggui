//! H014: the blob store seam.
//!
//! ADR-0047 decides that attachment bytes leave the node's data disk and
//! live in object storage, while the metadata stays in the account's content
//! database. The seam is a trait: no handler talks to a bucket or to a
//! directory directly, so the local backend that ships today and the S3
//! backend that a multi-node install uses are interchangeable.
//!
//! Three invariants hold behind the seam.
//!
//! * **Per-account isolation.** A key is prefixed with the account id, so a
//!   key from one account is never readable, guessable or listable through
//!   another account's scope.
//! * **Content addressing.** A key ends with the SHA-256 of the bytes it
//!   names. Identical bytes are stored once per account, and a read can
//!   check the bytes it got against the hash the key names.
//! * **No secret in the database.** Credentials belong to the backend's
//!   configuration, never to the control plane.

pub mod contract;
pub mod local;
pub mod s3;
pub mod signing;

use async_trait::async_trait;

/// The SHA-256 of some bytes, lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Hash a staged file incrementally with a bounded 64 KiB buffer.
pub async fn sha256_file(path: &std::path::Path) -> Result<(String, u64), BlobError> {
    use sha2::{Digest, Sha256};
    use tokio::io::AsyncReadExt;

    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|error| BlobError::Io(error.to_string()))?;
    let mut buffer = [0u8; 64 * 1024];
    let mut hasher = Sha256::new();
    let mut length = 0u64;
    loop {
        let read = file
            .read(&mut buffer)
            .await
            .map_err(|error| BlobError::Io(error.to_string()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        length = length.saturating_add(read as u64);
    }
    let digest = hasher.finalize();
    let sha256 = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok((sha256, length))
}

/// The key one account's object is stored under.
///
/// The key is `accounts/<account_id>/attachments/<sha256>`: the account
/// prefix keeps tenants apart and the hash suffix makes the bytes
/// content-addressed.
pub fn object_key(account_id: &str, sha256: &str) -> String {
    format!("accounts/{account_id}/attachments/{sha256}")
}

/// The account a key belongs to, when the key is well formed.
pub fn key_account(key: &str) -> Option<&str> {
    let rest = key.strip_prefix("accounts/")?;
    let (account, _) = rest.split_once('/')?;
    if account.is_empty() {
        return None;
    }
    Some(account)
}

/// The hash a key names, when the key is well formed.
pub fn key_hash(key: &str) -> Option<&str> {
    let rest = key.strip_prefix("accounts/")?;
    let (_, rest) = rest.split_once('/')?;
    let (namespace, hash) = rest.split_once('/')?;
    if namespace != "attachments" || hash.is_empty() {
        return None;
    }
    Some(hash)
}

/// Whether a key is well formed and belongs to one account.
pub fn key_is_valid(key: &str) -> bool {
    key_account(key).is_some() && key_hash(key).is_some()
}

/// A range of bytes inside one object.
///
/// The end is inclusive, so `0..=0` is the first byte and `0..=9` is the
/// first ten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    /// The first byte, counted from zero.
    pub start: u64,
    /// The last byte, counted from zero and included.
    pub end: u64,
}

impl ByteRange {
    /// Build a range.
    pub fn new(start: u64, end: u64) -> Self {
        Self { start, end }
    }

    /// How many bytes the range covers.
    pub fn len(&self) -> u64 {
        self.end.saturating_sub(self.start).saturating_add(1)
    }

    /// Whether the range covers nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The facts about one stored object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectStat {
    /// The key the object is stored under.
    pub key: String,
    /// How many bytes the object holds.
    pub bytes: u64,
    /// The hash the key names, when the backend knows it.
    pub sha256: Option<String>,
}

/// Why a blob operation failed.
#[derive(Debug, Clone)]
pub enum BlobError {
    /// No object is stored under the key.
    NotFound(String),
    /// The key, the range or the arguments are not usable.
    Invalid(String),
    /// The bytes do not hash to the hash the key names.
    HashMismatch {
        /// The key that was read.
        key: String,
        /// The hash the key names.
        expected: String,
        /// The hash the bytes actually have.
        actual: String,
    },
    /// The backend refused or could not be reached.
    Backend(String),
    /// The local filesystem refused.
    Io(String),
}

impl std::fmt::Display for BlobError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for BlobError {}

impl BlobError {
    /// The named error code a response carries.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "attachment_not_found",
            Self::Invalid(_) => "attachment_invalid",
            Self::HashMismatch { .. } => "attachment_hash_mismatch",
            Self::Backend(_) => "attachment_backend_unavailable",
            Self::Io(_) => "attachment_storage_failed",
        }
    }
}

/// The object store.
///
/// Implementations are safe to share across requests and are expected to be
/// cheap to clone behind an `Arc`.
#[async_trait]
pub trait BlobStore: Send + Sync {
    /// Store the bytes under the key and return what was stored.
    ///
    /// The bytes are checked against the hash the key names first, so a
    /// caller cannot store bytes under a key that claims another hash.
    async fn put(&self, key: &str, bytes: &[u8], sha256: &str) -> Result<ObjectStat, BlobError>;

    /// Store a file using a bounded streaming path and return what was stored.
    async fn put_file(
        &self,
        key: &str,
        path: &std::path::Path,
        sha256: &str,
        len: u64,
    ) -> Result<ObjectStat, BlobError>;

    /// Read the bytes under the key, without checking them.
    async fn get(&self, key: &str) -> Result<Vec<u8>, BlobError>;

    /// Read the bytes under the key and check them against the hash the key
    /// names.
    ///
    /// A mismatch is an error and the bytes are never returned, so a
    /// corrupted object cannot be served.
    async fn get_verified(&self, key: &str) -> Result<Vec<u8>, BlobError>;

    /// Read part of the bytes under the key.
    ///
    /// A range past the end of the object is an error rather than a short
    /// read, so a client cannot mistake a truncated object for a whole one.
    async fn get_range(&self, key: &str, range: ByteRange) -> Result<Vec<u8>, BlobError>;

    /// Remove the object under the key.
    ///
    /// `Ok(false)` means the key held nothing.
    async fn delete(&self, key: &str) -> Result<bool, BlobError>;

    /// Report what is stored under the key.
    async fn stat(&self, key: &str) -> Result<ObjectStat, BlobError>;

    /// List every object under a prefix.
    async fn list_prefix(&self, prefix: &str) -> Result<Vec<ObjectStat>, BlobError>;
}
