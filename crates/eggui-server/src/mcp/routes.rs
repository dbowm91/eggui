//! Settings → Tools: the MCP server manager API.
//!
//! `McpServersSection.svelte` is the only caller. The section is
//! self-contained: adding, editing, reviewing and deleting a server happens
//! here and the Tools catalog page merely mounts the component.
//!
//! Secret rules for every response: `env` and `headers` values are never
//! serialized. A server summary carries `has_env`/`has_headers`; an edit sends
//! a replacement map or omits the field to keep the stored value.
//!
//! Every write is fail-closed: a review approval carries the hash the owner
//! saw and is refused when the server has moved since.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

use crate::{AppState, api_error};

use super::{HostError, config::ServerEntry, config::Transport, metadata::ToolState, now_ms};

/// The `mcp` block shared by `GET /api/v1/mcp` and `GET /api/v1/tools`.
pub async fn servers_payload(state: &AppState) -> serde_json::Value {
    let host = &state.mcp;
    let mut servers = Vec::new();
    for summary in host.summaries().await {
        let rows = host.metadata_rows(&summary.id).await.unwrap_or_default();
        let tools: Vec<serde_json::Value> = rows
            .iter()
            .map(|row| {
                let state = super::metadata::state_for(row);
                json!({
                    "name": row.tool_name,
                    "state": state.as_str(),
                    "changed": state == ToolState::Changed,
                    "approved_at_ms": row.approved_at_ms,
                })
            })
            .collect();
        let mut value = serde_json::to_value(&summary).unwrap_or_else(|_| json!({}));
        if let Some(map) = value.as_object_mut() {
            map.insert("tools".into(), serde_json::Value::Array(tools));
        }
        servers.push(value);
    }
    json!({
        "available": host.available(),
        "enabled": host.kill_switch(),
        "servers": servers,
    })
}

/// `GET /api/v1/mcp`
pub async fn list_mcp(State(state): State<AppState>) -> Response {
    Json(servers_payload(&state).await).into_response()
}

#[derive(Debug, Deserialize)]
pub struct ServerInput {
    pub id: String,
    pub name: String,
    pub transport: String,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

fn transport_of(raw: &str) -> Option<Transport> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "stdio" => Some(Transport::Stdio),
        "http" => Some(Transport::Http),
        _ => None,
    }
}

fn config_error(error: super::config::ConfigError) -> Response {
    api_error(StatusCode::BAD_REQUEST, error.code, &error.message)
}

fn host_error(error: HostError) -> Response {
    let status = match &error {
        HostError::UnknownServer => StatusCode::NOT_FOUND,
        HostError::Disabled | HostError::KillSwitch => StatusCode::CONFLICT,
        HostError::Client(super::client::McpClientError::Timeout) => StatusCode::GATEWAY_TIMEOUT,
        HostError::Client(_) | HostError::TooManyTools => StatusCode::BAD_GATEWAY,
        HostError::Store(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    api_error(status, error.code(), error.message())
}

fn host_unavailable(state: &AppState) -> Option<Response> {
    if state.mcp.available() {
        return None;
    }
    Some(api_error(
        StatusCode::SERVICE_UNAVAILABLE,
        "mcp_unavailable",
        "MCP servers are not available in this build.",
    ))
}

/// `POST /api/v1/mcp/servers`
pub async fn add_server(State(state): State<AppState>, Json(input): Json<ServerInput>) -> Response {
    if let Some(response) = host_unavailable(&state) {
        return response;
    }
    let Some(transport) = transport_of(&input.transport) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "transport_invalid",
            "The transport must be stdio or http.",
        );
    };
    let entry = ServerEntry {
        id: input.id,
        name: input.name,
        transport,
        command: input.command,
        args: input.args,
        env: input.env,
        url: input.url,
        headers: input.headers,
        enabled: input.enabled,
    };
    match state.mcp.upsert(entry).await {
        Ok(()) => (StatusCode::CREATED, Json(servers_payload(&state).await)).into_response(),
        Err(error) => config_error(error),
    }
}

#[derive(Debug, Deserialize)]
pub struct ServerPatch {
    pub name: Option<String>,
    pub command: Option<String>,
    pub args: Option<Vec<String>>,
    pub url: Option<String>,
    /// Omitted keeps the stored values; an empty map clears them.
    pub env: Option<BTreeMap<String, String>>,
    pub headers: Option<BTreeMap<String, String>>,
    pub enabled: Option<bool>,
}

/// `PATCH /api/v1/mcp/servers/{id}`
///
/// The transport of an existing server is immutable: switching a server from
/// stdio to HTTP would carry an `Authorization` header to a command line or a
/// command path into a URL. Delete and add instead, which re-enters review.
pub async fn patch_server(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<ServerPatch>,
) -> Response {
    if let Some(response) = host_unavailable(&state) {
        return response;
    }
    let Some(mut entry) = state.mcp.entry(&id) else {
        return api_error(
            StatusCode::NOT_FOUND,
            "mcp_server_unknown",
            "No MCP server has that id.",
        );
    };
    if let Some(name) = input.name {
        entry.name = name;
    }
    if let Some(command) = input.command {
        entry.command = Some(command);
    }
    if let Some(args) = input.args {
        entry.args = args;
    }
    if let Some(url) = input.url {
        entry.url = Some(url);
    }
    if let Some(env) = input.env {
        entry.env = env;
    }
    if let Some(headers) = input.headers {
        entry.headers = headers;
    }
    if let Some(enabled) = input.enabled {
        entry.enabled = enabled;
    }
    match state.mcp.upsert(entry).await {
        Ok(()) => Json(servers_payload(&state).await).into_response(),
        Err(error) => config_error(error),
    }
}

/// `DELETE /api/v1/mcp/servers/{id}`
pub async fn delete_server(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Some(response) = host_unavailable(&state) {
        return response;
    }
    match state.mcp.remove(&id).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => api_error(
            StatusCode::NOT_FOUND,
            "mcp_server_unknown",
            "No MCP server has that id.",
        ),
        Err(error) => host_error(error),
    }
}

/// `POST /api/v1/mcp/servers/{id}/review`
///
/// Connects, lists the server's tools and records every observed hash. A tool
/// seen for the first time, or one whose description/schema moved, is returned
/// with `quarantined`/`changed` and is not advertised anywhere.
pub async fn review_server(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Some(response) = host_unavailable(&state) {
        return response;
    }
    // Serialize Settings discovery with the global kill switch. The read gate
    // spans connect/list so shutdown cannot be followed by a review reconnect.
    let _execution_guard = state.mcp.execution_gate().read().await;
    if !state.mcp.kill_switch() {
        return api_error(
            StatusCode::CONFLICT,
            "mcp_disabled",
            "MCP is turned off in Settings.",
        );
    }
    match state.mcp.discover(&id).await {
        Ok(result) => Json(result).into_response(),
        Err(error) => {
            tracing::warn!(
                server_id = %id,
                class = error.class(),
                "MCP review failed"
            );
            host_error(error)
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ApproveInput {
    pub metadata_hash: String,
}

/// `POST /api/v1/mcp/servers/{id}/tools/{tool}/approve`
pub async fn approve_tool(
    State(state): State<AppState>,
    AxumPath((id, tool)): AxumPath<(String, String)>,
    Json(input): Json<ApproveInput>,
) -> Response {
    if let Some(response) = host_unavailable(&state) {
        return response;
    }
    if state.mcp.entry(&id).is_none() {
        return api_error(
            StatusCode::NOT_FOUND,
            "mcp_server_unknown",
            "No MCP server has that id.",
        );
    }
    match state
        .store
        .approve_mcp_tool(id.clone(), tool.clone(), input.metadata_hash, now_ms())
        .await
    {
        Ok(true) => Json(json!({ "tool": tool, "state": "approved" })).into_response(),
        Ok(false) => api_error(
            StatusCode::CONFLICT,
            "mcp_metadata_changed",
            "The tool's metadata changed since this review; review it again.",
        ),
        Err(error) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "store_error",
            &error.to_string(),
        ),
    }
}

/// `POST /api/v1/mcp/servers/{id}/tools/{tool}/disable`
pub async fn disable_tool(
    State(state): State<AppState>,
    AxumPath((id, tool)): AxumPath<(String, String)>,
) -> Response {
    if let Some(response) = host_unavailable(&state) {
        return response;
    }
    // Drain and block owner-approved bot invocations until the tool is disabled
    // and its grants/approvals have been revoked.
    let _execution_guard = state.mcp.execution_gate().write().await;
    match state
        .store
        .disable_mcp_tool(id.clone(), tool.clone(), now_ms())
        .await
    {
        Ok(true) => {
            if let Err(error) = state
                .store
                .revoke_bot_mcp_tool(
                    id.clone(),
                    tool.clone(),
                    now_ms(),
                    "owner_mcp_tool_disabled".into(),
                )
                .await
            {
                return api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "store_error",
                    &error.to_string(),
                );
            }
            Json(json!({ "tool": tool, "state": "changed" })).into_response()
        }
        Ok(false) => api_error(
            StatusCode::NOT_FOUND,
            "mcp_tool_unknown",
            "That tool has not been observed from this server.",
        ),
        Err(error) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "store_error",
            &error.to_string(),
        ),
    }
}

#[derive(Debug, Deserialize)]
pub struct KillSwitchInput {
    pub enabled: bool,
}

/// `POST /api/v1/mcp/kill-switch`
///
/// Disabling drains active discovery and owner-approved invocations before
/// flipping the in-memory mirror and shutting down live stdio clients.
pub async fn kill_switch(
    State(state): State<AppState>,
    Json(input): Json<KillSwitchInput>,
) -> Response {
    if let Some(response) = host_unavailable(&state) {
        return response;
    }
    // This write gate drains active calls and discovery and prevents proposals
    // or approvals from crossing a global switch transition. Update the mirror
    // only after readers drain: discovery holds a read guard through connect/list.
    let _execution_guard = state.mcp.execution_gate().write().await;
    let was_enabled = state.mcp.kill_switch();
    if !input.enabled {
        state.mcp.set_kill_switch(false);
        state.mcp.shutdown_all().await;
        let setting_result = state.store.set_mcp_enabled(false).await;
        // Still scrub approvals if persisting the setting failed. If this also
        // fails, the switch remains off in memory and the route reports failure.
        let revocation_result = state
            .store
            .revoke_all_pending_bot_mcp_approvals(now_ms(), "global_kill_switch".into())
            .await;
        if let Err(error) = setting_result {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "store_error",
                &error.to_string(),
            );
        }
        if revocation_result.is_err() {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "store_error",
                "The MCP kill switch is off, but pending bot approvals could not be invalidated.",
            );
        }
    } else {
        // If the switch was off, invalidate any proposals left by an earlier
        // interrupted transition before making MCP available again.
        if !was_enabled
            && state
                .store
                .revoke_all_pending_bot_mcp_approvals(now_ms(), "global_switch_reenabled".into())
                .await
                .is_err()
        {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "store_error",
                "Pending bot MCP approvals could not be invalidated; MCP remains off.",
            );
        }
        if let Err(error) = state.store.set_mcp_enabled(true).await {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "store_error",
                &error.to_string(),
            );
        }
        state.mcp.set_kill_switch(true);
    }
    Json(json!({ "enabled": input.enabled })).into_response()
}

/// `GET /api/v1/conversations/{id}/mcp-consent`
pub async fn get_consent(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.store.mcp_consent(id).await {
        Ok(allowed) => Json(json!({ "allowed": allowed })).into_response(),
        Err(error) => api_error(
            StatusCode::BAD_REQUEST,
            "conversation_id_invalid",
            &error.to_string(),
        ),
    }
}

#[derive(Debug, Deserialize)]
pub struct ConsentInput {
    pub allowed: bool,
}

/// `PUT /api/v1/conversations/{id}/mcp-consent`
///
/// This is a per-conversation override. Owner-created ordinary chats seed the
/// new-chat default at creation; conversations without a stored opt-in remain
/// fail-closed.
pub async fn set_consent(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<ConsentInput>,
) -> Response {
    match state.store.set_mcp_consent(id, input.allowed).await {
        Ok(()) => Json(json!({ "allowed": input.allowed })).into_response(),
        Err(error) => api_error(
            StatusCode::BAD_REQUEST,
            "conversation_id_invalid",
            &error.to_string(),
        ),
    }
}
