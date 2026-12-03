//! HTTP routes for Settings → Tools.
//!
//! `GET /api/v1/tools` lists the catalog with the owner's choice, the build
//! state and whether the tool reaches a new ordinary chat. `PATCH
//! /api/v1/tools/{id}` writes one `tool.<id>.enabled` row. `POST
//! /api/v1/tools/reset` deletes every per-tool row and leaves the coarse
//! switches alone. `/api/v1/settings` is unchanged.
//!
//! The page's "effective" column is a preview: an ordinary chat with a
//! configured search integration, no attachments and no workspace. It never
//! widens a hard rule; it only reports what such a chat would receive.

use axum::{
    Json,
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

use crate::{AppState, api_error};

use super::{ToolAvailability, ToolRow, ToolSet, ToolSettings, entry, valid_setting_id};

/// Facts for the effective-set preview. Only cheap reads: no Eggsearch probe,
/// no VM start and no conversation context.
async fn preview_facts(state: &AppState) -> ToolAvailability {
    let web_search_enabled = state.store.web_search_enabled().await.unwrap_or(true);
    let subagent_enabled = state
        .store
        .web_search_subagent_enabled()
        .await
        .unwrap_or(true);
    let memory_enabled = state.store.memory_enabled().await.unwrap_or(true);
    let scheduling_enabled = state.store.scheduled_tasks_enabled().await.unwrap_or(true)
        && state
            .store
            .scheduled_task_model_creation()
            .await
            .unwrap_or(true);
    let coding_enabled = state.store.coding_enabled().await.unwrap_or(true);
    // Integration M015: the MCP family is only effective when a server's tool
    // is approved and the kill switch is on. The preview never contacts a
    // server; it reads the approval rows only.
    let mcp_allowed =
        state.mcp.available() && state.mcp.kill_switch() && state.mcp.has_approved_tools().await;
    ToolAvailability {
        eggsearch_ready: state.eggsearch.is_some() && web_search_enabled,
        // Integration M017: the cached probe decides. The preview never
        // contacts the server, so an unprobed server reports the brief as
        // unavailable rather than guessing.
        knowledge_brief_ready: state.eggsearch.is_some()
            && web_search_enabled
            && state
                .eggsearch_readiness
                .lock()
                .await
                .capabilities
                .knowledge_brief,
        subagent_enabled: web_search_enabled && subagent_enabled,
        memory_allowed: memory_enabled,
        schedule_task_allowed: scheduling_enabled,
        coding_allowed: coding_enabled
            && state.coding_delegate.available()
            && state.coding.status().await.setup_state == "ready",
        mcp_allowed,
        // Integration M014: the page preview shows whether the master switch
        // and an installed browser would reach a new ordinary chat. It never
        // starts a browser.
        browser_ready: state.store.browser_enabled().await.unwrap_or(false)
            && crate::browser::launch::installed().is_some(),
        ..ToolAvailability::page_preview()
    }
}

async fn stored_settings(state: &AppState) -> ToolSettings {
    match state.store.tool_settings().await {
        Ok(stored) => ToolSettings::from_pairs(stored),
        Err(error) => {
            tracing::warn!(%error, "tool settings unavailable; using catalog defaults");
            ToolSettings::default()
        }
    }
}

fn payload(
    rows: Vec<ToolRow>,
    settings: &ToolSettings,
    mcp: serde_json::Value,
    surface: serde_json::Value,
) -> serde_json::Value {
    let effective = rows.iter().filter(|row| row.effective).count();
    json!({
        "tools": rows,
        "effective": effective,
        "overrides": settings.len(),
        "mcp": mcp,
        "surface": surface,
    })
}

/// Tools M005: the preview surface, measured with the same builder and
/// serializer a round uses, so the page reports the number a new chat would
/// actually send rather than a separate estimate that could drift from it.
fn preview_surface(set: &ToolSet) -> serde_json::Value {
    // Tools M007: a new chat sends its core set, so that is what the page
    // measures — the same filter a round applies, not a separate estimate.
    let definitions = crate::round_advertised_definitions(
        &crate::run_tool_definitions_with(set).unwrap_or_default(),
        Some(&set.core_wires()),
    );
    json!({
        "definition_bytes": crate::tools::serialized_definition_bytes(&definitions),
        "soft_bytes": crate::tools::TOOL_SURFACE_SOFT_BUDGET_BYTES,
        "hard_bytes": eggui_integrations::openai::MAX_TOOL_SURFACE_BYTES,
    })
}

async fn page_payload(state: &AppState) -> Response {
    let settings = stored_settings(state).await;
    let set = ToolSet::resolve(&preview_facts(state).await, &settings);
    let mcp = crate::mcp::routes::servers_payload(state).await;
    let surface = preview_surface(&set);
    Json(payload(set.rows(&settings), &settings, mcp, surface)).into_response()
}

/// `GET /api/v1/tools`
pub async fn list_tools(State(state): State<AppState>) -> Response {
    page_payload(&state).await
}

#[derive(Deserialize)]
pub struct ToolPatch {
    pub enabled: bool,
}

/// `PATCH /api/v1/tools/{id}`
pub async fn patch_tool(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<ToolPatch>,
) -> Response {
    if !valid_setting_id(&id) {
        return api_error(
            StatusCode::BAD_REQUEST,
            "tool_id_invalid",
            "A tool id must be 1 to 64 lowercase letters, digits or underscores.",
        );
    }
    let Some(spec) = entry(&id) else {
        return api_error(
            StatusCode::NOT_FOUND,
            "tool_unknown",
            "No tool has that id.",
        );
    };
    // A tool whose milestone has not landed cannot be turned on. Turning it off
    // is harmless and is accepted so an owner can pin the default.
    if input.enabled && !spec.build_state().available() {
        return api_error(
            StatusCode::CONFLICT,
            "tool_unavailable",
            spec.build_state()
                .reason()
                .unwrap_or("This tool is not available in this build."),
        );
    }
    if let Err(error) = state
        .store
        .set_tool_setting(id.clone(), input.enabled)
        .await
    {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "store_error",
            &error.to_string(),
        );
    }
    let settings = stored_settings(&state).await;
    let set = ToolSet::resolve(&preview_facts(&state).await, &settings);
    match set.rows(&settings).into_iter().find(|row| row.id == id) {
        Some(row) => Json(row).into_response(),
        None => api_error(
            StatusCode::NOT_FOUND,
            "tool_unknown",
            "No tool has that id.",
        ),
    }
}

/// `POST /api/v1/tools/reset`
pub async fn reset_tools(State(state): State<AppState>) -> Response {
    if let Err(error) = state.store.reset_tool_settings().await {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "store_error",
            &error.to_string(),
        );
    }
    page_payload(&state).await
}
