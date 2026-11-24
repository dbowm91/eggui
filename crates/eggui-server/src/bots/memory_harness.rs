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

const MAX_CONFIG_BYTES: usize = 8_192;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct MemoryHarnessConfig {
    pub relevance_weight: f64,
    pub importance_weight: f64,
    pub recency_weight: f64,
    pub confidence_weight: f64,
    pub use_weight: f64,
    pub pinned_weight: f64,
    pub profile_weight: f64,
    pub owner_evidence_weight: f64,
    pub project_scope_weight: f64,
    pub candidate_limit: usize,
    pub block_bytes: usize,
    pub owner_context_bytes: usize,
    pub owner_context_items: usize,
    pub unused_retention_days: i64,
    pub consolidation_jaccard: f64,
    pub episode_rollup_threshold: i64,
    pub warm_episode_days: i64,
    pub extraction_debounce_seconds: i64,
    pub query_expansion_enabled: bool,
    pub second_pass_enabled: bool,
}

impl Default for MemoryHarnessConfig {
    fn default() -> Self {
        Self {
            relevance_weight: 3.0,
            importance_weight: 2.0,
            recency_weight: 0.5,
            confidence_weight: 1.0,
            use_weight: 0.5,
            pinned_weight: 2.0,
            profile_weight: 1.0,
            owner_evidence_weight: 0.75,
            project_scope_weight: 5.0,
            candidate_limit: 32,
            block_bytes: 12_288,
            owner_context_bytes: 2_048,
            owner_context_items: 6,
            unused_retention_days: 180,
            consolidation_jaccard: 0.85,
            episode_rollup_threshold: 24,
            warm_episode_days: 90,
            extraction_debounce_seconds: 90,
            query_expansion_enabled: true,
            second_pass_enabled: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConfigError {
    TooLarge,
    InvalidJson,
    InvalidType,
    UnknownKey(String),
    OutOfRange(String),
    Unsupported(String),
}

impl ConfigError {
    pub(crate) fn message(&self) -> String {
        match self {
            Self::TooLarge => "Harness configuration exceeds 8192 bytes.".into(),
            Self::InvalidJson => "Harness configuration must be a JSON object.".into(),
            Self::InvalidType => "Harness configuration contains a value of the wrong type.".into(),
            Self::UnknownKey(key) => format!("Unknown harness configuration key: {key}."),
            Self::OutOfRange(key) => format!("Harness configuration value is out of range: {key}."),
            Self::Unsupported(key) => {
                format!("Harness configuration is not currently supported: {key}.")
            }
        }
    }
}

impl MemoryHarnessConfig {
    pub(crate) fn parse_json(text: &str) -> Result<Self, ConfigError> {
        if text.len() > MAX_CONFIG_BYTES {
            return Err(ConfigError::TooLarge);
        }
        let value: Value = serde_json::from_str(text).map_err(|_| ConfigError::InvalidJson)?;
        let Some(object) = value.as_object() else {
            return Err(ConfigError::InvalidJson);
        };
        const KEYS: &[&str] = &[
            "relevance_weight",
            "importance_weight",
            "recency_weight",
            "confidence_weight",
            "use_weight",
            "pinned_weight",
            "profile_weight",
            "owner_evidence_weight",
            "project_scope_weight",
            "candidate_limit",
            "block_bytes",
            "owner_context_bytes",
            "owner_context_items",
            "unused_retention_days",
            "consolidation_jaccard",
            "episode_rollup_threshold",
            "warm_episode_days",
            "extraction_debounce_seconds",
            "query_expansion_enabled",
            "second_pass_enabled",
        ];
        if let Some(key) = object.keys().find(|key| !KEYS.contains(&key.as_str())) {
            return Err(ConfigError::UnknownKey(key.clone()));
        }
        let config: Self = serde_json::from_value(value).map_err(|_| ConfigError::InvalidType)?;
        config.validate()?;
        Ok(config)
    }

    pub(crate) fn validate(&self) -> Result<(), ConfigError> {
        let floats = [
            ("relevance_weight", self.relevance_weight, 0.0, 5.0),
            ("importance_weight", self.importance_weight, 0.0, 5.0),
            ("recency_weight", self.recency_weight, 0.0, 2.0),
            ("confidence_weight", self.confidence_weight, 0.0, 2.0),
            ("use_weight", self.use_weight, 0.0, 2.0),
            ("pinned_weight", self.pinned_weight, 0.0, 5.0),
            ("profile_weight", self.profile_weight, 0.0, 5.0),
            (
                "owner_evidence_weight",
                self.owner_evidence_weight,
                0.0,
                2.0,
            ),
            ("project_scope_weight", self.project_scope_weight, 0.0, 10.0),
            (
                "consolidation_jaccard",
                self.consolidation_jaccard,
                0.70,
                0.99,
            ),
        ];
        for (key, value, min, max) in floats {
            if !value.is_finite() || !(min..=max).contains(&value) {
                return Err(ConfigError::OutOfRange(key.into()));
            }
        }
        let bounds = [
            ("candidate_limit", (8..=64).contains(&self.candidate_limit)),
            ("block_bytes", (4_096..=16_384).contains(&self.block_bytes)),
            (
                "owner_context_bytes",
                (0..=4_096).contains(&self.owner_context_bytes),
            ),
            (
                "owner_context_items",
                (0..=12).contains(&self.owner_context_items),
            ),
            (
                "unused_retention_days",
                (30..=730).contains(&self.unused_retention_days),
            ),
            (
                "episode_rollup_threshold",
                (1..=96).contains(&self.episode_rollup_threshold),
            ),
            (
                "warm_episode_days",
                (7..=365).contains(&self.warm_episode_days),
            ),
            (
                "extraction_debounce_seconds",
                (30..=600).contains(&self.extraction_debounce_seconds),
            ),
        ];
        for (key, valid) in bounds {
            if !valid {
                return Err(ConfigError::OutOfRange(key.into()));
            }
        }
        // These fields remain in the versioned default for audit/parity, but
        // M018 does not change write-path or maintenance policy.
        let defaults = Self::default();
        for (key, unchanged) in [
            (
                "consolidation_jaccard",
                self.consolidation_jaccard == defaults.consolidation_jaccard,
            ),
            (
                "episode_rollup_threshold",
                self.episode_rollup_threshold == defaults.episode_rollup_threshold,
            ),
            (
                "warm_episode_days",
                self.warm_episode_days == defaults.warm_episode_days,
            ),
            (
                "extraction_debounce_seconds",
                self.extraction_debounce_seconds == defaults.extraction_debounce_seconds,
            ),
        ] {
            if !unchanged {
                return Err(ConfigError::Unsupported(key.into()));
            }
        }
        if self.second_pass_enabled {
            return Err(ConfigError::Unsupported("second_pass_enabled".into()));
        }
        Ok(())
    }

    pub(crate) fn to_json(&self) -> String {
        serde_json::to_string(self).expect("memory harness config serializes")
    }

    fn weights(&self) -> MemoryWeights {
        MemoryWeights {
            relevance: self.relevance_weight,
            importance: self.importance_weight,
            recency: self.recency_weight,
            confidence: self.confidence_weight,
            use_count: self.use_weight,
            pinned: self.pinned_weight,
            profile: self.profile_weight,
            evidence_role: self.owner_evidence_weight,
            scope_boost: self.project_scope_weight,
            superseded: 0.0,
        }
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
    Json(json!({
        "bot_id": bot.id,
        "enabled": enabled,
        "paused": paused,
        "active_profile_id": active_profile_id.unwrap_or_else(|| "default".into()),
        "previous_profile_id": previous_profile_id,
        "model_key": resolved.model_key,
        "profile_id": resolved.profile_id,
        "profile_version": resolved.profile_version,
        "config_hash": resolved.config_hash,
        "source": resolved.source,
        "fallback_reason": resolved.reason_text(),
        "last_evaluation": runs.first(),
    }))
    .into_response()
}

/// GET /api/v1/memory/harness/profiles.
pub(crate) async fn list_profiles(State(state): State<AppState>) -> Response {
    match state.store.list_memory_harness_profiles().await {
        Ok(profiles) => Json(profiles).into_response(),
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
    let config: Value =
        serde_json::from_str(&resolved.config.to_json()).unwrap_or_else(|_| json!({}));
    Json(json!({
        "bot_id": bot.id,
        "profile_id": resolved.profile_id,
        "profile_version": resolved.profile_version,
        "config_hash": resolved.config_hash,
        "model_key": resolved.model_key,
        "enabled": resolved.enabled,
        "paused": resolved.paused,
        "source": resolved.source,
        "fallback_reason": resolved.reason_text(),
        "config": config,
    }))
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
        Ok(profile) => (StatusCode::CREATED, Json(profile)).into_response(),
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
        Ok(true) => Json(json!({ "retired": true })).into_response(),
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
    (StatusCode::CREATED, Json(run)).into_response()
}

/// GET /api/v1/memory/harness/runs/{id}.
pub(crate) async fn get_run(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.store.memory_harness_run(id).await {
        Ok(Some(run)) => Json(run).into_response(),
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
        assert!(matches!(
            MemoryHarnessConfig::parse_json(&format!(
                r#"{{"note":"{}"}}"#,
                "x".repeat(MAX_CONFIG_BYTES)
            )),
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
                "{".into(),
                4,
            )
            .await
            .unwrap();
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
}
