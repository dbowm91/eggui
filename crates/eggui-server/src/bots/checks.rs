//! Runs scheduled bot checks in offline workspaces and wakes bots on matches.
//!
//! Paths are server-derived, output is bounded, and checks make no provider call.

use std::{io::Read as _, path::Path, time::Duration};

use axum::{
    Json,
    body::Bytes,
    extract::{Path as AxumPath, Query},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_store::{
    BotCheck, BotCheckPatch, BotCheckRun, BotCheckRunFinish, BotRecord, CodingWorkspace,
    NewBotCheck, NewBotCheckRun, StoreError,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::program;
use super::program_run::{self, ProgramRun};
use super::wakes;
use crate::coding::NetworkMode;
use crate::coding::WorkspaceError;
use crate::coding::check_runner::{self, CheckLanguage, CheckRunError, CheckRunOutput};
use crate::{AppState, api_error, now_ms};

/// Maximum VM runtime for one check.
pub(crate) const CHECK_RUN_TIMEOUT_SECS: u64 = 120;
/// Maximum accepted script size.
pub(crate) const MAX_BOT_CHECK_SCRIPT_BYTES: usize = 32 * 1024;
const BUSY_RETRY_MS: i64 = 60 * 1000;
const CHECKS_PER_PASS: i64 = 2;
const RUNS_DEFAULT_LIMIT: i64 = 20;
const TOOL_RUNS_LIMIT: i64 = 3;
const MAX_ERROR_MESSAGE_CHARS: usize = 300;

/// Owner-facing check data, including the newest run and script text when loaded.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct BotCheckView {
    pub id: String,
    pub bot_id: String,
    pub name: String,
    pub script_path: String,
    pub language: String,
    pub network: String,
    pub interval_seconds: i64,
    pub condition: String,
    pub state: String,
    pub next_run_at_ms: Option<i64>,
    pub last_run_at_ms: Option<i64>,
    pub last_exit_code: Option<i64>,
    pub last_output_digest: Option<String>,
    pub consecutive_failures: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub script: Option<String>,
    pub last_run: Option<BotCheckRun>,
}

/// Check failure shared by the owner routes and bot tool.
#[derive(Debug)]
pub(crate) enum CheckError {
    NotFound,
    Invalid(String),
    WorkspaceUnavailable,
    CodingUnavailable,
    Busy,
    QuotaExceeded,
    QuotaUnavailable,
    StorageQuotaExceeded,
    StorageQuotaUnavailable,
    Store(StoreError),
}

impl From<StoreError> for CheckError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl CheckError {
    fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "bot_check_not_found",
            Self::Invalid(_) => "invalid_bot_check",
            Self::WorkspaceUnavailable => "check_workspace_unavailable",
            Self::CodingUnavailable => "coding_unavailable",
            Self::Busy => "bot_check_busy",
            Self::QuotaExceeded | Self::StorageQuotaExceeded => "quota_exceeded",
            Self::QuotaUnavailable | Self::StorageQuotaUnavailable => "quota_unavailable",
            Self::Store(_) => "storage_error",
        }
    }

    fn status(&self) -> StatusCode {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Invalid(_) => StatusCode::BAD_REQUEST,
            Self::WorkspaceUnavailable | Self::CodingUnavailable | Self::Busy => {
                StatusCode::CONFLICT
            }
            Self::QuotaExceeded | Self::StorageQuotaExceeded => StatusCode::FORBIDDEN,
            Self::QuotaUnavailable | Self::StorageQuotaUnavailable => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            Self::Store(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// A plain sentence for the bot tool result. Store messages are already
    /// owner-facing and path-free.
    pub(crate) fn sentence(&self) -> String {
        match self {
            Self::NotFound => eggui_store::BOT_CHECK_NOT_FOUND.to_owned(),
            Self::Invalid(message) => message.clone(),
            Self::WorkspaceUnavailable => {
                "The check workspace is unavailable. Free a workspace slot and try again."
                    .to_owned()
            }
            Self::CodingUnavailable => {
                "The coding runtime is not available. Set it up in Settings → Coding.".to_owned()
            }
            Self::Busy => "This check is already running. Wait for it to finish.".to_owned(),
            Self::QuotaExceeded => "The coding_workspaces quota has been reached.".to_owned(),
            Self::QuotaUnavailable => {
                "The coding_workspaces quota could not be checked safely; this write was refused."
                    .to_owned()
            }
            Self::StorageQuotaExceeded => "The storage_bytes quota has been reached.".to_owned(),
            Self::StorageQuotaUnavailable => {
                "The storage_bytes quota could not be checked or enforced safely; this operation was refused."
                    .to_owned()
            }
            Self::Store(error) => error.0.clone(),
        }
    }

    fn into_response(self) -> Response {
        match self {
            Self::Store(error) => super::bot_error(error),
            other => api_error(other.status(), other.code(), &other.sentence()),
        }
    }
}

enum RunMode {
    Scheduled,
    Forced,
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

fn validate_name(name: &str) -> Result<String, CheckError> {
    let name = name.trim();
    let length = name.chars().count();
    if length == 0
        || length > eggui_store::MAX_BOT_CHECK_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(CheckError::Invalid(
            eggui_store::BOT_CHECK_NAME_INVALID.to_owned(),
        ));
    }
    Ok(name.to_owned())
}

fn validate_interval(interval_seconds: i64) -> Result<(), CheckError> {
    if (eggui_store::MIN_BOT_CHECK_INTERVAL_SECONDS..=eggui_store::MAX_BOT_CHECK_INTERVAL_SECONDS)
        .contains(&interval_seconds)
    {
        Ok(())
    } else {
        Err(CheckError::Invalid(
            eggui_store::BOT_CHECK_INTERVAL_INVALID.to_owned(),
        ))
    }
}

fn validate_condition(condition: &str) -> Result<(), CheckError> {
    if eggui_store::BOT_CHECK_CONDITIONS.contains(&condition) {
        Ok(())
    } else {
        Err(CheckError::Invalid(
            eggui_store::BOT_CHECK_CONDITION_INVALID.to_owned(),
        ))
    }
}

fn parse_network_mode(value: &str) -> Option<NetworkMode> {
    match value {
        "nat" => Some(NetworkMode::Nat),
        "none" => Some(NetworkMode::None),
        _ => None,
    }
}

fn network_as_stored(network: NetworkMode) -> &'static str {
    match network {
        NetworkMode::Nat => "nat",
        NetworkMode::None => "none",
    }
}

fn validate_state(state: &str) -> Result<(), CheckError> {
    if eggui_store::BOT_CHECK_STATES.contains(&state) {
        Ok(())
    } else {
        Err(CheckError::Invalid(
            eggui_store::BOT_CHECK_STATE_INVALID.to_owned(),
        ))
    }
}

fn validate_script(script: &str) -> Result<(), CheckError> {
    if script.len() > MAX_BOT_CHECK_SCRIPT_BYTES {
        return Err(CheckError::Invalid(format!(
            "A check script must be at most {} KiB.",
            MAX_BOT_CHECK_SCRIPT_BYTES / 1024
        )));
    }
    if script.contains('\0') {
        return Err(CheckError::Invalid(
            "A check script cannot contain a NUL byte.".to_owned(),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The check workspace
// ---------------------------------------------------------------------------

fn storage_quota_error(refusal: crate::quotas::StorageQuotaRefusal) -> CheckError {
    match refusal {
        crate::quotas::StorageQuotaRefusal::Exceeded => CheckError::StorageQuotaExceeded,
        crate::quotas::StorageQuotaRefusal::Unavailable
        | crate::quotas::StorageQuotaRefusal::Unbounded => CheckError::StorageQuotaUnavailable,
    }
}

async fn ensure_workspace(
    state: &AppState,
    bot: &BotRecord,
) -> Result<CodingWorkspace, CheckError> {
    crate::quotas::refresh_coding_workspace_quota(state)
        .await
        .map_err(|_| CheckError::QuotaUnavailable)?;
    if let Some(mapping) = state.store.bot_check_workspace(bot.id.clone()).await?
        && mapping.workspace.deleted_at_ms.is_none()
    {
        return Ok(mapping.workspace);
    }

    let storage_lock = crate::quotas::lock_storage(state).await;
    if let Some(mapping) = state.store.bot_check_workspace(bot.id.clone()).await?
        && mapping.workspace.deleted_at_ms.is_none()
    {
        return Ok(mapping.workspace);
    }
    let _storage_guard = crate::quotas::reserve_storage_locked(state, storage_lock, 64 * 1024, 0)
        .await
        .map_err(storage_quota_error)?;
    state
        .coding_workspaces
        .ensure_check_workspace(&bot.id, &bot.name)
        .await
        .map_err(|error| match error {
            WorkspaceError::QuotaExceeded => CheckError::QuotaExceeded,
            WorkspaceError::Limit | WorkspaceError::Busy => CheckError::WorkspaceUnavailable,
            WorkspaceError::RuntimeNotReady => CheckError::CodingUnavailable,
            _ => CheckError::WorkspaceUnavailable,
        })
}

fn storage_file_size(path: &Path) -> Result<u64, CheckError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Err(CheckError::WorkspaceUnavailable),
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(_) => Err(CheckError::WorkspaceUnavailable),
    }
}

async fn write_script_with_storage_quota(
    state: &AppState,
    workspace: &CodingWorkspace,
    script_path: &str,
    script: &str,
    replaced_script_path: Option<&str>,
) -> Result<crate::quotas::StorageQuotaGuard, CheckError> {
    validate_script(script)?;
    let storage_lock = crate::quotas::lock_storage(state).await;
    let target = Path::new(&workspace.root_path).join(script_path);
    let mut replaced = storage_file_size(&target)?;
    if let Some(replaced_script_path) = replaced_script_path {
        let previous = Path::new(&workspace.root_path).join(replaced_script_path);
        if previous != target {
            replaced = replaced.saturating_add(storage_file_size(&previous)?);
        }
    }
    let storage_guard = crate::quotas::reserve_storage_locked(
        state,
        storage_lock,
        (script.len() as u64).saturating_add(16 * 1024),
        replaced,
    )
    .await
    .map_err(storage_quota_error)?;
    write_script(workspace, script_path, script)?;
    Ok(storage_guard)
}

/// Read at most 32 KiB of the check's script. The path is the store's derived
/// `checks/<id>.<language>`; a missing file reads as `None`, never an error.
fn read_script(workspace: &CodingWorkspace, script_path: &str) -> Option<String> {
    let path = Path::new(&workspace.root_path).join(script_path);
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_BOT_CHECK_SCRIPT_BYTES as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Write the script atomically inside the workspace root. The file is `0700`
/// before it becomes visible, so an in-flight run reads either the old or the
/// new complete script.
fn write_script(
    workspace: &CodingWorkspace,
    script_path: &str,
    script: &str,
) -> Result<(), CheckError> {
    validate_script(script)?;
    let target = Path::new(&workspace.root_path).join(script_path);
    let Some(parent) = target.parent() else {
        return Err(CheckError::WorkspaceUnavailable);
    };
    if std::fs::create_dir_all(parent).is_err() {
        return Err(CheckError::WorkspaceUnavailable);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
    }
    let temporary = parent.join(format!(".{}.tmp", Uuid::new_v4()));
    if std::fs::write(&temporary, script.as_bytes()).is_err() {
        return Err(CheckError::WorkspaceUnavailable);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o700));
    }
    if std::fs::rename(&temporary, &target).is_err() {
        let _ = std::fs::remove_file(&temporary);
        return Err(CheckError::WorkspaceUnavailable);
    }
    Ok(())
}

async fn find_check(
    state: &AppState,
    bot: &BotRecord,
    check_id: &str,
) -> Result<BotCheck, CheckError> {
    let Some(check) = state.store.get_bot_check(check_id.to_owned()).await? else {
        return Err(CheckError::NotFound);
    };
    if check.bot_id != bot.id {
        return Err(CheckError::NotFound);
    }
    Ok(check)
}

async fn view_from(
    state: &AppState,
    workspace: Option<&CodingWorkspace>,
    check: BotCheck,
) -> BotCheckView {
    let script = workspace.and_then(|workspace| read_script(workspace, &check.script_path));
    let last_run = state
        .store
        .list_bot_check_runs(check.id.clone(), 1)
        .await
        .ok()
        .and_then(|mut runs| runs.pop());
    BotCheckView {
        id: check.id,
        bot_id: check.bot_id,
        name: check.name,
        script_path: check.script_path,
        language: check.language,
        network: check.network,
        interval_seconds: check.interval_seconds,
        condition: check.condition,
        state: check.state,
        next_run_at_ms: check.next_run_at_ms,
        last_run_at_ms: check.last_run_at_ms,
        last_exit_code: check.last_exit_code,
        last_output_digest: check.last_output_digest,
        consecutive_failures: check.consecutive_failures,
        created_at_ms: check.created_at_ms,
        updated_at_ms: check.updated_at_ms,
        script,
        last_run,
    }
}

async fn build_view(state: &AppState, bot: &BotRecord, check: BotCheck) -> BotCheckView {
    let workspace = state
        .store
        .bot_check_workspace(bot.id.clone())
        .await
        .ok()
        .flatten()
        .map(|mapping| mapping.workspace);
    view_from(state, workspace.as_ref(), check).await
}

// ---------------------------------------------------------------------------
// Owner and bot operations
// ---------------------------------------------------------------------------

struct CheckModes {
    language: CheckLanguage,
    network: NetworkMode,
}

/// Create one check. Validation runs before the workspace so a bad request can
/// never allocate a workspace or a row.
#[cfg(test)]
pub(crate) async fn create_check(
    state: &AppState,
    bot: &BotRecord,
    name: &str,
    script: &str,
    interval_seconds: i64,
    condition: &str,
) -> Result<BotCheckView, CheckError> {
    create_check_with_modes(
        state,
        bot,
        name,
        script,
        interval_seconds,
        condition,
        CheckModes {
            language: CheckLanguage::Sh,
            network: NetworkMode::None,
        },
    )
    .await
}

async fn create_check_with_modes(
    state: &AppState,
    bot: &BotRecord,
    name: &str,
    script: &str,
    interval_seconds: i64,
    condition: &str,
    modes: CheckModes,
) -> Result<BotCheckView, CheckError> {
    let CheckModes { language, network } = modes;
    let name = validate_name(name)?;
    validate_script(script)?;
    validate_interval(interval_seconds)?;
    validate_condition(condition)?;
    let workspace = ensure_workspace(state, bot).await?;
    let id = Uuid::new_v4().to_string();
    let script_path = format!("checks/{id}{}", language.suffix());
    let storage_guard =
        write_script_with_storage_quota(state, &workspace, &script_path, script, None).await?;
    let now = now_ms();
    let created = match state
        .store
        .create_bot_check(NewBotCheck {
            id: id.clone(),
            bot_id: bot.id.clone(),
            name,
            script_path: script_path.clone(),
            interval_seconds,
            condition: condition.to_owned(),
            next_run_at_ms: Some(now.saturating_add(interval_seconds.saturating_mul(1000))),
            language: Some(language.as_stored().to_owned()),
            network: Some(network_as_stored(network).to_owned()),
        })
        .await
    {
        Ok(check) => check,
        Err(error) => {
            let _ = std::fs::remove_file(Path::new(&workspace.root_path).join(&script_path));
            return Err(CheckError::Store(error));
        }
    };
    drop(storage_guard);
    Ok(build_view(state, bot, created).await)
}

/// Owner/bot edits. A resume or an interval change moves the next run one
/// interval out; pausing leaves the stored due time alone.
pub(crate) async fn update_check(
    state: &AppState,
    bot: &BotRecord,
    check_id: &str,
    patch: &CheckPatchRequest,
) -> Result<BotCheckView, CheckError> {
    if patch.name.is_none()
        && patch.script.is_none()
        && patch.interval_seconds.is_none()
        && patch.condition.is_none()
        && patch.state.is_none()
        && patch.language.is_none()
        && patch.network.is_none()
    {
        return Err(CheckError::Invalid(
            "Provide name, script, interval_seconds, condition, state, language or network to update.".to_owned(),
        ));
    }
    let current = find_check(state, bot, check_id).await?;
    let name = match patch.name.as_deref() {
        Some(name) => Some(validate_name(name)?),
        None => None,
    };
    if let Some(interval_seconds) = patch.interval_seconds {
        validate_interval(interval_seconds)?;
    }
    if let Some(condition) = patch.condition.as_deref() {
        validate_condition(condition)?;
    }
    if let Some(state_name) = patch.state.as_deref() {
        validate_state(state_name)?;
    }
    let language = match patch.language.as_deref() {
        Some(value) => CheckLanguage::parse(value).ok_or_else(|| {
            CheckError::Invalid("The check language must be sh or python.".to_owned())
        })?,
        None => CheckLanguage::parse(&current.language).ok_or_else(|| {
            CheckError::Invalid("The stored check language is invalid.".to_owned())
        })?,
    };
    let network = match patch.network.as_deref() {
        Some(value) => parse_network_mode(value).ok_or_else(|| {
            CheckError::Invalid("The check network mode must be nat or none.".to_owned())
        })?,
        None => parse_network_mode(&current.network).ok_or_else(|| {
            CheckError::Invalid("The stored check network mode is invalid.".to_owned())
        })?,
    };
    let language_changed = language.as_stored() != current.language;
    if language_changed && patch.script.is_none() {
        return Err(CheckError::Invalid(
            "Provide a script when changing the check language.".to_owned(),
        ));
    }
    let script_path = if language_changed {
        format!("checks/{}{}", current.id, language.suffix())
    } else {
        current.script_path.clone()
    };
    let (script_workspace, storage_guard) = if let Some(script) = patch.script.as_deref() {
        validate_script(script)?;
        let workspace = ensure_workspace(state, bot).await?;
        let storage_guard = write_script_with_storage_quota(
            state,
            &workspace,
            &script_path,
            script,
            Some(&current.script_path),
        )
        .await?;
        (Some(workspace), Some(storage_guard))
    } else {
        (None, None)
    };
    let now = now_ms();
    let interval_seconds = patch.interval_seconds.unwrap_or(current.interval_seconds);
    let resuming = patch.state.as_deref() == Some("active");
    let interval_changed = patch
        .interval_seconds
        .is_some_and(|interval| interval != current.interval_seconds);
    let pausing = patch.state.as_deref() == Some("paused");
    let next_run_at_ms = if pausing {
        None
    } else if resuming || interval_changed {
        Some(Some(
            now.saturating_add(interval_seconds.saturating_mul(1000)),
        ))
    } else {
        None
    };
    let updated = state
        .store
        .update_bot_check(
            current.id.clone(),
            BotCheckPatch {
                name,
                script_path: language_changed.then_some(script_path),
                interval_seconds: patch.interval_seconds,
                condition: patch.condition.clone(),
                state: patch.state.clone(),
                next_run_at_ms,
                language: Some(language.as_stored().to_owned()),
                network: Some(network_as_stored(network).to_owned()),
            },
        )
        .await?;
    if language_changed && let Some(workspace) = script_workspace.as_ref() {
        let _ = std::fs::remove_file(Path::new(&workspace.root_path).join(&current.script_path));
    }
    drop(storage_guard);
    Ok(build_view(state, bot, updated).await)
}

pub(crate) async fn delete_check(
    state: &AppState,
    bot: &BotRecord,
    check_id: &str,
) -> Result<(), CheckError> {
    let check = find_check(state, bot, check_id).await?;
    if !state.store.delete_bot_check(check.id).await? {
        return Err(CheckError::NotFound);
    }
    remove_check_script(state, bot, &check.script_path).await;
    Ok(())
}

/// A stored check script path is workspace-relative and names a file directly
/// under `checks`. Anything else is skipped rather than joined onto the
/// workspace root.
fn relative_check_script(script_path: &str) -> Option<&Path> {
    let relative = Path::new(script_path);
    let mut components = relative.components();
    let first_is_checks = matches!(
        components.next(),
        Some(std::path::Component::Normal(name)) if name.to_str() == Some("checks")
    );
    if !first_is_checks || components.next().is_none() {
        return None;
    }
    relative
        .components()
        .all(|component| matches!(component, std::path::Component::Normal(_)))
        .then_some(relative)
}

/// Best-effort removal of a deleted check's script. The row is already gone,
/// so a workspace lookup or unlink failure is logged and never fails the
/// request.
async fn remove_check_script(state: &AppState, bot: &BotRecord, script_path: &str) {
    let Some(relative) = relative_check_script(script_path) else {
        tracing::warn!(
            bot_id = %bot.id,
            script_path,
            "skipping removal of a check script outside the check workspace"
        );
        return;
    };
    let workspace = match state.store.bot_check_workspace(bot.id.clone()).await {
        Ok(Some(mapping)) => mapping.workspace,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(
                bot_id = %bot.id,
                %error,
                "failed to resolve the check workspace for script removal"
            );
            return;
        }
    };
    let path = Path::new(&workspace.root_path).join(relative);
    if let Err(error) = std::fs::remove_file(&path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(
            bot_id = %bot.id,
            path = %path.display(),
            %error,
            "failed to remove a deleted check script"
        );
    }
}

pub(crate) async fn list_checks(
    state: &AppState,
    bot: &BotRecord,
) -> Result<Vec<BotCheckView>, CheckError> {
    let checks = state.store.list_bot_checks(bot.id.clone()).await?;
    let workspace = state
        .store
        .bot_check_workspace(bot.id.clone())
        .await?
        .map(|mapping| mapping.workspace);
    let mut views = Vec::with_capacity(checks.len());
    for check in checks {
        views.push(view_from(state, workspace.as_ref(), check).await);
    }
    Ok(views)
}

pub(crate) async fn list_runs(
    state: &AppState,
    bot: &BotRecord,
    check_id: &str,
    limit: i64,
) -> Result<Vec<BotCheckRun>, CheckError> {
    let check = find_check(state, bot, check_id).await?;
    Ok(state
        .store
        .list_bot_check_runs(check.id, limit.clamp(1, 100))
        .await?)
}

/// The owner's and the bot's "run now": the check runs immediately through the
/// same path the five-minute pass uses, and the next scheduled run moves one
/// interval out. A second concurrent request gets `409 bot_check_busy`.
pub(crate) async fn run_now(
    state: &AppState,
    bot: &BotRecord,
    check_id: &str,
) -> Result<(), CheckError> {
    let check = find_check(state, bot, check_id).await?;
    execute_check(state, bot, &check, now_ms(), RunMode::Forced).await
}

// ---------------------------------------------------------------------------
// The runner
// ---------------------------------------------------------------------------

/// The five-minute pass: at most two due checks, each claimed before it starts.
/// A paused or retired bot is filtered out by the store query, and a check
/// whose bot stopped between due and run is skipped without a row.
pub(crate) async fn run_due(state: &AppState) {
    let now = now_ms();
    let Ok(checks) = state.store.due_bot_checks(now, CHECKS_PER_PASS).await else {
        return;
    };
    for check in checks {
        let next_run_at_ms = now.saturating_add(check.interval_seconds.saturating_mul(1000));
        let claimed = match state
            .store
            .claim_bot_check(check.id.clone(), now, next_run_at_ms)
            .await
        {
            Ok(Some(claimed)) => claimed,
            // A second pass claimed it first, or the bot/check changed state.
            _ => continue,
        };
        let Ok(Some(bot)) = state.store.get_bot(claimed.bot_id.clone()).await else {
            continue;
        };
        if bot.state != "active" {
            continue;
        }
        let _ = execute_check(state, &bot, &claimed, now, RunMode::Scheduled).await;
    }
}

async fn execute_check(
    state: &AppState,
    bot: &BotRecord,
    check: &BotCheck,
    now: i64,
    mode: RunMode,
) -> Result<(), CheckError> {
    let workspace = match ensure_workspace(state, bot).await {
        Ok(workspace) => workspace,
        Err(error) => {
            if matches!(mode, RunMode::Forced) {
                return Err(error);
            }
            // A full workspace cap defers the check and records one skipped
            // attempt. The claim already moved the next due time one interval.
            record_skipped(
                state,
                check,
                now,
                "workspace_unavailable",
                "The check workspace is unavailable.",
                None,
            )
            .await;
            return Ok(());
        }
    };
    let _storage_guard = match crate::quotas::reserve_unbounded_storage(state).await {
        Ok(guard) => guard,
        Err(refusal) => {
            let error = storage_quota_error(refusal);
            if matches!(mode, RunMode::Forced) {
                return Err(error);
            }
            let message = error.sentence();
            record_skipped(state, check, now, error.code(), &message, None).await;
            return Ok(());
        }
    };
    let run = match state
        .store
        .insert_bot_check_run(NewBotCheckRun {
            check_id: check.id.clone(),
            started_at_ms: now,
        })
        .await
    {
        Ok(run) => run,
        Err(error) if error.0 == eggui_store::BOT_CHECK_RUN_IN_FLIGHT => {
            return match mode {
                RunMode::Forced => Err(CheckError::Busy),
                RunMode::Scheduled => Ok(()),
            };
        }
        Err(error) => {
            return match mode {
                RunMode::Forced => Err(CheckError::Store(error)),
                RunMode::Scheduled => Ok(()),
            };
        }
    };
    if matches!(mode, RunMode::Forced) {
        let next_run_at_ms = now.saturating_add(check.interval_seconds.saturating_mul(1000));
        let _ = state
            .store
            .update_bot_check(
                check.id.clone(),
                BotCheckPatch {
                    next_run_at_ms: Some(Some(next_run_at_ms)),
                    ..Default::default()
                },
            )
            .await;
    }
    if check.language == CheckLanguage::Python.as_stored() {
        run_program_check(state, bot, check, &workspace, &run.id, now).await;
    } else {
        let result = check_runner::run(
            state,
            &workspace,
            &check.script_path,
            &check.language,
            &check.network,
            Duration::from_secs(CHECK_RUN_TIMEOUT_SECS),
        )
        .await;
        match result {
            Ok(output) if output.timed_out => {
                record_failure(
                    state,
                    bot,
                    check,
                    &run.id,
                    FailureDetail {
                        code: "timeout",
                        message: "The check timed out.",
                        exit_code: Some(i64::from(output.exit_code)),
                        excerpt: None,
                    },
                )
                .await;
            }
            Ok(output) => {
                record_result(state, bot, check, &run.id, output).await;
            }
            Err(CheckRunError::Busy) => record_busy(state, check, now, &run.id).await,
            Err(error) => {
                let message = error.message();
                record_failure(
                    state,
                    bot,
                    check,
                    &run.id,
                    FailureDetail {
                        code: error.code(),
                        message: &message,
                        exit_code: None,
                        excerpt: None,
                    },
                )
                .await;
            }
        }
    }
    state.workspace_notify.notify_waiters();
    Ok(())
}

/// A deferred attempt: one skipped row, and the next due time moves out by the
/// busy backoff. It never overwrites the last real result.
async fn record_busy(state: &AppState, check: &BotCheck, now: i64, run_id: &str) {
    record_skipped(
        state,
        check,
        now,
        "workspace_busy",
        "The check workspace is busy.",
        Some(run_id),
    )
    .await;
    let _ = state
        .store
        .update_bot_check(
            check.id.clone(),
            BotCheckPatch {
                next_run_at_ms: Some(Some(now.saturating_add(BUSY_RETRY_MS))),
                ..Default::default()
            },
        )
        .await;
}

/// A Python check is a program. Its rounds, ledger and terminal request belong
/// to `program_run`; this function only maps the outcome onto the run row.
///
/// A refused call, a cap, a timeout or a protocol violation ends the run with
/// its coded error and wakes nobody. Only a terminal payload with
/// `outcome="wake"` enqueues a wake, and that wake is the run's one wake.
async fn run_program_check(
    state: &AppState,
    bot: &BotRecord,
    check: &BotCheck,
    workspace: &CodingWorkspace,
    run_id: &str,
    now: i64,
) {
    match program_run::execute(state, bot, check, workspace, run_id, now).await {
        ProgramRun::Busy => record_busy(state, check, now, run_id).await,
        ProgramRun::Unavailable => {
            record_failure(
                state,
                bot,
                check,
                run_id,
                FailureDetail {
                    code: "runtime_unavailable",
                    message: "The coding runtime is not available.",
                    exit_code: None,
                    excerpt: None,
                },
            )
            .await;
        }
        ProgramRun::Failure {
            code,
            message,
            exit_code,
            excerpt,
        } => {
            record_failure(
                state,
                bot,
                check,
                run_id,
                FailureDetail {
                    code: &code,
                    message: &message,
                    exit_code: exit_code.map(i64::from),
                    excerpt,
                },
            )
            .await;
        }
        ProgramRun::Completed {
            output,
            terminal,
            calls,
        } => match terminal {
            Some(result) if result.outcome == "wake" => {
                let reason = program::wake_reason(&check.name, calls, &result.payload, run_id);
                let wake_id = wakes::enqueue_check_wake(state, &bot.id, reason)
                    .await
                    .map(|wake| wake.id);
                finish_program_run(
                    state,
                    run_id,
                    "matched",
                    &output,
                    wake_id,
                    Some(payload_excerpt(&result.payload)),
                )
                .await;
            }
            Some(result) => {
                finish_program_run(
                    state,
                    run_id,
                    "quiet",
                    &output,
                    None,
                    Some(payload_excerpt(&result.payload)),
                )
                .await;
            }
            // No terminal request: the script shape already ran, so the
            // check's condition still decides matched versus quiet.
            None => record_result(state, bot, check, run_id, output).await,
        },
    }
}

/// Finish a program run whose terminal request decided the outcome. The
/// excerpt is the script's own result payload, not a wrapper diagnostic.
async fn finish_program_run(
    state: &AppState,
    run_id: &str,
    outcome: &str,
    output: &CheckRunOutput,
    wake_id: Option<String>,
    excerpt: Option<String>,
) {
    let excerpt = excerpt.unwrap_or_else(|| output_excerpt(output));
    let _ = state
        .store
        .finish_bot_check_run(
            run_id.to_owned(),
            BotCheckRunFinish {
                exit_code: Some(i64::from(output.exit_code)),
                output_digest: Some(output.digest.clone()),
                output_excerpt: Some(excerpt),
                outcome: outcome.to_owned(),
                wake_id,
                error_code: None,
                error_message: None,
                finished_at_ms: now_ms(),
            },
        )
        .await;
}

fn payload_excerpt(payload: &serde_json::Value) -> String {
    let text = serde_json::to_string(payload).unwrap_or_default();
    truncate_chars(&text, eggui_store::MAX_BOT_CHECK_EXCERPT_BYTES)
}

/// Apply the check's condition to a completed run, enqueue exactly one wake on
/// a match, and finish the row with the bounded evidence.
async fn record_result(
    state: &AppState,
    bot: &BotRecord,
    check: &BotCheck,
    run_id: &str,
    output: CheckRunOutput,
) {
    let excerpt = output_excerpt(&output);
    let matched = match check.condition.as_str() {
        "nonzero" => output.exit_code != 0,
        // A first run has no baseline and therefore counts as changed.
        "changed" => check.last_output_digest.as_deref() != Some(output.digest.as_str()),
        // `always` is the explicit heartbeat.
        _ => true,
    };
    let (outcome, wake_id) = if matched {
        let reason = matched_reason(&check.name, output.exit_code, &excerpt, run_id);
        let wake_id = wakes::enqueue_check_wake(state, &bot.id, reason)
            .await
            .map(|wake| wake.id);
        ("matched", wake_id)
    } else {
        ("quiet", None)
    };
    let _ = state
        .store
        .finish_bot_check_run(
            run_id.to_owned(),
            BotCheckRunFinish {
                exit_code: Some(i64::from(output.exit_code)),
                output_digest: Some(output.digest),
                output_excerpt: Some(excerpt),
                outcome: outcome.to_owned(),
                wake_id,
                error_code: None,
                error_message: None,
                finished_at_ms: now_ms(),
            },
        )
        .await;
}

/// The coded detail of one failed run.
struct FailureDetail<'a> {
    code: &'a str,
    message: &'a str,
    exit_code: Option<i64>,
    /// The bounded output that explains the failure, when there is one.
    excerpt: Option<String>,
}

/// Record a failed run. Only the first consecutive failure wakes, so a broken
/// script cannot storm the queue; recovery resets the streak in the store.
async fn record_failure(
    state: &AppState,
    bot: &BotRecord,
    check: &BotCheck,
    run_id: &str,
    detail: FailureDetail<'_>,
) {
    let FailureDetail {
        code,
        message,
        exit_code,
        excerpt,
    } = detail;
    let message: String = message.chars().take(MAX_ERROR_MESSAGE_CHARS).collect();
    let wake_id = if check.consecutive_failures == 0 {
        let reason = failed_reason(&check.name, &message, run_id);
        wakes::enqueue_check_wake(state, &bot.id, reason)
            .await
            .map(|wake| wake.id)
    } else {
        None
    };
    let _ = state
        .store
        .finish_bot_check_run(
            run_id.to_owned(),
            BotCheckRunFinish {
                exit_code,
                output_digest: None,
                output_excerpt: excerpt,
                outcome: "failed".to_owned(),
                wake_id,
                error_code: Some(code.to_owned()),
                error_message: Some(message),
                finished_at_ms: now_ms(),
            },
        )
        .await;
}

/// Record a deferred attempt (workspace cap or busy). It never wakes and never
/// overwrites the check's last real result; the scheduled due time stays where
/// the claim or the busy backoff put it.
async fn record_skipped(
    state: &AppState,
    check: &BotCheck,
    now: i64,
    code: &str,
    message: &str,
    run_id: Option<&str>,
) {
    let run_id = match run_id {
        Some(run_id) => run_id.to_owned(),
        None => {
            let Ok(run) = state
                .store
                .insert_bot_check_run(NewBotCheckRun {
                    check_id: check.id.clone(),
                    started_at_ms: now,
                })
                .await
            else {
                return;
            };
            run.id
        }
    };
    let _ = state
        .store
        .finish_bot_check_run(
            run_id,
            BotCheckRunFinish {
                exit_code: None,
                output_digest: None,
                output_excerpt: None,
                outcome: "skipped".to_owned(),
                wake_id: None,
                error_code: Some(code.to_owned()),
                error_message: Some(message.chars().take(MAX_ERROR_MESSAGE_CHARS).collect()),
                finished_at_ms: now_ms(),
            },
        )
        .await;
}

// ---------------------------------------------------------------------------
// Bounded output and wake reasons
// ---------------------------------------------------------------------------

/// The run row's excerpt: stdout, then stderr, trimmed and bounded at the
/// store's 2 KiB. The wake reason takes a shorter, single-line slice.
pub(crate) fn output_excerpt(output: &CheckRunOutput) -> String {
    let mut text = output.stdout.trim_end().to_owned();
    let stderr = output.stderr.trim_end();
    if !stderr.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(stderr);
    }
    truncate_chars(&text, eggui_store::MAX_BOT_CHECK_EXCERPT_BYTES)
}

/// One line of printable text: control characters and newlines collapse into
/// single spaces so a multi-line script output cannot reshape the brief.
fn sanitize_reason_text(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for character in text.chars() {
        if character.is_control() || character.is_whitespace() {
            if !space && !out.is_empty() {
                out.push(' ');
                space = true;
            }
        } else {
            out.push(character);
            space = false;
        }
    }
    out.trim_end().to_owned()
}

fn truncate_chars(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

fn matched_reason(name: &str, exit_code: i32, excerpt: &str, run_id: &str) -> String {
    let head = format!("Check \"{name}\" matched: exit {exit_code}");
    let tail = format!(" · run {run_id}");
    let excerpt = sanitize_reason_text(excerpt);
    let budget = eggui_store::MAX_BOT_WAKE_REASON_CHARS
        .saturating_sub(head.chars().count() + tail.chars().count() + 3);
    if excerpt.is_empty() || budget == 0 {
        return format!("{head}{tail}");
    }
    let excerpt: String = excerpt.chars().take(budget).collect();
    format!("{head} · {excerpt}{tail}")
}

fn failed_reason(name: &str, message: &str, run_id: &str) -> String {
    let head = format!("Check \"{name}\" failed: {}", sanitize_reason_text(message));
    let tail = format!(" · run {run_id}");
    let budget = eggui_store::MAX_BOT_WAKE_REASON_CHARS.saturating_sub(tail.chars().count() + 1);
    let head: String = head.chars().take(budget).collect();
    format!("{head}{tail}")
}

// ---------------------------------------------------------------------------
// The bot tool
// ---------------------------------------------------------------------------

/// `bot_check` action. It returns one compact JSON object on success or one
/// plain sentence on failure; the handler wraps it in a tool message.
pub(crate) async fn tool_action(
    state: &AppState,
    bot: &BotRecord,
    arguments: &serde_json::Value,
) -> Result<String, String> {
    let action = arguments
        .get("action")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .trim();
    match action {
        "create" => {
            let Some(name) = arguments.get("name").and_then(serde_json::Value::as_str) else {
                return Err("bot_check create requires a name.".to_owned());
            };
            let Some(script) = arguments.get("script").and_then(serde_json::Value::as_str) else {
                return Err("bot_check create requires a script.".to_owned());
            };
            let Some(interval_seconds) = arguments
                .get("interval_seconds")
                .and_then(serde_json::Value::as_i64)
            else {
                return Err("bot_check create requires interval_seconds.".to_owned());
            };
            let Some(condition) = arguments
                .get("condition")
                .and_then(serde_json::Value::as_str)
            else {
                return Err("bot_check create requires a condition.".to_owned());
            };
            let language = match arguments.get("language") {
                None => CheckLanguage::Python,
                Some(value) => match value.as_str().and_then(CheckLanguage::parse) {
                    Some(language) => language,
                    None => return Err("bot_check language must be sh or python.".to_owned()),
                },
            };
            let network = match arguments.get("network") {
                None => NetworkMode::Nat,
                Some(value) => match value.as_str().and_then(parse_network_mode) {
                    Some(network) => network,
                    None => return Err("bot_check network must be nat or none.".to_owned()),
                },
            };
            match create_check_with_modes(
                state,
                bot,
                name,
                script,
                interval_seconds,
                condition,
                CheckModes { language, network },
            )
            .await
            {
                Ok(view) => Ok(compact_check(state, &view).await),
                Err(error) => Err(error.sentence()),
            }
        }
        "update" => {
            let Some(check_id) = arguments
                .get("check_id")
                .and_then(serde_json::Value::as_str)
            else {
                return Err("bot_check update requires check_id.".to_owned());
            };
            let patch = CheckPatchRequest {
                name: string_field(arguments, "name"),
                script: string_field(arguments, "script"),
                interval_seconds: arguments
                    .get("interval_seconds")
                    .and_then(serde_json::Value::as_i64),
                condition: string_field(arguments, "condition"),
                state: None,
                language: string_field(arguments, "language"),
                network: string_field(arguments, "network"),
            };
            match update_check(state, bot, check_id, &patch).await {
                Ok(view) => Ok(compact_check(state, &view).await),
                Err(error) => Err(error.sentence()),
            }
        }
        "list" => match list_checks(state, bot).await {
            Ok(views) => {
                let checks: Vec<serde_json::Value> = views.iter().map(check_summary).collect();
                Ok(serde_json::json!({ "checks": checks }).to_string())
            }
            Err(error) => Err(error.sentence()),
        },
        "pause" | "resume" => {
            let Some(check_id) = arguments
                .get("check_id")
                .and_then(serde_json::Value::as_str)
            else {
                return Err(format!("bot_check {action} requires check_id."));
            };
            let patch = CheckPatchRequest {
                state: Some(if action == "pause" {
                    "paused".to_owned()
                } else {
                    "active".to_owned()
                }),
                ..Default::default()
            };
            match update_check(state, bot, check_id, &patch).await {
                Ok(view) => Ok(compact_check(state, &view).await),
                Err(error) => Err(error.sentence()),
            }
        }
        "delete" => {
            let Some(check_id) = arguments
                .get("check_id")
                .and_then(serde_json::Value::as_str)
            else {
                return Err("bot_check delete requires check_id.".to_owned());
            };
            match delete_check(state, bot, check_id).await {
                Ok(()) => Ok(serde_json::json!({ "deleted": true, "id": check_id }).to_string()),
                Err(error) => Err(error.sentence()),
            }
        }
        "run_now" => {
            let Some(check_id) = arguments
                .get("check_id")
                .and_then(serde_json::Value::as_str)
            else {
                return Err("bot_check run_now requires check_id.".to_owned());
            };
            match run_now(state, bot, check_id).await {
                Ok(()) => match find_check(state, bot, check_id).await {
                    Ok(check) => {
                        let view = build_view(state, bot, check).await;
                        Ok(compact_check(state, &view).await)
                    }
                    Err(error) => Err(error.sentence()),
                },
                Err(error) => Err(error.sentence()),
            }
        }
        _ => Err(
            "bot_check requires an action: create, update, list, pause, resume, delete or run_now."
                .to_owned(),
        ),
    }
}

fn string_field(arguments: &serde_json::Value, key: &str) -> Option<String> {
    arguments
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

fn check_summary(view: &BotCheckView) -> serde_json::Value {
    serde_json::json!({
        "id": view.id,
        "name": view.name,
        "state": view.state,
        "language": view.language,
        "network": view.network,
        "interval_seconds": view.interval_seconds,
        "condition": view.condition,
        "next_run_at_ms": view.next_run_at_ms,
        "last_output_digest": view.last_output_digest,
        "consecutive_failures": view.consecutive_failures,
    })
}

async fn compact_check(state: &AppState, view: &BotCheckView) -> String {
    let runs: Vec<serde_json::Value> = state
        .store
        .list_bot_check_runs(view.id.clone(), TOOL_RUNS_LIMIT)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|run| {
            serde_json::json!({
                "id": run.id,
                "outcome": run.outcome,
                "exit_code": run.exit_code,
                "started_at_ms": run.started_at_ms,
                "error_code": run.error_code,
            })
        })
        .collect();
    let mut summary = check_summary(view);
    if let Some(object) = summary.as_object_mut() {
        object.insert("runs".to_owned(), serde_json::Value::Array(runs));
    }
    summary.to_string()
}

// ---------------------------------------------------------------------------
// HTTP routes
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub(crate) struct CreateCheckRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    script: Option<String>,
    #[serde(default)]
    interval_seconds: Option<i64>,
    #[serde(default)]
    condition: Option<String>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    network: Option<String>,
}

#[derive(Deserialize, Default)]
pub(crate) struct CheckPatchRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub script: Option<String>,
    #[serde(default)]
    pub interval_seconds: Option<i64>,
    #[serde(default)]
    pub condition: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub network: Option<String>,
}

#[derive(Deserialize, Default)]
pub(crate) struct CheckRunsQuery {
    #[serde(default)]
    limit: Option<i64>,
}

async fn bot_or_not_found(state: &AppState, bot_id: String) -> Result<BotRecord, Response> {
    match state.store.get_bot(bot_id).await {
        Ok(Some(bot)) => Ok(bot),
        Ok(None) => Err(super::bot_not_found()),
        Err(_) => Err(crate::store_error()),
    }
}

/// `GET /api/v1/bots/{id}/checks`
pub(crate) async fn list_checks_route(
    state: AppState,
    AxumPath(bot_id): AxumPath<String>,
) -> Response {
    let bot = match bot_or_not_found(&state, bot_id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    match list_checks(&state, &bot).await {
        Ok(views) => Json(views).into_response(),
        Err(error) => error.into_response(),
    }
}

/// `POST /api/v1/bots/{id}/checks` — `{name, script, interval_seconds, condition}`
pub(crate) async fn create_check_route(
    state: AppState,
    AxumPath(bot_id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let bot = match bot_or_not_found(&state, bot_id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    let input = match serde_json::from_slice::<CreateCheckRequest>(&body) {
        Ok(input) => input,
        Err(_) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_bot_check",
                "Send a JSON object with name, script, interval_seconds and condition.",
            );
        }
    };
    let (Some(name), Some(script), Some(interval_seconds), Some(condition)) = (
        input.name,
        input.script,
        input.interval_seconds,
        input.condition,
    ) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_bot_check",
            "Send a JSON object with name, script, interval_seconds and condition.",
        );
    };
    let language = match CheckLanguage::parse(input.language.as_deref().unwrap_or("python")) {
        Some(language) => language,
        None => {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_bot_check",
                "The check language must be sh or python.",
            );
        }
    };
    let network = match parse_network_mode(input.network.as_deref().unwrap_or("nat")) {
        Some(network) => network,
        None => {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_bot_check",
                "The check network mode must be nat or none.",
            );
        }
    };
    match create_check_with_modes(
        &state,
        &bot,
        &name,
        &script,
        interval_seconds,
        &condition,
        CheckModes { language, network },
    )
    .await
    {
        Ok(view) => (StatusCode::CREATED, Json(view)).into_response(),
        Err(error) => error.into_response(),
    }
}

/// `PATCH /api/v1/bots/{id}/checks/{check_id}`
pub(crate) async fn patch_check_route(
    state: AppState,
    AxumPath((bot_id, check_id)): AxumPath<(String, String)>,
    body: Bytes,
) -> Response {
    let bot = match bot_or_not_found(&state, bot_id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    let input = match serde_json::from_slice::<CheckPatchRequest>(&body) {
        Ok(input) => input,
        Err(_) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_bot_check",
                "Send a JSON object with name, script, interval_seconds, condition or state.",
            );
        }
    };
    match update_check(&state, &bot, &check_id, &input).await {
        Ok(view) => Json(view).into_response(),
        Err(error) => error.into_response(),
    }
}

/// `DELETE /api/v1/bots/{id}/checks/{check_id}` — 204, rows cascade.
pub(crate) async fn delete_check_route(
    state: AppState,
    AxumPath((bot_id, check_id)): AxumPath<(String, String)>,
) -> Response {
    let bot = match bot_or_not_found(&state, bot_id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    match delete_check(&state, &bot, &check_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error.into_response(),
    }
}

/// `POST /api/v1/bots/{id}/checks/{check_id}/run` — run immediately and answer
/// 202 with an empty body; the owner panel reloads the list.
pub(crate) async fn run_check_route(
    state: AppState,
    AxumPath((bot_id, check_id)): AxumPath<(String, String)>,
) -> Response {
    let bot = match bot_or_not_found(&state, bot_id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    match run_now(&state, &bot, &check_id).await {
        Ok(()) => StatusCode::ACCEPTED.into_response(),
        Err(error) => error.into_response(),
    }
}

/// `GET /api/v1/bots/{id}/checks/{check_id}/runs?limit=N` — newest first.
pub(crate) async fn check_runs_route(
    state: AppState,
    AxumPath((bot_id, check_id)): AxumPath<(String, String)>,
    Query(query): Query<CheckRunsQuery>,
) -> Response {
    let bot = match bot_or_not_found(&state, bot_id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    let limit = query.limit.unwrap_or(RUNS_DEFAULT_LIMIT).clamp(1, 100);
    match list_runs(&state, &bot, &check_id, limit).await {
        Ok(runs) => Json(runs).into_response(),
        Err(error) => error.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use axum::{body::Body, http::Request};
    use eggui_store::NewCodingWorkspace;
    use tower::ServiceExt;

    use super::*;
    use crate::app;
    use crate::coding::test_support::{live_host_server, live_runtime_root};

    /// The fixture runner is selected by an environment variable, so
    /// every test that runs a check holds this lock and restores the variable.
    static CHECK_RUNNER_ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    struct FixtureRunner {
        _guard: tokio::sync::MutexGuard<'static, ()>,
    }

    impl Drop for FixtureRunner {
        fn drop(&mut self) {
            // SAFETY: this guard serializes every test that touches the
            // variable; the fixture runner itself only reads it.
            unsafe {
                std::env::remove_var("EGGUI_TEST_CHECK_RUNNER");
            }
        }
    }

    async fn fixture_runner() -> FixtureRunner {
        let guard = CHECK_RUNNER_ENV.lock().await;
        // SAFETY: see `FixtureRunner`.
        unsafe {
            std::env::set_var("EGGUI_TEST_CHECK_RUNNER", "fixture");
        }
        FixtureRunner { _guard: guard }
    }

    async fn real_runner() -> tokio::sync::MutexGuard<'static, ()> {
        let guard = CHECK_RUNNER_ENV.lock().await;
        // SAFETY: see `FixtureRunner`.
        unsafe {
            std::env::remove_var("EGGUI_TEST_CHECK_RUNNER");
        }
        guard
    }

    async fn test_state() -> (tempfile::TempDir, AppState) {
        let directory = tempfile::tempdir().unwrap();
        let providers =
            eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
                .await
                .unwrap();
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store);
        (directory, state)
    }

    fn http(method: &str, uri: String, body: Option<serde_json::Value>) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(axum::http::header::HOST, "127.0.0.1:1")
            .header(axum::http::header::ORIGIN, "http://127.0.0.1:1")
            .header(axum::http::header::CONTENT_TYPE, "application/json")
            .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
            .unwrap()
    }

    async fn response_json(response: Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn bot(state: &AppState, name: &str) -> BotRecord {
        state.store.create_bot(Some(name.into())).await.unwrap()
    }

    async fn force_due(state: &AppState, check_id: &str) {
        state
            .store
            .update_bot_check(
                check_id.to_owned(),
                BotCheckPatch {
                    next_run_at_ms: Some(Some(now_ms().saturating_sub(1_000))),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
    }

    async fn check_workspace(state: &AppState, bot_id: &str) -> CodingWorkspace {
        state
            .store
            .bot_check_workspace(bot_id.to_owned())
            .await
            .unwrap()
            .unwrap()
            .workspace
    }

    #[tokio::test]
    async fn storage_cap_reuses_workspace_but_blocks_script_writes_and_guest_runs() {
        let (directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let shell = create_check(&state, &bot, "Shell", "echo original\n", 600, "always")
            .await
            .unwrap();
        let python = create_check_with_modes(
            &state,
            &bot,
            "Python",
            "print('original')\n",
            600,
            "always",
            CheckModes {
                language: CheckLanguage::Python,
                network: NetworkMode::None,
            },
        )
        .await
        .unwrap();
        let workspace = check_workspace(&state, &bot.id).await;

        let admin_role = state
            .auth
            .control
            .list_roles()
            .await
            .unwrap()
            .into_iter()
            .find(|role| role.name == "admin")
            .unwrap();
        let now = now_ms();
        state
            .auth
            .control
            .insert_account(&eggui_control::Account {
                id: state.account_id.clone(),
                username: state.account_id.clone(),
                display_name: "Local".into(),
                password_hash: "test-hash".into(),
                role: "admin".into(),
                role_id: admin_role.id,
                state: "active".into(),
                data_root: directory
                    .path()
                    .join("accounts/local")
                    .to_string_lossy()
                    .into_owned(),
                disabled_at_ms: None,
                must_change_password: false,
                created_at_ms: now,
                updated_at_ms: now,
                last_login_at_ms: None,
            })
            .await
            .unwrap();

        state
            .auth
            .control
            .set_account_quota(
                &state.account_id,
                eggui_control::provider_access::AccountQuota {
                    storage_bytes: Some(0),
                    ..Default::default()
                },
                None,
                None,
                now,
            )
            .await
            .unwrap();

        assert_eq!(
            ensure_workspace(&state, &bot).await.unwrap().id,
            workspace.id,
            "an existing check workspace does not pay the 64 KiB allocation reservation"
        );

        let script_path = Path::new(&workspace.root_path).join(&shell.script_path);
        let update_error = update_check(
            &state,
            &bot,
            &shell.id,
            &CheckPatchRequest {
                script: Some("echo replacement\n".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert_eq!(update_error.code(), "quota_exceeded");
        assert_eq!(update_error.status(), StatusCode::FORBIDDEN);
        assert!(update_error.sentence().contains("storage_bytes"));
        assert_eq!(
            std::fs::read_to_string(script_path).unwrap(),
            "echo original\n",
            "a refused atomic update leaves the old script intact"
        );

        let new_bot = self::bot(&state, "New bot").await;
        let create_error = create_check(&state, &new_bot, "New check", "echo new\n", 600, "always")
            .await
            .unwrap_err();
        assert_eq!(create_error.code(), "quota_exceeded");
        assert_eq!(create_error.status(), StatusCode::FORBIDDEN);
        assert!(create_error.sentence().contains("storage_bytes"));
        assert!(
            state
                .store
                .bot_check_workspace(new_bot.id.clone())
                .await
                .unwrap()
                .is_none()
        );

        for check in [&shell, &python] {
            let run_error = run_now(&state, &bot, &check.id).await.unwrap_err();
            assert_eq!(run_error.code(), "quota_unavailable");
            assert_eq!(run_error.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert!(run_error.sentence().contains("storage_bytes"));
            assert!(
                state
                    .store
                    .list_bot_check_runs(check.id.clone(), 10)
                    .await
                    .unwrap()
                    .is_empty(),
                "a refused guest run creates no execution row"
            );
        }
        assert!(
            CheckError::QuotaExceeded
                .sentence()
                .contains("coding_workspaces")
        );
    }

    #[tokio::test]
    async fn checks_create_list_update_pause_and_delete() {
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let created = create_check(&state, &bot, "Nightly", "echo ok\n", 600, "nonzero")
            .await
            .unwrap();
        assert_eq!(created.name, "Nightly");
        assert_eq!(created.condition, "nonzero");
        assert_eq!(created.state, "active");
        assert_eq!(created.consecutive_failures, 0);
        assert_eq!(created.script.as_deref(), Some("echo ok\n"));
        assert!(created.last_run.is_none());
        assert!(created.script_path.starts_with("checks/"));
        assert!(created.script_path.ends_with(".sh"));
        let due = created.next_run_at_ms.unwrap();
        assert!(due >= now_ms() + 590_000, "{due}");

        // The script is on disk in the check workspace, mode 0700.
        let workspace = check_workspace(&state, &bot.id).await;
        let script_path = Path::new(&workspace.root_path).join(&created.script_path);
        assert!(script_path.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&script_path)
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700);
        }

        let listed = list_checks(&state, &bot).await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, created.id);

        // Pausing keeps the stored due time; resuming moves it one interval out.
        let paused = update_check(
            &state,
            &bot,
            &created.id,
            &CheckPatchRequest {
                state: Some("paused".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(paused.state, "paused");
        assert_eq!(paused.next_run_at_ms, created.next_run_at_ms);
        let resumed = update_check(
            &state,
            &bot,
            &created.id,
            &CheckPatchRequest {
                state: Some("active".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(resumed.state, "active");
        assert!(resumed.next_run_at_ms.unwrap() >= due);

        let renamed = update_check(
            &state,
            &bot,
            &created.id,
            &CheckPatchRequest {
                name: Some("Morning".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(renamed.name, "Morning");
        let rescripted = update_check(
            &state,
            &bot,
            &created.id,
            &CheckPatchRequest {
                script: Some("echo two\n".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(rescripted.script.as_deref(), Some("echo two\n"));

        let interval = update_check(
            &state,
            &bot,
            &created.id,
            &CheckPatchRequest {
                interval_seconds: Some(900),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(interval.interval_seconds, 900);
        assert!(interval.next_run_at_ms.unwrap() >= now_ms() + 890_000);

        let invalid = update_check(
            &state,
            &bot,
            &created.id,
            &CheckPatchRequest {
                interval_seconds: Some(10),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(invalid, CheckError::Invalid(_)));

        delete_check(&state, &bot, &created.id).await.unwrap();
        assert!(
            !script_path.is_file(),
            "deleting a check removes its script file"
        );
        assert!(list_checks(&state, &bot).await.unwrap().is_empty());
        let gone = delete_check(&state, &bot, &created.id).await.unwrap_err();
        assert!(matches!(gone, CheckError::NotFound));
    }

    #[test]
    fn relative_check_script_stays_inside_the_check_workspace() {
        assert_eq!(
            relative_check_script("checks/abc.sh"),
            Some(Path::new("checks/abc.sh"))
        );
        assert!(relative_check_script("checks/nested/abc.py").is_some());
        assert!(relative_check_script("checks/./abc.sh").is_some());
        for bad in [
            "",
            "checks",
            "checks/",
            "other/abc.sh",
            "../checks/abc.sh",
            "checks/../abc.sh",
            "/checks/abc.sh",
        ] {
            assert_eq!(
                relative_check_script(bad),
                None,
                "{bad:?} must not be joined onto the workspace root"
            );
        }
    }

    #[tokio::test]
    async fn a_check_refuses_a_bad_name_an_oversized_script_and_a_foreign_check() {
        let (_directory, state) = test_state().await;
        let alpha = bot(&state, "Alpha").await;
        let beta = bot(&state, "Beta").await;

        for (name, script, interval, condition) in [
            ("", "echo ok", 600, "nonzero"),
            (
                "Nightly",
                &"x".repeat(MAX_BOT_CHECK_SCRIPT_BYTES + 1),
                600,
                "nonzero",
            ),
            ("Nightly", "echo ok", 60, "nonzero"),
            ("Nightly", "echo ok", 600, "sometimes"),
        ] {
            let error = create_check(&state, &alpha, name, script, interval, condition)
                .await
                .unwrap_err();
            assert!(matches!(error, CheckError::Invalid(_)), "{name:?}");
        }
        assert!(list_checks(&state, &alpha).await.unwrap().is_empty());
        assert!(
            state
                .store
                .bot_check_workspace(alpha.id.clone())
                .await
                .unwrap()
                .is_none(),
            "a refused create allocates no workspace"
        );

        let created = create_check(&state, &alpha, "Nightly", "echo ok", 600, "nonzero")
            .await
            .unwrap();
        let duplicate = create_check(&state, &alpha, "Nightly", "echo ok", 600, "nonzero")
            .await
            .unwrap_err();
        assert!(matches!(
            duplicate,
            CheckError::Store(ref error) if error.0 == eggui_store::BOT_CHECK_NAME_TAKEN
        ));
        // The rejected duplicate leaves only the original script.
        let workspace = check_workspace(&state, &alpha.id).await;
        let scripts = std::fs::read_dir(Path::new(&workspace.root_path).join("checks"))
            .unwrap()
            .count();
        assert_eq!(scripts, 1);

        // A check id is scoped to its own bot.
        let error = update_check(
            &state,
            &beta,
            &created.id,
            &CheckPatchRequest {
                name: Some("Other".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(error, CheckError::NotFound));
        let error = delete_check(&state, &beta, &created.id).await.unwrap_err();
        assert!(matches!(error, CheckError::NotFound));
    }

    #[tokio::test]
    async fn runs_create_list_patch_run_and_delete_with_the_web_payload() {
        let _fixture = fixture_runner().await;
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let router = app(state.clone());
        let base = format!("/api/v1/bots/{}/checks", bot.id);

        let response = router
            .clone()
            .oneshot(http(
                "POST",
                base.clone(),
                Some(serde_json::json!({
                    "name": "Nightly",
                    "script": "echo ok\n",
                    "interval_seconds": 600,
                    "condition": "always"
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let created = response_json(response).await;
        let check_id = created["id"].as_str().unwrap().to_owned();
        assert_eq!(created["bot_id"], bot.id);
        assert_eq!(created["name"], "Nightly");
        assert_eq!(created["script"], "echo ok\n");
        assert_eq!(created["language"], "python");
        assert_eq!(created["network"], "nat");
        assert_eq!(created["script_path"], format!("checks/{check_id}.py"));
        assert_eq!(created["interval_seconds"], 600);
        assert_eq!(created["condition"], "always");
        assert_eq!(created["state"], "active");
        assert!(created["next_run_at_ms"].is_i64());
        assert!(created["last_run"].is_null());

        let response = router
            .clone()
            .oneshot(http("GET", base.clone(), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let listed = response_json(response).await;
        assert_eq!(listed.as_array().unwrap().len(), 1);
        assert_eq!(listed[0]["id"], created["id"]);

        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("{base}/{check_id}"),
                Some(serde_json::json!({"interval_seconds": 900, "state": "paused"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let patched = response_json(response).await;
        assert_eq!(patched["interval_seconds"], 900);
        assert_eq!(patched["state"], "paused");

        // Resume, then run now: the route answers 202 with an empty body and
        // the run is already finished when the next list read happens.
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("{base}/{check_id}"),
                Some(serde_json::json!({"state": "active"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = router
            .clone()
            .oneshot(http("POST", format!("{base}/{check_id}/run"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        assert!(body.is_empty(), "the run route has an empty body");

        let response = router
            .clone()
            .oneshot(http("GET", format!("{base}/{check_id}/runs?limit=5"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let runs = response_json(response).await;
        assert_eq!(runs.as_array().unwrap().len(), 1);
        assert_eq!(runs[0]["outcome"], "matched");
        assert_eq!(runs[0]["exit_code"], 0);
        assert!(runs[0]["output_digest"].is_string());
        assert!(runs[0]["wake_id"].is_string());

        // The condition `always` enqueued a notification wake.
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(wakes.len(), 1);
        assert_eq!(wakes[0].trigger, "notification");
        assert!(
            wakes[0]
                .reason
                .contains("Check \"Nightly\" matched: exit 0")
        );

        let response = router
            .clone()
            .oneshot(http("DELETE", format!("{base}/{check_id}"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let response = router
            .clone()
            .oneshot(http("GET", base.clone(), None))
            .await
            .unwrap();
        assert_eq!(response_json(response).await.as_array().unwrap().len(), 0);
        let response = router
            .clone()
            .oneshot(http("GET", format!("{base}/{check_id}/runs"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response_json(response).await["code"], "bot_check_not_found");
    }

    #[tokio::test]
    async fn check_routes_report_the_fixed_error_codes() {
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let router = app(state.clone());
        let base = format!("/api/v1/bots/{}/checks", bot.id);

        let response = router
            .clone()
            .oneshot(http(
                "POST",
                base.clone(),
                Some(serde_json::json!({"name": "Bad", "script": "echo", "interval_seconds": 1, "condition": "always"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(response_json(response).await["code"], "invalid_bot_check");

        let response = router
            .clone()
            .oneshot(http("POST", base.clone(), Some(serde_json::json!({}))))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(response_json(response).await["code"], "invalid_bot_check");

        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots/missing/checks".into(),
                Some(serde_json::json!({"name": "X", "script": "echo", "interval_seconds": 600, "condition": "always"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response_json(response).await["code"], "bot_not_found");

        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("{base}/missing"),
                Some(serde_json::json!({"name": "X"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response_json(response).await["code"], "bot_check_not_found");
    }

    #[tokio::test]
    async fn a_quiet_run_enqueues_no_wake() {
        let _fixture = fixture_runner().await;
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let check = create_check(&state, &bot, "Quiet", "echo ok\n", 600, "nonzero")
            .await
            .unwrap();
        force_due(&state, &check.id).await;

        run_due(&state).await;

        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].outcome, "quiet");
        assert_eq!(runs[0].exit_code, Some(0));
        assert!(runs[0].output_digest.is_some());
        assert!(runs[0].wake_id.is_none());
        assert!(
            state
                .store
                .list_bot_wakes(bot.id.clone(), 10)
                .await
                .unwrap()
                .is_empty()
        );
        let stored = state
            .store
            .get_bot_check(check.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.consecutive_failures, 0);
        assert_eq!(stored.last_exit_code, Some(0));
        assert!(stored.next_run_at_ms.unwrap() > now_ms());
    }

    #[tokio::test]
    async fn a_nonzero_match_wakes_with_the_bounded_reason() {
        let _fixture = fixture_runner().await;
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let check = create_check(&state, &bot, "Nightly", "exit 1\n", 600, "nonzero")
            .await
            .unwrap();
        force_due(&state, &check.id).await;

        run_due(&state).await;

        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].outcome, "matched");
        assert_eq!(runs[0].exit_code, Some(1));
        let wake_id = runs[0].wake_id.clone().expect("a matched run wakes");
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(wakes.len(), 1);
        assert_eq!(wakes[0].id, wake_id);
        assert_eq!(wakes[0].trigger, "notification");
        assert!(
            wakes[0]
                .reason
                .starts_with("Check \"Nightly\" matched: exit 1"),
            "{}",
            wakes[0].reason
        );
        assert!(
            wakes[0].reason.contains("fixture: exit 1"),
            "{}",
            wakes[0].reason
        );
        assert!(
            wakes[0].reason.contains(&format!("run {}", runs[0].id)),
            "{}",
            wakes[0].reason
        );
        assert!(wakes[0].reason.chars().count() <= 2000);
    }

    #[tokio::test]
    async fn changed_wakes_on_the_first_and_new_output_but_not_on_the_same_output() {
        let _fixture = fixture_runner().await;
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let check = create_check(&state, &bot, "Watcher", "echo one\n", 600, "changed")
            .await
            .unwrap();

        force_due(&state, &check.id).await;
        run_due(&state).await;
        let first = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(first[0].outcome, "matched", "no baseline counts as changed");
        assert!(first[0].wake_id.is_some());
        let first_digest = first[0].output_digest.clone();

        force_due(&state, &check.id).await;
        run_due(&state).await;
        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(runs[0].outcome, "quiet", "same digest is quiet");
        assert!(runs[0].wake_id.is_none());
        assert_eq!(runs[0].output_digest, first_digest);

        update_check(
            &state,
            &bot,
            &check.id,
            &CheckPatchRequest {
                script: Some("echo two\n".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        force_due(&state, &check.id).await;
        run_due(&state).await;
        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(runs[0].outcome, "matched", "new digest matches");
        assert!(runs[0].wake_id.is_some());
        assert_ne!(runs[0].output_digest, first_digest);
    }

    #[tokio::test]
    async fn always_wakes_on_every_run() {
        let _fixture = fixture_runner().await;
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let check = create_check(&state, &bot, "Heartbeat", "echo beat\n", 600, "always")
            .await
            .unwrap();

        for expected in 1..=2 {
            force_due(&state, &check.id).await;
            run_due(&state).await;
            let runs = state
                .store
                .list_bot_check_runs(check.id.clone(), 10)
                .await
                .unwrap();
            assert_eq!(runs.len(), expected);
            assert_eq!(runs[0].outcome, "matched");
            assert!(runs[0].wake_id.is_some());
        }
    }

    #[tokio::test]
    async fn the_first_failure_wakes_and_the_second_does_not() {
        let _real = real_runner().await;
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let check = create_check(&state, &bot, "Broken", "echo ok\n", 600, "nonzero")
            .await
            .unwrap();

        // No runtime is installed: the run fails before a VM starts.
        run_now(&state, &bot, &check.id).await.unwrap();
        let first = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(first[0].outcome, "failed");
        assert_eq!(first[0].error_code.as_deref(), Some("runtime_unavailable"));
        assert!(first[0].wake_id.is_some(), "the first failure wakes");
        assert_eq!(
            state
                .store
                .list_bot_wakes(bot.id.clone(), 10)
                .await
                .unwrap()
                .len(),
            1
        );

        run_now(&state, &bot, &check.id).await.unwrap();
        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(runs[0].outcome, "failed");
        assert!(
            runs[0].wake_id.is_none(),
            "a second consecutive failure stays quiet"
        );
        assert_eq!(
            state
                .store
                .list_bot_wakes(bot.id.clone(), 10)
                .await
                .unwrap()
                .len(),
            1
        );
        let stored = state
            .store
            .get_bot_check(check.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.consecutive_failures, 2);
    }

    #[tokio::test]
    async fn paused_checks_and_paused_bots_do_not_run() {
        let _fixture = fixture_runner().await;
        let (_directory, state) = test_state().await;
        let alpha = bot(&state, "Alpha").await;
        let beta = bot(&state, "Beta").await;
        let paused_check = create_check(&state, &alpha, "Paused", "echo ok\n", 600, "always")
            .await
            .unwrap();
        update_check(
            &state,
            &alpha,
            &paused_check.id,
            &CheckPatchRequest {
                state: Some("paused".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        force_due(&state, &paused_check.id).await;

        let retired_check = create_check(&state, &beta, "Retired", "echo ok\n", 600, "always")
            .await
            .unwrap();
        force_due(&state, &retired_check.id).await;
        state.store.retire_bot(beta.id.clone()).await.unwrap();

        run_due(&state).await;

        assert!(
            state
                .store
                .list_bot_check_runs(paused_check.id.clone(), 10)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            state
                .store
                .list_bot_check_runs(retired_check.id.clone(), 10)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn a_busy_workspace_is_skipped_and_retried_in_a_minute() {
        let _real = real_runner().await;
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let check = create_check(&state, &bot, "Busy", "echo ok\n", 600, "always")
            .await
            .unwrap();
        let workspace = check_workspace(&state, &bot.id).await;
        let held = state
            .coding_workspaces
            .hold_lock_for_test(&workspace.id)
            .await;
        force_due(&state, &check.id).await;

        run_due(&state).await;
        drop(held);

        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].outcome, "skipped");
        assert_eq!(runs[0].error_code.as_deref(), Some("workspace_busy"));
        assert!(runs[0].wake_id.is_none());
        assert!(
            state
                .store
                .list_bot_wakes(bot.id.clone(), 10)
                .await
                .unwrap()
                .is_empty()
        );
        let stored = state
            .store
            .get_bot_check(check.id.clone())
            .await
            .unwrap()
            .unwrap();
        let next = stored.next_run_at_ms.unwrap();
        assert!(next >= now_ms() + 50_000, "{next}");
        assert!(next <= now_ms() + 70_000, "{next}");
    }

    #[tokio::test]
    async fn a_full_workspace_cap_defers_the_check_as_skipped() {
        let _real = real_runner().await;
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let check = create_check(&state, &bot, "Deferred", "echo ok\n", 600, "always")
            .await
            .unwrap();
        let workspace = check_workspace(&state, &bot.id).await;
        state
            .store
            .soft_delete_coding_workspace(workspace.id, now_ms())
            .await
            .unwrap();
        state.store.set_coding_max_workspaces(1).await.unwrap();
        let owner = _directory.path().join("owner");
        state
            .store
            .create_coding_workspace(NewCodingWorkspace {
                id: "owner-ws".into(),
                title: "Owner".into(),
                conversation_id: None,
                root_path: owner.join("root").display().to_string(),
                home_path: owner.join("home.ext4").display().to_string(),
                runtime_version: None,
            })
            .await
            .unwrap();
        force_due(&state, &check.id).await;

        run_due(&state).await;

        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].outcome, "skipped");
        assert_eq!(runs[0].error_code.as_deref(), Some("workspace_unavailable"));
        assert!(runs[0].wake_id.is_none());
        assert!(
            state
                .store
                .list_bot_wakes(bot.id.clone(), 10)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn run_now_is_busy_while_a_run_is_in_flight() {
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let check = create_check(&state, &bot, "Busy", "echo ok\n", 600, "always")
            .await
            .unwrap();
        state
            .store
            .insert_bot_check_run(NewBotCheckRun {
                check_id: check.id.clone(),
                started_at_ms: now_ms(),
            })
            .await
            .unwrap();

        let error = run_now(&state, &bot, &check.id).await.unwrap_err();
        assert!(matches!(error, CheckError::Busy));
        assert_eq!(error.status(), StatusCode::CONFLICT);
        assert_eq!(error.code(), "bot_check_busy");

        let router = app(state.clone());
        let response = router
            .oneshot(http(
                "POST",
                format!("/api/v1/bots/{}/checks/{}/run", bot.id, check.id),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(response_json(response).await["code"], "bot_check_busy");
    }

    #[tokio::test]
    async fn the_tool_accepts_explicit_modes_and_rejects_unknown_values() {
        let _fixture = fixture_runner().await;
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let base = serde_json::json!({
            "action": "create",
            "name": "Mode check",
            "script": "echo ok\n",
            "interval_seconds": 600,
            "condition": "always"
        });
        let mut invalid_language = base.clone();
        invalid_language["language"] = serde_json::json!("ruby");
        assert!(
            tool_action(&state, &bot, &invalid_language)
                .await
                .unwrap_err()
                .contains("language must be sh or python")
        );
        let mut invalid_network = base.clone();
        invalid_network["network"] = serde_json::json!("public");
        assert!(
            tool_action(&state, &bot, &invalid_network)
                .await
                .unwrap_err()
                .contains("network must be nat or none")
        );
        assert!(
            state
                .store
                .list_bot_checks(bot.id.clone())
                .await
                .unwrap()
                .is_empty()
        );

        let mut explicit = base;
        explicit["language"] = serde_json::json!("sh");
        explicit["network"] = serde_json::json!("none");
        let created: serde_json::Value =
            serde_json::from_str(&tool_action(&state, &bot, &explicit).await.unwrap()).unwrap();
        assert_eq!(created["language"], "sh");
        assert_eq!(created["network"], "none");
    }

    #[tokio::test]
    async fn the_tool_creates_lists_updates_runs_and_deletes() {
        let _fixture = fixture_runner().await;
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;

        let created = tool_action(
            &state,
            &bot,
            &serde_json::json!({
                "action": "create",
                "name": "Nightly",
                "script": "echo ok\n",
                "interval_seconds": 600,
                "condition": "always"
            }),
        )
        .await
        .expect("create succeeds");
        let created: serde_json::Value = serde_json::from_str(&created).unwrap();
        let check_id = created["id"].as_str().unwrap().to_owned();
        assert_eq!(created["state"], "active");
        assert_eq!(created["interval_seconds"], 600);
        assert_eq!(created["condition"], "always");
        assert_eq!(created["language"], "python");
        assert_eq!(created["network"], "nat");
        assert!(created["next_run_at_ms"].is_i64());
        assert_eq!(created["runs"].as_array().unwrap().len(), 0);

        let listed_text = tool_action(&state, &bot, &serde_json::json!({"action": "list"}))
            .await
            .expect("list succeeds");
        let listed: serde_json::Value = serde_json::from_str(&listed_text).unwrap();
        assert_eq!(listed["checks"].as_array().unwrap().len(), 1);

        let paused_text = tool_action(
            &state,
            &bot,
            &serde_json::json!({"action": "pause", "check_id": check_id}),
        )
        .await
        .expect("pause succeeds");
        let paused: serde_json::Value = serde_json::from_str(&paused_text).unwrap();
        assert_eq!(paused["state"], "paused");
        let resumed_text = tool_action(
            &state,
            &bot,
            &serde_json::json!({"action": "resume", "check_id": check_id}),
        )
        .await
        .expect("resume succeeds");
        let resumed: serde_json::Value = serde_json::from_str(&resumed_text).unwrap();
        assert_eq!(resumed["state"], "active");

        let ran_text = tool_action(
            &state,
            &bot,
            &serde_json::json!({"action": "run_now", "check_id": check_id}),
        )
        .await
        .expect("run succeeds");
        let ran: serde_json::Value = serde_json::from_str(&ran_text).unwrap();
        assert_eq!(ran["runs"][0]["outcome"], "matched");
        assert!(ran["last_output_digest"].is_string());

        let deleted_text = tool_action(
            &state,
            &bot,
            &serde_json::json!({"action": "delete", "check_id": check_id}),
        )
        .await
        .expect("delete succeeds");
        let deleted: serde_json::Value = serde_json::from_str(&deleted_text).unwrap();
        assert_eq!(deleted["deleted"], true);

        let error = tool_action(&state, &bot, &serde_json::json!({"action": "nope"}))
            .await
            .unwrap_err();
        assert!(error.contains("requires an action"));
        let missing = tool_action(&state, &bot, &serde_json::json!({"action": "update"}))
            .await
            .unwrap_err();
        assert!(missing.contains("requires check_id"));
    }

    #[tokio::test]
    async fn deleting_the_bot_removes_the_check_workspace_and_rows() {
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let check = create_check(&state, &bot, "Nightly", "echo ok\n", 600, "always")
            .await
            .unwrap();
        let workspace = check_workspace(&state, &bot.id).await;
        let workspace_dir = state.coding_workspaces.workspaces_dir().join(&workspace.id);
        std::fs::write(workspace_dir.join("root").join("notes.txt"), "hello").unwrap();
        assert!(workspace_dir.is_dir());

        let router = app(state.clone());
        let response = router
            .oneshot(http("DELETE", format!("/api/v1/bots/{}", bot.id), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        assert!(
            !workspace_dir.exists(),
            "the check workspace files are gone"
        );
        assert!(
            state
                .store
                .bot_check_workspace(bot.id.clone())
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            state
                .store
                .get_coding_workspace(workspace.id.clone())
                .await
                .unwrap()
                .unwrap()
                .deleted_at_ms
                .is_some()
        );
        assert!(
            state
                .store
                .list_bot_checks(bot.id.clone())
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            state
                .store
                .list_bot_check_runs(check.id.clone(), 10)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn the_coding_manager_does_not_list_check_workspaces() {
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        create_check(&state, &bot, "Nightly", "echo ok\n", 600, "always")
            .await
            .unwrap();
        state
            .store
            .create_coding_workspace(NewCodingWorkspace {
                id: "owner-ws".into(),
                title: "Owner".into(),
                conversation_id: None,
                root_path: "unused-root".into(),
                home_path: "unused-home".into(),
                runtime_version: None,
            })
            .await
            .unwrap();

        let listed = state.coding_workspaces.list(false).await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "owner-ws");
    }

    #[tokio::test]
    async fn a_python_check_runs_as_a_program_and_keeps_the_condition_path() {
        let _fixture = fixture_runner().await;
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let check = create_check_with_modes(
            &state,
            &bot,
            "Program",
            "print('ok')\n",
            600,
            "nonzero",
            CheckModes {
                language: CheckLanguage::Python,
                network: NetworkMode::Nat,
            },
        )
        .await
        .unwrap();
        assert!(check.script_path.ends_with(".py"));
        force_due(&state, &check.id).await;

        run_due(&state).await;

        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(runs.len(), 1);
        // No terminal result: the check's condition still decides, exactly as
        // it did before the program path existed.
        assert_eq!(runs[0].outcome, "quiet");
        assert_eq!(runs[0].exit_code, Some(0));
        assert!(
            state
                .store
                .list_bot_program_calls(runs[0].id.clone())
                .await
                .unwrap()
                .is_empty()
        );
        // The harness wrote the prelude and round file, and removed its driver.
        let workspace = check_workspace(&state, &bot.id).await;
        let root = Path::new(&workspace.root_path);
        assert!(root.join(".eggui-program/eggui_program.py").is_file());
        assert!(root.join(".eggui-program/round.json").is_file());
        assert!(
            !root
                .join(program::driver_path(&check.script_path).unwrap())
                .exists()
        );
    }

    #[tokio::test]
    async fn a_program_wake_is_one_notification_naming_the_program_and_call_count() {
        let (_directory, state) = test_state().await;
        let bot = bot(&state, "Alpha").await;
        let check = create_check_with_modes(
            &state,
            &bot,
            "Program wake",
            "print('ok')\n",
            600,
            "nonzero",
            CheckModes {
                language: CheckLanguage::Python,
                network: NetworkMode::None,
            },
        )
        .await
        .unwrap();
        let run = state
            .store
            .insert_bot_check_run(NewBotCheckRun {
                check_id: check.id.clone(),
                started_at_ms: now_ms(),
            })
            .await
            .unwrap();
        let payload = serde_json::json!({"outcome": "wake", "reason": "the page changed"});
        let reason = program::wake_reason(&check.name, 3, &payload, &run.id);
        let wake_id = wakes::enqueue_check_wake(&state, &bot.id, reason)
            .await
            .map(|wake| wake.id);
        let output = CheckRunOutput {
            exit_code: 0,
            stdout: String::new(),
            stderr: String::new(),
            timed_out: false,
            digest: "digest".to_owned(),
        };
        finish_program_run(
            &state,
            &run.id,
            "matched",
            &output,
            wake_id.clone(),
            Some(payload_excerpt(&payload)),
        )
        .await;

        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 5)
            .await
            .unwrap();
        assert_eq!(runs[0].outcome, "matched");
        assert_eq!(runs[0].wake_id, wake_id);
        assert!(
            runs[0]
                .output_excerpt
                .as_deref()
                .unwrap()
                .contains("the page changed")
        );
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(wakes.len(), 1, "exactly one wake per program result");
        assert!(
            wakes[0].reason.contains("Program \"Program wake\""),
            "{}",
            wakes[0].reason
        );
        assert!(wakes[0].reason.contains("3 calls"), "{}", wakes[0].reason);
    }

    // ---- Live qualification (ignored by default) --------------------

    /// Acceptance on a real VM: a Python program asks for two palette
    /// calls across rounds, both settle on the ledger, and its terminal payload
    /// wakes the bot once.
    ///
    /// Ignored by default: it needs the installed eggui-vm runtime and the
    /// check image, which is pulled on first use.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "boots a real VM; needs the installed runtime and image store"]
    async fn live_program_calls_round_trip_on_the_vm() {
        let _real = real_runner().await;
        let runtime_root = live_runtime_root();
        let (directory, mut state) = test_state().await;
        // The palette's memory adapter is local; fetch would need a live
        // Eggsearch and is not needed to qualify the round loop.
        state.eggsearch = None;
        state.coding_workspaces = crate::coding::WorkspaceSupervisor::new(
            directory.path(),
            state.store.clone(),
            crate::coding::RuntimeManager::for_tests(runtime_root),
        )
        .with_boot_timeout(Duration::from_secs(180));
        let bot = bot(&state, "Live program").await;
        state
            .store
            .create_memory(memory(
                "project",
                Some(&bot.folder_id),
                "Live scope",
                "livemarker in this bot folder",
            ))
            .await
            .unwrap();
        let script = r#"first = tool("memory_search", query="livemarker")
second = tool("memory_search", query="livemarker")
seen = len(first["results"]) + len(second["results"])
result({"outcome": "wake", "reason": "two calls saw %d memories" % seen})
"#;
        let check = create_check_with_modes(
            &state,
            &bot,
            "Live program",
            script,
            600,
            "nonzero",
            CheckModes {
                language: CheckLanguage::Python,
                network: NetworkMode::None,
            },
        )
        .await
        .unwrap();
        let started = std::time::Instant::now();
        run_now(&state, &bot, &check.id)
            .await
            .expect("the program run completes");
        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 5)
            .await
            .unwrap();
        assert_eq!(runs.len(), 1);
        let run = &runs[0];
        println!(
            "run: outcome={} exit={:?} error={:?} excerpt={:?} elapsed={:?}",
            run.outcome,
            run.exit_code,
            run.error_code,
            run.output_excerpt,
            started.elapsed()
        );
        assert_eq!(
            run.outcome, "matched",
            "error={:?} excerpt={:?}",
            run.error_code, run.output_excerpt
        );
        let calls = state
            .store
            .list_bot_program_calls(run.id.clone())
            .await
            .unwrap();
        println!(
            "calls: {:?}",
            calls
                .iter()
                .map(|call| (
                    call.seq,
                    call.tool.as_str(),
                    call.state.as_str(),
                    call.error_code.as_deref()
                ))
                .collect::<Vec<_>>()
        );
        assert_eq!(calls.len(), 2, "one broker call per round");
        assert!(calls.iter().all(|call| call.state == "completed"));
        assert!(calls.iter().all(|call| call.result_json.is_some()));
        let wakes = state.store.list_bot_wakes(bot.id.clone(), 5).await.unwrap();
        assert_eq!(wakes.len(), 1, "exactly one wake for the terminal payload");
        assert!(wakes[0].reason.contains("2 calls"), "{}", wakes[0].reason);
        assert!(
            run.output_excerpt
                .as_deref()
                .unwrap_or_default()
                .contains("two calls saw"),
            "{:?}",
            run.output_excerpt
        );
    }

    /// §9 on a real VM: a program polls two URLs through the broker and
    /// wakes only when the second page changes.
    ///
    /// The guest has no egress; every `fetch` is a host-side palette call, so the
    /// fake Eggsearch on loopback is the whole boundary.
    ///
    /// Ignored by default: it needs the installed eggui-vm runtime and the check
    /// image, which is pulled on first use.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "boots a real VM; needs the installed runtime and image store"]
    async fn live_program_polls_two_urls_and_wakes_when_the_second_changes() {
        let _real = real_runner().await;
        let runtime_root = live_runtime_root();
        let site = crate::bots::test_support::fetch_site(&[
            ("https://example.com/one", "page one v1"),
            ("https://example.com/two", "page two v1"),
        ])
        .await;
        let (directory, mut state) = test_state().await;
        state.eggsearch =
            Some(eggui_integrations::eggsearch::EggsearchClient::new(site.endpoint()).unwrap());
        state.coding_workspaces = crate::coding::WorkspaceSupervisor::new(
            directory.path(),
            state.store.clone(),
            crate::coding::RuntimeManager::for_tests(runtime_root),
        )
        .with_boot_timeout(Duration::from_secs(180));
        let bot = bot(&state, "Live poller").await;
        let script = r#"first = tool("fetch", url="https://example.com/one")
second = tool("fetch", url="https://example.com/two")
changed = "v2" in second["text"]
result({
    "outcome": "wake" if changed else "quiet",
    "reason": "second page is " + ("new" if changed else "unchanged"),
})
"#;
        let check = create_check_with_modes(
            &state,
            &bot,
            "Live poller",
            script,
            600,
            "nonzero",
            CheckModes {
                language: CheckLanguage::Python,
                // The program's calls leave from the host, so the guest itself
                // needs no network at all.
                network: NetworkMode::None,
            },
        )
        .await
        .unwrap();

        run_now(&state, &bot, &check.id)
            .await
            .expect("the first poll completes");
        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        println!(
            "first poll: outcome={} exit={:?} excerpt={:?}",
            runs[0].outcome, runs[0].exit_code, runs[0].output_excerpt
        );
        assert_eq!(
            runs[0].outcome, "quiet",
            "an unchanged second page does not wake: {:?}",
            runs[0].output_excerpt
        );
        assert!(runs[0].wake_id.is_none());
        let first_calls = state
            .store
            .list_bot_program_calls(runs[0].id.clone())
            .await
            .unwrap();
        assert_eq!(first_calls.len(), 2, "one brokered call per round");
        assert!(first_calls.iter().all(|call| call.state == "completed"));

        site.serve("https://example.com/two", "page two v2");
        run_now(&state, &bot, &check.id)
            .await
            .expect("the second poll completes");
        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        println!(
            "second poll: outcome={} exit={:?} excerpt={:?}",
            runs[0].outcome, runs[0].exit_code, runs[0].output_excerpt
        );
        assert_eq!(
            runs[0].outcome, "matched",
            "the changed second page wakes: {:?}",
            runs[0].output_excerpt
        );
        // The excerpt is the program's terminal payload, not its stdout; the page
        // body it read is on the ledger.
        assert!(
            runs[0]
                .output_excerpt
                .as_deref()
                .unwrap_or_default()
                .contains("second page is new"),
            "{:?}",
            runs[0].output_excerpt
        );
        let second_calls = state
            .store
            .list_bot_program_calls(runs[0].id.clone())
            .await
            .unwrap();
        assert_eq!(second_calls.len(), 2);
        assert!(
            second_calls.iter().any(|call| call
                .result_json
                .as_deref()
                .unwrap_or_default()
                .contains("page two v2")),
            "the changed body reached the program: {:?}",
            second_calls
        );
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(wakes.len(), 1, "only the change wakes");
        assert!(
            wakes[0].reason.contains("second page is new"),
            "{}",
            wakes[0].reason
        );

        let urls = site.urls().await;
        println!("brokered fetches: {urls:?}");
        assert_eq!(urls.len(), 4, "two fetches per poll, twice");
        assert_eq!(urls[0], "https://example.com/one");
        assert_eq!(urls[1], "https://example.com/two");
        assert_eq!(urls[2], "https://example.com/one");
        assert_eq!(urls[3], "https://example.com/two");
    }

    /// Acceptance on a real VM: a Python check with egress reads a page the
    /// host serves, wakes on the first run and on a changed page, and stays quiet
    /// when the page is unchanged.
    ///
    /// Ignored by default: it needs the installed eggui-vm runtime, the check
    /// image and host egress on the NAT gateway.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "boots a real VM; needs the installed runtime and image store"]
    async fn live_python_check_wakes_only_when_the_served_page_changes() {
        let _real = real_runner().await;
        let runtime_root = live_runtime_root();
        let server = live_host_server("live-page v1");
        let (directory, mut state) = test_state().await;
        state.coding_workspaces = crate::coding::WorkspaceSupervisor::new(
            directory.path(),
            state.store.clone(),
            crate::coding::RuntimeManager::for_tests(runtime_root),
        )
        .with_boot_timeout(Duration::from_secs(180));
        let bot = bot(&state, "Live watcher").await;
        // 192.168.64.1 is the VM's NAT gateway, which is this host; the guest has
        // no other route.
        let script = format!(
            r#"import urllib.request
with urllib.request.urlopen("http://192.168.64.1:{}/marker", timeout=15) as response:
    print(response.read(400).decode("utf-8", "replace"))
"#,
            server.port()
        );
        let check = create_check_with_modes(
            &state,
            &bot,
            "Live watcher",
            &script,
            600,
            "changed",
            CheckModes {
                language: CheckLanguage::Python,
                network: NetworkMode::Nat,
            },
        )
        .await
        .unwrap();

        run_now(&state, &bot, &check.id)
            .await
            .expect("the first live run completes");
        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        println!(
            "first: outcome={} exit={:?} excerpt={:?}",
            runs[0].outcome, runs[0].exit_code, runs[0].output_excerpt
        );
        assert_eq!(
            runs[0].outcome, "matched",
            "a first run has no baseline: {:?}",
            runs[0].output_excerpt
        );
        assert!(runs[0].wake_id.is_some(), "the first match wakes");
        assert!(
            runs[0]
                .output_excerpt
                .as_deref()
                .unwrap_or_default()
                .contains("live-page v1"),
            "the guest read the served page: {:?}",
            runs[0].output_excerpt
        );
        let first_digest = runs[0].output_digest.clone();

        run_now(&state, &bot, &check.id)
            .await
            .expect("the second live run completes");
        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(runs.len(), 2);
        assert_eq!(
            runs[0].outcome, "quiet",
            "an unchanged page is quiet: {:?}",
            runs[0].output_excerpt
        );
        assert!(runs[0].wake_id.is_none());
        assert_eq!(runs[0].output_digest, first_digest);

        server.serve("marker", "live-page v2");
        run_now(&state, &bot, &check.id)
            .await
            .expect("the third live run completes");
        let runs = state
            .store
            .list_bot_check_runs(check.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(runs.len(), 3);
        assert_eq!(
            runs[0].outcome, "matched",
            "a changed page matches: {:?}",
            runs[0].output_excerpt
        );
        assert!(
            runs[0]
                .output_excerpt
                .as_deref()
                .unwrap_or_default()
                .contains("live-page v2")
        );
        assert_ne!(runs[0].output_digest, first_digest);
        // The first wake is still open, so the second match coalesces into it
        // instead of opening a second one: the store's one-open-wake rule.
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(
            wakes.len(),
            1,
            "the second match coalesces into the still-open wake"
        );
        assert_eq!(
            runs[0].wake_id.as_deref(),
            Some(wakes[0].id.as_str()),
            "the changed page names the open wake"
        );
    }

    fn memory(
        scope: &str,
        folder_id: Option<&str>,
        title: &str,
        content: &str,
    ) -> eggui_store::NewMemory {
        eggui_store::NewMemory {
            scope: scope.into(),
            folder_id: folder_id.map(str::to_owned),
            kind: "fact".into(),
            title: title.into(),
            content: content.into(),
            retrieval_keys: None,
            confidence: Some(0.9),
            importance: Some(4),
            sensitivity: None,
            pinned: Some(false),
            origin: None,
            entities: Vec::new(),
            source_conversation_id: None,
            source_message_id: None,
            source_run_id: None,
            source_label: None,
            source_excerpt: None,
            evidence_role: None,
        }
    }
}
