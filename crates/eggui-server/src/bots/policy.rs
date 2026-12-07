//! Bots M029 capability policy routes and executor decision primitives.
//!
//! Until MCP's dispatch layer exposes a trusted read-only classification, an
//! MCP tool is conservatively treated as third-leg and cannot use allow to
//! skip its one-time approval.

use crate::{AppState, api_error, mcp};
use axum::{
    Json,
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_core::client_api_dtos as client_dto;
use std::collections::BTreeMap;

pub(crate) const CAPABILITY_BLOCKED: &str = "capability_blocked";
pub(crate) const POLICY_NOT_ALLOWED: &str = "policy_not_allowed";
const ALLOW_DISABLED_REASON: &str = "This MCP tool is treated as a third-leg action because the executor has no trusted low-risk read-only classification for it; allow cannot skip its one-time approval.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PolicyDecision {
    Blocked,
    ApprovalRequired,
    SkipApproval,
}

/// Resolve policy before approval creation. Allow can skip only for the
/// executor's trusted read allowlist and an untainted call.
pub(crate) fn resolve_call(
    granted: bool,
    mode: &str,
    low_risk_read: bool,
    tainted: bool,
) -> PolicyDecision {
    if !granted || mode == "block" {
        return PolicyDecision::Blocked;
    }
    match mode {
        "ask" => PolicyDecision::ApprovalRequired,
        "allow" if low_risk_read && !tainted => PolicyDecision::SkipApproval,
        "allow" => PolicyDecision::ApprovalRequired,
        _ => PolicyDecision::Blocked,
    }
}

/// Delegated agents need both grants and the stricter of their own and root policy.
/// The MCP dispatch path has no delegated branch yet, so this stays the
/// shared decision the delegation path will use.
#[allow(dead_code)]
pub(crate) fn resolve_delegated_call(
    root_granted: bool,
    agent_granted: bool,
    root_mode: &str,
    agent_mode: &str,
    low_risk_read: bool,
    tainted: bool,
) -> PolicyDecision {
    if !root_granted || !agent_granted {
        return PolicyDecision::Blocked;
    }
    resolve_call(
        true,
        stricter_mode(root_mode, agent_mode),
        low_risk_read,
        tainted,
    )
}

fn stricter_mode(first: &str, second: &str) -> &'static str {
    fn rank(mode: &str) -> u8 {
        match mode {
            "allow" => 0,
            "ask" => 1,
            _ => 2,
        }
    }
    let mode = if rank(first) >= rank(second) {
        first
    } else {
        second
    };
    match rank(mode) {
        0 => "allow",
        1 => "ask",
        _ => "block",
    }
}

// The response and the request shapes live in eggui-core so the client
// contract, the generated types and this route cannot drift apart.
const THIRD_LEG: &str = "third_leg";

/// GET /api/v1/bots/{id}/capability-policy.
pub(crate) async fn capability_policy(
    State(state): State<AppState>,
    AxumPath(bot_id): AxumPath<String>,
) -> Response {
    match state.store.get_bot(bot_id.clone()).await {
        Ok(Some(_)) => {}
        Ok(None) => return super::bot_not_found(),
        Err(_) => return store_failure(),
    }
    let grants = match state.store.list_bot_mcp_grants(bot_id.clone()).await {
        Ok(rows) => rows,
        Err(_) => return store_failure(),
    };
    let policy_rows = match state.store.list_bot_capability_policy(bot_id.clone()).await {
        Ok(rows) => rows,
        Err(_) => return store_failure(),
    };
    let updated_at: BTreeMap<String, i64> = policy_rows
        .iter()
        .map(|(capability, _, time)| (capability.clone(), *time))
        .collect();
    let mut capabilities = BTreeMap::<String, client_dto::CapabilityPolicyEntry>::new();
    for grant in grants {
        let capability = mcp_tool_capability(&grant.server_id, &grant.tool_name);
        let granted = if grant.revoked_at_ms.is_some() {
            false
        } else {
            match state
                .store
                .has_active_bot_mcp_grant(
                    bot_id.clone(),
                    grant.server_id.clone(),
                    grant.tool_name.clone(),
                    grant.metadata_hash.clone(),
                )
                .await
            {
                Ok(active) => active,
                Err(_) => return store_failure(),
            }
        };
        let mode = match state
            .store
            .get_bot_capability_policy_mode(bot_id.clone(), capability.clone(), granted)
            .await
        {
            Ok(mode) => mode,
            Err(_) => return store_failure(),
        };
        capabilities.insert(
            capability.clone(),
            policy_entry(
                capability.clone(),
                granted,
                mode,
                updated_at.get(&capability).copied(),
            ),
        );
    }
    for (capability, _, _) in policy_rows {
        if !capabilities.contains_key(&capability) {
            capabilities.insert(
                capability.clone(),
                policy_entry(
                    capability.clone(),
                    false,
                    "block".into(),
                    updated_at.get(&capability).copied(),
                ),
            );
        }
    }
    Json(client_dto::CapabilityPolicy {
        bot_id,
        capabilities: capabilities.into_values().collect(),
    })
    .into_response()
}

/// PATCH /api/v1/bots/{id}/capability-policy.
pub(crate) async fn set_capability_policy(
    State(state): State<AppState>,
    AxumPath(bot_id): AxumPath<String>,
    Json(input): Json<client_dto::SetCapabilityPolicyRequest>,
) -> Response {
    match state.store.get_bot(bot_id.clone()).await {
        Ok(Some(_)) => {}
        Ok(None) => return super::bot_not_found(),
        Err(_) => return store_failure(),
    }
    if !["allow", "ask", "block"].contains(&input.mode.as_str()) {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_policy_mode",
            "Policy mode must be allow, ask, or block.",
        );
    }
    if !valid_capability(&input.capability) {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_capability",
            "That capability is not part of the bot MCP grant surface.",
        );
    }
    if input.mode == "allow" {
        return api_error(
            StatusCode::CONFLICT,
            POLICY_NOT_ALLOWED,
            ALLOW_DISABLED_REASON,
        );
    }
    let grants = match state.store.list_bot_mcp_grants(bot_id.clone()).await {
        Ok(rows) => rows,
        Err(_) => return store_failure(),
    };
    let mut granted = false;
    for grant in grants.iter().filter(|grant| {
        mcp_tool_capability(&grant.server_id, &grant.tool_name) == input.capability
            && grant.revoked_at_ms.is_none()
    }) {
        match state
            .store
            .has_active_bot_mcp_grant(
                bot_id.clone(),
                grant.server_id.clone(),
                grant.tool_name.clone(),
                grant.metadata_hash.clone(),
            )
            .await
        {
            Ok(active) => granted |= active,
            Err(_) => return store_failure(),
        }
    }
    if let Err(error) = state
        .store
        .set_bot_capability_policy_mode(
            bot_id.clone(),
            input.capability.clone(),
            input.mode.clone(),
            crate::now_ms(),
        )
        .await
    {
        if error.0 == eggui_store::BOT_NOT_FOUND {
            return super::bot_not_found();
        }
        return store_failure();
    }
    super::changed(&state);
    Json(client_dto::CapabilityPolicy {
        bot_id,
        capabilities: vec![policy_entry(
            input.capability,
            granted,
            input.mode,
            Some(crate::now_ms()),
        )],
    })
    .into_response()
}

fn policy_entry(
    capability: String,
    granted: bool,
    mode: String,
    updated_at_ms: Option<i64>,
) -> client_dto::CapabilityPolicyEntry {
    client_dto::CapabilityPolicyEntry {
        capability,
        capability_class: THIRD_LEG.into(),
        granted,
        mode,
        allow_available: false,
        allow_disabled_reason: Some(ALLOW_DISABLED_REASON.into()),
        updated_at_ms,
    }
}
/// The canonical capability name for one MCP tool.
pub(crate) fn mcp_tool_capability(server_id: &str, tool_name: &str) -> String {
    format!("mcp_tool:{server_id}:{tool_name}")
}

/// Bots M029: the policy check that runs before an approval row is created.
/// A blocked capability refuses here, so no approval row is written, and the
/// denial is audited with the argument hash and nothing else.
pub(crate) async fn enforce_capability_policy(
    state: &AppState,
    bot_id: &str,
    run_id: &str,
    tool: &mcp::McpRunTool,
    arguments: &serde_json::Value,
) -> Result<(), eggui_store::StoreError> {
    let capability = mcp_tool_capability(&tool.server_id, &tool.tool_name);
    let mode = state
        .store
        .get_bot_capability_policy_mode(bot_id.to_owned(), capability.clone(), true)
        .await?;
    if resolve_call(true, &mode, false, false) != PolicyDecision::Blocked {
        return Ok(());
    }
    let (_, arguments_hash) = mcp::canonical_arguments(arguments);
    state
        .store
        .record_bot_capability_policy_audit(
            eggui_store::BotMcpAuditRequest {
                bot_id: bot_id.to_owned(),
                server_id: Some(tool.server_id.clone()),
                tool_name: tool.tool_name.clone(),
                arguments_hash: Some(arguments_hash),
                run_id: Some(run_id.to_owned()),
                decision: "denied".into(),
                reason: CAPABILITY_BLOCKED.into(),
                now_ms: mcp::now_ms(),
            },
            capability,
            mode,
        )
        .await?;
    Err(eggui_store::StoreError(CAPABILITY_BLOCKED.into()))
}
fn valid_capability(capability: &str) -> bool {
    capability.len() <= 256
        && capability
            .strip_prefix("mcp_tool:")
            .and_then(|value| value.split_once(':'))
            .is_some_and(|(server, tool)| !server.is_empty() && !tool.is_empty())
}
fn store_failure() -> Response {
    api_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "store_error",
        "Bot capability policy could not be read or written.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sha2::{Digest, Sha256};

    async fn state() -> (tempfile::TempDir, AppState) {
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

    /// A valid metadata hash. The grant needs an approved tool-metadata row
    /// before it can exist, so the fixture seeds one.
    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    async fn grant_tool(state: &AppState, bot_id: &str) {
        state
            .store
            .observe_mcp_tool("srv".into(), "tool".into(), HASH.into(), 1)
            .await
            .unwrap();
        assert!(
            state
                .store
                .approve_mcp_tool("srv".into(), "tool".into(), HASH.into(), 2)
                .await
                .unwrap()
        );
        state
            .store
            .grant_bot_mcp_tool(
                bot_id.to_owned(),
                "srv".into(),
                "tool".into(),
                HASH.into(),
                3,
            )
            .await
            .unwrap();
    }

    fn tool() -> mcp::McpRunTool {
        mcp::McpRunTool {
            namespaced: "mcp__srv__tool".into(),
            server_id: "srv".into(),
            server_name: "Server".into(),
            tool_name: "tool".into(),
            metadata_hash: HASH.into(),
            description: "A tool.".into(),
            input_schema: json!({}),
        }
    }

    /// Bots M029 acceptance 2: a blocked capability refuses the call, creates
    /// no approval row and writes an audit denial.
    #[tokio::test]
    async fn a_blocked_capability_refuses_before_an_approval_row_and_audits_the_denial() {
        let (_directory, state) = state().await;
        let bot = state.store.create_bot(None).await.unwrap();
        grant_tool(&state, &bot.id).await;
        state
            .store
            .set_bot_capability_policy_mode(
                bot.id.clone(),
                mcp_tool_capability("srv", "tool"),
                "block".into(),
                2,
            )
            .await
            .unwrap();

        let error = enforce_capability_policy(
            &state,
            &bot.id,
            "run-1",
            &tool(),
            &json!({"query": "value"}),
        )
        .await
        .unwrap_err();
        assert_eq!(error.0, CAPABILITY_BLOCKED);

        let approvals = state
            .store
            .list_bot_mcp_approvals(bot.id.clone(), 10)
            .await
            .unwrap();
        assert!(approvals.is_empty(), "a blocked call creates no approval");

        let audit = state
            .store
            .list_bot_mcp_audit(bot.id.clone(), 10)
            .await
            .unwrap();
        let denial = audit
            .iter()
            .find(|row| row.reason.contains(CAPABILITY_BLOCKED))
            .expect("the denial is audited");
        assert_eq!(denial.decision, "denied");
        assert_eq!(denial.run_id.as_deref(), Some("run-1"));
        assert!(
            denial.arguments_hash.is_some(),
            "the audit keeps the argument hash"
        );
    }

    /// Bots M029 acceptance 3: allow skips the card only for the executor's
    /// low-risk read allowlist. An MCP tool is not on it, so a third-leg call
    /// under allow still needs the single-use approval.
    #[tokio::test]
    async fn a_third_leg_call_under_allow_still_needs_the_one_time_approval() {
        let (_directory, state) = state().await;
        let bot = state.store.create_bot(None).await.unwrap();
        grant_tool(&state, &bot.id).await;
        state
            .store
            .set_bot_capability_policy_mode(
                bot.id.clone(),
                mcp_tool_capability("srv", "tool"),
                "allow".into(),
                2,
            )
            .await
            .unwrap();

        // The policy lets the call through; the ordinary approval flow still
        // creates the row, because the tool is third-leg.
        enforce_capability_policy(&state, &bot.id, "run-1", &tool(), &json!({}))
            .await
            .expect("allow does not refuse a third-leg call");
        let approval = state
            .store
            .request_bot_mcp_approval(eggui_store::BotMcpApprovalRequest {
                bot_id: bot.id.clone(),
                server_id: "srv".into(),
                tool_name: "tool".into(),
                metadata_hash: HASH.into(),
                arguments_json: "{}".into(),
                arguments_hash: format!("{:x}", Sha256::digest(b"{}")),
                run_id: "run-1".into(),
                now_ms: 3,
                expires_at_ms: 4,
            })
            .await
            .unwrap();
        assert_eq!(approval.tool_name, "tool");
        let pending = state
            .store
            .list_bot_mcp_approvals(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(pending.len(), 1, "a third-leg call under allow still asks");
    }
    #[test]
    fn capability_policy_complete_grant_mode_class_taint_matrix_is_fail_closed() {
        for granted in [false, true] {
            for mode in ["allow", "ask", "block"] {
                for low_risk in [false, true] {
                    for tainted in [false, true] {
                        let actual = resolve_call(granted, mode, low_risk, tainted);
                        let expected = if !granted || mode == "block" {
                            PolicyDecision::Blocked
                        } else if mode == "allow" && low_risk && !tainted {
                            PolicyDecision::SkipApproval
                        } else {
                            PolicyDecision::ApprovalRequired
                        };
                        assert_eq!(actual, expected, "{granted} {mode} {low_risk} {tainted}");
                    }
                }
            }
        }
    }
    #[test]
    fn capability_policy_delegated_mode_is_attenuated_by_root_policy_and_grant() {
        assert_eq!(
            resolve_delegated_call(true, true, "allow", "ask", true, false),
            PolicyDecision::ApprovalRequired
        );
        assert_eq!(
            resolve_delegated_call(true, true, "block", "allow", true, false),
            PolicyDecision::Blocked
        );
        assert_eq!(
            resolve_delegated_call(true, false, "allow", "allow", true, false),
            PolicyDecision::Blocked
        );
    }
}
