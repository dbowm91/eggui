//! Hosting H002: the account provisioning API.
//!
//! The three routes answer with control-plane fields only. An administrator
//! can list, create, disable, enable and re-role accounts. No route here can
//! read another account's content: the control plane holds identity only.

use axum::{
    Json,
    extract::{Extension, Path as AxumPath},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_control::Account;
use eggui_core::client_api_dtos as client_dto;
use uuid::Uuid;

use crate::{AppState, api_error, auth};

/// The roles H002 supports. H003 adds custom roles.
const BUILTIN_ROLES: &[&str] = &["admin", "user"];

/// The account states H002 supports.
const ACCOUNT_STATES: &[&str] = &["active", "disabled"];

/// `GET /api/v1/admin/accounts`
pub async fn list_accounts(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
) -> Response {
    if let Some(denied) = refuse_non_admin(&context) {
        return denied;
    }
    match state.auth.control.list_accounts().await {
        Ok(accounts) => {
            // H002: the administrator sees which runtimes are open and how
            // close the registry is to its bound.
            let (limit, count, open) = match state.auth.accounts.as_ref() {
                Some(registry) => (
                    registry.limit(),
                    registry.open_count(),
                    registry.open_accounts(),
                ),
                None => (0, 0, Vec::new()),
            };
            let accounts = accounts
                .iter()
                .map(|account| account_dto(account, open.contains(&account.id)))
                .collect();
            (
                StatusCode::OK,
                Json(client_dto::AdminAccountList {
                    accounts,
                    open_runtime_limit: limit,
                    open_runtime_count: count,
                }),
            )
                .into_response()
        }
        Err(error) => control_failure(&error),
    }
}

/// `POST /api/v1/admin/accounts`
pub async fn create_account(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    Json(payload): Json<client_dto::CreateAccountRequest>,
) -> Response {
    if let Some(denied) = refuse_non_admin(&context) {
        return denied;
    }
    let username = payload.username.trim().to_owned();
    if !valid_username(&username) {
        return bad_request(
            "invalid_username",
            "The username must be 3 to 32 letters, digits, dots, dashes or underscores.",
        );
    }
    let role = payload.role.clone().unwrap_or_else(|| "user".to_owned());
    if !BUILTIN_ROLES.contains(&role.as_str()) {
        return bad_request("invalid_role", "The role must be admin or user.");
    }
    if let Err(reason) = auth::validate_new_password(&payload.password) {
        return bad_request("weak_password", &reason);
    }
    let control = &state.auth.control;
    match control.account_by_username(&username).await {
        Ok(Some(_)) => {
            return bad_request("username_taken", "That username is already taken.");
        }
        Ok(None) => {}
        Err(error) => return control_failure(&error),
    }
    let hash = match eggui_control::password::hash_password(&payload.password) {
        Ok(hash) => hash,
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
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| username.clone()),
        password_hash: hash,
        role,
        state: "active".to_owned(),
        // H002: a created account changes its password at the next login.
        must_change_password: true,
        created_at_ms: now,
        updated_at_ms: now,
        last_login_at_ms: None,
        data_root: String::new(),
        disabled_at_ms: None,
    };
    if let Err(error) = control.insert_account(&account).await {
        return control_failure(&error);
    }
    // The account's data root exists before the account can sign in.
    if let Some(registry) = state.auth.accounts.as_ref() {
        match registry.paths(&account.id) {
            Ok(paths) => {
                if let Err(error) = paths.ensure() {
                    tracing::error!(error = %error, "the account directory could not be created");
                }
            }
            Err(error) => {
                tracing::error!(error = %error, "the account directory could not be resolved");
            }
        }
    }
    (
        StatusCode::CREATED,
        Json(client_dto::AdminAccountResponse {
            account: account_dto(&account, state.account_runtime_open(&account.id)),
        }),
    )
        .into_response()
}

/// `PATCH /api/v1/admin/accounts/{id}`
pub async fn update_account(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    AxumPath(account_id): AxumPath<String>,
    Json(payload): Json<client_dto::UpdateAccountRequest>,
) -> Response {
    if let Some(denied) = refuse_non_admin(&context) {
        return denied;
    }
    let control = &state.auth.control;
    let mut account = match control.account_by_id(&account_id).await {
        Ok(Some(account)) => account,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                "account_not_found",
                "That account does not exist.",
            );
        }
        Err(error) => return control_failure(&error),
    };
    let now = eggui_control::now_ms();
    if let Some(role) = payload.role.clone() {
        if !BUILTIN_ROLES.contains(&role.as_str()) {
            return bad_request("invalid_role", "The role must be admin or user.");
        }
        if let Err(error) = control.set_role(&account_id, &role, now).await {
            return control_failure(&error);
        }
        account.role = role;
    }
    if let Some(requested) = payload.state.clone() {
        if !ACCOUNT_STATES.contains(&requested.as_str()) {
            return bad_request("invalid_state", "The state must be active or disabled.");
        }
        if let Err(error) = control.set_state(&account_id, &requested, now).await {
            return control_failure(&error);
        }
        if requested == "disabled" {
            // A disabled account keeps its transcript and loses its sessions.
            if let Err(error) = control.revoke_account_sessions(&account_id, now).await {
                return control_failure(&error);
            }
            // The runtime is closed so the account holds no file handles while
            // it is disabled. A pinned runtime stays open until its run ends.
            if let Some(registry) = state.auth.accounts.as_ref()
                && let Err(error) = registry.close(&account_id).await
            {
                tracing::warn!(
                    account_id = %account_id,
                    error = %error,
                    "the disabled account runtime could not be closed"
                );
            }
        }
        account.state = requested;
    }
    if let Some(password) = payload.password.clone() {
        if let Err(reason) = auth::validate_new_password(&password) {
            return bad_request("weak_password", &reason);
        }
        let hash = match eggui_control::password::hash_password(&password) {
            Ok(hash) => hash,
            Err(_) => {
                return api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "account_update_failed",
                    "The account could not be updated.",
                );
            }
        };
        if let Err(error) = control.set_password(&account_id, &hash, true, now).await {
            return control_failure(&error);
        }
        // A reset revokes the sessions: the old cookies stop working.
        if let Err(error) = control.revoke_account_sessions(&account_id, now).await {
            return control_failure(&error);
        }
        account.must_change_password = true;
    }
    Json(client_dto::AdminAccountResponse {
        account: account_dto(&account, state.account_runtime_open(&account.id)),
    })
    .into_response()
}

/// The account as the administrator sees it. The password hash, the session
/// tokens and the data root never appear in a response.
fn account_dto(account: &Account, open_runtime: bool) -> client_dto::AdminAccount {
    client_dto::AdminAccount {
        id: account.id.clone(),
        username: account.username.clone(),
        display_name: account.display_name.clone(),
        role: account.role.clone(),
        state: account.state.clone(),
        must_change_password: account.must_change_password,
        created_at_ms: account.created_at_ms,
        last_login_at_ms: account.last_login_at_ms,
        disabled_at_ms: account.disabled_at_ms,
        open_runtime,
    }
}

/// Only an administrator may use the provisioning routes.
fn refuse_non_admin(context: &auth::AccountContext) -> Option<Response> {
    if context.is_admin() {
        return None;
    }
    Some(api_error(
        StatusCode::FORBIDDEN,
        "forbidden",
        "This action needs the administrator role.",
    ))
}

/// A username stays a plain token: it is a directory-safe identity and it
/// appears in a session row.
fn valid_username(username: &str) -> bool {
    let length = username.chars().count();
    if !(3..=32).contains(&length) {
        return false;
    }
    username
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character))
}

/// A refusal with a code the web client can render.
fn bad_request(code: &str, message: &str) -> Response {
    api_error(StatusCode::BAD_REQUEST, code, message)
}

/// The control plane could not answer.
fn control_failure(error: &eggui_control::ControlError) -> Response {
    tracing::error!(error = %error, "the control plane could not answer");
    api_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "control_plane_error",
        "The control plane could not answer.",
    )
}
