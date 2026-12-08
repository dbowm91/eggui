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
    catalog::{ConnectionInput, ProviderConnection},
};
use serde::Deserialize;

use crate::{AppState, api_error, auth};

const DEFAULT_KIND: &str = "openai-compatible";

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
    let key_configured = manager
        .connection(&provider.id)
        .await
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
    let connection_input = input.into_connection_input();
    let manager = match state.global_provider_manager().await {
        Ok(manager) => manager,
        Err(_) => return unavailable(),
    };
    let summary = match manager.create(connection_input).await {
        Ok(summary) => summary,
        Err(_) => return bad_request("invalid_provider", "The provider settings are invalid."),
    };
    let now = eggui_control::now_ms();
    let provider = GlobalProvider {
        id: summary.id.clone(),
        name: summary.name,
        kind,
        base_url: summary.base_url,
        discovery_url: summary.models_url,
        enabled: true,
        created_by: Some(context.account_id.clone()),
        created_at_ms: now,
        updated_at_ms: now,
    };
    if state
        .auth
        .control
        .save_global_provider(
            provider.clone(),
            Some(&context.account_id),
            peer.map(|peer| peer.ip().to_string()).as_deref(),
        )
        .await
        .is_err()
    {
        let _ = manager.delete(&provider.id).await;
        return bad_request("provider_save_failed", "The provider could not be saved.");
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
    let updated = match manager.update(&id, input.into_connection_input()).await {
        Ok(Some(summary)) => summary,
        Ok(None) => return not_found(),
        Err(_) => return bad_request("invalid_provider", "The provider settings are invalid."),
    };
    let now = eggui_control::now_ms();
    let provider = GlobalProvider {
        id: id.clone(),
        name: updated.name,
        kind,
        base_url: updated.base_url,
        discovery_url: updated.models_url,
        enabled: previous.enabled,
        created_by: previous.created_by,
        created_at_ms: previous.created_at_ms,
        updated_at_ms: now,
    };
    if state
        .auth
        .control
        .save_global_provider(
            provider.clone(),
            Some(&context.account_id),
            peer.map(|peer| peer.ip().to_string()).as_deref(),
        )
        .await
        .is_err()
    {
        return bad_request("provider_save_failed", "The provider could not be saved.");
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
pub async fn resolve_global_connection(
    state: &AppState,
    provider_id: &str,
) -> Result<ProviderConnection, ProviderAccessRefusal> {
    let permissions = state
        .auth
        .control
        .permissions_for_account(&state.account_id)
        .await
        .map_err(|_| ProviderAccessRefusal::ProviderNotAllowed)?;
    if !permissions
        .iter()
        .any(|permission| permission == "providers.global.use")
    {
        return Err(ProviderAccessRefusal::ProviderNotAllowed);
    }
    state
        .auth
        .control
        .resolve_global_provider(&state.account_id, provider_id)
        .await?;
    let manager = state
        .global_provider_manager()
        .await
        .map_err(|_| ProviderAccessRefusal::ProviderDisabled)?;
    manager
        .connection(provider_id)
        .await
        .ok_or(ProviderAccessRefusal::ProviderDisabled)
}

pub async fn has_global_provider(state: &AppState, provider_id: &str) -> bool {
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
    let (Ok(providers), Ok(manager)) = (
        state.auth.control.list_global_providers().await,
        state.global_provider_manager().await,
    ) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for provider in providers {
        let Ok(connection) = resolve_global_connection(state, &provider.id).await else {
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
}
