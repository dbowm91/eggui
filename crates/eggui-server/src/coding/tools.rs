//! Coding M009: the six model-callable workspace tools.
//!
//! One closed surface over a single workspace root: `workspace_list`,
//! `workspace_read`, `workspace_write`, `workspace_edit`, `workspace_search`
//! and `workspace_exec`. The five file tools are host-side and confined by
//! [`WorkspacePaths`]; they work while the VM is stopped. `exec` is a bounded
//! one-shot guest command through the helper and never falls back to the host.
//!
//! Everything here is bounded and path-free: a result carries workspace-relative
//! paths, a typed error code and no host path, provider credential or raw
//! `.eggui-exec` internals. A workspace file is untrusted data, so every result
//! is marked `untrusted` and never interpreted as an instruction.
//!
//! [`WorkspacePaths`]: super::workspace::WorkspacePaths

use std::{
    ffi::CString,
    io::{Read as _, Seek as _, SeekFrom},
    path::{Component, Path},
    time::Duration,
};

use sha2::{Digest as _, Sha256};
use tokio::sync::watch;

use super::{
    check_runner,
    workspace::{
        PathError, WorkspaceEntry, WorkspacePaths, append_file_at, create_file_at,
        entry_metadata_at, link_entry_at, list_directory_fd, rename_entry_at, unlink_entry_at,
    },
};
use crate::AppState;

/// The closed surface. A provider-supplied name outside this list never reaches
/// a workspace.
pub(crate) const WORKSPACE_TOOLS: [&str; 6] = [
    "workspace_list",
    "workspace_read",
    "workspace_write",
    "workspace_edit",
    "workspace_search",
    "workspace_exec",
];

/// Per run: at most 24 workspace calls. A busy call consumes a call but not an
/// exec, so a model cannot loop on `workspace_busy` for free.
pub(crate) const MAX_CALLS_PER_RUN: u32 = 24;
/// Per run: at most 256 KiB delivered by `workspace_read`.
pub(crate) const MAX_READ_BYTES_PER_RUN: usize = 256 * 1024;
/// Per call: at most 128 KiB of a file is returned.
pub(crate) const MAX_READ_BYTES_PER_CALL: usize = 128 * 1024;
/// Per run: at most 12 `workspace_exec` calls.
pub(crate) const MAX_EXECS_PER_RUN: u32 = 12;
/// Per run: at most ten minutes of exec wall time.
pub(crate) const MAX_EXEC_TOTAL_MS: u64 = 10 * 60 * 1000;
/// Default and maximum per-call exec allowance.
pub(crate) const DEFAULT_EXEC_TIMEOUT_MS: u64 = 120_000;
pub(crate) const MAX_EXEC_TIMEOUT_MS: u64 = 300_000;
pub(crate) const MIN_EXEC_TIMEOUT_MS: u64 = 1_000;
/// Per stream: 64 KiB, matching the check runner.
pub(crate) const MAX_OUTPUT_BYTES: usize = 64 * 1024;
/// Per run: at most 4 MiB written by `workspace_write` and `workspace_edit`.
pub(crate) const MAX_WRITE_BYTES_PER_RUN: usize = 4 * 1024 * 1024;
/// A file larger than this is refused by `workspace_edit`.
pub(crate) const MAX_EDIT_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// A file larger than this is skipped by `workspace_search`.
pub(crate) const MAX_SEARCH_FILE_BYTES: u64 = 1024 * 1024;
/// Bounds for one list, one search and one exec argument vector.
pub(crate) const MAX_LIST_ENTRIES: usize = 200;
pub(crate) const MAX_LIST_DEPTH: u8 = 3;
pub(crate) const DEFAULT_SEARCH_RESULTS: usize = 50;
pub(crate) const MAX_SEARCH_RESULTS: usize = 200;
pub(crate) const MAX_SEARCH_EXCERPT_BYTES: usize = 16 * 1024;
pub(crate) const MAX_SEARCH_FILES: usize = 2_000;
pub(crate) const MAX_ARGV: usize = 32;
pub(crate) const MAX_ARGV_BYTES: usize = 16 * 1024;
/// A 4 MiB write can legally escape to six bytes per character in JSON, so
/// the parse cap is 24 MiB rather than the payload cap.
pub(crate) const MAX_ARGUMENT_BYTES: usize = 24 * 1024 * 1024;
pub(crate) const MAX_PATH_CHARS: usize = 1_024;
pub(crate) const MAX_PATTERN_CHARS: usize = 200;
pub(crate) const MAX_ACTIVITY_CHARS: usize = 120;
/// The transient capture directory. It never outlives one exec.
pub(crate) const EXEC_MARKER_DIR: &str = ".eggui-exec";

const BINARY_SNIFF_BYTES: usize = 8 * 1024;
const MAX_EXCERPT_CHARS: usize = 240;
const MAX_EDIT_OPS_CHARS: usize = 256 * 1024;

/// The per-run workspace budget. It is a plain counter so the tool loop can own
/// it beside the other budget state.
#[derive(Debug, Clone, Default)]
pub(crate) struct WorkspaceToolBudget {
    pub calls: u32,
    pub read_bytes: usize,
    pub execs: u32,
    pub exec_ms: u64,
    pub written_bytes: usize,
}

impl WorkspaceToolBudget {
    /// The bytes one read may still return this run.
    pub(crate) fn read_allowance(&self) -> Result<usize, WorkspaceToolError> {
        let remaining = MAX_READ_BYTES_PER_RUN.saturating_sub(self.read_bytes);
        if remaining == 0 {
            return Err(WorkspaceToolError::Budget(
                "This run has used its 256 KiB workspace read budget.",
            ));
        }
        Ok(remaining)
    }

    /// The bytes one write or edit may still commit this run.
    pub(crate) fn write_allowance(&self) -> Result<usize, WorkspaceToolError> {
        let remaining = MAX_WRITE_BYTES_PER_RUN.saturating_sub(self.written_bytes);
        if remaining == 0 {
            return Err(WorkspaceToolError::Budget(
                "This run has used its 4 MiB workspace write budget.",
            ));
        }
        Ok(remaining)
    }

    /// The wall-clock allowance one exec may still use this run.
    pub(crate) fn exec_allowance(&self) -> Result<Duration, WorkspaceToolError> {
        if self.execs >= MAX_EXECS_PER_RUN {
            return Err(WorkspaceToolError::Budget(
                "This run has used its 12 workspace exec calls.",
            ));
        }
        let remaining = MAX_EXEC_TOTAL_MS.saturating_sub(self.exec_ms);
        if remaining == 0 {
            return Err(WorkspaceToolError::Budget(
                "This run has used its 10 minutes of workspace exec time.",
            ));
        }
        Ok(Duration::from_millis(remaining))
    }
}

/// A refusal the model can act on. Every code is stable and every message is
/// path-free.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WorkspaceToolError {
    Unavailable(String),
    Busy,
    NotFound,
    InvalidPath(String),
    Exists,
    TooLarge,
    Binary,
    NoMatch,
    Ambiguous,
    Argument(String),
    Budget(&'static str),
    QuotaExceeded,
    QuotaUnavailable,
    Failed(String),
    ExecFailed(String),
}

impl WorkspaceToolError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Unavailable(_) => "workspace_unavailable",
            Self::Busy => "workspace_busy",
            Self::NotFound => "workspace_not_found",
            Self::InvalidPath(_) => "workspace_path_invalid",
            Self::Exists => "workspace_exists",
            Self::TooLarge => "workspace_too_large",
            Self::Binary => "binary_file",
            Self::NoMatch => "edit_no_match",
            Self::Ambiguous => "edit_ambiguous",
            Self::Argument(_) => "argument_invalid",
            Self::Budget(_) => "budget_exhausted",
            Self::QuotaExceeded => "quota_exceeded",
            Self::QuotaUnavailable => "quota_unavailable",
            Self::Failed(_) => "workspace_failed",
            Self::ExecFailed(_) => "exec_failed",
        }
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Self::Unavailable(message)
            | Self::InvalidPath(message)
            | Self::Failed(message)
            | Self::ExecFailed(message) => message.clone(),
            Self::Argument(message) => message.clone(),
            Self::Busy => {
                "The workspace is busy with another operation. Try again when it finishes."
                    .to_owned()
            }
            Self::NotFound => "That path does not exist in the workspace.".to_owned(),
            Self::Exists => {
                "That file already exists. Pass mode `overwrite` to replace it or `append` to add to it."
                    .to_owned()
            }
            Self::TooLarge => "That file is larger than this tool allows.".to_owned(),
            Self::Binary => "That file looks binary, so it cannot be read as text.".to_owned(),
            Self::NoMatch => "The `old` text was not found in that file.".to_owned(),
            Self::Ambiguous => {
                "The `old` text appears more than once. Pass more context or set `replace_all`."
                    .to_owned()
            }
            Self::Budget(message) => (*message).to_owned(),
            Self::QuotaExceeded => "The storage_bytes quota has been reached.".to_owned(),
            Self::QuotaUnavailable => {
                "The storage_bytes quota could not be measured or bounded safely; this write was refused."
                    .to_owned()
            }
        }
    }
}

/// A file read. `sha256` is the digest of the bytes returned in this call;
/// `bytes` is the whole-file size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileRead {
    pub text: String,
    pub bytes: u64,
    pub received: usize,
    pub truncated: bool,
    pub sha256: String,
    pub next_offset: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteMode {
    Create,
    Overwrite,
    Append,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileWrite {
    pub bytes_written: u64,
    pub created: bool,
    pub mode: WriteMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileEdit {
    pub replacements: usize,
    pub before_sha256: String,
    pub after_sha256: String,
    pub bytes_written: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SearchHit {
    pub path: String,
    pub line: u64,
    pub excerpt: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileSearch {
    pub matches: Vec<SearchHit>,
    pub truncated: bool,
    pub files_scanned: usize,
    pub files_skipped: usize,
}

/// One one-shot guest command's bounded result. It mirrors the check runner's
/// shape and adds the cap flags the tool result reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExecOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub truncated: bool,
    pub digest: String,
    pub elapsed_ms: u64,
}

/// A cancelled exec has no result at all: the run is cancelled and the caller
/// returns no tool message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExecError {
    Cancelled,
    Tool(WorkspaceToolError),
}

impl From<WorkspaceToolError> for ExecError {
    fn from(error: WorkspaceToolError) -> Self {
        Self::Tool(error)
    }
}

pub(crate) fn is_workspace_tool(name: &str) -> bool {
    WORKSPACE_TOOLS.contains(&name)
}

// ---- arguments ------------------------------------------------------------

fn object(
    value: serde_json::Value,
) -> Result<serde_json::Map<String, serde_json::Value>, WorkspaceToolError> {
    value.as_object().cloned().ok_or_else(|| {
        WorkspaceToolError::Argument("Arguments must be one JSON object.".to_owned())
    })
}

fn string_argument(
    arguments: &serde_json::Map<String, serde_json::Value>,
    name: &str,
) -> Result<String, WorkspaceToolError> {
    match arguments.get(name) {
        None => Ok(String::new()),
        Some(serde_json::Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(WorkspaceToolError::Argument(format!(
            "`{name}` must be a string."
        ))),
    }
}

fn required_string(
    arguments: &serde_json::Map<String, serde_json::Value>,
    name: &str,
) -> Result<String, WorkspaceToolError> {
    let value = string_argument(arguments, name)?;
    if value.is_empty() {
        return Err(WorkspaceToolError::Argument(format!(
            "`{name}` is required."
        )));
    }
    Ok(value)
}

fn integer_argument(
    arguments: &serde_json::Map<String, serde_json::Value>,
    name: &str,
) -> Result<Option<u64>, WorkspaceToolError> {
    match arguments.get(name) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(number)) => number.as_u64().map(Some).ok_or_else(|| {
            WorkspaceToolError::Argument(format!("`{name}` must be a whole number."))
        }),
        Some(_) => Err(WorkspaceToolError::Argument(format!(
            "`{name}` must be a whole number."
        ))),
    }
}

fn boolean_argument(
    arguments: &serde_json::Map<String, serde_json::Value>,
    name: &str,
) -> Result<bool, WorkspaceToolError> {
    match arguments.get(name) {
        None | Some(serde_json::Value::Null) => Ok(false),
        Some(serde_json::Value::Bool(value)) => Ok(*value),
        Some(_) => Err(WorkspaceToolError::Argument(format!(
            "`{name}` must be true or false."
        ))),
    }
}

/// A relative path with the shape every tool accepts before the guard runs.
fn checked_path(path: &str) -> Result<String, WorkspaceToolError> {
    let path = path.trim();
    if path.chars().count() > MAX_PATH_CHARS || path.contains('\0') {
        return Err(WorkspaceToolError::InvalidPath(
            "That workspace path is not valid.".to_owned(),
        ));
    }
    Ok(path.to_owned())
}

// ---- list -----------------------------------------------------------------

/// List one directory tree, depth-first, bounded by count and depth. The walk
/// never follows a symlink.
pub(crate) fn list_tree(
    guard: &WorkspacePaths,
    relative: &str,
    depth: u8,
) -> Result<(Vec<serde_json::Value>, bool), WorkspaceToolError> {
    let depth = depth.clamp(1, MAX_LIST_DEPTH);
    let root = normalize_relative(relative);
    let mut entries = Vec::new();
    let mut truncated = false;
    let mut stack = vec![(root, 1u8)];
    while let Some((directory_relative, level)) = stack.pop() {
        let directory = guard
            .open_directory(&directory_relative)
            .map_err(path_error)?;
        let (children, capped) = list_directory_fd(&directory)
            .map_err(|_| WorkspaceToolError::Failed("The workspace could not be listed.".into()))?;
        truncated |= capped;
        let mut directories = Vec::new();
        for entry in children {
            if entries.len() >= MAX_LIST_ENTRIES {
                truncated = true;
                break;
            }
            let joined = join_relative(&directory_relative, &entry.name);
            entries.push(entry_value(&joined, &entry));
            if entry.kind == "dir" && level < depth {
                directories.push((joined, level.saturating_add(1)));
            }
        }
        // Depth-first in name order: the stack is drained last-in-first-out.
        for item in directories.into_iter().rev() {
            stack.push(item);
        }
    }
    entries.sort_by(|left, right| {
        left.get("path")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .cmp(
                right
                    .get("path")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default(),
            )
    });
    Ok((entries, truncated))
}

fn entry_value(path: &str, entry: &WorkspaceEntry) -> serde_json::Value {
    serde_json::json!({
        "path": path,
        "name": entry.name,
        "kind": entry.kind,
        "bytes": entry.bytes,
        "modified_at_ms": entry.modified_at_ms,
    })
}

fn join_relative(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    }
}

/// A workspace-relative path with no `.` or `..` component and POSIX
/// separators, so a result never looks like a host path.
fn normalize_relative(relative: &str) -> String {
    Path::new(relative)
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

// ---- read -----------------------------------------------------------------

/// Read a bounded slice of one text file. A NUL byte in the first 8 KiB is a
/// binary refusal, not a lossy read.
pub(crate) fn read_file(
    guard: &WorkspacePaths,
    relative: &str,
    offset: u64,
    limit: usize,
) -> Result<FileRead, WorkspaceToolError> {
    if relative.trim().is_empty() {
        return Err(WorkspaceToolError::Argument(
            "`path` is required.".to_owned(),
        ));
    }
    let mut file = guard.open_file(relative).map_err(path_error)?;
    let total = file
        .metadata()
        .map_err(|_| WorkspaceToolError::NotFound)?
        .len();
    let mut prefix = vec![0u8; BINARY_SNIFF_BYTES];
    let mut read = 0usize;
    while read < prefix.len() {
        match file.read(&mut prefix[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(_) => break,
        }
    }
    prefix.truncate(read);
    if prefix.contains(&0) {
        return Err(WorkspaceToolError::Binary);
    }
    let offset = offset.min(total);
    let limit = limit.clamp(1, MAX_READ_BYTES_PER_CALL);
    file.seek(SeekFrom::Start(offset))
        .map_err(|_| WorkspaceToolError::Failed("That file could not be read.".to_owned()))?;
    let mut buffer = vec![0u8; limit];
    let mut received = 0usize;
    while received < buffer.len() {
        match file.read(&mut buffer[received..]) {
            Ok(0) => break,
            Ok(count) => received += count,
            Err(_) => {
                return Err(WorkspaceToolError::Failed(
                    "That file could not be read.".to_owned(),
                ));
            }
        }
    }
    buffer.truncate(received);
    let truncated = offset.saturating_add(received as u64) < total;
    Ok(FileRead {
        text: String::from_utf8_lossy(&buffer).into_owned(),
        bytes: total,
        received,
        truncated,
        sha256: sha256_hex(&buffer),
        next_offset: truncated.then(|| offset.saturating_add(received as u64)),
    })
}

// ---- write / edit ---------------------------------------------------------

/// Write one file. `create` and `overwrite` commit through a temp file in the
/// same directory plus a rename, so a failed write leaves the old file intact.
pub(crate) fn write_file(
    guard: &WorkspacePaths,
    relative: &str,
    content: &[u8],
    mode: WriteMode,
) -> Result<FileWrite, WorkspaceToolError> {
    if relative.trim().is_empty() {
        return Err(WorkspaceToolError::Argument(
            "`path` is required.".to_owned(),
        ));
    }
    guard
        .create_parent_directories(relative)
        .map_err(path_error)?;
    let (parent, name) = guard.open_parent(relative).map_err(path_error)?;
    let metadata = entry_metadata_at(&parent, &name)
        .map_err(|_| WorkspaceToolError::Failed("That file could not be written.".to_owned()))?;
    if let Some(metadata) = metadata {
        if metadata.is_symlink {
            return Err(WorkspaceToolError::InvalidPath(
                "That path is a symbolic link, so it cannot be written.".to_owned(),
            ));
        }
        if metadata.is_dir {
            return Err(WorkspaceToolError::InvalidPath(
                "That path is a directory.".to_owned(),
            ));
        }
        if !metadata.is_file {
            return Err(WorkspaceToolError::NotFound);
        }
    }
    let existed = metadata.is_some();
    match mode {
        WriteMode::Create if existed => return Err(WorkspaceToolError::Exists),
        WriteMode::Append if existed => {
            use std::io::Write as _;
            let mut file = append_file_at(&parent, &name).map_err(|_| {
                WorkspaceToolError::Failed("That file could not be written.".to_owned())
            })?;
            file.write_all(content).map_err(|_| {
                WorkspaceToolError::Failed("That file could not be written.".to_owned())
            })?;
            file.sync_all().map_err(|_| {
                WorkspaceToolError::Failed("That file could not be written.".to_owned())
            })?;
        }
        WriteMode::Create | WriteMode::Append => write_atomic_at(&parent, &name, content, true)?,
        WriteMode::Overwrite => write_atomic_at(&parent, &name, content, false)?,
    }
    Ok(FileWrite {
        bytes_written: content.len() as u64,
        created: !existed,
        mode,
    })
}

/// Replace one exact occurrence (or every occurrence) of `old` with `new`. The
/// file is written through the same temp-and-rename path; a zero or ambiguous
/// match writes nothing.
pub(crate) fn edit_file(
    guard: &WorkspacePaths,
    relative: &str,
    old: &str,
    new: &str,
    replace_all: bool,
    max_bytes: usize,
) -> Result<FileEdit, WorkspaceToolError> {
    let bytes = read_editable_bytes(guard, relative)?;
    let (_before, after, matches) = edit_contents(&bytes, old, new, replace_all, max_bytes)?;
    let after_bytes = after.as_bytes();
    let (parent, name) = guard.open_parent(relative).map_err(path_error)?;
    write_atomic_at(&parent, &name, after_bytes, false)?;
    Ok(FileEdit {
        replacements: matches,
        before_sha256: sha256_hex(&bytes),
        after_sha256: sha256_hex(after_bytes),
        bytes_written: after_bytes.len() as u64,
    })
}

fn edit_contents(
    bytes: &[u8],
    old: &str,
    new: &str,
    replace_all: bool,
    max_bytes: usize,
) -> Result<(String, String, usize), WorkspaceToolError> {
    if old.is_empty() {
        return Err(WorkspaceToolError::Argument(
            "`old` must not be empty.".to_owned(),
        ));
    }
    if old.len().saturating_add(new.len()) > MAX_EDIT_OPS_CHARS {
        return Err(WorkspaceToolError::TooLarge);
    }
    if bytes.len() as u64 > MAX_EDIT_FILE_BYTES {
        return Err(WorkspaceToolError::TooLarge);
    }
    let sniff = &bytes[..bytes.len().min(BINARY_SNIFF_BYTES)];
    if sniff.contains(&0) {
        return Err(WorkspaceToolError::Binary);
    }
    let before = String::from_utf8_lossy(bytes).into_owned();
    let matches = before.matches(old).count();
    if matches == 0 {
        return Err(WorkspaceToolError::NoMatch);
    }
    if matches > 1 && !replace_all {
        return Err(WorkspaceToolError::Ambiguous);
    }
    let after = if replace_all {
        before.replace(old, new)
    } else {
        before.replacen(old, new, 1)
    };
    if after.len() > max_bytes {
        return Err(WorkspaceToolError::Budget(
            "This run has used its 4 MiB workspace write budget.",
        ));
    }
    Ok((before, after, matches))
}

/// Read a bounded, regular workspace file through the pinned root descriptor.
fn read_editable_bytes(
    guard: &WorkspacePaths,
    relative: &str,
) -> Result<Vec<u8>, WorkspaceToolError> {
    if relative.trim().is_empty() {
        return Err(WorkspaceToolError::Argument(
            "`path` is required.".to_owned(),
        ));
    }
    let file = guard.open_file(relative).map_err(path_error)?;
    let total = file
        .metadata()
        .map_err(|_| WorkspaceToolError::NotFound)?
        .len();
    if total > MAX_EDIT_FILE_BYTES {
        return Err(WorkspaceToolError::TooLarge);
    }
    let mut bytes = Vec::with_capacity(total as usize);
    file.take(MAX_EDIT_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| WorkspaceToolError::NotFound)?;
    if bytes.len() as u64 > MAX_EDIT_FILE_BYTES {
        return Err(WorkspaceToolError::TooLarge);
    }
    Ok(bytes)
}

pub(crate) fn preview_edit_sizes(
    guard: &WorkspacePaths,
    relative: &str,
    old: &str,
    new: &str,
    replace_all: bool,
    max_bytes: usize,
) -> Result<(u64, u64), WorkspaceToolError> {
    let bytes = read_editable_bytes(guard, relative)?;
    let (_, after, _) = edit_contents(&bytes, old, new, replace_all, max_bytes)?;
    Ok((bytes.len() as u64, after.len() as u64))
}

pub(crate) fn existing_write_file_size(
    guard: &WorkspacePaths,
    relative: &str,
    mode: WriteMode,
) -> Result<Option<u64>, WorkspaceToolError> {
    if relative.trim().is_empty() {
        return Err(WorkspaceToolError::Argument(
            "`path` is required.".to_owned(),
        ));
    }
    let (parent, name) = match guard.open_parent(relative) {
        Ok(opened) => opened,
        Err(PathError::NotFound) => return Ok(None),
        Err(error) => return Err(path_error(error)),
    };
    let metadata = match entry_metadata_at(&parent, &name) {
        Ok(Some(metadata)) => metadata,
        Ok(None) => return Ok(None),
        Err(_) => {
            return Err(WorkspaceToolError::Failed(
                "That file could not be inspected.".to_owned(),
            ));
        }
    };
    if metadata.is_symlink {
        return Err(WorkspaceToolError::InvalidPath(
            "That path is a symbolic link, so it cannot be written.".to_owned(),
        ));
    }
    if metadata.is_dir {
        return Err(WorkspaceToolError::InvalidPath(
            "That path is a directory.".to_owned(),
        ));
    }
    if !metadata.is_file {
        return Err(WorkspaceToolError::NotFound);
    }
    if mode == WriteMode::Create {
        return Err(WorkspaceToolError::Exists);
    }
    Ok(Some(metadata.len))
}

/// Write through a private temporary file in the opened parent, fsync it, then
/// link (create-only) or rename (overwrite) without resolving a host path.
fn write_atomic_at(
    parent: &std::fs::File,
    target: &std::ffi::CStr,
    content: &[u8],
    no_replace: bool,
) -> Result<(), WorkspaceToolError> {
    use std::io::Write as _;
    let temporary = CString::new(format!(".eggui-tmp-{}", uuid::Uuid::new_v4()))
        .expect("a generated temporary name has no NUL");
    let result = (|| {
        let mut file = create_file_at(parent, &temporary)?;
        file.write_all(content)?;
        file.sync_all()?;
        drop(file);
        if no_replace {
            link_entry_at(parent, &temporary, target)?;
            unlink_entry_at(parent, &temporary, false)?;
        } else {
            rename_entry_at(parent, &temporary, target)?;
        }
        let _ = parent.sync_all();
        Ok::<_, std::io::Error>(())
    })();
    if let Err(error) = result {
        let _ = unlink_entry_at(parent, &temporary, false);
        if no_replace && error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(WorkspaceToolError::Exists);
        }
        return Err(WorkspaceToolError::Failed(
            "That file could not be written.".to_owned(),
        ));
    }
    Ok(())
}

// ---- search ---------------------------------------------------------------

/// Search every readable text file under the root for a regex or literal
/// pattern. Symlinks are never followed; a file over 1 MiB and a binary file
/// are skipped and counted.
pub(crate) fn search_files(
    guard: &WorkspacePaths,
    pattern: &str,
    literal: bool,
    glob: Option<&str>,
    max_results: usize,
) -> Result<FileSearch, WorkspaceToolError> {
    if pattern.is_empty() {
        return Err(WorkspaceToolError::Argument(
            "`pattern` is required.".to_owned(),
        ));
    }
    if pattern.chars().count() > MAX_PATTERN_CHARS {
        return Err(WorkspaceToolError::Argument(
            "`pattern` is too long.".to_owned(),
        ));
    }
    let matcher = Matcher::compile(pattern, literal)?;
    let glob = glob.map(str::trim).filter(|glob| !glob.is_empty());
    if let Some(glob) = glob
        && (glob.chars().count() > MAX_PATH_CHARS || glob.contains('\0'))
    {
        return Err(WorkspaceToolError::Argument(
            "`glob` is not valid.".to_owned(),
        ));
    }
    let max_results = max_results.clamp(1, MAX_SEARCH_RESULTS);
    let mut search = FileSearch {
        matches: Vec::new(),
        truncated: false,
        files_scanned: 0,
        files_skipped: 0,
    };
    let mut excerpt_bytes = 0usize;
    let mut exhausted = false;
    let mut stack = vec![String::new()];
    while let Some(directory_relative) = stack.pop() {
        if exhausted || search.files_scanned >= MAX_SEARCH_FILES {
            search.truncated = true;
            break;
        }
        let Ok(directory) = guard.open_directory(&directory_relative) else {
            continue;
        };
        let Ok((entries, capped)) = list_directory_fd(&directory) else {
            continue;
        };
        search.truncated |= capped;
        let mut directories = Vec::new();
        for entry in entries {
            let relative = join_relative(&directory_relative, &entry.name);
            match entry.kind {
                "dir" => {
                    if entry.name != EXEC_MARKER_DIR {
                        directories.push(relative);
                    }
                }
                "symlink" => search.files_skipped += 1,
                _ => {
                    if search.files_scanned >= MAX_SEARCH_FILES {
                        search.truncated = true;
                        break;
                    }
                    search.files_scanned += 1;
                    if glob.is_some_and(|glob| !glob_matches(glob, &relative)) {
                        continue;
                    }
                    let Ok(file) = guard.open_file(&relative) else {
                        search.files_skipped += 1;
                        continue;
                    };
                    let Ok(metadata) = file.metadata() else {
                        search.files_skipped += 1;
                        continue;
                    };
                    if metadata.len() > MAX_SEARCH_FILE_BYTES {
                        search.files_skipped += 1;
                        continue;
                    }
                    let mut bytes = Vec::with_capacity(metadata.len() as usize);
                    if file
                        .take(MAX_SEARCH_FILE_BYTES.saturating_add(1))
                        .read_to_end(&mut bytes)
                        .is_err()
                        || bytes.len() as u64 > MAX_SEARCH_FILE_BYTES
                    {
                        search.files_skipped += 1;
                        continue;
                    }
                    if bytes[..bytes.len().min(BINARY_SNIFF_BYTES)].contains(&0) {
                        search.files_skipped += 1;
                        continue;
                    }
                    let text = String::from_utf8_lossy(&bytes);
                    for (line_number, line) in text.lines().enumerate() {
                        if search.matches.len() >= max_results {
                            search.truncated = true;
                            break;
                        }
                        if !matcher.is_match(line) {
                            continue;
                        }
                        let excerpt = sanitize_excerpt(line);
                        excerpt_bytes = excerpt_bytes.saturating_add(excerpt.len());
                        search.matches.push(SearchHit {
                            path: relative.clone(),
                            line: line_number as u64 + 1,
                            excerpt,
                        });
                        if excerpt_bytes >= MAX_SEARCH_EXCERPT_BYTES {
                            search.truncated = true;
                            exhausted = true;
                            break;
                        }
                    }
                }
            }
            if exhausted || search.matches.len() >= max_results {
                // Stopping early means the workspace was not exhausted: the
                // result may be incomplete even when no further match was seen.
                search.truncated = true;
                break;
            }
        }
        for directory in directories.into_iter().rev() {
            stack.push(directory);
        }
        if exhausted || search.matches.len() >= max_results {
            search.truncated = true;
            break;
        }
    }
    Ok(search)
}

enum Matcher {
    Literal(String),
    Regex(Box<regex::Regex>),
}

impl Matcher {
    fn compile(pattern: &str, literal: bool) -> Result<Self, WorkspaceToolError> {
        if literal {
            return Ok(Self::Literal(pattern.to_owned()));
        }
        regex::RegexBuilder::new(pattern)
            .size_limit(256 * 1024)
            .dfa_size_limit(256 * 1024)
            .build()
            .map(|regex| Self::Regex(Box::new(regex)))
            .map_err(|_| {
                WorkspaceToolError::Argument(
                    "`pattern` is not a valid expression. Pass `literal: true` to search exact text."
                        .to_owned(),
                )
            })
    }

    fn is_match(&self, line: &str) -> bool {
        match self {
            Self::Literal(pattern) => line.contains(pattern),
            Self::Regex(regex) => regex.is_match(line),
        }
    }
}

fn sanitize_excerpt(line: &str) -> String {
    line.chars()
        .filter(|character| *character == '\t' || !character.is_control())
        .take(MAX_EXCERPT_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// `*` matches within one path segment, `?` one character, `**` any number of
/// segments. The pattern is matched against the whole workspace-relative path.
pub(crate) fn glob_matches(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern.split('/').filter(|part| !part.is_empty()).collect();
    let path: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    glob_segments(&pattern, &path)
}

fn glob_segments(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => {
            if glob_segments(rest, path) {
                return true;
            }
            match path.split_first() {
                Some((_, tail)) => glob_segments(pattern, tail),
                None => false,
            }
        }
        Some((segment, rest)) => match path.split_first() {
            Some((name, tail)) => segment_matches(segment, name) && glob_segments(rest, tail),
            None => false,
        },
    }
}

fn segment_matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let mut memo = std::collections::HashMap::new();
    segment_matches_at(&pattern, &name, 0, 0, &mut memo)
}

fn segment_matches_at(
    pattern: &[char],
    name: &[char],
    pattern_index: usize,
    name_index: usize,
    memo: &mut std::collections::HashMap<(usize, usize), bool>,
) -> bool {
    if let Some(cached) = memo.get(&(pattern_index, name_index)) {
        return *cached;
    }
    let result = match pattern.get(pattern_index) {
        None => name_index == name.len(),
        Some('*') => {
            segment_matches_at(pattern, name, pattern_index + 1, name_index, memo)
                || (name_index < name.len()
                    && segment_matches_at(pattern, name, pattern_index, name_index + 1, memo))
        }
        Some('?') => {
            name_index < name.len()
                && segment_matches_at(pattern, name, pattern_index + 1, name_index + 1, memo)
        }
        Some(expected) => {
            name.get(name_index) == Some(expected)
                && segment_matches_at(pattern, name, pattern_index + 1, name_index + 1, memo)
        }
    };
    memo.insert((pattern_index, name_index), result);
    result
}

// ---- exec -----------------------------------------------------------------

/// One validated exec request, before the server builds the wrapper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExecRequest {
    pub argv: Vec<String>,
    pub cwd: String,
    pub timeout: Duration,
}

pub(crate) fn parse_exec(
    arguments: &serde_json::Map<String, serde_json::Value>,
) -> Result<ExecRequest, WorkspaceToolError> {
    let Some(serde_json::Value::Array(values)) = arguments.get("argv") else {
        return Err(WorkspaceToolError::Argument(
            "`argv` must be an array of command arguments.".to_owned(),
        ));
    };
    if values.is_empty() || values.len() > MAX_ARGV {
        return Err(WorkspaceToolError::Argument(format!(
            "`argv` must have 1 to {MAX_ARGV} entries."
        )));
    }
    let mut argv = Vec::with_capacity(values.len());
    let mut bytes = 0usize;
    for value in values {
        let Some(value) = value.as_str() else {
            return Err(WorkspaceToolError::Argument(
                "Every `argv` entry must be a string.".to_owned(),
            ));
        };
        if value.is_empty() || value.contains('\0') {
            return Err(WorkspaceToolError::Argument(
                "Every `argv` entry must be non-empty text with no NUL byte.".to_owned(),
            ));
        }
        bytes = bytes.saturating_add(value.len());
        if bytes > MAX_ARGV_BYTES {
            return Err(WorkspaceToolError::Argument(
                "`argv` is too large.".to_owned(),
            ));
        }
        argv.push(value.to_owned());
    }
    let cwd = checked_path(
        arguments
            .get("cwd")
            .and_then(|value| value.as_str())
            .unwrap_or_default(),
    )?;
    let timeout_ms = integer_argument(arguments, "timeout_ms")?
        .unwrap_or(DEFAULT_EXEC_TIMEOUT_MS)
        .clamp(MIN_EXEC_TIMEOUT_MS, MAX_EXEC_TIMEOUT_MS);
    Ok(ExecRequest {
        argv,
        cwd,
        timeout: Duration::from_millis(timeout_ms),
    })
}

/// The guest path of a workspace-relative directory. The root is `/workspace`.
/// An absolute path, `..`, a root component or a NUL byte is refused rather
/// than normalised away.
pub(crate) fn guest_directory(relative: &str) -> Result<String, WorkspaceToolError> {
    if relative.is_empty() {
        return Ok("/workspace".to_owned());
    }
    if relative.contains('\0') {
        return Err(WorkspaceToolError::InvalidPath(
            "That workspace path is not valid.".to_owned(),
        ));
    }
    let mut parts = Vec::new();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(name) => {
                let name = name.to_string_lossy().into_owned();
                if name.contains('\0') {
                    return Err(WorkspaceToolError::InvalidPath(
                        "That workspace path is not valid.".to_owned(),
                    ));
                }
                parts.push(name);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(WorkspaceToolError::InvalidPath(
                    "That workspace path is not valid.".to_owned(),
                ));
            }
        }
    }
    if parts.is_empty() {
        return Ok("/workspace".to_owned());
    }
    Ok(format!("/workspace/{}", parts.join("/")))
}

/// POSIX single quoting. A single quote becomes `'\''`, so a directory name can
/// never end the quoted string and reach the script body.
pub(crate) fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// The server-authored wrapper. `argv` reaches it positionally through `"$@"`,
/// so no model text is interpolated into the script body, and the capture files
/// are written by absolute guest path.
pub(crate) fn exec_wrapper(capture_directory: &str, guest_cwd: &str) -> String {
    let stdout = shell_quote(&format!("{capture_directory}/stdout"));
    let stderr = shell_quote(&format!("{capture_directory}/stderr"));
    let exit = shell_quote(&format!("{capture_directory}/exit"));
    let cwd = shell_quote(guest_cwd);
    format!(
        "cd {cwd} && \"$@\" > {stdout} 2> {stderr}; code=$?; printf '%s' \"$code\" > {exit}; exit \"$code\""
    )
}

/// `<root>/.eggui-exec/<uuid>` as a relative path.
pub(crate) fn exec_capture_relative() -> String {
    format!("{EXEC_MARKER_DIR}/{}", uuid::Uuid::new_v4())
}

/// Read the three capture files under `root/<relative>` with the check runner's
/// caps. Each file is refused if it is a symlink, so a guest cannot redirect the
/// host's read outside the workspace.
pub(crate) fn read_exec_output(
    root: &Path,
    relative: &str,
    helper_status: Option<i32>,
    timed_out: bool,
    elapsed_ms: u64,
) -> ExecOutput {
    let guard = match WorkspacePaths::new(root.to_path_buf()) {
        Ok(guard) => guard,
        Err(_) => {
            return ExecOutput {
                exit_code: helper_status.unwrap_or(-1),
                stdout: String::new(),
                stderr: String::new(),
                timed_out,
                truncated: false,
                digest: check_runner::output_digest(&[], &[]),
                elapsed_ms,
            };
        }
    };
    let stdout = capture_file(&guard, relative, check_runner::CHECK_STDOUT_FILE);
    let stderr = capture_file(&guard, relative, check_runner::CHECK_STDERR_FILE);
    let exit = capture_file(&guard, relative, check_runner::CHECK_EXIT_FILE);
    let truncated = stdout.2 || stderr.2;
    let stdout = sanitize_text(&stdout.0, MAX_OUTPUT_BYTES);
    let stderr = sanitize_text(&stderr.0, MAX_OUTPUT_BYTES);
    let exit_code = std::str::from_utf8(&exit.0)
        .ok()
        .and_then(|text| text.trim().parse::<i32>().ok())
        .or(helper_status)
        .unwrap_or(-1);
    ExecOutput {
        exit_code: if timed_out { -1 } else { exit_code },
        stdout: stdout.clone(),
        stderr: stderr.clone(),
        timed_out,
        truncated,
        digest: check_runner::output_digest(stdout.as_bytes(), stderr.as_bytes()),
        elapsed_ms,
    }
}

/// `(bytes, present, truncated)` for one capture file.
fn capture_file(guard: &WorkspacePaths, relative: &str, name: &str) -> (Vec<u8>, bool, bool) {
    let path = join_relative(relative, name);
    let Ok(file) = guard.open_file(&path) else {
        return (Vec::new(), false, false);
    };
    let limit = MAX_OUTPUT_BYTES.saturating_add(1);
    let mut bytes = Vec::new();
    let _ = file.take(limit as u64).read_to_end(&mut bytes);
    let truncated = bytes.len() > MAX_OUTPUT_BYTES;
    bytes.truncate(MAX_OUTPUT_BYTES);
    (bytes, true, truncated)
}

fn sanitize_text(bytes: &[u8], limit: usize) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .filter(|character| *character == '\n' || *character == '\t' || !character.is_control())
        .take(limit)
        .collect()
}

// ---- dispatch -------------------------------------------------------------

/// Why one tool call produced no body to return.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DispatchError {
    /// The run was cancelled: no tool result is produced.
    Cancelled,
    /// A typed refusal the caller renders as an error body.
    Tool(WorkspaceToolError),
}

impl From<WorkspaceToolError> for DispatchError {
    fn from(error: WorkspaceToolError) -> Self {
        Self::Tool(error)
    }
}

impl From<ExecError> for DispatchError {
    fn from(error: ExecError) -> Self {
        match error {
            ExecError::Cancelled => Self::Cancelled,
            ExecError::Tool(error) => Self::Tool(error),
        }
    }
}

/// Run one workspace tool call and return its bounded body. The caller owns the
/// availability check, the per-run call counter and the activity label.
pub(crate) async fn dispatch(
    state: &AppState,
    workspace_id: &str,
    name: &str,
    arguments_json: &str,
    budget: &mut WorkspaceToolBudget,
    cancel: &watch::Receiver<bool>,
) -> Result<serde_json::Value, DispatchError> {
    if arguments_json.len() > MAX_ARGUMENT_BYTES {
        return Err(WorkspaceToolError::Argument(format!(
            "Arguments must be one JSON object of at most {MAX_ARGUMENT_BYTES} bytes."
        ))
        .into());
    }
    let arguments = if arguments_json.trim().is_empty() {
        serde_json::Map::new()
    } else {
        object(serde_json::from_str(arguments_json).map_err(|_| {
            WorkspaceToolError::Argument("Arguments must be one JSON object.".to_owned())
        })?)?
    };
    match name {
        "workspace_list" => {
            let path = checked_path(&string_argument(&arguments, "path")?)?;
            let depth = integer_argument(&arguments, "depth")?
                .unwrap_or(1)
                .clamp(1, MAX_LIST_DEPTH as u64) as u8;
            let listing = state
                .coding_workspaces
                .list_workspace_tree(workspace_id, &path, depth)
                .await
                .map_err(DispatchError::Tool)?;
            Ok(serde_json::json!({
                "untrusted": true,
                "tool": name,
                "path": normalize_relative(&path),
                "depth": depth,
                "entries": listing.0,
                "truncated": listing.1,
            }))
        }
        "workspace_read" => {
            let path = checked_path(&required_string(&arguments, "path")?)?;
            let offset = integer_argument(&arguments, "offset")?.unwrap_or(0);
            let requested = integer_argument(&arguments, "limit")?
                .map(|limit| limit as usize)
                .unwrap_or(MAX_READ_BYTES_PER_CALL);
            let limit = requested
                .clamp(1, MAX_READ_BYTES_PER_CALL)
                .min(budget.read_allowance()?);
            let read = state
                .coding_workspaces
                .read_workspace_file(workspace_id, &path, offset, limit)
                .await
                .map_err(DispatchError::Tool)?;
            budget.read_bytes = budget.read_bytes.saturating_add(read.received);
            Ok(serde_json::json!({
                "untrusted": true,
                "tool": name,
                "path": normalize_relative(&path),
                "content": read.text,
                "bytes": read.bytes,
                "offset": offset,
                "received": read.received,
                "truncated": read.truncated,
                "next_offset": read.next_offset,
                "sha256": read.sha256,
            }))
        }
        "workspace_write" => {
            let path = checked_path(&required_string(&arguments, "path")?)?;
            let content = match arguments.get("content") {
                Some(serde_json::Value::String(value)) => value.clone(),
                Some(_) => {
                    return Err(WorkspaceToolError::Argument(
                        "`content` must be a string.".to_owned(),
                    )
                    .into());
                }
                None => {
                    return Err(
                        WorkspaceToolError::Argument("`content` is required.".to_owned()).into(),
                    );
                }
            };
            let mode = match arguments
                .get("mode")
                .and_then(|value| value.as_str())
                .unwrap_or("create")
            {
                "create" => WriteMode::Create,
                "overwrite" => WriteMode::Overwrite,
                "append" => WriteMode::Append,
                other => {
                    return Err(WorkspaceToolError::Argument(format!(
                        "`mode` must be create, overwrite or append, not `{other}`."
                    ))
                    .into());
                }
            };
            if content.len() > budget.write_allowance()? {
                return Err(WorkspaceToolError::Budget(
                    "This run has used its 4 MiB workspace write budget.",
                )
                .into());
            }
            let storage_lock = crate::quotas::lock_storage(state).await;
            let existing_size = state
                .coding_workspaces
                .existing_write_file_size(workspace_id, &path, mode)
                .await
                .map_err(DispatchError::Tool)?;
            let replaced = if mode == WriteMode::Overwrite {
                existing_size.unwrap_or(0)
            } else {
                0
            };
            let _storage_guard = crate::quotas::reserve_storage_locked(
                state,
                storage_lock,
                (content.len() as u64).saturating_add(16 * 1024),
                replaced,
            )
            .await
            .map_err(|refusal| match refusal {
                crate::quotas::StorageQuotaRefusal::Exceeded => WorkspaceToolError::QuotaExceeded,
                crate::quotas::StorageQuotaRefusal::Unavailable
                | crate::quotas::StorageQuotaRefusal::Unbounded => {
                    WorkspaceToolError::QuotaUnavailable
                }
            })?;
            let write = state
                .coding_workspaces
                .write_workspace_file(workspace_id, &path, content.as_bytes(), mode)
                .await
                .map_err(DispatchError::Tool)?;
            budget.written_bytes = budget
                .written_bytes
                .saturating_add(write.bytes_written as usize);
            Ok(serde_json::json!({
                "untrusted": true,
                "tool": name,
                "path": normalize_relative(&path),
                "bytes_written": write.bytes_written,
                "created": write.created,
                "mode": match write.mode {
                    WriteMode::Create => "create",
                    WriteMode::Overwrite => "overwrite",
                    WriteMode::Append => "append",
                },
            }))
        }
        "workspace_edit" => {
            let path = checked_path(&required_string(&arguments, "path")?)?;
            let old = required_string(&arguments, "old")?;
            let new = string_argument(&arguments, "new")?;
            let replace_all = boolean_argument(&arguments, "replace_all")?;
            let remaining = budget.write_allowance()?;
            let storage_lock = crate::quotas::lock_storage(state).await;
            let (existing_size, new_size) = state
                .coding_workspaces
                .preview_workspace_edit_sizes(
                    workspace_id,
                    &path,
                    &old,
                    &new,
                    replace_all,
                    remaining,
                )
                .await
                .map_err(DispatchError::Tool)?;
            let _storage_guard = crate::quotas::reserve_storage_locked(
                state,
                storage_lock,
                new_size.saturating_add(16 * 1024),
                existing_size,
            )
            .await
            .map_err(|refusal| match refusal {
                crate::quotas::StorageQuotaRefusal::Exceeded => WorkspaceToolError::QuotaExceeded,
                crate::quotas::StorageQuotaRefusal::Unavailable
                | crate::quotas::StorageQuotaRefusal::Unbounded => {
                    WorkspaceToolError::QuotaUnavailable
                }
            })?;
            let edit = state
                .coding_workspaces
                .edit_workspace_file(workspace_id, &path, &old, &new, replace_all, remaining)
                .await
                .map_err(DispatchError::Tool)?;
            budget.written_bytes = budget
                .written_bytes
                .saturating_add(edit.bytes_written as usize);
            Ok(serde_json::json!({
                "untrusted": true,
                "tool": name,
                "path": normalize_relative(&path),
                "replacements": edit.replacements,
                "sha256_before": edit.before_sha256,
                "sha256_after": edit.after_sha256,
                "bytes_written": edit.bytes_written,
            }))
        }
        "workspace_search" => {
            let pattern = required_string(&arguments, "pattern")?;
            let literal = boolean_argument(&arguments, "literal")?;
            let glob = arguments
                .get("glob")
                .and_then(|value| value.as_str())
                .map(str::to_owned);
            let max_results = integer_argument(&arguments, "max_results")?
                .map(|value| value as usize)
                .unwrap_or(DEFAULT_SEARCH_RESULTS);
            let search = state
                .coding_workspaces
                .search_workspace_files(
                    workspace_id,
                    &pattern,
                    literal,
                    glob.as_deref(),
                    max_results,
                )
                .await
                .map_err(DispatchError::Tool)?;
            Ok(serde_json::json!({
                "untrusted": true,
                "tool": name,
                "pattern": pattern,
                "matches": search.matches.iter().map(|hit| serde_json::json!({
                    "path": hit.path,
                    "line": hit.line,
                    "excerpt": hit.excerpt,
                })).collect::<Vec<_>>(),
                "truncated": search.truncated,
                "files_scanned": search.files_scanned,
                "files_skipped": search.files_skipped,
            }))
        }
        "workspace_exec" => {
            let request = parse_exec(&arguments)?;
            let allowance = budget.exec_allowance()?;
            if *cancel.borrow() {
                return Err(DispatchError::Cancelled);
            }
            let storage_guard = crate::quotas::reserve_unbounded_storage(state)
                .await
                .map_err(|refusal| match refusal {
                    crate::quotas::StorageQuotaRefusal::Exceeded => {
                        WorkspaceToolError::QuotaExceeded
                    }
                    crate::quotas::StorageQuotaRefusal::Unavailable
                    | crate::quotas::StorageQuotaRefusal::Unbounded => {
                        WorkspaceToolError::QuotaUnavailable
                    }
                })?;
            budget.execs = budget.execs.saturating_add(1);
            let timeout = request.timeout.min(allowance);
            drop(storage_guard);
            let output = state
                .coding_workspaces
                .run_command_once(workspace_id, &request.argv, &request.cwd, timeout, cancel)
                .await
                .map_err(DispatchError::from)?;
            budget.exec_ms = budget.exec_ms.saturating_add(output.elapsed_ms);
            let mut body = serde_json::json!({
                "untrusted": true,
                "tool": name,
                "argv": request.argv,
                "cwd": normalize_relative(&request.cwd),
                "exit_code": output.exit_code,
                "stdout": output.stdout,
                "stderr": output.stderr,
                "timed_out": output.timed_out,
                "truncated": output.truncated,
                "digest": output.digest,
                "elapsed_ms": output.elapsed_ms,
            });
            if output.timed_out {
                body["error"] = serde_json::Value::String("exec_timeout".to_owned());
                body["message"] = serde_json::Value::String(
                    "The command exceeded its timeout and the VM was stopped.".to_owned(),
                );
            }
            Ok(body)
        }
        _ => Err(
            WorkspaceToolError::Unavailable("That workspace tool does not exist.".to_owned())
                .into(),
        ),
    }
}

/// The `ToolActivity` label for one call: the tool name and its first argument,
/// one line, at most 120 characters.
pub(crate) fn activity_label(name: &str, arguments_json: &str) -> String {
    let hint = serde_json::from_str::<serde_json::Value>(arguments_json)
        .ok()
        .and_then(|value| match name {
            "workspace_exec" => value
                .get("argv")
                .and_then(|argv| argv.as_array())
                .map(|argv| {
                    argv.iter()
                        .filter_map(|part| part.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                }),
            "workspace_search" => value
                .get("pattern")
                .and_then(|pattern| pattern.as_str())
                .map(str::to_owned),
            "workspace_list" => value
                .get("path")
                .and_then(|path| path.as_str())
                .map(str::to_owned),
            _ => value
                .get("path")
                .and_then(|path| path.as_str())
                .map(str::to_owned),
        })
        .unwrap_or_default();
    let mut label = String::with_capacity(name.len() + 1 + hint.len());
    label.push_str(name.strip_prefix("workspace_").unwrap_or(name));
    if !hint.trim().is_empty() {
        label.push(' ');
        label.push_str(hint.trim());
    }
    let label: String = label
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
    label.chars().take(MAX_ACTIVITY_CHARS).collect()
}

// ---- shared helpers -------------------------------------------------------

pub(crate) fn path_error(error: PathError) -> WorkspaceToolError {
    match error {
        PathError::NotFound | PathError::NotADirectory => WorkspaceToolError::NotFound,
        PathError::Invalid => {
            WorkspaceToolError::InvalidPath("That workspace path is not valid.".to_owned())
        }
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

#[cfg(all(test, unix))]
mod fd_security_tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn fixture() -> (tempfile::TempDir, std::path::PathBuf, WorkspacePaths) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("root");
        std::fs::create_dir(&root).unwrap();
        let guard = WorkspacePaths::new(root.clone()).unwrap();
        (temp, root, guard)
    }

    #[test]
    fn final_symlinks_are_refused_for_read_write_edit_and_capture_but_list_delete_safely() {
        let (_temp, root, guard) = fixture();
        let outside = root.parent().unwrap().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("secret"), b"outside secret").unwrap();
        symlink(outside.join("secret"), root.join("link")).unwrap();
        std::fs::create_dir(root.join("run")).unwrap();
        symlink(outside.join("secret"), root.join("run/stdout")).unwrap();

        assert!(read_file(&guard, "link", 0, 100).is_err());
        assert!(write_file(&guard, "link", b"overwrite", WriteMode::Overwrite).is_err());
        assert!(edit_file(&guard, "link", "secret", "changed", false, 100).is_err());
        let (captured, present, _) = capture_file(&guard, "run", "stdout");
        assert!(captured.is_empty());
        assert!(!present);

        let (entries, truncated) = list_tree(&guard, "", 1).unwrap();
        assert!(!truncated);
        assert!(
            entries
                .iter()
                .any(|entry| entry["path"] == "link" && entry["kind"] == "symlink")
        );
        assert!(guard.remove_entry("link").is_ok());
        assert!(outside.join("secret").exists());
    }

    #[test]
    fn replaced_components_cannot_redirect_file_tools_or_capture_outside_the_root() {
        let (_temp, root, guard) = fixture();
        let outside = root.parent().unwrap().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("secret.txt"), b"outside-only").unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/file.txt"), b"inside-only").unwrap();
        let (pinned_parent, leaf) = guard.open_parent("sub/file.txt").unwrap();

        std::fs::rename(root.join("sub"), root.join("held")).unwrap();
        symlink(&outside, root.join("sub")).unwrap();

        assert!(read_file(&guard, "sub/file.txt", 0, 100).is_err());
        assert!(write_file(&guard, "sub/file.txt", b"replacement", WriteMode::Overwrite).is_err());
        assert!(edit_file(&guard, "sub/file.txt", "inside", "changed", false, 100).is_err());
        assert!(guard.remove_entry("sub/file.txt").is_err());
        assert!(list_tree(&guard, "sub", 1).is_err());
        let (captured, present, _) = capture_file(&guard, "sub", "secret.txt");
        assert!(captured.is_empty());
        assert!(!present);
        let search = search_files(&guard, "outside-only", true, None, 10).unwrap();
        assert!(search.matches.is_empty());

        let mut pinned = super::super::workspace::open_file_at(&pinned_parent, &leaf).unwrap();
        let mut bytes = Vec::new();
        pinned.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"inside-only");
        write_atomic_at(&pinned_parent, &leaf, b"still-rooted", false).unwrap();
        assert_eq!(
            std::fs::read(root.join("held/file.txt")).unwrap(),
            b"still-rooted"
        );
        assert_eq!(
            std::fs::read(outside.join("secret.txt")).unwrap(),
            b"outside-only"
        );
    }
}
