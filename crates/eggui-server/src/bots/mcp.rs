//! Bots M005 MCP controls. A bot grant is scoped to one owner-approved tool
//! hash. Every invocation creates an exact-parameter, expiring approval; the
//! owner approval route consumes it atomically before the transport is called.

use axum::{
    Json,
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

use crate::{
    AppState, api_error,
    bots::{LocalDay, bot_error, bot_not_found, changed},
    mcp,
};

#[derive(Deserialize)]
pub(crate) struct GrantInput {
    server_id: String,
    tool_name: String,
}
#[derive(Deserialize)]
pub(crate) struct PauseInput {
    capabilities_paused: bool,
}

fn store_failure() -> Response {
    api_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "store_error",
        "Bot MCP security state could not be read or written.",
    )
}

#[derive(Deserialize)]
pub(crate) struct CapabilityInput {
    capability: String,
}

#[derive(Deserialize)]
pub(crate) struct AutonomyInput {
    autonomous: bool,
}

/// GET /api/v1/bots/{id}/capabilities: what the bot may use, what the owner
/// took away, and whether its main agent decides for itself.
pub(crate) async fn list_capabilities(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = bot_exists(&state, &id).await {
        return response;
    }
    let autonomous = state.store.bot_autonomous(id.clone()).await.unwrap_or(true);
    let denied = state
        .store
        .list_bot_capability_denials(id.clone())
        .await
        .unwrap_or_default();
    let servers: Vec<serde_json::Value> = state
        .mcp
        .summaries()
        .await
        .iter()
        .map(|server| json!({"id": server.id, "name": server.name, "enabled": server.enabled}))
        .collect();
    let granted: Vec<serde_json::Value> = match state.store.bot_root_agent(id.clone()).await {
        Ok(Some(root)) => state
            .store
            .list_agent_grants(root)
            .await
            .unwrap_or_default()
            .iter()
            .map(|grant| {
                json!({"capability": grant.capability, "granted_at_ms": grant.granted_at_ms})
            })
            .collect(),
        _ => Vec::new(),
    };
    Json(json!({
        "bot_id": id,
        "autonomous": autonomous,
        "servers": servers,
        "denied": denied,
        "granted": granted,
    }))
    .into_response()
}

/// POST /api/v1/bots/{id}/capabilities/deny: the owner takes one tool or
/// plugin away from this bot.
pub(crate) async fn deny_capability(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<CapabilityInput>,
) -> Response {
    if let Err(response) = bot_exists(&state, &id).await {
        return response;
    }
    match state
        .store
        .deny_bot_capability(id.clone(), input.capability, mcp::now_ms())
        .await
    {
        Ok(denied) => {
            changed(&state);
            Json(json!({"denied": denied})).into_response()
        }
        Err(_) => api_error(
            StatusCode::BAD_REQUEST,
            "invalid_capability",
            eggui_store::AGENT_GRANT_INVALID,
        ),
    }
}

/// POST /api/v1/bots/{id}/capabilities/allow: the owner gives a tool back.
pub(crate) async fn allow_capability(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<CapabilityInput>,
) -> Response {
    if let Err(response) = bot_exists(&state, &id).await {
        return response;
    }
    match state
        .store
        .allow_bot_capability(id.clone(), input.capability)
        .await
    {
        Ok(denied) => {
            changed(&state);
            Json(json!({"denied": denied})).into_response()
        }
        Err(_) => store_failure(),
    }
}

/// POST /api/v1/bots/{id}/autonomy: whether the main agent of this bot
/// decides for itself.
pub(crate) async fn set_autonomy(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<AutonomyInput>,
) -> Response {
    if let Err(response) = bot_exists(&state, &id).await {
        return response;
    }
    match state
        .store
        .set_bot_autonomous(id.clone(), input.autonomous)
        .await
    {
        Ok(autonomous) => {
            changed(&state);
            Json(json!({"autonomous": autonomous})).into_response()
        }
        Err(_) => store_failure(),
    }
}

async fn bot_exists(state: &AppState, id: &str) -> Result<eggui_store::BotRecord, Response> {
    match state.store.get_bot(id.to_owned()).await {
        Ok(Some(bot)) => Ok(bot),
        Ok(None) => Err(bot_not_found()),
        Err(_) => Err(store_failure()),
    }
}

/// GET /api/v1/bots/{id}/mcp-capabilities: grants, exact-call approvals,
/// approved MCP tools and hash-only audit.
pub(crate) async fn get_capabilities(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let _bot = match bot_exists(&state, &id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    let now = mcp::now_ms();
    if state
        .store
        .expire_bot_mcp_approvals(Some(id.clone()), now)
        .await
        .is_err()
    {
        return store_failure();
    }
    let paused = match state.store.bot_capabilities_paused(id.clone()).await {
        Ok(value) => value,
        Err(_) => return store_failure(),
    };
    let grants = match state.store.list_bot_mcp_grants(id.clone()).await {
        Ok(rows) => rows
            .into_iter()
            .filter(|row| row.revoked_at_ms.is_none())
            .collect::<Vec<_>>(),
        Err(_) => return store_failure(),
    };
    let approvals = match state.store.list_bot_mcp_approvals(id.clone(), 50).await {
        Ok(rows) => rows,
        Err(_) => return store_failure(),
    };
    let audit = match state.store.list_bot_mcp_audit(id.clone(), 50).await {
        Ok(rows) => rows,
        Err(_) => return store_failure(),
    };
    let day = LocalDay::for_state(&state).await;
    let (start, end) = day.day_bounds_ms(now);
    let actions_today = match state
        .store
        .bot_mcp_action_count(id.clone(), start, end)
        .await
    {
        Ok(count) => count,
        Err(_) => return store_failure(),
    };
    let mut tools = Vec::new();
    if state.mcp.available() {
        for server in state
            .mcp
            .servers()
            .into_iter()
            .filter(|server| server.enabled)
        {
            let Ok(rows) = state.store.mcp_tool_metadata(server.id.clone()).await else {
                continue;
            };
            for row in rows.into_iter().filter(|row| row.allowed()) {
                tools.push(json!({"server_id":server.id,"server_name":server.name,"tool_name":row.tool_name,"metadata_hash":row.metadata_hash}));
            }
        }
    }
    Json(json!({"capabilities_paused":paused,"global_mcp_enabled":state.mcp.kill_switch(),"actions_today":actions_today,"actions_per_local_day":eggui_store::BOT_MCP_ACTIONS_PER_LOCAL_DAY,"available_tools":tools,"grants":grants,"pending_approvals":approvals,"audit":audit})).into_response()
}

/// PATCH /api/v1/bots/{id}/mcp-capabilities: per-bot capability kill switch.
pub(crate) async fn set_capabilities_paused(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<PauseInput>,
) -> Response {
    if let Err(response) = bot_exists(&state, &id).await {
        return response;
    }
    let bot_gate = state.mcp.bot_execution_gate(&id).await;
    let _execution_guard = bot_gate.write().await;
    match state
        .store
        .set_bot_capabilities_paused(id, input.capabilities_paused, mcp::now_ms())
        .await
    {
        Ok(()) => {
            changed(&state);
            Json(json!({"capabilities_paused":input.capabilities_paused})).into_response()
        }
        Err(error) => bot_error(error),
    }
}

/// POST /api/v1/bots/{id}/mcp-grants: grant one currently owner-approved tool.
pub(crate) async fn grant_tool(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<GrantInput>,
) -> Response {
    let bot = match bot_exists(&state, &id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    if bot.state == "retired" {
        return api_error(
            StatusCode::CONFLICT,
            "bot_not_active",
            "Re-enlist this bot before granting a capability.",
        );
    }
    let Some(server) = state.mcp.entry(&input.server_id) else {
        return api_error(
            StatusCode::NOT_FOUND,
            "mcp_server_unknown",
            "No MCP server has that id.",
        );
    };
    if !server.enabled {
        return api_error(
            StatusCode::CONFLICT,
            "mcp_server_disabled",
            "That MCP server is turned off.",
        );
    }
    let rows = match state.store.mcp_tool_metadata(input.server_id.clone()).await {
        Ok(rows) => rows,
        Err(_) => return store_failure(),
    };
    let Some(metadata) = rows
        .into_iter()
        .find(|row| row.tool_name == input.tool_name && row.allowed())
    else {
        return api_error(
            StatusCode::CONFLICT,
            "mcp_tool_not_approved",
            "The owner must approve the current MCP tool before granting it to a bot.",
        );
    };
    match state
        .store
        .grant_bot_mcp_tool(
            id,
            input.server_id,
            input.tool_name,
            metadata.metadata_hash,
            mcp::now_ms(),
        )
        .await
    {
        Ok(grant) => {
            changed(&state);
            (StatusCode::CREATED, Json(grant)).into_response()
        }
        Err(error) if error.0 == eggui_store::BOT_MCP_GRANT_INVALID => api_error(
            StatusCode::CONFLICT,
            "mcp_tool_not_approved",
            eggui_store::BOT_MCP_GRANT_INVALID,
        ),
        Err(error) => bot_error(error),
    }
}

/// DELETE /api/v1/bots/{id}/mcp-grants/{grant_id}.
pub(crate) async fn revoke_tool(
    State(state): State<AppState>,
    AxumPath((id, grant_id)): AxumPath<(String, String)>,
) -> Response {
    if let Err(response) = bot_exists(&state, &id).await {
        return response;
    }
    let bot_gate = state.mcp.bot_execution_gate(&id).await;
    let _execution_guard = bot_gate.write().await;
    match state
        .store
        .revoke_bot_mcp_grant(id, grant_id, mcp::now_ms())
        .await
    {
        Ok(true) => {
            changed(&state);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => api_error(
            StatusCode::NOT_FOUND,
            "bot_mcp_grant_not_found",
            "That active bot MCP grant was not found.",
        ),
        Err(_) => store_failure(),
    }
}

/// POST /api/v1/bots/{id}/mcp-approvals/{approval_id}/approve. Executes only
/// the stored arguments once; this never resumes a model run.
pub(crate) async fn approve_invocation(
    State(state): State<AppState>,
    AxumPath((id, approval_id)): AxumPath<(String, String)>,
) -> Response {
    let bot = match bot_exists(&state, &id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    let now = mcp::now_ms();
    if state
        .store
        .expire_bot_mcp_approvals(Some(id.clone()), now)
        .await
        .is_err()
    {
        return store_failure();
    }
    let pending = match state
        .store
        .get_bot_mcp_approval(id.clone(), approval_id.clone())
        .await
    {
        Ok(row) => row,
        Err(_) => return store_failure(),
    };
    let Some(pending) = pending else {
        return api_error(
            StatusCode::NOT_FOUND,
            "bot_mcp_approval_not_found",
            "That MCP approval is no longer pending.",
        );
    };
    // Lock order is global then per-bot. The corresponding write gates fence
    // switch/pause/revoke actions until this exact call has either run or failed.
    let _global_guard = state.mcp.execution_gate().read().await;
    let bot_gate = state.mcp.bot_execution_gate(&id).await;
    let _bot_guard = bot_gate.read().await;
    if bot.state == "retired"
        || state
            .store
            .bot_capabilities_paused(id.clone())
            .await
            .unwrap_or(true)
    {
        let _ = state
            .store
            .revoke_pending_bot_mcp_approvals(id.clone(), now, "capabilities_paused".into())
            .await;
        return api_error(
            StatusCode::CONFLICT,
            "bot_capabilities_paused",
            "Bot capabilities are paused; the pending approval was revoked.",
        );
    }
    if !state.mcp.available() || !state.mcp.kill_switch() {
        let _ = state
            .store
            .revoke_all_pending_bot_mcp_approvals(now, "global_kill_switch".into())
            .await;
        return api_error(
            StatusCode::CONFLICT,
            "mcp_unavailable",
            "MCP is turned off; pending bot approvals were revoked.",
        );
    }
    let Some(_server) = state
        .mcp
        .entry(&pending.server_id)
        .filter(|server| server.enabled)
    else {
        let _ = state
            .store
            .revoke_bot_mcp_tool(
                pending.server_id.clone(),
                pending.tool_name.clone(),
                now,
                "server_disabled".into(),
            )
            .await;
        return api_error(
            StatusCode::CONFLICT,
            "mcp_server_disabled",
            "That MCP server is unavailable; the pending approval was revoked.",
        );
    };
    let rows = match state
        .store
        .mcp_tool_metadata(pending.server_id.clone())
        .await
    {
        Ok(rows) => rows,
        Err(_) => return store_failure(),
    };
    let current = rows.iter().any(|row| {
        row.tool_name == pending.tool_name
            && row.allowed()
            && row.metadata_hash == pending.metadata_hash
    });
    let grant = state
        .store
        .has_active_bot_mcp_grant(
            id.clone(),
            pending.server_id.clone(),
            pending.tool_name.clone(),
            pending.metadata_hash.clone(),
        )
        .await
        .unwrap_or(false);
    if !current || !grant {
        let reason = "metadata_or_grant_changed".to_owned();
        if current {
            // The tool metadata is unchanged; only this bot's grant is stale.
            // Do not revoke other bots that share the server/tool pair.
            let _ = state
                .store
                .revoke_bot_mcp_tool_for_bot(
                    id.clone(),
                    pending.server_id.clone(),
                    pending.tool_name.clone(),
                    now,
                    reason,
                )
                .await;
        } else {
            // Owner metadata changes invalidate this hash for every bot, but
            // must not revoke grants already issued for a newer hash.
            let _ = state
                .store
                .revoke_bot_mcp_tool_hash(
                    pending.server_id.clone(),
                    pending.tool_name.clone(),
                    pending.metadata_hash.clone(),
                    now,
                    reason,
                )
                .await;
        }
        return api_error(
            StatusCode::CONFLICT,
            "bot_mcp_approval_revoked",
            "The tool approval or bot grant changed; this request was revoked.",
        );
    }
    let day = LocalDay::for_state(&state).await;
    let (start, end) = day.day_bounds_ms(now);
    let approval = match state
        .store
        .consume_bot_mcp_approval(
            id.clone(),
            approval_id.clone(),
            pending.arguments_hash.clone(),
            now,
            start,
            end,
        )
        .await
    {
        Ok(approval) => approval,
        Err(error) if error.0 == eggui_store::BOT_MCP_ACTION_BUDGET => {
            return api_error(
                StatusCode::TOO_MANY_REQUESTS,
                "bot_mcp_action_budget",
                eggui_store::BOT_MCP_ACTION_BUDGET,
            );
        }
        Err(_) => {
            return api_error(
                StatusCode::CONFLICT,
                "bot_mcp_approval_invalid",
                eggui_store::BOT_MCP_APPROVAL_INVALID,
            );
        }
    };
    // Recheck the global and per-bot switches immediately before transport.
    let still_granted = state.mcp.kill_switch()
        && !state
            .store
            .bot_capabilities_paused(id.clone())
            .await
            .unwrap_or(true)
        && state
            .store
            .has_active_bot_mcp_grant(
                id.clone(),
                approval.server_id.clone(),
                approval.tool_name.clone(),
                approval.metadata_hash.clone(),
            )
            .await
            .unwrap_or(false);
    if !still_granted {
        let _ = state
            .store
            .record_bot_mcp_audit(eggui_store::BotMcpAuditRequest {
                bot_id: id,
                server_id: Some(approval.server_id),
                tool_name: approval.tool_name,
                arguments_hash: Some(approval.arguments_hash),
                run_id: Some(approval.requesting_run_id),
                decision: "revoked".into(),
                reason: "switch_or_grant_changed_after_approval".into(),
                now_ms: mcp::now_ms(),
            })
            .await;
        return api_error(
            StatusCode::CONFLICT,
            "bot_mcp_approval_revoked",
            "The capability was paused before the MCP call could start.",
        );
    }
    match state.mcp.call(&approval.server_id,&approval.tool_name,approval.arguments).await{
        Ok(outcome)=>Json(json!({"status":"executed","server_id":approval.server_id,"tool_name":approval.tool_name,"requesting_run_id":approval.requesting_run_id,"content_text":outcome.content_text,"structured":outcome.structured,"truncated":outcome.truncated,"is_error":outcome.is_error})).into_response(),
        Err(error)=>api_error(StatusCode::BAD_GATEWAY,error.code(),error.message()),
    }
}

/// POST /api/v1/bots/{id}/mcp-approvals/{approval_id}/deny.
pub(crate) async fn deny_invocation(
    State(state): State<AppState>,
    AxumPath((id, approval_id)): AxumPath<(String, String)>,
) -> Response {
    if let Err(response) = bot_exists(&state, &id).await {
        return response;
    }
    match state
        .store
        .deny_bot_mcp_approval(id, approval_id, mcp::now_ms())
        .await
    {
        Ok(true) => {
            changed(&state);
            Json(json!({"status":"denied"})).into_response()
        }
        Ok(false) => api_error(
            StatusCode::NOT_FOUND,
            "bot_mcp_approval_not_found",
            "That MCP approval is no longer pending.",
        ),
        Err(_) => store_failure(),
    }
}

/// Called from bot tool dispatch. A model-created MCP call is only an owner
/// proposal; its arguments are retained only until approval or expiry.
pub(crate) async fn request_invocation_approval(
    state: &AppState,
    bot_id: &str,
    run_id: &str,
    tool: &mcp::McpRunTool,
    arguments: &serde_json::Value,
) -> Result<eggui_store::BotMcpApproval, eggui_store::StoreError> {
    // Serialize proposal creation with both kill switches. A proposal inserted
    // before a switch-off is revoked by that switch; one after it is refused.
    let _global_guard = state.mcp.execution_gate().read().await;
    let bot_gate = state.mcp.bot_execution_gate(bot_id).await;
    let _bot_guard = bot_gate.read().await;
    if !state.mcp.available() || !state.mcp.kill_switch() {
        return Err(eggui_store::StoreError(
            eggui_store::BOT_MCP_GLOBAL_DISABLED.into(),
        ));
    }
    // Bots M029: the policy runs before an approval row exists, so a blocked
    // capability refuses without writing one.
    super::policy::enforce_capability_policy(state, bot_id, run_id, tool, arguments).await?;
    let (arguments_json, arguments_hash) = mcp::canonical_arguments(arguments);
    let now = mcp::now_ms();
    state
        .store
        .request_bot_mcp_approval(eggui_store::BotMcpApprovalRequest {
            bot_id: bot_id.to_owned(),
            server_id: tool.server_id.clone(),
            tool_name: tool.tool_name.clone(),
            metadata_hash: tool.metadata_hash.clone(),
            arguments_json,
            arguments_hash,
            run_id: run_id.to_owned(),
            now_ms: now,
            expires_at_ms: now + eggui_store::BOT_MCP_APPROVAL_TTL_MS,
        })
        .await
}
