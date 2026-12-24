//! The versioned `eggui-vm` runtime manager.
//!
//! The manager owns the runtime directory, the pinned manifest, install and
//! rollback, the helper probe, and the single place that spawns a helper. It
//! never invokes Apple's `container`, never installs a launchd service and
//! never needs administrator rights: the helper is an ordinary signed child
//! process under the user's data directory.

use std::{
    collections::{HashSet, VecDeque},
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tokio::{
    io::AsyncReadExt as _,
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{Mutex, Notify},
};
use tracing::{debug, warn};

/// The Containerization commit the helper is built against. The runtime refuses
/// to report `ready` when the helper reports a different commit.
pub const CONTAINERIZATION_COMMIT: &str = "7723232d1832e059f2a092bc3377f844ec7b3803";

/// The single line the helper writes to stderr once the guest process started.
pub const READY_MARKER: &str = "eggui-vm: ready";

const CURRENT_FILE: &str = "current";
const MANIFEST_FILE: &str = "manifest.json";
const HELPER_FILE: &str = "eggui-vm";
const KERNEL_FILE: &str = "kernel";
const INITFS_FILE: &str = "initfs.json";
const PROBE_TTL: Duration = Duration::from_secs(30);
const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
const STDOUT_RING_BYTES: usize = 64 * 1024;
/// The most `--env` entries one run may supply. Mirrors the helper.
pub const MAX_ENV_ENTRIES: usize = 32;
/// The most total `NAME=VALUE` bytes one run may supply. Mirrors the helper.
pub const MAX_ENV_BYTES: usize = 4096;
const MAX_KERNEL_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;
const KERNEL_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
#[cfg(not(test))]
const KERNEL_TOTAL_TIMEOUT: Duration = Duration::from_secs(45);
#[cfg(test)]
const KERNEL_TOTAL_TIMEOUT: Duration = Duration::from_millis(250);

/// A pinned kernel artifact.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KernelPin {
    pub url: String,
    pub archive_sha256: String,
    pub member: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub version: String,
    pub license: String,
    pub source_url: String,
}

/// A pinned initfs image. The helper pulls it by reference; EggUI never ships it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InitfsPin {
    pub reference: String,
    pub digest: String,
    pub version: String,
    pub license: String,
    pub source_url: String,
}

/// The runtime manifest: what a version directory contains and where it came from.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeManifest {
    pub format_version: u32,
    pub helper_version: String,
    pub containerization_commit: String,
    pub kernel: KernelPin,
    pub initfs: InitfsPin,
}

/// Persisted next to the manifest so a version can be audited after install.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct InstalledRecord {
    manifest: RuntimeManifest,
    installed_at_ms: i64,
    helper_sha256: String,
    helper_signed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupState {
    Unsupported,
    NotInstalled,
    Verifying,
    Ready,
    Updating,
    Error,
}

impl SetupState {
    fn is_busy(self) -> bool {
        matches!(self, Self::Verifying | Self::Updating)
    }
}

/// Guest networking for one helper. There is no inbound publishing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkMode {
    Nat,
    None,
}

impl NetworkMode {
    fn as_arg(self) -> &'static str {
        match self {
            Self::Nat => "nat",
            Self::None => "none",
        }
    }
}

/// One issue reported by the helper probe or the manager.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeIssue {
    pub code: String,
    pub message: String,
}

/// The helper's `probe --json` payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeReport {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub host_arch: String,
    #[serde(default)]
    pub os_version: String,
    #[serde(default)]
    pub virtualization_supported: bool,
    #[serde(default)]
    pub entitlement_present: bool,
    #[serde(default)]
    pub kernel_present: bool,
    #[serde(default)]
    pub initfs_present: bool,
    #[serde(default)]
    pub image_store_ok: bool,
    #[serde(default)]
    pub helper_version: String,
    #[serde(default)]
    pub containerization_commit: String,
    #[serde(default)]
    pub errors: Vec<RuntimeIssue>,
}

/// What `GET /api/v1/coding/runtime` returns. It never carries a host path.
#[derive(Debug, Clone, Serialize)]
pub struct RuntimeStatus {
    pub supported: bool,
    pub setup_state: &'static str,
    pub helper_version: Option<String>,
    pub containerization_commit: Option<String>,
    pub kernel_version: Option<String>,
    pub initfs_version: Option<String>,
    pub image_store_ok: bool,
    pub active_helpers: usize,
    pub bytes: u64,
    pub current: Option<String>,
    pub versions: Vec<String>,
    pub issues: Vec<RuntimeIssue>,
    pub last_error: Option<String>,
    pub os_version: String,
}

impl RuntimeStatus {
    fn unsupported() -> Self {
        Self {
            supported: false,
            setup_state: "unsupported",
            helper_version: None,
            containerization_commit: None,
            kernel_version: None,
            initfs_version: None,
            image_store_ok: false,
            active_helpers: 0,
            bytes: 0,
            current: None,
            versions: Vec::new(),
            issues: vec![RuntimeIssue {
                code: "runtime_unsupported_host".into(),
                message: "Coding runs in a local Linux VM and needs macOS 26 on Apple silicon."
                    .into(),
            }],
            last_error: None,
            os_version: std::env::consts::OS.to_string(),
        }
    }
}

/// Everything the helper needs for one VM. Built from a workspace row, it
/// carries `seed_dir` so CodeGG can read its config outside `/workspace` and
/// `env` for the guest environment.
#[derive(Debug, Clone)]
pub struct RunSpec {
    pub image: String,
    /// The digest the image must resolve to. The helper verifies it after
    /// resolving the reference and refuses to boot on a mismatch (exit 66).
    /// `None` for the qualification image.
    pub image_digest: Option<String>,
    pub workspace_root: PathBuf,
    pub home: PathBuf,
    pub home_size_mb: u64,
    pub seed_dir: Option<PathBuf>,
    pub cpus: u32,
    pub memory_mb: u64,
    pub rootfs_size_mb: u64,
    pub network: NetworkMode,
    pub user: String,
    /// Guest environment as `(name, value)` pairs. Empty reproduces the image
    /// default exactly. Values are configuration, never secrets: argv is
    /// visible to `ps` and no value is logged or reported.
    pub env: Vec<(String, String)>,
    pub command: Vec<String>,
}

impl RunSpec {
    fn arguments(&self, version_dir: &Path, image_store: &Path) -> Vec<String> {
        let mut args = vec![
            "run".to_owned(),
            "--image".to_owned(),
            self.image.clone(),
            "--image-store".to_owned(),
            image_store.display().to_string(),
            "--kernel".to_owned(),
            version_dir.join(KERNEL_FILE).display().to_string(),
            "--initfs".to_owned(),
            read_initfs_reference(version_dir),
            "--workspace".to_owned(),
            self.workspace_root.display().to_string(),
            "--home".to_owned(),
            self.home.display().to_string(),
            "--home-size-mb".to_owned(),
            self.home_size_mb.to_string(),
            "--cpus".to_owned(),
            self.cpus.to_string(),
            "--memory-mb".to_owned(),
            self.memory_mb.to_string(),
            "--rootfs-size-mb".to_owned(),
            self.rootfs_size_mb.to_string(),
            "--network".to_owned(),
            self.network.as_arg().to_owned(),
            "--user".to_owned(),
            self.user.clone(),
        ];
        if let Some(seed) = self.seed_dir.as_ref() {
            args.push("--seed-dir".to_owned());
            args.push(seed.display().to_string());
        }
        // The helper resolves the reference in its own store and verifies the
        // digest before any boot, so a tagged reference is safe and the store's
        // exact-reference lookup still finds it.
        if let Some(digest) = self.image_digest.as_ref() {
            args.push("--image-digest".to_owned());
            args.push(digest.clone());
        }
        // One `--env NAME=VALUE` argv pair per entry, after every other flag and
        // before the guest command. Never a shell string: a value may contain
        // spaces, `=` or shell metacharacters.
        for (name, value) in &self.env {
            args.push("--env".to_owned());
            args.push(format!("{name}={value}"));
        }
        args.push("--".to_owned());
        args.extend(self.command.iter().cloned());
        args
    }

    /// Mirror of the helper's `--env` validation so a bad entry fails here with
    /// `runtime_start_failed` before any VM work. Messages name the variable and
    /// never its value.
    fn validate_env(&self) -> Result<(), RuntimeError> {
        if self.env.len() > MAX_ENV_ENTRIES {
            return Err(RuntimeError::StartFailed(format!(
                "the coding VM environment has more than {MAX_ENV_ENTRIES} entries"
            )));
        }
        let mut seen = HashSet::new();
        let mut bytes = 0usize;
        for (name, value) in &self.env {
            if !valid_env_name(name) {
                return Err(RuntimeError::StartFailed(format!(
                    "the environment variable name '{name}' is not valid"
                )));
            }
            if value.contains('\0') || value.contains('\n') {
                return Err(RuntimeError::StartFailed(format!(
                    "the value of environment variable '{name}' contains a NUL byte or a newline"
                )));
            }
            if !seen.insert(name.as_str()) {
                return Err(RuntimeError::StartFailed(format!(
                    "the environment variable '{name}' is set more than once"
                )));
            }
            bytes = bytes.saturating_add(name.len() + 1 + value.len());
            if bytes > MAX_ENV_BYTES {
                return Err(RuntimeError::StartFailed(format!(
                    "the coding VM environment exceeds its {MAX_ENV_BYTES}-byte budget"
                )));
            }
        }
        Ok(())
    }
}

/// `[A-Za-z_][A-Za-z0-9_]*`, the helper's guest-name rule.
fn valid_env_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    match bytes.next() {
        Some(first) if first.is_ascii_alphabetic() || first == b'_' => {}
        _ => return false,
    }
    bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn read_initfs_reference(version_dir: &Path) -> String {
    std::fs::read_to_string(version_dir.join(INITFS_FILE))
        .ok()
        .and_then(|raw| serde_json::from_str::<InitfsPin>(&raw).ok())
        .map(|pin| pin.reference)
        .unwrap_or_default()
}

/// Why a manager operation failed. Routes map these to stable status codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeError {
    Unsupported,
    Busy,
    NotInstalled,
    ManifestInvalid(String),
    DigestMismatch(String),
    InstallFailed(String),
    StartFailed(String),
    UnknownVersion(String),
}

impl RuntimeError {
    /// The stable wire code. Never includes a host path.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unsupported => "runtime_unsupported_host",
            Self::Busy => "runtime_busy",
            Self::NotInstalled => "runtime_not_ready",
            Self::ManifestInvalid(_) => "runtime_manifest_invalid",
            Self::DigestMismatch(_) => "runtime_digest_mismatch",
            Self::InstallFailed(_) => "runtime_install_failed",
            Self::StartFailed(_) => "runtime_start_failed",
            Self::UnknownVersion(_) => "runtime_unknown_version",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Unsupported => "Coding needs macOS 26 on Apple silicon.".to_string(),
            Self::Busy => "The runtime is already being set up or updated.".to_string(),
            Self::NotInstalled => "The coding runtime is not installed yet.".to_string(),
            Self::ManifestInvalid(detail) => format!("The runtime manifest is invalid: {detail}"),
            Self::DigestMismatch(detail) => {
                format!("A runtime artifact did not match its pinned digest: {detail}")
            }
            Self::InstallFailed(detail) => format!("The runtime could not be installed: {detail}"),
            Self::StartFailed(detail) => format!("The coding VM could not be started: {detail}"),
            Self::UnknownVersion(version) => {
                format!("Runtime version {version} is not installed.")
            }
        }
    }
}

struct Phase {
    state: SetupState,
    last_error: Option<String>,
    issues: Vec<RuntimeIssue>,
}

struct Inner {
    root: PathBuf,
    supported: bool,
    os_version: String,
    phase: Mutex<Phase>,
    active_helpers: AtomicUsize,
    probe: StdMutex<Option<(Instant, ProbeReport)>>,
}

impl Inner {
    fn version_dir(&self, version: &str) -> PathBuf {
        self.root.join("versions").join(version)
    }

    fn image_store(&self) -> PathBuf {
        self.root.join("images")
    }

    /// The version the `current` pointer selects, if it is installed.
    fn current_version(&self) -> Option<String> {
        let raw = std::fs::read_to_string(self.root.join(CURRENT_FILE)).ok()?;
        let version = raw.trim().to_owned();
        if version.is_empty() {
            return None;
        }
        self.version_dir(&version).is_dir().then_some(version)
    }

    fn installed_manifest(&self, version: &str) -> Option<InstalledRecord> {
        let raw = std::fs::read_to_string(self.version_dir(version).join(MANIFEST_FILE)).ok()?;
        serde_json::from_str(&raw).ok()
    }
}

async fn verify_installed_helper(inner: &Inner, version: &str) -> Result<PathBuf, RuntimeError> {
    let record = inner.installed_manifest(version).ok_or_else(|| {
        RuntimeError::ManifestInvalid("the installed record is missing or invalid".into())
    })?;
    if record.manifest.helper_version != version
        || record.helper_sha256.len() != 64
        || !record
            .helper_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(RuntimeError::ManifestInvalid(
            "the installed helper record is inconsistent".into(),
        ));
    }
    let helper = inner.version_dir(version).join(HELPER_FILE);
    let metadata = std::fs::symlink_metadata(&helper)
        .map_err(|_| RuntimeError::ManifestInvalid("the installed helper is missing".into()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(RuntimeError::ManifestInvalid(
            "the installed helper is not a regular file".into(),
        ));
    }
    if sha256_file(&helper)? != record.helper_sha256 {
        return Err(RuntimeError::DigestMismatch("installed helper".into()));
    }
    if record.helper_signed && !verify_signature(&helper).await {
        return Err(RuntimeError::ManifestInvalid(
            "the installed helper signature could not be verified".into(),
        ));
    }
    Ok(helper)
}

/// A temporary path removed unless its contents are atomically moved away.
struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct RemoveDirectoryOnDrop(PathBuf);

impl Drop for RemoveDirectoryOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The coding runtime manager. Cheap to clone; all state is shared.
#[derive(Clone)]
pub struct RuntimeManager {
    inner: Arc<Inner>,
}

impl RuntimeManager {
    /// Resolve the runtime root. `EGGUI_CODING_RUNTIME_DIR` wins so development
    /// and tests can point at an already prepared runtime without downloading.
    pub fn new(data_dir: &Path) -> Self {
        let root = std::env::var_os("EGGUI_CODING_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("coding").join("runtime"));
        let supported = host_is_supported();
        let state = if supported {
            SetupState::NotInstalled
        } else {
            SetupState::Unsupported
        };
        let manager = Self {
            inner: Arc::new(Inner {
                root,
                supported,
                os_version: host_os_version(),
                phase: Mutex::new(Phase {
                    state,
                    last_error: None,
                    issues: Vec::new(),
                }),
                active_helpers: AtomicUsize::new(0),
                probe: StdMutex::new(None),
            }),
        };
        manager.refresh_initial_state();
        manager
    }

    /// True when the image store already holds `reference` at `digest`.
    ///
    /// The tool is advertised only for an image that can actually be booted, so
    /// a pinned constant alone is not enough: the store must contain that exact
    /// digest. A missing or unreadable `state.json` is "not present" rather than
    /// an error, because the caller only uses this to decide availability.
    pub fn image_present(&self, reference: &str, digest: &str) -> bool {
        let state = self.inner.image_store().join("state.json");
        let Ok(text) = std::fs::read_to_string(state) else {
            return false;
        };
        let Ok(entries) = serde_json::from_str::<serde_json::Value>(&text) else {
            return false;
        };
        entries
            .get(reference)
            .and_then(|entry| entry.get("digest"))
            .and_then(serde_json::Value::as_str)
            .is_some_and(|found| found == digest)
    }

    /// A manager rooted at an explicit directory, bypassing the environment.
    pub fn at(root: PathBuf) -> Self {
        Self::with_support(root, host_is_supported())
    }

    #[cfg(test)]
    pub(crate) fn for_tests(root: PathBuf) -> Self {
        Self::with_support(root, true)
    }

    fn with_support(root: PathBuf, supported: bool) -> Self {
        let manager = Self {
            inner: Arc::new(Inner {
                root,
                supported,
                os_version: host_os_version(),
                phase: Mutex::new(Phase {
                    state: if supported {
                        SetupState::NotInstalled
                    } else {
                        SetupState::Unsupported
                    },
                    last_error: None,
                    issues: Vec::new(),
                }),
                active_helpers: AtomicUsize::new(0),
                probe: StdMutex::new(None),
            }),
        };
        manager.refresh_initial_state();
        manager
    }

    fn refresh_initial_state(&self) {
        if !self.inner.supported {
            return;
        }
        if self.inner.current_version().is_some() {
            // A version directory exists, so the honest state is "not verified
            // yet" rather than "ready": `setup` re-verifies and probes.
            let mut phase = self.inner.phase.try_lock();
            if let Ok(phase) = phase.as_mut() {
                phase.state = SetupState::NotInstalled;
            }
        }
    }

    pub fn supported(&self) -> bool {
        self.inner.supported
    }

    pub fn active_helpers(&self) -> usize {
        self.inner.active_helpers.load(Ordering::SeqCst)
    }

    /// The cheap, file-only view. Used by the settings payload.
    pub async fn status(&self) -> RuntimeStatus {
        if !self.inner.supported {
            return RuntimeStatus::unsupported();
        }
        let (state, last_error, issues) = {
            let phase = self.inner.phase.lock().await;
            (phase.state, phase.last_error.clone(), phase.issues.clone())
        };
        let current = self.inner.current_version();
        let versions = self.versions();
        let record = current
            .as_deref()
            .and_then(|version| self.inner.installed_manifest(version));
        RuntimeStatus {
            supported: true,
            setup_state: state_name(state),
            helper_version: record.as_ref().map(|r| r.manifest.helper_version.clone()),
            containerization_commit: record
                .as_ref()
                .map(|r| r.manifest.containerization_commit.clone()),
            kernel_version: record.as_ref().map(|r| r.manifest.kernel.version.clone()),
            initfs_version: record.as_ref().map(|r| r.manifest.initfs.version.clone()),
            image_store_ok: self.inner.image_store().is_dir(),
            active_helpers: self.active_helpers(),
            bytes: directory_bytes(&self.inner.root, 3),
            current,
            versions,
            issues,
            last_error,
            os_version: self.inner.os_version.clone(),
        }
    }

    /// Installed version directories, newest name last.
    pub fn versions(&self) -> Vec<String> {
        let mut versions = std::fs::read_dir(self.inner.root.join("versions"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.path().join(MANIFEST_FILE).is_file())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect::<Vec<_>>();
        versions.sort();
        versions
    }

    /// The probe result if it is still fresh, otherwise `None`.
    fn cached_probe(&self) -> Option<ProbeReport> {
        let guard = self.inner.probe.lock().ok()?;
        guard
            .as_ref()
            .filter(|(at, _)| at.elapsed() < PROBE_TTL)
            .map(|(_, report)| report.clone())
    }

    /// Start a single-flight install and verification. Returns immediately; the
    /// caller polls [`Self::status`].
    pub async fn begin_setup(&self) -> Result<RuntimeStatus, RuntimeError> {
        if !self.inner.supported {
            return Err(RuntimeError::Unsupported);
        }
        {
            let mut phase = self.inner.phase.lock().await;
            if phase.state.is_busy() {
                return Err(RuntimeError::Busy);
            }
            phase.state = SetupState::Updating;
            phase.last_error = None;
            phase.issues.clear();
        }
        let manager = self.clone();
        tokio::spawn(async move {
            manager.install_and_probe().await;
        });
        Ok(self.status().await)
    }

    async fn install_and_probe(&self) {
        match self.install().await {
            Ok(()) => match self.probe().await {
                Ok(report) => {
                    let ok = report.ok && !report.errors.iter().any(|issue| issue.code.is_empty());
                    let mut phase = self.inner.phase.lock().await;
                    if ok {
                        phase.state = SetupState::Ready;
                        phase.last_error = None;
                        phase.issues = report.errors.clone();
                        if let Ok(mut cache) = self.inner.probe.lock() {
                            *cache = Some((Instant::now(), report));
                        }
                    } else {
                        phase.state = SetupState::Error;
                        phase.issues = report.errors.clone();
                        phase.last_error = Some(if report.errors.is_empty() {
                            "The runtime probe did not report success.".to_string()
                        } else {
                            report.errors[0].message.clone()
                        });
                    }
                }
                Err(error) => {
                    let mut phase = self.inner.phase.lock().await;
                    phase.state = SetupState::Error;
                    phase.last_error = Some(error.message());
                    warn!(code = error.code(), "coding runtime probe failed");
                }
            },
            Err(error) => {
                let mut phase = self.inner.phase.lock().await;
                phase.state = SetupState::Error;
                phase.last_error = Some(error.message());
                warn!(code = error.code(), "coding runtime install failed");
            }
        }
    }

    /// Verify and install the pinned runtime, then select it atomically.
    pub async fn install(&self) -> Result<(), RuntimeError> {
        self.install_manifest(
            crate::coding::default_manifest(),
            helper_source_path(),
            kernel_source_path(),
        )
        .await
    }

    /// Install an explicit manifest from explicit artifact sources.
    ///
    /// Artifact discovery belongs to the caller so the install itself is
    /// testable without the environment or the network: `None` means "download
    /// the pinned artifact".
    pub async fn install_manifest(
        &self,
        manifest: RuntimeManifest,
        helper_source: Option<PathBuf>,
        kernel_source: Option<PathBuf>,
    ) -> Result<(), RuntimeError> {
        if manifest.format_version != 1 {
            return Err(RuntimeError::ManifestInvalid(
                "unsupported format_version".into(),
            ));
        }
        let version = manifest.helper_version.clone();
        let version_dir = self.inner.version_dir(&version);
        if version_dir.join(MANIFEST_FILE).is_file() && version_dir.join(HELPER_FILE).is_file() {
            self.select(&version)?;
            return Ok(());
        }

        let staging = self
            .inner
            .root
            .join("tmp")
            .join(format!("install-{version}-{}", now_ms()));
        std::fs::create_dir_all(&staging).map_err(io_failure)?;
        let _staging_cleanup = RemoveDirectoryOnDrop(staging.clone());

        let helper = helper_source.ok_or_else(|| {
            RuntimeError::InstallFailed(
                "no eggui-vm helper artifact was found to install".to_string(),
            )
        })?;
        std::fs::copy(&helper, staging.join(HELPER_FILE)).map_err(io_failure)?;
        let helper_sha256 = sha256_file(&staging.join(HELPER_FILE))?;
        let helper_signed = verify_signature(&staging.join(HELPER_FILE)).await;

        match kernel_source {
            Some(kernel) => {
                let actual = sha256_file(&kernel)?;
                if actual != manifest.kernel.sha256 {
                    return Err(RuntimeError::DigestMismatch("kernel".into()));
                }
                std::fs::copy(&kernel, staging.join(KERNEL_FILE)).map_err(io_failure)?;
            }
            None => {
                fetch_kernel(&manifest.kernel, &staging.join(KERNEL_FILE)).await?;
            }
        }
        // Re-verify what actually landed in staging, not what we copied.
        if sha256_file(&staging.join(KERNEL_FILE))? != manifest.kernel.sha256 {
            return Err(RuntimeError::DigestMismatch("kernel".into()));
        }

        let initfs_json = serde_json::to_vec_pretty(&manifest.initfs)
            .map_err(|error| RuntimeError::ManifestInvalid(error.to_string()))?;
        std::fs::write(staging.join(INITFS_FILE), initfs_json).map_err(io_failure)?;

        let record = InstalledRecord {
            manifest,
            installed_at_ms: now_ms(),
            helper_sha256,
            helper_signed,
        };
        let manifest_json = serde_json::to_vec_pretty(&record)
            .map_err(|error| RuntimeError::ManifestInvalid(error.to_string()))?;
        std::fs::write(staging.join(MANIFEST_FILE), manifest_json).map_err(io_failure)?;
        fsync_dir(&staging).await;

        std::fs::create_dir_all(self.inner.root.join("versions")).map_err(io_failure)?;
        std::fs::create_dir_all(self.inner.image_store()).map_err(io_failure)?;
        if version_dir.exists() {
            std::fs::remove_dir_all(&version_dir).map_err(io_failure)?;
        }
        std::fs::rename(&staging, &version_dir).map_err(io_failure)?;
        let _ = std::fs::remove_dir(&staging);

        self.select(&version)?;
        Ok(())
    }

    fn select(&self, version: &str) -> Result<(), RuntimeError> {
        let version_dir = self.inner.version_dir(version);
        if !version_dir.join(MANIFEST_FILE).is_file() {
            return Err(RuntimeError::UnknownVersion(version.to_owned()));
        }
        std::fs::create_dir_all(&self.inner.root).map_err(io_failure)?;
        let temporary = self
            .inner
            .root
            .join(format!(".{CURRENT_FILE}.{}.tmp", now_ms()));
        std::fs::write(&temporary, format!("{version}\n")).map_err(io_failure)?;
        std::fs::rename(&temporary, self.inner.root.join(CURRENT_FILE)).map_err(io_failure)?;
        Ok(())
    }

    /// True when the current version directory holds both the manifest and the
    /// helper. Boot restore keys on this: a partial or missing runtime is left
    /// for the owner's Setup click, because installing may need the network.
    fn has_installed_runtime(&self) -> bool {
        let Some(version) = self.inner.current_version() else {
            return false;
        };
        let dir = self.inner.version_dir(&version);
        dir.join(MANIFEST_FILE).is_file() && dir.join(HELPER_FILE).is_file()
    }

    /// Verify and probe an installed runtime without reinstalling anything.
    ///
    /// Called once at boot so a restart does not silently disable coding until
    /// the owner clicks Setup. It never downloads: with the manifest and helper
    /// present, `install` selects the version and returns, and the probe is
    /// local. Returns true when the runtime is ready afterwards.
    pub async fn restore_installed(&self) -> bool {
        if !self.inner.supported || !self.has_installed_runtime() {
            return false;
        }
        self.install_and_probe().await;
        self.status().await.setup_state == "ready"
    }

    /// Run the helper's `probe --json` against the current version.
    pub async fn probe(&self) -> Result<ProbeReport, RuntimeError> {
        let version = self
            .inner
            .current_version()
            .ok_or(RuntimeError::NotInstalled)?;
        let helper = verify_installed_helper(&self.inner, &version).await?;
        // Pass the installed artifacts so `ok` means the runtime is actually
        // usable, not merely that the host could virtualize. The initfs is
        // deliberately not passed: `probe` only reports presence, and the
        // pinned initfs image is pulled by the helper on the first `run`.
        let version_dir = self.inner.version_dir(&version);
        let image_store = self.inner.image_store();
        let _ = std::fs::create_dir_all(&image_store);
        let output = tokio::time::timeout(
            PROBE_TIMEOUT,
            Command::new(&helper)
                .arg("probe")
                .arg("--json")
                .arg("--kernel")
                .arg(version_dir.join(KERNEL_FILE))
                .arg("--image-store")
                .arg(&image_store)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .map_err(|_| RuntimeError::StartFailed("the runtime probe timed out".into()))?
        .map_err(|error| RuntimeError::StartFailed(error.to_string()))?;
        let report: ProbeReport = serde_json::from_slice(&output.stdout).map_err(|_| {
            RuntimeError::StartFailed("the runtime probe returned no usable report".into())
        })?;
        if report.containerization_commit != CONTAINERIZATION_COMMIT {
            return Err(RuntimeError::ManifestInvalid(
                "the helper was built against a different Containerization commit".into(),
            ));
        }
        Ok(report)
    }

    /// The cached probe, refreshing it when stale. Never fails the caller.
    pub async fn probe_summary(&self) -> Option<ProbeReport> {
        if let Some(report) = self.cached_probe() {
            return Some(report);
        }
        let report = self.probe().await.ok()?;
        if let Ok(mut cache) = self.inner.probe.lock() {
            *cache = Some((Instant::now(), report.clone()));
        }
        Some(report)
    }

    /// Select a previously installed version. Refused while a helper runs.
    pub async fn rollback(&self, version: &str) -> Result<RuntimeStatus, RuntimeError> {
        if self.active_helpers() > 0 {
            return Err(RuntimeError::Busy);
        }
        self.select(version)?;
        {
            let mut phase = self.inner.phase.lock().await;
            phase.state = SetupState::NotInstalled;
            phase.last_error = None;
        }
        Ok(self.status().await)
    }

    /// Spawn one helper VM. This is the only place the helper is started.
    pub async fn run(&self, spec: RunSpec) -> Result<RunningHelper, RuntimeError> {
        // Refuse a bad environment before any file, image or VM work.
        spec.validate_env()?;
        let version = self
            .inner
            .current_version()
            .ok_or(RuntimeError::NotInstalled)?;
        let version_dir = self.inner.version_dir(&version);
        let helper = verify_installed_helper(&self.inner, &version).await?;
        if !spec.workspace_root.is_dir() {
            return Err(RuntimeError::StartFailed(
                "the workspace directory is missing".into(),
            ));
        }
        std::fs::create_dir_all(self.inner.image_store()).map_err(io_failure)?;

        let args = spec.arguments(&version_dir, &self.inner.image_store());
        debug!(version, "starting coding helper");
        let mut child = Command::new(&helper)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| RuntimeError::StartFailed(error.to_string()))?;

        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        self.inner.active_helpers.fetch_add(1, Ordering::SeqCst);

        let ready = Arc::new(Notify::new());
        let ready_flag = Arc::new(AtomicBool::new(false));
        let ring = Arc::new(StdMutex::new(VecDeque::new()));
        let stderr_eof = Arc::new(Notify::new());
        let stderr_eof_flag = Arc::new(AtomicBool::new(false));
        if let Some(stderr) = stderr {
            let ready = Arc::clone(&ready);
            let ready_flag = Arc::clone(&ready_flag);
            let ring = Arc::clone(&ring);
            let stderr_eof = Arc::clone(&stderr_eof);
            let stderr_eof_flag = Arc::clone(&stderr_eof_flag);
            tokio::spawn(async move {
                let mut stderr = stderr;
                let mut buffer = [0u8; 4096];
                let mut pending = String::new();
                loop {
                    let read = match stderr.read(&mut buffer).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) => read,
                    };
                    let chunk = String::from_utf8_lossy(&buffer[..read]).into_owned();
                    pending.push_str(&chunk);
                    while let Some(index) = pending.find('\n') {
                        let line = pending[..index].trim_end_matches('\r').to_owned();
                        pending.drain(..=index);
                        if line.contains(READY_MARKER) && !ready_flag.swap(true, Ordering::SeqCst) {
                            ready.notify_waiters();
                        }
                        if let Ok(mut ring) = ring.lock() {
                            if ring.len() >= 512 {
                                ring.pop_front();
                            }
                            ring.push_back(line);
                        }
                    }
                    if pending.len() > 8192 {
                        pending.clear();
                    }
                }
                stderr_eof_flag.store(true, Ordering::SeqCst);
                stderr_eof.notify_one();
            });
        } else {
            stderr_eof_flag.store(true, Ordering::SeqCst);
        }

        Ok(RunningHelper {
            child,
            stdin,
            stdout,
            ready,
            ready_flag,
            ring,
            stderr_eof,
            stderr_eof_flag,
            manager: self.clone(),
            stopped: false,
        })
    }
}

/// A spawned helper. Dropping it stops the VM: `kill_on_drop` is set and the
/// child's stdin closes, which is the helper's documented stop request.
pub struct RunningHelper {
    child: Child,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    ready: Arc<Notify>,
    ready_flag: Arc<AtomicBool>,
    ring: Arc<StdMutex<VecDeque<String>>>,
    stderr_eof: Arc<Notify>,
    stderr_eof_flag: Arc<AtomicBool>,
    manager: RuntimeManager,
    stopped: bool,
}

impl RunningHelper {
    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    /// Wait for the `eggui-vm: ready` marker. Returns `false` on timeout or exit.
    pub async fn wait_ready(&self, timeout: Duration) -> bool {
        if self.ready_flag.load(Ordering::SeqCst) {
            return true;
        }
        let _ = tokio::time::timeout(timeout, self.ready.notified()).await;
        self.ready_flag.load(Ordering::SeqCst)
    }

    /// Wait for the stderr reader task to reach EOF, which is signalled only
    /// after the child closes its stderr pipe. Diagnostics read right after
    /// `wait` or `try_wait` otherwise race the reader task and come back empty.
    pub async fn drain_stderr(&self, grace: Duration) {
        if self.stderr_eof_flag.load(Ordering::SeqCst) {
            return;
        }
        let _ = tokio::time::timeout(grace, self.stderr_eof.notified()).await;
    }

    /// The bounded stderr tail, never longer than the ring.
    pub fn stderr_tail(&self, lines: usize) -> Vec<String> {
        self.ring
            .lock()
            .map(|ring| {
                ring.iter()
                    .rev()
                    .take(lines)
                    .rev()
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }

    /// Close stdin (the graceful stop), wait, then force the child down.
    pub async fn stop(
        &mut self,
        grace: Duration,
    ) -> Result<std::process::ExitStatus, RuntimeError> {
        self.stdin.take();
        match tokio::time::timeout(grace, self.child.wait()).await {
            Ok(Ok(status)) => {
                self.finish();
                Ok(status)
            }
            Ok(Err(error)) => {
                self.finish();
                Err(RuntimeError::StartFailed(error.to_string()))
            }
            Err(_) => {
                let _ = self.child.kill().await;
                let status = self
                    .child
                    .wait()
                    .await
                    .map_err(|error| RuntimeError::StartFailed(error.to_string()))?;
                self.finish();
                Ok(status)
            }
        }
    }

    /// Non-blocking liveness check for the workspace supervisor. A
    /// helper that exited on its own is reaped here so the caller can record
    /// the failure instead of leaving a dead child in the registry.
    pub fn try_wait(&mut self) -> Result<Option<std::process::ExitStatus>, RuntimeError> {
        let status = self
            .child
            .try_wait()
            .map_err(|error| RuntimeError::StartFailed(error.to_string()))?;
        if status.is_some() {
            self.finish();
        }
        Ok(status)
    }

    pub async fn wait(&mut self) -> Result<std::process::ExitStatus, RuntimeError> {
        let status = self
            .child
            .wait()
            .await
            .map_err(|error| RuntimeError::StartFailed(error.to_string()))?;
        self.finish();
        Ok(status)
    }

    fn finish(&mut self) {
        if !self.stopped {
            self.stopped = true;
            self.manager
                .inner
                .active_helpers
                .fetch_sub(1, Ordering::SeqCst);
        }
    }
}

impl Drop for RunningHelper {
    fn drop(&mut self) {
        if !self.stopped {
            // `kill_on_drop` reaps the child; the counter still has to go back.
            self.stopped = true;
            self.manager
                .inner
                .active_helpers
                .fetch_sub(1, Ordering::SeqCst);
        }
    }
}

fn state_name(state: SetupState) -> &'static str {
    match state {
        SetupState::Unsupported => "unsupported",
        SetupState::NotInstalled => "not_installed",
        SetupState::Verifying => "verifying",
        SetupState::Ready => "ready",
        SetupState::Updating => "updating",
        SetupState::Error => "error",
    }
}

/// macOS 26 on Apple silicon is the only supported runtime target.
fn host_is_supported() -> bool {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return false;
    }
    host_os_version()
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        .is_some_and(|major| major >= 26)
}

fn host_os_version() -> String {
    if !cfg!(target_os = "macos") {
        return std::env::consts::OS.to_string();
    }
    std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|version| !version.is_empty())
        .unwrap_or_else(|| std::env::consts::OS.to_string())
}

/// A development or packaged helper binary. Packaged builds stage it under the
/// runtime root; development builds use the Swift package output.
fn helper_source_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("EGGUI_CODING_HELPER_BIN") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    [
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../runtime/eggui-vm/.build/release/eggui-vm"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../runtime/eggui-vm/.build/debug/eggui-vm"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

fn kernel_source_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("EGGUI_CODING_KERNEL_FILE") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let staged =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/eggui-vm/artifacts/kernel");
    staged.is_file().then_some(staged)
}

async fn fetch_kernel(pin: &KernelPin, destination: &Path) -> Result<(), RuntimeError> {
    let url = url::Url::parse(&pin.url)
        .map_err(|_| RuntimeError::ManifestInvalid("the kernel URL is invalid".into()))?;
    let loopback_http = {
        #[cfg(test)]
        {
            url.scheme() == "http"
                && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "::1"))
        }
        #[cfg(not(test))]
        {
            false
        }
    };
    if (url.scheme() != "https" && !loopback_http)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(RuntimeError::ManifestInvalid(
            "the kernel URL must be HTTPS without credentials or a fragment".into(),
        ));
    }

    let client = reqwest::Client::builder()
        .connect_timeout(KERNEL_CONNECT_TIMEOUT)
        .timeout(KERNEL_TOTAL_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()
        .map_err(|error| RuntimeError::InstallFailed(format!("download client failed: {error}")))?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| RuntimeError::InstallFailed(format!("download failed: {error}")))?;
    if !response.status().is_success() {
        return Err(RuntimeError::InstallFailed(format!(
            "the kernel download returned HTTP {}",
            response.status().as_u16()
        )));
    }

    // The archive can be larger than the uncompressed pin. Keep a hard cap
    // while adapting a little to the manifest size; never allocate from headers.
    let cap = pin
        .size_bytes
        .saturating_mul(4)
        .clamp(1024 * 1024, MAX_KERNEL_DOWNLOAD_BYTES);
    if response.content_length().is_some_and(|size| size > cap) {
        return Err(RuntimeError::InstallFailed(
            "the kernel download exceeded its size limit".into(),
        ));
    }

    let parent = destination.parent().ok_or_else(|| {
        RuntimeError::InstallFailed("the kernel staging directory is invalid".into())
    })?;
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("kernel");
    let archive_path = parent.join(format!(".{name}.download-{}", uuid::Uuid::new_v4()));
    let _archive_cleanup = RemoveOnDrop(archive_path.clone());
    let mut archive_file = create_private_file(&archive_path).map_err(io_failure)?;
    let mut response = response;
    let mut downloaded = 0u64;
    let mut archive_hash = Sha256::new();
    loop {
        let chunk = response
            .chunk()
            .await
            .map_err(|error| RuntimeError::InstallFailed(format!("download failed: {error}")))?;
        let Some(chunk) = chunk else {
            break;
        };
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > cap {
            return Err(RuntimeError::InstallFailed(
                "the kernel download exceeded its size limit".into(),
            ));
        }
        archive_hash.update(&chunk);
        archive_file.write_all(&chunk).map_err(io_failure)?;
    }
    archive_file.sync_all().map_err(io_failure)?;
    if hex(&archive_hash.finalize()) != pin.archive_sha256 {
        return Err(RuntimeError::DigestMismatch("kernel archive".into()));
    }
    drop(archive_file);

    let bytes = std::fs::read(&archive_path).map_err(io_failure)?;
    let pin = pin.clone();
    let destination = destination.to_path_buf();
    tokio::task::spawn_blocking(move || extract_kernel(&bytes, &pin, &destination))
        .await
        .map_err(|_| RuntimeError::InstallFailed("kernel extraction worker failed".into()))?
}

/// Create a private file without following an existing name.
fn create_private_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)
}

/// Verify the archive, then publish only the verified pinned member atomically.
fn extract_kernel(bytes: &[u8], pin: &KernelPin, destination: &Path) -> Result<(), RuntimeError> {
    if hex(&Sha256::digest(bytes)) != pin.archive_sha256 {
        return Err(RuntimeError::DigestMismatch("kernel archive".into()));
    }
    let reader = zstd::stream::read::Decoder::new(std::io::Cursor::new(bytes))
        .map_err(|error| RuntimeError::InstallFailed(error.to_string()))?;
    let mut archive = tar::Archive::new(reader);
    let entries = archive
        .entries()
        .map_err(|error| RuntimeError::InstallFailed(error.to_string()))?;
    for entry in entries {
        let mut entry = entry.map_err(|error| RuntimeError::InstallFailed(error.to_string()))?;
        let path = entry
            .path()
            .map_err(|error| RuntimeError::InstallFailed(error.to_string()))?
            .to_string_lossy()
            .into_owned();
        if path != pin.member {
            continue;
        }
        if !entry.header().entry_type().is_file() {
            return Err(RuntimeError::ManifestInvalid(
                "the pinned kernel archive member is not a regular file".into(),
            ));
        }
        let parent = destination.parent().ok_or_else(|| {
            RuntimeError::InstallFailed("the kernel staging directory is invalid".into())
        })?;
        let name = destination
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("kernel");
        let temporary = parent.join(format!(".{name}.verified-{}", uuid::Uuid::new_v4()));
        let _cleanup = RemoveOnDrop(temporary.clone());
        let mut file = create_private_file(&temporary).map_err(io_failure)?;
        let mut hash = Sha256::new();
        let mut total = 0u64;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = entry.read(&mut buffer).map_err(io_failure)?;
            if read == 0 {
                break;
            }
            total = total.saturating_add(read as u64);
            if total > pin.size_bytes {
                return Err(RuntimeError::DigestMismatch("kernel size".into()));
            }
            hash.update(&buffer[..read]);
            file.write_all(&buffer[..read]).map_err(io_failure)?;
        }
        if total != pin.size_bytes || hex(&hash.finalize()) != pin.sha256 {
            return Err(RuntimeError::DigestMismatch("kernel".into()));
        }
        file.sync_all().map_err(io_failure)?;
        std::fs::rename(&temporary, destination).map_err(io_failure)?;
        if let Ok(directory) = std::fs::File::open(parent) {
            let _ = directory.sync_all();
        }
        return Ok(());
    }
    Err(RuntimeError::ManifestInvalid(format!(
        "the kernel archive has no member {}",
        pin.member
    )))
}

async fn verify_signature(binary: &Path) -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    Command::new("codesign")
        .arg("--verify")
        .arg(binary)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map(|status| status.success())
        .unwrap_or(false)
}

async fn fsync_dir(path: &Path) {
    if let Ok(directory) = tokio::fs::File::open(path).await {
        let _ = directory.sync_all().await;
    }
}

fn sha256_file(path: &Path) -> Result<String, RuntimeError> {
    let mut file = std::fs::File::open(path).map_err(io_failure)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).map_err(io_failure)?;
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn io_failure(error: std::io::Error) -> RuntimeError {
    // The path is deliberately dropped: routes must never leak a host path.
    RuntimeError::InstallFailed(error.kind().to_string())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or_default()
}

/// Total bytes under `path`, stopping at `depth` levels of nesting.
fn directory_bytes(path: &Path, depth: usize) -> u64 {
    if depth == 0 {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| {
            let Ok(kind) = entry.file_type() else {
                return 0;
            };
            if kind.is_file() {
                entry.metadata().map(|meta| meta.len()).unwrap_or(0)
            } else if kind.is_dir() {
                directory_bytes(&entry.path(), depth.saturating_sub(1)).max(1)
            } else {
                0
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    fn write_fake_helper(directory: &Path, args_log: &Path, hold: bool) -> PathBuf {
        let path = directory.join("eggui-vm-fake");
        let script = format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"probe\" ]; then\n\
               printf '%s\\n' '{{\"ok\":true,\"host_arch\":\"arm64\",\"os_version\":\"26.0\",\"virtualization_supported\":true,\"entitlement_present\":true,\"kernel_present\":true,\"initfs_present\":true,\"image_store_ok\":true,\"helper_version\":\"0.1.0\",\"containerization_commit\":\"{commit}\",\"errors\":[]}}'\n\
               exit 0\n\
             fi\n\
             if [ \"$1\" = \"run\" ]; then\n\
               printf '%s\\n' \"$@\" > '{args}'\n\
               printf 'eggui-vm: ready\\n' >&2\n\
               {hold}\
               printf 'guest-output\\n'\n\
               exit 0\n\
             fi\n\
             exit 9\n",
            commit = CONTAINERIZATION_COMMIT,
            args = args_log.display(),
            hold = if hold { "sleep 30\n  " } else { "" },
        );
        std::fs::write(&path, script).unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&path, permissions).unwrap();
        path
    }

    struct Fixture {
        _root: tempfile::TempDir,
        _artifacts: tempfile::TempDir,
        manager: RuntimeManager,
        helper: PathBuf,
        kernel: PathBuf,
        args_log: PathBuf,
    }

    fn fixture(hold: bool) -> Fixture {
        let root = tempfile::tempdir().unwrap();
        let artifacts = tempfile::tempdir().unwrap();
        let args_log = artifacts.path().join("args.txt");
        let helper = write_fake_helper(artifacts.path(), &args_log, hold);
        let kernel = artifacts.path().join("kernel");
        std::fs::write(&kernel, b"kernel-bytes").unwrap();
        let manager = RuntimeManager::for_tests(root.path().join("runtime"));
        Fixture {
            _root: root,
            _artifacts: artifacts,
            manager,
            helper,
            kernel,
            args_log,
        }
    }

    fn manifest_for(kernel: &Path) -> RuntimeManifest {
        let mut manifest = crate::coding::default_manifest();
        manifest.kernel.sha256 = sha256_file(kernel).unwrap();
        manifest.kernel.size_bytes = std::fs::metadata(kernel).unwrap().len();
        manifest
    }

    fn run_spec(workspace: &Path) -> RunSpec {
        RunSpec {
            image: "docker.io/library/alpine:3.20".into(),
            image_digest: None,
            workspace_root: workspace.to_path_buf(),
            home: workspace.join("home.ext4"),
            home_size_mb: 2048,
            seed_dir: None,
            cpus: 2,
            memory_mb: 4096,
            rootfs_size_mb: 4096,
            network: NetworkMode::Nat,
            user: "root".into(),
            env: Vec::new(),
            command: vec!["/bin/sh".into(), "-lc".into(), "echo hi".into()],
        }
    }

    async fn serve_http_response(
        response: Vec<u8>,
        delay: Option<Duration>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request).await;
            if let Some(delay) = delay {
                tokio::time::sleep(delay).await;
            }
            let _ = stream.write_all(&response).await;
        });
        (format!("http://{address}/kernel"), task)
    }

    async fn serve_partial_body() -> (
        String,
        tokio::task::JoinHandle<()>,
        tokio::sync::oneshot::Receiver<()>,
    ) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (sent, ready) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request).await;
            let _ = stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\npartial",
                )
                .await;
            let _ = sent.send(());
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        (format!("http://{address}/kernel"), task, ready)
    }

    fn kernel_http_response(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
        let mut response = format!("HTTP/1.1 {status}\r\n{headers}\r\n\r\n").into_bytes();
        response.extend_from_slice(body);
        response
    }

    fn archive_for_kernel(kernel: &[u8]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(kernel.len() as u64);
        header.set_mode(0o600);
        header.set_cksum();
        builder
            .append_data(&mut header, "kernel-member", kernel)
            .unwrap();
        let tar_bytes = builder.into_inner().unwrap();
        zstd::stream::encode_all(tar_bytes.as_slice(), 0).unwrap()
    }

    fn download_pin(url: String, archive: &[u8], kernel: &[u8]) -> KernelPin {
        KernelPin {
            url,
            archive_sha256: hex(&Sha256::digest(archive)),
            member: "kernel-member".into(),
            sha256: hex(&Sha256::digest(kernel)),
            size_bytes: kernel.len() as u64,
            version: "test".into(),
            license: "test".into(),
            source_url: "https://example.test".into(),
        }
    }

    #[tokio::test]
    async fn a_restart_restores_an_installed_runtime_without_setup() {
        let fixture = fixture(false);
        fixture
            .manager
            .install_manifest(
                manifest_for(&fixture.kernel),
                Some(fixture.helper.clone()),
                Some(fixture.kernel.clone()),
            )
            .await
            .unwrap();

        let restarted = RuntimeManager::for_tests(fixture.manager.inner.root.clone());
        assert_eq!(restarted.status().await.setup_state, "not_installed");
        assert!(restarted.restore_installed().await);
        assert_eq!(restarted.status().await.setup_state, "ready");
    }

    #[tokio::test]
    async fn a_restart_leaves_a_missing_runtime_for_setup() {
        let fixture = fixture(false);
        assert!(!fixture.manager.restore_installed().await);
        assert_eq!(fixture.manager.status().await.setup_state, "not_installed");
    }

    #[test]
    fn the_default_manifest_round_trips_and_pins_the_verified_artifacts() {
        let manifest = crate::coding::default_manifest();
        let json = serde_json::to_string(&manifest).unwrap();
        let parsed: RuntimeManifest = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.format_version, 1);
        assert_eq!(parsed.containerization_commit, CONTAINERIZATION_COMMIT);
        assert_eq!(parsed.kernel.version, "6.18.56");
        assert_eq!(parsed.kernel.sha256.len(), 64);
        assert_eq!(parsed.initfs.version, "0.54.0");
        assert!(parsed.initfs.reference.contains("vminit"));
    }

    #[tokio::test]
    async fn install_verifies_artifacts_and_selects_the_version() {
        let fixture = fixture(false);
        let manifest = manifest_for(&fixture.kernel);
        fixture
            .manager
            .install_manifest(
                manifest,
                Some(fixture.helper.clone()),
                Some(fixture.kernel.clone()),
            )
            .await
            .unwrap();

        let version = crate::coding::default_manifest().helper_version;
        assert_eq!(
            fixture.manager.inner.current_version().as_deref(),
            Some(version.as_str())
        );
        assert_eq!(fixture.manager.versions(), vec![version]);

        let report = fixture.manager.probe().await.unwrap();
        assert!(report.ok);
        assert_eq!(report.containerization_commit, CONTAINERIZATION_COMMIT);
    }

    #[tokio::test]
    async fn install_refuses_a_kernel_that_does_not_match_its_digest() {
        let fixture = fixture(false);
        let mut manifest = manifest_for(&fixture.kernel);
        manifest.kernel.sha256 = "0".repeat(64);
        let error = fixture
            .manager
            .install_manifest(
                manifest,
                Some(fixture.helper.clone()),
                Some(fixture.kernel.clone()),
            )
            .await
            .unwrap_err();
        assert_eq!(error, RuntimeError::DigestMismatch("kernel".into()));
        assert!(fixture.manager.inner.current_version().is_none());
    }

    #[tokio::test]
    async fn helper_tampering_after_install_fails_closed_for_probe_and_run() {
        let fixture = fixture(false);
        fixture
            .manager
            .install_manifest(
                manifest_for(&fixture.kernel),
                Some(fixture.helper.clone()),
                Some(fixture.kernel.clone()),
            )
            .await
            .unwrap();
        let version = crate::coding::default_manifest().helper_version;
        let installed_helper = fixture
            .manager
            .inner
            .version_dir(&version)
            .join(HELPER_FILE);
        std::fs::write(&installed_helper, b"tampered helper").unwrap();

        assert_eq!(
            fixture.manager.probe().await.unwrap_err(),
            RuntimeError::DigestMismatch("installed helper".into())
        );
        let workspace = fixture._root.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        assert!(matches!(
            fixture.manager.run(run_spec(&workspace)).await,
            Err(RuntimeError::DigestMismatch(_))
        ));
        assert!(
            !fixture.args_log.exists(),
            "tampered helper must never execute"
        );
    }

    #[tokio::test]
    async fn missing_invalid_and_unverifiable_signed_records_fail_closed() {
        let fixture = fixture(false);
        fixture
            .manager
            .install_manifest(
                manifest_for(&fixture.kernel),
                Some(fixture.helper.clone()),
                Some(fixture.kernel.clone()),
            )
            .await
            .unwrap();
        let version = crate::coding::default_manifest().helper_version;
        let record_path = fixture
            .manager
            .inner
            .version_dir(&version)
            .join(MANIFEST_FILE);
        let valid_record = std::fs::read(&record_path).unwrap();
        let workspace = fixture._root.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();

        std::fs::remove_file(&record_path).unwrap();
        assert!(matches!(
            fixture.manager.probe().await,
            Err(RuntimeError::ManifestInvalid(_))
        ));
        assert!(matches!(
            fixture.manager.run(run_spec(&workspace)).await,
            Err(RuntimeError::ManifestInvalid(_))
        ));

        std::fs::write(&record_path, b"not json").unwrap();
        assert!(matches!(
            fixture.manager.probe().await,
            Err(RuntimeError::ManifestInvalid(_))
        ));
        assert!(matches!(
            fixture.manager.run(run_spec(&workspace)).await,
            Err(RuntimeError::ManifestInvalid(_))
        ));

        let mut record: serde_json::Value = serde_json::from_slice(&valid_record).unwrap();
        record["helper_signed"] = serde_json::Value::Bool(true);
        std::fs::write(&record_path, serde_json::to_vec(&record).unwrap()).unwrap();
        assert!(matches!(
            fixture.manager.probe().await,
            Err(RuntimeError::ManifestInvalid(_))
        ));
        assert!(matches!(
            fixture.manager.run(run_spec(&workspace)).await,
            Err(RuntimeError::ManifestInvalid(_))
        ));
        assert!(
            !fixture.args_log.exists(),
            "invalid records must never execute the helper"
        );
    }

    #[tokio::test]
    async fn kernel_fetch_rejects_slow_oversized_redirected_and_wrong_digest_responses() {
        let cases = [
            (
                kernel_http_response(
                    "302 Found",
                    "Location: http://example.test/kernel\r\nContent-Length: 0\r\nConnection: close",
                    b"",
                ),
                None,
            ),
            (
                kernel_http_response(
                    "200 OK",
                    "Content-Length: 1048577\r\nConnection: close",
                    b"",
                ),
                None,
            ),
            (
                kernel_http_response("200 OK", "Content-Length: 1\r\nConnection: close", b"x"),
                Some(Duration::from_millis(500)),
            ),
            (
                kernel_http_response("200 OK", "Content-Length: 3\r\nConnection: close", b"bad"),
                None,
            ),
        ];

        for (response, delay) in cases {
            let (url, server) = serve_http_response(response, delay).await;
            let directory = tempfile::tempdir().unwrap();
            let destination = directory.path().join("kernel");
            let pin = download_pin(url, &[], b"k");
            let result = fetch_kernel(&pin, &destination).await;
            assert!(result.is_err(), "the invalid download must be refused");
            assert!(!destination.exists());
            assert_eq!(
                std::fs::read_dir(directory.path()).unwrap().count(),
                0,
                "staging files must be removed"
            );
            server.abort();
            let _ = server.await;
        }
    }

    #[tokio::test]
    async fn valid_kernel_fixture_is_verified_before_publication() {
        let kernel = b"verified kernel fixture";
        let archive = archive_for_kernel(kernel);
        let response = kernel_http_response(
            "200 OK",
            &format!("Content-Length: {}\r\nConnection: close", archive.len()),
            &archive,
        );
        let (url, server) = serve_http_response(response, None).await;
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("kernel");
        let pin = download_pin(url, &archive, kernel);

        fetch_kernel(&pin, &destination).await.unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), kernel);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn cancelling_a_streaming_kernel_download_cleans_its_archive_file() {
        let (url, server, response_sent) = serve_partial_body().await;
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("kernel");
        let pin = download_pin(url, &[], b"k");
        let download = tokio::spawn(async move { fetch_kernel(&pin, &destination).await });
        response_sent.await.unwrap();

        let deadline = Instant::now() + Duration::from_secs(1);
        while std::fs::read_dir(directory.path()).unwrap().count() == 0 && Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            std::fs::read_dir(directory.path()).unwrap().count(),
            1,
            "streaming should have a private temporary archive"
        );
        download.abort();
        assert!(download.await.unwrap_err().is_cancelled());
        server.abort();
        let _ = server.await;
        assert_eq!(
            std::fs::read_dir(directory.path()).unwrap().count(),
            0,
            "cancellation must remove the temporary archive"
        );
        assert!(!directory.path().join("kernel").exists());
    }

    #[tokio::test]
    async fn run_passes_an_argument_vector_and_reports_readiness() {
        let fixture = fixture(false);
        let manifest = manifest_for(&fixture.kernel);
        fixture
            .manager
            .install_manifest(
                manifest,
                Some(fixture.helper.clone()),
                Some(fixture.kernel.clone()),
            )
            .await
            .unwrap();

        let workspace = fixture._root.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let mut helper = fixture.manager.run(run_spec(&workspace)).await.unwrap();
        assert!(helper.wait_ready(Duration::from_secs(10)).await);

        let mut stdout = String::new();
        if let Some(mut pipe) = helper.stdout.take() {
            pipe.read_to_string(&mut stdout).await.unwrap();
        }
        let status = helper.wait().await.unwrap();
        assert!(status.success());
        assert!(stdout.contains("guest-output"));
        assert_eq!(fixture.manager.active_helpers(), 0);

        let args = std::fs::read_to_string(&fixture.args_log).unwrap();
        let args: Vec<&str> = args.lines().collect();
        assert_eq!(args.first(), Some(&"run"));
        let workspace_index = args.iter().position(|arg| *arg == "--workspace").unwrap();
        assert_eq!(
            args.get(workspace_index + 1),
            Some(&workspace.to_str().unwrap())
        );
        let separator = args.iter().position(|arg| *arg == "--").unwrap();
        assert_eq!(&args[separator + 1..], &["/bin/sh", "-lc", "echo hi"]);
        assert!(args.contains(&"--network"));
        assert!(args.contains(&"nat"));
    }

    #[tokio::test]
    async fn network_none_is_passed_through() {
        let fixture = fixture(false);
        let manifest = manifest_for(&fixture.kernel);
        fixture
            .manager
            .install_manifest(
                manifest,
                Some(fixture.helper.clone()),
                Some(fixture.kernel.clone()),
            )
            .await
            .unwrap();
        let workspace = fixture._root.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let mut spec = run_spec(&workspace);
        spec.network = NetworkMode::None;
        let mut helper = fixture.manager.run(spec).await.unwrap();
        assert!(helper.wait_ready(Duration::from_secs(10)).await);
        helper.stop(Duration::from_secs(10)).await.unwrap();
        let args = std::fs::read_to_string(&fixture.args_log).unwrap();
        let args: Vec<&str> = args.lines().collect();
        let index = args.iter().position(|arg| *arg == "--network").unwrap();
        assert_eq!(args.get(index + 1), Some(&"none"));
    }

    #[tokio::test]
    async fn rollback_is_refused_while_a_helper_is_running() {
        let fixture = fixture(true);
        let manifest = manifest_for(&fixture.kernel);
        fixture
            .manager
            .install_manifest(
                manifest,
                Some(fixture.helper.clone()),
                Some(fixture.kernel.clone()),
            )
            .await
            .unwrap();
        let workspace = fixture._root.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let mut helper = fixture.manager.run(run_spec(&workspace)).await.unwrap();
        assert!(helper.wait_ready(Duration::from_secs(10)).await);
        assert_eq!(fixture.manager.active_helpers(), 1);
        let version = crate::coding::default_manifest().helper_version;
        assert_eq!(
            fixture.manager.rollback(&version).await.unwrap_err(),
            RuntimeError::Busy
        );
        helper.stop(Duration::from_secs(10)).await.unwrap();
        assert_eq!(fixture.manager.active_helpers(), 0);
        fixture.manager.rollback(&version).await.unwrap();
    }

    #[tokio::test]
    async fn status_never_carries_a_host_path() {
        let fixture = fixture(false);
        let manifest = manifest_for(&fixture.kernel);
        fixture
            .manager
            .install_manifest(
                manifest,
                Some(fixture.helper.clone()),
                Some(fixture.kernel.clone()),
            )
            .await
            .unwrap();
        let status = fixture.manager.status().await;
        let json = serde_json::to_string(&status).unwrap();
        assert!(!json.contains(&fixture._root.path().display().to_string()));
        assert!(!json.contains(&fixture._artifacts.path().display().to_string()));
        assert_eq!(status.setup_state, "not_installed");
        assert_eq!(
            status.current.as_deref(),
            Some(crate::coding::default_manifest().helper_version.as_str())
        );
    }

    #[tokio::test]
    async fn setup_refuses_a_second_concurrent_install() {
        let fixture = fixture(false);
        let manifest = manifest_for(&fixture.kernel);
        fixture
            .manager
            .install_manifest(
                manifest,
                Some(fixture.helper.clone()),
                Some(fixture.kernel.clone()),
            )
            .await
            .unwrap();
        // Force the busy state without racing the real background install.
        fixture.manager.inner.phase.lock().await.state = SetupState::Updating;
        let error = fixture.manager.begin_setup().await.unwrap_err();
        assert_eq!(error, RuntimeError::Busy);
        assert_eq!(error.code(), "runtime_busy");
    }

    #[test]
    fn an_image_is_present_only_at_the_pinned_digest() {
        let root = tempfile::tempdir().unwrap();
        let manager = RuntimeManager::for_tests(root.path().to_path_buf());
        let images = root.path().join("images");
        std::fs::create_dir_all(&images).unwrap();
        let reference = "localhost/codegg-coding:0.1.0";
        assert!(!manager.image_present(reference, "sha256:abc"));
        std::fs::write(
            images.join("state.json"),
            r#"{"localhost/codegg-coding:0.1.0":{"digest":"sha256:abc"}}"#,
        )
        .unwrap();
        assert!(manager.image_present(reference, "sha256:abc"));
        assert!(!manager.image_present(reference, "sha256:def"));
        assert!(!manager.image_present("other:1", "sha256:abc"));
        std::fs::write(images.join("state.json"), "not json").unwrap();
        assert!(!manager.image_present(reference, "sha256:abc"));
    }

    #[test]
    fn run_spec_pins_the_image_digest_and_still_uses_the_store_tag() {
        let spec = RunSpec {
            image: "localhost/codegg-coding:0.1.0".into(),
            image_digest: Some(
                "sha256:a48309d42069f693e12df8639c332d83cd60c3b017a8bfdb3bd159a5ff5a16d1".into(),
            ),
            ..run_spec(Path::new("/tmp/eggui-env-workspace"))
        };
        let args = spec.arguments(Path::new("/runtime/0.1.0"), Path::new("/store"));
        let image = args.iter().position(|arg| arg == "--image").unwrap();
        assert_eq!(args[image + 1], "localhost/codegg-coding:0.1.0");
        let digest = args
            .iter()
            .position(|arg| arg == "--image-digest")
            .expect("a pinned digest is passed to the helper");
        assert_eq!(
            args[digest + 1],
            "sha256:a48309d42069f693e12df8639c332d83cd60c3b017a8bfdb3bd159a5ff5a16d1"
        );
        assert!(digest < args.iter().position(|arg| arg == "--").unwrap());

        let unpinned = run_spec(Path::new("/tmp/eggui-env-workspace"));
        assert!(
            !unpinned
                .arguments(Path::new("/runtime/0.1.0"), Path::new("/store"))
                .iter()
                .any(|arg| arg == "--image-digest")
        );
    }

    #[test]
    fn run_spec_appends_environment_pairs_before_the_guest_command() {
        let spec = RunSpec {
            env: vec![
                ("HOME".into(), "/home/agent".into()),
                (
                    "EGGUI_SAMPLE_CONFIG".into(),
                    "/run/eggui-seed/sample.toml".into(),
                ),
                ("GREETING".into(), "hello world".into()),
                ("PAIR".into(), "a=b=c".into()),
            ],
            ..run_spec(Path::new("/tmp/eggui-env-workspace"))
        };
        let args = spec.arguments(Path::new("/runtime/0.1.0"), Path::new("/store"));
        let separator = args.iter().position(|arg| arg == "--").unwrap();
        let tail: Vec<&str> = args[separator - 8..separator]
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(
            tail,
            vec![
                "--env",
                "HOME=/home/agent",
                "--env",
                "EGGUI_SAMPLE_CONFIG=/run/eggui-seed/sample.toml",
                "--env",
                "GREETING=hello world",
                "--env",
                "PAIR=a=b=c",
            ]
        );
        // Each pair is one argv element, never a shell string.
        assert!(args.contains(&"GREETING=hello world".to_owned()));
        assert!(!args.iter().any(|arg| arg == "hello"));
        let guest: Vec<&str> = args[separator + 1..].iter().map(String::as_str).collect();
        assert_eq!(guest, vec!["/bin/sh", "-lc", "echo hi"]);
    }

    #[test]
    fn run_spec_argument_vector_is_unchanged_without_environment() {
        let spec = run_spec(Path::new("/tmp/eggui-env-workspace"));
        let args = spec.arguments(Path::new("/runtime/0.1.0"), Path::new("/store"));
        assert!(!args.iter().any(|arg| arg == "--env"));
        assert_eq!(args.last().map(String::as_str), Some("echo hi"));
        assert_eq!(args[args.len() - 4], "--");
    }

    #[test]
    fn environment_validation_mirrors_the_helper() {
        let accepted = RunSpec {
            env: vec![
                ("_A9".into(), "".into()),
                ("PATH".into(), "/opt/bin".into()),
                ("WITH_EQUALS".into(), "a=b c".into()),
            ],
            ..run_spec(Path::new("/tmp/eggui-env-workspace"))
        };
        assert_eq!(accepted.validate_env(), Ok(()));

        let rejected: Vec<(&str, Vec<(String, String)>)> = vec![
            ("empty name", vec![(String::new(), "x".into())]),
            ("leading digit", vec![("1BAD".into(), "x".into())]),
            ("dash", vec![("BAD-NAME".into(), "x".into())]),
            ("space", vec![("BAD NAME".into(), "x".into())]),
            ("nul", vec![("TOKEN".into(), "a\0b".into())]),
            ("newline", vec![("TOKEN".into(), "a\nb".into())]),
            (
                "duplicate",
                vec![("TOKEN".into(), "a".into()), ("TOKEN".into(), "b".into())],
            ),
            (
                "too many",
                (0..=MAX_ENV_ENTRIES)
                    .map(|index| (format!("VAR{index}"), "1".into()))
                    .collect(),
            ),
            (
                "byte budget",
                vec![("A".into(), "x".repeat(MAX_ENV_BYTES - 1))],
            ),
        ];
        for (label, env) in rejected {
            let spec = RunSpec {
                env,
                ..run_spec(Path::new("/tmp/eggui-env-workspace"))
            };
            let error = spec.validate_env().unwrap_err();
            assert_eq!(error.code(), "runtime_start_failed", "{label}");
            assert!(
                !error.message().contains("a\nb") && !error.message().contains("xxxx"),
                "{label} leaked a value: {}",
                error.message()
            );
        }
    }

    #[tokio::test]
    async fn a_rejected_environment_never_spawns_the_helper() {
        let fixture = fixture(false);
        let manifest = manifest_for(&fixture.kernel);
        fixture
            .manager
            .install_manifest(
                manifest,
                Some(fixture.helper.clone()),
                Some(fixture.kernel.clone()),
            )
            .await
            .unwrap();
        let workspace = fixture._root.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();

        let spec = RunSpec {
            env: vec![("TOKEN".into(), "super\nsecret".into())],
            ..run_spec(&workspace)
        };
        let error = match fixture.manager.run(spec).await {
            Ok(_) => panic!("a rejected environment must not spawn the helper"),
            Err(error) => error,
        };
        assert_eq!(error.code(), "runtime_start_failed");
        assert!(error.message().contains("TOKEN"));
        assert!(!error.message().contains("secret"));
        assert!(!fixture.args_log.exists(), "the helper must not spawn");
        assert_eq!(fixture.manager.active_helpers(), 0);
    }
}
