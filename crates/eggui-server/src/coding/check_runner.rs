//! Runs bot check scripts once in an isolated coding VM.
//!
//! The runner validates workspace-relative paths and returns bounded,
//! sanitized output without exposing host paths or provider credentials.
//!
//! [`WorkspaceSupervisor::run_check_once`]: super::supervisor::WorkspaceSupervisor::run_check_once

use std::{io::Read as _, path::Path, time::Duration};

use eggui_store::CodingWorkspace;
use sha2::{Digest as _, Sha256};

use super::runtime_manager::NetworkMode;
use super::workspace::WorkspacePaths;

use crate::AppState;

/// Workspace-relative directory where the wrapper stores its result.
pub(crate) const CHECK_MARKER_DIR: &str = ".eggui-check";
pub(crate) const CHECK_STDOUT_FILE: &str = "stdout";
pub(crate) const CHECK_STDERR_FILE: &str = "stderr";
pub(crate) const CHECK_EXIT_FILE: &str = "exit";

pub(crate) const CHECK_SCRIPT_DIR: &str = "checks";
pub(crate) const CHECK_SCRIPT_SUFFIX: &str = ".sh";
pub(crate) const PYTHON_SCRIPT_SUFFIX: &str = ".py";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckLanguage {
    Sh,
    Python,
}

impl CheckLanguage {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "sh" => Some(Self::Sh),
            "python" => Some(Self::Python),
            _ => None,
        }
    }

    pub(crate) fn suffix(self) -> &'static str {
        match self {
            Self::Sh => CHECK_SCRIPT_SUFFIX,
            Self::Python => PYTHON_SCRIPT_SUFFIX,
        }
    }

    pub(crate) fn as_stored(self) -> &'static str {
        match self {
            Self::Sh => "sh",
            Self::Python => "python",
        }
    }
}

/// Maximum bytes read from each output stream and the exit-status file.
pub(crate) const MAX_STDOUT_BYTES: usize = 64 * 1024;
pub(crate) const MAX_STDERR_BYTES: usize = 64 * 1024;
pub(crate) const MAX_EXIT_BYTES: usize = 16;
const MAX_SCRIPT_PATH_CHARS: usize = 512;
const MAX_FIXTURE_SCRIPT_BYTES: usize = 32 * 1024;
#[cfg(any(test, feature = "test-fixtures"))]
const FIXTURE_ENV: &str = "EGGUI_TEST_CHECK_RUNNER";
#[cfg(any(test, feature = "test-fixtures"))]
const FIXTURE_VALUE: &str = "fixture";
/// The generated program driver the harness runs (`bots::program::driver_path`)
/// and the owner's script suffix beside it.
#[cfg(any(test, feature = "test-fixtures"))]
const FIXTURE_DRIVER_SUFFIX: &str = ".driver.py";
#[cfg(any(test, feature = "test-fixtures"))]
const FIXTURE_SCRIPT_SUFFIX: &str = ".py";

/// Bounded result of one check run; it contains no host paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckRunOutput {
    /// Wrapper exit status, falling back to the helper status; `-1` if unknown.
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    /// SHA-256 of bounded stdout, a NUL byte, and bounded stderr.
    pub digest: String,
}

/// Why a check run did not produce a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CheckRunError {
    /// No VM started; retry on a later pass.
    Busy,
    RuntimeUnavailable,
    /// Bounded, path-free diagnostic.
    Failed(String),
}

impl CheckRunError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Busy => "workspace_busy",
            Self::RuntimeUnavailable => "runtime_unavailable",
            Self::Failed(_) => "check_failed",
        }
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Self::Busy => "The check workspace is busy.".to_owned(),
            Self::RuntimeUnavailable => "The coding runtime is not available.".to_owned(),
            Self::Failed(message) => message.clone(),
        }
    }
}

/// Run a validated script and return its bounded result.
pub(crate) async fn run(
    state: &AppState,
    workspace: &CodingWorkspace,
    script_relative: &str,
    language: &str,
    network: &str,
    timeout: Duration,
) -> Result<CheckRunOutput, CheckRunError> {
    let language = CheckLanguage::parse(language).ok_or_else(invalid_script_language)?;
    let network = parse_network_mode(network)?;
    validate_script_path(script_relative, language)?;
    // Test builds may use a fixture; production always starts the VM.
    #[cfg(any(test, feature = "test-fixtures"))]
    if fixture_selected(std::env::var(FIXTURE_ENV).ok().as_deref()) {
        return run_fixture(workspace, script_relative, timeout).await;
    }
    state
        .coding_workspaces
        .run_check_once(workspace, script_relative, language, network, timeout)
        .await
}

/// True only when fixture support is compiled and explicitly selected.
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) fn fixture_selected(value: Option<&str>) -> bool {
    fixture_selected_with(cfg!(any(test, feature = "test-fixtures")), value)
}

/// Pure fixture-selection rule for tests.
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) fn fixture_selected_with(fixtures_compiled: bool, value: Option<&str>) -> bool {
    fixtures_compiled && value.map(str::trim) == Some(FIXTURE_VALUE)
}

/// The one script path shape a check may use: `checks/<name>.<language suffix>`,
/// one normal component below the workspace root, never absolute or `..`.
pub(crate) fn validate_script_path(
    script_relative: &str,
    language: CheckLanguage,
) -> Result<(), CheckRunError> {
    if script_relative.is_empty()
        || script_relative.chars().count() > MAX_SCRIPT_PATH_CHARS
        || script_relative.contains('\0')
        || script_relative.starts_with('/')
        || Path::new(script_relative).is_absolute()
    {
        return Err(invalid_script_path());
    }
    // Exactly two segments: `checks` and one file name. `..`, `.`, a nested
    // directory and anything else is refused here, not in the guest.
    let mut segments = script_relative.split('/');
    let (Some(dir), Some(name), None) = (segments.next(), segments.next(), segments.next()) else {
        return Err(invalid_script_path());
    };
    if dir != CHECK_SCRIPT_DIR || name.is_empty() || name == "." || name == ".." {
        return Err(invalid_script_path());
    }
    let Some(stem) = name.strip_suffix(language.suffix()) else {
        return Err(invalid_script_path());
    };
    if stem.is_empty() || stem == "." || stem == ".." {
        return Err(invalid_script_path());
    }
    // The wrapper passes the path to `/bin/sh`; a conservative name alphabet
    // keeps a shell metacharacter out of the command even though the store
    // derives the path from a server-generated id.
    if !stem
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'))
    {
        return Err(invalid_script_path());
    }
    Ok(())
}

/// Captures output and exit status under `/workspace` before the VM stops.
pub(crate) fn check_wrapper(script_relative: &str, language: CheckLanguage) -> String {
    let runner = match language {
        CheckLanguage::Sh => "/bin/sh -lc",
        CheckLanguage::Python => "python3 -I",
    };
    format!(
        "mkdir -p /workspace/{dir} && cd /workspace && {runner} {script} > {dir}/{stdout} 2> {dir}/{stderr}; code=$?; printf '%s' \"$code\" > {dir}/{exit}; exit \"$code\"",
        dir = CHECK_MARKER_DIR,
        runner = runner,
        script = script_relative,
        stdout = CHECK_STDOUT_FILE,
        stderr = CHECK_STDERR_FILE,
        exit = CHECK_EXIT_FILE,
    )
}

/// Read the wrapper's marker directory under a workspace root. Every file is
/// bounded; missing files read as empty and the helper status is the fallback.
pub(crate) fn read_check_output(
    root: &Path,
    helper_status: Option<i32>,
    timed_out: bool,
) -> CheckRunOutput {
    let stdout = read_marker(root, CHECK_STDOUT_FILE, MAX_STDOUT_BYTES);
    let stderr = read_marker(root, CHECK_STDERR_FILE, MAX_STDERR_BYTES);
    let exit = read_marker(root, CHECK_EXIT_FILE, MAX_EXIT_BYTES);
    CheckRunOutput {
        exit_code: parse_exit_code(&exit).or(helper_status).unwrap_or(-1),
        stdout: sanitize(&stdout, MAX_STDOUT_BYTES),
        stderr: sanitize(&stderr, MAX_STDERR_BYTES),
        timed_out,
        digest: output_digest(&stdout, &stderr),
    }
}

/// The stable digest of one run: the raw bounded stdout, a NUL separator, and
/// the raw bounded stderr.
pub(crate) fn output_digest(stdout: &[u8], stderr: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(stdout);
    hasher.update([0u8]);
    hasher.update(stderr);
    format!("{:x}", hasher.finalize())
}

fn parse_network_mode(network: &str) -> Result<NetworkMode, CheckRunError> {
    match network {
        "none" => Ok(NetworkMode::None),
        "nat" => Ok(NetworkMode::Nat),
        _ => Err(CheckRunError::Failed(
            "The check network mode is invalid.".to_owned(),
        )),
    }
}

fn invalid_script_language() -> CheckRunError {
    CheckRunError::Failed("The check language is invalid.".to_owned())
}

fn invalid_script_path() -> CheckRunError {
    CheckRunError::Failed("The check script path is invalid.".to_owned())
}

fn read_marker(root: &Path, name: &str, limit: usize) -> Vec<u8> {
    read_workspace_file(root, &format!("{CHECK_MARKER_DIR}/{name}"), limit)
}

#[cfg(unix)]
fn read_workspace_file(root: &Path, relative: &str, limit: usize) -> Vec<u8> {
    let Ok(paths) = WorkspacePaths::new(root.to_path_buf()) else {
        return Vec::new();
    };
    let Ok(file) = paths.open_file(relative) else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    let mut reader = file.take(limit as u64);
    let _ = reader.read_to_end(&mut bytes);
    bytes
}

#[cfg(not(unix))]
fn read_workspace_file(root: &Path, relative: &str, limit: usize) -> Vec<u8> {
    let Ok(file) = std::fs::File::open(root.join(relative)) else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    let mut reader = file.take(limit as u64);
    let _ = reader.read_to_end(&mut bytes);
    bytes
}

fn parse_exit_code(bytes: &[u8]) -> Option<i32> {
    std::str::from_utf8(bytes).ok()?.trim().parse().ok()
}

/// Keep printable text and newlines/tabs; drop every other control character
/// (escape sequences, carriage returns, NUL) and bound the length.
fn sanitize(bytes: &[u8], limit: usize) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .filter(|character| *character == '\n' || *character == '\t' || !character.is_control())
        .take(limit)
        .collect()
}

/// Runs the deterministic test fixture without starting a VM.
#[cfg(any(test, feature = "test-fixtures"))]
async fn run_fixture(
    workspace: &CodingWorkspace,
    script_relative: &str,
    timeout: Duration,
) -> Result<CheckRunOutput, CheckRunError> {
    let script = fixture_script_text(Path::new(&workspace.root_path), script_relative);
    if script.contains("sleep") {
        tokio::time::sleep(Duration::from_secs(1).min(timeout)).await;
    }
    Ok(fixture_output(&script))
}

/// Returns a stable fixture result, failing scripts that contain `exit 1`.
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) fn fixture_output(script: &str) -> CheckRunOutput {
    let script = script.trim();
    let exit_code = if script.lines().any(|line| line.trim() == "exit 1") {
        1
    } else {
        0
    };
    let stdout = sanitize(format!("fixture: {script}").as_bytes(), MAX_STDOUT_BYTES);
    let digest = output_digest(stdout.as_bytes(), &[]);
    CheckRunOutput {
        exit_code,
        stdout,
        stderr: String::new(),
        timed_out: false,
        digest,
    }
}

#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) fn fixture_script_text(root: &Path, script_relative: &str) -> String {
    // A Python check runs as a program, so the runner is handed the generated
    // driver beside the owner's script. The fixture stands in for the script the
    // owner wrote, never for the harness.
    if let Some(owner) = owner_script_of_driver(script_relative) {
        let owner_script = read_workspace_file(root, &owner, MAX_FIXTURE_SCRIPT_BYTES);
        if !owner_script.is_empty() {
            return String::from_utf8_lossy(&owner_script).into_owned();
        }
    }
    let script = read_workspace_file(root, script_relative, MAX_FIXTURE_SCRIPT_BYTES);
    if script.is_empty() {
        return script_relative.to_owned();
    }
    String::from_utf8_lossy(&script).into_owned()
}

/// The owner's script behind a generated driver: `checks/<stem>.driver.py` →
/// `checks/<stem>.py` (`bots::program::driver_path` names the driver). Any
/// other shape, including the owner's own path, is `None`.
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) fn owner_script_of_driver(script_relative: &str) -> Option<String> {
    let (directory, name) = script_relative.split_once('/')?;
    let stem = name.strip_suffix(FIXTURE_DRIVER_SUFFIX)?;
    if directory.is_empty() || stem.is_empty() {
        return None;
    }
    Some(format!("{directory}/{stem}{FIXTURE_SCRIPT_SUFFIX}"))
}
