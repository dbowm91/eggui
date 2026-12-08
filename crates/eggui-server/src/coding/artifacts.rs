//! Coding M004: validated artifacts, capture and preview grants.
//!
//! The Coding M003 `build_software` tool leaves deliverables in a workspace and
//! writes `.eggui/artifacts.json`. This module treats that manifest as
//! untrusted input: it validates the version, the path guard, the size caps,
//! the capture tuple and the kind/media agreement before anything reaches the
//! AttachmentStore or the Library. A validated deliverable becomes one
//! `coding_artifacts` row, one attachment, one generated Library asset, one
//! `coding_artifact` run event and one persisted `coding_artifact` message
//! part.
//!
//! The preview half lives here too: a [`PreviewRegistry`] holds in-memory,
//! one-hour grants bound to one artifact and its canonical parent directory.
//! The sandbox listener owns the HTTP surface; this module owns the path guard,
//! the 8 MiB cap, the extension allow-list and the exact CSP.
//!
//! Nothing in this module formats a host path or an artifact path into an
//! error, a warning, an event, a part, a log or an export. Validation messages
//! are ordinal-only and capture failures are static strings.

use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use eggui_core::GenerationEventKind;
use eggui_store::CodingArtifact;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{AppState, library};

// ---------------------------------------------------------------------------
// Bounds
// ---------------------------------------------------------------------------

/// At most this many deliverables are accepted from one manifest.
pub const MAX_DELIVERABLES: usize = 32;
/// Per-file cap, matching the attachment store's per-object limit.
pub const MAX_ARTIFACT_BYTES: u64 = 25 * 1024 * 1024;
/// Per-run cap across every captured deliverable.
pub const MAX_RUN_BYTES: u64 = 100 * 1024 * 1024;
/// The manifest itself is bounded before it is parsed.
pub const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
/// Workspace-relative path bound.
pub const MAX_ARTIFACT_PATH_CHARS: usize = 240;
/// Display title bound.
pub const MAX_ARTIFACT_TITLE_CHARS: usize = 120;
/// At most this many validation messages are surfaced on one run.
pub const MAX_MANIFEST_ERRORS: usize = 3;
/// A preview response is capped independently of the 25 MiB artifact cap.
pub const MAX_PREVIEW_BYTES: u64 = 8 * 1024 * 1024;
/// One-hour preview grant.
pub const PREVIEW_TTL_MS: i64 = 60 * 60 * 1000;
/// Bounded in-memory grant table.
pub const MAX_PREVIEW_GRANTS: usize = 128;
/// The manifest location inside the workspace root.
pub const MANIFEST_RELATIVE_PATH: &str = ".eggui/artifacts.json";
/// Fallback entry files, in order, when no manifest exists.
pub const FALLBACK_ENTRYPOINTS: [&str; 2] = ["index.html", "dist/index.html"];
/// Bytes inspected for HTML/image/PDF agreement.
const SNIFF_BYTES: usize = 512;

// ---------------------------------------------------------------------------
// Kinds
// ---------------------------------------------------------------------------

/// The five artifact kinds the schema accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactKind {
    Html,
    Image,
    Pdf,
    File,
    Archive,
}

impl ArtifactKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Image => "image",
            Self::Pdf => "pdf",
            Self::File => "file",
            Self::Archive => "archive",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "html" => Some(Self::Html),
            "image" => Some(Self::Image),
            "pdf" => Some(Self::Pdf),
            "file" => Some(Self::File),
            "archive" => Some(Self::Archive),
            _ => None,
        }
    }

    /// The Library display kind. There is no new Library kind: HTML is text,
    /// images and PDFs keep their kind, archives and generic files are other.
    pub fn library_kind(self) -> &'static str {
        match self {
            Self::Html => "text",
            Self::Image => "image",
            Self::Pdf => "pdf",
            Self::File | Self::Archive => "other",
        }
    }

    /// Only HTML can be served from the preview origin.
    pub fn previewable(self) -> bool {
        self == Self::Html
    }
}

/// One validated deliverable, still workspace-relative.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deliverable {
    pub relative_path: String,
    pub title: String,
    pub kind: ArtifactKind,
    pub entrypoint: bool,
}

/// The result of validating a workspace manifest. An empty `deliverables` with
/// non-empty `errors` means the manifest is present but invalid: capture
/// nothing and keep the files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManifestValidation {
    pub deliverables: Vec<Deliverable>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    /// The canonical workspace root when it could be resolved.
    pub root: Option<PathBuf>,
}

/// Why one deliverable could not be validated or read. Every message is
/// path-free by construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactError {
    InvalidPath,
    Missing,
    NotAFile,
    OutsideWorkspace,
    Empty,
    TooLarge,
    TooMany,
    DuplicatePath,
    KindMismatch,
    InvalidTitle,
    InvalidKind,
    NoFile,
    Unreadable,
    QuotaExceeded,
    QuotaUnavailable,
}

impl ArtifactError {
    /// A short, stable, path-free explanation. The ordinal is added by the
    /// caller.
    pub fn message(self) -> &'static str {
        match self {
            Self::InvalidPath => "has an invalid relative path",
            Self::Missing => "does not exist",
            Self::NotAFile => "is not a regular file",
            Self::OutsideWorkspace => "is outside the workspace",
            Self::Empty => "is empty",
            Self::TooLarge => "is larger than 25 MiB",
            Self::TooMany => "exceeds the 32-deliverable limit",
            Self::DuplicatePath => "repeats an earlier path",
            Self::KindMismatch => "declares a kind that does not match its content",
            Self::InvalidTitle => "has an invalid title",
            Self::InvalidKind => "declares an unknown kind",
            Self::NoFile => "has no file",
            Self::Unreadable => "could not be read",
            Self::QuotaExceeded => "was refused by the storage_bytes quota",
            Self::QuotaUnavailable => {
                "was refused because the storage_bytes quota could not be checked"
            }
        }
    }
}

/// A path that is safe to join under a workspace root. Used by the manifest and
/// by the preview file route.
pub fn validate_relative_path(value: &str) -> bool {
    if value.is_empty()
        || value.chars().count() > MAX_ARTIFACT_PATH_CHARS
        || value.starts_with('/')
        || value.ends_with('/')
        || value.contains('\\')
        || value.contains('\0')
        || value.chars().any(|character| character.is_control())
    {
        return false;
    }
    for component in value.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return false;
        }
        // A component that would be re-interpreted as a prefix (for example
        // `C:`) is refused rather than normalized.
        if Path::new(component).components().count() != 1
            || !matches!(
                Path::new(component).components().next(),
                Some(Component::Normal(_))
            )
        {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Manifest validation
// ---------------------------------------------------------------------------

fn push_error(errors: &mut Vec<String>, message: String) -> bool {
    if errors.len() >= MAX_MANIFEST_ERRORS {
        return true;
    }
    errors.push(message);
    errors.len() >= MAX_MANIFEST_ERRORS
}

fn title_from_file(path: &str) -> String {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .chars()
        .take(MAX_ARTIFACT_TITLE_CHARS)
        .collect()
}

fn valid_title(value: &str) -> Option<String> {
    let title = value.trim();
    if title.is_empty()
        || title.chars().count() > MAX_ARTIFACT_TITLE_CHARS
        || title.chars().any(char::is_control)
    {
        return None;
    }
    Some(title.to_owned())
}

/// Sniff only the leading bytes. HTML, raster images and PDF are the three
/// kinds that must agree with the declared kind.
fn sniff(path: &Path) -> Result<Sniffed, ArtifactError> {
    let file = fs::File::open(path).map_err(|_| ArtifactError::Unreadable)?;
    let mut head = Vec::with_capacity(SNIFF_BYTES);
    file.take(SNIFF_BYTES as u64)
        .read_to_end(&mut head)
        .map_err(|_| ArtifactError::Unreadable)?;
    Ok(sniff_bytes(&head))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sniffed {
    Html,
    Image,
    Pdf,
    Other,
}

fn sniff_bytes(data: &[u8]) -> Sniffed {
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    let start = data
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(data.len());
    let prefix = String::from_utf8_lossy(&data[start..data.len().min(start + SNIFF_BYTES)])
        .to_ascii_lowercase();
    if prefix.starts_with("<!doctype html")
        || prefix.starts_with("<html")
        || prefix.starts_with("<head")
        || prefix.starts_with("<body")
    {
        return Sniffed::Html;
    }
    if data.starts_with(b"\x89PNG\r\n\x1a\n")
        || data.starts_with(b"\xff\xd8\xff")
        || data.starts_with(b"GIF87a")
        || data.starts_with(b"GIF89a")
        || (data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP")
    {
        return Sniffed::Image;
    }
    if data.starts_with(b"%PDF-") {
        return Sniffed::Pdf;
    }
    Sniffed::Other
}

/// Check that `relative_path` resolves to a regular file strictly inside
/// `canonical_root`, then check the declared kind against the sniffed content.
/// The file length is returned so the run cap can be enforced without reading.
fn inspect_deliverable(
    canonical_root: &Path,
    relative_path: &str,
    kind: ArtifactKind,
) -> Result<u64, ArtifactError> {
    let path = canonical_root.join(relative_path);
    let metadata = fs::symlink_metadata(&path).map_err(|_| ArtifactError::NoFile)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(ArtifactError::NotAFile);
    }
    if metadata.len() == 0 {
        return Err(ArtifactError::Empty);
    }
    if metadata.len() > MAX_ARTIFACT_BYTES {
        return Err(ArtifactError::TooLarge);
    }
    // Canonicalize the file and require a strict descendant. This catches an
    // intermediate symlink that points out of the workspace as well as a final
    // symlink swapped in after the lstat above.
    let canonical = fs::canonicalize(&path).map_err(|_| ArtifactError::Missing)?;
    if canonical == canonical_root || !canonical.starts_with(canonical_root) {
        return Err(ArtifactError::OutsideWorkspace);
    }
    let sniffed = sniff(&path)?;
    let agrees = match kind {
        ArtifactKind::Html => sniffed == Sniffed::Html,
        ArtifactKind::Image => sniffed == Sniffed::Image,
        ArtifactKind::Pdf => sniffed == Sniffed::Pdf,
        ArtifactKind::File | ArtifactKind::Archive => true,
    };
    if !agrees {
        return Err(ArtifactError::KindMismatch);
    }
    Ok(metadata.len())
}

fn fallback_manifest(canonical_root: &Path) -> ManifestValidation {
    for candidate in FALLBACK_ENTRYPOINTS {
        let path = canonical_root.join(candidate);
        let present = match fs::symlink_metadata(&path) {
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => {
                return ManifestValidation {
                    errors: vec!["The workspace entry file could not be read.".into()],
                    root: Some(canonical_root.to_path_buf()),
                    ..ManifestValidation::default()
                };
            }
        };
        let Some(metadata) = present else {
            continue;
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return ManifestValidation {
                errors: vec!["The workspace entry file is not a regular file.".into()],
                root: Some(canonical_root.to_path_buf()),
                ..ManifestValidation::default()
            };
        }
        match inspect_deliverable(canonical_root, candidate, ArtifactKind::Html) {
            Ok(_) => {
                return ManifestValidation {
                    deliverables: vec![Deliverable {
                        relative_path: candidate.to_owned(),
                        title: title_from_file(candidate),
                        kind: ArtifactKind::Html,
                        entrypoint: true,
                    }],
                    root: Some(canonical_root.to_path_buf()),
                    ..ManifestValidation::default()
                };
            }
            Err(error) => {
                return ManifestValidation {
                    errors: vec![format!("The workspace entry file {}.", error.message())],
                    root: Some(canonical_root.to_path_buf()),
                    ..ManifestValidation::default()
                };
            }
        }
    }
    ManifestValidation {
        root: Some(canonical_root.to_path_buf()),
        ..ManifestValidation::default()
    }
}

/// Validate `.eggui/artifacts.json` against the workspace root.
///
/// A missing manifest falls back to `index.html`, then `dist/index.html`. A
/// present but invalid manifest returns up to three path-free errors and no
/// deliverables. A valid manifest returns its deliverables plus at most the
/// non-fatal entrypoint warning.
pub fn validate_manifest(root: &Path) -> ManifestValidation {
    let canonical_root = match fs::canonicalize(root) {
        Ok(root) if root.is_dir() => root,
        _ => {
            return ManifestValidation {
                errors: vec!["The workspace is unavailable.".into()],
                ..ManifestValidation::default()
            };
        }
    };
    let manifest = canonical_root.join(MANIFEST_RELATIVE_PATH);
    let metadata = match fs::symlink_metadata(&manifest) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return fallback_manifest(&canonical_root);
        }
        Err(_) => {
            return ManifestValidation {
                errors: vec!["The artifact manifest could not be read.".into()],
                root: Some(canonical_root),
                ..ManifestValidation::default()
            };
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return ManifestValidation {
            errors: vec!["The artifact manifest is not a regular file.".into()],
            root: Some(canonical_root),
            ..ManifestValidation::default()
        };
    }
    if metadata.len() > MAX_MANIFEST_BYTES {
        return ManifestValidation {
            errors: vec!["The artifact manifest is larger than 64 KiB.".into()],
            root: Some(canonical_root),
            ..ManifestValidation::default()
        };
    }
    let raw = match fs::read_to_string(&manifest) {
        Ok(raw) => raw,
        Err(_) => {
            return ManifestValidation {
                errors: vec!["The artifact manifest could not be read.".into()],
                root: Some(canonical_root),
                ..ManifestValidation::default()
            };
        }
    };
    let value: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(_) => {
            return ManifestValidation {
                errors: vec!["The artifact manifest is not valid JSON.".into()],
                root: Some(canonical_root),
                ..ManifestValidation::default()
            };
        }
    };
    let Some(object) = value.as_object() else {
        return ManifestValidation {
            errors: vec!["The artifact manifest must be an object.".into()],
            root: Some(canonical_root),
            ..ManifestValidation::default()
        };
    };
    if object.get("version").and_then(Value::as_u64) != Some(1) {
        return ManifestValidation {
            errors: vec!["The artifact manifest must declare version 1.".into()],
            root: Some(canonical_root),
            ..ManifestValidation::default()
        };
    }
    let Some(entries) = object.get("deliverables").and_then(Value::as_array) else {
        return ManifestValidation {
            errors: vec!["The artifact manifest must list deliverables.".into()],
            root: Some(canonical_root),
            ..ManifestValidation::default()
        };
    };
    if entries.len() > MAX_DELIVERABLES {
        return ManifestValidation {
            errors: vec![format!(
                "The artifact manifest exceeds the {MAX_DELIVERABLES}-deliverable limit."
            )],
            root: Some(canonical_root),
            ..ManifestValidation::default()
        };
    }

    let mut errors = Vec::new();
    let mut deliverables: Vec<Deliverable> = Vec::new();
    let mut declared_entrypoint: Option<usize> = None;
    let mut total_bytes: u64 = 0;
    for (index, entry) in entries.iter().enumerate() {
        let ordinal = index + 1;
        let Some(entry) = entry.as_object() else {
            if push_error(
                &mut errors,
                format!("Deliverable {ordinal} must be an object."),
            ) {
                break;
            }
            continue;
        };
        let path = entry.get("path").and_then(Value::as_str);
        let Some(path) = path else {
            if push_error(
                &mut errors,
                format!("Deliverable {ordinal} is missing a path."),
            ) {
                break;
            }
            continue;
        };
        if !validate_relative_path(path) {
            if push_error(
                &mut errors,
                format!(
                    "Deliverable {ordinal} {}.",
                    ArtifactError::InvalidPath.message()
                ),
            ) {
                break;
            }
            continue;
        }
        if deliverables
            .iter()
            .any(|deliverable| deliverable.relative_path == path)
        {
            if push_error(
                &mut errors,
                format!(
                    "Deliverable {ordinal} {}.",
                    ArtifactError::DuplicatePath.message()
                ),
            ) {
                break;
            }
            continue;
        }
        let Some(kind) = entry
            .get("kind")
            .and_then(Value::as_str)
            .and_then(ArtifactKind::parse)
        else {
            if push_error(
                &mut errors,
                format!(
                    "Deliverable {ordinal} {}.",
                    ArtifactError::InvalidKind.message()
                ),
            ) {
                break;
            }
            continue;
        };
        let title = entry
            .get("title")
            .and_then(Value::as_str)
            .and_then(valid_title);
        let Some(title) = title else {
            if push_error(
                &mut errors,
                format!(
                    "Deliverable {ordinal} {}.",
                    ArtifactError::InvalidTitle.message()
                ),
            ) {
                break;
            }
            continue;
        };
        let entrypoint = match entry.get("entrypoint") {
            None => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => {
                if push_error(
                    &mut errors,
                    format!("Deliverable {ordinal} has an invalid entry point flag."),
                ) {
                    break;
                }
                continue;
            }
        };
        let bytes = match inspect_deliverable(&canonical_root, path, kind) {
            Ok(bytes) => bytes,
            Err(error) => {
                if push_error(
                    &mut errors,
                    format!("Deliverable {ordinal} {}.", error.message()),
                ) {
                    break;
                }
                continue;
            }
        };
        total_bytes = total_bytes.saturating_add(bytes);
        if entrypoint {
            if declared_entrypoint.is_some() {
                if push_error(
                    &mut errors,
                    "The manifest declares more than one entry point.".into(),
                ) {
                    break;
                }
                continue;
            }
            if kind != ArtifactKind::Html {
                if push_error(
                    &mut errors,
                    "The manifest entry point must be an HTML deliverable.".into(),
                ) {
                    break;
                }
                continue;
            }
            declared_entrypoint = Some(deliverables.len());
        }
        deliverables.push(Deliverable {
            relative_path: path.to_owned(),
            title,
            kind,
            entrypoint,
        });
    }

    if !errors.is_empty() {
        return ManifestValidation {
            root: Some(canonical_root),
            errors,
            ..ManifestValidation::default()
        };
    }
    if total_bytes > MAX_RUN_BYTES {
        return ManifestValidation {
            errors: vec![format!(
                "The deliverables exceed the {} MiB run limit.",
                MAX_RUN_BYTES / (1024 * 1024)
            )],
            root: Some(canonical_root),
            ..ManifestValidation::default()
        };
    }

    let mut warnings = Vec::new();
    if declared_entrypoint.is_none() {
        let html_indices = deliverables
            .iter()
            .enumerate()
            .filter(|(_, deliverable)| deliverable.kind == ArtifactKind::Html)
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if html_indices.len() == 1 {
            deliverables[html_indices[0]].entrypoint = true;
        } else if html_indices.len() > 1 {
            deliverables[html_indices[0]].entrypoint = true;
            warnings.push(
                "Several HTML deliverables exist; the first is the preview entry point.".into(),
            );
        }
    }

    ManifestValidation {
        deliverables,
        errors: Vec::new(),
        warnings,
        root: Some(canonical_root),
    }
}

// ---------------------------------------------------------------------------
// Capture
// ---------------------------------------------------------------------------

/// The capture result for one completed coding turn.
#[derive(Debug, Clone, Default)]
pub struct CaptureOutcome {
    pub artifacts: Vec<CodingArtifact>,
    pub warnings: Vec<String>,
}

/// Read one file with the per-file cap, refusing a path that escapes the
/// canonical root. Metadata is checked before any read so a 26 MiB file is
/// never loaded.
fn read_confined(root: &Path, relative_path: &str) -> Result<Vec<u8>, ArtifactError> {
    if !validate_relative_path(relative_path) {
        return Err(ArtifactError::InvalidPath);
    }
    let canonical_root = fs::canonicalize(root).map_err(|_| ArtifactError::Missing)?;
    let path = canonical_root.join(relative_path);
    let metadata = fs::symlink_metadata(&path).map_err(|_| ArtifactError::NoFile)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(ArtifactError::NotAFile);
    }
    if metadata.len() == 0 {
        return Err(ArtifactError::Empty);
    }
    if metadata.len() > MAX_ARTIFACT_BYTES {
        return Err(ArtifactError::TooLarge);
    }
    let canonical = fs::canonicalize(&path).map_err(|_| ArtifactError::Missing)?;
    if canonical == canonical_root || !canonical.starts_with(&canonical_root) {
        return Err(ArtifactError::OutsideWorkspace);
    }
    let file = fs::File::open(&canonical).map_err(|_| ArtifactError::Unreadable)?;
    let handle_meta = file.metadata().map_err(|_| ArtifactError::Unreadable)?;
    if !handle_meta.is_file() {
        return Err(ArtifactError::NotAFile);
    }
    if handle_meta.len() > MAX_ARTIFACT_BYTES {
        return Err(ArtifactError::TooLarge);
    }
    let mut bytes = Vec::with_capacity(handle_meta.len() as usize);
    file.take(MAX_ARTIFACT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ArtifactError::Unreadable)?;
    if bytes.len() as u64 > MAX_ARTIFACT_BYTES {
        return Err(ArtifactError::TooLarge);
    }
    Ok(bytes)
}

/// Capture every validated deliverable for a completed coding turn.
///
/// One failed deliverable records a path-free warning and never fails the
/// coding turn. A present-but-invalid manifest captures nothing and returns
/// its errors as warnings.
pub async fn capture_for_run(
    state: &AppState,
    run_id: &str,
    conversation_id: &str,
    workspace_id: &str,
    root: &Path,
) -> CaptureOutcome {
    let validation = validate_manifest(root);
    if !validation.errors.is_empty() {
        return CaptureOutcome {
            artifacts: Vec::new(),
            warnings: validation.errors,
        };
    }
    let mut outcome = CaptureOutcome {
        artifacts: Vec::new(),
        warnings: validation.warnings,
    };
    for (index, deliverable) in validation.deliverables.iter().enumerate() {
        match capture_one(
            state,
            run_id,
            conversation_id,
            workspace_id,
            root,
            deliverable,
        )
        .await
        {
            Ok(artifact) => outcome.artifacts.push(artifact),
            Err(error) => {
                // The ordinal and a static reason only. No path, no title and
                // no raw OS error reaches a warning, a log or the tool result.
                tracing::warn!(
                    run_id = %run_id,
                    deliverable = index + 1,
                    reason = error.message(),
                    "coding artifact capture skipped"
                );
                if outcome.warnings.len() < 8 {
                    outcome.warnings.push(format!(
                        "Deliverable {} could not be saved ({}).",
                        index + 1,
                        error.message()
                    ));
                }
            }
        }
    }
    outcome
}

async fn capture_one(
    state: &AppState,
    run_id: &str,
    conversation_id: &str,
    workspace_id: &str,
    root: &Path,
    deliverable: &Deliverable,
) -> Result<CodingArtifact, ArtifactError> {
    let bytes = read_confined(root, &deliverable.relative_path)?;
    let sha256 = format!("{:x}", Sha256::digest(&bytes));
    let storage_lock = crate::quotas::lock_storage(state).await;
    // Idempotency: a retry, a replayed event or an identical rebuild reuses the
    // live row. The attachment and Library asset may have been unlinked by a
    // purge; repair what is missing rather than creating a second row.
    if let Some(existing) = state
        .store
        .find_live_coding_artifact(
            workspace_id.to_owned(),
            deliverable.relative_path.clone(),
            sha256.clone(),
        )
        .await
        .map_err(|_| ArtifactError::Unreadable)?
    {
        let attachment_exists = match existing.attachment_id.as_deref() {
            Some(id) => state
                .store
                .attachment_meta(id.to_owned())
                .await
                .ok()
                .flatten()
                .is_some(),
            None => false,
        };
        let library_exists = match existing.library_asset_id.as_deref() {
            Some(id) => state
                .store
                .get_library_asset(id.to_owned())
                .await
                .ok()
                .flatten()
                .is_some(),
            None => false,
        };
        if attachment_exists && library_exists {
            return Ok(existing);
        }
        let additional = if attachment_exists {
            16 * 1024
        } else {
            (bytes.len() as u64).saturating_add(16 * 1024)
        };
        let _storage_guard =
            crate::quotas::reserve_storage_locked(state, storage_lock, additional, 0)
                .await
                .map_err(|refusal| match refusal {
                    crate::quotas::StorageQuotaRefusal::Exceeded => ArtifactError::QuotaExceeded,
                    crate::quotas::StorageQuotaRefusal::Unavailable
                    | crate::quotas::StorageQuotaRefusal::Unbounded => {
                        ArtifactError::QuotaUnavailable
                    }
                })?;
        return repair_existing(state, run_id, conversation_id, root, deliverable, existing).await;
    }
    let _storage_guard = crate::quotas::reserve_storage_locked(
        state,
        storage_lock,
        (bytes.len() as u64).saturating_add(16 * 1024),
        0,
    )
    .await
    .map_err(|refusal| match refusal {
        crate::quotas::StorageQuotaRefusal::Exceeded => ArtifactError::QuotaExceeded,
        crate::quotas::StorageQuotaRefusal::Unavailable
        | crate::quotas::StorageQuotaRefusal::Unbounded => ArtifactError::QuotaUnavailable,
    })?;

    let attachment = put_artifact_attachment(state, &bytes, deliverable).await?;
    let library_asset = library::capture_generated_asset_with_row_reserved(
        state,
        run_id,
        conversation_id,
        &attachment,
        &deliverable.title,
        deliverable.kind.library_kind(),
    )
    .await
    .map_err(|_| ArtifactError::Unreadable)?;
    let (artifact, _) = state
        .store
        .insert_coding_artifact(eggui_store::NewCodingArtifact {
            workspace_id: Some(workspace_id.to_owned()),
            run_id: Some(run_id.to_owned()),
            conversation_id: Some(conversation_id.to_owned()),
            library_asset_id: Some(library_asset.id),
            attachment_id: Some(attachment),
            relative_path: deliverable.relative_path.clone(),
            title: deliverable.title.clone(),
            kind: deliverable.kind.as_str().to_owned(),
            entrypoint: deliverable.entrypoint,
            bytes: bytes.len() as u64,
            sha256,
        })
        .await
        .map_err(|_| ArtifactError::Unreadable)?;
    Ok(artifact)
}

/// Reuse a live capture tuple, recreating only the links a purge removed.
async fn repair_existing(
    state: &AppState,
    run_id: &str,
    conversation_id: &str,
    root: &Path,
    deliverable: &Deliverable,
    existing: CodingArtifact,
) -> Result<CodingArtifact, ArtifactError> {
    let attachment_ok = match existing.attachment_id.as_deref() {
        Some(id) => state
            .store
            .attachment_meta(id.to_owned())
            .await
            .ok()
            .flatten()
            .is_some(),
        None => false,
    };
    let attachment_id = if attachment_ok {
        existing.attachment_id.clone()
    } else {
        // The attachment is gone (a Library purge removed it); re-read the
        // workspace file under the same guard.
        let bytes = read_confined(root, &deliverable.relative_path)?;
        let attachment = put_artifact_attachment(state, &bytes, deliverable).await?;
        Some(attachment)
    };
    let library_ok = match existing.library_asset_id.as_deref() {
        Some(id) => state
            .store
            .get_library_asset(id.to_owned())
            .await
            .ok()
            .flatten()
            .is_some(),
        None => false,
    };
    let library_asset_id = match (library_ok, attachment_id.as_deref()) {
        (true, _) => existing.library_asset_id.clone(),
        (false, Some(attachment)) => {
            match library::capture_generated_asset_with_row_reserved(
                state,
                run_id,
                conversation_id,
                attachment,
                &deliverable.title,
                deliverable.kind.library_kind(),
            )
            .await
            {
                Ok(asset) => Some(asset.id),
                Err(_) => return Err(ArtifactError::Unreadable),
            }
        }
        (false, None) => return Err(ArtifactError::Unreadable),
    };
    if attachment_id == existing.attachment_id && library_asset_id == existing.library_asset_id {
        return Ok(existing);
    }
    state
        .store
        .set_coding_artifact_links(existing.id.clone(), attachment_id, library_asset_id)
        .await
        .map_err(|_| ArtifactError::Unreadable)?
        .ok_or(ArtifactError::Unreadable)
}

/// Store the artifact bytes as an inert attachment. The upload path rejects
/// active content; a generated HTML deliverable is stored as `text/plain` so it
/// downloads from the app origin and never renders there.
async fn put_artifact_attachment(
    state: &AppState,
    bytes: &[u8],
    deliverable: &Deliverable,
) -> Result<String, ArtifactError> {
    let file_name = deliverable
        .relative_path
        .rsplit('/')
        .next()
        .unwrap_or("artifact");
    let record = state
        .attachments
        .put_artifact(file_name.to_owned(), bytes)
        .await
        .map_err(|_| ArtifactError::Unreadable)?;
    let id = record.id.clone();
    let kind = record.kind();
    state
        .store
        .register_attachment(
            id.clone(),
            record.name,
            record.media_type,
            record.bytes,
            record.sha256,
            kind.as_str().to_owned(),
        )
        .await
        .map_err(|_| ArtifactError::Unreadable)?;
    Ok(id)
}

/// The `coding_artifact` run event. Additive over event version 1 and free of
/// paths, bytes and secrets.
pub fn artifact_event(artifact: &CodingArtifact) -> GenerationEventKind {
    GenerationEventKind::CodingArtifact {
        artifact_id: artifact.id.clone(),
        attachment_id: artifact.attachment_id.clone().unwrap_or_default(),
        library_asset_id: artifact.library_asset_id.clone().unwrap_or_default(),
        title: artifact.title.clone(),
        kind: artifact.kind.clone(),
        bytes: artifact.bytes,
        entrypoint: artifact.entrypoint,
        previewable: artifact.kind == ArtifactKind::Html.as_str(),
    }
}

/// The persisted `coding_artifact` message part. It carries the event fields
/// plus the workspace and conversation identity so a reloaded card can act
/// without another lookup. No path is included.
pub fn artifact_part(artifact: &CodingArtifact, workspace_title: &str) -> Value {
    json!({
        "type": "coding_artifact",
        "artifact_id": artifact.id,
        "attachment_id": artifact.attachment_id,
        "library_asset_id": artifact.library_asset_id,
        "title": artifact.title,
        "kind": artifact.kind,
        "bytes": artifact.bytes,
        "entrypoint": artifact.entrypoint,
        "previewable": artifact.kind == ArtifactKind::Html.as_str(),
        "workspace_id": artifact.workspace_id,
        "workspace_title": super::sanitize_label(workspace_title),
        "conversation_id": artifact.conversation_id,
    })
}

/// One notification line per captured artifact. Display text only.
pub fn artifact_note_line(artifact: &CodingArtifact) -> String {
    format!(
        "Artifact: {} — open the task chat to view it.",
        artifact.title.trim().chars().take(120).collect::<String>()
    )
}

// ---------------------------------------------------------------------------
// Preview grants
// ---------------------------------------------------------------------------

/// Why a preview grant could not be created. The route maps each variant to a
/// stable, path-free API error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewDenied {
    NotPreviewable,
    SourceUnavailable,
    InvalidPath,
}

#[derive(Debug)]
struct PreviewGrant {
    account_id: String,
    account_tag: String,
    artifact_id: String,
    workspace_id: String,
    library_asset_id: Option<String>,
    attachment_id: Option<String>,
    parent: PathBuf,
    entry: String,
    expires_at_ms: i64,
}

/// What a preview request resolved to. The sandbox HTTP layer owns the response
/// headers; this type owns the bytes and the media decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewLookup {
    Found {
        bytes: Vec<u8>,
        media_type: &'static str,
        download: bool,
    },
    NotFound,
    TooLarge,
}

/// The public grant result returned by the API route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewGrantView {
    pub token: String,
    pub url: String,
    pub expires_at_ms: i64,
}

struct PreviewState {
    origin: Arc<str>,
    frame_ancestors: Arc<str>,
    grants: HashMap<String, PreviewGrant>,
}

/// In-memory, per-process preview grants. Cloned handles share one table.
/// Grants intentionally do not survive a restart: the card requests a new one.
#[derive(Clone)]
pub struct PreviewRegistry {
    inner: Arc<Mutex<PreviewState>>,
    /// Account-bound API view; the sandbox listener uses the unbound shared view.
    account_id: Option<Arc<str>>,
}

impl Default for PreviewRegistry {
    fn default() -> Self {
        Self::new("http://127.0.0.1:1", &["http://127.0.0.1:1".to_owned()])
    }
}

impl PreviewRegistry {
    pub fn new(preview_origin: &str, frame_origins: &[String]) -> Self {
        let ancestors = if frame_origins.is_empty() {
            "'none'".to_owned()
        } else {
            frame_origins.join(" ")
        };
        Self {
            inner: Arc::new(Mutex::new(PreviewState {
                origin: preview_origin.into(),
                frame_ancestors: ancestors.into(),
                grants: HashMap::new(),
            })),
            account_id: None,
        }
    }

    /// Bind grant operations to one account without duplicating the shared table.
    pub fn for_account(&self, account_id: &str) -> Self {
        Self {
            inner: self.inner.clone(),
            account_id: Some(account_id.into()),
        }
    }

    fn in_scope(&self, grant: &PreviewGrant) -> bool {
        self.account_id
            .as_deref()
            .is_none_or(|account_id| grant.account_id == account_id)
    }

    /// The exact loopback origin a preview URL is relative to.
    pub fn origin(&self) -> String {
        self.inner
            .lock()
            .map(|state| state.origin.to_string())
            .unwrap_or_default()
    }

    /// The exact CSP for one preview response.
    pub fn csp(&self) -> String {
        match self.inner.lock() {
            Ok(state) => preview_csp(&state.origin, &state.frame_ancestors),
            Err(_) => "default-src 'none'; frame-ancestors 'none'".into(),
        }
    }

    /// Mint a one-hour grant for one artifact. The grant is bound to the
    /// artifact's canonical parent directory and its file name. Replacing an
    /// existing grant for the same artifact keeps the table bounded.
    pub fn create_grant(
        &self,
        artifact_id: &str,
        workspace_id: &str,
        library_asset_id: Option<&str>,
        attachment_id: Option<&str>,
        relative_path: &str,
        workspace_root: &Path,
    ) -> Result<PreviewGrantView, PreviewDenied> {
        if !validate_relative_path(relative_path) {
            return Err(PreviewDenied::InvalidPath);
        }
        let canonical_root =
            fs::canonicalize(workspace_root).map_err(|_| PreviewDenied::SourceUnavailable)?;
        if !canonical_root.is_dir() {
            return Err(PreviewDenied::SourceUnavailable);
        }
        let relative = Path::new(relative_path);
        let entry = relative
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .ok_or(PreviewDenied::InvalidPath)?
            .to_owned();
        let parent_rel = relative.parent().unwrap_or(Path::new(""));
        let parent = canonical_root.join(parent_rel);
        let canonical_parent =
            fs::canonicalize(&parent).map_err(|_| PreviewDenied::SourceUnavailable)?;
        if !canonical_parent.starts_with(&canonical_root) || !canonical_parent.is_dir() {
            return Err(PreviewDenied::SourceUnavailable);
        }
        let entry_path = canonical_parent.join(&entry);
        let metadata =
            fs::symlink_metadata(&entry_path).map_err(|_| PreviewDenied::SourceUnavailable)?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(PreviewDenied::SourceUnavailable);
        }
        let canonical_entry =
            fs::canonicalize(&entry_path).map_err(|_| PreviewDenied::SourceUnavailable)?;
        if canonical_entry == canonical_parent || !canonical_entry.starts_with(&canonical_parent) {
            return Err(PreviewDenied::SourceUnavailable);
        }

        let now = now_ms();
        let account_id = self.account_id.as_deref().unwrap_or("local").to_owned();
        let account_tag = format!("{:x}", Sha256::digest(account_id.as_bytes()))[..16].to_owned();
        let mut state = self
            .inner
            .lock()
            .map_err(|_| PreviewDenied::SourceUnavailable)?;
        state.grants.retain(|_, grant| {
            grant.expires_at_ms > now
                && !(grant.account_id == account_id && grant.artifact_id == artifact_id)
        });
        while state.grants.len() >= MAX_PREVIEW_GRANTS {
            let oldest = state
                .grants
                .iter()
                .min_by_key(|(_, grant)| grant.expires_at_ms)
                .map(|(token, _)| token.clone());
            match oldest {
                Some(token) => {
                    state.grants.remove(&token);
                }
                None => break,
            }
        }
        let mut token = String::new();
        for _ in 0..8 {
            let random = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
            let candidate = format!("{account_tag}{}", &random[16..]);
            if !state.grants.contains_key(&candidate) {
                token = candidate;
                break;
            }
        }
        if token.is_empty() {
            return Err(PreviewDenied::SourceUnavailable);
        }
        let expires_at_ms = now.saturating_add(PREVIEW_TTL_MS);
        state.grants.insert(
            token.clone(),
            PreviewGrant {
                account_id: account_id.clone(),
                account_tag: account_tag.clone(),
                artifact_id: artifact_id.to_owned(),
                workspace_id: workspace_id.to_owned(),
                library_asset_id: library_asset_id.map(str::to_owned),
                attachment_id: attachment_id.map(str::to_owned),
                parent: canonical_parent,
                entry,
                expires_at_ms,
            },
        );
        Ok(PreviewGrantView {
            url: format!("/preview/{token}/"),
            token,
            expires_at_ms,
        })
    }

    /// Resolve one preview request. A missing, expired or revoked token is
    /// `NotFound`; the caller returns 404 rather than a redirect.
    pub fn serve(&self, token: &str, requested: Option<&str>) -> PreviewLookup {
        if token.len() != 64 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return PreviewLookup::NotFound;
        }
        let grant = {
            let Ok(mut state) = self.inner.lock() else {
                return PreviewLookup::NotFound;
            };
            let now = now_ms();
            let Some(grant) = state.grants.get(token) else {
                return PreviewLookup::NotFound;
            };
            if !self.in_scope(grant) || token.get(..16) != Some(grant.account_tag.as_str()) {
                return PreviewLookup::NotFound;
            }
            if grant.expires_at_ms <= now {
                state.grants.remove(token);
                return PreviewLookup::NotFound;
            }
            PreviewGrant {
                account_id: grant.account_id.clone(),
                account_tag: grant.account_tag.clone(),
                artifact_id: grant.artifact_id.clone(),
                workspace_id: grant.workspace_id.clone(),
                library_asset_id: grant.library_asset_id.clone(),
                attachment_id: grant.attachment_id.clone(),
                parent: grant.parent.clone(),
                entry: grant.entry.clone(),
                expires_at_ms: grant.expires_at_ms,
            }
        };
        let relative = requested.unwrap_or(&grant.entry);
        if !validate_relative_path(relative) {
            return PreviewLookup::NotFound;
        }
        let candidate = grant.parent.join(relative);
        let metadata = match fs::symlink_metadata(&candidate) {
            Ok(metadata) => metadata,
            Err(_) => return PreviewLookup::NotFound,
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return PreviewLookup::NotFound;
        }
        if metadata.len() > MAX_PREVIEW_BYTES {
            return PreviewLookup::TooLarge;
        }
        let canonical = match fs::canonicalize(&candidate) {
            Ok(path) => path,
            Err(_) => return PreviewLookup::NotFound,
        };
        if canonical == grant.parent || !canonical.starts_with(&grant.parent) {
            return PreviewLookup::NotFound;
        }
        let bytes = match fs::read(&canonical) {
            Ok(bytes) => bytes,
            Err(_) => return PreviewLookup::NotFound,
        };
        if bytes.len() as u64 > MAX_PREVIEW_BYTES {
            return PreviewLookup::TooLarge;
        }
        let (media_type, download) = preview_media_type(relative);
        PreviewLookup::Found {
            bytes,
            media_type,
            download,
        }
    }

    /// Test-only: mark a grant as expired without waiting an hour.
    #[cfg(test)]
    pub fn backdate(&self, token: &str, age_ms: i64) {
        if let Ok(mut state) = self.inner.lock()
            && let Some(grant) = state.grants.get_mut(token)
            && self.in_scope(grant)
        {
            grant.expires_at_ms = grant.expires_at_ms.saturating_sub(age_ms);
        }
    }

    #[cfg(test)]
    pub fn grants(&self) -> usize {
        self.inner
            .lock()
            .map(|state| state.grants.len())
            .unwrap_or(0)
    }

    pub fn revoke_artifact(&self, artifact_id: &str) {
        if let Ok(mut state) = self.inner.lock() {
            state
                .grants
                .retain(|_, grant| !self.in_scope(grant) || grant.artifact_id != artifact_id);
        }
    }

    pub fn revoke_workspace(&self, workspace_id: &str) {
        if let Ok(mut state) = self.inner.lock() {
            state
                .grants
                .retain(|_, grant| !self.in_scope(grant) || grant.workspace_id != workspace_id);
        }
    }

    pub fn revoke_library_asset(&self, library_asset_id: &str) {
        if let Ok(mut state) = self.inner.lock() {
            state.grants.retain(|_, grant| {
                !self.in_scope(grant) || grant.library_asset_id.as_deref() != Some(library_asset_id)
            });
        }
    }

    /// Revoke every grant. Used by an empty-trash batch, where the store
    /// reports attachment ids but not Library asset ids; a grant is cheap to
    /// re-mint and no orphan grant may outlive a purge.
    pub fn revoke_all(&self) {
        if let Ok(mut state) = self.inner.lock() {
            if self.account_id.is_some() {
                state.grants.retain(|_, grant| !self.in_scope(grant));
            } else {
                state.grants.clear();
            }
        }
    }

    /// Revoke grants whose bytes a purge removed. `empty_library_trash` only
    /// reports attachment ids, so this is the batch hook.
    pub fn revoke_attachments(&self, attachment_ids: &[String]) {
        if let Ok(mut state) = self.inner.lock() {
            state.grants.retain(|_, grant| {
                !self.in_scope(grant)
                    || grant
                        .attachment_id
                        .as_deref()
                        .is_none_or(|id| !attachment_ids.iter().any(|candidate| candidate == id))
            });
        }
    }
}

/// The exact preview CSP. The preview origin is written literally because the
/// iframe is sandboxed to an opaque origin, where `'self'` would not match.
pub fn preview_csp(preview_origin: &str, frame_ancestors: &str) -> String {
    format!(
        "default-src {origin} 'unsafe-inline' data: blob:; \
         script-src {origin} 'unsafe-inline' blob:; \
         style-src {origin} 'unsafe-inline'; \
         img-src {origin} data: blob:; \
         media-src {origin} data: blob:; \
         connect-src {origin}; \
         frame-ancestors {ancestors}; \
         base-uri 'none'; \
         form-action 'none'",
        origin = preview_origin,
        ancestors = frame_ancestors
    )
}

/// The app origins allowed to frame a preview. The server admission accepts
/// exactly the bound host, so the exact app origin is always listed. A server
/// that also accepts the `localhost` spelling adds it as a second source.
pub fn frame_origins(app_origin: &str, accepts_localhost: bool) -> Vec<String> {
    let mut origins = vec![app_origin.to_owned()];
    if accepts_localhost && let Some(port) = app_origin.strip_prefix("http://127.0.0.1:") {
        origins.push(format!("http://localhost:{port}"));
    }
    origins
}

/// The preview extension allow-list and the matching content type. An unknown
/// extension is served as an opaque download, never guessed.
pub fn preview_media_type(relative_path: &str) -> (&'static str, bool) {
    let extension = relative_path
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "html" | "htm" => ("text/html; charset=utf-8", false),
        "js" | "mjs" => ("text/javascript; charset=utf-8", false),
        "css" => ("text/css; charset=utf-8", false),
        "json" => ("application/json", false),
        "png" => ("image/png", false),
        "jpg" | "jpeg" => ("image/jpeg", false),
        "gif" => ("image/gif", false),
        "webp" => ("image/webp", false),
        "svg" => ("image/svg+xml", false),
        "wasm" => ("application/wasm", false),
        "wav" => ("audio/wav", false),
        "mp3" => ("audio/mpeg", false),
        "ogg" => ("audio/ogg", false),
        _ => ("application/octet-stream", true),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "artifacts_tests.rs"]
mod tests;
