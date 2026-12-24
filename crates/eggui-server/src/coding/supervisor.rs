//! The workspace supervisor.
//!
//! It owns the single helper process per workspace, the per-workspace mutex
//! that serialises start, stop, probe, measure and file work, the active marker
//! the maintenance loop respects, and the running limit with LRU idle stop. The
//! last-used time is the row's `last_used_at_ms`, updated by every operation, so
//! LRU order survives a restart.
//!
//! All VM work goes through [`RuntimeManager::run`]. This module never
//! spawns `eggui-vm` itself, never runs a workspace command as a host process
//! and never formats a host path into a result.

use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex as StdMutex},
    time::{Duration, Instant},
};

use crate::locks::RecoverPoison as _;
use eggui_store::{
    CHECK_WORKSPACE_KIND, CODING_WORKSPACE_KIND, CodingWorkspace, NewCodingWorkspace, Store,
};
use serde::Serialize;
use tokio::sync::Mutex;
use uuid::Uuid;

use super::check_runner::{self, CheckLanguage, CheckRunError, CheckRunOutput};
use super::host::{CodingNetwork, network_env};
use super::runtime_manager::{NetworkMode, RunSpec, RunningHelper, RuntimeError, RuntimeManager};
use super::tools::{self, ExecError, WorkspaceToolError};
use super::workspace::{
    self, ARTIFACT_DIRECTORIES, CHECK_WORKSPACE_IMAGE, PROBE_COMMAND, PROBE_FILE_NAME,
    PROBE_MARKER, WORKSPACE_COMMAND, WORKSPACE_IMAGE, WorkspaceEntry, WorkspaceLayout,
    WorkspacePaths,
};

/// How long a fresh helper may take to print `eggui-vm: ready`.
pub const DEFAULT_BOOT_TIMEOUT: Duration = Duration::from_secs(120);
/// Grace for an owner-requested stop.
pub const STOP_GRACE: Duration = Duration::from_secs(10);
/// Grace when the running limit or idle stop reclaims a helper.
pub const IDLE_STOP_GRACE: Duration = Duration::from_secs(5);
/// Grace during server shutdown.
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
/// A one-shot probe may not hang forever.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(60);
/// Settle before retrying a VM create that Virtualization rejected while it was
/// still releasing the previous VM's block devices.
const BOOT_RETRY_SETTLE: Duration = Duration::from_millis(1_500);
/// Writable rootfs layer for one workspace. Not owner configurable.
pub const DEFAULT_ROOTFS_MB: u64 = 8_192;
/// The honest `last_error` when a workspace row outlived its files.
pub const MISSING_FILES_CODE: &str = "workspace_files_missing";
/// A single delete request is bounded like the listing.
pub const MAX_DELETE_PATHS: usize = 500;
const DEFAULT_TITLE: &str = "Coding workspace";
/// The bot check workspace title prefix.
const CHECK_WORKSPACE_TITLE_PREFIX: &str = "Checks · ";
/// How often a starting check VM is probed for readiness or an early exit, so a
/// helper that dies without the marker fails fast instead of consuming the
/// whole boot timeout.
const CHECK_READY_POLL: Duration = Duration::from_millis(100);
/// How often a running check helper is polled for its exit.
const CHECK_POLL: Duration = Duration::from_millis(100);

/// Why a workspace operation failed. Routes map this to a stable status and
/// code; no variant carries a host path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceError {
    NotFound,
    Busy,
    Exists,
    Limit,
    QuotaExceeded,
    RuntimeNotReady,
    InvalidTitle(String),
    InvalidPath(String),
    InvalidConversation,
    Runtime(String),
}

impl WorkspaceError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "coding_workspace_not_found",
            Self::Busy => "workspace_busy",
            Self::Exists => "workspace_exists",
            Self::Limit => "workspace_limit",
            Self::QuotaExceeded => "quota_exceeded",
            Self::RuntimeNotReady => "runtime_not_ready",
            Self::InvalidTitle(_) => "invalid_workspace_title",
            Self::InvalidPath(_) => "invalid_workspace_path",
            Self::InvalidConversation => "invalid_workspace_conversation",
            Self::Runtime(_) => "coding_runtime_error",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::NotFound => "That coding workspace was not found.".to_owned(),
            Self::Busy => {
                "That coding workspace is busy. Try again when the current operation finishes."
                    .to_owned()
            }
            Self::Exists => "This conversation already has a coding workspace.".to_owned(),
            Self::Limit => {
                "The coding workspace limit is reached. Stop or delete a workspace first."
                    .to_owned()
            }
            Self::QuotaExceeded => "The coding_workspaces quota has been reached.".to_owned(),
            Self::RuntimeNotReady => {
                "The coding runtime is not installed yet. Set it up in Settings → Coding."
                    .to_owned()
            }
            Self::InvalidTitle(message) | Self::InvalidPath(message) | Self::Runtime(message) => {
                message.clone()
            }
            Self::InvalidConversation => {
                "That conversation was not found, so no workspace was created.".to_owned()
            }
        }
    }
}

fn internal() -> WorkspaceError {
    WorkspaceError::Runtime("The coding workspace could not be updated.".to_owned())
}

fn path_error(error: workspace::PathError) -> WorkspaceError {
    WorkspaceError::InvalidPath(error.message().to_owned())
}

/// The wire shape the manager and settings screens read. `active` is derived
/// from the in-flight operation marker, never from the row.
#[derive(Debug, Clone, Serialize)]
pub struct CodingWorkspaceView {
    pub id: String,
    pub title: String,
    pub state: String,
    pub conversation_id: Option<String>,
    pub runtime_version: Option<String>,
    pub bytes: i64,
    pub bytes_measured_at_ms: Option<i64>,
    pub created_at_ms: i64,
    pub last_used_at_ms: i64,
    pub deleted_at_ms: Option<i64>,
    pub last_error: Option<String>,
    pub active: bool,
}

impl CodingWorkspaceView {
    pub fn new(workspace: &CodingWorkspace, active: bool) -> Self {
        Self {
            id: workspace.id.clone(),
            title: workspace.title.clone(),
            state: workspace.state.clone(),
            conversation_id: workspace.conversation_id.clone(),
            runtime_version: workspace.runtime_version.clone(),
            bytes: workspace.bytes_used,
            bytes_measured_at_ms: workspace.bytes_measured_at_ms,
            created_at_ms: workspace.created_at_ms,
            last_used_at_ms: workspace.last_used_at_ms,
            deleted_at_ms: workspace.deleted_at_ms,
            last_error: workspace.last_error.clone(),
            active,
        }
    }
}

/// Teardown grace before a probe boots its own VM with the same home image.
const PROBE_SETTLE: Duration = Duration::from_millis(500);
/// Grace for the helper's stderr reader to drain EOF before a diagnostic.
const STDERR_DRAIN_GRACE: Duration = Duration::from_millis(500);

/// The probe result. It never carries the probe file's host path.
#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceProbeResult {
    pub ok: bool,
    pub verified: bool,
    pub bytes: u64,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceListingView {
    pub path: String,
    pub entries: Vec<WorkspaceEntry>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceDeleteFailure {
    pub path: String,
    pub code: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceDeleteReport {
    pub deleted: Vec<String>,
    pub failed: Vec<WorkspaceDeleteFailure>,
}

/// Everything one coding VM start needs. Built by the host delegate, never by a
/// route: the image is the pinned coding image, the command is `codegg host
/// --stdio`, and the environment carries configuration only. There is no seed
/// configuration file: the provider descriptor travels on the host's stdin.
#[derive(Debug, Clone)]
pub struct CodingLaunch {
    pub image: String,
    /// The digest the helper verifies before booting the coding image.
    pub image_digest: Option<String>,
    pub command: Vec<String>,
    pub env: Vec<(String, String)>,
    pub network: NetworkMode,
}

impl CodingLaunch {
    /// The helper's stdin and stdout, handed to the host client. Dropping stdin
    /// is the documented graceful stop.
    pub fn pipes(
        stdin: tokio::process::ChildStdin,
        stdout: tokio::process::ChildStdout,
        pid: Option<u32>,
    ) -> CodingPipes {
        CodingPipes { stdin, stdout, pid }
    }
}

/// The live helper pipes owned by a host client.
pub struct CodingPipes {
    pub stdin: tokio::process::ChildStdin,
    pub stdout: tokio::process::ChildStdout,
    pub pid: Option<u32>,
}

struct Limits {
    cpus: u32,
    memory_mb: u64,
    home_mb: u64,
}

/// The lock and active marker a host-side workspace tool holds for the whole
/// operation. Dropping it releases both.
struct FileOperation {
    _lock: tokio::sync::OwnedMutexGuard<()>,
    _active: WorkspaceActivity,
    guard: WorkspacePaths,
}

/// The argument-vector contract of `workspace_exec`: 1 to 32 non-empty
/// arguments, no NUL and a bounded total. The server never interpolates these
/// into a shell string; the guest receives them positionally.
fn validate_exec_argv(argv: &[String]) -> Result<(), WorkspaceToolError> {
    if argv.is_empty() || argv.len() > tools::MAX_ARGV {
        return Err(WorkspaceToolError::Argument(format!(
            "`argv` must have 1 to {} entries.",
            tools::MAX_ARGV
        )));
    }
    let mut bytes = 0usize;
    for argument in argv {
        if argument.is_empty() || argument.contains('\0') {
            return Err(WorkspaceToolError::Argument(
                "Every `argv` entry must be non-empty text with no NUL byte.".to_owned(),
            ));
        }
        bytes = bytes.saturating_add(argument.len());
    }
    if bytes > tools::MAX_ARGV_BYTES {
        return Err(WorkspaceToolError::Argument(
            "`argv` is too large.".to_owned(),
        ));
    }
    Ok(())
}

/// Map a row-level workspace error onto the tool surface. A deleted row is
/// `workspace_not_found`; a held lock is `workspace_busy`.
fn tool_lifecycle_error(error: &WorkspaceError) -> WorkspaceToolError {
    match error {
        WorkspaceError::NotFound => WorkspaceToolError::NotFound,
        WorkspaceError::Busy => WorkspaceToolError::Busy,
        WorkspaceError::RuntimeNotReady => WorkspaceToolError::Unavailable(
            "The coding runtime is not ready. Workspace files can still be read and written."
                .to_owned(),
        ),
        WorkspaceError::InvalidPath(message) | WorkspaceError::Runtime(message) => {
            WorkspaceToolError::Failed(bounded(message, 300))
        }
        _ => WorkspaceToolError::Failed("The workspace could not be read.".to_owned()),
    }
}

struct Inner {
    workspaces_dir: PathBuf,
    store: Store,
    runtime: RuntimeManager,
    helpers: Mutex<HashMap<String, RunningHelper>>,
    locks: StdMutex<HashMap<String, Arc<Mutex<()>>>>,
    active: StdMutex<HashSet<String>>,
    create_lock: Mutex<()>,
    start_lock: Mutex<()>,
    boot_timeout: StdMutex<Duration>,
}

/// Cheap to clone; all lifecycle state is shared.
#[derive(Clone)]
pub struct WorkspaceSupervisor {
    inner: Arc<Inner>,
}

impl WorkspaceSupervisor {
    /// The runtime manager this supervisor starts every helper through. The
    /// coding delegate uses it to check that the pinned image is actually in
    /// the store before the tool is advertised.
    pub fn runtime(&self) -> &RuntimeManager {
        &self.inner.runtime
    }

    pub fn new(data_dir: &Path, store: Store, runtime: RuntimeManager) -> Self {
        Self::at(data_dir.join("coding").join("workspaces"), store, runtime)
    }

    /// Explicit workspace root, used by tests and by a future `--data-dir`
    /// variation without changing the layout.
    pub fn at(workspaces_dir: PathBuf, store: Store, runtime: RuntimeManager) -> Self {
        Self {
            inner: Arc::new(Inner {
                workspaces_dir,
                store,
                runtime,
                helpers: Mutex::new(HashMap::new()),
                locks: StdMutex::new(HashMap::new()),
                active: StdMutex::new(HashSet::new()),
                create_lock: Mutex::new(()),
                start_lock: Mutex::new(()),
                boot_timeout: StdMutex::new(DEFAULT_BOOT_TIMEOUT),
            }),
        }
    }

    /// Shorten the boot wait for tests and development.
    pub fn with_boot_timeout(self, timeout: Duration) -> Self {
        *self
            .inner
            .boot_timeout
            .lock()
            .recover("coding boot timeout") = timeout;
        self
    }

    pub fn workspaces_dir(&self) -> &Path {
        &self.inner.workspaces_dir
    }

    fn boot_timeout(&self) -> Duration {
        *self
            .inner
            .boot_timeout
            .lock()
            .recover("coding boot timeout")
    }

    // ---- registry helpers -------------------------------------------------

    fn lock_for(&self, id: &str) -> Arc<Mutex<()>> {
        let mut locks = self
            .inner
            .locks
            .lock()
            .recover("coding workspace lock registry");
        Arc::clone(
            locks
                .entry(id.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    fn mark_active(&self, id: &str) -> WorkspaceActivity {
        let mut active = self
            .inner
            .active
            .lock()
            .recover("coding workspace activity");
        active.insert(id.to_owned());
        drop(active);
        WorkspaceActivity {
            inner: Arc::clone(&self.inner),
            id: id.to_owned(),
        }
    }

    /// Mark a workspace as in use for the duration of a coding turn and refresh
    /// its last-used time. Idle stop, TTL pruning and LRU eviction all skip an
    /// active workspace, so a long CodeGG call is never reclaimed mid-write.
    pub async fn hold_active(&self, id: &str) -> WorkspaceActivity {
        let _ = self.touch(id).await;
        self.mark_active(id)
    }

    pub fn is_active(&self, id: &str) -> bool {
        self.inner
            .active
            .lock()
            .recover("coding workspace activity")
            .contains(id)
    }

    async fn helper_ids(&self) -> Vec<String> {
        self.inner.helpers.lock().await.keys().cloned().collect()
    }

    pub async fn running_count(&self) -> usize {
        self.inner.helpers.lock().await.len()
    }

    async fn has_helper(&self, id: &str) -> bool {
        self.inner.helpers.lock().await.contains_key(id)
    }

    async fn take_helper(&self, id: &str) -> Option<RunningHelper> {
        self.inner.helpers.lock().await.remove(id)
    }

    async fn put_helper(&self, id: String, helper: RunningHelper) {
        self.inner.helpers.lock().await.insert(id, helper);
    }

    /// Reap one helper that exited on its own. Returns its exit code.
    async fn helper_exit(&self, id: &str) -> Option<i32> {
        let mut helpers = self.inner.helpers.lock().await;
        let helper = helpers.get_mut(id)?;
        let code = match helper.try_wait() {
            Ok(Some(status)) => status.code().unwrap_or(-1),
            _ => return None,
        };
        helpers.remove(id);
        Some(code)
    }

    /// Reap every dead helper and record the failure. Maintenance calls this so
    /// a crashed VM surfaces without waiting for the next owner action.
    pub async fn reap_exited_helpers(&self) -> usize {
        let mut exited = Vec::new();
        {
            let mut helpers = self.inner.helpers.lock().await;
            for (id, helper) in helpers.iter_mut() {
                if let Ok(Some(status)) = helper.try_wait() {
                    exited.push((id.clone(), status.code().unwrap_or(-1)));
                }
            }
            for (id, _) in &exited {
                helpers.remove(id);
            }
        }
        for (id, code) in &exited {
            self.record_failure(id, &format!("The coding VM exited with code {code}."))
                .await;
        }
        exited.len()
    }

    async fn stop_helper(&self, id: &str, grace: Duration) -> Result<(), String> {
        let Some(mut helper) = self.take_helper(id).await else {
            return Ok(());
        };
        match helper.stop(grace).await {
            Ok(_) => Ok(()),
            Err(error) => Err(format!(
                "The coding VM could not be stopped ({}).",
                error.code()
            )),
        }
    }

    // ---- rows -------------------------------------------------------------

    async fn live_workspace(&self, id: &str) -> Result<CodingWorkspace, WorkspaceError> {
        match self
            .inner
            .store
            .get_coding_workspace(id.to_owned())
            .await
            .map_err(|_| internal())?
        {
            Some(workspace) if workspace.deleted_at_ms.is_none() => Ok(workspace),
            _ => Err(WorkspaceError::NotFound),
        }
    }

    pub async fn view(&self, id: &str) -> Result<CodingWorkspaceView, WorkspaceError> {
        let workspace = self
            .inner
            .store
            .get_coding_workspace(id.to_owned())
            .await
            .map_err(|_| internal())?
            .ok_or(WorkspaceError::NotFound)?;
        Ok(CodingWorkspaceView::new(
            &workspace,
            self.is_active(&workspace.id),
        ))
    }

    async fn refresh(&self, id: &str) -> Result<CodingWorkspaceView, WorkspaceError> {
        self.view(id).await
    }

    pub async fn list(
        &self,
        include_deleted: bool,
    ) -> Result<Vec<CodingWorkspaceView>, WorkspaceError> {
        self.inner
            .store
            .list_coding_workspaces(include_deleted)
            .await
            .map_err(|_| internal())
            .map(|workspaces| {
                // The bot's check workspace is an ordinary row with
                // `kind='check'`. It is reached only through the bot's checks,
                // so the owner's coding manager never lists it.
                workspaces
                    .iter()
                    .filter(|workspace| workspace.kind == CODING_WORKSPACE_KIND)
                    .map(|workspace| {
                        CodingWorkspaceView::new(workspace, self.is_active(&workspace.id))
                    })
                    .collect()
            })
    }

    async fn touch(&self, id: &str) -> Result<(), WorkspaceError> {
        self.inner
            .store
            .touch_coding_workspace(id.to_owned(), now_ms())
            .await
            .map_err(|_| internal())
    }

    async fn record_failure(&self, id: &str, message: &str) {
        let message = bounded(message, 300);
        let _ = self
            .inner
            .store
            .set_coding_workspace_state(id.to_owned(), "error", Some(message))
            .await;
    }

    async fn record_missing_files(&self, id: &str) {
        let _ = self
            .inner
            .store
            .set_coding_workspace_state(id.to_owned(), "error", Some(MISSING_FILES_CODE.to_owned()))
            .await;
    }

    async fn limits(&self) -> Result<Limits, WorkspaceError> {
        let store = &self.inner.store;
        Ok(Limits {
            cpus: store
                .coding_workspace_cpus()
                .await
                .map_err(|_| internal())? as u32,
            memory_mb: store
                .coding_workspace_memory_mb()
                .await
                .map_err(|_| internal())?,
            home_mb: store
                .coding_workspace_home_mb()
                .await
                .map_err(|_| internal())?,
        })
    }

    fn layout(&self, id: &str) -> WorkspaceLayout {
        WorkspaceLayout::new(&self.inner.workspaces_dir, id)
    }

    /// Allocate the host paths for a delegated agent without creating a VM or
    /// workspace row. The store inserts the returned descriptor atomically with
    /// the delegation record.
    pub async fn prepare_agent_workspace(
        &self,
        title: &str,
    ) -> Result<NewCodingWorkspace, WorkspaceError> {
        let _create = self.inner.create_lock.lock().await;
        let title = title.trim().chars().take(120).collect::<String>();
        let title = validate_title(if title.is_empty() {
            DEFAULT_TITLE
        } else {
            &title
        })?;
        let live = self
            .inner
            .store
            .list_coding_workspaces(false)
            .await
            .map_err(|_| internal())?;
        let max = self
            .inner
            .store
            .coding_max_workspaces()
            .await
            .map_err(|_| internal())?;
        if self
            .inner
            .store
            .coding_workspace_quota()
            .is_some_and(|limit| live.len() as i64 >= limit)
        {
            return Err(WorkspaceError::QuotaExceeded);
        }
        if live.len() as u64 >= max {
            return Err(WorkspaceError::Limit);
        }
        let id = Uuid::new_v4().to_string();
        let layout = self.layout(&id);
        layout.create().map_err(|_| {
            WorkspaceError::Runtime("The workspace directory could not be created.".to_owned())
        })?;
        let runtime_version = self.inner.runtime.status().await.current;
        Ok(NewCodingWorkspace {
            id,
            title,
            conversation_id: None,
            root_path: layout.root().display().to_string(),
            home_path: layout.home().display().to_string(),
            runtime_version,
        })
    }

    /// Remove host paths allocated before a store transaction that did not
    /// commit (or when an idempotent delegation already owned another row).
    pub fn discard_agent_workspace(&self, id: &str) -> Result<(), WorkspaceError> {
        self.layout(id).remove().map_err(|_| {
            WorkspaceError::Runtime(
                "The uncommitted workspace directory could not be removed.".to_owned(),
            )
        })
    }

    // ---- create / start / stop -------------------------------------------

    pub async fn create(
        &self,
        title: Option<&str>,
        conversation_id: Option<&str>,
    ) -> Result<CodingWorkspaceView, WorkspaceError> {
        let _create = self.inner.create_lock.lock().await;
        let title = match title {
            Some(value) => validate_title(value)?,
            None => DEFAULT_TITLE.to_owned(),
        };
        let conversation_id = conversation_id
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        if let Some(conversation_id) = conversation_id.as_deref() {
            let exists = self
                .inner
                .store
                .get_conversation(conversation_id.to_owned())
                .await
                .map_err(|_| internal())?
                .is_some();
            if !exists {
                return Err(WorkspaceError::InvalidConversation);
            }
        }
        let live = self
            .inner
            .store
            .list_coding_workspaces(false)
            .await
            .map_err(|_| internal())?;
        if let Some(conversation_id) = conversation_id.as_deref()
            && live
                .iter()
                .any(|workspace| workspace.conversation_id.as_deref() == Some(conversation_id))
        {
            return Err(WorkspaceError::Exists);
        }
        let max = self
            .inner
            .store
            .coding_max_workspaces()
            .await
            .map_err(|_| internal())?;
        if self
            .inner
            .store
            .coding_workspace_quota()
            .is_some_and(|limit| live.len() as i64 >= limit)
        {
            return Err(WorkspaceError::QuotaExceeded);
        }
        if live.len() as u64 >= max {
            return Err(WorkspaceError::Limit);
        }

        let id = Uuid::new_v4().to_string();
        let layout = self.layout(&id);
        layout.create().map_err(|_| {
            WorkspaceError::Runtime("The workspace directory could not be created.".to_owned())
        })?;
        let runtime_version = self.inner.runtime.status().await.current;
        let created = match self
            .inner
            .store
            .create_coding_workspace(NewCodingWorkspace {
                id: id.clone(),
                title,
                conversation_id,
                root_path: layout.root().display().to_string(),
                home_path: layout.home().display().to_string(),
                runtime_version,
            })
            .await
        {
            Ok(workspace) => workspace,
            Err(error) => {
                let _ = layout.remove();
                let text = error.to_string();
                if text.contains("already has a coding workspace") {
                    return Err(WorkspaceError::Exists);
                }
                if text == eggui_store::CODING_WORKSPACE_QUOTA_EXCEEDED {
                    return Err(WorkspaceError::QuotaExceeded);
                }
                return Err(WorkspaceError::Runtime(
                    "The coding workspace could not be created.".to_owned(),
                ));
            }
        };
        self.inner
            .store
            .set_coding_workspace_state(created.id.clone(), "stopped", None)
            .await
            .map_err(|_| internal())?;
        self.refresh(&created.id).await
    }

    pub async fn start(&self, id: &str) -> Result<CodingWorkspaceView, WorkspaceError> {
        // Serialise the limit decision with every other start.
        let _start = self.inner.start_lock.lock().await;
        let lock = self.lock_for(id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(WorkspaceError::Busy);
        };
        let _active = self.mark_active(id);
        let workspace = self.live_workspace(id).await?;
        if workspace.state == "deleting" {
            return Err(WorkspaceError::Busy);
        }
        if let Some(code) = self.helper_exit(id).await {
            self.record_failure(id, &format!("The coding VM exited with code {code}."))
                .await;
        }
        if self.has_helper(id).await && workspace.state == "running" {
            self.touch(id).await?;
            return self.refresh(id).await;
        }
        if self.has_helper(id).await {
            self.stop_helper(id, STOP_GRACE)
                .await
                .map_err(WorkspaceError::Runtime)?;
        }
        self.ensure_running_slot(id).await?;

        let layout = self.layout(id);
        if !layout.root().is_dir() {
            self.record_missing_files(id).await;
            return Err(WorkspaceError::Runtime(
                "The workspace files are missing.".to_owned(),
            ));
        }
        let limits = self.limits().await?;
        let spec = RunSpec {
            image: WORKSPACE_IMAGE.to_owned(),
            image_digest: None,
            workspace_root: layout.root(),
            home: layout.home(),
            home_size_mb: limits.home_mb,
            seed_dir: None,
            cpus: limits.cpus,
            memory_mb: limits.memory_mb,
            rootfs_size_mb: DEFAULT_ROOTFS_MB,
            network: NetworkMode::Nat,
            user: "root".to_owned(),
            // Populates the guest environment; until then the image
            // default is preserved exactly.
            env: Vec::new(),
            command: WORKSPACE_COMMAND
                .iter()
                .map(|part| (*part).to_owned())
                .collect(),
        };
        let helper = self
            .spawn_ready(id, &layout, spec, self.boot_timeout())
            .await?;
        self.put_helper(id.to_owned(), helper).await;
        self.inner
            .store
            .set_coding_workspace_state(id.to_owned(), "running", None)
            .await
            .map_err(|_| internal())?;
        self.touch(id).await?;
        self.refresh(id).await
    }

    async fn start_error(&self, id: &str, error: RuntimeError) -> WorkspaceError {
        match error {
            RuntimeError::NotInstalled | RuntimeError::Unsupported => {
                self.record_failure(id, "The coding runtime is not installed.")
                    .await;
                WorkspaceError::RuntimeNotReady
            }
            other => {
                let mut message = other.message();
                let base = self.layout(id).base().display().to_string();
                if !base.is_empty() {
                    message = message.replace(&base, "");
                }
                let message = bounded(&message, 300);
                self.record_failure(id, &message).await;
                WorkspaceError::Runtime(message)
            }
        }
    }

    /// A path-free, bounded diagnostic for `last_error`.
    async fn detail(&self, helper: &RunningHelper, layout: &WorkspaceLayout) -> String {
        helper.drain_stderr(STDERR_DRAIN_GRACE).await;
        let tail = helper.stderr_tail(8).join(" | ");
        let mut text = tail;
        for prefix in [
            layout.base().display().to_string(),
            layout.root().display().to_string(),
        ] {
            if !prefix.is_empty() {
                text = text.replace(&prefix, "");
            }
        }
        let text = bounded(&text, 300);
        if text.is_empty() {
            "The coding VM did not become ready.".to_owned()
        } else {
            text
        }
    }

    /// Spawn one helper and wait for its ready marker.
    ///
    /// A VM stopped a moment ago can still hold its block devices while
    /// Virtualization releases them; the next create then fails with an opaque
    /// `VZErrorDomain Code=2`. Retry exactly once after a short settle when the
    /// failure looks like that transient case, and never for a configuration,
    /// path or image error.
    async fn spawn_ready(
        &self,
        id: &str,
        layout: &WorkspaceLayout,
        spec: RunSpec,
        timeout: Duration,
    ) -> Result<RunningHelper, WorkspaceError> {
        let mut last: Option<String> = None;
        for attempt in 0..2 {
            let mut helper = match self.inner.runtime.run(spec.clone()).await {
                Ok(helper) => helper,
                Err(error) => return Err(self.start_error(id, error).await),
            };
            if helper.wait_ready(timeout).await {
                return Ok(helper);
            }
            let detail = self.detail(&helper, layout).await;
            let transient = is_transient_boot_failure(&detail);
            let _ = helper.stop(Duration::from_secs(2)).await;
            last = Some(detail);
            if attempt == 0 && transient {
                tokio::time::sleep(BOOT_RETRY_SETTLE).await;
                continue;
            }
            break;
        }
        let detail = last.unwrap_or_else(|| "The coding VM did not start.".to_owned());
        self.record_failure(id, &detail).await;
        Err(WorkspaceError::Runtime(detail))
    }

    /// Enforce `coding_max_running_workspaces` with an LRU idle stop. Never
    /// stops an active workspace; when none is idle the start is refused.
    async fn ensure_running_slot(&self, id: &str) -> Result<(), WorkspaceError> {
        let max = self
            .inner
            .store
            .coding_max_running_workspaces()
            .await
            .map_err(|_| internal())? as usize;
        if self.running_count().await < max {
            return Ok(());
        }
        let running: HashSet<String> = self.helper_ids().await.into_iter().collect();
        let mut rows = self
            .inner
            .store
            .list_coding_workspaces(false)
            .await
            .map_err(|_| internal())?;
        rows.retain(|workspace| {
            workspace.id != id && workspace.state == "running" && running.contains(&workspace.id)
        });
        rows.sort_by_key(|workspace| workspace.last_used_at_ms);
        for candidate in rows {
            if self.is_active(&candidate.id) {
                continue;
            }
            let lock = self.lock_for(&candidate.id);
            let Ok(_guard) = lock.try_lock() else {
                continue;
            };
            let _active = self.mark_active(&candidate.id);
            if !self.has_helper(&candidate.id).await {
                continue;
            }
            if self
                .stop_helper(&candidate.id, IDLE_STOP_GRACE)
                .await
                .is_ok()
            {
                let _ = self
                    .inner
                    .store
                    .set_coding_workspace_state(candidate.id.clone(), "stopped", None)
                    .await;
                return Ok(());
            }
        }
        Err(WorkspaceError::Limit)
    }

    pub async fn stop(&self, id: &str) -> Result<CodingWorkspaceView, WorkspaceError> {
        let lock = self.lock_for(id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(WorkspaceError::Busy);
        };
        let _active = self.mark_active(id);
        let workspace = self.live_workspace(id).await?;
        if workspace.state == "deleting" {
            return Err(WorkspaceError::Busy);
        }
        if let Err(message) = self.stop_helper(id, STOP_GRACE).await {
            self.record_failure(id, &message).await;
            return Err(WorkspaceError::Runtime(message));
        }
        self.inner
            .store
            .set_coding_workspace_state(id.to_owned(), "stopped", None)
            .await
            .map_err(|_| internal())?;
        self.touch(id).await?;
        self.refresh(id).await
    }

    // ---- coding ----------------------------------------------------

    /// Start (or restart) one workspace VM as CodeGG's embedding host.
    ///
    /// This is the only path that boots the pinned coding image. An older
    /// probe/sleep helper is stopped first, because one workspace runs one
    /// guest process. The seed directory is created empty (the helper's
    /// `--seed-dir` mount target) and nothing is written into it: the provider
    /// descriptor travels on stdin only. The returned pipes belong to the host
    /// client; the supervisor keeps the helper so stop, idle stop and shutdown
    /// still reach it.
    pub async fn start_coding(
        &self,
        id: &str,
        launch: &CodingLaunch,
    ) -> Result<CodingPipes, WorkspaceError> {
        let lock = self.lock_for(id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(WorkspaceError::Busy);
        };
        let _active = self.mark_active(id);
        let workspace = self.live_workspace(id).await?;
        if workspace.state == "deleting" {
            return Err(WorkspaceError::Busy);
        }
        if let Some(code) = self.helper_exit(id).await {
            self.record_failure(id, &format!("The coding VM exited with code {code}."))
                .await;
        }
        // One guest process per workspace: a sleep helper makes way for
        // CodeGG, and a stale coding helper is replaced by a fresh one.
        if self.has_helper(id).await {
            self.stop_helper(id, STOP_GRACE)
                .await
                .map_err(WorkspaceError::Runtime)?;
            let _ = self
                .inner
                .store
                .set_coding_workspace_state(id.to_owned(), "stopped", None)
                .await;
        }
        self.ensure_running_slot(id).await?;

        let layout = self.layout(id);
        if !layout.root().is_dir() {
            self.record_missing_files(id).await;
            return Err(WorkspaceError::Runtime(
                "The workspace files are missing.".to_owned(),
            ));
        }

        let limits = self.limits().await?;
        let spec = RunSpec {
            image: launch.image.clone(),
            image_digest: launch.image_digest.clone(),
            workspace_root: layout.root(),
            home: layout.home(),
            home_size_mb: limits.home_mb,
            seed_dir: None,
            cpus: limits.cpus,
            memory_mb: limits.memory_mb,
            rootfs_size_mb: DEFAULT_ROOTFS_MB,
            network: launch.network,
            user: "root".to_owned(),
            env: launch.env.clone(),
            command: launch.command.clone(),
        };
        let mut helper = match self
            .spawn_ready(id, &layout, spec, self.boot_timeout())
            .await
        {
            Ok(helper) => helper,
            Err(error) => {
                return Err(error);
            }
        };
        let pid = helper.pid();
        let stdin = helper.stdin.take();
        let stdout = helper.stdout.take();
        self.put_helper(id.to_owned(), helper).await;
        let (Some(stdin), Some(stdout)) = (stdin, stdout) else {
            let _ = self.stop_helper(id, STOP_GRACE).await;
            let message = "The coding VM did not expose its standard streams.".to_owned();
            self.record_failure(id, &message).await;
            return Err(WorkspaceError::Runtime(message));
        };
        self.inner
            .store
            .set_coding_workspace_state(id.to_owned(), "running", None)
            .await
            .map_err(|_| internal())?;
        self.touch(id).await?;
        Ok(CodingLaunch::pipes(stdin, stdout, pid))
    }

    /// True while the helper is present and has not exited. A dead helper is
    /// removed so the next start does not wait on it.
    pub async fn helper_is_alive(&self, id: &str) -> bool {
        let mut helpers = self.inner.helpers.lock().await;
        let Some(helper) = helpers.get_mut(id) else {
            return false;
        };
        match helper.try_wait() {
            Ok(Some(_)) | Err(_) => {
                helpers.remove(id);
                false
            }
            Ok(None) => true,
        }
    }

    /// Bounded, path-free stderr tail for the crash diagnostic. It never enters
    /// a tool result or a log line; the caller decides what to keep.
    pub async fn helper_stderr_tail(&self, id: &str, lines: usize) -> Vec<String> {
        let mut helpers = self.inner.helpers.lock().await;
        let Some(helper) = helpers.get_mut(id) else {
            return Vec::new();
        };
        helper.drain_stderr(STDERR_DRAIN_GRACE).await;
        helper.stderr_tail(lines)
    }

    /// The helper exited on its own. Record `error` with a path-free message
    /// and keep the workspace and its files.
    pub async fn record_helper_crash(&self, id: &str, detail: &str) {
        let message = bounded(detail, 300);
        self.record_failure(id, &message).await;
    }

    /// Stop the coding VM and remove the seed directory. The workspace row and
    /// its files remain; a later call starts a new helper.
    pub async fn stop_coding(&self, id: &str) -> Result<(), WorkspaceError> {
        let lock = self.lock_for(id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(WorkspaceError::Busy);
        };
        let _active = self.mark_active(id);
        let _ = self.live_workspace(id).await?;
        if let Err(message) = self.stop_helper(id, STOP_GRACE).await {
            self.record_failure(id, &message).await;
            return Err(WorkspaceError::Runtime(message));
        }
        let _ = self
            .inner
            .store
            .set_coding_workspace_state(id.to_owned(), "stopped", None)
            .await;
        let _ = self.touch(id).await;
        Ok(())
    }

    // ---- bot checks ------------------------------------------------

    /// The bot's dedicated check workspace.
    ///
    /// It is an ordinary workspace row with `kind='check'`, created lazily and
    /// mapped to the bot through `bot_check_workspaces`. This never starts a
    /// VM: each check run starts its own one-shot helper. The live-workspace
    /// cap applies exactly as it does to an owner workspace, so a full store
    /// refuses the check workspace rather than evicting anything.
    pub async fn ensure_check_workspace(
        &self,
        bot_id: &str,
        bot_name: &str,
    ) -> Result<CodingWorkspace, WorkspaceError> {
        // Serialise the cap decision with every workspace create.
        let _create = self.inner.create_lock.lock().await;
        if let Some(existing) = self
            .inner
            .store
            .bot_check_workspace(bot_id.to_owned())
            .await
            .map_err(|_| internal())?
            && existing.workspace.deleted_at_ms.is_none()
        {
            return Ok(existing.workspace);
        }
        let live = self
            .inner
            .store
            .list_coding_workspaces(false)
            .await
            .map_err(|_| internal())?;
        let max = self
            .inner
            .store
            .coding_max_workspaces()
            .await
            .map_err(|_| internal())?;
        if self
            .inner
            .store
            .coding_workspace_quota()
            .is_some_and(|limit| live.len() as i64 >= limit)
        {
            return Err(WorkspaceError::QuotaExceeded);
        }
        if live.len() as u64 >= max {
            return Err(WorkspaceError::Limit);
        }

        let id = Uuid::new_v4().to_string();
        let layout = self.layout(&id);
        layout.create().map_err(|_| {
            WorkspaceError::Runtime(
                "The check workspace directory could not be created.".to_owned(),
            )
        })?;
        let runtime_version = self.inner.runtime.status().await.current;
        let created = match self
            .inner
            .store
            .create_check_workspace(NewCodingWorkspace {
                id: id.clone(),
                title: check_workspace_title(bot_name),
                conversation_id: None,
                root_path: layout.root().display().to_string(),
                home_path: layout.home().display().to_string(),
                runtime_version,
            })
            .await
        {
            Ok(workspace) => workspace,
            Err(error) => {
                let _ = layout.remove();
                if error.0 == eggui_store::CODING_WORKSPACE_QUOTA_EXCEEDED {
                    return Err(WorkspaceError::QuotaExceeded);
                }
                return Err(check_workspace_error());
            }
        };
        if self
            .inner
            .store
            .set_coding_workspace_state(created.id.clone(), "stopped", None)
            .await
            .is_err()
            || self
                .inner
                .store
                .set_bot_check_workspace(bot_id.to_owned(), created.id.clone())
                .await
                .is_err()
        {
            // Without the mapping the workspace is unreachable: remove it
            // rather than leave an orphaned check directory behind.
            let _ = layout.remove();
            let _ = self
                .inner
                .store
                .soft_delete_coding_workspace(created.id.clone(), now_ms())
                .await;
            return Err(check_workspace_error());
        }
        self.live_workspace(&created.id).await
    }

    /// Run one check script once in its workspace and return a bounded result.
    ///
    /// The launch is deliberately narrower than a coding start: the workspace
    /// image, the workspace root/home only, the selected network mode, no seed
    /// directory and an environment of exactly `HOME`, `PATH` and `LANG`.
    /// There is no provider descriptor and no credential, and the language-aware
    /// derived script path is re-validated here.
    pub(crate) async fn run_check_once(
        &self,
        workspace: &CodingWorkspace,
        script_relative: &str,
        language: CheckLanguage,
        network: NetworkMode,
        timeout: Duration,
    ) -> Result<CheckRunOutput, CheckRunError> {
        if workspace.kind != CHECK_WORKSPACE_KIND {
            return Err(CheckRunError::Failed(
                "A check runs only in its check workspace.".to_owned(),
            ));
        }
        if workspace.deleted_at_ms.is_some() || workspace.state == "deleting" {
            return Err(CheckRunError::Busy);
        }
        check_runner::validate_script_path(script_relative, language)?;
        let lock = self.lock_for(&workspace.id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(CheckRunError::Busy);
        };
        let _active = self.mark_active(&workspace.id);
        self.ensure_running_slot(&workspace.id)
            .await
            .map_err(check_slot_error)?;

        let layout = self.layout(&workspace.id);
        if !layout.root().is_dir() {
            self.record_missing_files(&workspace.id).await;
            return Err(CheckRunError::Failed(
                "The check workspace files are missing.".to_owned(),
            ));
        }
        // The derived script must be a real file below the root. The guard
        // refuses a symlinked `checks` directory as well.
        let guard = WorkspacePaths::new(layout.root()).map_err(|_| {
            CheckRunError::Failed("The check workspace files are missing.".to_owned())
        })?;
        if guard.resolve_existing(script_relative).is_err() {
            return Err(CheckRunError::Failed(
                "The check script was not found.".to_owned(),
            ));
        }
        // A failed or timed-out run must never read the previous run's output.
        let _ = std::fs::remove_dir_all(layout.root().join(check_runner::CHECK_MARKER_DIR));
        let limits = self.limits().await.map_err(|_| {
            CheckRunError::Failed("The check workspace limits could not be read.".to_owned())
        })?;
        let spec = check_run_spec(
            &layout,
            limits.cpus,
            limits.memory_mb,
            limits.home_mb,
            script_relative,
            language,
            network,
        );
        let result = self
            .execute_check(&workspace.id, &layout, spec, timeout)
            .await;
        // A check always leaves its workspace stopped; the VM does not outlive
        // the run.
        let _ = self
            .inner
            .store
            .set_coding_workspace_state(workspace.id.clone(), "stopped", None)
            .await;
        let _ = self.touch(&workspace.id).await;
        result
    }

    /// Start one check helper, wait for readiness, then poll it until it exits
    /// or the run timeout elapses. The helper joins the registry while it runs,
    /// so the running cap counts it and a stop/delete or shutdown still reaches
    /// it.
    async fn execute_check(
        &self,
        id: &str,
        layout: &WorkspaceLayout,
        spec: RunSpec,
        timeout: Duration,
    ) -> Result<CheckRunOutput, CheckRunError> {
        let mut helper = self
            .inner
            .runtime
            .run(spec)
            .await
            .map_err(|error| self.check_runtime_error(layout, error))?;
        let boot_deadline = Instant::now() + self.boot_timeout();
        let mut ready = false;
        loop {
            if helper.wait_ready(CHECK_READY_POLL).await {
                ready = true;
                break;
            }
            if !matches!(helper.try_wait(), Ok(None)) {
                break;
            }
            if Instant::now() >= boot_deadline {
                break;
            }
        }
        if !ready {
            let detail = self.detail(&helper, layout).await;
            let _ = helper.stop(Duration::from_secs(2)).await;
            return Err(CheckRunError::Failed(detail));
        }
        self.put_helper(id.to_owned(), helper).await;

        let deadline = Instant::now() + timeout;
        let mut helper_status = None;
        let mut timed_out = false;
        loop {
            if let Some(code) = self.helper_exit(id).await {
                helper_status = Some(code);
                break;
            }
            if !self.has_helper(id).await {
                // A concurrent stop took the helper; read what the wrapper
                // managed to write before it stopped.
                break;
            }
            if Instant::now() >= deadline {
                timed_out = true;
                break;
            }
            tokio::time::sleep(CHECK_POLL).await;
        }
        if timed_out
            && let Some(mut helper) = self.take_helper(id).await
            && let Ok(status) = helper.stop(Duration::from_secs(1)).await
        {
            helper_status = status.code().or(helper_status);
        }
        Ok(check_runner::read_check_output(
            &layout.root(),
            helper_status,
            timed_out,
        ))
    }

    /// A bounded, path-free check failure. A missing runtime is its own state
    /// so the service can report `runtime_unavailable` without a host path.
    fn check_runtime_error(&self, layout: &WorkspaceLayout, error: RuntimeError) -> CheckRunError {
        match error {
            RuntimeError::NotInstalled
            | RuntimeError::Unsupported
            | RuntimeError::UnknownVersion(_) => CheckRunError::RuntimeUnavailable,
            other => {
                let mut message = other.message();
                for prefix in [
                    self.inner.workspaces_dir.display().to_string(),
                    layout.root().display().to_string(),
                    layout.base().display().to_string(),
                ] {
                    if !prefix.is_empty() {
                        message = message.replace(&prefix, "");
                    }
                }
                CheckRunError::Failed(bounded(&message, 300))
            }
        }
    }

    // ---- probe / measure --------------------------------------------------

    pub async fn probe(&self, id: &str) -> Result<WorkspaceProbeResult, WorkspaceError> {
        let lock = self.lock_for(id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(WorkspaceError::Busy);
        };
        let _active = self.mark_active(id);
        let workspace = self.live_workspace(id).await?;
        if workspace.state == "deleting" {
            return Err(WorkspaceError::Busy);
        }
        if let Err(message) = self.stop_helper(id, IDLE_STOP_GRACE).await {
            self.record_failure(id, &message).await;
            return Err(WorkspaceError::Runtime(message));
        }
        // The helper process exits before its Virtualization XPC service
        // releases the home image, so a probe started in the same tick can lose
        // the lock and report a false failure. Let teardown settle first.
        tokio::time::sleep(PROBE_SETTLE).await;
        let layout = self.layout(id);
        if !layout.root().is_dir() {
            self.record_missing_files(id).await;
            return Err(WorkspaceError::Runtime(
                "The workspace files are missing.".to_owned(),
            ));
        }
        // A probe helper counts against the running limit like any other.
        self.ensure_running_slot(id).await?;
        let probe_file = layout.root().join(PROBE_FILE_NAME);
        let _ = std::fs::remove_file(&probe_file);
        let limits = self.limits().await?;
        let spec = RunSpec {
            image: WORKSPACE_IMAGE.to_owned(),
            image_digest: None,
            workspace_root: layout.root(),
            home: layout.home(),
            home_size_mb: limits.home_mb,
            seed_dir: None,
            cpus: limits.cpus,
            memory_mb: limits.memory_mb,
            rootfs_size_mb: DEFAULT_ROOTFS_MB,
            network: NetworkMode::Nat,
            user: "root".to_owned(),
            env: Vec::new(),
            command: PROBE_COMMAND
                .iter()
                .map(|part| (*part).to_owned())
                .collect(),
        };
        let started = std::time::Instant::now();
        let mut exit_ok = false;
        let mut failure: Option<String> = None;
        let mut output = String::new();
        for attempt in 0..2 {
            output.clear();
            let mut helper = match self.inner.runtime.run(spec.clone()).await {
                Ok(helper) => helper,
                Err(error) => return Err(self.start_error(id, error).await),
            };
            if let Some(mut stdout) = helper.stdout.take() {
                let _ = tokio::time::timeout(
                    PROBE_TIMEOUT,
                    tokio::io::AsyncReadExt::read_to_string(&mut stdout, &mut output),
                )
                .await;
            }
            let status = tokio::time::timeout(PROBE_TIMEOUT, helper.wait()).await;
            if status.is_err() {
                let _ = helper.stop(Duration::from_secs(1)).await;
                let message = "The workspace probe timed out.".to_owned();
                self.record_failure(id, &message).await;
                return Err(WorkspaceError::Runtime(message));
            }
            exit_ok = matches!(status, Ok(Ok(status)) if status.success());
            failure = None;
            if !exit_ok {
                // A probe that fails must say why. The helper's bounded stderr
                // is path-stripped, so the workspace row explains the failure
                // without leaking a host path.
                let detail = self.detail(&helper, &layout).await;
                let transient = is_transient_boot_failure(&detail);
                failure = Some(detail);
                if attempt == 0 && transient {
                    // The previous VM's block devices may still be releasing;
                    // one bounded retry turns a transient create failure into a
                    // real probe result.
                    drop(helper);
                    tokio::time::sleep(BOOT_RETRY_SETTLE).await;
                    continue;
                }
            }
            break;
        }
        let host_value = std::fs::read_to_string(&probe_file).unwrap_or_default();
        let verified = host_value.trim_end() == PROBE_MARKER;
        let ok = verified && exit_ok && workspace::parse_probe_output(&output);
        let bytes = std::fs::metadata(&probe_file)
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        self.inner
            .store
            .set_coding_workspace_state(id.to_owned(), "stopped", failure)
            .await
            .map_err(|_| internal())?;
        self.touch(id).await?;
        Ok(WorkspaceProbeResult {
            ok,
            verified,
            bytes,
            duration_ms: started.elapsed().as_millis() as i64,
        })
    }

    pub async fn measure(&self, id: &str) -> Result<CodingWorkspaceView, WorkspaceError> {
        let lock = self.lock_for(id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(WorkspaceError::Busy);
        };
        let _active = self.mark_active(id);
        let workspace = self.live_workspace(id).await?;
        if workspace.state == "deleting" {
            return Err(WorkspaceError::Busy);
        }
        let layout = self.layout(id);
        if !layout.root().is_dir() {
            self.record_missing_files(id).await;
            return Err(WorkspaceError::Runtime(
                "The workspace files are missing.".to_owned(),
            ));
        }
        let bytes = workspace::directory_bytes(&layout.root())
            .await
            .saturating_add(workspace::home_bytes(&layout.home()).await);
        self.inner
            .store
            .set_coding_workspace_size(id.to_owned(), bytes, now_ms())
            .await
            .map_err(|_| internal())?;
        self.touch(id).await?;
        self.refresh(id).await
    }

    // ---- files ------------------------------------------------------------

    pub async fn files(
        &self,
        id: &str,
        relative: &str,
    ) -> Result<WorkspaceListingView, WorkspaceError> {
        let lock = self.lock_for(id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(WorkspaceError::Busy);
        };
        let _active = self.mark_active(id);
        let workspace = self.live_workspace(id).await?;
        if workspace.state == "deleting" {
            return Err(WorkspaceError::Busy);
        }
        let layout = self.layout(id);
        if !layout.root().is_dir() {
            self.record_missing_files(id).await;
            return Err(WorkspaceError::Runtime(
                "The workspace files are missing.".to_owned(),
            ));
        }
        let guard = WorkspacePaths::new(layout.root()).map_err(path_error)?;
        let directory = guard.resolve(relative).map_err(path_error)?;
        let metadata = std::fs::symlink_metadata(&directory).map_err(|_| {
            WorkspaceError::InvalidPath("That path does not exist in the workspace.".to_owned())
        })?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(WorkspaceError::InvalidPath(
                "That path is not a directory.".to_owned(),
            ));
        }
        let (entries, truncated) = workspace::list_directory(&directory).map_err(|_| {
            WorkspaceError::Runtime("The workspace could not be listed.".to_owned())
        })?;
        self.touch(id).await?;
        Ok(WorkspaceListingView {
            path: normalize_relative(relative),
            entries,
            truncated,
        })
    }

    pub async fn delete_files(
        &self,
        id: &str,
        paths: &[String],
    ) -> Result<WorkspaceDeleteReport, WorkspaceError> {
        let lock = self.lock_for(id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(WorkspaceError::Busy);
        };
        let _active = self.mark_active(id);
        let workspace = self.live_workspace(id).await?;
        if workspace.state == "deleting" {
            return Err(WorkspaceError::Busy);
        }
        let layout = self.layout(id);
        if !layout.root().is_dir() {
            self.record_missing_files(id).await;
            return Err(WorkspaceError::Runtime(
                "The workspace files are missing.".to_owned(),
            ));
        }
        let guard = WorkspacePaths::new(layout.root()).map_err(path_error)?;
        let mut report = WorkspaceDeleteReport {
            deleted: Vec::new(),
            failed: Vec::new(),
        };
        for path in paths {
            match guard.resolve_existing(path) {
                Ok(target) => match workspace::delete_entry(&target) {
                    Ok(()) => report.deleted.push(path.clone()),
                    Err(_) => report.failed.push(WorkspaceDeleteFailure {
                        path: path.clone(),
                        code: "delete_failed",
                    }),
                },
                Err(error) => report.failed.push(WorkspaceDeleteFailure {
                    path: path.clone(),
                    code: error.code(),
                }),
            }
        }
        self.touch(id).await?;
        Ok(report)
    }

    // ---- workspace tools -----------------------------------

    /// The lifecycle every host-side workspace tool shares: the per-workspace
    /// lock, the busy marker a long CodeGG turn holds, the `deleting` refusal
    /// and the missing-files repair. The returned guard keeps the lock and the
    /// active marker alive for the whole file operation.
    async fn begin_file_operation(&self, id: &str) -> Result<FileOperation, WorkspaceToolError> {
        if self.is_active(id) {
            return Err(WorkspaceToolError::Busy);
        }
        let Ok(lock) = self.lock_for(id).try_lock_owned() else {
            return Err(WorkspaceToolError::Busy);
        };
        let active = self.mark_active(id);
        let workspace = self
            .live_workspace(id)
            .await
            .map_err(|error| tool_lifecycle_error(&error))?;
        if workspace.state == "deleting" || workspace.kind != CODING_WORKSPACE_KIND {
            return Err(WorkspaceToolError::NotFound);
        }
        let layout = self.layout(id);
        if !layout.root().is_dir() {
            self.record_missing_files(id).await;
            return Err(WorkspaceToolError::Failed(
                "The workspace files are missing.".to_owned(),
            ));
        }
        let guard = WorkspacePaths::new(layout.root()).map_err(|_| {
            WorkspaceToolError::Failed("The workspace files are missing.".to_owned())
        })?;
        Ok(FileOperation {
            _lock: lock,
            _active: active,
            guard,
        })
    }

    async fn touch_or_fail(&self, id: &str) -> Result<(), WorkspaceToolError> {
        self.touch(id).await.map_err(|_| {
            WorkspaceToolError::Failed("The workspace could not be updated.".to_owned())
        })
    }

    /// One bounded directory tree, host-side, while the VM is stopped.
    pub(crate) async fn list_workspace_tree(
        &self,
        id: &str,
        relative: &str,
        depth: u8,
    ) -> Result<(Vec<serde_json::Value>, bool), WorkspaceToolError> {
        let operation = self.begin_file_operation(id).await?;
        let listing = tools::list_tree(&operation.guard, relative, depth)?;
        self.touch_or_fail(id).await?;
        Ok(listing)
    }

    pub(crate) async fn read_workspace_file(
        &self,
        id: &str,
        relative: &str,
        offset: u64,
        limit: usize,
    ) -> Result<tools::FileRead, WorkspaceToolError> {
        let operation = self.begin_file_operation(id).await?;
        let read = tools::read_file(&operation.guard, relative, offset, limit)?;
        self.touch_or_fail(id).await?;
        Ok(read)
    }

    pub(crate) async fn existing_write_file_size(
        &self,
        id: &str,
        relative: &str,
        mode: tools::WriteMode,
    ) -> Result<Option<u64>, WorkspaceToolError> {
        let operation = self.begin_file_operation(id).await?;
        tools::existing_write_file_size(&operation.guard, relative, mode)
    }

    pub(crate) async fn preview_workspace_edit_sizes(
        &self,
        id: &str,
        relative: &str,
        old: &str,
        new: &str,
        replace_all: bool,
        max_bytes: usize,
    ) -> Result<(u64, u64), WorkspaceToolError> {
        let operation = self.begin_file_operation(id).await?;
        tools::preview_edit_sizes(&operation.guard, relative, old, new, replace_all, max_bytes)
    }

    pub(crate) async fn write_workspace_file(
        &self,
        id: &str,
        relative: &str,
        content: &[u8],
        mode: tools::WriteMode,
    ) -> Result<tools::FileWrite, WorkspaceToolError> {
        let operation = self.begin_file_operation(id).await?;
        let write = tools::write_file(&operation.guard, relative, content, mode)?;
        self.touch_or_fail(id).await?;
        Ok(write)
    }

    pub(crate) async fn edit_workspace_file(
        &self,
        id: &str,
        relative: &str,
        old: &str,
        new: &str,
        replace_all: bool,
        max_bytes: usize,
    ) -> Result<tools::FileEdit, WorkspaceToolError> {
        let operation = self.begin_file_operation(id).await?;
        let edit = tools::edit_file(&operation.guard, relative, old, new, replace_all, max_bytes)?;
        self.touch_or_fail(id).await?;
        Ok(edit)
    }

    pub(crate) async fn search_workspace_files(
        &self,
        id: &str,
        pattern: &str,
        literal: bool,
        glob: Option<&str>,
        max_results: usize,
    ) -> Result<tools::FileSearch, WorkspaceToolError> {
        let operation = self.begin_file_operation(id).await?;
        let search = tools::search_files(&operation.guard, pattern, literal, glob, max_results)?;
        self.touch_or_fail(id).await?;
        Ok(search)
    }

    /// Run one guest command once and return its bounded capture. The VM is
    /// started for this call alone and stopped before it returns; a cancellation
    /// stops it too and produces no result. There is no host fallback.
    pub(crate) async fn run_command_once(
        &self,
        id: &str,
        argv: &[String],
        cwd: &str,
        timeout: Duration,
        cancel: &tokio::sync::watch::Receiver<bool>,
    ) -> Result<tools::ExecOutput, ExecError> {
        validate_exec_argv(argv)?;
        if self.is_active(id) {
            return Err(WorkspaceToolError::Busy.into());
        }
        let lock = self.lock_for(id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(WorkspaceToolError::Busy.into());
        };
        let _active = self.mark_active(id);
        let workspace = self
            .live_workspace(id)
            .await
            .map_err(|error| tool_lifecycle_error(&error))?;
        if workspace.state == "deleting" || workspace.kind != CODING_WORKSPACE_KIND {
            return Err(WorkspaceToolError::NotFound.into());
        }
        // A live helper is a CodeGG turn: one guest process per workspace, and a
        // second VM on the same root/home is refused rather than raced.
        if self.has_helper(id).await {
            return Err(WorkspaceToolError::Busy.into());
        }
        let layout = self.layout(id);
        if !layout.root().is_dir() {
            self.record_missing_files(id).await;
            return Err(WorkspaceToolError::Unavailable(
                "The workspace files are missing.".to_owned(),
            )
            .into());
        }
        let guard = WorkspacePaths::new(layout.root()).map_err(|_| {
            WorkspaceToolError::Unavailable("The workspace files are missing.".to_owned())
        })?;
        let guest_cwd = tools::guest_directory(cwd)?;
        if !cwd.trim().is_empty() {
            let directory = guard.resolve_existing(cwd).map_err(tools::path_error)?;
            let metadata =
                std::fs::symlink_metadata(&directory).map_err(|_| WorkspaceToolError::NotFound)?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(WorkspaceToolError::NotFound.into());
            }
        }
        // The workspace's own network mode is the egress control. A row that
        // predates a mode falls back to the Settings default.
        let configured = match workspace.network_mode.clone() {
            Some(mode) => mode,
            None => self
                .inner
                .store
                .coding_network_mode()
                .await
                .unwrap_or_else(|_| "allow".to_owned()),
        };
        let network = CodingNetwork::parse(&configured).unwrap_or(CodingNetwork::Allow);
        let proxy_url = self
            .inner
            .store
            .coding_proxy_url()
            .await
            .unwrap_or_default();
        let (helper_network, proxy_env) = network_env(network, &proxy_url)
            .map_err(|error| WorkspaceToolError::Unavailable(error.message()))?;
        let limits = self
            .limits()
            .await
            .map_err(|error| tool_lifecycle_error(&error))?;
        let capture = tools::exec_capture_relative();
        let capture_directory = layout.root().join(&capture);
        // A failed or timed-out call must never read a previous run's capture.
        let _ = std::fs::remove_dir_all(layout.root().join(tools::EXEC_MARKER_DIR));
        workspace::create_private_dir(&capture_directory).map_err(|_| {
            WorkspaceToolError::ExecFailed("The command output could not be prepared.".to_owned())
        })?;
        let mut env = vec![
            ("HOME".to_owned(), "/workspace".to_owned()),
            (
                "PATH".to_owned(),
                "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_owned(),
            ),
            ("LANG".to_owned(), "C.UTF-8".to_owned()),
        ];
        env.extend(proxy_env);
        let mut command = vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            tools::exec_wrapper(&format!("/workspace/{capture}"), &guest_cwd),
            "--".to_owned(),
        ];
        command.extend(argv.iter().cloned());
        let spec = RunSpec {
            image: WORKSPACE_IMAGE.to_owned(),
            image_digest: None,
            workspace_root: layout.root(),
            home: layout.home(),
            home_size_mb: limits.home_mb,
            seed_dir: None,
            cpus: limits.cpus,
            memory_mb: limits.memory_mb,
            rootfs_size_mb: DEFAULT_ROOTFS_MB,
            network: helper_network,
            user: "root".to_owned(),
            env,
            command,
        };
        let started = Instant::now();
        let outcome = self.execute_exec(id, &layout, spec, timeout, cancel).await;
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let output = match outcome {
            Ok((helper_status, timed_out)) => Ok(tools::read_exec_output(
                &layout.root(),
                &capture,
                helper_status,
                timed_out,
                elapsed_ms,
            )),
            Err(error) => Err(error),
        };
        // The capture directory and the VM never outlive the call, including a
        // timeout and a cancellation.
        let _ = std::fs::remove_dir_all(layout.root().join(tools::EXEC_MARKER_DIR));
        let _ = self
            .inner
            .store
            .set_coding_workspace_state(id.to_owned(), "stopped", None)
            .await;
        let _ = self.touch(id).await;
        output
    }

    /// Start one exec helper, wait for readiness, then poll until the command
    /// exits, the timeout elapses or the run is cancelled. The helper joins the
    /// running registry for the call, so a stop/delete or shutdown reaches it.
    async fn execute_exec(
        &self,
        id: &str,
        layout: &WorkspaceLayout,
        spec: RunSpec,
        timeout: Duration,
        cancel: &tokio::sync::watch::Receiver<bool>,
    ) -> Result<(Option<i32>, bool), ExecError> {
        let mut helper = self
            .inner
            .runtime
            .run(spec)
            .await
            .map_err(|error| ExecError::Tool(self.exec_runtime_error(layout, error)))?;
        let boot_deadline = Instant::now() + self.boot_timeout();
        let mut ready = false;
        loop {
            if helper.wait_ready(CHECK_READY_POLL).await {
                ready = true;
                break;
            }
            if !matches!(helper.try_wait(), Ok(None)) {
                break;
            }
            if *cancel.borrow() {
                break;
            }
            if Instant::now() >= boot_deadline {
                break;
            }
        }
        if !ready {
            let cancelled = *cancel.borrow();
            let detail = self.detail(&helper, layout).await;
            let _ = helper.stop(Duration::from_secs(2)).await;
            return Err(if cancelled {
                ExecError::Cancelled
            } else {
                ExecError::Tool(WorkspaceToolError::Unavailable(detail))
            });
        }
        self.put_helper(id.to_owned(), helper).await;
        let _ = self
            .inner
            .store
            .set_coding_workspace_state(id.to_owned(), "running", None)
            .await;
        let deadline = Instant::now() + timeout;
        let mut helper_status = None;
        let mut timed_out = false;
        let mut cancelled = false;
        loop {
            if let Some(code) = self.helper_exit(id).await {
                helper_status = Some(code);
                break;
            }
            if !self.has_helper(id).await {
                // A concurrent stop took the helper; read what it wrote.
                break;
            }
            if *cancel.borrow() {
                cancelled = true;
                break;
            }
            if Instant::now() >= deadline {
                timed_out = true;
                break;
            }
            tokio::time::sleep(CHECK_POLL).await;
        }
        if cancelled {
            let _ = self.stop_helper(id, Duration::from_secs(2)).await;
            return Err(ExecError::Cancelled);
        }
        if timed_out {
            if let Some(mut helper) = self.take_helper(id).await
                && let Ok(status) = helper.stop(Duration::from_secs(1)).await
            {
                helper_status = status.code().or(helper_status);
            }
        } else if self.has_helper(id).await {
            // The wrapper exited but something in the guest still holds the VM:
            // stop it, because no process outlives the call.
            let _ = self.stop_helper(id, Duration::from_secs(2)).await;
        }
        Ok((helper_status, timed_out))
    }

    /// A bounded, path-free exec failure. A missing runtime is its own refusal
    /// so the tool can say `workspace_unavailable` without a host path.
    fn exec_runtime_error(
        &self,
        layout: &WorkspaceLayout,
        error: RuntimeError,
    ) -> WorkspaceToolError {
        match error {
            RuntimeError::NotInstalled
            | RuntimeError::Unsupported
            | RuntimeError::UnknownVersion(_) => WorkspaceToolError::Unavailable(
                "The coding runtime is not ready. Workspace files can still be read and written."
                    .to_owned(),
            ),
            other => {
                let mut message = other.message();
                for prefix in [
                    self.inner.workspaces_dir.display().to_string(),
                    layout.root().display().to_string(),
                    layout.base().display().to_string(),
                ] {
                    if !prefix.is_empty() {
                        message = message.replace(&prefix, "");
                    }
                }
                WorkspaceToolError::Unavailable(bounded(&message, 300))
            }
        }
    }

    /// Remove the standard build artifacts when present. Every path goes back
    /// through the guard; nothing outside the root is touched.
    pub async fn clean_artifacts(&self, id: &str) -> Result<Vec<String>, WorkspaceError> {
        let lock = self.lock_for(id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(WorkspaceError::Busy);
        };
        let _active = self.mark_active(id);
        let workspace = self.live_workspace(id).await?;
        if workspace.state == "deleting" {
            return Err(WorkspaceError::Busy);
        }
        let layout = self.layout(id);
        if !layout.root().is_dir() {
            self.record_missing_files(id).await;
            return Err(WorkspaceError::Runtime(
                "The workspace files are missing.".to_owned(),
            ));
        }
        let guard = WorkspacePaths::new(layout.root()).map_err(path_error)?;
        let mut removed = Vec::new();
        for name in ARTIFACT_DIRECTORIES {
            let Ok(target) = guard.resolve_existing(name) else {
                continue;
            };
            if workspace::delete_entry(&target).is_ok() {
                removed.push(name.to_owned());
            }
        }
        self.touch(id).await?;
        Ok(removed)
    }

    // ---- delete -----------------------------------------------------------

    /// Idempotent: a live workspace is stopped, its files removed and its row
    /// tombstoned; an existing tombstone reports success without new work.
    pub async fn delete(&self, id: &str) -> Result<bool, WorkspaceError> {
        let Some(workspace) = self
            .inner
            .store
            .get_coding_workspace(id.to_owned())
            .await
            .map_err(|_| internal())?
        else {
            return Err(WorkspaceError::NotFound);
        };
        if workspace.deleted_at_ms.is_some() {
            return Ok(true);
        }
        let lock = self.lock_for(id);
        let Ok(_guard) = lock.try_lock() else {
            return Err(WorkspaceError::Busy);
        };
        let _active = self.mark_active(id);
        let Some(workspace) = self
            .inner
            .store
            .get_coding_workspace(id.to_owned())
            .await
            .map_err(|_| internal())?
        else {
            return Err(WorkspaceError::NotFound);
        };
        if workspace.deleted_at_ms.is_some() {
            return Ok(true);
        }
        let _ = self
            .inner
            .store
            .set_coding_workspace_state(id.to_owned(), "deleting", None)
            .await;
        if let Err(message) = self.stop_helper(id, STOP_GRACE).await {
            self.record_failure(id, &message).await;
            return Err(WorkspaceError::Runtime(message));
        }
        if self.layout(id).remove().is_err() {
            let message = "The workspace files could not be removed.".to_owned();
            self.record_failure(id, &message).await;
            return Err(WorkspaceError::Runtime(message));
        }
        self.inner
            .store
            .soft_delete_coding_workspace(id.to_owned(), now_ms())
            .await
            .map_err(|_| internal())?;
        Ok(true)
    }

    // ---- maintenance ------------------------------------------------------

    /// Startup reconciliation: no helper survives the server, a `deleting` row
    /// is retried, a missing root is honest `error`, and a stale `running` row
    /// becomes `stopped`.
    pub async fn reconcile(&self) -> Result<(), WorkspaceError> {
        let workspaces = self
            .inner
            .store
            .list_coding_workspaces(false)
            .await
            .map_err(|_| internal())?;
        for workspace in workspaces {
            let layout = self.layout(&workspace.id);
            if workspace.state == "deleting" {
                let _ = self.stop_helper(&workspace.id, SHUTDOWN_GRACE).await;
                let _ = layout.remove();
                let _ = self
                    .inner
                    .store
                    .soft_delete_coding_workspace(workspace.id.clone(), now_ms())
                    .await;
                continue;
            }
            if !layout.root().is_dir() {
                if workspace.state != "error"
                    || workspace.last_error.as_deref() != Some(MISSING_FILES_CODE)
                {
                    self.record_missing_files(&workspace.id).await;
                }
                continue;
            }
            if matches!(workspace.state.as_str(), "running" | "creating") {
                let _ = self
                    .inner
                    .store
                    .set_coding_workspace_state(workspace.id.clone(), "stopped", None)
                    .await;
            }
        }
        Ok(())
    }

    /// Stop helpers that have been idle past the cutoff. Returns the count.
    pub async fn idle_stop(&self, cutoff_ms: i64) -> usize {
        let mut stopped = 0;
        for id in self.helper_ids().await {
            let Ok(Some(workspace)) = self.inner.store.get_coding_workspace(id.clone()).await
            else {
                continue;
            };
            if workspace.last_used_at_ms >= cutoff_ms || self.is_active(&id) {
                continue;
            }
            let lock = self.lock_for(&id);
            let Ok(_guard) = lock.try_lock() else {
                continue;
            };
            let _active = self.mark_active(&id);
            if self.stop_helper(&id, IDLE_STOP_GRACE).await.is_ok() {
                let _ = self
                    .inner
                    .store
                    .set_coding_workspace_state(id.clone(), "stopped", None)
                    .await;
                stopped += 1;
            }
        }
        stopped
    }

    /// TTL pruning: only stopped or error platforms older than the cutoff. An
    /// active workspace is always skipped.
    pub async fn prune(&self, cutoff_ms: i64) -> usize {
        let Ok(candidates) = self.inner.store.prunable_coding_workspaces(cutoff_ms).await else {
            return 0;
        };
        let mut pruned = 0;
        for workspace in candidates {
            if self.is_active(&workspace.id) {
                continue;
            }
            let lock = self.lock_for(&workspace.id);
            let Ok(_guard) = lock.try_lock() else {
                continue;
            };
            let _active = self.mark_active(&workspace.id);
            if self
                .stop_helper(&workspace.id, IDLE_STOP_GRACE)
                .await
                .is_err()
            {
                continue;
            }
            if self.layout(&workspace.id).remove().is_err() {
                let _ = self
                    .inner
                    .store
                    .set_coding_workspace_state(
                        workspace.id.clone(),
                        "error",
                        Some("The workspace files could not be removed.".to_owned()),
                    )
                    .await;
                continue;
            }
            if self
                .inner
                .store
                .soft_delete_coding_workspace(workspace.id.clone(), now_ms())
                .await
                .unwrap_or(false)
            {
                pruned += 1;
            }
        }
        pruned
    }

    pub async fn storage(&self) -> Result<eggui_store::CodingWorkspaceStorage, WorkspaceError> {
        self.inner
            .store
            .coding_workspace_storage_summary()
            .await
            .map_err(|_| internal())
    }

    /// Stop every helper. Called once on server shutdown; no VM survives.
    pub async fn shutdown(&self) {
        for id in self.helper_ids().await {
            if self.stop_helper(&id, SHUTDOWN_GRACE).await.is_ok() {
                let _ = self
                    .inner
                    .store
                    .set_coding_workspace_state(id, "stopped", None)
                    .await;
            }
        }
    }

    /// Test seam: hold the per-workspace mutex so a route can observe
    /// `409 workspace_busy` without starting a real VM.
    #[cfg(test)]
    pub async fn hold_lock_for_test(&self, id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        self.lock_for(id).lock_owned().await
    }
}

/// Keeps a workspace out of idle stop, TTL pruning and LRU eviction until it is
/// dropped. One exists per in-flight operation; a coding turn holds one for the
/// whole prompt.
pub struct WorkspaceActivity {
    inner: Arc<Inner>,
    id: String,
}

impl Drop for WorkspaceActivity {
    fn drop(&mut self) {
        let mut active = self
            .inner
            .active
            .lock()
            .recover("coding workspace activity");
        active.remove(&self.id);
    }
}

fn validate_title(title: &str) -> Result<String, WorkspaceError> {
    let trimmed = title.trim();
    let length = trimmed.chars().count();
    if !(1..=eggui_store::CODING_WORKSPACE_TITLE_MAX_CHARS).contains(&length)
        || trimmed.chars().any(char::is_control)
    {
        return Err(WorkspaceError::InvalidTitle(
            "A workspace title must be 1 to 120 characters.".to_owned(),
        ));
    }
    Ok(trimmed.to_owned())
}

/// The one-shot check launch keeps the check image, workspace root/home, no
/// seed directory, and an environment of exactly `HOME`, `PATH` and `LANG`.
/// There is no provider descriptor or credential. Exposed to assert the
/// security boundary without a VM.
///
/// The image is `CHECK_WORKSPACE_IMAGE`, not the coding workspace image: a
/// check needs a shell and Python 3, and the coding image has no interpreter.
pub(crate) fn check_run_spec(
    layout: &WorkspaceLayout,
    cpus: u32,
    memory_mb: u64,
    home_mb: u64,
    script_relative: &str,
    language: CheckLanguage,
    network: NetworkMode,
) -> RunSpec {
    RunSpec {
        image: CHECK_WORKSPACE_IMAGE.to_owned(),
        image_digest: None,
        workspace_root: layout.root(),
        home: layout.home(),
        home_size_mb: home_mb,
        seed_dir: None,
        cpus,
        memory_mb,
        rootfs_size_mb: DEFAULT_ROOTFS_MB,
        // Network access is limited to the selected guest mode.
        network,
        user: "root".to_owned(),
        env: vec![
            ("HOME".to_owned(), "/workspace".to_owned()),
            (
                "PATH".to_owned(),
                "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_owned(),
            ),
            ("LANG".to_owned(), "C.UTF-8".to_owned()),
        ],
        command: vec![
            "/bin/sh".to_owned(),
            "-lc".to_owned(),
            check_runner::check_wrapper(script_relative, language),
        ],
    }
}

/// `Checks · <bot name>`, sanitized and bounded to a workspace title. A bot name
/// the owner already changed is not a workspace error.
pub(crate) fn check_workspace_title(bot_name: &str) -> String {
    let name = bot_name
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(100)
        .collect::<String>();
    let name = name.trim();
    if name.is_empty() {
        "Checks".to_owned()
    } else {
        format!("{CHECK_WORKSPACE_TITLE_PREFIX}{name}")
    }
}

fn check_workspace_error() -> WorkspaceError {
    WorkspaceError::Runtime("The check workspace could not be created.".to_owned())
}

/// The running-cap policy for a check: a full VM slot defers the check, and a
/// missing runtime is reported as unavailable rather than as a failure.
fn check_slot_error(error: WorkspaceError) -> CheckRunError {
    match error {
        WorkspaceError::Limit | WorkspaceError::Busy => CheckRunError::Busy,
        WorkspaceError::RuntimeNotReady => CheckRunError::RuntimeUnavailable,
        WorkspaceError::Runtime(message) | WorkspaceError::InvalidPath(message) => {
            CheckRunError::Failed(bounded(&message, 300))
        }
        _ => CheckRunError::Failed("The check workspace could not be started.".to_owned()),
    }
}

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

/// Strip control characters and cap a diagnostic. Never returns a path: the
/// caller removes workspace prefixes first.
fn bounded(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|character| !character.is_control())
        .take(limit)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Whether a helper failure is the transient VM-create race that a single
/// retry can clear.
///
/// Virtualization releases a stopped VM's block devices asynchronously, so a
/// create issued immediately afterwards fails with `VZErrorDomain Code=2` or an
/// internal `configureDns`/`configureAndStart` error. A configuration, path or
/// image failure is never retried.
pub(crate) fn is_transient_boot_failure(detail: &str) -> bool {
    let text = detail.to_ascii_lowercase();
    [
        "storage device attachment is invalid",
        "cannot create vm",
        "configuredns",
        "configureandstart",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or_default()
}
