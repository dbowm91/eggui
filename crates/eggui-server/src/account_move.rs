//! H012: the quiesced, verified account move.
//!
//! ADR-0045 decides that a move stops accepting the account, waits for its
//! runs to settle, closes the runtime, verifies the directory against a
//! hash manifest, copies, verifies the copy, bumps the generation, then
//! reopens. A failed move leaves the account where it was and the placement
//! unchanged, so a failed move is an inconvenience rather than a split
//! brain.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use eggui_control::{AccountPlacement, ControlError, ControlStore};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use rusqlite::{Connection, OpenFlags, backup::Backup};
use sha2::{Digest, Sha256};
use tar::{Archive, Builder, EntryType, Header};
use uuid::Uuid;

/// The name of the manifest inside a bundle.
pub const MANIFEST_NAME: &str = "manifest.json";

/// One file in the bundle and the hash of its bytes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ManifestEntry {
    /// The path inside the account root, relative and slash separated.
    pub path: String,
    /// The length of the file in bytes.
    pub bytes: u64,
    /// The SHA-256 of the file's bytes, lowercase hex.
    pub sha256: String,
}

/// The manifest of one account bundle.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Manifest {
    /// The account the bundle carries.
    pub account_id: String,
    /// The placement generation the bundle was taken at.
    pub generation: i64,
    /// The content schema version the bundled database is at.
    pub content_schema_version: i64,
    /// Every file in the bundle.
    pub files: Vec<ManifestEntry>,
    /// Attachment object facts keyed by account ID.
    #[serde(default)]
    pub attachment_summaries: BTreeMap<String, AttachmentSummary>,
}

/// One attachment object recorded in the bundle manifest.
///
/// H020: an S3 account's bytes stay in the bucket, so the bundle carries the
/// hashes and lengths that restore must verify before it trusts the tree.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ManifestAttachmentObject {
    /// The SHA-256 of the object's bytes, lowercase hex.
    pub sha256: String,
    /// The length of the object in bytes.
    pub bytes: u64,
}

/// Attachment metadata summarized in the move manifest.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AttachmentSummary {
    /// The selected attachment backend.
    pub backend: String,
    /// The number of registered attachment objects.
    pub object_count: i64,
    /// The total bytes represented by those objects.
    pub total_bytes: i64,
    /// H020: the object hashes and lengths for an S3 account. Older bundles
    /// omit this field and deserialize to an empty list; an S3 import refuses
    /// such a bundle rather than claiming the bucket was verified.
    #[serde(default)]
    pub objects: Vec<ManifestAttachmentObject>,
}

/// H020: where import gets the bucket store that holds an S3 account's bytes.
// The Store and Unavailable variants are constructed by tests and callers that
// do not resolve the process's configured bucket; the shipped CLI uses
// Configured.
#[allow(dead_code)]
pub enum ImportAttachmentVerification {
    /// Resolve the process's configured bucket from `EGGUI_S3_*`. The shipped
    /// `eggui account import` command uses this.
    Configured,
    /// Verify against an already-opened bucket store (tests and callers that
    /// hold a store).
    Store(Arc<dyn crate::blob::BlobStore>),
    /// No bucket context is available; an S3 bundle is refused rather than
    /// imported unverified.
    Unavailable,
}

/// What an export produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportReport {
    /// The account that was exported.
    pub account_id: String,
    /// The generation the export was taken at.
    pub generation: i64,
    /// How many files the bundle carries.
    pub files: usize,
    /// How many bytes the bundle carries.
    pub bytes: u64,
    /// The SHA-256 of the bundle file itself.
    pub bundle_sha256: String,
}

/// What an import verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    /// The account that was imported.
    pub account_id: String,
    /// How many files were verified.
    pub files: usize,
    /// The content schema version the imported database is at.
    pub content_schema_version: i64,
    /// The backend holding attachment bytes; `s3` bytes remain in the bucket.
    pub attachment_backend: String,
}

/// Why a move step failed.
#[derive(Debug, Clone)]
pub enum MoveError {
    /// The account has no directory to export.
    NoSuchAccount(String),
    /// The bundle's manifest names a different account.
    WrongAccount {
        /// The account the bundle carries.
        bundle: String,
        /// The account the operator named.
        expected: String,
    },
    /// A file's bytes do not match the hash the manifest records.
    HashMismatch {
        /// The file that did not match.
        path: String,
        /// The hash the manifest records.
        expected: String,
        /// The hash the bytes have.
        actual: String,
    },
    /// A file the manifest names is missing from the bundle.
    MissingFile(String),
    /// A bundle path is not a safe relative path inside the account root.
    UnsafePath(String),
    /// The bundled database is at a content schema this binary cannot open.
    ContentSchemaTooNew {
        /// The schema version the bundle is at.
        found: i64,
    },
    /// The bundle could not be read or written.
    Io(String),
    /// The control plane refused the write.
    Control(ControlError),
    /// H020: an S3 bundle does not carry the object hashes import must verify.
    AttachmentHashesMissing {
        /// The account whose summary lacks the hashes.
        account_id: String,
        /// The object count the summary records.
        expected: i64,
        /// How many object entries the summary carried.
        found: i64,
    },
    /// H020: an object the S3 bundle names is absent from the bucket.
    AttachmentObjectMissing {
        /// The account the object belongs to.
        account_id: String,
        /// The missing object's SHA-256.
        sha256: String,
    },
    /// H020: an object in the bucket is corrupt or has an unexpected length.
    AttachmentObjectMismatch {
        /// The account the object belongs to.
        account_id: String,
        /// The object's SHA-256.
        sha256: String,
    },
    /// H020: the S3 bucket could not be reached to verify the bundle.
    AttachmentBackendUnavailable {
        /// The account whose objects could not be verified.
        account_id: String,
        /// Why the bucket could not be used.
        reason: String,
    },
}

impl PartialEq for MoveError {
    fn eq(&self, other: &Self) -> bool {
        use MoveError::*;

        match (self, other) {
            (NoSuchAccount(left), NoSuchAccount(right))
            | (MissingFile(left), MissingFile(right)) => left == right,
            (
                WrongAccount {
                    bundle: left_bundle,
                    expected: left_expected,
                },
                WrongAccount {
                    bundle: right_bundle,
                    expected: right_expected,
                },
            ) => left_bundle == right_bundle && left_expected == right_expected,
            (
                HashMismatch {
                    path: left_path,
                    expected: left_expected,
                    actual: left_actual,
                },
                HashMismatch {
                    path: right_path,
                    expected: right_expected,
                    actual: right_actual,
                },
            ) => {
                left_path == right_path
                    && left_expected == right_expected
                    && left_actual == right_actual
            }
            (UnsafePath(left), UnsafePath(right)) | (Io(left), Io(right)) => left == right,
            (ContentSchemaTooNew { found: left }, ContentSchemaTooNew { found: right }) => {
                left == right
            }
            (
                AttachmentHashesMissing {
                    account_id: left_account,
                    expected: left_expected,
                    found: left_found,
                },
                AttachmentHashesMissing {
                    account_id: right_account,
                    expected: right_expected,
                    found: right_found,
                },
            ) => {
                left_account == right_account
                    && left_expected == right_expected
                    && left_found == right_found
            }
            (
                AttachmentObjectMissing {
                    account_id: left_account,
                    sha256: left_sha256,
                },
                AttachmentObjectMissing {
                    account_id: right_account,
                    sha256: right_sha256,
                },
            )
            | (
                AttachmentObjectMismatch {
                    account_id: left_account,
                    sha256: left_sha256,
                },
                AttachmentObjectMismatch {
                    account_id: right_account,
                    sha256: right_sha256,
                },
            ) => left_account == right_account && left_sha256 == right_sha256,
            (
                AttachmentBackendUnavailable {
                    account_id: left_account,
                    reason: left_reason,
                },
                AttachmentBackendUnavailable {
                    account_id: right_account,
                    reason: right_reason,
                },
            ) => left_account == right_account && left_reason == right_reason,
            (Control(left), Control(right)) => left.0 == right.0,
            _ => false,
        }
    }
}

impl Eq for MoveError {}

impl std::fmt::Display for MoveError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AttachmentHashesMissing {
                account_id,
                expected,
                found,
            } => write!(
                formatter,
                "attachment_hashes_missing: account {account_id} bundle records {expected} S3 object(s) and carries {found} hash entry; re-export the bundle with this binary"
            ),
            Self::AttachmentObjectMissing { account_id, sha256 } => write!(
                formatter,
                "attachment_object_missing: account {account_id} attachment {sha256} is missing from the S3 bucket"
            ),
            Self::AttachmentObjectMismatch { account_id, sha256 } => write!(
                formatter,
                "attachment_object_mismatch: account {account_id} attachment {sha256} does not match its recorded hash or length"
            ),
            Self::AttachmentBackendUnavailable { account_id, reason } => write!(
                formatter,
                "attachment_backend_unavailable: account {account_id} S3 bucket could not be verified: {reason}"
            ),
            other => write!(formatter, "{other:?}"),
        }
    }
}

impl std::error::Error for MoveError {}

impl From<ControlError> for MoveError {
    fn from(error: ControlError) -> Self {
        Self::Control(error)
    }
}

/// Export one account into a bundle.
///
/// The bundle is a gzipped tar holding the account directory and a manifest
/// of every file with its SHA-256. The export is refused when the account
/// has no directory.
///
/// The snapshot is a consistent image of the account database, not of the
/// account: the tree is copied before the snapshot is taken, so a file written
/// between the two is absent from the bundle and a file deleted between them
/// is referenced by nothing. A restored database can therefore reference bytes
/// the bundle does not carry. A caller that needs one image of the whole
/// account quiesces it first.
pub async fn export_account(
    control: &ControlStore,
    data_dir: &Path,
    account_id: &str,
    out: &Path,
) -> Result<ExportReport, MoveError> {
    let account_paths = crate::accounts::paths::AccountPaths::new(data_dir, account_id)
        .map_err(|error| MoveError::Io(error.to_string()))?;
    let root = account_paths.root();
    let root_metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(MoveError::NoSuchAccount(account_id.to_owned()));
        }
        Err(error) => return Err(io_error(error)),
    };
    if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
        return Err(MoveError::Io(
            "Account root is not a regular directory.".into(),
        ));
    }

    let generation = control
        .placement_for(account_id)
        .await?
        .map(|placement| placement.generation)
        .unwrap_or(0);

    let attachment_summary = crate::blob_ops::backup::backup_attachment_summary(control, account_id)
        .await
        .map_err(|_| {
            MoveError::Io(
                "Attachment backend facts could not be read; repair control metadata and retry the export."
                    .into(),
            )
        })?;
    let s3_backend = attachment_summary.backend == "s3";
    // H020: an S3 account's bytes stay in the bucket; the manifest carries
    // the object hashes and lengths so import can verify them before writing.
    let attachment_objects = if s3_backend {
        let mut objects = control
            .list_attachment_objects(account_id)
            .await
            .map_err(|_| {
                MoveError::Io(
                    "Attachment object catalogue could not be read; repair control metadata and retry the export."
                        .into(),
                )
            })?
            .into_iter()
            .map(|object| ManifestAttachmentObject {
                sha256: object.sha256,
                bytes: u64::try_from(object.bytes).unwrap_or(0),
            })
            .collect::<Vec<_>>();
        objects.sort_by(|left, right| left.sha256.cmp(&right.sha256));
        objects
    } else {
        Vec::new()
    };
    let staging = ScratchDir::in_system_temp("eggui-account-export")?;
    copy_account_files(root, &staging.path, s3_backend)?;

    let source_database = account_paths.database();
    let source = Connection::open_with_flags(
        &source_database,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(io_error)?;
    source
        .busy_timeout(Duration::from_secs(10))
        .map_err(io_error)?;

    let staged_database = staging.path.join("eggui.sqlite3");
    let mut destination = Connection::open(&staged_database).map_err(io_error)?;
    let backup = Backup::new(&source, &mut destination).map_err(io_error)?;
    backup
        .run_to_completion(128, Duration::from_millis(25), None)
        .map_err(io_error)?;
    drop(backup);
    drop(destination);
    drop(source);

    let database = Connection::open_with_flags(
        &staged_database,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(io_error)?;
    let content_schema_version: i64 = database
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(io_error)?;
    drop(database);

    let mut file_paths = Vec::new();
    collect_files(&staging.path, &staging.path, &mut file_paths)?;
    file_paths.sort();

    let mut files = Vec::with_capacity(file_paths.len());
    let mut total_bytes = 0u64;
    for path in file_paths {
        let staged_file = staging.path.join(path_from_slash(&path));
        let (bytes, sha256) = hash_file(&staged_file)?;
        total_bytes = total_bytes.saturating_add(bytes);
        files.push(ManifestEntry {
            path,
            bytes,
            sha256,
        });
    }

    let manifest = Manifest {
        account_id: account_id.to_owned(),
        generation,
        content_schema_version,
        files,
        attachment_summaries: BTreeMap::from([(
            account_id.to_owned(),
            AttachmentSummary {
                backend: attachment_summary.backend,
                object_count: attachment_summary.object_count,
                total_bytes: attachment_summary.total_bytes,
                objects: attachment_objects,
            },
        )]),
    };
    let manifest_bytes = serde_json::to_vec(&manifest).map_err(io_error)?;
    let bundle_file = File::create(out).map_err(io_error)?;
    let encoder = GzEncoder::new(bundle_file, Compression::default());
    let mut archive = Builder::new(encoder);
    append_bytes(&mut archive, MANIFEST_NAME, &manifest_bytes)?;

    for entry in &manifest.files {
        let source_file = staging.path.join(path_from_slash(&entry.path));
        let mut file = File::open(source_file).map_err(io_error)?;
        let mut header = regular_file_header(entry.bytes);
        archive
            .append_data(&mut header, format!("account/{}", entry.path), &mut file)
            .map_err(io_error)?;
    }

    archive.finish().map_err(io_error)?;
    let encoder = archive.into_inner().map_err(io_error)?;
    let bundle_file = encoder.finish().map_err(io_error)?;
    bundle_file.sync_all().map_err(io_error)?;
    drop(bundle_file);

    let (_, bundle_sha256) = hash_file(out)?;
    Ok(ExportReport {
        account_id: account_id.to_owned(),
        generation,
        files: manifest.files.len(),
        bytes: total_bytes,
        bundle_sha256,
    })
}

/// What a bundle verification found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleSummary {
    /// The account the bundle carries.
    pub account_id: String,
    /// How many files the bundle carries.
    pub files: usize,
    /// The content schema version of the bundled database.
    pub content_schema_version: i64,
}

/// Verify a bundle without restoring it.
///
/// The manifest is the first entry in the bundle, so this reads the head of
/// the archive and stops there. It proves the bundle is a readable archive
/// carrying the expected account, which is what a backup has to show before
/// it is published and recorded as the account's restore point.
pub fn verify_bundle(bundle: &Path, expected_account: &str) -> Result<BundleSummary, MoveError> {
    let input = File::open(bundle).map_err(io_error)?;
    let mut archive = Archive::new(GzDecoder::new(input));
    let entries = archive.entries().map_err(io_error)?;
    for entry_result in entries {
        let mut entry = entry_result.map_err(io_error)?;
        let archive_path = entry
            .path()
            .map_err(io_error)?
            .to_str()
            .ok_or_else(|| MoveError::Io("Bundle contains a non-UTF-8 path.".into()))?
            .to_owned();
        if archive_path != MANIFEST_NAME {
            continue;
        }
        if !entry.header().entry_type().is_file() {
            return Err(MoveError::Io(
                "Bundle has an invalid manifest entry.".into(),
            ));
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(io_error)?;
        let manifest: Manifest = serde_json::from_slice(&bytes).map_err(io_error)?;
        if manifest.account_id != expected_account {
            return Err(MoveError::WrongAccount {
                bundle: manifest.account_id,
                expected: expected_account.to_owned(),
            });
        }
        return Ok(BundleSummary {
            account_id: manifest.account_id,
            files: manifest.files.len(),
            content_schema_version: manifest.content_schema_version,
        });
    }
    Err(MoveError::Io(
        "Bundle does not contain manifest.json.".into(),
    ))
}

/// Write one account's bundle and publish it only when it is complete.
///
/// This is the one bundle writer. The scheduled backup and the operator's
/// backup command both come through here, so both produce the same bytes
/// and the same verification. The bundle is written to a temporary path
/// beside its destination and published by a rename, so a half-written
/// bundle is never visible as a restore point and a failed export leaves
/// nothing behind.
pub async fn write_account_bundle(
    control: &ControlStore,
    data_dir: &Path,
    account_id: &str,
    out: &Path,
) -> Result<ExportReport, MoveError> {
    let parent = match out.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    fs::create_dir_all(&parent).map_err(io_error)?;
    let staging = parent.join(format!(".eggui-bundle-{}.partial", Uuid::new_v4()));
    let report = match export_account(control, data_dir, account_id, &staging).await {
        Ok(report) => report,
        Err(error) => {
            let _ = fs::remove_file(&staging);
            return Err(error);
        }
    };
    if let Err(error) = verify_bundle(&staging, account_id) {
        let _ = fs::remove_file(&staging);
        return Err(error);
    }
    if let Err(error) = fs::rename(&staging, out) {
        let _ = fs::remove_file(&staging);
        return Err(io_error(error));
    }
    Ok(report)
}

/// Import one bundle into a data directory.
///
/// Every file is verified against the manifest before anything is written
/// into the account's directory, so a corrupt bundle leaves the target
/// untouched.
pub async fn import_account(
    bundle: &Path,
    data_dir: &Path,
    expected_account: &str,
    attachment_verification: ImportAttachmentVerification,
) -> Result<ImportReport, MoveError> {
    let verification = ScratchDir::in_system_temp("eggui-account-import-verify")?;
    let input = File::open(bundle).map_err(io_error)?;
    let mut archive = Archive::new(GzDecoder::new(input));
    let mut manifest_bytes = None;
    let mut staged_files = Vec::new();
    let mut entry_index = 0usize;

    let entries = archive.entries().map_err(io_error)?;
    for entry_result in entries {
        let mut entry = entry_result.map_err(io_error)?;
        let archive_path = entry
            .path()
            .map_err(io_error)?
            .to_str()
            .ok_or_else(|| MoveError::Io("Bundle contains a non-UTF-8 path.".into()))?
            .to_owned();
        let entry_type = entry.header().entry_type();

        if archive_path == MANIFEST_NAME {
            if !entry_type.is_file() || manifest_bytes.is_some() {
                return Err(MoveError::Io(
                    "Bundle has an invalid manifest entry.".into(),
                ));
            }
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).map_err(io_error)?;
            manifest_bytes = Some(bytes);
            continue;
        }

        let relative_path = if archive_path == "account" || archive_path == "account/" {
            if entry_type.is_dir() {
                continue;
            }
            return Err(MoveError::UnsafePath(archive_path));
        } else if let Some(relative) = archive_path.strip_prefix("account/") {
            validate_relative_path(relative)?;
            Some(relative.to_owned())
        } else {
            None
        };

        if entry_type.is_dir() {
            if relative_path.is_some() {
                continue;
            }
            return Err(MoveError::UnsafePath(archive_path));
        }
        if !entry_type.is_file() {
            return Err(MoveError::Io(format!(
                "Bundle contains an unsupported entry: {archive_path}"
            )));
        }

        let staged_path = verification.path.join(format!("entry-{entry_index}"));
        entry_index += 1;
        let mut staged_file = File::create(&staged_path).map_err(io_error)?;
        io::copy(&mut entry, &mut staged_file).map_err(io_error)?;
        staged_file.sync_all().map_err(io_error)?;
        staged_files.push(StagedFile {
            path: relative_path,
            archive_path,
            staged_path,
        });
    }

    let manifest_bytes = manifest_bytes
        .ok_or_else(|| MoveError::Io("Bundle does not contain manifest.json.".into()))?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes).map_err(io_error)?;
    if manifest.account_id != expected_account {
        return Err(MoveError::WrongAccount {
            bundle: manifest.account_id,
            expected: expected_account.to_owned(),
        });
    }
    let attachment_backend = manifest
        .attachment_summaries
        .get(expected_account)
        .map(|summary| summary.backend.clone())
        .unwrap_or_else(|| "local".into());
    if !matches!(attachment_backend.as_str(), "local" | "s3") {
        return Err(MoveError::Io(
            "Manifest contains an unsupported attachment backend.".into(),
        ));
    }

    let mut expected_files = BTreeMap::new();
    for file in &manifest.files {
        validate_relative_path(&file.path)?;
        if expected_files.insert(file.path.as_str(), file).is_some() {
            return Err(MoveError::Io(format!(
                "Manifest contains a duplicate path: {}",
                file.path
            )));
        }
    }

    let mut seen = BTreeSet::new();
    let mut verified_files = Vec::with_capacity(manifest.files.len());
    for staged_file in &staged_files {
        let (actual_bytes, actual_hash) = hash_file(&staged_file.staged_path)?;
        let Some(path) = staged_file.path.as_deref() else {
            return Err(MoveError::HashMismatch {
                path: staged_file.archive_path.clone(),
                expected: "absent".into(),
                actual: actual_hash,
            });
        };
        let Some(expected) = expected_files.get(path) else {
            return Err(MoveError::HashMismatch {
                path: path.to_owned(),
                expected: "absent".into(),
                actual: actual_hash,
            });
        };
        if !seen.insert(path.to_owned()) {
            return Err(MoveError::Io(format!(
                "Bundle contains a duplicate file: {path}"
            )));
        }
        if actual_hash != expected.sha256 {
            return Err(MoveError::HashMismatch {
                path: path.to_owned(),
                expected: expected.sha256.clone(),
                actual: actual_hash,
            });
        }
        if actual_bytes != expected.bytes {
            return Err(MoveError::Io(format!(
                "Manifest length mismatch for {path}: expected {}, found {actual_bytes}.",
                expected.bytes
            )));
        }
        verified_files.push((path.to_owned(), staged_file.staged_path.clone()));
    }

    for file in &manifest.files {
        if !seen.contains(&file.path) {
            return Err(MoveError::MissingFile(file.path.clone()));
        }
    }

    let database_file = verified_files
        .iter()
        .find(|(path, _)| path == "eggui.sqlite3")
        .map(|(_, path)| path)
        .ok_or_else(|| MoveError::MissingFile("eggui.sqlite3".into()))?;
    let database = Connection::open_with_flags(
        database_file,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(io_error)?;
    let content_schema_version: i64 = database
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(io_error)?;
    drop(database);
    if content_schema_version != manifest.content_schema_version {
        return Err(MoveError::Io(format!(
            "Manifest content schema version {} does not match database version {content_schema_version}.",
            manifest.content_schema_version
        )));
    }
    if content_schema_version > eggui_store::SCHEMA_VERSION {
        return Err(MoveError::ContentSchemaTooNew {
            found: content_schema_version,
        });
    }

    // H020: an S3 account's bytes live in the bucket. Verify every recorded
    // hash and length before any account file is written to the target.
    if let Some(summary) = manifest.attachment_summaries.get(expected_account)
        && summary.backend == "s3"
    {
        verify_import_attachment_objects(expected_account, summary, attachment_verification)
            .await?;
    }

    let account_paths = crate::accounts::paths::AccountPaths::new(data_dir, expected_account)
        .map_err(|error| MoveError::Io(error.to_string()))?;
    install_verified_files(&verified_files, account_paths.root())?;

    Ok(ImportReport {
        account_id: expected_account.to_owned(),
        files: verified_files.len(),
        content_schema_version,
        attachment_backend,
    })
}

/// H020: verify an S3 account's recorded objects against its bucket.
///
/// An old S3 bundle without hashes is refused with a named error, a missing
/// or mismatched object is refused before the target is written, and a
/// caller with no bucket context fails closed.
async fn verify_import_attachment_objects(
    account_id: &str,
    summary: &AttachmentSummary,
    verification: ImportAttachmentVerification,
) -> Result<(), MoveError> {
    let found = i64::try_from(summary.objects.len()).unwrap_or(i64::MAX);
    if found != summary.object_count {
        return Err(MoveError::AttachmentHashesMissing {
            account_id: account_id.to_owned(),
            expected: summary.object_count,
            found,
        });
    }
    if summary.objects.is_empty() {
        return Ok(());
    }
    let store = match verification {
        ImportAttachmentVerification::Configured => match crate::blob_service::s3_store() {
            Ok(Some(store)) => store,
            Ok(None) => {
                return Err(MoveError::AttachmentBackendUnavailable {
                    account_id: account_id.to_owned(),
                    reason: "EGGUI_S3_BUCKET is not configured".into(),
                });
            }
            Err(error) => {
                return Err(MoveError::AttachmentBackendUnavailable {
                    account_id: account_id.to_owned(),
                    reason: error,
                });
            }
        },
        ImportAttachmentVerification::Store(store) => store,
        ImportAttachmentVerification::Unavailable => {
            return Err(MoveError::AttachmentBackendUnavailable {
                account_id: account_id.to_owned(),
                reason: "no bucket store was supplied for import verification".into(),
            });
        }
    };
    for object in &summary.objects {
        let key = crate::blob::object_key(account_id, &object.sha256);
        match store.get_verified(&key).await {
            Ok(bytes) => {
                if bytes.len() as u64 != object.bytes {
                    return Err(MoveError::AttachmentObjectMismatch {
                        account_id: account_id.to_owned(),
                        sha256: object.sha256.clone(),
                    });
                }
            }
            Err(crate::blob::BlobError::NotFound(_)) => {
                return Err(MoveError::AttachmentObjectMissing {
                    account_id: account_id.to_owned(),
                    sha256: object.sha256.clone(),
                });
            }
            Err(crate::blob::BlobError::HashMismatch { .. }) => {
                return Err(MoveError::AttachmentObjectMismatch {
                    account_id: account_id.to_owned(),
                    sha256: object.sha256.clone(),
                });
            }
            Err(error) => {
                return Err(MoveError::AttachmentBackendUnavailable {
                    account_id: account_id.to_owned(),
                    reason: format!("{}: {error}", object.sha256),
                });
            }
        }
    }
    Ok(())
}

/// Place an account on a node and bump its generation.
///
/// The write is refused when the generation the caller observed is stale, so
/// no sequence of retries can place an account on two nodes.
pub async fn place_account(
    control: &ControlStore,
    account_id: &str,
    node_id: &str,
    expected_generation: Option<i64>,
) -> Result<AccountPlacement, ControlError> {
    control
        .place_account(
            account_id,
            node_id,
            expected_generation,
            eggui_control::now_ms(),
        )
        .await
}

struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    fn in_system_temp(prefix: &str) -> Result<Self, MoveError> {
        Self::under(&std::env::temp_dir(), prefix)
    }

    fn under(parent: &Path, prefix: &str) -> Result<Self, MoveError> {
        for _ in 0..8 {
            let path = parent.join(format!("{prefix}-{}", Uuid::new_v4()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    if let Err(error) = set_private_dir(&path) {
                        let _ = fs::remove_dir_all(&path);
                        return Err(io_error(error));
                    }
                    return Ok(Self { path });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(io_error(error)),
            }
        }
        Err(MoveError::Io(
            "Could not allocate a private staging directory.".into(),
        ))
    }
}

fn set_private_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct StagedFile {
    /// Present for a regular file under account/; absent for any other path.
    path: Option<String>,
    archive_path: String,
    staged_path: PathBuf,
}

fn io_error(error: impl std::fmt::Display) -> MoveError {
    MoveError::Io(error.to_string())
}

fn copy_account_files(
    source: &Path,
    destination: &Path,
    omit_attachments: bool,
) -> Result<(), MoveError> {
    copy_directory_contents(source, destination, Path::new(""), omit_attachments)
}

fn copy_directory_contents(
    source_root: &Path,
    destination_root: &Path,
    relative_directory: &Path,
    omit_attachments: bool,
) -> Result<(), MoveError> {
    let source_directory = source_root.join(relative_directory);
    for entry in fs::read_dir(&source_directory).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        let relative = relative_directory.join(entry.file_name());
        if omit_attachments
            && relative_directory.as_os_str().is_empty()
            && relative == Path::new("attachments")
        {
            continue;
        }
        let relative_string = path_to_slash(&relative)?;
        let file_type = entry.file_type().map_err(io_error)?;
        if file_type.is_symlink() {
            return Err(MoveError::UnsafePath(relative_string));
        }
        if relative == Path::new("eggui.sqlite3") {
            if !file_type.is_file() {
                return Err(MoveError::Io(
                    "The account database is not a regular file.".into(),
                ));
            }
            continue;
        }
        // The write-ahead log and its shared-memory index belong to the
        // live database, not to the snapshot. The export writes a
        // consistent snapshot of the database, and a sidecar carried
        // beside it would be recovered over that snapshot on the next
        // open and would revert the pages the snapshot holds.
        if crate::local_ops::is_sqlite_sidecar(&relative_string) {
            continue;
        }
        if file_type.is_dir() {
            let destination_directory = destination_root.join(&relative);
            fs::create_dir_all(&destination_directory).map_err(io_error)?;
            copy_directory_contents(source_root, destination_root, &relative, omit_attachments)?;
        } else if file_type.is_file() {
            let destination_file = destination_root.join(&relative);
            if let Some(parent) = destination_file.parent() {
                fs::create_dir_all(parent).map_err(io_error)?;
            }
            fs::copy(entry.path(), destination_file).map_err(io_error)?;
        } else {
            return Err(MoveError::Io(format!(
                "Account contains an unsupported filesystem entry: {relative_string}"
            )));
        }
    }
    Ok(())
}

fn collect_files(root: &Path, directory: &Path, files: &mut Vec<String>) -> Result<(), MoveError> {
    for entry in fs::read_dir(directory).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        let file_type = entry.file_type().map_err(io_error)?;
        let relative = entry
            .path()
            .strip_prefix(root)
            .map_err(io_error)?
            .to_path_buf();
        let relative_string = path_to_slash(&relative)?;
        if file_type.is_symlink() {
            return Err(MoveError::UnsafePath(relative_string));
        }
        if file_type.is_dir() {
            collect_files(root, &entry.path(), files)?;
        } else if file_type.is_file() {
            // A bundle never carries a SQLite sidecar. The sidecars belong
            // to a live database, and a write-ahead log that was copied
            // beside a newer snapshot is recovered over that snapshot on
            // the next open, which reverts the pages it holds.
            if !crate::local_ops::is_sqlite_sidecar(&relative_string) {
                files.push(relative_string);
            }
        } else {
            return Err(MoveError::Io(format!(
                "Staging directory contains an unsupported entry: {relative_string}"
            )));
        }
    }
    Ok(())
}

fn path_to_slash(path: &Path) -> Result<String, MoveError> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                let part = part
                    .to_str()
                    .ok_or_else(|| MoveError::Io("Account path is not valid UTF-8.".into()))?;
                if part.is_empty() || part.contains('\\') {
                    return Err(MoveError::UnsafePath(part.to_owned()));
                }
                parts.push(part);
            }
            _ => return Err(MoveError::UnsafePath(path.display().to_string())),
        }
    }
    Ok(parts.join("/"))
}

fn path_from_slash(path: &str) -> PathBuf {
    path.split('/').collect()
}

fn validate_relative_path(path: &str) -> Result<(), MoveError> {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') {
        return Err(MoveError::UnsafePath(path.to_owned()));
    }
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(MoveError::UnsafePath(path.to_owned()));
    }
    let candidate = Path::new(path);
    if candidate.is_absolute()
        || candidate
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(MoveError::UnsafePath(path.to_owned()));
    }
    let account_root = Path::new("account-root");
    if !account_root.join(candidate).starts_with(account_root) {
        return Err(MoveError::UnsafePath(path.to_owned()));
    }
    Ok(())
}

fn hash_file(path: &Path) -> Result<(u64, String), MoveError> {
    let mut file = File::open(path).map_err(io_error)?;
    let mut hasher = Sha256::new();
    let mut byte_count = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(io_error)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
        byte_count = byte_count.saturating_add(count as u64);
    }
    Ok((byte_count, format!("{:x}", hasher.finalize())))
}

fn regular_file_header(size: u64) -> Header {
    let mut header = Header::new_gnu();
    header.set_entry_type(EntryType::Regular);
    header.set_size(size);
    header.set_mode(0o600);
    header.set_uid(0);
    header.set_gid(0);
    header.set_mtime(0);
    header.set_cksum();
    header
}

fn append_bytes<W: Write>(
    archive: &mut Builder<W>,
    path: &str,
    bytes: &[u8],
) -> Result<(), MoveError> {
    let mut header = regular_file_header(bytes.len() as u64);
    archive
        .append_data(&mut header, path, Cursor::new(bytes))
        .map_err(io_error)
}

fn install_verified_files(files: &[(String, PathBuf)], target: &Path) -> Result<(), MoveError> {
    let accounts_directory = target
        .parent()
        .ok_or_else(|| MoveError::Io("Account root has no parent directory.".into()))?;
    fs::create_dir_all(accounts_directory).map_err(io_error)?;
    let staging = ScratchDir::under(accounts_directory, ".account-import-staging")?;

    for (relative, source) in files {
        // Every path was checked before any staging or target account writes.
        let destination = staging.path.join(path_from_slash(relative));
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(io_error)?;
        }
        fs::copy(source, destination).map_err(io_error)?;
    }

    let existing = match fs::symlink_metadata(target) {
        Ok(_) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(io_error(error)),
    };
    if !existing {
        fs::rename(&staging.path, target).map_err(io_error)?;
        return Ok(());
    }

    let backup = accounts_directory.join(format!(".account-import-backup-{}", Uuid::new_v4()));
    fs::rename(target, &backup).map_err(io_error)?;
    if let Err(error) = fs::rename(&staging.path, target) {
        let restore = fs::rename(&backup, target);
        return match restore {
            Ok(()) => Err(io_error(error)),
            Err(restore_error) => Err(MoveError::Io(format!(
                "Could not install account tree ({error}) or restore its previous tree ({restore_error})."
            ))),
        };
    }
    remove_path(&backup).map_err(io_error)?;
    Ok(())
}

fn remove_path(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeMap;

    async fn control_store(directory: &tempfile::TempDir) -> ControlStore {
        ControlStore::open(directory.path().join("control.sqlite3"))
            .await
            .unwrap()
    }

    fn make_account(data_dir: &Path, account_id: &str) -> PathBuf {
        let root = data_dir.join("accounts").join(account_id);
        fs::create_dir_all(root.join("attachments/nested")).unwrap();
        let database = Connection::open(root.join("eggui.sqlite3")).unwrap();
        database
            .execute_batch(
                "CREATE TABLE sample(value TEXT); INSERT INTO sample VALUES ('snapshot');",
            )
            .unwrap();
        database
            .pragma_update(None, "user_version", eggui_store::SCHEMA_VERSION)
            .unwrap();
        drop(database);
        fs::write(root.join("providers.toml"), b"provider = 'fixture'\n").unwrap();
        fs::write(root.join("attachments/nested/file.bin"), [0, 1, 2, 255]).unwrap();
        root
    }

    fn read_bundle(path: &Path) -> (Manifest, BTreeMap<String, Vec<u8>>) {
        let decoder = GzDecoder::new(File::open(path).unwrap());
        let mut archive = Archive::new(decoder);
        let mut manifest = None;
        let mut files = BTreeMap::new();
        for entry in archive.entries().unwrap() {
            let mut entry = entry.unwrap();
            let path = entry.path().unwrap().to_str().unwrap().to_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            if path == MANIFEST_NAME {
                manifest = Some(serde_json::from_slice(&bytes).unwrap());
            } else if let Some(relative) = path.strip_prefix("account/") {
                files.insert(relative.to_owned(), bytes);
            }
        }
        (manifest.expect("manifest entry"), files)
    }

    fn write_bundle(path: &Path, manifest: &Manifest, files: &BTreeMap<String, Vec<u8>>) {
        let encoder = GzEncoder::new(File::create(path).unwrap(), Compression::default());
        let mut archive = Builder::new(encoder);
        let manifest = serde_json::to_vec(manifest).unwrap();
        append_bytes(&mut archive, MANIFEST_NAME, &manifest).unwrap();
        for (relative, bytes) in files {
            append_bytes(&mut archive, &format!("account/{relative}"), bytes).unwrap();
        }
        archive.finish().unwrap();
        archive.into_inner().unwrap().finish().unwrap();
    }

    fn write_bundle_without_manifest_objects(
        path: &Path,
        manifest: &Manifest,
        files: &BTreeMap<String, Vec<u8>>,
    ) {
        let mut value = serde_json::to_value(manifest).unwrap();
        if let Some(summaries) = value
            .get_mut("attachment_summaries")
            .and_then(serde_json::Value::as_object_mut)
        {
            for summary in summaries.values_mut() {
                if let Some(object) = summary.as_object_mut() {
                    object.remove("objects");
                }
            }
        }
        let manifest_bytes = serde_json::to_vec(&value).unwrap();
        let encoder = GzEncoder::new(File::create(path).unwrap(), Compression::default());
        let mut archive = Builder::new(encoder);
        append_bytes(&mut archive, MANIFEST_NAME, &manifest_bytes).unwrap();
        for (relative, bytes) in files {
            append_bytes(&mut archive, &format!("account/{relative}"), bytes).unwrap();
        }
        archive.finish().unwrap();
        archive.into_inner().unwrap().finish().unwrap();
    }

    fn read_tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
        fn walk(root: &Path, directory: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
            for entry in fs::read_dir(directory).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    walk(root, &path, files);
                } else {
                    let relative = path
                        .strip_prefix(root)
                        .unwrap()
                        .components()
                        .map(|part| part.as_os_str().to_str().unwrap())
                        .collect::<Vec<_>>()
                        .join("/");
                    files.insert(relative, fs::read(path).unwrap());
                }
            }
        }
        let mut files = BTreeMap::new();
        walk(root, root, &mut files);
        files
    }

    #[tokio::test]
    async fn export_bundle_manifest_hashes_every_file_and_report_matches() {
        let control_directory = tempfile::tempdir().unwrap();
        let control = control_store(&control_directory).await;
        let source_data = tempfile::tempdir().unwrap();
        let account_root = make_account(source_data.path(), "acct-a");
        let bundle = control_directory.path().join("account.tar.gz");

        let report = export_account(&control, source_data.path(), "acct-a", &bundle)
            .await
            .unwrap();
        let (manifest, files) = read_bundle(&bundle);
        assert_eq!(report.account_id, "acct-a");
        assert_eq!(report.generation, 0);
        assert_eq!(manifest.generation, 0);
        assert_eq!(manifest.content_schema_version, eggui_store::SCHEMA_VERSION);
        assert_eq!(report.files, manifest.files.len());
        assert_eq!(files.len(), manifest.files.len());
        assert_eq!(
            report.bytes,
            manifest.files.iter().map(|file| file.bytes).sum::<u64>()
        );
        for file in &manifest.files {
            let bytes = files.get(&file.path).expect("manifest file is in tar");
            assert_eq!(bytes.len() as u64, file.bytes);
            assert_eq!(format!("{:x}", Sha256::digest(bytes)), file.sha256);
        }
        assert_eq!(
            report.bundle_sha256,
            hash_file(&bundle).unwrap().1,
            "report hashes the finished gzip tar"
        );
        assert!(
            manifest
                .files
                .iter()
                .any(|file| file.path == "eggui.sqlite3")
        );
        assert!(
            manifest
                .files
                .iter()
                .any(|file| file.path == "providers.toml")
        );
        assert!(
            manifest
                .files
                .iter()
                .any(|file| file.path == "attachments/nested/file.bin")
        );
        assert_eq!(read_tree(&account_root).len(), 3);
    }

    #[tokio::test]
    async fn s3_account_move_omits_attachment_files_and_reports_bucket_backend() {
        let control_directory = tempfile::tempdir().unwrap();
        let control = control_store(&control_directory).await;
        control
            .set_server_setting(&crate::blob_ops::backend_setting_key("acct-s3-move"), "s3")
            .await
            .unwrap();
        let source_data = tempfile::tempdir().unwrap();
        make_account(source_data.path(), "acct-s3-move");
        let bundle = control_directory.path().join("s3-account.tar.gz");

        let report = export_account(&control, source_data.path(), "acct-s3-move", &bundle)
            .await
            .unwrap();
        let (manifest, files) = read_bundle(&bundle);
        let summary = manifest
            .attachment_summaries
            .get("acct-s3-move")
            .expect("move manifest records the backend");
        assert_eq!(summary.backend, "s3");
        assert!(!files.keys().any(|path| path.starts_with("attachments/")));
        assert_eq!(report.files, manifest.files.len());

        let target_data = tempfile::tempdir().unwrap();
        let imported = import_account(
            &bundle,
            target_data.path(),
            "acct-s3-move",
            ImportAttachmentVerification::Unavailable,
        )
        .await
        .unwrap();
        assert_eq!(imported.attachment_backend, "s3");
        assert!(
            !target_data
                .path()
                .join("accounts/acct-s3-move/attachments")
                .exists()
        );
    }

    #[tokio::test]
    async fn export_without_account_directory_returns_no_such_account() {
        let control_directory = tempfile::tempdir().unwrap();
        let control = control_store(&control_directory).await;
        let data_directory = tempfile::tempdir().unwrap();
        let result = export_account(
            &control,
            data_directory.path(),
            "missing",
            &control_directory.path().join("missing.tar.gz"),
        )
        .await;
        assert!(matches!(result, Err(MoveError::NoSuchAccount(id)) if id == "missing"));
    }

    #[tokio::test]
    async fn good_import_reproduces_every_verified_bundle_file() {
        let control_directory = tempfile::tempdir().unwrap();
        let control = control_store(&control_directory).await;
        let source_data = tempfile::tempdir().unwrap();
        make_account(source_data.path(), "acct-good");
        let bundle = control_directory.path().join("good.tar.gz");
        export_account(&control, source_data.path(), "acct-good", &bundle)
            .await
            .unwrap();
        let (manifest, expected_files) = read_bundle(&bundle);

        let target_data = tempfile::tempdir().unwrap();
        let report = import_account(
            &bundle,
            target_data.path(),
            "acct-good",
            ImportAttachmentVerification::Unavailable,
        )
        .await
        .unwrap();
        let target_root = target_data.path().join("accounts/acct-good");
        assert_eq!(read_tree(&target_root), expected_files);
        assert_eq!(report.account_id, "acct-good");
        assert_eq!(report.files, manifest.files.len());
        assert_eq!(report.content_schema_version, eggui_store::SCHEMA_VERSION);
    }

    /// A WAL-mode account must restore with every row it held.
    ///
    /// The account directory of a live account carries the database
    /// sidecars: the write-ahead log and its shared-memory index. Those
    /// sidecars belong to the live database, not to the snapshot the
    /// export writes. A bundle that carried them would restore a
    /// database whose pages the stale log overwrites, so the restore
    /// would silently lose the rows the snapshot holds.
    ///
    /// The fixture keeps the writer open, so the rows live in the
    /// write-ahead log and the snapshot is taken through it.
    #[tokio::test]
    async fn export_omits_the_database_sidecars_so_a_restore_keeps_every_row() {
        let control_directory = tempfile::tempdir().unwrap();
        let control = control_store(&control_directory).await;
        let source_data = tempfile::tempdir().unwrap();
        let account_root = make_account(source_data.path(), "acct-wal");

        // A live account holds a write-ahead log beside its database.
        let live = Connection::open(account_root.join("eggui.sqlite3")).unwrap();
        live.pragma_update(None, "journal_mode", "WAL").unwrap();
        live.execute_batch("CREATE TABLE rows(value TEXT);")
            .unwrap();
        live.execute_batch("INSERT INTO rows VALUES ('one');")
            .unwrap();
        live.execute_batch("INSERT INTO rows VALUES ('two');")
            .unwrap();
        assert!(
            account_root.join("eggui.sqlite3-wal").exists(),
            "the fixture holds a write-ahead log"
        );
        let expected_rows: i64 = live
            .query_row("SELECT COUNT(*) FROM rows", [], |row| row.get(0))
            .unwrap();
        assert_eq!(expected_rows, 2);

        // The export copies the tree, so the sidecars are in reach of the
        // copy, and then snapshots the database through the live log.
        let bundle = control_directory.path().join("wal-account.tar.gz");
        export_account(&control, source_data.path(), "acct-wal", &bundle)
            .await
            .unwrap();
        let (manifest, files) = read_bundle(&bundle);
        assert!(
            !files
                .keys()
                .any(|path| path.ends_with("-wal") || path.ends_with("-shm")),
            "a bundle carries no database sidecar: {:?}",
            files.keys().collect::<Vec<_>>()
        );
        assert!(
            !manifest
                .files
                .iter()
                .any(|file| file.path.ends_with("-wal") || file.path.ends_with("-shm")),
            "the manifest names no database sidecar"
        );

        // The restore holds every row the snapshot held.
        let target_data = tempfile::tempdir().unwrap();
        import_account(
            &bundle,
            target_data.path(),
            "acct-wal",
            ImportAttachmentVerification::Unavailable,
        )
        .await
        .unwrap();
        let restored =
            Connection::open(target_data.path().join("accounts/acct-wal/eggui.sqlite3")).unwrap();
        let restored_rows: i64 = restored
            .query_row("SELECT COUNT(*) FROM rows", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            restored_rows, expected_rows,
            "the restore holds every row the snapshot held"
        );
    }

    #[tokio::test]
    async fn tampered_import_fails_hash_check_without_touching_target() {
        let control_directory = tempfile::tempdir().unwrap();
        let control = control_store(&control_directory).await;
        let source_data = tempfile::tempdir().unwrap();
        make_account(source_data.path(), "acct-tamper");
        let bundle = control_directory.path().join("good.tar.gz");
        export_account(&control, source_data.path(), "acct-tamper", &bundle)
            .await
            .unwrap();
        let (manifest, mut files) = read_bundle(&bundle);
        files.get_mut("providers.toml").unwrap().push(b'!');
        let tampered_bundle = control_directory.path().join("tampered.tar.gz");
        write_bundle(&tampered_bundle, &manifest, &files);

        let target_data = tempfile::tempdir().unwrap();
        let target_root = target_data.path().join("accounts/acct-tamper");
        fs::create_dir_all(&target_root).unwrap();
        fs::write(target_root.join("keep.txt"), b"existing target").unwrap();
        let before = read_tree(&target_root);
        let result = import_account(
            &tampered_bundle,
            target_data.path(),
            "acct-tamper",
            ImportAttachmentVerification::Unavailable,
        )
        .await;
        assert!(matches!(
            result,
            Err(MoveError::HashMismatch { ref path, .. }) if path == "providers.toml"
        ));
        assert_eq!(read_tree(&target_root), before);
    }

    #[tokio::test]
    async fn import_refuses_bundle_for_another_account() {
        let control_directory = tempfile::tempdir().unwrap();
        let control = control_store(&control_directory).await;
        let source_data = tempfile::tempdir().unwrap();
        make_account(source_data.path(), "acct-source");
        let bundle = control_directory.path().join("source.tar.gz");
        export_account(&control, source_data.path(), "acct-source", &bundle)
            .await
            .unwrap();
        let target_data = tempfile::tempdir().unwrap();

        let result = import_account(
            &bundle,
            target_data.path(),
            "acct-different",
            ImportAttachmentVerification::Unavailable,
        )
        .await;
        assert!(matches!(
            result,
            Err(MoveError::WrongAccount { bundle, expected })
                if bundle == "acct-source" && expected == "acct-different"
        ));
        assert!(!target_data.path().join("accounts/acct-different").exists());
    }

    #[tokio::test]
    async fn import_refuses_manifest_paths_that_escape_account_root() {
        let control_directory = tempfile::tempdir().unwrap();
        let control = control_store(&control_directory).await;
        let source_data = tempfile::tempdir().unwrap();
        make_account(source_data.path(), "acct-path");
        let original_bundle = control_directory.path().join("original.tar.gz");
        export_account(&control, source_data.path(), "acct-path", &original_bundle)
            .await
            .unwrap();
        let (mut manifest, files) = read_bundle(&original_bundle);
        manifest.files[0].path = "../escaped.txt".into();
        let malicious_bundle = control_directory.path().join("malicious.tar.gz");
        write_bundle(&malicious_bundle, &manifest, &files);
        let target_data = tempfile::tempdir().unwrap();

        let result = import_account(
            &malicious_bundle,
            target_data.path(),
            "acct-path",
            ImportAttachmentVerification::Unavailable,
        )
        .await;
        assert!(matches!(result, Err(MoveError::UnsafePath(path)) if path == "../escaped.txt"));
        assert!(!target_data.path().join("accounts/acct-path").exists());
    }

    #[tokio::test]
    async fn place_account_bumps_generation_and_refuses_stale_observation() {
        let control_directory = tempfile::tempdir().unwrap();
        let control = control_store(&control_directory).await;
        let now = eggui_control::now_ms();
        control
            .insert_account(&eggui_control::Account {
                id: "acct-place".into(),
                username: "acct-place".into(),
                display_name: "Account".into(),
                password_hash: "test-hash".into(),
                role: "admin".into(),
                role_id: "admin".into(),
                state: "active".into(),
                data_root: String::new(),
                disabled_at_ms: None,
                must_change_password: true,
                created_at_ms: now,
                updated_at_ms: now,
                last_login_at_ms: None,
            })
            .await
            .unwrap();
        for node_id in ["node-one", "node-two", "node-three"] {
            control
                .register_node(&eggui_control::Node {
                    node_id: node_id.to_owned(),
                    endpoint: format!("http://127.0.0.1/{node_id}"),
                    node_role: "content".into(),
                    generation: 1,
                    capacity_runtimes: 32,
                    capacity_streams: 16,
                    open_runtimes: 0,
                    active_streams: 0,
                    state: "ready".into(),
                    heartbeat_at_ms: 0,
                    release: "test".into(),
                })
                .await
                .unwrap();
        }
        let initial = place_account(&control, "acct-place", "node-one", None)
            .await
            .unwrap();
        assert_eq!(initial.generation, 1);
        assert_eq!(initial.node_id, "node-one");
        let moved = place_account(&control, "acct-place", "node-two", Some(initial.generation))
            .await
            .unwrap();
        assert_eq!(moved.generation, initial.generation + 1);
        assert_eq!(moved.node_id, "node-two");

        let error = place_account(
            &control,
            "acct-place",
            "node-three",
            Some(initial.generation),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("placement_generation_stale"));
        let current = control.placement_for("acct-place").await.unwrap().unwrap();
        assert_eq!(current, moved);
    }

    async fn s3_fixture(
        account_id: &str,
        bytes: &[u8],
    ) -> (
        tempfile::TempDir,
        ControlStore,
        String,
        tempfile::TempDir,
        PathBuf,
    ) {
        let control_directory = tempfile::tempdir().unwrap();
        let control = control_store(&control_directory).await;
        control
            .set_server_setting(&crate::blob_ops::backend_setting_key(account_id), "s3")
            .await
            .unwrap();
        let hash = crate::blob::sha256_hex(bytes);
        control
            .record_attachment_object(&eggui_control::AttachmentObject {
                account_id: account_id.to_owned(),
                sha256: hash.clone(),
                bytes: bytes.len() as i64,
                backend: "s3".to_owned(),
                created_at_ms: eggui_control::now_ms(),
            })
            .await
            .unwrap();
        let source_data = tempfile::tempdir().unwrap();
        make_account(source_data.path(), account_id);
        let bundle = control_directory.path().join("s3-fixture.tar.gz");
        export_account(&control, source_data.path(), account_id, &bundle)
            .await
            .unwrap();
        (control_directory, control, hash, source_data, bundle)
    }

    #[tokio::test]
    async fn attachment_s3_bundle_carries_hashes_and_no_bytes_and_import_verifies_bucket() {
        let account_id = "acct-s3-import-ok";
        let bytes = b"s3 bundle verified bytes";
        let (_control_directory, _control, hash, _source_data, bundle) =
            s3_fixture(account_id, bytes).await;
        let (manifest, files) = read_bundle(&bundle);
        let summary = manifest
            .attachment_summaries
            .get(account_id)
            .expect("S3 summary is present");
        assert_eq!(summary.backend, "s3");
        assert_eq!(summary.object_count, 1);
        assert_eq!(
            summary.objects,
            vec![ManifestAttachmentObject {
                sha256: hash.clone(),
                bytes: bytes.len() as u64,
            }]
        );
        assert!(
            !files.keys().any(|path| path.starts_with("attachments/")),
            "the S3 bundle must not carry attachment bytes"
        );

        let bucket_directory = tempfile::tempdir().unwrap();
        let bucket = crate::blob::local::LocalBlobStore::new(bucket_directory.path());
        use crate::blob::BlobStore;
        bucket
            .put(&crate::blob::object_key(account_id, &hash), bytes, &hash)
            .await
            .unwrap();
        let target_data = tempfile::tempdir().unwrap();
        let imported = import_account(
            &bundle,
            target_data.path(),
            account_id,
            ImportAttachmentVerification::Store(std::sync::Arc::new(bucket)),
        )
        .await
        .unwrap();
        assert_eq!(imported.attachment_backend, "s3");
        assert!(
            !target_data
                .path()
                .join("accounts")
                .join(account_id)
                .join("attachments")
                .exists()
        );
    }

    #[tokio::test]
    async fn attachment_s3_import_refuses_missing_bucket_object() {
        let account_id = "acct-s3-import-missing";
        let bytes = b"bucket attachment that is not present";
        let (_control_directory, _control, hash, _source_data, bundle) =
            s3_fixture(account_id, bytes).await;
        let target_data = tempfile::tempdir().unwrap();
        let bucket_directory = tempfile::tempdir().unwrap();
        let bucket = crate::blob::local::LocalBlobStore::new(bucket_directory.path());

        let result = import_account(
            &bundle,
            target_data.path(),
            account_id,
            ImportAttachmentVerification::Store(std::sync::Arc::new(bucket)),
        )
        .await;
        assert_eq!(
            result,
            Err(MoveError::AttachmentObjectMissing {
                account_id: account_id.to_owned(),
                sha256: hash,
            }),
            "S3 import must refuse a missing bucket object before writing"
        );
        assert!(
            !target_data
                .path()
                .join("accounts")
                .join(account_id)
                .exists()
        );
    }

    #[tokio::test]
    async fn attachment_s3_import_refuses_tampered_bucket_object_before_writing() {
        let account_id = "acct-s3-import-tampered";
        let bytes = b"bucket object expected by the bundle";
        let (_control_directory, _control, hash, _source_data, bundle) =
            s3_fixture(account_id, bytes).await;
        let bucket_directory = tempfile::tempdir().unwrap();
        let key = crate::blob::object_key(account_id, &hash);
        let object_path = bucket_directory.path().join(&key);
        fs::create_dir_all(object_path.parent().unwrap()).unwrap();
        fs::write(&object_path, b"tampered bucket bytes").unwrap();

        let target_data = tempfile::tempdir().unwrap();
        let target_root = target_data.path().join("accounts").join(account_id);
        fs::create_dir_all(&target_root).unwrap();
        fs::write(target_root.join("keep.txt"), b"existing target").unwrap();
        let before = read_tree(&target_root);
        let bucket = crate::blob::local::LocalBlobStore::new(bucket_directory.path());

        let result = import_account(
            &bundle,
            target_data.path(),
            account_id,
            ImportAttachmentVerification::Store(std::sync::Arc::new(bucket)),
        )
        .await;
        assert_eq!(
            result,
            Err(MoveError::AttachmentObjectMismatch {
                account_id: account_id.to_owned(),
                sha256: hash,
            })
        );
        assert_eq!(
            read_tree(&target_root),
            before,
            "a tampered bucket object must leave the target untouched"
        );
    }

    #[tokio::test]
    async fn attachment_s3_import_refuses_manifest_length_mismatch() {
        let account_id = "acct-s3-import-length";
        let bytes = b"bucket object with a mismatched manifest length";
        let (_control_directory, _control, hash, _source_data, bundle) =
            s3_fixture(account_id, bytes).await;
        let (mut manifest, files) = read_bundle(&bundle);
        let summary = manifest
            .attachment_summaries
            .get_mut(account_id)
            .expect("S3 summary is present");
        summary.objects[0].bytes += 1;
        let tampered_bundle = _control_directory.path().join("s3-length.tar.gz");
        write_bundle(&tampered_bundle, &manifest, &files);

        let bucket_directory = tempfile::tempdir().unwrap();
        let bucket = crate::blob::local::LocalBlobStore::new(bucket_directory.path());
        use crate::blob::BlobStore;
        bucket
            .put(&crate::blob::object_key(account_id, &hash), bytes, &hash)
            .await
            .unwrap();
        let target_data = tempfile::tempdir().unwrap();

        let result = import_account(
            &tampered_bundle,
            target_data.path(),
            account_id,
            ImportAttachmentVerification::Store(std::sync::Arc::new(bucket)),
        )
        .await;
        assert_eq!(
            result,
            Err(MoveError::AttachmentObjectMismatch {
                account_id: account_id.to_owned(),
                sha256: hash,
            })
        );
        assert!(
            !target_data
                .path()
                .join("accounts")
                .join(account_id)
                .exists()
        );
    }

    #[tokio::test]
    async fn attachment_s3_old_bundle_without_hashes_is_refused() {
        let account_id = "acct-s3-import-old";
        let bytes = b"old bundle bytes";
        let (control_directory, _control, _hash, _source_data, bundle) =
            s3_fixture(account_id, bytes).await;
        let (manifest, files) = read_bundle(&bundle);
        let old_bundle = control_directory.path().join("s3-old.tar.gz");
        write_bundle_without_manifest_objects(&old_bundle, &manifest, &files);
        let target_data = tempfile::tempdir().unwrap();

        let result = import_account(
            &old_bundle,
            target_data.path(),
            account_id,
            ImportAttachmentVerification::Unavailable,
        )
        .await;
        assert_eq!(
            result,
            Err(MoveError::AttachmentHashesMissing {
                account_id: account_id.to_owned(),
                expected: 1,
                found: 0,
            }),
            "an old S3 bundle without object hashes must be refused with the named error"
        );
        assert!(
            !target_data
                .path()
                .join("accounts")
                .join(account_id)
                .exists()
        );
    }
}
