//! Shared bounded configuration for memory harness profiles.
use crate::MemoryWeights;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_CONFIG_BYTES: usize = 8_192;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct MemoryHarnessConfig {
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
pub enum ConfigError {
    TooLarge,
    InvalidJson,
    InvalidType,
    UnknownKey(String),
    OutOfRange(String),
    Unsupported(String),
}

impl ConfigError {
    pub fn message(&self) -> String {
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
    pub fn parse_json(text: &str) -> Result<Self, ConfigError> {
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

    pub fn validate(&self) -> Result<(), ConfigError> {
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

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("memory harness config serializes")
    }

    pub fn weights(&self) -> MemoryWeights {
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

/// Shared cases exercise the server parser and the store's profile writes.
/// Keep this public so the server crate can use the exact same fixture list.
#[doc(hidden)]
pub mod test_fixtures {
    use super::{MAX_CONFIG_BYTES, MemoryHarnessConfig};

    #[derive(Debug, Clone)]
    pub struct ConfigCase {
        pub name: String,
        pub json: String,
        pub accepted: bool,
    }

    fn accepted(name: &str, json: String) -> ConfigCase {
        ConfigCase {
            name: name.into(),
            json,
            accepted: true,
        }
    }

    fn rejected(name: impl Into<String>, json: impl Into<String>) -> ConfigCase {
        ConfigCase {
            name: name.into(),
            json: json.into(),
            accepted: false,
        }
    }

    pub fn config_cases() -> Vec<ConfigCase> {
        let mut cases = vec![
            accepted("valid-default", MemoryHarnessConfig::default().to_json()),
            rejected("unknown-key", r#"{"unknown":1}"#),
            rejected("wrong-type", r#"{"candidate_limit":"32"}"#),
            rejected("second-pass-unsupported", r#"{"second_pass_enabled":true}"#),
        ];
        cases.push(rejected(
            "oversized-json",
            format!(r#"{{"note":"{}"}}"#, "x".repeat(MAX_CONFIG_BYTES)),
        ));

        for (key, max) in [
            ("relevance_weight", 5.0),
            ("importance_weight", 5.0),
            ("recency_weight", 2.0),
            ("confidence_weight", 2.0),
            ("use_weight", 2.0),
            ("pinned_weight", 5.0),
            ("profile_weight", 5.0),
            ("owner_evidence_weight", 2.0),
            ("project_scope_weight", 10.0),
        ] {
            cases.push(rejected(
                format!("{key}-below-minimum"),
                format!(r#"{{"{key}":-0.1}}"#),
            ));
            cases.push(rejected(
                format!("{key}-above-maximum"),
                format!(r#"{{"{key}":{}}}"#, max + 0.1),
            ));
        }
        cases.push(rejected(
            "consolidation-jaccard-below-minimum",
            r#"{"consolidation_jaccard":0.69}"#,
        ));
        cases.push(rejected(
            "consolidation-jaccard-above-maximum",
            r#"{"consolidation_jaccard":1.0}"#,
        ));
        cases.push(rejected(
            "candidate-limit-below-minimum",
            r#"{"candidate_limit":7}"#,
        ));
        cases
    }
}
