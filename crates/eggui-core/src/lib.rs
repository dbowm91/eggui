//! Transport-independent EggUI types.

use serde::{Deserialize, Serialize};

pub const API_VERSION: u32 = 1;
pub const GENERATION_EVENT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApiError {
    pub version: u32,
    pub code: String,
    pub message: String,
}

impl ApiError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            version: API_VERSION,
            code: code.into(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HealthResponse {
    pub version: u32,
    pub status: &'static str,
}

/// Versioned, replayable event envelope shared by provider and store layers.
/// Sequence numbers start at one and are unique within a run.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GenerationEvent {
    pub version: u32,
    pub run_id: String,
    pub sequence: u64,
    pub event: GenerationEventKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum GenerationEventKind {
    TextDelta {
        text: String,
    },
    ReasoningDelta {
        text: String,
    },
    Usage {
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
    },
    /// Non-terminal: assembled Chat Completions `tool_calls` after a `[DONE]` frame with `finish_reason: tool_calls`.
    ToolCallsReady {
        calls: Vec<ToolCallReady>,
    },
    /// Non-terminal: progress during model-invoked tool execution (Integration M002).
    ToolActivity {
        phase: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        evidence_id: Option<String>,
    },
    Completed {
        finish_reason: Option<String>,
        /// Final assistant text when server post-processing replaces the streamed draft.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        final_text: Option<String>,
        /// Generated academic report attachment, if the run completed PDF delivery.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        research_paper: Option<ResearchPaperArtifact>,
    },
    Cancelled,
    Failed {
        code: String,
        message: String,
    },
    Interrupted,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolCallReady {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResearchPaperArtifact {
    pub attachment_id: String,
    pub name: String,
    pub bytes: u64,
    pub title: String,
    pub cited_sources: u32,
    pub source_count: u32,
    #[serde(default)]
    pub verification: ResearchPaperVerification,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ResearchPaperVerification {
    Verified,
    #[default]
    Draft,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Queued,
    Streaming,
    Completed,
    Cancelled,
    Failed,
    Interrupted,
}

impl RunStatus {
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Cancelled | Self::Failed | Self::Interrupted
        )
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Streaming => "streaming",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub selected_branch_id: String,
    pub archived: bool,
    pub pinned: bool,
    pub folder_id: Option<String>,
    pub folder_name: Option<String>,
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub model_web_search: bool,
    #[serde(default = "default_true")]
    pub memory_enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MessageRecord {
    pub id: String,
    pub conversation_id: String,
    pub branch_id: String,
    pub parent_id: Option<String>,
    pub role: String,
    pub content_json: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunRecord {
    pub id: String,
    pub conversation_id: String,
    pub branch_id: String,
    pub parent_message_id: Option<String>,
    pub model_connection_id: String,
    pub model_id: String,
    pub status: RunStatus,
    pub last_sequence: u64,
    pub partial_text: String,
    pub partial_reasoning: String,
    #[serde(default)]
    pub instructions_snapshot: Option<String>,
    #[serde(default)]
    pub memory_snapshot: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_event_v1_has_stable_versioned_envelope() {
        let event = GenerationEvent {
            version: GENERATION_EVENT_VERSION,
            run_id: "run-1".into(),
            sequence: 1,
            event: GenerationEventKind::TextDelta {
                text: "hello".into(),
            },
        };
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({
                "version": 1,
                "run_id": "run-1",
                "sequence": 1,
                "event": { "type": "text_delta", "text": "hello" }
            })
        );
    }
}
