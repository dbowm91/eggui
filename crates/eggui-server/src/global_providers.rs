//! H004 global provider administration and account-aware resolution.
use axum::{
    Json,
    extract::{Extension, Path as AxumPath},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_control::provider_access::{
    AccountQuota, GlobalProvider, ProviderAccessRefusal, ProviderGrant,
};
use eggui_integrations::{
    ProviderManager,
    catalog::{ConnectionCatalog, ConnectionInput, ProviderConnection},
};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use tokio::{fs, io::AsyncWriteExt};
use uuid::Uuid;

use crate::{AppState, api_error, auth};

const DEFAULT_KIND: &str = "openai-compatible";
pub(crate) const GLOBAL_PROVIDER_JOURNAL_FILENAME: &str = "global-providers.pending.json";
pub(crate) const GLOBAL_PROVIDER_LOCK_FILENAME: &str = "global-providers.lock";
const GLOBAL_PROVIDER_JOURNAL_VERSION: u32 = 1;
const MAX_GLOBAL_PROVIDER_JOURNAL_BYTES: u64 = 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GlobalProviderWriteJournal {
    version: u32,
    provider: JournalProvider,
    connection: ProviderConnection,
    actor: Option<String>,
    source: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JournalProvider {
    id: String,
    name: String,
    kind: String,
    base_url: String,
    discovery_url: Option<String>,
    enabled: bool,
    created_by: Option<String>,
    created_at_ms: i64,
    updated_at_ms: i64,
}

impl From<&GlobalProvider> for JournalProvider {
    fn from(provider: &GlobalProvider) -> Self {
        Self {
            id: provider.id.clone(),
            name: provider.name.clone(),
            kind: provider.kind.clone(),
            base_url: provider.base_url.clone(),
            discovery_url: provider.discovery_url.clone(),
            enabled: provider.enabled,
            created_by: provider.created_by.clone(),
            created_at_ms: provider.created_at_ms,
            updated_at_ms: provider.updated_at_ms,
        }
    }
}

impl From<&JournalProvider> for GlobalProvider {
    fn from(provider: &JournalProvider) -> Self {
        Self {
            id: provider.id.clone(),
            name: provider.name.clone(),
            kind: provider.kind.clone(),
            base_url: provider.base_url.clone(),
            discovery_url: provider.discovery_url.clone(),
            enabled: provider.enabled,
            created_by: provider.created_by.clone(),
            created_at_ms: provider.created_at_ms,
            updated_at_ms: provider.updated_at_ms,
        }
    }
}

impl GlobalProviderWriteJournal {
    fn new(
        provider: &GlobalProvider,
        connection: ProviderConnection,
        actor: Option<String>,
        source: Option<String>,
    ) -> Self {
        Self {
            version: GLOBAL_PROVIDER_JOURNAL_VERSION,
            provider: JournalProvider::from(provider),
            connection,
            actor,
            source,
        }
    }

    fn validate(&self) -> Result<(), String> {
        let provider = GlobalProvider::from(&self.provider);
        self.connection
            .validate()
            .map_err(|_| "Pending global provider write journal is invalid.".to_owned())?;
        if self.version != GLOBAL_PROVIDER_JOURNAL_VERSION
            || self.connection.id.trim().is_empty()
            || provider.id != self.connection.id
            || provider.name != self.connection.name
            || provider.base_url != self.connection.base_url
            || provider.discovery_url != self.connection.models_url
            || provider.kind.trim().is_empty()
            || provider.kind.len() > 80
        {
            return Err("Pending global provider write journal is invalid.".into());
        }
        Ok(())
    }
}

// H005 supports one daemon per data directory, so this process-wide gate
// serializes the file/metadata pair across all account request states.
static GLOBAL_PROVIDER_MUTATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The cross-process barrier for the global provider pair.
///
/// The in-process mutation mutex cannot guard a private backup, because the
/// backup command runs in its own process. The durable barrier is therefore
/// an advisory file lock in the data directory: the provider write path
/// holds it while the catalog entry and the metadata row are written, and a
/// backup holds it while it snapshots the pair. A snapshot then never
/// catches a half-written provider.
#[derive(Debug)]
pub(crate) struct GlobalProviderFileLock {
    file: File,
}

impl GlobalProviderFileLock {
    pub(crate) fn acquire(path: &Path) -> Result<Self, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|_| "Cannot open the global provider lock file.")?;
        #[cfg(unix)]
        {
            let private = file
                .metadata()
                .map(|metadata| metadata.permissions().mode() & 0o777 == 0o600)
                .unwrap_or(false);
            if !private {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                    .map_err(|_| "Cannot secure the global provider lock file.")?;
            }
        }
        file.try_lock_exclusive().map_err(|_| {
            String::from("Global provider settings are being updated by another process.")
        })?;
        Ok(Self { file })
    }
}

impl Drop for GlobalProviderFileLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// The lock file beside the control database, in the data directory.
pub(crate) fn global_provider_lock_path_in_data_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(GLOBAL_PROVIDER_LOCK_FILENAME)
}

fn global_provider_lock_path(control_path: &Path) -> PathBuf {
    global_provider_lock_path_in_data_dir(control_path.parent().unwrap_or(Path::new(".")))
}

#[derive(Deserialize)]
pub struct GlobalProviderInput {
    name: String,
    #[serde(default = "default_kind")]
    kind: String,
    base_url: String,
    #[serde(default)]
    discovery_url: Option<String>,
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    api_key_env: Option<String>,
    #[serde(default)]
    clear_credentials: bool,
    #[serde(default)]
    clear_discovery_url: bool,
}

fn default_kind() -> String {
    DEFAULT_KIND.into()
}

impl GlobalProviderInput {
    fn into_connection_input(self) -> ConnectionInput {
        ConnectionInput {
            name: self.name,
            base_url: self.base_url,
            models_url: self.discovery_url,
            api_key_env: self.api_key_env,
            api_key: self.api_key,
            clear_credentials: self.clear_credentials,
            clear_models_url: self.clear_discovery_url,
            send_opencode_session: None,
        }
    }
}

#[derive(Deserialize)]
pub struct GrantInput {
    subject_type: String,
    subject_id: String,
}

#[derive(Deserialize)]
pub struct ProviderEnabledInput {
    enabled: bool,
}

#[derive(Deserialize)]
pub struct AccountQuotaInput {
    #[serde(default)]
    global_daily_token_budget: Option<i64>,
    #[serde(default)]
    storage_bytes: Option<i64>,
    #[serde(default)]
    coding_workspaces: Option<i64>,
}

impl From<AccountQuotaInput> for AccountQuota {
    fn from(value: AccountQuotaInput) -> Self {
        Self {
            global_daily_token_budget: value.global_daily_token_budget,
            storage_bytes: value.storage_bytes,
            coding_workspaces: value.coding_workspaces,
        }
    }
}

fn connection_matches_provider(provider: &GlobalProvider, connection: &ProviderConnection) -> bool {
    connection.id == provider.id
        && connection.name == provider.name
        && connection.base_url == provider.base_url
        && connection.models_url == provider.discovery_url
}

pub(crate) fn global_provider_journal_path(control_path: &Path) -> PathBuf {
    control_path
        .parent()
        .unwrap_or(Path::new("."))
        .join(GLOBAL_PROVIDER_JOURNAL_FILENAME)
}

async fn secure_journal_directory(parent: &Path) -> Result<(), String> {
    fs::create_dir_all(parent)
        .await
        .map_err(|_| "Cannot prepare private global provider settings directory.".to_owned())?;
    let metadata = fs::symlink_metadata(parent)
        .await
        .map_err(|_| "Cannot inspect private global provider settings directory.".to_owned())?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("Global provider settings directory is not a private directory.".into());
    }
    #[cfg(unix)]
    fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
        .await
        .map_err(|_| "Cannot secure global provider settings directory.".to_owned())?;
    Ok(())
}

async fn sync_journal_directory(path: &Path) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Invalid global provider journal path.".to_owned())?;
    let directory = fs::File::open(parent)
        .await
        .map_err(|_| "Cannot open global provider journal directory for syncing.".to_owned())?;
    directory
        .sync_all()
        .await
        .map_err(|_| "Cannot sync global provider journal directory.".to_owned())
}

async fn write_global_provider_journal(
    path: &Path,
    journal: &GlobalProviderWriteJournal,
) -> Result<(), String> {
    journal.validate()?;
    let parent = path
        .parent()
        .ok_or_else(|| "Invalid global provider journal path.".to_owned())?;
    secure_journal_directory(parent).await?;
    let contents = serde_json::to_vec(journal)
        .map_err(|_| "Cannot serialize global provider write journal.".to_owned())?;
    if contents.len() as u64 > MAX_GLOBAL_PROVIDER_JOURNAL_BYTES {
        return Err("Global provider write journal exceeds its size limit.".into());
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "Invalid global provider journal path.".to_owned())?;
    let temporary = parent.join(format!(".{name}-{}.tmp", Uuid::new_v4()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options
        .open(&temporary)
        .await
        .map_err(|_| "Cannot create private global provider write journal.".to_owned())?;
    if file.write_all(&contents).await.is_err() {
        let _ = fs::remove_file(&temporary).await;
        return Err("Cannot write global provider write journal.".into());
    }
    if file.sync_all().await.is_err() {
        let _ = fs::remove_file(&temporary).await;
        return Err("Cannot sync global provider write journal.".into());
    }
    drop(file);
    if fs::rename(&temporary, path).await.is_err() {
        let _ = fs::remove_file(&temporary).await;
        return Err("Cannot atomically publish global provider write journal.".into());
    }
    sync_journal_directory(path).await?;
    Ok(())
}

async fn read_global_provider_journal(
    path: &Path,
) -> Result<Option<GlobalProviderWriteJournal>, String> {
    let metadata = match fs::symlink_metadata(path).await {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot inspect pending global provider write journal.".into()),
    };
    let parent = path
        .parent()
        .ok_or_else(|| "Invalid global provider journal path.".to_owned())?;
    secure_journal_directory(parent).await?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("Pending global provider write journal is not a regular file.".into());
    }
    #[cfg(unix)]
    if metadata.permissions().mode() & 0o777 != 0o600 {
        return Err("Pending global provider write journal is not private.".into());
    }
    if metadata.len() > MAX_GLOBAL_PROVIDER_JOURNAL_BYTES {
        return Err("Pending global provider write journal exceeds its size limit.".into());
    }
    let contents = fs::read(path)
        .await
        .map_err(|_| "Cannot read pending global provider write journal.".to_owned())?;
    let journal: GlobalProviderWriteJournal = serde_json::from_slice(&contents)
        .map_err(|_| "Pending global provider write journal is malformed.".to_owned())?;
    journal.validate()?;
    Ok(Some(journal))
}

async fn remove_global_provider_journal(
    path: &Path,
    journal: &GlobalProviderWriteJournal,
) -> Result<(), String> {
    fs::remove_file(path)
        .await
        .map_err(|_| "Cannot remove completed global provider write journal.".to_owned())?;
    if sync_journal_directory(path).await.is_err() {
        let _ = write_global_provider_journal(path, journal).await;
        return Err("Cannot durably remove completed global provider write journal.".into());
    }
    Ok(())
}

async fn apply_global_provider_journal(
    control: &eggui_control::ControlStore,
    manager: &ProviderManager,
    path: &Path,
    journal: &GlobalProviderWriteJournal,
) -> Result<(), String> {
    manager
        .catalog
        .upsert_by_id(journal.connection.clone())
        .await
        .map_err(|_| "Cannot persist the pending global provider catalog entry.".to_owned())?;

    let provider = GlobalProvider::from(&journal.provider);
    let current = control
        .global_provider(&provider.id)
        .await
        .map_err(|_| "Cannot read pending global provider metadata.".to_owned())?;
    if current.as_ref() != Some(&provider) {
        control
            .save_global_provider(
                provider.clone(),
                journal.actor.as_deref(),
                journal.source.as_deref(),
            )
            .await
            .map_err(|_| "Cannot persist pending global provider metadata.".to_owned())?;
        let persisted = control
            .global_provider(&provider.id)
            .await
            .map_err(|_| "Cannot verify pending global provider metadata.".to_owned())?;
        if persisted.as_ref() != Some(&provider) {
            return Err("Pending global provider metadata did not converge.".into());
        }
    }
    remove_global_provider_journal(path, journal).await
}

/// Replays one pending journal against the control store and the catalog.
///
/// Production reaches this through the locked recovery path; the test
/// exercises the primitive directly.
#[cfg(test)]
async fn replay_pending_global_provider_journal(
    control: &eggui_control::ControlStore,
    manager: &ProviderManager,
    path: &Path,
) -> Result<(), String> {
    let Some(journal) = read_global_provider_journal(path).await? else {
        return Ok(());
    };
    apply_global_provider_journal(control, manager, path, &journal).await
}

/// Replays a crash-left global provider write before the server answers a
/// request. The metadata row and the private catalog entry are one pair, so
/// a pending journal converges at startup instead of waiting for the next
/// administrator visit. A journal that cannot be replayed stops the server:
/// a half-written pair is never served.
pub(crate) async fn replay_pending_global_provider_writes(state: &AppState) -> Result<(), String> {
    let _mutation = GLOBAL_PROVIDER_MUTATION.lock().await;
    recover_global_provider_write_locked(state).await
}

async fn recover_global_provider_write_locked(state: &AppState) -> Result<(), String> {
    let path = global_provider_journal_path(state.auth.control.path());
    // The file lock comes first: a journal that another process is still
    // writing must not be read as a malformed pending write.
    let _lock =
        GlobalProviderFileLock::acquire(&global_provider_lock_path(state.auth.control.path()))?;
    let Some(journal) = read_global_provider_journal(&path).await? else {
        return Ok(());
    };
    let manager = state.global_provider_manager().await?;
    apply_global_provider_journal(&state.auth.control, &manager, &path, &journal).await
}

async fn commit_global_provider_write(
    state: &AppState,
    manager: &ProviderManager,
    provider: &GlobalProvider,
    connection: ProviderConnection,
    actor: Option<String>,
    source: Option<String>,
) -> Result<(), String> {
    let path = global_provider_journal_path(state.auth.control.path());
    let _lock =
        GlobalProviderFileLock::acquire(&global_provider_lock_path(state.auth.control.path()))
            .map_err(|error| format!("{error} Retry the provider change."))?;
    let journal = GlobalProviderWriteJournal::new(provider, connection, actor, source);
    write_global_provider_journal(&path, &journal).await?;
    apply_global_provider_journal(&state.auth.control, manager, &path, &journal).await
}

fn provider_view(
    provider: &GlobalProvider,
    authentication_configured: bool,
    grants: &[ProviderGrant],
) -> serde_json::Value {
    serde_json::json!({
        "id": provider.id,
        "name": provider.name,
        "kind": provider.kind,
        "base_url": provider.base_url,
        "discovery_url": provider.discovery_url,
        "enabled": provider.enabled,
        "authentication_configured": authentication_configured,
        "grants": grants.iter().map(|grant| serde_json::json!({
            "id": grant.id,
            "subject_type": grant.subject_type,
            "subject_id": grant.subject_id,
        })).collect::<Vec<_>>(),
    })
}

async fn admin_provider_view(
    state: &AppState,
    provider: &GlobalProvider,
    manager: &ProviderManager,
) -> Result<serde_json::Value, eggui_control::ControlError> {
    let connection = manager.connection(&provider.id).await;
    if connection
        .as_ref()
        .is_some_and(|connection| !connection_matches_provider(provider, connection))
    {
        return Err(eggui_control::ControlError(
            "global provider metadata does not match its private catalog entry".into(),
        ));
    }
    let key_configured = connection
        .as_ref()
        .is_some_and(|connection| connection.api_key.is_some() || connection.api_key_env.is_some());
    let grants = state
        .auth
        .control
        .list_provider_grants(&provider.id)
        .await?;
    Ok(provider_view(provider, key_configured, &grants))
}

pub async fn list_admin_providers(
    state: AppState,
    Extension(_context): Extension<auth::AccountContext>,
) -> Response {
    let _mutation = GLOBAL_PROVIDER_MUTATION.lock().await;
    if recover_global_provider_write_locked(&state).await.is_err() {
        return unavailable();
    }
    let manager = match state.global_provider_manager().await {
        Ok(manager) => manager,
        Err(_) => return unavailable(),
    };
    let providers = match state.auth.control.list_global_providers().await {
        Ok(providers) => providers,
        Err(_) => return unavailable(),
    };
    let mut result = Vec::with_capacity(providers.len());
    for provider in providers {
        match admin_provider_view(&state, &provider, &manager).await {
            Ok(view) => result.push(view),
            Err(_) => return unavailable(),
        }
    }
    Json(serde_json::json!({ "providers": result })).into_response()
}

pub async fn create_admin_provider(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    Json(input): Json<GlobalProviderInput>,
) -> Response {
    let kind = input.kind.trim().to_owned();
    if kind.is_empty() || kind.len() > 80 {
        return bad_request(
            "invalid_provider",
            "Provider type must be between 1 and 80 bytes.",
        );
    }
    let _mutation = GLOBAL_PROVIDER_MUTATION.lock().await;
    if recover_global_provider_write_locked(&state).await.is_err() {
        return unavailable();
    }
    let connection = match ConnectionCatalog::prepare_create(input.into_connection_input()) {
        Ok(connection) => connection,
        Err(_) => return bad_request("invalid_provider", "The provider settings are invalid."),
    };
    let manager = match state.global_provider_manager().await {
        Ok(manager) => manager,
        Err(_) => return unavailable(),
    };
    let now = eggui_control::now_ms();
    let provider = GlobalProvider {
        id: connection.id.clone(),
        name: connection.name.clone(),
        kind,
        base_url: connection.base_url.clone(),
        discovery_url: connection.models_url.clone(),
        enabled: true,
        created_by: Some(context.account_id.clone()),
        created_at_ms: now,
        updated_at_ms: now,
    };
    let source = peer.map(|peer| peer.ip().to_string());
    if commit_global_provider_write(
        &state,
        &manager,
        &provider,
        connection,
        Some(context.account_id.clone()),
        source,
    )
    .await
    .is_err()
    {
        return unavailable();
    }
    match admin_provider_view(&state, &provider, &manager).await {
        Ok(view) => (StatusCode::CREATED, Json(view)).into_response(),
        Err(_) => unavailable(),
    }
}

pub async fn update_admin_provider(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<GlobalProviderInput>,
) -> Response {
    let _mutation = GLOBAL_PROVIDER_MUTATION.lock().await;
    if recover_global_provider_write_locked(&state).await.is_err() {
        return unavailable();
    }
    let Some(previous) = (match state.auth.control.global_provider(&id).await {
        Ok(provider) => provider,
        Err(_) => return unavailable(),
    }) else {
        return not_found();
    };
    let kind = input.kind.trim().to_owned();
    if kind.is_empty() || kind.len() > 80 {
        return bad_request(
            "invalid_provider",
            "Provider type must be between 1 and 80 bytes.",
        );
    }
    let manager = match state.global_provider_manager().await {
        Ok(manager) => manager,
        Err(_) => return unavailable(),
    };
    let connection = match manager
        .catalog
        .prepare_update(&id, input.into_connection_input())
        .await
    {
        Ok(Some(connection)) => connection,
        Ok(None) => return not_found(),
        Err(_) => return bad_request("invalid_provider", "The provider settings are invalid."),
    };
    let now = eggui_control::now_ms();
    let provider = GlobalProvider {
        id: connection.id.clone(),
        name: connection.name.clone(),
        kind,
        base_url: connection.base_url.clone(),
        discovery_url: connection.models_url.clone(),
        enabled: previous.enabled,
        created_by: previous.created_by,
        created_at_ms: previous.created_at_ms,
        updated_at_ms: now,
    };
    let source = peer.map(|peer| peer.ip().to_string());
    if commit_global_provider_write(
        &state,
        &manager,
        &provider,
        connection,
        Some(context.account_id.clone()),
        source,
    )
    .await
    .is_err()
    {
        return unavailable();
    }
    match admin_provider_view(&state, &provider, &manager).await {
        Ok(view) => Json(view).into_response(),
        Err(_) => unavailable(),
    }
}

pub async fn set_admin_provider_enabled(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<ProviderEnabledInput>,
) -> Response {
    let _mutation = GLOBAL_PROVIDER_MUTATION.lock().await;
    if recover_global_provider_write_locked(&state).await.is_err() {
        return unavailable();
    }
    match state
        .auth
        .control
        .set_global_provider_enabled(
            &id,
            input.enabled,
            Some(&context.account_id),
            peer.map(|peer| peer.ip().to_string()).as_deref(),
            eggui_control::now_ms(),
        )
        .await
    {
        Ok(true) => Json(serde_json::json!({"id":id,"enabled":input.enabled})).into_response(),
        Ok(false) => not_found(),
        Err(_) => unavailable(),
    }
}

pub async fn create_admin_grant(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    AxumPath(provider_id): AxumPath<String>,
    Json(input): Json<GrantInput>,
) -> Response {
    match state
        .auth
        .control
        .create_provider_grant(
            &provider_id,
            &input.subject_type,
            &input.subject_id,
            Some(&context.account_id),
            peer.map(|peer| peer.ip().to_string()).as_deref(),
            eggui_control::now_ms(),
        )
        .await
    {
        Ok(grant) => (
            StatusCode::CREATED,
            Json(serde_json::json!({
                "id":grant.id,"provider_id":grant.provider_id,
                "subject_type":grant.subject_type,"subject_id":grant.subject_id,
                "created_at_ms":grant.created_at_ms,
            })),
        )
            .into_response(),
        Err(error) if error.0 == "invalid_grant_subject" => {
            bad_request("invalid_grant_subject", "Choose an account or role grant.")
        }
        Err(error) if error.0 == "grant_subject_not_found" => api_error(
            StatusCode::NOT_FOUND,
            "grant_subject_not_found",
            "The selected account or role was not found.",
        ),
        Err(_) => bad_request(
            "grant_create_failed",
            "The provider grant could not be created.",
        ),
    }
}

pub async fn revoke_admin_grant(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    AxumPath((provider_id, grant_id)): AxumPath<(String, String)>,
) -> Response {
    match state
        .auth
        .control
        .revoke_provider_grant(
            &provider_id,
            &grant_id,
            Some(&context.account_id),
            peer.map(|peer| peer.ip().to_string()).as_deref(),
            eggui_control::now_ms(),
        )
        .await
    {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => not_found(),
        Err(_) => unavailable(),
    }
}

pub async fn get_admin_quota(
    state: AppState,
    Extension(_context): Extension<auth::AccountContext>,
    AxumPath(account_id): AxumPath<String>,
) -> Response {
    match state.auth.control.account_quota(&account_id).await {
        Ok(quota) => Json(serde_json::json!({
            "account_id":account_id,
            "global_daily_token_budget":quota.global_daily_token_budget,
            "storage_bytes":quota.storage_bytes,
            "coding_workspaces":quota.coding_workspaces,
        }))
        .into_response(),
        Err(_) => unavailable(),
    }
}

pub async fn set_admin_quota(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    AxumPath(account_id): AxumPath<String>,
    Json(input): Json<AccountQuotaInput>,
) -> Response {
    let quota = AccountQuota::from(input);
    match state
        .auth
        .control
        .set_account_quota(
            &account_id,
            quota,
            Some(&context.account_id),
            peer.map(|peer| peer.ip().to_string()).as_deref(),
            eggui_control::now_ms(),
        )
        .await
    {
        Ok(()) => Json(serde_json::json!({
            "account_id":account_id,
            "global_daily_token_budget":quota.global_daily_token_budget,
            "storage_bytes":quota.storage_bytes,
            "coding_workspaces":quota.coding_workspaces,
        }))
        .into_response(),
        Err(error) if error.0 == "invalid_quota" => {
            bad_request("invalid_quota", "Quota values must be zero or greater.")
        }
        Err(_) => bad_request(
            "quota_update_failed",
            "The account quota could not be updated.",
        ),
    }
}

/// Resolves only after the control plane has checked active account, enabled
/// provider and direct/role grant. Missing secret metadata fails closed.
async fn resolve_global_connection_locked(
    state: &AppState,
    provider_id: &str,
) -> Result<ProviderConnection, ProviderAccessRefusal> {
    let provider = state
        .auth
        .control
        .resolve_global_provider(&state.account_id, provider_id)
        .await?;
    let manager = state
        .global_provider_manager()
        .await
        .map_err(|_| ProviderAccessRefusal::ProviderDisabled)?;
    let connection = manager
        .connection(provider_id)
        .await
        .ok_or(ProviderAccessRefusal::ProviderDisabled)?;
    if !connection_matches_provider(&provider, &connection) {
        return Err(ProviderAccessRefusal::ProviderDisabled);
    }
    Ok(connection)
}

pub async fn resolve_global_connection(
    state: &AppState,
    provider_id: &str,
) -> Result<ProviderConnection, ProviderAccessRefusal> {
    let _mutation = GLOBAL_PROVIDER_MUTATION.lock().await;
    recover_global_provider_write_locked(state)
        .await
        .map_err(|_| ProviderAccessRefusal::ProviderDisabled)?;
    resolve_global_connection_locked(state, provider_id).await
}

pub async fn has_global_provider(state: &AppState, provider_id: &str) -> bool {
    let _mutation = GLOBAL_PROVIDER_MUTATION.lock().await;
    if recover_global_provider_write_locked(state).await.is_err() {
        return false;
    }
    state
        .auth
        .control
        .global_provider(provider_id)
        .await
        .ok()
        .flatten()
        .is_some()
}

/// Account picker entries include only granted global providers with at least
/// one discoverable model. A global base URL and credential are never exposed.
pub async fn granted_picker_connections(state: &AppState) -> Vec<serde_json::Value> {
    let _mutation = GLOBAL_PROVIDER_MUTATION.lock().await;
    if recover_global_provider_write_locked(state).await.is_err() {
        return Vec::new();
    }
    let (Ok(providers), Ok(manager)) = (
        state.auth.control.list_global_providers().await,
        state.global_provider_manager().await,
    ) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for provider in providers {
        let Ok(connection) = resolve_global_connection_locked(state, &provider.id).await else {
            continue;
        };
        let Ok(models) = manager.models(&provider.id).await else {
            continue;
        };
        if models.is_empty() {
            continue;
        }
        result.push(serde_json::json!({
            "id":provider.id,
            "name":format!("Server · {}",provider.name),
            "base_url":"",
            "models_url":null,
            "authentication_configured": (connection.api_key.is_some() || connection.api_key_env.is_some()),
            "send_opencode_session":false,
            "provider_origin":"global",
        }));
    }
    result
}

pub fn refusal_code(refusal: ProviderAccessRefusal) -> &'static str {
    refusal.code()
}

fn unavailable() -> Response {
    api_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "provider_access_unavailable",
        "Provider access settings are temporarily unavailable.",
    )
}

fn bad_request(code: &'static str, message: &'static str) -> Response {
    api_error(StatusCode::BAD_REQUEST, code, message)
}

fn not_found() -> Response {
    api_error(
        StatusCode::NOT_FOUND,
        "global_provider_not_found",
        "The global provider or grant was not found.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use eggui_control::ControlStore;

    fn test_journal() -> GlobalProviderWriteJournal {
        let connection = ConnectionCatalog::prepare_create(ConnectionInput {
            name: "Journal provider".into(),
            base_url: "https://example.test/v1".into(),
            models_url: Some("https://example.test/models".into()),
            api_key_env: None,
            api_key: Some("sk-journal-secret".into()),
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: Some(false),
        })
        .unwrap();
        let provider = GlobalProvider {
            id: connection.id.clone(),
            name: connection.name.clone(),
            kind: DEFAULT_KIND.into(),
            base_url: connection.base_url.clone(),
            discovery_url: connection.models_url.clone(),
            enabled: true,
            created_by: None,
            created_at_ms: 10,
            updated_at_ms: 10,
        };
        GlobalProviderWriteJournal::new(&provider, connection, None, Some("127.0.0.1".into()))
    }

    async fn test_stores() -> (tempfile::TempDir, ControlStore, ProviderManager) {
        let directory = tempfile::tempdir().unwrap();
        let control = ControlStore::open(directory.path().join("control.sqlite3"))
            .await
            .unwrap();
        let manager = ProviderManager::open(directory.path().join("global-providers.toml"))
            .await
            .unwrap();
        (directory, control, manager)
    }

    async fn create_audits(control: &ControlStore) -> Vec<eggui_control::AuditEntry> {
        control
            .list_audit(Some("provider.global.create".into()), None, None, 100)
            .await
            .unwrap()
    }

    async fn update_audits(control: &ControlStore) -> Vec<eggui_control::AuditEntry> {
        control
            .list_audit(Some("provider.global.update".into()), None, None, 100)
            .await
            .unwrap()
    }

    #[test]
    fn provider_admin_wire_view_never_contains_key_material() {
        let provider = GlobalProvider {
            id: "provider-id".into(),
            name: "Shared".into(),
            kind: DEFAULT_KIND.into(),
            base_url: "https://example.invalid/v1".into(),
            discovery_url: None,
            enabled: true,
            created_by: None,
            created_at_ms: 1,
            updated_at_ms: 1,
        };
        let encoded = provider_view(&provider, true, &[]).to_string();
        assert!(!encoded.contains("api_key"));
        assert!(!encoded.contains("SENSITIVE_PROVIDER_KEY"));
    }

    #[tokio::test]
    async fn create_journal_replays_from_persisted_intent_with_stable_id() {
        let (_directory, control, manager) = test_stores().await;
        let journal = test_journal();
        let stable_id = journal.connection.id.clone();
        let path = global_provider_journal_path(control.path());
        write_global_provider_journal(&path, &journal)
            .await
            .unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let debug = format!("{:?}", journal.connection);
        assert!(!debug.contains("sk-journal-secret"));
        assert!(debug.contains("[REDACTED]"));
        assert!(control.global_provider(&stable_id).await.unwrap().is_none());
        assert!(manager.connection(&stable_id).await.is_none());

        replay_pending_global_provider_journal(&control, &manager, &path)
            .await
            .unwrap();
        let provider = GlobalProvider::from(&journal.provider);
        assert_eq!(
            control.global_provider(&stable_id).await.unwrap(),
            Some(provider)
        );
        assert_eq!(
            manager.connection(&stable_id).await,
            Some(journal.connection.clone())
        );
        assert!(!path.exists());
        let audits = create_audits(&control).await;
        assert_eq!(audits.len(), 1);
        assert_eq!(audits[0].source_addr.as_deref(), Some("127.0.0.1"));

        replay_pending_global_provider_journal(&control, &manager, &path)
            .await
            .unwrap();
        assert_eq!(create_audits(&control).await.len(), 1);
    }

    #[tokio::test]
    async fn catalog_only_crash_replay_converges_the_control_side_once() {
        let (_directory, control, manager) = test_stores().await;
        let journal = test_journal();
        let stable_id = journal.connection.id.clone();
        let path = global_provider_journal_path(control.path());
        write_global_provider_journal(&path, &journal)
            .await
            .unwrap();
        manager
            .catalog
            .upsert_by_id(journal.connection.clone())
            .await
            .unwrap();
        assert!(control.global_provider(&stable_id).await.unwrap().is_none());

        replay_pending_global_provider_journal(&control, &manager, &path)
            .await
            .unwrap();

        assert_eq!(
            manager.connection(&stable_id).await,
            Some(journal.connection)
        );
        assert_eq!(create_audits(&control).await.len(), 1);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn pending_journal_skips_duplicate_audit_after_control_side_commit() {
        let (_directory, control, manager) = test_stores().await;
        let journal = test_journal();
        let stable_id = journal.connection.id.clone();
        let path = global_provider_journal_path(control.path());
        write_global_provider_journal(&path, &journal)
            .await
            .unwrap();
        manager
            .catalog
            .upsert_by_id(journal.connection.clone())
            .await
            .unwrap();
        control
            .save_global_provider(
                GlobalProvider::from(&journal.provider),
                journal.actor.as_deref(),
                journal.source.as_deref(),
            )
            .await
            .unwrap();
        assert_eq!(create_audits(&control).await.len(), 1);

        replay_pending_global_provider_journal(&control, &manager, &path)
            .await
            .unwrap();

        assert_eq!(create_audits(&control).await.len(), 1);
        assert_eq!(
            control.global_provider(&stable_id).await.unwrap(),
            Some(GlobalProvider::from(&journal.provider))
        );
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn update_journal_replays_catalog_first_and_audits_once() {
        let (_directory, control, manager) = test_stores().await;
        let journal = test_journal();
        let stable_id = journal.connection.id.clone();
        let mut old_provider = GlobalProvider::from(&journal.provider);
        old_provider.name = "Old provider".into();
        old_provider.base_url = "https://old.example.test/v1".into();
        old_provider.discovery_url = None;
        old_provider.updated_at_ms = 9;
        let mut old_connection = journal.connection.clone();
        old_connection.name = old_provider.name.clone();
        old_connection.base_url = old_provider.base_url.clone();
        old_connection.models_url = None;
        manager.catalog.upsert_by_id(old_connection).await.unwrap();
        control
            .save_global_provider(old_provider.clone(), None, None)
            .await
            .unwrap();
        let path = global_provider_journal_path(control.path());
        write_global_provider_journal(&path, &journal)
            .await
            .unwrap();
        manager
            .catalog
            .upsert_by_id(journal.connection.clone())
            .await
            .unwrap();

        replay_pending_global_provider_journal(&control, &manager, &path)
            .await
            .unwrap();
        assert_eq!(
            control.global_provider(&stable_id).await.unwrap(),
            Some(GlobalProvider::from(&journal.provider))
        );
        assert_eq!(
            manager.connection(&stable_id).await,
            Some(journal.connection)
        );
        assert_eq!(update_audits(&control).await.len(), 1);
        assert_eq!(create_audits(&control).await.len(), 1);
    }

    #[tokio::test]
    async fn the_startup_replay_converges_a_crash_left_provider_pair() {
        let directory = tempfile::tempdir().unwrap();
        let providers = ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .unwrap();
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let state = crate::AppState::new("127.0.0.1:1", providers, store);
        let journal = test_journal();
        let stable_id = journal.connection.id.clone();
        let path = global_provider_journal_path(state.auth.control.path());
        write_global_provider_journal(&path, &journal)
            .await
            .unwrap();
        assert!(
            state
                .auth
                .control
                .global_provider(&stable_id)
                .await
                .unwrap()
                .is_none()
        );

        crate::global_providers::replay_pending_global_provider_writes(&state)
            .await
            .unwrap();

        assert_eq!(
            state
                .auth
                .control
                .global_provider(&stable_id)
                .await
                .unwrap(),
            Some(GlobalProvider::from(&journal.provider))
        );
        let manager = state.global_provider_manager().await.unwrap();
        assert_eq!(
            manager.connection(&stable_id).await,
            Some(journal.connection.clone())
        );
        assert!(!path.exists());
    }

    #[test]
    fn the_file_lock_excludes_a_second_holder_until_it_is_released() {
        let directory = tempfile::tempdir().unwrap();
        let path = global_provider_lock_path_in_data_dir(directory.path());
        let first = GlobalProviderFileLock::acquire(&path).unwrap();
        let busy = GlobalProviderFileLock::acquire(&path).unwrap_err();
        assert!(
            busy.contains("being updated by another process"),
            "the second holder must be refused: {busy}"
        );
        drop(first);
        assert!(
            GlobalProviderFileLock::acquire(&path).is_ok(),
            "the lock is released when its holder is dropped"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[tokio::test]
    async fn malformed_journal_fails_closed_without_leaking_its_contents() {
        let (_directory, control, manager) = test_stores().await;
        let path = global_provider_journal_path(control.path());
        fs::write(&path, b"{ malformed: sk-malformed-journal-secret")
            .await
            .unwrap();
        #[cfg(unix)]
        fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            .await
            .unwrap();

        let error = replay_pending_global_provider_journal(&control, &manager, &path)
            .await
            .unwrap_err();
        assert!(!error.contains("sk-malformed-journal-secret"));
        assert!(path.exists());
        assert!(manager.catalog.list().await.is_empty());
        assert!(control.list_global_providers().await.unwrap().is_empty());
    }
}
