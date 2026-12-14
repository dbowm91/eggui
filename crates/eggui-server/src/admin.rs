//! H003 administration API. Responses are restricted to control-plane metadata.
use std::collections::HashMap;

use axum::{
    Json,
    extract::{Extension, Path as AxumPath, Query},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_control::{Account, Role};
use eggui_core::client_api_dtos as client_dto;
use serde::Deserialize;
use uuid::Uuid;

use crate::{AppState, api_error, auth, rate_limit};

const ACCOUNT_STATES: &[&str] = &["active", "disabled"];

#[derive(Debug, Deserialize)]
pub struct AdminAccountListQuery {
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

const ACCOUNT_PAGE_DEFAULT: usize = 100;
const ACCOUNT_PAGE_MAX: usize = 500;

pub async fn list_accounts(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    Query(query): Query<AdminAccountListQuery>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "accounts.read") {
        return r;
    }
    let limit = query.limit.unwrap_or(ACCOUNT_PAGE_DEFAULT);
    if !(1..=ACCOUNT_PAGE_MAX).contains(&limit) {
        return bad_request(
            "invalid_limit",
            &format!("The account page limit must be between 1 and {ACCOUNT_PAGE_MAX}."),
        );
    }
    let page = match state
        .auth
        .control
        .list_accounts_page(limit, query.cursor.as_deref())
        .await
    {
        Ok(page) => page,
        Err(error) if error.0 == "invalid_cursor" => {
            return bad_request("invalid_cursor", "The account page cursor is invalid.");
        }
        Err(error) => return control_failure(&error),
    };
    let (runtime_limit, runtime_count, open) = match state.auth.accounts.as_ref() {
        Some(registry) => (
            registry.limit(),
            registry.open_count(),
            registry
                .open_accounts()
                .into_iter()
                .collect::<std::collections::HashSet<_>>(),
        ),
        None => (0, 0, std::collections::HashSet::new()),
    };
    let accounts = page
        .items
        .iter()
        .map(|account| account_dto(account, open.contains(&account.id)))
        .collect();
    (
        StatusCode::OK,
        Json(client_dto::AdminAccountList {
            accounts,
            open_runtime_limit: runtime_limit,
            open_runtime_count: runtime_count,
            next_cursor: page.next_cursor,
        }),
    )
        .into_response()
}

pub async fn create_account(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    Json(payload): Json<client_dto::CreateAccountRequest>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "accounts.write") {
        return r;
    }
    let username = payload.username.trim().to_owned();
    if !valid_username(&username) {
        return bad_request(
            "invalid_username",
            "The username must be 3 to 32 letters, digits, dots, dashes or underscores.",
        );
    }
    let role = payload.role.clone().unwrap_or_else(|| "user".into());
    let roles = match state.auth.control.list_roles().await {
        Ok(v) => v,
        Err(e) => return control_failure(&e),
    };
    if !roles.iter().any(|r| r.name == role) {
        return bad_request("invalid_role", "The selected role does not exist.");
    }
    if let Err(reason) = auth::validate_new_password(&payload.password) {
        return bad_request("weak_password", &reason);
    }
    match state.auth.control.account_by_username(&username).await {
        Ok(Some(_)) => return bad_request("username_taken", "That username is already taken."),
        Ok(None) => {}
        Err(e) => return control_failure(&e),
    }
    let hash = match crate::password_hash::hash_password(&payload.password).await {
        Ok(v) => v,
        Err(_) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "account_create_failed",
                "The account could not be created.",
            );
        }
    };
    let now = eggui_control::now_ms();
    let account = Account {
        id: Uuid::new_v4().to_string(),
        username: username.clone(),
        display_name: payload
            .display_name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(username),
        password_hash: hash,
        role_id: String::new(),
        role,
        state: "active".into(),
        data_root: String::new(),
        disabled_at_ms: None,
        must_change_password: true,
        created_at_ms: now,
        updated_at_ms: now,
        last_login_at_ms: None,
    };
    if let Err(e) = state
        .auth
        .control
        .insert_account_audited(
            &account,
            Some(&context.account_id),
            peer.map(|p| p.ip().to_string()).as_deref(),
        )
        .await
    {
        return control_failure(&e);
    }
    if let Some(registry) = state.auth.accounts.as_ref()
        && let Ok(paths) = registry.paths(&account.id)
        && let Err(e) = paths.ensure()
    {
        tracing::error!(error=%e,"account directory could not be created");
    }
    (
        StatusCode::CREATED,
        Json(client_dto::AdminAccountResponse {
            account: account_dto(&account, state.account_runtime_open(&account.id)),
        }),
    )
        .into_response()
}

pub async fn update_account(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    AxumPath(account_id): AxumPath<String>,
    Json(payload): Json<client_dto::UpdateAccountRequest>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "accounts.write") {
        return r;
    }
    let control = &state.auth.control;
    let existing = match control.account_by_id(&account_id).await {
        Ok(Some(a)) => a,
        Ok(None) => return not_found("account_not_found", "That account does not exist."),
        Err(e) => return control_failure(&e),
    };
    if let Some(ref role) = payload.role {
        let roles = match control.list_roles().await {
            Ok(v) => v,
            Err(e) => return control_failure(&e),
        };
        if !roles.iter().any(|r| r.name == *role) {
            return bad_request("invalid_role", "The selected role does not exist.");
        }
    }
    if let Some(ref requested) = payload.state
        && !ACCOUNT_STATES.contains(&requested.as_str())
    {
        return bad_request("invalid_state", "The state must be active or disabled.");
    }
    if let Some(ref password) = payload.password
        && let Err(reason) = auth::validate_new_password(password)
    {
        return bad_request("weak_password", &reason);
    }
    let now = eggui_control::now_ms();
    let source = peer.map(|p| p.ip().to_string());
    if payload.role.is_some() || payload.state.is_some() {
        let outcome = control
            .update_account_audited(
                &account_id,
                payload.role.as_deref(),
                payload.state.as_deref(),
                Some(&context.account_id),
                source.as_deref(),
                now,
            )
            .await;
        if let Err(e) = outcome {
            return control_failure(&e);
        }
        state.auth.authorization.invalidate_account(&account_id);
    }
    if let Some(password) = payload.password.as_deref() {
        let hash = match crate::password_hash::hash_password(password).await {
            Ok(v) => v,
            Err(_) => {
                return api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "account_update_failed",
                    "The account could not be updated.",
                );
            }
        };
        if let Err(e) = control
            .reset_password_audited(
                &account_id,
                &hash,
                Some(&context.account_id),
                source.as_deref(),
                now,
            )
            .await
        {
            return control_failure(&e);
        }
        state.auth.authorization.invalidate_account(&account_id);
    }
    if payload.state.as_deref() == Some("disabled") {
        if let Err(e) = control
            .revoke_account_sessions_audited(
                &account_id,
                Some(&context.account_id),
                source.as_deref(),
                now,
            )
            .await
        {
            return control_failure(&e);
        }
        if let Some(registry) = state.auth.accounts.as_ref()
            && let Err(e) = registry.close(&account_id).await
        {
            tracing::warn!(account_id=%account_id,error=%e,"disabled account runtime could not be closed");
        }
    }
    let account = match control.account_by_id(&account_id).await {
        Ok(Some(a)) => a,
        Ok(None) => return not_found("account_not_found", "That account does not exist."),
        Err(e) => return control_failure(&e),
    };
    let _ = existing;
    Json(client_dto::AdminAccountResponse {
        account: account_dto(&account, state.account_runtime_open(&account.id)),
    })
    .into_response()
}

pub async fn list_roles(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "roles.read") {
        return r;
    }
    match state.auth.control.list_roles().await {
        Ok(roles) => (
            StatusCode::OK,
            Json(client_dto::AdminRoleList {
                roles: roles.iter().map(role_dto).collect(),
            }),
        )
            .into_response(),
        Err(e) => control_failure(&e),
    }
}
pub async fn create_role(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    Json(payload): Json<client_dto::CreateRoleRequest>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "roles.write") {
        return r;
    }
    if let Some(e) = validate_permission_names(&payload.permissions) {
        return e;
    }
    let roles = match state.auth.control.list_roles().await {
        Ok(v) => v,
        Err(e) => return control_failure(&e),
    };
    if roles.iter().any(|r| r.name == payload.name) {
        return bad_request("role_name_taken", "A role with that name already exists.");
    }
    let now = eggui_control::now_ms();
    let role = Role {
        id: Uuid::new_v4().to_string(),
        name: payload.name,
        permissions: payload.permissions,
        builtin: false,
        created_at_ms: now,
        updated_at_ms: now,
        member_count: 0,
    };
    if let Err(e) = state
        .auth
        .control
        .create_role(
            role.clone(),
            Some(&context.account_id),
            peer.map(|p| p.ip().to_string()).as_deref(),
        )
        .await
    {
        return control_failure(&e);
    }
    state.auth.authorization.invalidate_all();
    (
        StatusCode::CREATED,
        Json(client_dto::AdminRoleResponse {
            role: role_dto(&role),
        }),
    )
        .into_response()
}
pub async fn update_role(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<client_dto::UpdateRoleRequest>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "roles.write") {
        return r;
    }
    if let Some(e) = validate_permission_names(&payload.permissions) {
        return e;
    }
    let now = eggui_control::now_ms();
    match state
        .auth
        .control
        .update_role(
            &id,
            &payload.name,
            payload.permissions,
            payload.updated_at_ms,
            now,
            Some(&context.account_id),
            peer.map(|p| p.ip().to_string()).as_deref(),
        )
        .await
    {
        Ok(()) => {
            state.auth.authorization.invalidate_all();
            match state.auth.control.list_roles().await {
                Ok(roles) => match roles.iter().find(|r| r.id == id) {
                    Some(role) => Json(client_dto::AdminRoleResponse {
                        role: role_dto(role),
                    })
                    .into_response(),
                    None => not_found("role_not_found", "That role does not exist."),
                },
                Err(e) => control_failure(&e),
            }
        }
        Err(e) => control_failure(&e),
    }
}
pub async fn delete_role(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "roles.write") {
        return r;
    }
    match state
        .auth
        .control
        .delete_role(
            &id,
            Some(&context.account_id),
            peer.map(|p| p.ip().to_string()).as_deref(),
            eggui_control::now_ms(),
        )
        .await
    {
        Ok(()) => {
            state.auth.authorization.invalidate_all();
            (
                StatusCode::OK,
                Json(client_dto::AdminRevokeResponse {
                    revoked: true,
                    revoked_count: 0,
                }),
            )
                .into_response()
        }
        Err(e) => control_failure(&e),
    }
}

pub async fn list_sessions(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "sessions.read") {
        return r;
    }
    let sessions = match state.auth.control.list_live_sessions().await {
        Ok(v) => v,
        Err(e) => return control_failure(&e),
    };
    let accounts = match state.auth.control.list_accounts().await {
        Ok(v) => v,
        Err(e) => return control_failure(&e),
    };
    let names: HashMap<String, String> = accounts.into_iter().map(|a| (a.id, a.username)).collect();
    let sessions = sessions
        .into_iter()
        .filter_map(|s| {
            Some(client_dto::AdminSession {
                id: s.id.clone(),
                account_id: s.account_id.clone(),
                username: names.get(&s.account_id)?.clone(),
                current: s.id == context.session_id,
                created_at_ms: s.created_at_ms,
                last_seen_at_ms: s.last_seen_at_ms,
                expires_at_ms: s.expires_at_ms,
                user_agent: s.user_agent,
                source_addr: s.source_addr,
            })
        })
        .collect();
    (
        StatusCode::OK,
        Json(client_dto::AdminSessionList { sessions }),
    )
        .into_response()
}
pub async fn revoke_session(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "sessions.revoke") {
        return r;
    }
    match state
        .auth
        .control
        .revoke_session_audited(
            &id,
            Some(&context.account_id),
            peer.map(|p| p.ip().to_string()).as_deref(),
            eggui_control::now_ms(),
        )
        .await
    {
        Ok(revoked) => (
            StatusCode::OK,
            Json(client_dto::AdminRevokeResponse {
                revoked,
                revoked_count: usize::from(revoked),
            }),
        )
            .into_response(),
        Err(e) => control_failure(&e),
    }
}
pub async fn revoke_account_sessions(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "sessions.revoke") {
        return r;
    }
    match state
        .auth
        .control
        .revoke_account_sessions_audited(
            &id,
            Some(&context.account_id),
            peer.map(|p| p.ip().to_string()).as_deref(),
            eggui_control::now_ms(),
        )
        .await
    {
        Ok(n) => (
            StatusCode::OK,
            Json(client_dto::AdminRevokeResponse {
                revoked: n > 0,
                revoked_count: n as usize,
            }),
        )
            .into_response(),
        Err(e) => control_failure(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct AuditQuery {
    pub action: Option<String>,
    pub actor: Option<String>,
    pub since: Option<i64>,
    pub limit: Option<usize>,
}
pub async fn list_audit(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    Query(q): Query<AuditQuery>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "audit.read") {
        return r;
    }
    match state
        .auth
        .control
        .list_audit(
            q.action,
            q.actor,
            q.since,
            q.limit.unwrap_or(100).clamp(1, 500),
        )
        .await
    {
        Ok(rows) => {
            let rows = rows
                .into_iter()
                .map(|e| client_dto::AdminAuditRow {
                    id: e.id,
                    actor_account_id: e.actor_account_id,
                    action: e.action,
                    target: e.target,
                    result: e.result,
                    detail_json: e.detail_json,
                    source_addr: e.source_addr,
                    created_at_ms: e.created_at_ms,
                })
                .collect();
            (StatusCode::OK, Json(client_dto::AdminAuditList { rows })).into_response()
        }
        Err(e) => control_failure(&e),
    }
}

pub async fn get_server(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "server.read") {
        return r;
    }
    let public_url = match state.auth.control.server_setting("public_url").await {
        Ok(v) => v,
        Err(e) => return control_failure(&e),
    };
    let registration_policy = match state
        .auth
        .control
        .server_setting("registration_policy")
        .await
    {
        Ok(v) => v.unwrap_or_else(|| "closed".into()),
        Err(e) => return control_failure(&e),
    };
    let limits = state.auth.rate_limiter.limits();
    (
        StatusCode::OK,
        Json(client_dto::AdminServerSettings {
            public_url,
            registration_policy,
            control_schema_version: eggui_control::CONTROL_SCHEMA_VERSION,
            account_requests_per_minute: limits.account_requests_per_minute,
            account_burst: limits.account_burst,
            address_requests_per_minute: limits.address_requests_per_minute,
            address_burst: limits.address_burst,
            max_sse_streams_per_account: limits.max_sse_streams_per_account,
        }),
    )
        .into_response()
}
pub async fn patch_server(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    auth::PeerAddr(peer): auth::PeerAddr,
    Json(q): Json<client_dto::UpdateAdminServerSettingsRequest>,
) -> Response {
    if let Some(r) = refuse_permission(&context, "server.manage") {
        return r;
    }
    if q.public_url.is_none()
        && q.registration_policy.is_none()
        && q.account_requests_per_minute.is_none()
        && q.account_burst.is_none()
        && q.address_requests_per_minute.is_none()
        && q.address_burst.is_none()
        && q.max_sse_streams_per_account.is_none()
    {
        return bad_request("empty_update", "At least one server setting is required.");
    }
    if q.public_url.as_ref().is_some_and(|v| {
        v.len() > 2048 || (!v.is_empty() && !v.starts_with("https://") && !v.starts_with("http://"))
    }) {
        return bad_request(
            "invalid_public_url",
            "The public URL must be an HTTP(S) URL under 2048 bytes.",
        );
    }
    if q.registration_policy
        .as_deref()
        .is_some_and(|v| !matches!(v, "closed" | "invite_only" | "open"))
    {
        return bad_request(
            "invalid_registration_policy",
            "Registration policy must be closed, invite_only or open.",
        );
    }
    let current_limits = state.auth.rate_limiter.limits();
    let new_limits = rate_limit::Limits {
        account_requests_per_minute: q
            .account_requests_per_minute
            .unwrap_or(current_limits.account_requests_per_minute),
        account_burst: q.account_burst.unwrap_or(current_limits.account_burst),
        address_requests_per_minute: q
            .address_requests_per_minute
            .unwrap_or(current_limits.address_requests_per_minute),
        address_burst: q.address_burst.unwrap_or(current_limits.address_burst),
        max_sse_streams_per_account: q
            .max_sse_streams_per_account
            .unwrap_or(current_limits.max_sse_streams_per_account),
    };
    if rate_limit::validate_limits(new_limits).is_err() {
        return bad_request(
            "invalid_rate_limit",
            "Request budgets must be 1–60000 per minute, bursts 1–10000, and SSE streams 1–128.",
        );
    }
    let source = peer.map(|p| p.ip().to_string());
    let now = eggui_control::now_ms();
    for (key, value) in [
        ("public_url", q.public_url),
        ("registration_policy", q.registration_policy),
        (
            "account_requests_per_minute",
            q.account_requests_per_minute.map(|v| v.to_string()),
        ),
        ("account_burst", q.account_burst.map(|v| v.to_string())),
        (
            "address_requests_per_minute",
            q.address_requests_per_minute.map(|v| v.to_string()),
        ),
        ("address_burst", q.address_burst.map(|v| v.to_string())),
        (
            "max_sse_streams_per_account",
            q.max_sse_streams_per_account.map(|v| v.to_string()),
        ),
    ] {
        if let Some(value) = value {
            let outcome = state
                .auth
                .control
                .set_server_setting_audited(
                    key,
                    &value,
                    Some(&context.account_id),
                    source.as_deref(),
                    now,
                )
                .await;
            if let Err(e) = outcome {
                return control_failure(&e);
            }
        }
    }
    state.auth.rate_limiter.set_limits(new_limits);
    (
        StatusCode::OK,
        Json(client_dto::AdminRevokeResponse {
            revoked: true,
            revoked_count: 0,
        }),
    )
        .into_response()
}

fn validate_permission_names(values: &[String]) -> Option<Response> {
    for value in values {
        if value.parse::<crate::permissions::Permission>().is_err() {
            return Some(bad_request(
                "unknown_permission",
                "The role contains an unknown permission.",
            ));
        }
    }
    None
}
fn role_dto(role: &Role) -> client_dto::AdminRole {
    client_dto::AdminRole {
        id: role.id.clone(),
        name: role.name.clone(),
        builtin: role.builtin,
        permissions: role.permissions.clone(),
        member_count: role.member_count,
        created_at_ms: role.created_at_ms,
        updated_at_ms: role.updated_at_ms,
    }
}
fn account_dto(a: &Account, open_runtime: bool) -> client_dto::AdminAccount {
    client_dto::AdminAccount {
        id: a.id.clone(),
        username: a.username.clone(),
        display_name: a.display_name.clone(),
        role: a.role.clone(),
        state: a.state.clone(),
        must_change_password: a.must_change_password,
        created_at_ms: a.created_at_ms,
        last_login_at_ms: a.last_login_at_ms,
        disabled_at_ms: a.disabled_at_ms,
        open_runtime,
    }
}
pub(crate) fn refuse_permission(
    context: &auth::AccountContext,
    permission: &str,
) -> Option<Response> {
    if context.has_permission(permission) {
        None
    } else {
        Some(api_error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "This action is not permitted for the current role.",
        ))
    }
}
fn valid_username(username: &str) -> bool {
    let n = username.chars().count();
    (3..=32).contains(&n)
        && username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}
pub(crate) fn bad_request(code: &str, message: &str) -> Response {
    api_error(StatusCode::BAD_REQUEST, code, message)
}
pub(crate) fn not_found(code: &str, message: &str) -> Response {
    api_error(StatusCode::NOT_FOUND, code, message)
}
pub(crate) fn control_failure(error: &eggui_control::ControlError) -> Response {
    let (status, code, message) = match error.0.as_str() {
        "unknown_permission" => (
            StatusCode::BAD_REQUEST,
            "unknown_permission",
            "The role contains an unknown permission.",
        ),
        "invalid_role_name" => (
            StatusCode::BAD_REQUEST,
            "invalid_role_name",
            "The role name is invalid.",
        ),
        "conflict" => (
            StatusCode::CONFLICT,
            "conflict",
            "The role changed since it was loaded; reload and retry.",
        ),
        "last_admin" => (
            StatusCode::CONFLICT,
            "last_enabled_admin",
            "The last enabled administrator cannot be changed.",
        ),
        "role_has_members" => (
            StatusCode::CONFLICT,
            "role_has_members",
            "A role with members cannot be deleted.",
        ),
        "builtin_role_immutable" => (
            StatusCode::CONFLICT,
            "builtin_role_immutable",
            "Builtin roles cannot be changed or deleted.",
        ),
        "role_not_found" => (
            StatusCode::NOT_FOUND,
            "role_not_found",
            "That role does not exist.",
        ),
        "account_not_found" => (
            StatusCode::NOT_FOUND,
            "account_not_found",
            "That account does not exist.",
        ),
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "control_plane_error",
            "The control plane could not answer.",
        ),
    };
    if status.is_server_error() {
        tracing::error!(error=%error,"control plane operation failed");
    }
    api_error(status, code, message)
}

/// H006: the process-local metric scrape in Prometheus text format.
///
/// Every family has a closed label set, so this reads atomics only: it opens
/// no database, reads no account content and names no tenant. A viewer needs
/// the operator permission that already guards the Server tab.
pub async fn get_metrics(Extension(context): Extension<auth::AccountContext>) -> Response {
    if let Some(r) = refuse_permission(&context, "server.read") {
        return r;
    }
    let body = eggui_core::metrics::global().render();
    (
        StatusCode::OK,
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context_with(permissions: &[&str]) -> auth::AccountContext {
        auth::AccountContext {
            account_id: "account-1".into(),
            username: "alice".into(),
            display_name: "Alice".into(),
            role: "user".into(),
            must_change_password: false,
            session_id: "session-1".into(),
            session_expires_at_ms: i64::MAX,
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            runtime: None,
        }
    }

    #[tokio::test]
    async fn metrics_scrape_needs_the_operator_permission() {
        // A content-only account holds no operator permission, so the scrape
        // is refused before any metric is read.
        let refused = get_metrics(Extension(context_with(&["chat.use"]))).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        let allowed = get_metrics(Extension(context_with(&["server.read"]))).await;
        assert_eq!(allowed.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn metrics_scrape_is_prometheus_text_and_opens_no_database() {
        let response = get_metrics(Extension(context_with(&["server.read"]))).await;
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("text/plain; version=0.0.4; charset=utf-8")
        );
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("the scrape body is readable");
        let text = String::from_utf8(body.to_vec()).expect("the scrape is UTF-8");
        assert!(text.contains("# TYPE eggui_store_ops_total counter"));
        assert!(text.contains("eggui_runs_active"));
        // The route answers from atomics only, so no series can name a tenant,
        // a run, a conversation or a model.
        for forbidden in ["account-1", "session-1", "alice"] {
            assert!(!text.contains(forbidden), "the scrape leaked {forbidden}");
        }
    }

    #[test]
    fn admin_account_and_session_projections_hide_authentication_storage() {
        let account = Account {
            id: "account-1".into(),
            username: "alice".into(),
            display_name: "Alice".into(),
            password_hash: "secret-password-hash".into(),
            role: "admin".into(),
            role_id: "admin".into(),
            state: "active".into(),
            data_root: "/private/account-root".into(),
            disabled_at_ms: None,
            must_change_password: false,
            created_at_ms: 1,
            updated_at_ms: 1,
            last_login_at_ms: None,
        };
        let account_json = serde_json::to_value(account_dto(&account, false)).unwrap();
        for field in ["password_hash", "role_id", "data_root"] {
            assert!(
                account_json.get(field).is_none(),
                "account projection exposed {field}"
            );
        }

        let session = client_dto::AdminSession {
            id: "session-1".into(),
            account_id: "account-1".into(),
            username: "alice".into(),
            current: false,
            created_at_ms: 1,
            last_seen_at_ms: 1,
            expires_at_ms: 2,
            user_agent: None,
            source_addr: None,
        };
        let session_json = serde_json::to_value(session).unwrap();
        assert!(session_json.get("token").is_none());
        assert!(session_json.get("token_hash").is_none());
    }
}
