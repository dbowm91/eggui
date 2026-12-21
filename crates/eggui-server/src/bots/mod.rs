//! Bot lifecycle, budgets, wakes, memory and checks.
//!
//! Creation is owner-initiated and persists the bot with its conversation,
//! project and onboarding message. Mutations signal the existing SSE stream;
//! the bot list remains the reconnect source of truth.

use axum::{
    Json,
    body::Bytes,
    extract::{Path as AxumPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_store::{BotBudgetPatch, BotModelBinding, BotRecord};
use serde::{Deserialize, Deserializer};

use eggui_core::client_api_dtos as client_dto;
use std::collections::HashMap;

use crate::coding::WorkspaceError;
use crate::locks::RecoverPoison as _;
use crate::{AppState, api_error, now_ms, store_error};

pub(crate) mod brief;
pub(crate) mod budget;
pub(crate) mod checks;
pub(crate) mod compaction;
pub(crate) mod context;
pub(crate) mod dream;
pub(crate) mod mcp;
pub(crate) mod memory_harness;
pub(crate) mod memory_harness_development;
pub(crate) mod policy;
pub(crate) mod program;
pub(crate) mod program_run;
pub(crate) mod summary_model;
#[cfg(test)]
pub(crate) mod test_support;
pub(crate) mod wakes;

pub(crate) use budget::LocalDay;

/// Bots M009: the five-minute bot maintenance pass. It runs from the one
/// scheduler loop on its own cadence and owns the three jobs that used to share
/// the six-hour maintenance: lease reclamation (the watchdog), the compaction
/// check, and the dream due check.
///
/// Order matters. The watchdog settles expired leases before anything reads the
/// queue, and the dream check runs after compaction so a summary installed by
/// this pass is already newer than `last_dream_at_ms` and makes the dream due in
/// the same pass — "dream after compaction" without waiting for the floor.
pub(crate) async fn maintain(state: &AppState) {
    // Expired approvals have no execution value; scrub their retained arguments
    // even if the owner never opens the bot settings panel again.
    let _ = state.store.expire_bot_mcp_approvals(None, now_ms()).await;
    wakes::watchdog(state).await;
    let now = now_ms();
    let _ = state.store.prune_run_tool_evidence(now, 500).await;
    let _ = state.store.prune_bot_questions(now, 500).await;
    let _ = state.store.retry_compaction_extraction_spans(20).await;
    compaction::run(state).await;
    dream::schedule_due(state).await;
    // Bots M011: deterministic checks run after the dream pass, at most two per
    // pass, and pocket their wake in the same queue as every other trigger.
    checks::run_due(state).await;
    // Memory M016: one bounded rollup/quota pass per active bot. It demotes,
    // never deletes, and a failure is recorded by the store without failing
    // the rest of the maintenance pass.
    if let Ok(bots) = state.store.list_bots().await {
        for bot in bots.into_iter().filter(|bot| bot.state == "active") {
            let _ = state
                .store
                .run_bot_memory_maintenance(bot.id.clone(), now_ms())
                .await;
            memory_harness_development::maintain(state, &bot).await;
        }
    }
    // Bots M023: repair active delegated work that has no live or queued wake.
    // The store performs the work/open-wake/episode checks in one transaction.
    let now = now_ms();
    let zone = budget::LocalDay::for_state(state).await;
    let (day_start_ms, day_end_ms) = zone.day_bounds_ms(now);
    let mut enqueued = false;
    if let Ok(bots) = state.store.list_bots().await {
        for bot in bots.into_iter().filter(|bot| bot.state == "active") {
            let budget_available = budget::current_budget(state, &bot.id, now)
                .await
                .is_some_and(|budget| budget.remaining_today > 0 && !budget.budget_paused);
            if matches!(
                state
                    .store
                    .enqueue_stalled_bot_wake(
                        bot.id,
                        now,
                        day_start_ms,
                        day_end_ms,
                        budget_available,
                    )
                    .await,
                Ok(Some(_))
            ) {
                enqueued = true;
            }
        }
    }
    if enqueued {
        state.workspace_notify.notify_waiters();
    }
}

fn bot_not_found() -> Response {
    api_error(
        StatusCode::NOT_FOUND,
        "bot_not_found",
        eggui_store::BOT_NOT_FOUND,
    )
}

/// Map the store's fixed messages to the binding HTTP codes. Messages are
/// already owner-facing plain sentences and never contain SQL text.
fn bot_error(error: eggui_store::StoreError) -> Response {
    let (status, code) = match error.0.as_str() {
        eggui_store::BOT_NOT_FOUND => (StatusCode::NOT_FOUND, "bot_not_found"),
        eggui_store::BOT_LIMIT_REACHED => (StatusCode::CONFLICT, "bot_limit_reached"),
        eggui_store::BOT_NAME_TAKEN => (StatusCode::CONFLICT, "bot_name_taken"),
        eggui_store::BOT_NAME_INVALID => (StatusCode::BAD_REQUEST, "invalid_bot_name"),
        eggui_store::BOT_NOT_ACTIVE => (StatusCode::CONFLICT, "bot_not_active"),
        eggui_store::BOT_NOT_PAUSED => (StatusCode::CONFLICT, "bot_not_paused"),
        eggui_store::BOT_NOT_RETIRED => (StatusCode::CONFLICT, "bot_not_retired"),
        eggui_store::BOT_ICON_INVALID => (StatusCode::BAD_REQUEST, "invalid_bot_icon"),
        eggui_store::BOT_COLOR_INVALID => (StatusCode::BAD_REQUEST, "invalid_bot_color"),
        eggui_store::BOT_INSTRUCTIONS_INVALID => {
            (StatusCode::BAD_REQUEST, "invalid_bot_instructions")
        }
        eggui_store::BOT_PAUSE_REASON_INVALID => (StatusCode::BAD_REQUEST, "invalid_pause_reason"),
        eggui_store::BOT_BUDGET_INVALID => (StatusCode::BAD_REQUEST, "invalid_budget"),
        eggui_store::BOT_WAKE_LIMIT => (StatusCode::CONFLICT, "bot_wake_limit"),
        eggui_store::BOT_WAKE_NOT_FOUND => (StatusCode::NOT_FOUND, "bot_wake_not_found"),
        eggui_store::BOT_WAKE_REASON_INVALID => (StatusCode::BAD_REQUEST, "invalid_reason"),
        eggui_store::BOT_WAKE_TRIGGER_INVALID => (StatusCode::BAD_REQUEST, "invalid_trigger"),
        eggui_store::BOT_WAKE_STATE_INVALID => (StatusCode::BAD_REQUEST, "invalid_wake_state"),
        eggui_store::BOT_CONTINUITY_INVALID => (StatusCode::BAD_REQUEST, "invalid_continuity"),
        eggui_store::BOT_DREAM_HOUR_INVALID => (StatusCode::BAD_REQUEST, "invalid_dream_hour"),
        eggui_store::BOT_WAKE_CAP_INVALID => (StatusCode::BAD_REQUEST, "invalid_wake_cap"),
        eggui_store::BOT_MODEL_BINDING_INVALID | eggui_store::BOT_MODEL_ID_INVALID => {
            (StatusCode::BAD_REQUEST, "invalid_model_binding")
        }
        // Bots M011: a check is a script, its schedule and its run history.
        eggui_store::BOT_CHECK_NOT_FOUND | eggui_store::BOT_CHECK_RUN_NOT_FOUND => {
            (StatusCode::NOT_FOUND, "bot_check_not_found")
        }
        eggui_store::BOT_CHECK_NAME_TAKEN
        | eggui_store::BOT_CHECK_NAME_INVALID
        | eggui_store::BOT_CHECK_INTERVAL_INVALID
        | eggui_store::BOT_CHECK_CONDITION_INVALID
        | eggui_store::BOT_CHECK_STATE_INVALID
        | eggui_store::BOT_CHECK_SCRIPT_PATH_INVALID
        | eggui_store::BOT_CHECK_RUN_OUTCOME_INVALID => {
            (StatusCode::BAD_REQUEST, "invalid_bot_check")
        }
        eggui_store::BOT_CHECK_RUN_IN_FLIGHT => (StatusCode::CONFLICT, "bot_check_busy"),
        _ => return store_error(),
    };
    api_error(status, code, &error.0)
}

fn changed(state: &AppState) {
    state.workspace_notify.notify_waiters();
}

/// Fill the budget fields that depend on the owner's local calendar day. Every
/// bot response goes through one of these two helpers so a list row and a
/// single row can never disagree.
async fn decorated(state: &AppState, mut bot: BotRecord) -> BotRecord {
    let now = now_ms();
    if let Some(budget) = budget::current_budget(state, &bot.id, now).await {
        bot.daily_token_budget = budget.daily_token_budget;
        bot.temp_budget_extra = budget.temp_budget_extra;
        bot.temp_budget_until_ms = budget.temp_budget_until_ms;
        bot.budget_paused = budget.budget_paused;
        bot.usage_today = budget.used_today;
        bot.allowance_today = budget.allowance_today;
        bot.remaining_today = budget.remaining_today;
    }
    let zone = LocalDay::for_state(state).await;
    let day = zone.day_key(now);
    bot.unmetered_today = state
        .store
        .bot_unmetered_calls(bot.id.clone(), day.clone())
        .await
        .unwrap_or(0);
    let memory_work = state
        .store
        .bot_memory_work(bot.id.clone(), day)
        .await
        .unwrap_or_default();
    bot.memory_work_tokens_today = memory_work.charged_tokens();
    bot.memory_work_calls_today = memory_work.calls;
    let (start, end) = zone.day_bounds_ms(now);
    bot.wakes_today = state
        .store
        .count_bot_wakes_created_between(bot.id.clone(), start, end)
        .await
        .unwrap_or(0);
    if let Some(code) = connection_failures(state).await.get(&bot.id) {
        bot.connection_problem = true;
        bot.connection_error = Some(code.clone());
    }
    bot.running_work = has_running_work(state, &bot).await;
    bot.pending_question = has_pending_question(state, &bot);
    bot
}

/// True when the bot asked the owner a question and is still waiting. The
/// sidebar marks the bot so the question is findable from anywhere.
fn has_pending_question(state: &AppState, bot: &BotRecord) -> bool {
    !state
        .questions
        .for_conversation(&bot.conversation_id)
        .is_empty()
}

/// True when the bot has work in flight: a wake, or a scheduled task run in
/// its conversation. The sidebar offers to stop it.
async fn has_running_work(state: &AppState, bot: &BotRecord) -> bool {
    if bot.wake_running {
        return true;
    }
    state
        .store
        .active_run_for_conversation(bot.conversation_id.clone())
        .await
        .ok()
        .flatten()
        .is_some()
}

/// The bots whose newest wake failed on its provider connection, with the
/// provider error code. The sidebar shows a warning symbol for these.
async fn connection_failures(state: &AppState) -> HashMap<String, String> {
    state
        .store
        .bots_with_provider_failures()
        .await
        .unwrap_or_default()
        .into_iter()
        .collect()
}

async fn decorated_many(state: &AppState, bots: Vec<BotRecord>) -> Vec<BotRecord> {
    let now = now_ms();
    let zone = LocalDay::for_state(state).await;
    let day = zone.day_key(now);
    let usage = state
        .store
        .bot_usage_today_by_bot(day.clone())
        .await
        .unwrap_or_default();
    let unmetered = state
        .store
        .bot_unmetered_calls_by_bot(day.clone())
        .await
        .unwrap_or_default();
    let memory_work = state
        .store
        .bot_memory_work_by_bot(day)
        .await
        .unwrap_or_default();
    let (start, end) = zone.day_bounds_ms(now);
    let wakes = state
        .store
        .bot_wake_counts_by_bot(start, end)
        .await
        .unwrap_or_default();
    let failures = connection_failures(state).await;
    bots.into_iter()
        .map(|mut bot| {
            bot.usage_today = usage.get(&bot.id).copied().unwrap_or(0);
            bot.unmetered_today = unmetered.get(&bot.id).copied().unwrap_or(0);
            let work = memory_work.get(&bot.id).copied().unwrap_or_default();
            bot.memory_work_tokens_today = work.charged_tokens();
            bot.memory_work_calls_today = work.calls;
            bot.allowance_today = bot.allowance_at(now);
            bot.remaining_today = (bot.allowance_today - bot.usage_today).max(0);
            bot.wakes_today = wakes.get(&bot.id).copied().unwrap_or(0);
            if let Some(code) = failures.get(&bot.id) {
                bot.connection_problem = true;
                bot.connection_error = Some(code.clone());
            }
            bot
        })
        .collect()
}

/// Fill the derived fields that need one lookup per bot.
async fn with_derived_work(state: &AppState, mut bots: Vec<BotRecord>) -> Vec<BotRecord> {
    for bot in bots.iter_mut() {
        bot.running_work = has_running_work(state, bot).await;
        bot.pending_question = has_pending_question(state, bot);
    }
    bots
}

fn invalid_budget() -> Response {
    api_error(
        StatusCode::BAD_REQUEST,
        "invalid_budget",
        eggui_store::BOT_BUDGET_INVALID,
    )
}

#[derive(Deserialize, Default)]
struct CreateBotRequest {
    #[serde(default)]
    name: Option<String>,
}

/// `GET /api/v1/bots` — active, then paused, then retired.
pub(crate) async fn list_bots(state: AppState) -> Response {
    match state.store.list_bots().await {
        Ok(bots) => {
            let bots = decorated_many(&state, bots).await;
            Json(with_derived_work(&state, bots).await).into_response()
        }
        Err(_) => store_error(),
    }
}

/// `POST /api/v1/bots` — accepts an empty body, `{}`, or `{"name": "..."}`.
pub(crate) async fn create_bot(state: AppState, body: Bytes) -> Response {
    let name = if body.is_empty() {
        None
    } else {
        match serde_json::from_slice::<CreateBotRequest>(&body) {
            Ok(input) => input.name,
            Err(_) => {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "Send a JSON object with an optional name.",
                );
            }
        }
    };
    match state.store.create_bot(name).await {
        Ok(bot) => {
            changed(&state);
            (StatusCode::CREATED, Json(decorated(&state, bot).await)).into_response()
        }
        Err(error) => bot_error(error),
    }
}

/// `GET /api/v1/bots/{id}`
pub(crate) async fn get_bot(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.store.get_bot(id).await {
        Ok(Some(bot)) => Json(decorated(&state, bot).await).into_response(),
        Ok(None) => bot_not_found(),
        Err(_) => store_error(),
    }
}

/// Distinguishes an absent field (`None`) from an explicit JSON `null`
/// (`Some(None)`) so `instructions` can be cleared through the nullable shape
/// `BotRecord` exposes.
fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize, Default)]
pub(crate) struct PatchBotRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub instructions: Option<Option<String>>,
    #[serde(default)]
    pub daily_token_budget: Option<i64>,
    #[serde(default)]
    pub temp_budget_extra: Option<i64>,
    /// Bots M004: the local hour of the daily dream, 0..=23.
    #[serde(default)]
    pub dream_hour: Option<i64>,
    /// Wake pacing: the owner may lower the daily wake ceiling to 1..=288.
    #[serde(default)]
    pub wake_cap_per_day: Option<i64>,
    /// Bots M015: strict integer switch for owner-global reference context.
    #[serde(default)]
    pub owner_context_enabled: Option<i64>,
    /// Bots M010: the explicit model binding a wake uses. Three-state like
    /// `instructions`: absent leaves the pair alone, JSON `null` clears both
    /// columns, and a string writes the pair. A half pair is refused before
    /// any store call.
    #[serde(default, deserialize_with = "double_option")]
    pub model_connection_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub model_id: Option<Option<String>>,
}

/// `PATCH /api/v1/bots/{id}`
pub(crate) async fn patch_bot(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<PatchBotRequest>,
) -> Response {
    if input.name.is_none()
        && input.icon.is_none()
        && input.color.is_none()
        && input.instructions.is_none()
        && input.daily_token_budget.is_none()
        && input.temp_budget_extra.is_none()
        && input.dream_hour.is_none()
        && input.wake_cap_per_day.is_none()
        && input.owner_context_enabled.is_none()
        && input.model_connection_id.is_none()
        && input.model_id.is_none()
    {
        return api_error(
            StatusCode::BAD_REQUEST,
            "empty_bot_patch",
            "Provide name, icon, color, instructions, daily_token_budget, temp_budget_extra, dream_hour, wake_cap_per_day, owner_context_enabled, model_connection_id, and/or model_id to update.",
        );
    }
    if input
        .dream_hour
        .is_some_and(|hour| !(0..=23).contains(&hour))
    {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_dream_hour",
            eggui_store::BOT_DREAM_HOUR_INVALID,
        );
    }
    if input
        .owner_context_enabled
        .is_some_and(|value| !(0..=1).contains(&value))
    {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_owner_context_enabled",
            "owner_context_enabled must be 0 or 1.",
        );
    }
    if let Some(value) = input.daily_token_budget
        && budget::validate_bot_budget(value).is_err()
    {
        return invalid_budget();
    }
    if let Some(value) = input.temp_budget_extra
        && budget::validate_bot_budget(value).is_err()
    {
        return invalid_budget();
    }
    // Wake pacing: the ceiling is a safety rail, not the cost control, so it
    // is owner-settable but bounded by what the five-minute floor can deliver.
    if let Some(value) = input.wake_cap_per_day
        && eggui_store::validate_bot_wake_cap(value).is_err()
    {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_wake_cap",
            eggui_store::BOT_WAKE_CAP_INVALID,
        );
    }
    // Bots M010: the model pair is explicit and moves as one. Either both
    // fields are strings, both are null (clear), or neither is present (leave
    // the binding untouched); anything else is a half binding. An unknown
    // connection is refused, but the model id need not appear in a live
    // discovery list so an offline owner can still pin a known id.
    let binding = match (input.model_connection_id, input.model_id) {
        (None, None) => None,
        (Some(None), Some(None)) => Some(None),
        (Some(Some(connection_id)), Some(Some(model_id))) => {
            let connection_id = connection_id.trim().to_owned();
            let model_id = model_id.trim().to_owned();
            if connection_id.is_empty() {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_model_binding",
                    eggui_store::BOT_MODEL_BINDING_INVALID,
                );
            }
            if model_id.is_empty() || model_id.chars().count() > eggui_store::MAX_BOT_MODEL_ID_CHARS
            {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_model_binding",
                    eggui_store::BOT_MODEL_ID_INVALID,
                );
            }
            if state.providers.connection(&connection_id).await.is_none() {
                return api_error(
                    StatusCode::NOT_FOUND,
                    "connection_not_found",
                    "That provider connection was not found.",
                );
            }
            Some(Some(BotModelBinding {
                model_connection_id: connection_id,
                model_id,
            }))
        }
        _ => {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_model_binding",
                eggui_store::BOT_MODEL_BINDING_INVALID,
            );
        }
    };
    // Bots M007: a patched temporary increase always carries an expiry, so no
    // route can widen a budget permanently. A positive value expires at the
    // next local midnight; zero clears both the extra and the expiry.
    // `POST /temp-increase` keeps its own path.
    let (temp_budget_extra, temp_budget_until_ms) = match input.temp_budget_extra {
        Some(0) => (Some(0), Some(None)),
        Some(extra) => {
            let now = now_ms();
            let until_ms = LocalDay::for_state(&state).await.next_midnight_ms(now);
            (Some(extra), Some(Some(until_ms)))
        }
        None => (None, None),
    };
    let budget_patch = BotBudgetPatch {
        daily_token_budget: input.daily_token_budget,
        temp_budget_extra,
        temp_budget_until_ms,
    };
    match state
        .store
        .update_bot(
            id,
            input.name,
            input.icon,
            input.color,
            input.instructions,
            binding,
            budget_patch,
            input.dream_hour,
            input.wake_cap_per_day,
            input.owner_context_enabled.map(|value| value == 1),
        )
        .await
    {
        Ok(Some(mut bot)) => {
            if budget_patch.daily_token_budget.is_some() || budget_patch.temp_budget_extra.is_some()
            {
                budget::resume_if_budget_available(&state, &bot).await;
                if let Ok(Some(refreshed)) = state.store.get_bot(bot.id.clone()).await {
                    bot = refreshed;
                }
            }
            changed(&state);
            Json(decorated(&state, bot).await).into_response()
        }
        Ok(None) => bot_not_found(),
        Err(error) => bot_error(error),
    }
}

#[derive(Deserialize, Default)]
struct PauseBotRequest {
    #[serde(default)]
    reason: Option<String>,
}

/// `POST /api/v1/bots/{id}/pause` — body optional `{"reason": "..."}`.
pub(crate) async fn pause_bot(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let reason = if body.is_empty() {
        None
    } else {
        match serde_json::from_slice::<PauseBotRequest>(&body) {
            Ok(input) => input.reason,
            Err(_) => {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "Send a JSON object with an optional reason.",
                );
            }
        }
    };
    match state.store.pause_bot(id, reason).await {
        Ok(bot) => {
            changed(&state);
            Json(decorated(&state, bot).await).into_response()
        }
        Err(error) => bot_error(error),
    }
}

/// `POST /api/v1/bots/{id}/stop`
///
/// Stop whatever the bot is running right now. A bot works through wakes and
/// through the scheduled tasks its own conversations own, and both are runs,
/// so one action discontinues the current one. The bot itself is kept:
/// stopping work is not retiring the bot.
pub(crate) async fn stop_bot(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    let bot = match state.store.get_bot(id.clone()).await {
        Ok(Some(bot)) => bot,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                "bot_not_found",
                "That bot no longer exists.",
            );
        }
        Err(_) => return store_error(),
    };
    let run = match state
        .store
        .active_run_for_conversation(bot.conversation_id.clone())
        .await
    {
        Ok(Some(run)) => run,
        Ok(None) => {
            return api_error(
                StatusCode::CONFLICT,
                "bot_not_running",
                "That bot is not running anything right now.",
            );
        }
        Err(_) => return store_error(),
    };
    match state.store.cancel_run(run.id.clone()).await {
        Ok(_) => {
            if let Some(cancel) = state
                .cancellations
                .lock()
                .recover("run cancellation map")
                .get(&run.id)
            {
                let _ = cancel.send(true);
            }
            // Questions M001: the stopped run releases the question it was
            // waiting on.
            state.questions.cancel_run(&run.id);
            wakes::finish_for_run(&state, &run.id, &eggui_core::GenerationEventKind::Cancelled)
                .await;
            changed(&state);
            match state.store.get_bot(id).await {
                Ok(Some(bot)) => Json(decorated(&state, bot).await).into_response(),
                _ => store_error(),
            }
        }
        Err(error) => bot_error(error),
    }
}

/// `POST /api/v1/bots/{id}/resume`
pub(crate) async fn resume_bot(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.store.resume_bot(id).await {
        Ok(mut bot) => {
            // Resuming with allowance available clears a leftover system
            // pause; without allowance the flag stays so the next check is
            // honest.
            budget::resume_if_budget_available(&state, &bot).await;
            if let Ok(Some(refreshed)) = state.store.get_bot(bot.id.clone()).await {
                bot = refreshed;
            }
            changed(&state);
            Json(decorated(&state, bot).await).into_response()
        }
        Err(error) => bot_error(error),
    }
}

/// `POST /api/v1/bots/{id}/retire` — idempotent.
pub(crate) async fn retire_bot(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    let bot_gate = state.mcp.bot_execution_gate(&id).await;
    let _execution_guard = bot_gate.write().await;
    match state.store.retire_bot(id).await {
        Ok(bot) => {
            let _ = state
                .store
                .revoke_pending_bot_mcp_approvals(bot.id.clone(), now_ms(), "bot_retired".into())
                .await;
            changed(&state);
            Json(decorated(&state, bot).await).into_response()
        }
        Err(error) => bot_error(error),
    }
}

/// `POST /api/v1/bots/{id}/re-enlist`
pub(crate) async fn reenlist_bot(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.store.reenlist_bot(id).await {
        Ok(bot) => {
            changed(&state);
            Json(decorated(&state, bot).await).into_response()
        }
        Err(error) => bot_error(error),
    }
}

#[derive(Deserialize, Default)]
struct TempIncreaseRequest {
    #[serde(default)]
    extra: Option<i64>,
}

/// `POST /api/v1/bots/{id}/temp-increase` — body `{"extra": <tokens>}`.
///
/// The increase applies until the next local midnight from the moment it is
/// applied; it is a timestamp, never a timer. A retired bot refuses the change
/// and an owner-paused bot stores it for when the owner resumes.
pub(crate) async fn temp_increase(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let extra = if body.is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Send a JSON object with an extra token amount.",
        );
    } else {
        match serde_json::from_slice::<TempIncreaseRequest>(&body) {
            Ok(input) => match input.extra {
                Some(extra) => extra,
                None => {
                    return api_error(
                        StatusCode::BAD_REQUEST,
                        "invalid_request",
                        "Send a JSON object with an extra token amount.",
                    );
                }
            },
            Err(_) => {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "Send a JSON object with an extra token amount.",
                );
            }
        }
    };
    if budget::validate_bot_budget(extra).is_err() {
        return invalid_budget();
    }
    let now = now_ms();
    let until_ms = LocalDay::for_state(&state).await.next_midnight_ms(now);
    let mut bot = match state.store.set_bot_temp_increase(id, extra, until_ms).await {
        Ok(bot) => bot,
        Err(error) => return bot_error(error),
    };
    budget::resume_if_budget_available(&state, &bot).await;
    if let Ok(Some(refreshed)) = state.store.get_bot(bot.id.clone()).await {
        bot = refreshed;
    }
    changed(&state);
    Json(decorated(&state, bot).await).into_response()
}

#[derive(Deserialize, Default)]
struct WakeBotRequest {
    #[serde(default)]
    reason: Option<String>,
}

/// `POST /api/v1/bots/{id}/wake` — body optional `{"reason": "..."}`.
///
/// A manual wake coalesces into the bot's open wake and returns that merged
/// record. It never starts a run itself; the scheduler claims it on the next
/// tick, so two owner actions cannot start two runs.
pub(crate) async fn wake_bot(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let reason = if body.is_empty() {
        None
    } else {
        match serde_json::from_slice::<WakeBotRequest>(&body) {
            Ok(input) => input.reason,
            Err(_) => {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "Send a JSON object with an optional reason.",
                );
            }
        }
    };
    let bot = match state.store.get_bot(id).await {
        Ok(Some(bot)) => bot,
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    };
    if bot.state != "active" {
        return api_error(
            StatusCode::CONFLICT,
            "bot_not_active",
            eggui_store::BOT_NOT_ACTIVE,
        );
    }
    let now = now_ms();
    if budget::current_budget(&state, &bot.id, now)
        .await
        .is_some_and(|budget| budget.remaining_today <= 0 || budget.budget_paused)
    {
        return api_error(
            StatusCode::CONFLICT,
            "bot_budget_exhausted",
            eggui_store::BOT_BUDGET_EXHAUSTED,
        );
    }
    let reason = reason
        .unwrap_or_else(|| "Manual wake requested by the owner.".into())
        .trim()
        .chars()
        .take(eggui_store::MAX_BOT_WAKE_REASON_CHARS)
        .collect::<String>();
    if reason.is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_reason",
            eggui_store::BOT_WAKE_REASON_INVALID,
        );
    }
    let zone = LocalDay::for_state(&state).await;
    let (start, end) = zone.day_bounds_ms(now);
    match state
        .store
        .enqueue_bot_wake(bot.id, "manual".into(), reason, now, start, end)
        .await
    {
        Ok(wake) => {
            // H009: the wake is due work, so the tasks loop has to visit this
            // account for it instead of waiting out the 60 s safety cadence.
            state.reschedule_tasks().await;
            changed(&state);
            (StatusCode::ACCEPTED, Json(wake)).into_response()
        }
        Err(error) => bot_error(error),
    }
}

/// Bots M008: `?branch_id=` selects the branch whose summary and tail the
/// preview composes. An absent or stale branch falls back to the selected one.
///
/// Bots M012 adds `profile=chat|wake` (the wake composition carries the
/// outcomes section and retrieves against the reason), `reason` for that wake
/// composition, and `pending_message_id` so the chat preview can exclude the
/// message it will send while still retrieving with it.
#[derive(Deserialize, Default)]
pub(crate) struct ContextPreviewQuery {
    #[serde(default)]
    pub branch_id: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub pending_message_id: Option<String>,
}

/// The bound on a preview reason. It is truncated with a marker, never refused:
/// a preview is a read-only inspection, not a write.
const PREVIEW_REASON_CHARS: usize = 2_000;

/// `GET /api/v1/bots/{id}/context-preview?branch_id=` — the composed context the
/// next owner turn receives, as structured sections. It calls the same builder
/// the run uses and stores nothing: no message, no prompt archive, no run.
pub(crate) async fn context_preview(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<ContextPreviewQuery>,
) -> Response {
    let bot = match state.store.get_bot(id).await {
        Ok(Some(bot)) => bot,
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    };
    let branch = query
        .branch_id
        .as_deref()
        .map(str::trim)
        .filter(|branch| !branch.is_empty());
    let profile = match query.profile.as_deref().map(str::trim) {
        None | Some("") | Some("chat") => context::ContextProfile::Chat,
        Some("wake") => context::ContextProfile::Wake,
        Some(_) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_profile",
                "The context profile must be `chat` or `wake`.",
            );
        }
    };
    let wake = profile == context::ContextProfile::Wake;
    let reason = brief::truncate_chars(
        query.reason.as_deref().map(str::trim).unwrap_or_default(),
        PREVIEW_REASON_CHARS,
    );
    let recall = wake.then(|| context::WakeRecall {
        trigger: String::new(),
        reason,
    });
    // The wake composition carries the outcomes section, so the preview loads
    // the same terminal wakes a real wake would see.
    let outcomes = if wake {
        let recent = state
            .store
            .list_bot_wakes(bot.id.clone(), 12)
            .await
            .unwrap_or_default();
        brief::outcome_lines(&state, &recent).await
    } else {
        Vec::new()
    };
    let pending = query
        .pending_message_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .filter(|_| !wake);
    let composed = context::build_bot_context(
        &state.store,
        &bot,
        &bot.conversation_id,
        branch,
        profile,
        context::ContextInputs {
            pending_message_id: pending,
            recall: recall.as_ref(),
            outcomes: &outcomes,
        },
    )
    .await;
    // Memory M024: the preview is served through the client-contract DTO, so
    // a section the composition can render is always a section the contract
    // names. The route cannot emit a name the client cannot type.
    let preview = client_dto::BotContextPreview {
        bot_id: bot.id,
        context_profile: if wake {
            client_dto::BotContextPreviewContextProfile::Wake
        } else {
            client_dto::BotContextPreviewContextProfile::Chat
        },
        total_bytes: composed.rendered.len() as f64,
        budget_bytes: composed.budget_bytes as f64,
        sections: composed
            .sections
            .iter()
            .map(|section| client_dto::BotContextSection {
                section: section.section,
                bytes: section.bytes as f64,
                cap_bytes: section.cap_bytes as f64,
                truncated: section.truncated,
                detail: section.detail.clone(),
            })
            .collect(),
        summary_version: composed.summary_version.map(|version| version as f64),
        continuity_version: composed.continuity_version as f64,
        memory_items: composed
            .memory_items
            .iter()
            .map(|item| client_dto::BotContextPreviewMemoryItemsItem {
                id: item.id.clone(),
                title: item.title.clone(),
                kind: item.kind.clone(),
                channel: item.channel,
            })
            .collect(),
        tail_messages: composed.tail_messages as f64,
    };
    Json(preview).into_response()
}

/// `GET /api/v1/bots/{id}/continuity` — the installed note, the dream schedule
/// and the rolling-summary diagnostics. The note itself never appears in the
/// bot conversation.
pub(crate) async fn bot_continuity(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    let bot = match state.store.get_bot(id).await {
        Ok(Some(bot)) => bot,
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    };
    let memory = match state.store.bot_memory_state(bot.id.clone()).await {
        Ok(Some(memory)) => memory,
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    };
    Json(serde_json::json!({
        "bot_id": bot.id,
        "continuity": memory.continuity,
        "continuity_version": memory.continuity_version,
        "previous_continuity": memory.previous_continuity,
        "previous_continuity_at_ms": memory.previous_continuity_at_ms,
        "continuity_refusals": memory.continuity_refusals,
        "last_dream_at_ms": memory.last_dream_at_ms,
        "dream_hour": memory.dream_hour,
        "summary_version": bot.summary_version,
        "summary_updated_at_ms": bot.summary_updated_at_ms,
        "summary_through_message_id": bot.summary_through_message_id,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
pub(crate) struct MemoryEpisodesQuery {
    #[serde(default)]
    pub retention: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

fn memory_episodes_limit(limit: Option<usize>) -> usize {
    limit.unwrap_or(50).clamp(1, 200)
}

fn memory_episode_dto(
    episode: eggui_store::BotMemoryEpisodeRecord,
) -> client_dto::BotMemoryEpisode {
    client_dto::BotMemoryEpisode {
        id: episode.id,
        title: episode.title,
        summary: episode.summary,
        source: episode.source,
        retention_class: episode.retention_class,
        started_at_ms: episode.started_at_ms as f64,
        ended_at_ms: episode.ended_at_ms as f64,
    }
}

/// `GET /api/v1/bots/{id}/memory-episodes?retention=all|hot|warm|cold|archive`
pub(crate) async fn bot_memory_episodes_route(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<MemoryEpisodesQuery>,
) -> Response {
    let retention = match query.retention.as_deref() {
        None | Some("") | Some("all") => None,
        Some("hot" | "warm" | "cold" | "archive") => query.retention.clone(),
        Some(_) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_retention",
                "retention must be all, hot, warm, cold or archive.",
            );
        }
    };
    let limit = memory_episodes_limit(query.limit);
    match state.store.get_bot(id.clone()).await {
        Ok(Some(_)) => {}
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    }
    let episodes = match state
        .store
        .bot_memory_episodes(id.clone(), retention, limit)
        .await
    {
        Ok(episodes) => episodes,
        Err(_) => return store_error(),
    };
    let (counts, node_counts) = match state.store.bot_memory_retention_counts(id).await {
        Ok(counts) => counts,
        Err(_) => return store_error(),
    };
    Json(client_dto::BotMemoryEpisodesResponse {
        episodes: episodes.into_iter().map(memory_episode_dto).collect(),
        counts: counts
            .into_iter()
            .map(|(class, count)| (class, count as f64))
            .collect(),
        node_counts: node_counts
            .into_iter()
            .map(|(class, count)| (class, count as f64))
            .collect(),
    })
    .into_response()
}

/// `GET /api/v1/bots/{id}/memory-policy` — quotas and retention for one bot.
pub(crate) async fn bot_memory_policy_route(
    state: AppState,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.store.get_bot(id.clone()).await {
        Ok(Some(_)) => {}
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    }
    let policy = match state.store.bot_memory_policy(id.clone()).await {
        Ok(policy) => policy,
        Err(_) => return store_error(),
    };
    let last_maintenance = match state.store.bot_memory_maintenance_outcome(id).await {
        Ok(outcome) => outcome,
        Err(_) => return store_error(),
    };
    Json(eggui_core::client_api_dtos::BotMemoryPolicy {
        bot_id: policy.bot_id,
        quota_items: policy.quota_items as f64,
        quota_episodes: policy.quota_episodes as f64,
        quota_nodes: policy.quota_nodes as f64,
        quota_bytes: policy.quota_bytes as f64,
        warm_episode_days: policy.warm_episode_days as f64,
        cold_episode_days: policy.cold_episode_days as f64,
        updated_at_ms: policy.updated_at_ms as f64,
        last_maintenance: last_maintenance.map(|outcome| {
            eggui_core::client_api_dtos::BotMemoryMaintenance {
                bot_id: outcome.bot_id,
                ran_at_ms: outcome.ran_at_ms as f64,
                items: outcome.items as f64,
                episodes: outcome.episodes as f64,
                nodes: outcome.nodes as f64,
                bytes: outcome.bytes as f64,
                rollups: outcome.rollups as f64,
                demoted_episodes: outcome.demoted_episodes as f64,
                demoted_nodes: outcome.demoted_nodes as f64,
                quota_exceeded: outcome.quota_exceeded,
                updated_at_ms: outcome.ran_at_ms as f64,
            }
        }),
    })
    .into_response()
}

#[derive(Deserialize, Default)]
pub(crate) struct PatchBotMemoryPolicyRequest {
    #[serde(default)]
    pub quota_items: Option<i64>,
    #[serde(default)]
    pub quota_episodes: Option<i64>,
    #[serde(default)]
    pub quota_nodes: Option<i64>,
    #[serde(default)]
    pub quota_bytes: Option<i64>,
    #[serde(default)]
    pub warm_episode_days: Option<i64>,
    #[serde(default)]
    pub cold_episode_days: Option<i64>,
}

/// `PATCH /api/v1/bots/{id}/memory-policy` — bounded quota/retention edit.
pub(crate) async fn patch_bot_memory_policy_route(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<PatchBotMemoryPolicyRequest>,
) -> Response {
    match state.store.get_bot(id.clone()).await {
        Ok(Some(_)) => {}
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    }
    let mut policy = match state.store.bot_memory_policy(id.clone()).await {
        Ok(policy) => policy,
        Err(_) => return store_error(),
    };
    if let Some(value) = input.quota_items {
        policy.quota_items = value;
    }
    if let Some(value) = input.quota_episodes {
        policy.quota_episodes = value;
    }
    if let Some(value) = input.quota_nodes {
        policy.quota_nodes = value;
    }
    if let Some(value) = input.quota_bytes {
        policy.quota_bytes = value;
    }
    if let Some(value) = input.warm_episode_days {
        policy.warm_episode_days = value;
    }
    if let Some(value) = input.cold_episode_days {
        policy.cold_episode_days = value;
    }
    if !policy.validate() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_memory_policy",
            "Quotas must be positive, retention days must be 1..3650, and cold must be at least warm.",
        );
    }
    let policy = match state.store.set_bot_memory_policy(policy).await {
        Ok(policy) => policy,
        Err(_) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_memory_policy",
                "The memory policy could not be stored.",
            );
        }
    };
    let last_maintenance = match state.store.bot_memory_maintenance_outcome(id).await {
        Ok(outcome) => outcome,
        Err(_) => return store_error(),
    };
    Json(eggui_core::client_api_dtos::BotMemoryPolicy {
        bot_id: policy.bot_id,
        quota_items: policy.quota_items as f64,
        quota_episodes: policy.quota_episodes as f64,
        quota_nodes: policy.quota_nodes as f64,
        quota_bytes: policy.quota_bytes as f64,
        warm_episode_days: policy.warm_episode_days as f64,
        cold_episode_days: policy.cold_episode_days as f64,
        updated_at_ms: policy.updated_at_ms as f64,
        last_maintenance: last_maintenance.map(|outcome| {
            eggui_core::client_api_dtos::BotMemoryMaintenance {
                bot_id: outcome.bot_id,
                ran_at_ms: outcome.ran_at_ms as f64,
                items: outcome.items as f64,
                episodes: outcome.episodes as f64,
                nodes: outcome.nodes as f64,
                bytes: outcome.bytes as f64,
                rollups: outcome.rollups as f64,
                demoted_episodes: outcome.demoted_episodes as f64,
                demoted_nodes: outcome.demoted_nodes as f64,
                quota_exceeded: outcome.quota_exceeded,
                updated_at_ms: outcome.ran_at_ms as f64,
            }
        }),
    })
    .into_response()
}

/// `GET /api/v1/bots/{id}/memory-proposals?status=pending` — the owner's review
/// queue. Stale targets are annotated before listing, but remain pending so the
/// owner can inspect or reject the proposal.
#[derive(Deserialize, Default)]
pub(crate) struct MemoryProposalQuery {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
}

pub(crate) async fn list_memory_proposals_route(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<MemoryProposalQuery>,
) -> Response {
    match state.store.get_bot(id.clone()).await {
        Ok(Some(_)) => {}
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    }
    let status = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|status| !status.is_empty())
        .map(str::to_owned);
    if let Some(status) = status.as_deref()
        && !eggui_store::MEMORY_PROPOSAL_STATUSES.contains(&status)
    {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_status",
            "The proposal status must be pending, applied, rejected or expired.",
        );
    }
    let _ = state.store.expire_memory_proposals(id.clone()).await;
    let rows = match state
        .store
        .list_memory_proposals(id.clone(), status, query.limit.unwrap_or(50))
        .await
    {
        Ok(rows) => rows,
        Err(_) => return store_error(),
    };
    let pending = state
        .store
        .pending_memory_proposal_count(id)
        .await
        .unwrap_or(0);
    // The review panel shows what the proposal would replace, so the target's
    // current title and content travel with the proposal. A missing target is
    // left out rather than failing the list.
    let mut proposals = Vec::with_capacity(rows.len());
    for proposal in rows {
        let mut value = match serde_json::to_value(&proposal) {
            Ok(value) => value,
            Err(_) => return store_error(),
        };
        if let Some(target_id) = proposal.target_memory_id.as_deref()
            && let Ok(Some(target)) = state.store.memory_item(target_id.to_owned()).await
            && let Some(object) = value.as_object_mut()
        {
            object.insert(
                "target_title".into(),
                serde_json::Value::String(target.title),
            );
            object.insert(
                "target_content".into(),
                serde_json::Value::String(target.content),
            );
            object.insert(
                "target_status".into(),
                serde_json::Value::String(target.status),
            );
        }
        proposals.push(value);
    }
    Json(serde_json::json!({ "pending": pending, "proposals": proposals })).into_response()
}

#[derive(Deserialize, Default)]
pub(crate) struct ApplyProposalRequest {
    #[serde(default)]
    pub confirm_protected: bool,
}

/// `POST /api/v1/bots/{id}/memory-proposals/{proposal_id}/apply` — the owner
/// applies one pending proposal. The quote is re-resolved against the branch the
/// proposal came from, so a deleted or edited message fails as
/// `quote_unresolved` instead of applying stale evidence.
pub(crate) async fn apply_memory_proposal_route(
    state: AppState,
    AxumPath((id, proposal_id)): AxumPath<(String, String)>,
    body: Bytes,
) -> Response {
    let bot = match state.store.get_bot(id).await {
        Ok(Some(bot)) => bot,
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    };
    let request = if body.is_empty() {
        ApplyProposalRequest::default()
    } else {
        match serde_json::from_slice::<ApplyProposalRequest>(&body) {
            Ok(request) => request,
            Err(_) => {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_body",
                    "Send `{ \"confirm_protected\": true }` or no body.",
                );
            }
        }
    };
    let proposal = match state.store.memory_proposal(proposal_id.clone()).await {
        Ok(Some(proposal)) => proposal,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                eggui_store::MEMORY_PROPOSAL_NOT_FOUND,
                "That memory proposal was not found.",
            );
        }
        Err(_) => return store_error(),
    };
    if proposal.bot_id != bot.id {
        return api_error(
            StatusCode::NOT_FOUND,
            eggui_store::MEMORY_PROPOSAL_NOT_FOUND,
            "That memory proposal was not found.",
        );
    }
    if proposal.status == "expired" {
        return api_error(
            StatusCode::CONFLICT,
            eggui_store::MEMORY_PROPOSAL_EXPIRED,
            proposal
                .stale_reason
                .as_deref()
                .unwrap_or("That proposal has expired."),
        );
    }
    if proposal.status != "pending" {
        return api_error(
            StatusCode::CONFLICT,
            eggui_store::MEMORY_PROPOSAL_RESOLVED,
            "That proposal was already resolved.",
        );
    }
    // Re-resolve the stored quote against the current branch: an edited or
    // deleted message means the evidence no longer exists.
    let detail = match state
        .store
        .get_conversation_branch(
            bot.conversation_id.clone(),
            proposal_branch(&state, &bot).await,
        )
        .await
    {
        Ok(Some(detail)) => detail,
        Ok(None) => return store_error(),
        Err(_) => return store_error(),
    };
    let Some(through) = detail
        .messages
        .iter()
        .rev()
        .find(|message| message.role == "user")
        .map(|message| message.id.clone())
    else {
        return proposal_quote_unresolved(&state, &proposal_id).await;
    };
    let Some((segments, _)) = crate::memory_quote::transcript_segments(&detail, &through) else {
        return proposal_quote_unresolved(&state, &proposal_id).await;
    };
    let Some(resolution) = crate::memory_quote::resolve_quote(&proposal.evidence_quote, &segments)
    else {
        return proposal_quote_unresolved(&state, &proposal_id).await;
    };
    match state
        .store
        .apply_memory_proposal(
            proposal_id,
            request.confirm_protected,
            resolution.role.to_owned(),
        )
        .await
    {
        Ok(memory_id) => {
            changed(&state);
            Json(serde_json::json!({
                "status": "applied",
                "memory_id": memory_id,
                "evidence_role": resolution.role,
            }))
            .into_response()
        }
        Err(error) => proposal_error(error),
    }
}

#[derive(Deserialize, Default)]
pub(crate) struct RejectProposalRequest {
    #[serde(default)]
    pub note: Option<String>,
}

/// `POST /api/v1/bots/{id}/memory-proposals/{proposal_id}/reject` — the owner
/// rejects one pending proposal. No memory is touched.
pub(crate) async fn reject_memory_proposal_route(
    state: AppState,
    AxumPath((id, proposal_id)): AxumPath<(String, String)>,
    body: Bytes,
) -> Response {
    let bot = match state.store.get_bot(id).await {
        Ok(Some(bot)) => bot,
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    };
    let request = if body.is_empty() {
        RejectProposalRequest::default()
    } else {
        match serde_json::from_slice::<RejectProposalRequest>(&body) {
            Ok(request) => request,
            Err(_) => {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_body",
                    "Send `{ \"note\": \"...\" }` or no body.",
                );
            }
        }
    };
    match state.store.memory_proposal(proposal_id.clone()).await {
        Ok(Some(proposal)) if proposal.bot_id == bot.id => {}
        Ok(_) => {
            return api_error(
                StatusCode::NOT_FOUND,
                eggui_store::MEMORY_PROPOSAL_NOT_FOUND,
                "That memory proposal was not found.",
            );
        }
        Err(_) => return store_error(),
    }
    match state
        .store
        .reject_memory_proposal(proposal_id, request.note)
        .await
    {
        Ok(()) => {
            changed(&state);
            Json(serde_json::json!({ "status": "rejected" })).into_response()
        }
        Err(error) => proposal_error(error),
    }
}

#[derive(Deserialize)]
pub(crate) struct BulkMemoryProposalRequest {
    pub ids: Vec<String>,
    #[serde(default)]
    pub confirm_protected: bool,
}

/// Atomically applies a selected set. The store revalidates every proposal and
/// rolls the whole batch back when any member is stale or no longer applicable.
pub(crate) async fn bulk_apply_memory_proposals_route(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Bytes,
) -> Response {
    if let Err(response) = check_bot_exists(&state, &id).await {
        return response;
    }
    let request = match serde_json::from_slice::<BulkMemoryProposalRequest>(&body) {
        Ok(request) => request,
        Err(_) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_body",
                "Send {\"ids\":[proposal ids]}.",
            );
        }
    };
    match state
        .store
        .bulk_apply_memory_proposals(id, request.ids, request.confirm_protected, now_ms())
        .await
    {
        Ok(eggui_store::MemoryProposalBatchOutcome::Applied { memory_ids }) => {
            changed(&state);
            Json(serde_json::json!({"status":"applied","applied":memory_ids.len(),"memory_ids":memory_ids})).into_response()
        }
        Ok(eggui_store::MemoryProposalBatchOutcome::Failed { errors }) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({"status":"failed","errors":errors})),
        )
            .into_response(),
        Ok(eggui_store::MemoryProposalBatchOutcome::Rejected { .. }) => store_error(),
        Err(_) => store_error(),
    }
}

/// Atomically rejects the selected set without applying or editing proposal content.
pub(crate) async fn bulk_reject_memory_proposals_route(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Bytes,
) -> Response {
    if let Err(response) = check_bot_exists(&state, &id).await {
        return response;
    }
    let request = match serde_json::from_slice::<BulkMemoryProposalRequest>(&body) {
        Ok(request) => request,
        Err(_) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_body",
                "Send {\"ids\":[proposal ids]}.",
            );
        }
    };
    match state
        .store
        .bulk_reject_memory_proposals(id, request.ids, None, now_ms())
        .await
    {
        Ok(eggui_store::MemoryProposalBatchOutcome::Rejected { count }) => {
            changed(&state);
            Json(serde_json::json!({"status":"rejected","rejected":count})).into_response()
        }
        Ok(eggui_store::MemoryProposalBatchOutcome::Failed { errors }) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({"status":"failed","errors":errors})),
        )
            .into_response(),
        Ok(eggui_store::MemoryProposalBatchOutcome::Applied { .. }) => store_error(),
        Err(_) => store_error(),
    }
}

async fn check_bot_exists(state: &AppState, id: &str) -> Result<(), Response> {
    match state.store.get_bot(id.to_owned()).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(bot_not_found()),
        Err(_) => Err(store_error()),
    }
}

/// The branch a proposal's evidence came from. The bot has one conversation and
/// one selected branch; the branch that holds the quoted message is the one to
/// re-resolve against.
async fn proposal_quote_unresolved(state: &AppState, proposal_id: &str) -> Response {
    let _ = state
        .store
        .mark_memory_proposal_stale(
            proposal_id.to_owned(),
            "The evidence quote no longer resolves in the current conversation.".into(),
        )
        .await;
    api_error(
        StatusCode::CONFLICT,
        "quote_unresolved",
        "The conversation no longer contains the evidence for this proposal.",
    )
}

async fn proposal_branch(state: &AppState, bot: &BotRecord) -> String {
    state
        .store
        .get_conversation(bot.conversation_id.clone())
        .await
        .ok()
        .flatten()
        .map(|detail| detail.conversation.selected_branch_id)
        .unwrap_or_default()
}

fn proposal_error(error: eggui_store::StoreError) -> Response {
    let (status, code) = match error.0.as_str() {
        eggui_store::MEMORY_PROPOSAL_NOT_FOUND => (StatusCode::NOT_FOUND, error.0.clone()),
        eggui_store::MEMORY_PROPOSAL_RESOLVED => (StatusCode::CONFLICT, error.0.clone()),
        eggui_store::MEMORY_PROPOSAL_NEEDS_CONFIRMATION => (StatusCode::CONFLICT, error.0.clone()),
        eggui_store::MEMORY_PROPOSAL_EXPIRED => (StatusCode::CONFLICT, error.0.clone()),
        eggui_store::MEMORY_PROPOSAL_TARGET_MISSING => (StatusCode::CONFLICT, error.0.clone()),
        eggui_store::MEMORY_PROPOSAL_TARGET_SUPERSEDED => (StatusCode::CONFLICT, error.0.clone()),
        eggui_store::MEMORY_PROPOSAL_TARGET_OUT_OF_SCOPE => (StatusCode::CONFLICT, error.0.clone()),
        eggui_store::MEMORY_PROPOSAL_TARGET_CHANGED => (StatusCode::CONFLICT, error.0.clone()),
        _ => (StatusCode::BAD_REQUEST, "memory_proposal_failed".to_owned()),
    };
    api_error(status, &code, &error.0)
}

/// `POST /api/v1/bots/{id}/dream` — enqueue a dream wake now. The queue
/// coalesces into the bot's one open wake and returns the merged record; the
/// route never starts a run itself.
pub(crate) async fn dream_bot(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    let bot = match state.store.get_bot(id).await {
        Ok(Some(bot)) => bot,
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    };
    if bot.state != "active" {
        return api_error(
            StatusCode::CONFLICT,
            "bot_not_active",
            eggui_store::BOT_NOT_ACTIVE,
        );
    }
    let now = now_ms();
    if budget::current_budget(&state, &bot.id, now)
        .await
        .is_some_and(|budget| budget.remaining_today <= 0 || budget.budget_paused)
    {
        return api_error(
            StatusCode::CONFLICT,
            "bot_budget_exhausted",
            eggui_store::BOT_BUDGET_EXHAUSTED,
        );
    }
    let zone = LocalDay::for_state(&state).await;
    let (start, end) = zone.day_bounds_ms(now);
    match state
        .store
        .enqueue_bot_wake(
            bot.id,
            dream::DREAM_TRIGGER.into(),
            dream::OWNER_DREAM_REASON.into(),
            now,
            start,
            end,
        )
        .await
    {
        Ok(wake) => {
            // H009: an owner-requested dream is a due wake like any other.
            state.reschedule_tasks().await;
            changed(&state);
            (StatusCode::ACCEPTED, Json(wake)).into_response()
        }
        Err(error) => bot_error(error),
    }
}

#[derive(Deserialize, Default)]
pub(crate) struct WakesQuery {
    #[serde(default)]
    limit: Option<i64>,
}

/// `GET /api/v1/bots/{id}/wakes?limit=N` — newest first, default 20, max 100.
pub(crate) async fn bot_wakes(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<WakesQuery>,
) -> Response {
    match state.store.get_bot(id.clone()).await {
        Ok(Some(_)) => {}
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    }
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    match state.store.list_bot_wakes(id, limit).await {
        Ok(wakes) => Json(wakes).into_response(),
        Err(_) => store_error(),
    }
}

#[derive(Deserialize, Default)]
pub(crate) struct UsageQuery {
    #[serde(default)]
    days: Option<i64>,
}

/// `GET /api/v1/bots/{id}/usage?days=N` — newest day first. `days` defaults to
/// 14 and must be 1..=90.
pub(crate) async fn bot_usage(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<UsageQuery>,
) -> Response {
    let days = query.days.unwrap_or(14);
    if !(1..=90).contains(&days) {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_days",
            "Provide a number of days between 1 and 90.",
        );
    }
    match state.store.get_bot(id.clone()).await {
        Ok(Some(_)) => {}
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    }
    match state.store.list_bot_usage(id, days).await {
        Ok(rows) => Json(rows).into_response(),
        Err(_) => store_error(),
    }
}

/// `DELETE /api/v1/bots/{id}`
///
/// Ordering is deliberate: retire first, then stop and remove a coding
/// workspace through the existing supervisor, then delete rows. A failure
/// leaves the bot retired and deletable again, never half-deleted.
pub(crate) async fn delete_bot(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    let bot = match state.store.get_bot(id.clone()).await {
        Ok(Some(bot)) => bot,
        Ok(None) => return bot_not_found(),
        Err(_) => return store_error(),
    };
    {
        // Retire under the same per-bot gate as owner-approved MCP calls. Once
        // this transition completes, no consumed approval can start transport.
        let bot_gate = state.mcp.bot_execution_gate(&id).await;
        let _execution_guard = bot_gate.write().await;
        if bot.state != "retired"
            && let Err(error) = state.store.retire_bot(id.clone()).await
        {
            return bot_error(error);
        }
        let _ = state
            .store
            .revoke_pending_bot_mcp_approvals(id.clone(), now_ms(), "bot_retired".into())
            .await;
    }
    match state
        .store
        .live_coding_workspace_for_conversation(bot.conversation_id.clone())
        .await
    {
        Ok(Some(workspace)) => {
            if let Err(error) = state.coding_workspaces.delete(&workspace.id).await {
                match error {
                    // A reconciled or already-removed row is not a blocker.
                    WorkspaceError::NotFound => {}
                    WorkspaceError::Busy => {
                        return api_error(
                            StatusCode::CONFLICT,
                            "bot_delete_busy",
                            "This bot is still using its coding workspace. Stop it and try again.",
                        );
                    }
                    _ => {
                        return api_error(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "bot_delete_failed",
                            "The bot's coding workspace could not be removed. The bot is retired; try again.",
                        );
                    }
                }
            }
            state.previews.revoke_workspace(&workspace.id);
        }
        Ok(None) => {}
        Err(_) => return store_error(),
    }
    // Bots M011: checks, their runs and the check-workspace mapping cascade
    // with the bot row, but the workspace and its files are owned by the
    // supervisor. Remove them before the row (and mapping) are gone; a busy
    // workspace leaves the bot retired and deletable again.
    match state.store.bot_check_workspace(id.clone()).await {
        Ok(Some(check_workspace)) => {
            if let Err(error) = state
                .coding_workspaces
                .delete(&check_workspace.workspace.id)
                .await
            {
                match error {
                    // A reconciled or already-removed row is not a blocker.
                    WorkspaceError::NotFound => {}
                    WorkspaceError::Busy => {
                        return api_error(
                            StatusCode::CONFLICT,
                            "bot_delete_busy",
                            "This bot is still using its check workspace. Try again shortly.",
                        );
                    }
                    _ => {
                        return api_error(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "bot_delete_failed",
                            "The bot's check workspace could not be removed. The bot is retired; try again.",
                        );
                    }
                }
            }
            state
                .previews
                .revoke_workspace(&check_workspace.workspace.id);
        }
        Ok(None) => {}
        Err(_) => return store_error(),
    }
    match state.store.delete_bot(id).await {
        Ok(true) => {
            changed(&state);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => bot_not_found(),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "bot_delete_failed",
            "The bot could not be deleted. It is retired and can be deleted again.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use axum::{body::Body, http::Request};
    use eggui_store::{BotUsageCharge, NewCodingWorkspace, NewNotification};
    use tower::ServiceExt;

    use super::*;
    use crate::app;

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

    async fn response_json(response: Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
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

    async fn json_body(response: Response) -> serde_json::Value {
        response_json(response).await
    }

    async fn fixture_connection(state: &AppState, name: &str) -> String {
        state
            .providers
            .create(eggui_integrations::catalog::ConnectionInput {
                name: name.into(),
                base_url: "http://127.0.0.1:9/v1".into(),
                models_url: None,
                api_key_env: None,
                api_key: None,
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .await
            .unwrap()
            .id
    }

    async fn create_bot(router: &axum::Router, name: &str) -> serde_json::Value {
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": name})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        json_body(response).await
    }

    fn batch_proposal(
        bot_id: &str,
        folder_id: &str,
        title: &str,
        requires_owner: bool,
    ) -> eggui_store::NewMemoryProposal {
        eggui_store::NewMemoryProposal {
            bot_id: bot_id.into(),
            folder_id: folder_id.into(),
            action: "promote".into(),
            target_memory_id: None,
            title: title.into(),
            content: format!("{title} content."),
            kind: "fact".into(),
            retrieval_keys: None,
            entities: Vec::new(),
            importance: Some(4),
            confidence: Some(0.7),
            evidence_quote: "The owner said the portal migration lands in March.".into(),
            evidence_message_id: None,
            evidence_role: Some("owner".into()),
            rationale: "A grounded candidate.".into(),
            requires_owner,
        }
    }

    #[tokio::test]
    async fn bulk_apply_route_requires_and_passes_protected_confirmation() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());
        let bot = create_bot(&router, "Proposal owner").await;
        let bot_id = bot["id"].as_str().unwrap().to_owned();
        let folder_id = bot["folder_id"].as_str().unwrap().to_owned();
        let conversation_id = bot["conversation_id"].as_str().unwrap().to_owned();
        state
            .store
            .begin_run(eggui_store::BeginRun {
                conversation_id,
                user_content: "The owner said the portal migration lands in March.".into(),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "fixture-connection".into(),
                model_id: "fixture-model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap();
        let protected = state
            .store
            .create_memory_proposal(batch_proposal(
                &bot_id,
                &folder_id,
                "Protected candidate",
                true,
            ))
            .await
            .unwrap();
        let ordinary = state
            .store
            .create_memory_proposal(batch_proposal(
                &bot_id,
                &folder_id,
                "Ordinary candidate",
                false,
            ))
            .await
            .unwrap();
        let route = format!("/api/v1/bots/{bot_id}/memory-proposals/bulk-apply");

        let defaulted: BulkMemoryProposalRequest =
            serde_json::from_value(serde_json::json!({"ids": []})).unwrap();
        assert!(!defaulted.confirm_protected);

        let response = router
            .clone()
            .oneshot(http(
                "POST",
                route.clone(),
                Some(serde_json::json!({
                    "ids": [protected.id, ordinary.id],
                    "confirm_protected": false
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let failed = json_body(response).await;
        let errors = failed["errors"].as_array().unwrap();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0]["id"], protected.id);
        assert_eq!(
            errors[0]["code"],
            eggui_store::MEMORY_PROPOSAL_NEEDS_CONFIRMATION
        );
        for id in [&protected.id, &ordinary.id] {
            assert_eq!(
                state
                    .store
                    .memory_proposal(id.clone())
                    .await
                    .unwrap()
                    .unwrap()
                    .status,
                "pending"
            );
        }
        assert!(
            state
                .store
                .list_memories(Default::default())
                .await
                .unwrap()
                .is_empty()
        );

        let response = router
            .oneshot(http(
                "POST",
                route,
                Some(serde_json::json!({
                    "ids": [protected.id, ordinary.id],
                    "confirm_protected": true
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(json_body(response).await["applied"], 2);
        for id in [&protected.id, &ordinary.id] {
            assert_eq!(
                state
                    .store
                    .memory_proposal(id.clone())
                    .await
                    .unwrap()
                    .unwrap()
                    .status,
                "applied"
            );
        }
        assert_eq!(
            state
                .store
                .list_memories(Default::default())
                .await
                .unwrap()
                .len(),
            2
        );
    }

    /// One due wake for the bot, using the same local-day bounds as the route.
    async fn enqueue_due_wake(state: &AppState, bot_id: &str, reason: &str) -> String {
        let now = now_ms();
        let zone = LocalDay::for_state(state).await;
        let (start, end) = zone.day_bounds_ms(now);
        state
            .store
            .enqueue_bot_wake(
                bot_id.to_owned(),
                "timer".into(),
                reason.into(),
                now.saturating_sub(1_000),
                start,
                end,
            )
            .await
            .unwrap()
            .id
    }

    #[tokio::test]
    async fn bots_create_list_and_get_with_default_names() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());

        let response = router
            .clone()
            .oneshot(http("POST", "/api/v1/bots".into(), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let first = json_body(response).await;
        assert_eq!(first["name"], "Eggbot");
        assert_eq!(first["icon"], "egg");
        assert_eq!(first["color"], "slate");
        assert_eq!(first["state"], "active");
        assert_eq!(first["onboarding"], "pending");
        assert_eq!(first["pause_reason"], serde_json::Value::Null);
        assert_eq!(first["retired_at_ms"], serde_json::Value::Null);
        assert_eq!(first["unread_count"], 0);
        assert!(first["conversation_id"].is_string());
        assert!(first["folder_id"].is_string());
        assert!(first["last_activity_at_ms"].is_i64());

        // The second default name is the next free one.
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let second = json_body(response).await;
        assert_eq!(second["name"], "Scout");

        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(json_body(response).await["name"], "Eggbot 2");

        let response = router
            .clone()
            .oneshot(http("GET", "/api/v1/bots".into(), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let listed = json_body(response).await;
        let names = listed
            .as_array()
            .unwrap()
            .iter()
            .map(|bot| bot["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["Eggbot", "Scout", "Eggbot 2"]);

        let id = first["id"].as_str().unwrap().to_owned();
        let response = router
            .oneshot(http("GET", format!("/api/v1/bots/{id}"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(json_body(response).await["id"], id);
    }

    #[tokio::test]
    async fn bots_refuse_duplicate_long_names_and_a_fourth_bot() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());

        for name in ["Alpha", "Beta", "Gamma"] {
            let response = router
                .clone()
                .oneshot(http(
                    "POST",
                    "/api/v1/bots".into(),
                    Some(serde_json::json!({"name": name})),
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::CREATED);
        }
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Delta"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_limit_reached");

        let bots = state.store.list_bots().await.unwrap();
        let alpha = bots.iter().find(|bot| bot.name == "Alpha").unwrap();

        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "alpha"})),
            ))
            .await
            .unwrap();
        // The cap is checked before the name, so the message stays the cap.
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_limit_reached");

        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{}", alpha.id),
                Some(serde_json::json!({"name": "n".repeat(61)})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(json_body(response).await["code"], "invalid_bot_name");

        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{}", alpha.id),
                Some(serde_json::json!({"name": "Beta"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_name_taken");

        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                "/api/v1/bots/missing".into(),
                Some(serde_json::json!({"name": "Nope"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(json_body(response).await["code"], "bot_not_found");

        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{}", alpha.id),
                Some(serde_json::json!({"icon": "Rocket"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(json_body(response).await["code"], "invalid_bot_icon");

        let response = router
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{}", alpha.id),
                Some(serde_json::json!({"instructions": "x".repeat(8001)})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            json_body(response).await["code"],
            "invalid_bot_instructions"
        );
    }

    #[tokio::test]
    async fn bots_pause_resume_retire_and_reenlist_with_wrong_state_refusals() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        let bot = json_body(response).await;
        let id = bot["id"].as_str().unwrap().to_owned();

        let response = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{id}/resume"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_not_paused");

        let response = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{id}/pause"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let paused = json_body(response).await;
        assert_eq!(paused["state"], "paused");
        assert_eq!(paused["pause_reason"], "owner");

        let response = router
            .clone()
            .oneshot(http(
                "POST",
                format!("/api/v1/bots/{id}/pause"),
                Some(serde_json::json!({"reason": "owner"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_not_active");

        let response = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{id}/retire"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let retired = json_body(response).await;
        assert_eq!(retired["state"], "retired");
        assert!(retired["retired_at_ms"].is_i64());

        // Retire is idempotent and keeps the timestamp.
        let response = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{id}/retire"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            json_body(response).await["retired_at_ms"],
            retired["retired_at_ms"]
        );

        let response = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{id}/resume"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_not_paused");

        let response = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{id}/re-enlist"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let restored = json_body(response).await;
        assert_eq!(restored["state"], "active");
        assert_eq!(restored["retired_at_ms"], serde_json::Value::Null);
        assert_eq!(restored["pause_reason"], serde_json::Value::Null);

        let response = router
            .oneshot(http("POST", format!("/api/v1/bots/{id}/re-enlist"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_not_retired");
    }

    #[tokio::test]
    async fn bots_reenlist_respects_the_three_bot_cap() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());
        for name in ["Alpha", "Beta", "Gamma"] {
            let response = router
                .clone()
                .oneshot(http(
                    "POST",
                    "/api/v1/bots".into(),
                    Some(serde_json::json!({"name": name})),
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::CREATED);
        }
        let bots = state.store.list_bots().await.unwrap();
        let gamma = bots.iter().find(|bot| bot.name == "Gamma").unwrap();
        let id = gamma.id.clone();
        let response = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{id}/retire"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        // A retired bot does not count, so a fourth can be created.
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Delta"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);

        let response = router
            .oneshot(http("POST", format!("/api/v1/bots/{id}/re-enlist"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_limit_reached");
        assert_eq!(
            state.store.get_bot(id).await.unwrap().unwrap().state,
            "retired"
        );
    }

    #[tokio::test]
    async fn bots_list_reports_unread_notifications_and_last_activity() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        let bot = json_body(response).await;
        let id = bot["id"].as_str().unwrap().to_owned();
        let conversation_id = bot["conversation_id"].as_str().unwrap().to_owned();
        state
            .store
            .create_notification(NewNotification {
                kind: "system".into(),
                task_id: None,
                task_run_id: None,
                conversation_id: Some(conversation_id),
                run_id: None,
                title: "Bot update".into(),
                body: "A bot note.".into(),
                source_url: None,
                dedupe_key: None,
            })
            .await
            .unwrap();

        let response = router
            .clone()
            .oneshot(http("GET", format!("/api/v1/bots/{id}"), None))
            .await
            .unwrap();
        let listed = json_body(response).await;
        assert_eq!(listed["unread_count"], 1);
        assert!(listed["last_activity_at_ms"].is_i64());

        let notification_id = state
            .store
            .list_notifications(1, 0)
            .await
            .unwrap()
            .first()
            .unwrap()
            .id
            .clone();
        let response = router
            .clone()
            .oneshot(http("GET", "/api/v1/bots".into(), None))
            .await
            .unwrap();
        assert_eq!(json_body(response).await[0]["unread_count"], 1);
        state
            .store
            .mark_notification_read(notification_id)
            .await
            .unwrap();
        let response = router
            .oneshot(http("GET", "/api/v1/bots".into(), None))
            .await
            .unwrap();
        assert_eq!(json_body(response).await[0]["unread_count"], 0);
    }

    #[tokio::test]
    async fn bot_delete_removes_conversation_folder_workspace_and_rows() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        let bot = json_body(response).await;
        let id = bot["id"].as_str().unwrap().to_owned();
        let conversation_id = bot["conversation_id"].as_str().unwrap().to_owned();
        state
            .store
            .create_coding_workspace(NewCodingWorkspace {
                id: "bot-workspace".into(),
                title: "Bot workspace".into(),
                conversation_id: Some(conversation_id.clone()),
                root_path: "unused-root".into(),
                home_path: "unused-home".into(),
                runtime_version: None,
            })
            .await
            .unwrap();
        // Give the workspace real files so the delete path is measured on disk,
        // not only by the tombstones in the store.
        let workspace_base = state
            .coding_workspaces
            .workspaces_dir()
            .join("bot-workspace");
        std::fs::create_dir_all(workspace_base.join("root")).unwrap();
        std::fs::write(workspace_base.join("root").join("notes.txt"), "hello").unwrap();
        assert!(workspace_base.is_dir());

        let response = router
            .clone()
            .oneshot(http("DELETE", format!("/api/v1/bots/{id}"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(!workspace_base.exists(), "the workspace files are removed");
        assert!(state.store.get_bot(id.clone()).await.unwrap().is_none());
        assert!(
            state
                .store
                .get_conversation(conversation_id)
                .await
                .unwrap()
                .is_none()
        );
        let workspace = state
            .store
            .get_coding_workspace("bot-workspace".into())
            .await
            .unwrap()
            .unwrap();
        assert!(workspace.deleted_at_ms.is_some());

        let response = router
            .oneshot(http("DELETE", format!("/api/v1/bots/{id}"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(json_body(response).await["code"], "bot_not_found");
    }

    #[tokio::test]
    async fn hidden_bot_folder_is_excluded_from_the_projects_route() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());
        let project = state.store.create_folder("Ordinary".into()).await.unwrap();
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let bot = json_body(response).await;
        let folder_id = bot["folder_id"].as_str().unwrap().to_owned();

        let response = router
            .oneshot(http("GET", "/api/v1/folders".into(), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let folders = json_body(response).await;
        let ids = folders
            .as_array()
            .unwrap()
            .iter()
            .map(|folder| folder["id"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![project.id.as_str()]);
        assert!(!ids.contains(&folder_id.as_str()));
    }

    #[tokio::test]
    async fn bots_unknown_ids_are_not_found_for_every_action() {
        let (_directory, state) = test_state().await;
        let router = app(state);
        let body = Some(serde_json::json!({"name": "Nope"}));
        let cases = [
            ("GET", "/api/v1/bots/missing", None),
            ("PATCH", "/api/v1/bots/missing", body.clone()),
            ("POST", "/api/v1/bots/missing/pause", None),
            ("POST", "/api/v1/bots/missing/resume", None),
            ("POST", "/api/v1/bots/missing/retire", None),
            ("POST", "/api/v1/bots/missing/re-enlist", None),
            ("DELETE", "/api/v1/bots/missing", None),
            ("GET", "/api/v1/bots/missing/continuity", None),
            ("POST", "/api/v1/bots/missing/dream", None),
        ];
        for (method, uri, body) in cases {
            let response = router
                .clone()
                .oneshot(http(method, uri.into(), body))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method} {uri}");
            assert_eq!(
                json_body(response).await["code"],
                "bot_not_found",
                "{method} {uri}"
            );
        }
    }

    #[tokio::test]
    async fn bots_patch_instructions_can_be_set_cleared_and_left_alone() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        let id = json_body(response).await["id"].as_str().unwrap().to_owned();

        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({"instructions": "  Keep replies short.  "})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            json_body(response).await["instructions"],
            "Keep replies short."
        );

        // JSON null clears the nullable field, as `BotRecord` advertises.
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({"instructions": null})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            json_body(response).await["instructions"],
            serde_json::Value::Null
        );

        // An empty string is the equivalent clear, and a patch without the
        // field leaves the stored value alone.
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({"instructions": "Owned."})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(json_body(response).await["instructions"], "Owned.");
        let response = router
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({"instructions": "   "})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            json_body(response).await["instructions"],
            serde_json::Value::Null
        );
    }

    #[tokio::test]
    async fn bots_patch_sets_clears_and_validates_the_model_binding() {
        let (_directory, state) = test_state().await;
        let connection_id = fixture_connection(&state, "fixture").await;
        let router = app(state.clone());
        let bot = create_bot(&router, "Scout").await;
        let id = bot["id"].as_str().unwrap().to_owned();
        assert_eq!(bot["model_connection_id"], serde_json::Value::Null);
        assert_eq!(bot["model_id"], serde_json::Value::Null);

        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({
                    "model_connection_id": connection_id,
                    "model_id": "llama3.1"
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bound = json_body(response).await;
        assert_eq!(bound["model_connection_id"], connection_id);
        assert_eq!(bound["model_id"], "llama3.1");
        // The pair is part of the ordinary record, so a reload shows it.
        assert_eq!(
            state
                .store
                .get_bot(id.clone())
                .await
                .unwrap()
                .unwrap()
                .model_id
                .as_deref(),
            Some("llama3.1")
        );

        // A half pair is refused in every direction, including one null.
        for body in [
            serde_json::json!({"model_connection_id": connection_id}),
            serde_json::json!({"model_id": "llama3.1"}),
            serde_json::json!({"model_connection_id": connection_id, "model_id": null}),
            serde_json::json!({"model_connection_id": null, "model_id": "llama3.1"}),
        ] {
            let response = router
                .clone()
                .oneshot(http("PATCH", format!("/api/v1/bots/{id}"), Some(body)))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert_eq!(json_body(response).await["code"], "invalid_model_binding");
        }

        // The connection must exist, but the model need not appear in a live
        // discovery list: an offline owner can pin a known id.
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({
                    "model_connection_id": "missing-connection",
                    "model_id": "llama3.1"
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(json_body(response).await["code"], "connection_not_found");

        let too_long = "m".repeat(eggui_store::MAX_BOT_MODEL_ID_CHARS + 1);
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({
                    "model_connection_id": connection_id,
                    "model_id": too_long
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(json_body(response).await["code"], "invalid_model_binding");

        // Both null clears the pair; the binding is gone, not half-set.
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({
                    "model_connection_id": null,
                    "model_id": null
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let cleared = json_body(response).await;
        assert_eq!(cleared["model_connection_id"], serde_json::Value::Null);
        assert_eq!(cleared["model_id"], serde_json::Value::Null);
        assert!(
            state
                .store
                .bot_model_binding(id.clone())
                .await
                .unwrap()
                .is_none()
        );

        // A patch that never mentions the pair leaves it alone.
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({"icon": "rocket"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            json_body(response).await["model_id"],
            serde_json::Value::Null
        );
    }

    #[tokio::test]
    async fn the_model_binding_payload_carries_no_credential() {
        let (_directory, state) = test_state().await;
        let connection = state
            .providers
            .create(eggui_integrations::catalog::ConnectionInput {
                name: "secret-fixture".into(),
                base_url: "http://127.0.0.1:9/v1".into(),
                models_url: None,
                api_key_env: None,
                api_key: Some("sk-fixture-secret".into()),
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .await
            .unwrap();
        let router = app(state.clone());
        let bot = create_bot(&router, "Scout").await;
        let id = bot["id"].as_str().unwrap().to_owned();
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({
                    "model_connection_id": connection.id,
                    "model_id": "llama3.1"
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let patch_payload = json_body(response).await;
        assert_eq!(patch_payload["model_connection_id"], connection.id);
        // A connection id and a model id are not secrets; the key never crosses
        // the bot boundary.
        assert!(!patch_payload.to_string().contains("sk-fixture-secret"));
        let list = router
            .oneshot(http("GET", "/api/v1/bots".into(), None))
            .await
            .unwrap();
        let list_payload = json_body(list).await;
        assert!(!list_payload.to_string().contains("sk-fixture-secret"));
        assert_eq!(list_payload[0]["model_id"], "llama3.1");
    }

    #[tokio::test]
    async fn bot_budget_defaults_patch_bounds_and_temp_increase_expiry() {
        let (_directory, state) = test_state().await;
        state
            .store
            .set_task_timezone(Some("America/New_York".into()))
            .await
            .unwrap();
        let router = app(state.clone());

        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let bot = json_body(response).await;
        let id = bot["id"].as_str().unwrap().to_owned();
        assert_eq!(bot["daily_token_budget"], 1_000_000_000);
        assert_eq!(bot["temp_budget_extra"], 0);
        assert_eq!(bot["temp_budget_until_ms"], serde_json::Value::Null);
        assert_eq!(bot["usage_today"], 0);
        assert_eq!(bot["allowance_today"], 1_000_000_000);
        assert_eq!(bot["remaining_today"], 1_000_000_000);
        assert_eq!(bot["budget_paused"], false);

        let before = now_ms();
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({
                    "daily_token_budget": 1000,
                    "temp_budget_extra": 50
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let patched = json_body(response).await;
        assert_eq!(patched["daily_token_budget"], 1000);
        assert_eq!(patched["temp_budget_extra"], 50);
        // Bots M007: a patched extra always carries the next-local-midnight
        // expiry, so the PATCH can never widen the budget permanently.
        let patched_until = patched["temp_budget_until_ms"]
            .as_i64()
            .expect("a patched extra always carries an expiry");
        let patch_zone = LocalDay::from_timezone_name(Some("America/New_York"));
        assert!(
            patched_until == patch_zone.next_midnight_ms(before)
                || patched_until == patch_zone.next_midnight_ms(now_ms()),
            "{patched_until} is the next local midnight"
        );
        assert!(patched_until > before, "the expiry is always in the future");
        assert_eq!(
            patched["allowance_today"], 1050,
            "a patched extra applies until the next local midnight"
        );

        // Patching zero clears both the extra and its expiry.
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({"temp_budget_extra": 0})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let cleared = json_body(response).await;
        assert_eq!(cleared["temp_budget_extra"], 0);
        assert_eq!(
            cleared["temp_budget_until_ms"],
            serde_json::Value::Null,
            "zero clears the expiry too"
        );
        assert_eq!(cleared["allowance_today"], 1000);

        for body in [
            serde_json::json!({"daily_token_budget": -1}),
            serde_json::json!({"daily_token_budget": 10_000_000_001_i64}),
            serde_json::json!({"temp_budget_extra": -5}),
            serde_json::json!({"temp_budget_extra": 10_000_000_001_i64}),
        ] {
            let response = router
                .clone()
                .oneshot(http("PATCH", format!("/api/v1/bots/{id}"), Some(body)))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert_eq!(json_body(response).await["code"], "invalid_budget");
        }

        let now = now_ms();
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                format!("/api/v1/bots/{id}/temp-increase"),
                Some(serde_json::json!({"extra": 123})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let increased = json_body(response).await;
        assert_eq!(increased["temp_budget_extra"], 123);
        let until = increased["temp_budget_until_ms"].as_i64().unwrap();
        let zone = LocalDay::from_timezone_name(Some("America/New_York"));
        assert_eq!(until, zone.next_midnight_ms(now));
        assert!(until > now);
        assert_eq!(increased["allowance_today"], 1123);

        let response = router
            .clone()
            .oneshot(http(
                "POST",
                format!("/api/v1/bots/{id}/temp-increase"),
                Some(serde_json::json!({"extra": -1})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(json_body(response).await["code"], "invalid_budget");

        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots/missing/temp-increase".into(),
                Some(serde_json::json!({"extra": 1})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(json_body(response).await["code"], "bot_not_found");

        let response = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{id}/retire"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = router
            .oneshot(http(
                "POST",
                format!("/api/v1/bots/{id}/temp-increase"),
                Some(serde_json::json!({"extra": 1})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_not_active");
    }

    #[tokio::test]
    async fn bot_usage_lists_newest_first_and_validates_the_window() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        let bot = json_body(response).await;
        let id = bot["id"].as_str().unwrap().to_owned();
        for (call_index, day, input, output, cached) in [
            (1_i64, "2026-11-11", 10_i64, 4_i64, 2_i64),
            (2, "2026-11-12", 20, 6, 0),
            (3, "2026-11-13", 30, 8, 5),
        ] {
            state
                .store
                .charge_bot_call(
                    id.clone(),
                    format!("run-{call_index}"),
                    eggui_store::BotWorkSource::Run,
                    call_index,
                    day.into(),
                    BotUsageCharge {
                        input_tokens: input,
                        output_tokens: output,
                        cached_tokens: cached,
                        source: eggui_store::BotUsageSource::Provider,
                    },
                )
                .await
                .unwrap();
        }

        let response = router
            .clone()
            .oneshot(http("GET", format!("/api/v1/bots/{id}/usage?days=2"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let rows = json_body(response).await;
        assert_eq!(rows.as_array().unwrap().len(), 2);
        assert_eq!(rows[0]["day"], "2026-11-13");
        assert_eq!(rows[0]["input_tokens"], 30);
        assert_eq!(rows[0]["output_tokens"], 8);
        assert_eq!(rows[0]["cached_tokens"], 5);
        assert_eq!(rows[0]["model_calls"], 1);
        assert_eq!(rows[1]["day"], "2026-11-12");

        let response = router
            .clone()
            .oneshot(http("GET", format!("/api/v1/bots/{id}/usage"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(json_body(response).await.as_array().unwrap().len(), 3);

        for days in ["0", "91"] {
            let response = router
                .clone()
                .oneshot(http(
                    "GET",
                    format!("/api/v1/bots/{id}/usage?days={days}"),
                    None,
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "days={days}");
            assert_eq!(json_body(response).await["code"], "invalid_days");
        }
        // A non-numeric query is rejected by the extractor before the handler.
        let response = router
            .clone()
            .oneshot(http(
                "GET",
                format!("/api/v1/bots/{id}/usage?days=nope"),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        let response = router
            .oneshot(http("GET", "/api/v1/bots/missing/usage".into(), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(json_body(response).await["code"], "bot_not_found");
    }

    #[tokio::test]
    async fn bot_payloads_report_unmetered_calls_today_and_per_day() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        let bot = json_body(response).await;
        let id = bot["id"].as_str().unwrap().to_owned();
        assert_eq!(bot["unmetered_today"], 0);

        let zone = LocalDay::for_state(&state).await;
        let day = zone.day_key(now_ms());
        state
            .store
            .charge_bot_call(
                id.clone(),
                "run-1".into(),
                eggui_store::BotWorkSource::Run,
                1,
                day.clone(),
                BotUsageCharge::reported(Some(10), Some(5), None),
            )
            .await
            .unwrap();
        state
            .store
            .charge_bot_call(
                id.clone(),
                "run-1".into(),
                eggui_store::BotWorkSource::Run,
                2,
                day.clone(),
                BotUsageCharge::reported(None, None, None),
            )
            .await
            .unwrap();

        let response = router
            .clone()
            .oneshot(http("GET", format!("/api/v1/bots/{id}"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let one = json_body(response).await;
        assert_eq!(one["usage_today"], 15, "the unmetered call charges zero");
        assert_eq!(one["unmetered_today"], 1);

        let response = router
            .clone()
            .oneshot(http("GET", "/api/v1/bots".into(), None))
            .await
            .unwrap();
        let list = json_body(response).await;
        assert_eq!(list[0]["unmetered_today"], 1);

        let response = router
            .clone()
            .oneshot(http("GET", format!("/api/v1/bots/{id}/usage"), None))
            .await
            .unwrap();
        let rows = json_body(response).await;
        assert_eq!(rows[0]["day"], day);
        assert_eq!(rows[0]["model_calls"], 2);
        assert_eq!(rows[0]["unmetered_calls"], 1);
        assert_eq!(rows[0]["input_tokens"], 10);
        assert_eq!(rows[0]["output_tokens"], 5);
    }

    /// A local provider that streams one answer and never sends a `usage`
    /// field, like the browser gate's `bot-unmetered-model`.
    async fn unmetered_chat() -> Response {
        let chunks = vec![
            Ok::<_, std::convert::Infallible>(Bytes::from_static(
                b"data: {\"choices\":[{\"delta\":{\"content\":\"hello\"},\"finish_reason\":\"stop\"}]}\n\n",
            )),
            Ok(Bytes::from_static(b"data: [DONE]\n\n")),
        ];
        Response::builder()
            .header(axum::http::header::CONTENT_TYPE, "text/event-stream")
            .body(Body::from_stream(futures_util::stream::iter(chunks)))
            .unwrap()
    }

    #[tokio::test]
    async fn a_bot_run_through_the_live_drain_charges_one_unmetered_call() {
        let directory = tempfile::tempdir().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let app = axum::Router::new()
                .route("/v1/chat/completions", axum::routing::post(unmetered_chat));
            let _ = axum::serve(listener, app).await;
        });

        let catalog =
            eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
                .await
                .unwrap();
        let connection = catalog
            .create(eggui_integrations::catalog::ConnectionInput {
                name: "Unmetered".into(),
                base_url: format!("http://{address}/v1"),
                models_url: None,
                api_key_env: None,
                api_key: None,
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .await
            .unwrap();
        let providers = eggui_integrations::ProviderManager {
            catalog: catalog.catalog,
            backend: std::sync::Arc::new(eggui_integrations::openai::OpenAiCompatible::default()),
        };
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let bot = store.create_bot(Some("Scout".into())).await.unwrap();
        let started = store
            .begin_run(eggui_store::BeginRun {
                scheduled_task_run_id: None,
                conversation_id: bot.conversation_id.clone(),
                user_content: "hello".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: connection.id.clone(),
                model_id: "bot-unmetered-model".into(),
            })
            .await
            .unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store.clone());

        crate::dispatch_run(state.clone(), started.run.clone())
            .await
            .unwrap();
        server.abort();

        // The decoder emits one empty Usage event, so the drain writes exactly
        // one `none` charge instead of losing the call.
        let zone = LocalDay::for_state(&state).await;
        let day = zone.day_key(now_ms());
        assert_eq!(
            state
                .store
                .bot_unmetered_calls(bot.id.clone(), day)
                .await
                .unwrap(),
            1
        );
        let budget = state
            .store
            .bot_budget(bot.id.clone(), zone.day_key(now_ms()), now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(budget.used_today, 0, "an unmetered call charges zero");
        let usage = state.store.list_bot_usage(bot.id.clone(), 1).await.unwrap();
        assert_eq!(usage[0].model_calls, 1);
        assert_eq!(usage[0].unmetered_calls, 1);

        let router = app(state.clone());
        let response = router
            .oneshot(http("GET", format!("/api/v1/bots/{}", bot.id), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let payload = json_body(response).await;
        assert_eq!(payload["unmetered_today"], 1);
        assert_eq!(payload["usage_today"], 0);
    }

    #[tokio::test]
    async fn bot_conversation_and_folder_guards_stay_narrow() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());
        let ordinary = state.store.create_folder("Ordinary".into()).await.unwrap();
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        let bot = json_body(response).await;
        let conversation_id = bot["conversation_id"].as_str().unwrap().to_owned();
        let folder_id = bot["folder_id"].as_str().unwrap().to_owned();

        let response = router
            .clone()
            .oneshot(http(
                "PUT",
                format!("/api/v1/conversations/{conversation_id}/folder"),
                Some(serde_json::json!({"folder_id": ordinary.id})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_conversation_locked");

        let response = router
            .clone()
            .oneshot(http(
                "DELETE",
                format!("/api/v1/conversations/{conversation_id}/folder"),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_conversation_locked");

        let response = router
            .clone()
            .oneshot(http("DELETE", format!("/api/v1/folders/{folder_id}"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["code"], "bot_folder_locked");
        assert!(
            state
                .store
                .get_bot(bot["id"].as_str().unwrap().to_owned())
                .await
                .unwrap()
                .is_some()
        );

        // The guard is about the bot folder only: an ordinary project still
        // deletes through the same route.
        let response = router
            .oneshot(http(
                "DELETE",
                format!("/api/v1/folders/{}", ordinary.id),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn deleting_a_bot_conversation_is_refused_and_an_ordinary_chat_still_deletes() {
        let (_directory, state) = test_state().await;
        let router = app(state.clone());
        let bot = create_bot(&router, "Scout").await;
        let id = bot["id"].as_str().unwrap().to_owned();
        let conversation_id = bot["conversation_id"].as_str().unwrap().to_owned();
        let ordinary = state.store.create_conversation().await.unwrap();

        let response = router
            .clone()
            .oneshot(http(
                "DELETE",
                format!("/api/v1/conversations/{conversation_id}"),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let refused = json_body(response).await;
        assert_eq!(refused["code"], "bot_conversation_locked");
        assert!(
            refused["message"]
                .as_str()
                .unwrap()
                .contains("delete the bot"),
            "the refusal points at the bot delete action"
        );
        // The refusal changes nothing: the bot and its conversation remain, so
        // the bot delete route can still stop the workspace and remove files.
        assert!(
            state
                .store
                .get_conversation(conversation_id.clone())
                .await
                .unwrap()
                .is_some()
        );
        assert!(state.store.get_bot(id).await.unwrap().is_some());

        // An ordinary chat still deletes through the same route.
        let response = router
            .oneshot(http(
                "DELETE",
                format!("/api/v1/conversations/{}", ordinary.id),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(
            state
                .store
                .get_conversation(ordinary.id)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn start_run_refuses_a_bot_conversation_whose_budget_is_spent() {
        let (_directory, state) = test_state().await;
        let connection = state
            .providers
            .create(eggui_integrations::catalog::ConnectionInput {
                name: "fixture".into(),
                base_url: "http://127.0.0.1:9/v1".into(),
                models_url: None,
                api_key_env: None,
                api_key: None,
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .await
            .unwrap();
        let router = app(state.clone());
        let response = router
            .clone()
            .oneshot(http(
                "POST",
                "/api/v1/bots".into(),
                Some(serde_json::json!({"name": "Scout"})),
            ))
            .await
            .unwrap();
        let bot = json_body(response).await;
        let id = bot["id"].as_str().unwrap().to_owned();
        let conversation_id = bot["conversation_id"].as_str().unwrap().to_owned();

        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({"daily_token_budget": 0})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let response = router
            .oneshot(http(
                "POST",
                format!("/api/v1/conversations/{conversation_id}/runs"),
                Some(serde_json::json!({
                    "user_content": "continue",
                    "model_connection_id": connection.id,
                    "model_id": "fixture-model"
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let body = json_body(response).await;
        assert_eq!(body["code"], "bot_budget_exhausted");
        assert!(
            body["message"]
                .as_str()
                .unwrap()
                .contains("daily token budget"),
            "{body}"
        );
    }

    #[tokio::test]
    async fn the_wake_route_enqueues_and_coalesces_into_the_open_wake() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        let router = app(state.clone());
        let first = router
            .clone()
            .oneshot(http(
                "POST",
                format!("/api/v1/bots/{}/wake", bot.id),
                Some(serde_json::json!({"reason": "Check the build."})),
            ))
            .await
            .unwrap();
        assert_eq!(first.status(), StatusCode::ACCEPTED);
        let first = response_json(first).await;
        assert_eq!(first["state"], "queued");
        assert_eq!(first["trigger"], "manual");
        assert_eq!(first["reason"], "Check the build.");
        for key in [
            "id",
            "bot_id",
            "trigger",
            "reason",
            "state",
            "scheduled_for_ms",
            "claimed_at_ms",
            "started_at_ms",
            "finished_at_ms",
            "run_id",
            "error_code",
            "error_message",
            "created_at_ms",
        ] {
            assert!(first.get(key).is_some(), "missing wake field {key}");
        }

        let second = router
            .clone()
            .oneshot(http(
                "POST",
                format!("/api/v1/bots/{}/wake", bot.id),
                Some(serde_json::json!({"reason": "Review the notes."})),
            ))
            .await
            .unwrap();
        assert_eq!(second.status(), StatusCode::ACCEPTED);
        let second = response_json(second).await;
        assert_eq!(second["id"], first["id"], "one open wake per bot");
        assert!(
            second["reason"]
                .as_str()
                .unwrap()
                .contains("Review the notes.")
        );

        // An empty body uses the fixed manual reason.
        let defaulted = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{}/wake", bot.id), None))
            .await
            .unwrap();
        assert_eq!(defaulted.status(), StatusCode::ACCEPTED);
        assert!(
            response_json(defaulted).await["reason"]
                .as_str()
                .unwrap()
                .contains("Manual wake")
        );

        let detail = router
            .clone()
            .oneshot(http("GET", format!("/api/v1/bots/{}", bot.id), None))
            .await
            .unwrap();
        let detail = response_json(detail).await;
        assert_eq!(detail["wake_cap_per_day"], 288);
        assert_eq!(detail["wakes_today"], 1);
        assert_eq!(detail["wake_running"], false);
        assert_eq!(
            detail["next_wake_at_ms"], first["scheduled_for_ms"],
            "the pending manual wake is the bot's next wake"
        );

        // A claimed or running wake flips the working indicator.
        let connection = rusqlite::Connection::open(state.store.path()).unwrap();
        connection
            .execute(
                "UPDATE bot_wakes SET state='running' WHERE bot_id=?1",
                rusqlite::params![bot.id],
            )
            .unwrap();
        drop(connection);
        let running = router
            .oneshot(http("GET", format!("/api/v1/bots/{}", bot.id), None))
            .await
            .unwrap();
        assert_eq!(response_json(running).await["wake_running"], true);
    }

    #[tokio::test]
    async fn the_wake_route_refuses_an_unknown_or_inactive_bot() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        state.store.pause_bot(bot.id.clone(), None).await.unwrap();
        let router = app(state.clone());
        let paused = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{}/wake", bot.id), None))
            .await
            .unwrap();
        assert_eq!(paused.status(), StatusCode::CONFLICT);
        assert_eq!(response_json(paused).await["code"], "bot_not_active");

        let missing = router
            .oneshot(http("POST", "/api/v1/bots/no-such-bot/wake".into(), None))
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        assert_eq!(response_json(missing).await["code"], "bot_not_found");
    }

    #[tokio::test]
    async fn the_wake_route_refuses_a_bot_with_no_budget() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        state
            .store
            .set_bot_budget(bot.id.clone(), Some(0), None)
            .await
            .unwrap();
        let response = app(state)
            .oneshot(http("POST", format!("/api/v1/bots/{}/wake", bot.id), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            response_json(response).await["code"],
            "bot_budget_exhausted"
        );
    }

    #[tokio::test]
    async fn the_wake_history_is_newest_first_and_rejects_an_unknown_bot() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        state
            .store
            .set_bot_model_binding(bot.id.clone(), "connection".into(), "fixture-model".into())
            .await
            .unwrap();
        let now = now_ms();
        let zone = LocalDay::for_state(&state).await;
        let (start, end) = zone.day_bounds_ms(now);
        let first = state
            .store
            .enqueue_bot_wake(
                bot.id.clone(),
                "timer".into(),
                "First wake.".into(),
                now,
                start,
                end,
            )
            .await
            .unwrap();
        let claimed = state
            .store
            .claim_due_bot_wake(now, zone.day_key(now), 2)
            .await
            .unwrap()
            .unwrap();
        state
            .store
            .finish_bot_wake(
                claimed.id,
                claimed.lease_token,
                "completed".into(),
                None,
                None,
                None,
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        state
            .store
            .enqueue_bot_wake(
                bot.id.clone(),
                "manual".into(),
                "Second wake.".into(),
                now + 60_000,
                start,
                end,
            )
            .await
            .unwrap();
        let router = app(state.clone());
        let response = router
            .clone()
            .oneshot(http(
                "GET",
                format!("/api/v1/bots/{}/wakes?limit=1000", bot.id),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let history = response_json(response).await;
        assert_eq!(history.as_array().unwrap().len(), 2);
        assert_eq!(history[0]["reason"], "Second wake.", "newest first");
        assert_eq!(history[1]["id"], first.id);
        assert_eq!(history[1]["state"], "completed");

        let missing = router
            .oneshot(http("GET", "/api/v1/bots/no-such-bot/wakes".into(), None))
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn an_owner_start_binds_the_model_and_cancels_the_queued_wake() {
        let (_directory, state) = test_state().await;
        let connection = state
            .providers
            .create(eggui_integrations::catalog::ConnectionInput {
                name: "fixture".into(),
                base_url: "http://127.0.0.1:9/v1".into(),
                models_url: None,
                api_key_env: None,
                api_key: None,
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .await
            .unwrap();
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        let now = now_ms();
        let zone = LocalDay::for_state(&state).await;
        let (start, end) = zone.day_bounds_ms(now);
        let wake = state
            .store
            .enqueue_bot_wake(
                bot.id.clone(),
                "timer".into(),
                "Queued wake.".into(),
                now + 60_000,
                start,
                end,
            )
            .await
            .unwrap();
        // The owner's turn resets the no-progress streak even before any tool
        // call; seed one so the reset is observable.
        let raw = rusqlite::Connection::open(state.store.path()).unwrap();
        raw.execute(
            "UPDATE bots SET idle_wake_streak=3 WHERE id=?1",
            rusqlite::params![bot.id],
        )
        .unwrap();
        drop(raw);
        let response = app(state.clone())
            .oneshot(http(
                "POST",
                format!("/api/v1/conversations/{}/runs", bot.conversation_id),
                Some(serde_json::json!({
                    "user_content": "Here is the plan for today.",
                    "model_connection_id": connection.id,
                    "model_id": "fixture-model"
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        let binding = state
            .store
            .bot_model_binding(bot.id.clone())
            .await
            .unwrap()
            .expect("the owner run records the model");
        assert_eq!(binding.model_connection_id, connection.id);
        assert_eq!(binding.model_id, "fixture-model");
        let settled = state
            .store
            .get_bot_wake(wake.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(settled.state, "cancelled");
        assert_eq!(settled.error_code.as_deref(), Some("owner"));
        let history = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(history.len(), 2);
        let successor = history
            .iter()
            .find(|candidate| candidate.id != wake.id)
            .expect("owner preemption re-arms the displaced wake");
        assert_eq!(successor.state, "queued");
        assert_eq!(successor.trigger, "timer");
        assert!(successor.reason.starts_with("owner-rearmed:"));
        assert!(successor.scheduled_for_ms >= wake.scheduled_for_ms);
        assert_eq!(
            state
                .store
                .get_bot(bot.id.clone())
                .await
                .unwrap()
                .unwrap()
                .idle_wake_streak,
            0,
            "the owner's turn resets the no-progress streak"
        );
    }

    #[tokio::test]
    async fn maintain_enqueues_one_wake_for_live_delegated_work_without_an_open_wake() {
        let (_directory, state) = test_state().await;
        let bot = state
            .store
            .create_bot(Some("Stalled".into()))
            .await
            .unwrap();
        let connection_id = fixture_connection(&state, "fixture").await;
        state
            .store
            .set_bot_model_binding(bot.id.clone(), connection_id, "fixture-model".into())
            .await
            .unwrap();
        let connection = rusqlite::Connection::open(state.store.path()).unwrap();
        connection
            .execute(
                "UPDATE bots SET last_dream_at_ms=?2 WHERE id=?1",
                rusqlite::params![bot.id, now_ms()],
            )
            .unwrap();
        let root = state
            .store
            .get_agent_for_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .expect("the bot has a root agent");
        state
            .store
            .update_agent(
                root.id.clone(),
                eggui_store::AgentPatch {
                    slot_budget: Some(2),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = state
            .store
            .create_agent(eggui_store::NewAgent {
                kind: "lead".into(),
                parent_agent_id: root.id,
                lifetime: "persistent".into(),
                name: "Stalled lead".into(),
                instructions: None,
                slot_budget: 1,
                daily_token_budget: 5_000,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();
        let group = state
            .store
            .create_task_group(eggui_store::NewTaskGroup {
                id: None,
                lead_agent_id: lead.id.clone(),
                parent_group_id: None,
                title: "Active work".into(),
                goal: "Complete the delegated work".into(),
                priority: 3,
                budget_tokens: 1_000,
                deadline_ms: None,
            })
            .await
            .unwrap();
        state
            .store
            .transition_task_group(group.id.clone(), "active".into())
            .await
            .unwrap();
        let item = state
            .store
            .create_task_item(
                group.id,
                eggui_store::NewTaskItem {
                    id: None,
                    parent_item_id: None,
                    title: "Queued work".into(),
                    goal: "Make the work resumable".into(),
                    acceptance: "A wake is queued".into(),
                    assignee_agent_id: Some(lead.id),
                    budget_tokens: 500,
                    deadline_ms: None,
                },
            )
            .await
            .unwrap();
        state
            .store
            .patch_task_item(
                item.id,
                eggui_store::TaskItemPatch {
                    state: Some("queued".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .expect("the task item is queued");

        maintain(&state).await;
        let first = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].trigger, "task");
        assert!(first[0].reason.starts_with("stall:"));

        maintain(&state).await;
        let second = state.store.list_bot_wakes(bot.id, 10).await.unwrap();
        assert_eq!(second.len(), 1, "an unchanged stall episode is idempotent");
    }

    #[tokio::test]
    async fn a_patched_model_binding_survives_a_restart_and_drives_the_next_wake() {
        let (directory, state) = test_state().await;
        let connection_id = fixture_connection(&state, "fixture").await;
        let router = app(state.clone());
        let bot = create_bot(&router, "Scout").await;
        let id = bot["id"].as_str().unwrap().to_owned();
        let response = router
            .clone()
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({
                    "model_connection_id": connection_id,
                    "model_id": "fixture-model-new"
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        // Restart: drop every handle and reopen the same store and provider
        // catalog on disk.
        drop(router);
        drop(state);
        let providers =
            eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
                .await
                .unwrap();
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store);
        assert_eq!(
            state.store.bot_model_binding(id.clone()).await.unwrap(),
            Some(eggui_store::BotModelBinding {
                model_connection_id: connection_id.clone(),
                model_id: "fixture-model-new".into()
            })
        );
        let bot = state.store.get_bot(id).await.unwrap().unwrap();
        assert_eq!(
            bot.model_connection_id.as_deref(),
            Some(connection_id.as_str())
        );
        assert_eq!(bot.model_id.as_deref(), Some("fixture-model-new"));

        // The next wake after the restart uses the pair the owner saved.
        let wake_id = enqueue_due_wake(&state, &bot.id, "Continue after a restart.").await;
        super::wakes::start_due(&state).await;
        let settled = state.store.get_bot_wake(wake_id).await.unwrap().unwrap();
        assert_ne!(
            settled.error_code.as_deref(),
            Some("no_model"),
            "the reopened binding is used, not the empty state"
        );
        let run_id = settled.run_id.expect("the wake links its run");
        let run = state.store.get_run(run_id).await.unwrap().unwrap();
        assert_eq!(run.model_connection_id, connection_id);
        assert_eq!(run.model_id, "fixture-model-new");
    }

    #[tokio::test]
    async fn a_cleared_model_binding_skips_the_next_wake_with_no_model() {
        let (_directory, state) = test_state().await;
        let connection_id = fixture_connection(&state, "fixture").await;
        let router = app(state.clone());
        let bot = create_bot(&router, "Scout").await;
        let id = bot["id"].as_str().unwrap().to_owned();
        let pair = serde_json::json!({
            "model_connection_id": connection_id,
            "model_id": "fixture-model"
        });
        let response = router
            .clone()
            .oneshot(http("PATCH", format!("/api/v1/bots/{id}"), Some(pair)))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = router
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{id}"),
                Some(serde_json::json!({
                    "model_connection_id": null,
                    "model_id": null
                })),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        // Clearing means the wake refuses exactly as a never-bound bot does.
        let wake_id = enqueue_due_wake(&state, &id, "This cannot start.").await;
        super::wakes::start_due(&state).await;
        let settled = state.store.get_bot_wake(wake_id).await.unwrap().unwrap();
        assert_eq!(settled.state, "skipped");
        assert_eq!(settled.error_code.as_deref(), Some("no_model"));
        assert!(settled.run_id.is_none());
    }

    #[tokio::test]
    async fn the_continuity_route_returns_the_note_schedule_and_summary_state() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        let router = app(state.clone());

        let response = router
            .clone()
            .oneshot(http(
                "GET",
                format!("/api/v1/bots/{}/continuity", bot.id),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let payload = response_json(response).await;
        assert_eq!(payload["bot_id"], bot.id);
        assert_eq!(payload["continuity"], serde_json::Value::Null);
        assert_eq!(payload["continuity_version"], 0);
        assert_eq!(payload["last_dream_at_ms"], serde_json::Value::Null);
        assert_eq!(payload["dream_hour"], 3);
        assert_eq!(payload["summary_version"], 0);
        assert_eq!(payload["summary_updated_at_ms"], serde_json::Value::Null);
        assert_eq!(
            payload["summary_through_message_id"],
            serde_json::Value::Null
        );

        state
            .store
            .set_bot_continuity(
                bot.id.clone(),
                "Keep the release notes short.".into(),
                false,
            )
            .await
            .unwrap();
        let detail = state
            .store
            .get_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        let branch_id = detail.conversation.selected_branch_id;
        let through = detail.messages.last().unwrap().id.clone();
        state
            .store
            .apply_conversation_summary_archiving(
                bot.conversation_id.clone(),
                branch_id,
                through.clone(),
                "The owner is preparing a release.".into(),
                0,
                0,
            )
            .await
            .unwrap();

        let response = router
            .oneshot(http(
                "GET",
                format!("/api/v1/bots/{}/continuity", bot.id),
                None,
            ))
            .await
            .unwrap();
        let payload = response_json(response).await;
        assert_eq!(payload["continuity"], "Keep the release notes short.");
        assert_eq!(payload["continuity_version"], 1);
        assert_eq!(payload["summary_version"], 1);
        assert!(payload["summary_updated_at_ms"].is_i64());
        assert_eq!(payload["summary_through_message_id"], through);
    }

    #[tokio::test]
    async fn the_dream_route_enqueues_coalesces_and_refuses_inactive_or_spent_bots() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        let router = app(state.clone());

        let first = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{}/dream", bot.id), None))
            .await
            .unwrap();
        assert_eq!(first.status(), StatusCode::ACCEPTED);
        let first = response_json(first).await;
        assert_eq!(first["trigger"], "dream");
        assert_eq!(first["state"], "queued");
        assert!(first["reason"].as_str().unwrap().contains("owner"));

        let second = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{}/dream", bot.id), None))
            .await
            .unwrap();
        assert_eq!(second.status(), StatusCode::ACCEPTED);
        let second = response_json(second).await;
        assert_eq!(second["id"], first["id"], "one open wake per bot");

        state.store.pause_bot(bot.id.clone(), None).await.unwrap();
        let paused = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{}/dream", bot.id), None))
            .await
            .unwrap();
        assert_eq!(paused.status(), StatusCode::CONFLICT);
        assert_eq!(response_json(paused).await["code"], "bot_not_active");
        state.store.resume_bot(bot.id.clone()).await.unwrap();

        state
            .store
            .set_bot_budget(bot.id.clone(), Some(0), None)
            .await
            .unwrap();
        let spent = router
            .clone()
            .oneshot(http("POST", format!("/api/v1/bots/{}/dream", bot.id), None))
            .await
            .unwrap();
        assert_eq!(spent.status(), StatusCode::CONFLICT);
        assert_eq!(response_json(spent).await["code"], "bot_budget_exhausted");

        // A dream requested while a timer wake is open upgrades that wake's
        // trigger instead of silently running a timer brief.
        let other = state.store.create_bot(Some("Nova".into())).await.unwrap();
        let now = now_ms();
        let zone = LocalDay::for_state(&state).await;
        let (start, end) = zone.day_bounds_ms(now);
        let timer = state
            .store
            .enqueue_bot_wake(
                other.id.clone(),
                "timer".into(),
                "Check the build.".into(),
                now + 60_000,
                start,
                end,
            )
            .await
            .unwrap();
        let merged = router
            .oneshot(http(
                "POST",
                format!("/api/v1/bots/{}/dream", other.id),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(merged.status(), StatusCode::ACCEPTED);
        let merged = response_json(merged).await;
        assert_eq!(merged["id"], timer.id);
        assert_eq!(merged["trigger"], "dream");
        assert!(
            merged["reason"]
                .as_str()
                .unwrap()
                .contains("Check the build.")
        );
    }

    #[tokio::test]
    async fn the_dream_route_refuses_the_daily_wake_cap() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        state
            .store
            .set_bot_model_binding(bot.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        let connection = rusqlite::Connection::open(state.store.path()).unwrap();
        connection
            .execute("UPDATE bots SET wake_cap_per_day=1 WHERE id=?1", [&bot.id])
            .unwrap();
        drop(connection);
        let now = now_ms();
        let zone = LocalDay::for_state(&state).await;
        let (start, end) = zone.day_bounds_ms(now);
        let wake = state
            .store
            .enqueue_bot_wake(
                bot.id.clone(),
                "timer".into(),
                "The only wake today.".into(),
                now,
                start,
                end,
            )
            .await
            .unwrap();
        let claimed = state
            .store
            .claim_due_bot_wake(now, zone.day_key(now), 2)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(claimed.id, wake.id);
        state
            .store
            .finish_bot_wake(
                wake.id,
                claimed.lease_token,
                "completed".into(),
                None,
                None,
                None,
                0,
                i64::MAX,
            )
            .await
            .unwrap();

        let response = app(state)
            .oneshot(http("POST", format!("/api/v1/bots/{}/dream", bot.id), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(response_json(response).await["code"], "bot_wake_limit");
    }

    #[tokio::test]
    async fn dream_hour_patch_accepts_a_local_hour_and_refuses_outside_the_range() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        let router = app(state.clone());
        for hour in [0, 23, 5] {
            let response = router
                .clone()
                .oneshot(http(
                    "PATCH",
                    format!("/api/v1/bots/{}", bot.id),
                    Some(serde_json::json!({"dream_hour": hour})),
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "hour {hour}");
            assert_eq!(response_json(response).await["dream_hour"], hour);
        }
        for hour in [-1, 24, 99] {
            let response = router
                .clone()
                .oneshot(http(
                    "PATCH",
                    format!("/api/v1/bots/{}", bot.id),
                    Some(serde_json::json!({"dream_hour": hour})),
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "hour {hour}");
            assert_eq!(response_json(response).await["code"], "invalid_dream_hour");
        }
        let response = router
            .oneshot(http(
                "PATCH",
                format!("/api/v1/bots/{}", bot.id),
                Some(serde_json::json!({})),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(response_json(response).await["code"], "empty_bot_patch");
    }

    #[tokio::test]
    async fn memory_policy_get_and_patch_share_last_maintenance_dto_shape() {
        let (_directory, state) = test_state().await;
        let bot = state
            .store
            .create_bot(Some("Memory policy".into()))
            .await
            .unwrap();

        let before = bot_memory_policy_route(state.clone(), AxumPath(bot.id.clone())).await;
        assert_eq!(before.status(), StatusCode::OK);
        let before = response_json(before).await;
        assert_eq!(before["last_maintenance"], serde_json::Value::Null);

        state
            .store
            .run_bot_memory_maintenance(bot.id.clone(), 1_000)
            .await
            .unwrap();
        let after = bot_memory_policy_route(state.clone(), AxumPath(bot.id.clone())).await;
        assert_eq!(after.status(), StatusCode::OK);
        let after = response_json(after).await;
        assert_eq!(
            after["last_maintenance"]["ran_at_ms"].as_f64(),
            Some(1_000.0)
        );

        let patched = patch_bot_memory_policy_route(
            state,
            AxumPath(bot.id),
            Json(PatchBotMemoryPolicyRequest {
                quota_items: Some(1_000),
                ..Default::default()
            }),
        )
        .await;
        assert_eq!(patched.status(), StatusCode::OK);
        let patched = response_json(patched).await;
        assert_eq!(patched["last_maintenance"], after["last_maintenance"]);
        let fields = |value: &serde_json::Value| {
            value
                .as_object()
                .expect("policy DTO is an object")
                .keys()
                .cloned()
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(fields(&before), fields(&after));
        assert_eq!(fields(&after), fields(&patched));
    }

    #[tokio::test]
    async fn memory_episodes_route_returns_empty_dto_and_clamps_limit() {
        let (_directory, state) = test_state().await;
        let bot = state
            .store
            .create_bot(Some("Memory episodes".into()))
            .await
            .unwrap();
        let response = bot_memory_episodes_route(
            state,
            AxumPath(bot.id),
            Query(MemoryEpisodesQuery {
                retention: None,
                limit: Some(0),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response_json(response).await,
            serde_json::json!({
                "episodes": [],
                "counts": {},
                "node_counts": {},
            })
        );
        assert_eq!(memory_episodes_limit(None), 50);
        assert_eq!(memory_episodes_limit(Some(0)), 1);
        assert_eq!(memory_episodes_limit(Some(201)), 200);
    }

    #[test]
    fn memory_episode_and_policy_dto_serde_goldens() {
        let episode = memory_episode_dto(eggui_store::BotMemoryEpisodeRecord {
            id: "episode-1".into(),
            title: "Release".into(),
            summary: "Verified release".into(),
            source: "task".into(),
            retention_class: "hot".into(),
            started_at_ms: 10,
            ended_at_ms: 20,
        });
        let episodes = client_dto::BotMemoryEpisodesResponse {
            episodes: vec![episode],
            counts: [("hot".into(), 1.0)].into(),
            node_counts: [("warm".into(), 2.0)].into(),
        };
        assert_eq!(
            serde_json::to_value(episodes).unwrap(),
            serde_json::json!({
                "episodes": [{
                    "id": "episode-1",
                    "title": "Release",
                    "summary": "Verified release",
                    "source": "task",
                    "retention_class": "hot",
                    "started_at_ms": 10.0,
                    "ended_at_ms": 20.0,
                }],
                "counts": {"hot": 1.0},
                "node_counts": {"warm": 2.0},
            })
        );

        let policy = client_dto::BotMemoryPolicy {
            bot_id: "bot-1".into(),
            quota_items: 1.0,
            quota_episodes: 2.0,
            quota_nodes: 3.0,
            quota_bytes: 4.0,
            warm_episode_days: 5.0,
            cold_episode_days: 6.0,
            updated_at_ms: 7.0,
            last_maintenance: Some(client_dto::BotMemoryMaintenance {
                bot_id: "bot-1".into(),
                ran_at_ms: 8.0,
                items: 9.0,
                episodes: 10.0,
                nodes: 11.0,
                bytes: 12.0,
                rollups: 13.0,
                demoted_episodes: 14.0,
                demoted_nodes: 15.0,
                quota_exceeded: true,
                updated_at_ms: 8.0,
            }),
        };
        assert_eq!(
            serde_json::to_value(policy).unwrap(),
            serde_json::json!({
                "bot_id": "bot-1",
                "quota_items": 1.0,
                "quota_episodes": 2.0,
                "quota_nodes": 3.0,
                "quota_bytes": 4.0,
                "warm_episode_days": 5.0,
                "cold_episode_days": 6.0,
                "updated_at_ms": 7.0,
                "last_maintenance": {
                    "bot_id": "bot-1",
                    "ran_at_ms": 8.0,
                    "items": 9.0,
                    "episodes": 10.0,
                    "nodes": 11.0,
                    "bytes": 12.0,
                    "rollups": 13.0,
                    "demoted_episodes": 14.0,
                    "demoted_nodes": 15.0,
                    "quota_exceeded": true,
                    "updated_at_ms": 8.0,
                },
            })
        );
    }

    #[tokio::test]
    async fn wake_cap_patch_sets_the_owner_ceiling_and_refuses_outside_the_range() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        assert_eq!(bot.wake_cap_per_day, 288);
        let router = app(state.clone());
        for cap in [1, 288, 24] {
            let response = router
                .clone()
                .oneshot(http(
                    "PATCH",
                    format!("/api/v1/bots/{}", bot.id),
                    Some(serde_json::json!({"wake_cap_per_day": cap})),
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "cap {cap}");
            assert_eq!(response_json(response).await["wake_cap_per_day"], cap);
        }
        for cap in [0, 289, -1] {
            let response = router
                .clone()
                .oneshot(http(
                    "PATCH",
                    format!("/api/v1/bots/{}", bot.id),
                    Some(serde_json::json!({"wake_cap_per_day": cap})),
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "cap {cap}");
            let body = response_json(response).await;
            assert_eq!(body["code"], "invalid_wake_cap");
            assert_eq!(
                body["message"],
                "The daily wake ceiling must be between 1 and 288."
            );
        }
        assert_eq!(
            state
                .store
                .get_bot(bot.id.clone())
                .await
                .unwrap()
                .unwrap()
                .wake_cap_per_day,
            24,
            "a refused patch leaves the ceiling alone"
        );
    }
}
