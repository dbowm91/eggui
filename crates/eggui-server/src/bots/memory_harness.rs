use axum::{
    Json,
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_store::{BotMemoryHarness, BotRecord, MemoryWeights, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{AppState, api_error, now_ms, store_error};
use eggui_core::client_api_dtos as client_dto;

pub(crate) use eggui_store::{ConfigError, MemoryHarnessConfig};

fn profile_source(source: &str) -> client_dto::BotMemoryProfileSource {
    match source {
        "bot" => client_dto::BotMemoryProfileSource::Bot,
        // Memory M022: an expired, unsettled canary resolves to the previous
        // profile, which is neither the bot overlay nor the default.
        "canary_unsettled" => client_dto::BotMemoryProfileSource::CanaryUnsettled,
        _ => client_dto::BotMemoryProfileSource::Default,
    }
}

fn profile_status(status: &str) -> client_dto::MemoryHarnessProfileStatus {
    use client_dto::MemoryHarnessProfileStatus as Status;
    match status {
        "draft" => Status::Draft,
        "candidate" => Status::Candidate,
        "active" => Status::Active,
        "previous" => Status::Previous,
        "reverted" => Status::Reverted,
        "retired" => Status::Retired,
        _ => Status::Default,
    }
}

fn profile_created_by(created_by: &str) -> client_dto::MemoryHarnessProfileCreatedBy {
    match created_by {
        "owner" => client_dto::MemoryHarnessProfileCreatedBy::Owner,
        _ => client_dto::MemoryHarnessProfileCreatedBy::System,
    }
}

fn run_kind(kind: &str) -> client_dto::MemoryHarnessRunKind {
    match kind {
        "canary" => client_dto::MemoryHarnessRunKind::Canary,
        _ => client_dto::MemoryHarnessRunKind::Shadow,
    }
}

fn run_status(status: &str) -> client_dto::MemoryHarnessRunStatus {
    use client_dto::MemoryHarnessRunStatus as Status;
    match status {
        "running" => Status::Running,
        "completed" => Status::Completed,
        "failed" => Status::Failed,
        "reverted" => Status::Reverted,
        _ => Status::Queued,
    }
}

fn edit_decision(decision: &str) -> client_dto::MemoryHarnessEditDecision {
    use client_dto::MemoryHarnessEditDecision as Decision;
    match decision {
        "rejected" => Decision::Rejected,
        "applied" => Decision::Applied,
        "reverted" => Decision::Reverted,
        "kept" => Decision::Kept,
        _ => Decision::Proposed,
    }
}

fn edit_canary_result(result: &str) -> Option<client_dto::MemoryHarnessEditCanaryResult> {
    use client_dto::MemoryHarnessEditCanaryResult as Result;
    match result {
        "pending" => Some(Result::Pending),
        "passed" => Some(Result::Passed),
        "regressed" => Some(Result::Regressed),
        "unmeasured" => Some(Result::Unmeasured),
        _ => None,
    }
}

fn harness_profile_dto(
    profile: eggui_store::MemoryHarnessProfile,
) -> client_dto::MemoryHarnessProfile {
    client_dto::MemoryHarnessProfile {
        id: profile.id,
        name: profile.name,
        version: profile.version as f64,
        status: profile_status(&profile.status),
        model_key: profile.model_key,
        parent_profile_id: profile.parent_profile_id,
        config_json: profile.config_json,
        created_by: profile_created_by(&profile.created_by),
        created_at_ms: profile.created_at_ms as f64,
        applied_at_ms: profile.applied_at_ms.map(|value| value as f64),
        canary_until_ms: profile.canary_until_ms.map(|value| value as f64),
        retired_at_ms: profile.retired_at_ms.map(|value| value as f64),
    }
}

fn harness_run_dto(run: eggui_store::MemoryHarnessRun) -> client_dto::MemoryHarnessRun {
    client_dto::MemoryHarnessRun {
        id: run.id,
        profile_id: run.profile_id,
        bot_id: run.bot_id,
        model_key: run.model_key,
        kind: run_kind(&run.kind),
        window_start_ms: run.window_start_ms as f64,
        window_end_ms: run.window_end_ms as f64,
        metrics_json: run.metrics_json,
        cost_tokens: run.cost_tokens as f64,
        status: run_status(&run.status),
        created_at_ms: run.created_at_ms as f64,
    }
}

pub(super) fn memory_harness_edit_dto(
    edit: eggui_store::MemoryHarnessEdit,
) -> client_dto::MemoryHarnessEdit {
    client_dto::MemoryHarnessEdit {
        id: edit.id,
        candidate_id: edit.candidate_id,
        bot_id: edit.bot_id,
        profile_id: edit.profile_id,
        previous_profile_id: edit.previous_profile_id,
        model_key: edit.model_key,
        group_id: edit.group_id,
        item_id: edit.item_id,
        problem_key: edit.problem_key,
        rationale: edit.rationale,
        predicted_outcome: edit.predicted_outcome,
        observed_outcome: edit.observed_outcome,
        evaluation_context_json: edit.evaluation_context_json,
        evidence_json: edit.evidence_json,
        decision: edit_decision(&edit.decision),
        canary_result: edit.canary_result.as_deref().and_then(edit_canary_result),
        created_at_ms: edit.created_at_ms as f64,
        applied_at_ms: edit.applied_at_ms.map(|value| value as f64),
        settled_at_ms: edit.settled_at_ms.map(|value| value as f64),
    }
}

fn harness_config_dto(config: MemoryHarnessConfig) -> client_dto::MemoryHarnessConfig {
    client_dto::MemoryHarnessConfig {
        relevance_weight: config.relevance_weight,
        importance_weight: config.importance_weight,
        recency_weight: config.recency_weight,
        confidence_weight: config.confidence_weight,
        use_weight: config.use_weight,
        pinned_weight: config.pinned_weight,
        profile_weight: config.profile_weight,
        owner_evidence_weight: config.owner_evidence_weight,
        project_scope_weight: config.project_scope_weight,
        candidate_limit: config.candidate_limit,
        block_bytes: config.block_bytes,
        owner_context_bytes: config.owner_context_bytes,
        owner_context_items: config.owner_context_items,
        unused_retention_days: config.unused_retention_days,
        consolidation_jaccard: config.consolidation_jaccard,
        episode_rollup_threshold: config.episode_rollup_threshold,
        warm_episode_days: config.warm_episode_days,
        extraction_debounce_seconds: config.extraction_debounce_seconds,
        query_expansion_enabled: config.query_expansion_enabled,
        second_pass_enabled: config.second_pass_enabled,
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Fallback {
    Disabled,
    ModelMismatch,
    MissingProfile,
    RetiredProfile,
    RevertedProfile,
    InvalidProfile,
    InactiveProfile,
    StoreUnavailable,
    CanaryUnsettled,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedMemoryHarness {
    pub config: MemoryHarnessConfig,
    pub profile_id: String,
    pub profile_version: i64,
    pub config_hash: String,
    pub model_key: String,
    pub enabled: bool,
    pub paused: bool,
    pub source: &'static str,
    reason: Option<Fallback>,
}

pub(crate) fn model_key(bot: &BotRecord) -> String {
    match (bot.model_connection_id.as_deref(), bot.model_id.as_deref()) {
        (Some(connection), Some(model)) => format!("{connection}:{model}"),
        _ => String::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn resolved(
    config: MemoryHarnessConfig,
    profile_id: String,
    profile_version: i64,
    model_key: String,
    enabled: bool,
    paused: bool,
    source: &'static str,
    reason: Option<Fallback>,
) -> ResolvedMemoryHarness {
    let hash = format!("{:x}", Sha256::digest(config.to_json().as_bytes()));
    ResolvedMemoryHarness {
        config,
        profile_id,
        profile_version,
        config_hash: hash,
        model_key,
        enabled,
        paused,
        source,
        reason,
    }
}

pub(crate) async fn resolve_memory_harness(
    store: &Store,
    bot: &BotRecord,
) -> ResolvedMemoryHarness {
    let key = model_key(bot);
    let settings = store
        .bot_memory_harness(bot.id.clone())
        .await
        .ok()
        .flatten();
    let enabled = settings.as_ref().is_none_or(|settings| settings.enabled);
    let paused = settings.as_ref().is_some_and(|settings| settings.paused);
    let active_id = settings.and_then(|settings| settings.active_profile_id);
    let fallback = |reason| {
        resolved(
            MemoryHarnessConfig::default(),
            "default".into(),
            1,
            key.clone(),
            enabled,
            paused,
            "default",
            reason,
        )
    };
    if !enabled {
        return fallback(Some(Fallback::Disabled));
    }
    let Some(id) = active_id else {
        return fallback(None);
    };
    let profile = match store.memory_harness_profile(id).await {
        Ok(Some(profile)) => profile,
        Ok(None) => return fallback(Some(Fallback::MissingProfile)),
        Err(_) => return fallback(Some(Fallback::StoreUnavailable)),
    };
    if profile.status == "retired" {
        return fallback(Some(Fallback::RetiredProfile));
    }
    if profile.status == "reverted" {
        return fallback(Some(Fallback::RevertedProfile));
    }
    if profile.model_key != key {
        return fallback(Some(Fallback::ModelMismatch));
    }
    if profile.status != "active" {
        return fallback(Some(Fallback::InactiveProfile));
    }
    let now = now_ms();
    let unsettled = if profile
        .canary_until_ms
        .is_some_and(|deadline| deadline <= now)
    {
        match store.list_memory_harness_canaries(bot.id.clone()).await {
            Ok(candidates) => candidates.into_iter().find(|candidate| {
                candidate.applied_profile_id.as_deref() == Some(profile.id.as_str())
                    && candidate.model_key == key
                    && candidate
                        .canary_until_ms
                        .is_some_and(|deadline| deadline <= now)
            }),
            Err(_) => return fallback(Some(Fallback::StoreUnavailable)),
        }
    } else {
        None
    };
    if let Some(candidate) = unsettled {
        let previous = match candidate.previous_profile_id {
            Some(previous_id) => match store.memory_harness_profile(previous_id).await {
                Ok(Some(previous))
                    if previous.model_key == key && previous.status == "previous" =>
                {
                    MemoryHarnessConfig::parse_json(&previous.config_json)
                        .ok()
                        .map(|config| (config, previous.id, previous.version))
                }
                _ => None,
            },
            None => None,
        };
        let (config, profile_id, version) =
            previous.unwrap_or_else(|| (MemoryHarnessConfig::default(), "default".into(), 1));
        return resolved(
            config,
            profile_id,
            version,
            key,
            enabled,
            paused,
            "canary_unsettled",
            Some(Fallback::CanaryUnsettled),
        );
    }
    match MemoryHarnessConfig::parse_json(&profile.config_json) {
        Ok(config) => resolved(
            config,
            profile.id,
            profile.version,
            key,
            enabled,
            paused,
            "bot",
            None,
        ),
        Err(_) => fallback(Some(Fallback::InvalidProfile)),
    }
}

impl ResolvedMemoryHarness {
    pub(crate) fn weights(&self) -> MemoryWeights {
        self.config.weights()
    }

    pub(crate) fn reason_text(&self) -> Option<&'static str> {
        self.reason.map(|reason| match reason {
            Fallback::Disabled => "disabled",
            Fallback::ModelMismatch => "model_mismatch",
            Fallback::MissingProfile => "missing_profile",
            Fallback::RetiredProfile => "retired_profile",
            Fallback::RevertedProfile => "reverted_profile",
            Fallback::InvalidProfile => "invalid_profile",
            Fallback::InactiveProfile => "inactive_profile",
            Fallback::StoreUnavailable => "store_unavailable",
            Fallback::CanaryUnsettled => "canary_unsettled",
        })
    }
}

fn invalid_profile(error: &ConfigError) -> Response {
    api_error(
        StatusCode::BAD_REQUEST,
        "invalid_harness_profile",
        &error.message(),
    )
}

fn harness_not_found() -> Response {
    api_error(
        StatusCode::NOT_FOUND,
        "memory_harness_profile_not_found",
        "Memory harness profile was not found.",
    )
}

fn valid_overlay_model_key(key: &str) -> bool {
    !key.is_empty() && key != "*" && key.len() <= 700 && key.contains(':')
}

async fn bot_or_error(state: &AppState, id: String) -> Result<BotRecord, Response> {
    match state.store.get_bot(id).await {
        Ok(Some(bot)) => Ok(bot),
        Ok(None) => Err(super::bot_not_found()),
        Err(_) => Err(store_error()),
    }
}

async fn memory_harness_state(state: &AppState, bot: BotRecord) -> Response {
    let stored = match state.store.bot_memory_harness(bot.id.clone()).await {
        Ok(value) => value,
        Err(_) => return store_error(),
    };
    let enabled = stored.as_ref().is_none_or(|settings| settings.enabled);
    let paused = stored.as_ref().is_some_and(|settings| settings.paused);
    let active_profile_id = stored
        .as_ref()
        .and_then(|settings| settings.active_profile_id.clone());
    let previous_profile_id = stored
        .as_ref()
        .and_then(|settings| settings.previous_profile_id.clone());
    let resolved = resolve_memory_harness(&state.store, &bot).await;
    let runs = match state
        .store
        .list_memory_harness_runs(Some(bot.id.clone()), None, 20)
        .await
    {
        Ok(runs) => runs,
        Err(_) => return store_error(),
    };
    let fallback_reason = resolved.reason_text().map(str::to_owned);
    Json(client_dto::BotMemoryHarnessState {
        bot_id: bot.id,
        enabled,
        paused,
        active_profile_id: active_profile_id.unwrap_or_else(|| "default".into()),
        previous_profile_id,
        model_key: resolved.model_key,
        profile_id: resolved.profile_id,
        profile_version: resolved.profile_version as f64,
        config_hash: resolved.config_hash,
        source: profile_source(resolved.source),
        fallback_reason,
        last_evaluation: runs.into_iter().next().map(harness_run_dto),
    })
    .into_response()
}

/// GET /api/v1/memory/harness/profiles.
pub(crate) async fn list_profiles(State(state): State<AppState>) -> Response {
    match state.store.list_memory_harness_profiles().await {
        Ok(profiles) => Json(
            profiles
                .into_iter()
                .map(harness_profile_dto)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(_) => store_error(),
    }
}

/// GET /api/v1/bots/{id}/memory-harness.
pub(crate) async fn get_bot_harness(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let bot = match bot_or_error(&state, id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    memory_harness_state(&state, bot).await
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PatchBotHarnessRequest {
    pub enabled: Option<bool>,
    pub paused: Option<bool>,
}

/// PATCH /api/v1/bots/{id}/memory-harness.
pub(crate) async fn patch_bot_harness(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<PatchBotHarnessRequest>,
) -> Response {
    let bot = match bot_or_error(&state, id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    let mut settings = match state.store.bot_memory_harness(bot.id.clone()).await {
        Ok(Some(settings)) => settings,
        Ok(None) => BotMemoryHarness {
            bot_id: bot.id.clone(),
            enabled: true,
            paused: false,
            active_profile_id: None,
            previous_profile_id: None,
            model_key: model_key(&bot),
            updated_at_ms: now_ms(),
        },
        Err(_) => return store_error(),
    };
    if let Some(enabled) = input.enabled {
        settings.enabled = enabled;
    }
    if let Some(paused) = input.paused {
        settings.paused = paused;
    }
    settings.model_key = model_key(&bot);
    settings.updated_at_ms = now_ms();
    if settings.enabled {
        if let Some(active_id) = settings.active_profile_id.clone() {
            let compatible = match state.store.memory_harness_profile(active_id.clone()).await {
                Ok(Some(profile))
                    if profile.model_key == settings.model_key && profile.status != "retired" =>
                {
                    state
                        .store
                        .has_compatible_memory_harness_evaluation(
                            active_id.clone(),
                            settings.model_key.clone(),
                        )
                        .await
                        .unwrap_or(false)
                }
                _ => false,
            };
            if !compatible {
                settings.previous_profile_id = Some(active_id);
                settings.active_profile_id = None;
            }
        } else if let Some(previous_id) = settings.previous_profile_id.clone() {
            let compatible = match state
                .store
                .memory_harness_profile(previous_id.clone())
                .await
            {
                Ok(Some(profile))
                    if profile.model_key == settings.model_key && profile.status != "retired" =>
                {
                    state
                        .store
                        .has_compatible_memory_harness_evaluation(
                            previous_id.clone(),
                            settings.model_key.clone(),
                        )
                        .await
                        .unwrap_or(false)
                }
                _ => false,
            };
            if compatible {
                settings.active_profile_id = Some(previous_id);
            }
        }
    }
    let group_active = settings.enabled && !settings.paused;
    if state.store.put_bot_memory_harness(settings).await.is_err() {
        return store_error();
    }
    super::memory_harness_development::update_group_state(&state, &bot, group_active).await;
    memory_harness_state(&state, bot).await
}

/// GET /api/v1/bots/{id}/memory-profile.
pub(crate) async fn get_bot_profile(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let bot = match bot_or_error(&state, id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    let resolved = resolve_memory_harness(&state.store, &bot).await;
    let fallback_reason = resolved.reason_text().map(str::to_owned);
    Json(client_dto::ResolvedBotMemoryProfile {
        bot_id: bot.id,
        profile_id: resolved.profile_id,
        profile_version: resolved.profile_version as f64,
        config_hash: resolved.config_hash,
        model_key: resolved.model_key,
        enabled: resolved.enabled,
        paused: resolved.paused,
        source: profile_source(resolved.source),
        fallback_reason,
        config: harness_config_dto(resolved.config),
    })
    .into_response()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AssignBotProfileRequest {
    pub profile_id: String,
}

/// PATCH /api/v1/bots/{id}/memory-profile.
pub(crate) async fn assign_bot_profile(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<AssignBotProfileRequest>,
) -> Response {
    let bot = match bot_or_error(&state, id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    let model = model_key(&bot);
    let profile_id = input.profile_id.trim();
    if profile_id.is_empty() {
        return invalid_profile(&ConfigError::InvalidType);
    }
    let next = if profile_id == "default" {
        None
    } else {
        let profile = match state
            .store
            .memory_harness_profile(profile_id.to_owned())
            .await
        {
            Ok(Some(profile)) => profile,
            Ok(None) => return harness_not_found(),
            Err(_) => return store_error(),
        };
        if profile.model_key != model {
            return api_error(
                StatusCode::CONFLICT,
                "memory_harness_model_mismatch",
                "The profile was developed for a different bot model.",
            );
        }
        if MemoryHarnessConfig::parse_json(&profile.config_json).is_err() {
            return api_error(
                StatusCode::CONFLICT,
                "invalid_harness_profile",
                "The profile is invalid and cannot be assigned.",
            );
        }
        let evaluated = state
            .store
            .has_compatible_memory_harness_evaluation(profile.id.clone(), model.clone())
            .await
            .unwrap_or(false);
        if !evaluated {
            return api_error(
                StatusCode::CONFLICT,
                "memory_harness_evaluation_required",
                "Run a compatible held-out evaluation before assigning this profile.",
            );
        }
        Some(profile.id)
    };
    match state
        .store
        .assign_bot_memory_harness_profile(bot.id.clone(), next, model, now_ms())
        .await
    {
        Ok(Some(_)) => memory_harness_state(&state, bot).await,
        Ok(None) => super::bot_not_found(),
        Err(_) => store_error(),
    }
}

/// POST /api/v1/bots/{id}/memory-harness/rollback.
pub(crate) async fn rollback_bot_profile(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let bot = match bot_or_error(&state, id).await {
        Ok(bot) => bot,
        Err(response) => return response,
    };
    let previous = match state.store.bot_memory_harness(bot.id.clone()).await {
        Ok(Some(settings)) => settings.previous_profile_id,
        Ok(None) => None,
        Err(_) => return store_error(),
    };
    let model = model_key(&bot);
    let compatible_previous = if let Some(previous) = previous {
        match state.store.memory_harness_profile(previous.clone()).await {
            Ok(Some(profile)) if profile.model_key == model && profile.status != "retired" => state
                .store
                .has_compatible_memory_harness_evaluation(previous.clone(), model.clone())
                .await
                .unwrap_or(false)
                .then_some(previous),
            _ => None,
        }
    } else {
        None
    };
    match state
        .store
        .assign_bot_memory_harness_profile(bot.id.clone(), compatible_previous, model, now_ms())
        .await
    {
        Ok(Some(_)) => memory_harness_state(&state, bot).await,
        Ok(None) => super::bot_not_found(),
        Err(_) => store_error(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateProfileRequest {
    pub name: String,
    pub model_key: String,
    #[serde(default)]
    pub parent_profile_id: Option<String>,
    pub config: Value,
}

/// POST /api/v1/memory/harness/profiles.
pub(crate) async fn create_profile(
    State(state): State<AppState>,
    Json(input): Json<CreateProfileRequest>,
) -> Response {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 80 || !valid_overlay_model_key(&input.model_key) {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_harness_profile",
            "A profile needs a 1–80 character name and a connection:model key.",
        );
    }
    let config_json = match serde_json::to_string(&input.config) {
        Ok(config) => config,
        Err(_) => return invalid_profile(&ConfigError::InvalidJson),
    };
    let config = match MemoryHarnessConfig::parse_json(&config_json) {
        Ok(config) => config,
        Err(error) => return invalid_profile(&error),
    };
    match state
        .store
        .create_memory_harness_profile(
            name.to_owned(),
            input.model_key,
            input.parent_profile_id,
            config.to_json(),
            now_ms(),
        )
        .await
    {
        Ok(profile) => (StatusCode::CREATED, Json(harness_profile_dto(profile))).into_response(),
        Err(_) => store_error(),
    }
}

/// POST /api/v1/memory/harness/profiles/{id}/retire.
pub(crate) async fn retire_profile(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state
        .store
        .retire_memory_harness_profile(id, now_ms())
        .await
    {
        Ok(true) => {
            Json(client_dto::RetireMemoryHarnessProfileResult { retired: true }).into_response()
        }
        Ok(false) => harness_not_found(),
        Err(error) if error.0.contains("immutable") => api_error(
            StatusCode::CONFLICT,
            "default_harness_immutable",
            "The default memory harness profile cannot be retired.",
        ),
        Err(_) => store_error(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateRunRequest {
    pub profile_id: String,
    #[serde(default)]
    pub bot_id: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
}

/// A small, deterministic, provider-free held-out ranking fixture. Each row is
/// [relevance, importance, recency, confidence, use, pinned, profile, owner
/// evidence, project scope]. It deliberately tests only M018's tunable weights.
const HELDOUT_CASES: [[[f64; 9]; 3]; 4] = [
    [
        [0.95, 0.55, 0.55, 0.85, 0.20, 0.0, 0.0, 1.0, 0.2],
        [0.55, 0.90, 0.85, 0.90, 0.80, 0.0, 0.0, 0.0, 0.2],
        [0.30, 0.70, 0.60, 0.65, 0.10, 0.0, 0.0, 0.0, 0.2],
    ],
    [
        [0.82, 0.82, 0.60, 0.90, 0.20, 0.0, 0.0, 1.0, 0.0],
        [0.80, 0.50, 0.98, 0.90, 0.10, 0.0, 0.0, 0.0, 0.0],
        [0.45, 0.95, 0.70, 0.85, 0.80, 0.0, 0.0, 0.0, 0.0],
    ],
    [
        [0.78, 0.75, 0.65, 0.95, 0.25, 0.0, 0.20, 0.0, 1.0],
        [0.75, 0.70, 0.70, 0.90, 0.30, 0.0, 0.0, 0.0, 0.0],
        [0.35, 0.90, 0.80, 0.80, 0.90, 0.0, 0.0, 0.0, 0.0],
    ],
    [
        [0.90, 0.60, 0.80, 0.90, 0.20, 0.0, 0.0, 0.0, 0.8],
        [0.52, 0.90, 0.95, 0.92, 0.90, 0.0, 0.0, 0.0, 0.8],
        [0.32, 0.80, 0.55, 0.80, 0.10, 0.0, 0.0, 0.0, 0.8],
    ],
];

fn heldout_report(config: &MemoryHarnessConfig) -> Value {
    let weights = config.weights();
    let score = |item: &[f64; 9]| {
        weights.relevance * item[0]
            + weights.importance * item[1]
            + weights.recency * item[2]
            + weights.confidence * item[3]
            + weights.use_count * item[4]
            + weights.pinned * item[5]
            + weights.profile * item[6]
            + weights.evidence_role * item[7]
            + weights.scope_boost * item[8]
    };
    let mut hit_at_one = 0;
    let mut hit_at_three = 0;
    let mut reciprocal_rank_sum = 0.0;
    for case in HELDOUT_CASES {
        let mut ranked = case
            .iter()
            .enumerate()
            .map(|(index, item)| (index, score(item)))
            .collect::<Vec<_>>();
        ranked.sort_by(|left, right| right.1.total_cmp(&left.1));
        let rank = ranked
            .iter()
            .position(|(index, _)| *index == 0)
            .unwrap_or(ranked.len());
        hit_at_one += usize::from(rank == 0);
        hit_at_three += usize::from(rank < 3);
        if rank < 3 {
            reciprocal_rank_sum += 1.0 / (rank + 1) as f64;
        }
    }
    let cases = HELDOUT_CASES.len();
    json!({
        "evaluation_set": "m018-heldout-ranking-v1",
        "provider_free": true,
        "cases": cases,
        "hit_at_1": hit_at_one as f64 / cases as f64,
        "hit_at_3": hit_at_three as f64 / cases as f64,
        "mean_reciprocal_rank": reciprocal_rank_sum / cases as f64,
        "cost_tokens": 0,
    })
}

/// POST /api/v1/memory/harness/runs. The bounded held-out suite is synchronous
/// and finishes in-process; it never calls a model provider or edits memories.
pub(crate) async fn create_run(
    State(state): State<AppState>,
    Json(input): Json<CreateRunRequest>,
) -> Response {
    let profile = match state
        .store
        .memory_harness_profile(input.profile_id.clone())
        .await
    {
        Ok(Some(profile)) => profile,
        Ok(None) => return harness_not_found(),
        Err(_) => return store_error(),
    };
    let config = match MemoryHarnessConfig::parse_json(&profile.config_json) {
        Ok(config) => config,
        Err(error) => return invalid_profile(&error),
    };
    let (bot_id, key) = if let Some(bot_id) = input.bot_id {
        let bot = match bot_or_error(&state, bot_id).await {
            Ok(bot) => bot,
            Err(response) => return response,
        };
        (Some(bot.id.clone()), model_key(&bot))
    } else {
        (None, profile.model_key.clone())
    };
    if profile.model_key != "*" && profile.model_key != key {
        return api_error(
            StatusCode::CONFLICT,
            "memory_harness_model_mismatch",
            "The profile was developed for a different bot model.",
        );
    }
    let kind = input.kind.unwrap_or_else(|| "shadow".into());
    if !matches!(kind.as_str(), "shadow" | "canary") {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_harness_run",
            "A harness run kind must be shadow or canary.",
        );
    }
    let timestamp = now_ms();
    let mut run = match state
        .store
        .create_memory_harness_run(
            profile.id, bot_id, key, kind, timestamp, timestamp, timestamp,
        )
        .await
    {
        Ok(run) => run,
        Err(_) => return store_error(),
    };
    let metrics = heldout_report(&config);
    let metrics_json = match serde_json::to_string(&metrics) {
        Ok(metrics) => metrics,
        Err(_) => {
            let _ = state
                .store
                .finish_memory_harness_run(run.id.clone(), "{}".into(), "failed".into(), 0)
                .await;
            return store_error();
        }
    };
    if state
        .store
        .finish_memory_harness_run(run.id.clone(), metrics_json.clone(), "completed".into(), 0)
        .await
        .is_err()
    {
        return store_error();
    }
    run.metrics_json = metrics_json;
    run.status = "completed".into();
    (StatusCode::CREATED, Json(harness_run_dto(run))).into_response()
}

/// GET /api/v1/memory/harness/runs/{id}.
pub(crate) async fn get_run(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.store.memory_harness_run(id).await {
        Ok(Some(run)) => Json(harness_run_dto(run)).into_response(),
        Ok(None) => api_error(
            StatusCode::NOT_FOUND,
            "memory_harness_run_not_found",
            "Memory harness run was not found.",
        ),
        Err(_) => store_error(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_state() -> (tempfile::TempDir, AppState) {
        let directory = tempfile::tempdir().unwrap();
        let providers = crate::ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .unwrap();
        let store = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        (directory, AppState::new("127.0.0.1:1", providers, store))
    }

    async fn response_json(response: Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn profile_fixture(status: &str, created_by: &str) -> eggui_store::MemoryHarnessProfile {
        eggui_store::MemoryHarnessProfile {
            id: "profile-1".into(),
            name: "Overlay".into(),
            version: 2,
            status: status.into(),
            model_key: "connection:model".into(),
            parent_profile_id: Some("default".into()),
            config_json: "{\"relevance_weight\":4.0}".into(),
            created_by: created_by.into(),
            created_at_ms: 10,
            applied_at_ms: Some(11),
            canary_until_ms: None,
            retired_at_ms: None,
        }
    }

    fn run_fixture(kind: &str, status: &str) -> eggui_store::MemoryHarnessRun {
        eggui_store::MemoryHarnessRun {
            id: "run-1".into(),
            profile_id: "profile-1".into(),
            bot_id: Some("bot-1".into()),
            model_key: "connection:model".into(),
            kind: kind.into(),
            window_start_ms: 10,
            window_end_ms: 20,
            metrics_json: "{}".into(),
            cost_tokens: 3,
            status: status.into(),
            created_at_ms: 30,
        }
    }

    fn edit_fixture(decision: &str, canary_result: Option<&str>) -> eggui_store::MemoryHarnessEdit {
        eggui_store::MemoryHarnessEdit {
            id: "edit-1".into(),
            candidate_id: Some("candidate-1".into()),
            bot_id: "bot-1".into(),
            profile_id: Some("profile-1".into()),
            previous_profile_id: Some("default".into()),
            model_key: "connection:model".into(),
            group_id: Some("group-1".into()),
            item_id: Some("item-1".into()),
            problem_key: "ranking".into(),
            rationale: "because".into(),
            predicted_outcome: "better".into(),
            observed_outcome: Some("improved".into()),
            evaluation_context_json: "{}".into(),
            evidence_json: "[]".into(),
            decision: decision.into(),
            canary_result: canary_result.map(str::to_owned),
            created_at_ms: 40,
            applied_at_ms: Some(41),
            settled_at_ms: Some(42),
        }
    }

    fn default_config_golden() -> serde_json::Value {
        serde_json::json!({
            "relevance_weight": 3.0,
            "importance_weight": 2.0,
            "recency_weight": 0.5,
            "confidence_weight": 1.0,
            "use_weight": 0.5,
            "pinned_weight": 2.0,
            "profile_weight": 1.0,
            "owner_evidence_weight": 0.75,
            "project_scope_weight": 5.0,
            "candidate_limit": 32,
            "block_bytes": 12288,
            "owner_context_bytes": 2048,
            "owner_context_items": 6,
            "unused_retention_days": 180,
            "consolidation_jaccard": 0.85,
            "episode_rollup_threshold": 24,
            "warm_episode_days": 90,
            "extraction_debounce_seconds": 90,
            "query_expansion_enabled": true,
            "second_pass_enabled": false,
        })
    }

    #[tokio::test]
    async fn harness_state_and_profile_routes_return_dto_shapes() {
        let (_directory, state) = test_state().await;
        let created = state
            .store
            .create_bot(Some("Harness routes".into()))
            .await
            .unwrap();
        state
            .store
            .set_bot_model_binding(created.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        let bot = state
            .store
            .get_bot(created.id.clone())
            .await
            .unwrap()
            .unwrap();

        let get = get_bot_harness(State(state.clone()), AxumPath(bot.id.clone())).await;
        assert_eq!(get.status(), StatusCode::OK);
        let default = response_json(get).await;
        assert_eq!(default["source"], "default");
        assert_eq!(default["profile_id"], "default");
        assert_eq!(default["fallback_reason"], serde_json::Value::Null);
        assert_eq!(default["last_evaluation"], serde_json::Value::Null);

        let patch = patch_bot_harness(
            State(state.clone()),
            AxumPath(bot.id.clone()),
            Json(PatchBotHarnessRequest {
                enabled: None,
                paused: Some(true),
            }),
        )
        .await;
        assert_eq!(patch.status(), StatusCode::OK);
        let patched = response_json(patch).await;
        assert_eq!(
            patched.as_object().unwrap().keys().collect::<Vec<_>>(),
            default.as_object().unwrap().keys().collect::<Vec<_>>()
        );
        assert_eq!(patched["last_evaluation"], serde_json::Value::Null);

        let profile = state
            .store
            .create_memory_harness_profile(
                "route-overlay".into(),
                "connection:model".into(),
                Some("default".into()),
                MemoryHarnessConfig {
                    relevance_weight: 4.0,
                    ..MemoryHarnessConfig::default()
                }
                .to_json(),
                1,
            )
            .await
            .unwrap();
        state
            .store
            .assign_bot_memory_harness_profile(
                bot.id.clone(),
                Some(profile.id.clone()),
                "connection:model".into(),
                2,
            )
            .await
            .unwrap()
            .unwrap();
        let active = get_bot_harness(State(state.clone()), AxumPath(bot.id.clone())).await;
        assert_eq!(active.status(), StatusCode::OK);
        let active = response_json(active).await;
        assert_eq!(active["source"], "bot");
        assert_eq!(active["active_profile_id"], profile.id);
        assert_eq!(active["profile_id"], profile.id);
        assert_eq!(active["last_evaluation"], serde_json::Value::Null);

        let resolved = get_bot_profile(State(state.clone()), AxumPath(bot.id.clone())).await;
        assert_eq!(resolved.status(), StatusCode::OK);
        let resolved = response_json(resolved).await;
        assert_eq!(resolved["source"], "bot");
        assert_eq!(resolved["config"]["relevance_weight"], 4.0);

        state
            .store
            .retire_memory_harness_profile(profile.id, 3)
            .await
            .unwrap();
        let fallback = get_bot_harness(State(state), AxumPath(bot.id)).await;
        assert_eq!(fallback.status(), StatusCode::OK);
        let fallback = response_json(fallback).await;
        assert_eq!(fallback["source"], "default");
        assert_eq!(fallback["fallback_reason"], "retired_profile");
        assert_eq!(fallback["last_evaluation"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn profile_and_run_routes_return_named_dtos() {
        let (_directory, state) = test_state().await;
        let created = create_profile(
            State(state.clone()),
            Json(CreateProfileRequest {
                name: "Route profile".into(),
                model_key: "connection:model".into(),
                parent_profile_id: None,
                config: serde_json::to_value(MemoryHarnessConfig::default()).unwrap(),
            }),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
        let profile = response_json(created).await;
        assert_eq!(profile["status"], "draft");
        assert_eq!(profile["created_by"], "owner");
        let listed = list_profiles(State(state.clone())).await;
        assert_eq!(listed.status(), StatusCode::OK);
        assert!(
            response_json(listed)
                .await
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["id"] == profile["id"])
        );

        let run = create_run(
            State(state.clone()),
            Json(CreateRunRequest {
                profile_id: profile["id"].as_str().unwrap().to_owned(),
                bot_id: None,
                kind: Some("canary".into()),
            }),
        )
        .await;
        assert_eq!(run.status(), StatusCode::CREATED);
        let run = response_json(run).await;
        assert_eq!(run["kind"], "canary");
        assert_eq!(run["status"], "completed");
        let fetched = get_run(
            State(state.clone()),
            AxumPath(run["id"].as_str().unwrap().to_owned()),
        )
        .await;
        assert_eq!(fetched.status(), StatusCode::OK);
        assert_eq!(response_json(fetched).await, run);

        let retired = retire_profile(
            State(state),
            AxumPath(profile["id"].as_str().unwrap().to_owned()),
        )
        .await;
        assert_eq!(retired.status(), StatusCode::OK);
        assert_eq!(
            response_json(retired).await,
            serde_json::json!({"retired": true})
        );
    }

    #[test]
    fn harness_dto_serde_goldens_cover_every_mapped_shape() {
        assert_eq!(
            serde_json::to_value(harness_profile_dto(profile_fixture("candidate", "owner")))
                .unwrap(),
            serde_json::json!({
                "id": "profile-1", "name": "Overlay", "version": 2.0,
                "status": "candidate", "model_key": "connection:model",
                "parent_profile_id": "default", "config_json": "{\"relevance_weight\":4.0}",
                "created_by": "owner", "created_at_ms": 10.0, "applied_at_ms": 11.0,
                "canary_until_ms": null, "retired_at_ms": null,
            })
        );
        assert_eq!(
            serde_json::to_value(harness_run_dto(run_fixture("canary", "completed"))).unwrap(),
            serde_json::json!({
                "id": "run-1", "profile_id": "profile-1", "bot_id": "bot-1",
                "model_key": "connection:model", "kind": "canary", "window_start_ms": 10.0,
                "window_end_ms": 20.0, "metrics_json": "{}", "cost_tokens": 3.0,
                "status": "completed", "created_at_ms": 30.0,
            })
        );
        assert_eq!(
            serde_json::to_value(memory_harness_edit_dto(edit_fixture(
                "applied",
                Some("unmeasured")
            )))
            .unwrap(),
            serde_json::json!({
                "id": "edit-1", "candidate_id": "candidate-1", "bot_id": "bot-1",
                "profile_id": "profile-1", "previous_profile_id": "default",
                "model_key": "connection:model", "group_id": "group-1", "item_id": "item-1",
                "problem_key": "ranking", "rationale": "because", "predicted_outcome": "better",
                "observed_outcome": "improved", "evaluation_context_json": "{}", "evidence_json": "[]",
                "decision": "applied", "canary_result": "unmeasured", "created_at_ms": 40.0,
                "applied_at_ms": 41.0, "settled_at_ms": 42.0,
            })
        );
        assert_eq!(
            serde_json::to_value(client_dto::BotMemoryHarnessState {
                bot_id: "bot-1".into(),
                enabled: true,
                paused: false,
                active_profile_id: "default".into(),
                previous_profile_id: None,
                model_key: "connection:model".into(),
                profile_id: "default".into(),
                profile_version: 1.0,
                config_hash: "hash".into(),
                source: client_dto::BotMemoryProfileSource::Default,
                fallback_reason: None,
                last_evaluation: None,
            })
            .unwrap(),
            serde_json::json!({
                "bot_id": "bot-1", "enabled": true, "paused": false,
                "active_profile_id": "default", "previous_profile_id": null,
                "model_key": "connection:model", "profile_id": "default",
                "profile_version": 1.0, "config_hash": "hash", "source": "default",
                "fallback_reason": null, "last_evaluation": null,
            })
        );
        assert_eq!(
            serde_json::to_value(client_dto::ResolvedBotMemoryProfile {
                bot_id: "bot-1".into(),
                profile_id: "default".into(),
                profile_version: 1.0,
                config_hash: "hash".into(),
                model_key: "connection:model".into(),
                enabled: true,
                paused: false,
                source: client_dto::BotMemoryProfileSource::Bot,
                fallback_reason: None,
                config: harness_config_dto(MemoryHarnessConfig::default()),
            })
            .unwrap(),
            serde_json::json!({
                "bot_id": "bot-1", "profile_id": "default", "profile_version": 1.0,
                "config_hash": "hash", "model_key": "connection:model", "enabled": true,
                "paused": false, "source": "bot", "fallback_reason": null,
                "config": default_config_golden(),
            })
        );
    }

    #[test]
    fn unknown_harness_literals_map_to_safe_defaults() {
        let profile = harness_profile_dto(profile_fixture("future-status", "future-creator"));
        assert_eq!(
            profile.status,
            client_dto::MemoryHarnessProfileStatus::Default
        );
        assert_eq!(
            profile.created_by,
            client_dto::MemoryHarnessProfileCreatedBy::System
        );
        let run = harness_run_dto(run_fixture("future-kind", "future-status"));
        assert_eq!(run.kind, client_dto::MemoryHarnessRunKind::Shadow);
        assert_eq!(run.status, client_dto::MemoryHarnessRunStatus::Queued);
        let edit = memory_harness_edit_dto(edit_fixture("future-decision", Some("future-canary")));
        assert_eq!(
            edit.decision,
            client_dto::MemoryHarnessEditDecision::Proposed
        );
        assert_eq!(edit.canary_result, None);
        assert_eq!(
            profile_source("future-source"),
            client_dto::BotMemoryProfileSource::Default
        );
    }

    #[test]
    fn default_weights_match_the_legacy_ranker() {
        assert_eq!(
            MemoryHarnessConfig::default().weights(),
            MemoryWeights::default()
        );
        assert_eq!(
            MemoryHarnessConfig::parse_json(&MemoryHarnessConfig::default().to_json()).unwrap(),
            MemoryHarnessConfig::default()
        );
    }

    #[test]
    fn config_refuses_unknown_oversized_unsupported_and_out_of_range_values() {
        assert!(matches!(
            MemoryHarnessConfig::parse_json(r#"{"unknown":1}"#),
            Err(ConfigError::UnknownKey(_))
        ));
        let oversized = eggui_store::memory_harness_config::test_fixtures::config_cases()
            .into_iter()
            .find(|case| case.name == "oversized-json")
            .unwrap();
        assert!(matches!(
            MemoryHarnessConfig::parse_json(&oversized.json),
            Err(ConfigError::TooLarge)
        ));
        assert!(matches!(
            MemoryHarnessConfig::parse_json(r#"{"candidate_limit":7}"#),
            Err(ConfigError::OutOfRange(_))
        ));
        assert!(matches!(
            MemoryHarnessConfig::parse_json(r#"{"second_pass_enabled":true}"#),
            Err(ConfigError::Unsupported(_))
        ));
        assert!(matches!(
            MemoryHarnessConfig::parse_json(r#"{"warm_episode_days":91}"#),
            Err(ConfigError::Unsupported(_))
        ));
    }

    #[test]
    fn heldout_metrics_are_provider_free_and_default_is_rankable() {
        let result = heldout_report(&MemoryHarnessConfig::default());
        assert_eq!(result["evaluation_set"], "m018-heldout-ranking-v1");
        assert_eq!(result["provider_free"], true);
        assert_eq!(result["cases"], HELDOUT_CASES.len());
        assert!(result["mean_reciprocal_rank"].as_f64().unwrap() > 0.5);
    }

    #[test]
    fn server_parser_matches_shared_store_config_fixtures() {
        for case in eggui_store::memory_harness_config::test_fixtures::config_cases() {
            assert_eq!(
                MemoryHarnessConfig::parse_json(&case.json).is_ok(),
                case.accepted,
                "{}",
                case.name
            );
        }
    }

    #[tokio::test]
    async fn memory_policy_route_preserves_invalid_response() {
        let directory = tempfile::tempdir().unwrap();
        let providers = crate::ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .unwrap();
        let store = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let bot = store.create_bot(Some("policy route".into())).await.unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store);
        let response = super::super::patch_bot_memory_policy_route(
            axum::extract::State(state),
            axum::extract::Path(bot.id),
            axum::Json(super::super::PatchBotMemoryPolicyRequest {
                quota_items: Some(0),
                ..Default::default()
            }),
        )
        .await;
        assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
        let body = axum::body::to_bytes(response.into_body(), 4_096)
            .await
            .unwrap();
        let body = std::str::from_utf8(&body).unwrap();
        assert!(body.contains("invalid_memory_policy"));
        assert!(body.contains(
            "Quotas must be positive, retention days must be 1..3650, and cold must be at least warm."
        ));
    }

    #[tokio::test]
    async fn resolver_uses_default_and_records_each_profile_fallback() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("memory-harness.sqlite3"))
            .await
            .unwrap();
        let created_bot = store
            .create_bot(Some("Harness resolver".into()))
            .await
            .unwrap();
        store
            .set_bot_model_binding(created_bot.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        let bot = store
            .get_bot(created_bot.id.clone())
            .await
            .unwrap()
            .unwrap();
        let key = "connection:model";

        let default = resolve_memory_harness(&store, &bot).await;
        assert_eq!(default.profile_id, "default");
        assert_eq!(default.profile_version, 1);
        assert_eq!(default.source, "default");
        assert_eq!(default.reason_text(), None);
        assert!(default.enabled);
        assert_eq!(default.config_hash.len(), 64);

        let overlay_config = MemoryHarnessConfig {
            relevance_weight: 4.0,
            ..MemoryHarnessConfig::default()
        };
        let overlay = store
            .create_memory_harness_profile(
                "resolver-overlay".into(),
                key.into(),
                Some("default".into()),
                overlay_config.to_json(),
                1,
            )
            .await
            .unwrap();
        store
            .assign_bot_memory_harness_profile(
                bot.id.clone(),
                Some(overlay.id.clone()),
                key.into(),
                2,
            )
            .await
            .unwrap()
            .unwrap();
        let active = resolve_memory_harness(&store, &bot).await;
        assert_eq!(active.source, "bot");
        assert_eq!(active.profile_id, overlay.id);
        assert_eq!(active.config.relevance_weight, 4.0);

        let mut settings = store
            .bot_memory_harness(bot.id.clone())
            .await
            .unwrap()
            .unwrap();
        settings.paused = true;
        store
            .put_bot_memory_harness(settings.clone())
            .await
            .unwrap();
        let paused = resolve_memory_harness(&store, &bot).await;
        assert_eq!(paused.source, "bot");
        assert!(paused.paused);

        store
            .set_bot_model_binding(
                created_bot.id.clone(),
                "connection".into(),
                "other-model".into(),
            )
            .await
            .unwrap();
        let other_model = store
            .get_bot(created_bot.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            resolve_memory_harness(&store, &other_model)
                .await
                .reason_text(),
            Some("model_mismatch")
        );
        store
            .set_bot_model_binding(created_bot.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        let bot = store
            .get_bot(created_bot.id.clone())
            .await
            .unwrap()
            .unwrap();
        settings.enabled = false;
        store
            .put_bot_memory_harness(settings.clone())
            .await
            .unwrap();
        assert_eq!(
            resolve_memory_harness(&store, &bot).await.reason_text(),
            Some("disabled")
        );
        settings.enabled = true;
        store
            .put_bot_memory_harness(settings.clone())
            .await
            .unwrap();
        store
            .retire_memory_harness_profile(overlay.id.clone(), 3)
            .await
            .unwrap();
        assert_eq!(
            resolve_memory_harness(&store, &bot).await.reason_text(),
            Some("retired_profile")
        );

        let invalid = store
            .create_memory_harness_profile(
                "invalid-overlay".into(),
                key.into(),
                Some("default".into()),
                MemoryHarnessConfig::default().to_json(),
                4,
            )
            .await
            .unwrap();
        let connection = rusqlite::Connection::open(store.path()).unwrap();
        connection
            .execute(
                "UPDATE memory_harness_profiles SET config_json='{' WHERE id=?1",
                [&invalid.id],
            )
            .unwrap();
        drop(connection);
        store
            .assign_bot_memory_harness_profile(
                bot.id.clone(),
                Some(invalid.id.clone()),
                key.into(),
                5,
            )
            .await
            .unwrap();
        assert_eq!(
            resolve_memory_harness(&store, &bot).await.reason_text(),
            Some("invalid_profile")
        );
        let connection = rusqlite::Connection::open(store.path()).unwrap();
        connection
            .execute(
                "UPDATE memory_harness_profiles SET status='reverted' WHERE id=?1",
                [&invalid.id],
            )
            .unwrap();
        drop(connection);
        assert_eq!(
            resolve_memory_harness(&store, &bot).await.reason_text(),
            Some("reverted_profile")
        );

        let draft = store
            .create_memory_harness_profile(
                "inactive-overlay".into(),
                key.into(),
                Some("default".into()),
                MemoryHarnessConfig::default().to_json(),
                6,
            )
            .await
            .unwrap();
        settings.active_profile_id = Some(draft.id);
        store.put_bot_memory_harness(settings).await.unwrap();
        assert_eq!(
            resolve_memory_harness(&store, &bot).await.reason_text(),
            Some("inactive_profile")
        );
        let connection = rusqlite::Connection::open(store.path()).unwrap();
        connection
            .execute_batch("PRAGMA foreign_keys=OFF;")
            .unwrap();
        connection
            .execute(
                "UPDATE bot_memory_profiles SET active_profile_id='missing-profile' WHERE bot_id=?1",
                [&bot.id],
            )
            .unwrap();
        drop(connection);
        assert_eq!(
            resolve_memory_harness(&store, &bot).await.reason_text(),
            Some("missing_profile")
        );
    }

    #[tokio::test]
    async fn resolver_fails_closed_for_expired_unsettled_canary_without_writing_rows() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("canary-unsettled.sqlite3"))
            .await
            .unwrap();
        let created_bot = store
            .create_bot(Some("Canary resolver".into()))
            .await
            .unwrap();
        store
            .set_bot_model_binding(created_bot.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        let bot = store
            .get_bot(created_bot.id.clone())
            .await
            .unwrap()
            .unwrap();
        let key = "connection:model";
        let now = now_ms();
        let previous_config = MemoryHarnessConfig {
            relevance_weight: 1.0,
            ..MemoryHarnessConfig::default()
        };
        let previous = store
            .create_memory_harness_profile(
                "canary-previous".into(),
                key.into(),
                Some("default".into()),
                previous_config.to_json(),
                now - 3,
            )
            .await
            .unwrap();
        store
            .assign_bot_memory_harness_profile(
                bot.id.clone(),
                Some(previous.id.clone()),
                key.into(),
                now - 2,
            )
            .await
            .unwrap();
        let overlay_config = MemoryHarnessConfig {
            relevance_weight: 4.0,
            ..MemoryHarnessConfig::default()
        };
        let overlay = store
            .create_memory_harness_profile(
                "canary-active".into(),
                key.into(),
                Some(previous.id.clone()),
                overlay_config.to_json(),
                now - 1,
            )
            .await
            .unwrap();
        store
            .assign_bot_memory_harness_profile(
                bot.id.clone(),
                Some(overlay.id.clone()),
                key.into(),
                now,
            )
            .await
            .unwrap();
        let candidate = store
            .create_memory_harness_candidate(
                bot.id.clone(),
                previous.id.clone(),
                overlay_config.to_json(),
                key.into(),
                None,
                "resolver_fixture".into(),
                "test candidate".into(),
                "test outcome".into(),
                now - 1,
                now + 60_000,
            )
            .await
            .unwrap();
        let connection = rusqlite::Connection::open(store.path()).unwrap();
        let deadline = now - 1;
        connection
            .execute(
                "UPDATE memory_harness_profiles SET canary_until_ms=?2 WHERE id=?1",
                rusqlite::params![overlay.id, deadline],
            )
            .unwrap();
        connection.execute("UPDATE memory_harness_candidates SET status='applied',applied_profile_id=?2,previous_profile_id=?3,canary_until_ms=?4 WHERE id=?1", rusqlite::params![candidate.id, overlay.id, previous.id, deadline]).unwrap();
        drop(connection);

        let resolved = resolve_memory_harness(&store, &bot).await;
        assert_eq!(resolved.profile_id, previous.id);
        assert_eq!(resolved.config.relevance_weight, 1.0);
        assert_eq!(resolved.source, "canary_unsettled");
        assert_eq!(resolved.reason_text(), Some("canary_unsettled"));
        assert_eq!(
            store
                .memory_harness_profile(overlay.id.clone())
                .await
                .unwrap()
                .unwrap()
                .status,
            "active"
        );
        assert_eq!(
            store.list_memory_harness_canaries(bot.id).await.unwrap()[0].status,
            "applied"
        );
    }
}
