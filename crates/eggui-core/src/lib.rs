//! Transport-independent EggUI types.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub mod client_api;
pub mod client_api_dtos;
pub mod client_api_inline_dtos;
pub mod metrics;

/// Stable failure codes shared by provider adapters, run events and wake retry
/// classification. HTTP 5xx upstream failures carry their own retryable code so
/// downstream layers never infer retryability from message text.
pub mod provider_failure {
    pub const UPSTREAM_5XX: &str = "provider_error_5xx";
    pub const ERROR: &str = "provider_error";
    pub const TIMEOUT: &str = "provider_timeout";
    pub const RATE_LIMITED: &str = "provider_rate_limited";
    pub const UNREACHABLE: &str = "provider_unreachable";
    pub const UNAUTHORIZED: &str = "provider_unauthorized";
    pub const FORBIDDEN: &str = "provider_forbidden";
    pub const RESPONSE_TOO_LARGE: &str = "provider_response_too_large";
    pub const MALFORMED_RESPONSE: &str = "provider_malformed_response";
    pub const INVALID_CONNECTION: &str = "invalid_connection";
    pub const MISSING_SECRET: &str = "missing_secret";

    /// True for an explicit provider/transport/timeout/rate-limit/service code
    /// that a bounded wake retry may repeat. Policy, cancel, auth, malformed,
    /// budget, model and missing-connection codes are never transient.
    pub fn is_transient_code(code: &str) -> bool {
        let code = code.trim().to_ascii_lowercase();
        [
            TIMEOUT,
            RATE_LIMITED,
            UNREACHABLE,
            UPSTREAM_5XX,
            "timeout",
            "timed_out",
            "transport",
            "connection_reset",
            "rate_limit",
            "service_unavailable",
            "service_error",
            "http_5xx",
            "upstream_error",
            "provider_failed",
        ]
        .iter()
        .any(|value| code == *value)
    }
}

pub const API_VERSION: u32 = 1;
pub const GENERATION_EVENT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ApiError {
    pub version: u32,
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
}

impl ApiError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            version: API_VERSION,
            code: code.into(),
            message: message.into(),
            retry_after_ms: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct HealthResponse {
    pub version: u32,
    pub status: &'static str,
}

/// Versioned, replayable event envelope shared by provider and store layers.
/// Sequence numbers start at one and are unique within a run.
///
/// `Eq` is intentionally absent: the Tier 3 `widget_ready` payload carries
/// arbitrary JSON (`serde_json::Value`), which is only `PartialEq`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct GenerationEvent {
    pub version: u32,
    pub run_id: String,
    pub sequence: u64,
    pub event: GenerationEventKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, JsonSchema)]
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
    /// Non-terminal: one model-invoked MCP Apps plugin tool call that returned
    /// a `ui://` resource. Persisted before the run terminal so replay,
    /// restart, branching, and export materialize the same widget part without
    /// re-calling the plugin. The widget HTML is never stored here.
    WidgetReady {
        widget_id: String,
        plugin_id: String,
        resource_uri: String,
        tool_call_id: String,
        tool_name: String,
        input: serde_json::Value,
        content_text: String,
        structured_content: serde_json::Value,
        meta: serde_json::Value,
        ui_meta: WidgetUiMeta,
    },
    /// Non-terminal: the attachment excerpts selected for this run. It is
    /// derived metadata only (alias, id, name, page span), never attachment
    /// text. The store turns it into the visible `attachment_usage` message
    /// part at commit; provider content never reads that part.
    AttachmentGrounding {
        items: Vec<AttachmentGroundingItem>,
    },
    /// Non-terminal: progress during model-invoked tool execution (Integration M002).
    ToolActivity {
        phase: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        evidence_id: Option<String>,
        /// M011: groups parallel per-aspect worker progress. Additive; old rows
        /// parse with `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        aspect_id: Option<String>,
        /// Memory mutation provenance. Additive; older events deserialize with `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        memory_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_message_id: Option<String>,
    },
    /// Non-terminal: one validated coding deliverable captured after a
    /// completed `build_software` call (Coding M004). Additive over event
    /// version 1; a client that does not know the kind ignores it. The event
    /// carries display metadata only: no workspace path, no artifact path and
    /// no file bytes. The persisted `coding_artifact` message part is the
    /// reload source of truth; this event is the live stream row.
    CodingArtifact {
        artifact_id: String,
        attachment_id: String,
        library_asset_id: String,
        title: String,
        kind: String,
        bytes: u64,
        entrypoint: bool,
        previewable: bool,
    },
    /// Non-terminal: the run asked the owner one or more structured questions
    /// and is waiting for the answers (Questions M001). The questions travel
    /// with the event so a client can render the card without a second
    /// request, and the question id is the handle the answer route takes.
    /// Additive over event version 1; a client that does not know the kind
    /// ignores it.
    QuestionReady {
        question_id: String,
        conversation_id: String,
        questions: Vec<PendingQuestion>,
    },
    Completed {
        finish_reason: Option<String>,
        /// Final assistant text when server post-processing replaces the streamed draft.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        final_text: Option<String>,
        /// Generated academic report attachment, if the run completed PDF delivery.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        research_paper: Option<ResearchPaperArtifact>,
        /// Visible evidence gaps. Additive; old rows parse.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        gaps: Vec<String>,
    },
    Cancelled,
    Failed {
        code: String,
        message: String,
    },
    Interrupted,
}

/// One attachment that contributed an excerpt to a run. Aliases are stable
/// for the run (`A1..An`) and page spans are omitted when the extractor has no
/// real page anchors.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct AttachmentGroundingItem {
    pub alias: String,
    pub attachment_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_start: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_end: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ToolCallReady {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// One structured question the run is waiting on (Questions M001).
///
/// The prompt is the question the agent asked. The options are the choices
/// the agent offered; the owner may pick one, type their own answer, or skip
/// the question. An empty options list means the question is free-form only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct PendingQuestion {
    pub id: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<QuestionOption>,
    /// True when the owner may type an answer that is not one of the options.
    #[serde(default)]
    pub allow_freeform: bool,
    /// True when the owner may skip this question and move on.
    #[serde(default)]
    pub allow_skip: bool,
}

/// One choice the agent offered for a question.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct QuestionOption {
    pub id: String,
    pub label: String,
}

/// Sanitized subset of MCP Apps `_meta.ui` that the renderer may need.
///
/// The plugin HTML, raw `_meta`, and unvalidated CSP strings are never copied
/// here; `WidgetCspDomains` only holds origins that already passed the server's
/// CSP-domain validator.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct WidgetUiMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefers_border: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp: Option<WidgetCspDomains>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct WidgetCspDomains {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connect_domains: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_domains: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frame_domains: Vec<String>,
}

impl WidgetCspDomains {
    pub fn is_empty(&self) -> bool {
        self.connect_domains.is_empty()
            && self.resource_domains.is_empty()
            && self.frame_domains.is_empty()
    }
}

impl WidgetUiMeta {
    pub fn is_empty(&self) -> bool {
        self.prefers_border.is_none()
            && self.domain.is_none()
            && self.csp.as_ref().is_none_or(WidgetCspDomains::is_empty)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ResearchPaperExport {
    pub format: String,
    pub attachment_id: String,
    pub name: String,
    pub media_type: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ResearchPaperArtifact {
    pub attachment_id: String,
    pub name: String,
    pub bytes: u64,
    pub title: String,
    pub cited_sources: u32,
    pub source_count: u32,
    #[serde(default)]
    pub verification: ResearchPaperVerification,
    /// Deterministic citation-audit result (M008). Optional so old artifacts
    /// parse unchanged; `verified` now means the verifier returned and this
    /// audit passed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit: Option<ResearchAudit>,
    /// Additional rendered formats beyond the primary PDF (M012). Optional so
    /// old artifacts and old export bundles parse unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exports: Vec<ResearchPaperExport>,
}

/// Bounded citation-audit counters and short issue strings. Report text is
/// never stored here.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ResearchAudit {
    #[serde(default)]
    pub claims_checked: u32,
    #[serde(default)]
    pub claims_flagged: u32,
    #[serde(default)]
    pub unknown_citations: u32,
    #[serde(default)]
    pub uncited_paragraphs: u32,
    #[serde(default)]
    pub numeric_mismatches: u32,
    #[serde(default)]
    pub passed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<String>,
}

impl ResearchAudit {
    /// Issues worth showing to the owner; the count is the audit's own.
    pub fn issue_count(&self) -> u32 {
        self.unknown_citations
            .saturating_add(self.uncited_paragraphs)
            .saturating_add(self.numeric_mismatches)
            .max(self.issues.len() as u32)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResearchPaperVerification {
    Verified,
    #[default]
    Draft,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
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

/// Evidence bundle produced by the M010 search subagent.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ResearchBundle {
    pub id: String,
    pub question: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect: Option<String>,
    pub tier: String,
    pub summary: String,
    #[serde(default)]
    pub claims: Vec<BundleClaim>,
    #[serde(default)]
    pub sources: Vec<BundleSource>,
    #[serde(default)]
    pub coverage: Vec<BundleCoverage>,
    #[serde(default)]
    pub gaps: Vec<String>,
    #[serde(default)]
    pub provider_failures: Vec<ProviderFailure>,
    #[serde(default)]
    pub queries_tried: Vec<String>,
    #[serde(default)]
    pub elapsed_ms: u64,
    #[serde(default)]
    pub usage: BundleUsage,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct BundleClaim {
    pub text: String,
    #[serde(default)]
    pub source_ids: Vec<String>,
    #[serde(default)]
    pub confidence: String,
    #[serde(default)]
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct BundleSource {
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub authority: String,
    #[serde(default)]
    pub confidence: String,
    #[serde(default)]
    pub relevance: String,
    #[serde(default)]
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct BundleCoverage {
    pub aspect: String,
    pub status: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ProviderFailure {
    pub provider: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct BundleUsage {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub provider_requests: u32,
    #[serde(default)]
    pub searches: u32,
    #[serde(default)]
    pub fetches: u32,
    /// Bounded repository reads (`repo_map` plus each `repo_fetch`).
    #[serde(default)]
    pub repo_reads: u32,
}

const MAX_BUNDLE_ID_CHARS: usize = 128;
const MAX_BUNDLE_QUESTION_CHARS: usize = 2_000;
const MAX_BUNDLE_SUMMARY_CHARS: usize = 2_000;
const MAX_BUNDLE_CLAIMS: usize = 12;
const MAX_BUNDLE_CLAIM_TEXT_CHARS: usize = 1_000;
const MAX_BUNDLE_CLAIM_SOURCES: usize = 12;
const MAX_BUNDLE_CONFLICTS: usize = 8;
const MAX_BUNDLE_SOURCES: usize = 12;
const MAX_BUNDLE_SOURCE_TITLE_CHARS: usize = 500;
const MAX_BUNDLE_SOURCE_URL_CHARS: usize = 2_048;
const MAX_BUNDLE_EXCERPT_CHARS: usize = 500;
const MAX_BUNDLE_COVERAGE: usize = 8;
const MAX_BUNDLE_GAPS: usize = 12;
const MAX_BUNDLE_QUERIES: usize = 16;
const MAX_BUNDLE_PROVIDER_FAILURES: usize = 8;
const MAX_BUNDLE_METADATA_CHARS: usize = 100;
const MAX_BUNDLE_NOTE_CHARS: usize = 500;
const MAX_BUNDLE_PART_CHARS: usize = 8_000;

fn bounded_text(value: &str, max_chars: usize) -> String {
    value.trim().chars().take(max_chars).collect()
}

fn bounded_items(items: &[String], max_items: usize, max_chars: usize) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| {
            let item = bounded_text(item, max_chars);
            (!item.is_empty()).then_some(item)
        })
        .take(max_items)
        .collect()
}

/// The part limit is expressed in characters, not UTF-8 bytes, so a
/// non-ASCII summary does not silently lose claims and sources.
fn serialized_chars(value: &serde_json::Value) -> usize {
    serde_json::to_string(value)
        .map(|encoded| encoded.chars().count())
        .unwrap_or(usize::MAX)
}

impl ResearchBundle {
    /// Trim whitespace, drop empty list entries, and cap bounded fields.
    pub fn validate(&mut self) {
        self.id = bounded_text(&self.id, MAX_BUNDLE_ID_CHARS);
        self.question = self.question.trim().to_owned();
        self.aspect = self
            .aspect
            .as_deref()
            .map(|aspect| bounded_text(aspect, MAX_BUNDLE_METADATA_CHARS))
            .filter(|aspect| !aspect.is_empty());
        self.tier = bounded_text(&self.tier, MAX_BUNDLE_METADATA_CHARS);
        self.summary = bounded_text(&self.summary, MAX_BUNDLE_SUMMARY_CHARS);

        self.claims.truncate(MAX_BUNDLE_CLAIMS);
        for claim in &mut self.claims {
            claim.text = bounded_text(&claim.text, MAX_BUNDLE_CLAIM_TEXT_CHARS);
            claim.confidence = bounded_text(&claim.confidence, MAX_BUNDLE_METADATA_CHARS);
            claim.source_ids = bounded_items(
                &claim.source_ids,
                MAX_BUNDLE_CLAIM_SOURCES,
                MAX_BUNDLE_ID_CHARS,
            );
            claim.conflicts = bounded_items(
                &claim.conflicts,
                MAX_BUNDLE_CONFLICTS,
                MAX_BUNDLE_NOTE_CHARS,
            );
        }

        self.sources.truncate(MAX_BUNDLE_SOURCES);
        for source in &mut self.sources {
            source.id = bounded_text(&source.id, MAX_BUNDLE_ID_CHARS);
            source.title = bounded_text(&source.title, MAX_BUNDLE_SOURCE_TITLE_CHARS);
            source.url = bounded_text(&source.url, MAX_BUNDLE_SOURCE_URL_CHARS);
            source.role = bounded_text(&source.role, MAX_BUNDLE_METADATA_CHARS);
            source.authority = bounded_text(&source.authority, MAX_BUNDLE_METADATA_CHARS);
            source.confidence = bounded_text(&source.confidence, MAX_BUNDLE_METADATA_CHARS);
            source.relevance = bounded_text(&source.relevance, MAX_BUNDLE_METADATA_CHARS);
            source.excerpt = bounded_text(&source.excerpt, MAX_BUNDLE_EXCERPT_CHARS);
        }

        self.coverage.truncate(MAX_BUNDLE_COVERAGE);
        for item in &mut self.coverage {
            item.aspect = bounded_text(&item.aspect, MAX_BUNDLE_METADATA_CHARS);
            item.status = bounded_text(&item.status, MAX_BUNDLE_METADATA_CHARS);
            item.note = bounded_text(&item.note, MAX_BUNDLE_NOTE_CHARS);
        }

        self.gaps = bounded_items(&self.gaps, MAX_BUNDLE_GAPS, MAX_BUNDLE_NOTE_CHARS);
        self.queries_tried = bounded_items(
            &self.queries_tried,
            MAX_BUNDLE_QUERIES,
            MAX_BUNDLE_NOTE_CHARS,
        );

        self.provider_failures
            .truncate(MAX_BUNDLE_PROVIDER_FAILURES);
        for failure in &mut self.provider_failures {
            failure.provider = bounded_text(&failure.provider, MAX_BUNDLE_METADATA_CHARS);
            failure.message = bounded_text(&failure.message, MAX_BUNDLE_NOTE_CHARS);
        }
    }

    /// Bounded, portable projection rendered inside the assistant message.
    pub fn to_message_part(&self) -> serde_json::Value {
        let source_count = self.sources.len();
        let mut part = serde_json::json!({
            "type": "research_bundle",
            "bundle_id": bounded_text(&self.id, MAX_BUNDLE_ID_CHARS),
            "question": bounded_text(&self.question, MAX_BUNDLE_QUESTION_CHARS),
            "aspect": self.aspect.as_deref()
                .map(|aspect| bounded_text(aspect, MAX_BUNDLE_METADATA_CHARS))
                .filter(|aspect| !aspect.is_empty()),
            "tier": bounded_text(&self.tier, MAX_BUNDLE_METADATA_CHARS),
            "summary": bounded_text(&self.summary, MAX_BUNDLE_SUMMARY_CHARS),
            "claims": self.claims.iter().take(MAX_BUNDLE_CLAIMS).map(|claim| serde_json::json!({
                "text": bounded_text(&claim.text, MAX_BUNDLE_CLAIM_TEXT_CHARS),
                "source_ids": bounded_items(&claim.source_ids, MAX_BUNDLE_CLAIM_SOURCES, MAX_BUNDLE_ID_CHARS),
                "confidence": bounded_text(&claim.confidence, MAX_BUNDLE_METADATA_CHARS),
                "conflicts": bounded_items(&claim.conflicts, MAX_BUNDLE_CONFLICTS, MAX_BUNDLE_NOTE_CHARS),
            })).collect::<Vec<_>>(),
            "sources": self.sources.iter().take(MAX_BUNDLE_SOURCES).map(|source| serde_json::json!({
                "id": bounded_text(&source.id, MAX_BUNDLE_ID_CHARS),
                "title": bounded_text(&source.title, MAX_BUNDLE_SOURCE_TITLE_CHARS),
                "url": bounded_text(&source.url, MAX_BUNDLE_SOURCE_URL_CHARS),
                "role": bounded_text(&source.role, MAX_BUNDLE_METADATA_CHARS),
                "authority": bounded_text(&source.authority, MAX_BUNDLE_METADATA_CHARS),
                "confidence": bounded_text(&source.confidence, MAX_BUNDLE_METADATA_CHARS),
            })).collect::<Vec<_>>(),
            "coverage": self.coverage.iter().take(MAX_BUNDLE_COVERAGE).map(|item| serde_json::json!({
                "aspect": bounded_text(&item.aspect, MAX_BUNDLE_METADATA_CHARS),
                "status": bounded_text(&item.status, MAX_BUNDLE_METADATA_CHARS),
                "note": bounded_text(&item.note, MAX_BUNDLE_NOTE_CHARS),
            })).collect::<Vec<_>>(),
            "gaps": bounded_items(&self.gaps, MAX_BUNDLE_GAPS, MAX_BUNDLE_NOTE_CHARS),
            "source_count": source_count,
            "elapsed_ms": self.elapsed_ms,
        });
        if serialized_chars(&part) <= MAX_BUNDLE_PART_CHARS {
            reconcile_part_claim_sources(&mut part);
            return part;
        }

        if let Some(coverage) = part
            .get_mut("coverage")
            .and_then(|value| value.as_array_mut())
        {
            for item in coverage {
                if let Some(object) = item.as_object_mut() {
                    object.remove("note");
                }
            }
        }
        while serialized_chars(&part) > MAX_BUNDLE_PART_CHARS
            && part
                .get_mut("claims")
                .and_then(|value| value.as_array_mut())
                .is_some_and(|claims| claims.pop().is_some())
        {}
        while serialized_chars(&part) > MAX_BUNDLE_PART_CHARS
            && part
                .get_mut("sources")
                .and_then(|value| value.as_array_mut())
                .is_some_and(|sources| sources.pop().is_some())
        {}

        // The always-required fields alone must fit. In the pathological case
        // where retained metadata is still too large, shed optional metadata.
        if serialized_chars(&part) > MAX_BUNDLE_PART_CHARS
            && let Some(object) = part.as_object_mut()
        {
            object.remove("gaps");
            object.remove("coverage");
            object.remove("aspect");
        }
        if serialized_chars(&part) > MAX_BUNDLE_PART_CHARS
            && let Some(question) = part.get_mut("question")
        {
            *question = serde_json::Value::String(String::new());
        }
        if serialized_chars(&part) > MAX_BUNDLE_PART_CHARS
            && let Some(object) = part.as_object_mut()
        {
            if let Some(summary) = object
                .get("summary")
                .and_then(|summary| summary.as_str())
                .map(|summary| bounded_text(summary, MAX_BUNDLE_METADATA_CHARS))
            {
                object.insert("summary".into(), serde_json::Value::String(summary));
            }
            object.remove("tier");
        }
        reconcile_part_claim_sources(&mut part);
        part
    }
}

/// Drops claim source IDs whose source was truncated from the part, drops
/// claims with no remaining source IDs, and recomputes `source_count` from the
/// sources actually present. Runs after every truncation branch.
fn reconcile_part_claim_sources(part: &mut serde_json::Value) {
    let source_count = part
        .get("sources")
        .and_then(|sources| sources.as_array())
        .map(Vec::len)
        .unwrap_or(0);
    let source_ids: std::collections::HashSet<String> = part
        .get("sources")
        .and_then(|sources| sources.as_array())
        .into_iter()
        .flatten()
        .filter_map(|source| source.get("id").and_then(|id| id.as_str()))
        .map(str::to_owned)
        .collect();
    if let Some(claims) = part
        .get_mut("claims")
        .and_then(|claims| claims.as_array_mut())
    {
        for claim in claims.iter_mut() {
            if let Some(ids) = claim
                .get_mut("source_ids")
                .and_then(|ids| ids.as_array_mut())
            {
                ids.retain(|id| id.as_str().is_some_and(|id| source_ids.contains(id)));
            }
        }
        claims.retain(|claim| {
            claim
                .get("source_ids")
                .and_then(|ids| ids.as_array())
                .is_some_and(|ids| !ids.is_empty())
        });
    }
    if let Some(object) = part.as_object_mut() {
        object.insert("source_count".into(), serde_json::Value::from(source_count));
    }
}

/// Message-part types currently written by the server or interpreted by the web UI.
///
/// This remains an open wire format: ContentPartType::Unknown retains a future
/// discriminator, and ContentPart::fields retains fields this client does not
/// model. The stored content_json column remains a string.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KnownContentPartType {
    Text,
    Attachment,
    Document,
    Widget,
    ResearchBundle,
    ResearchPaper,
    CodingArtifact,
    CodingResult,
    Gaps,
    GenerationIncomplete,
    Tool,
    AttachmentUsage,
    Work,
    MemorySources,
}

impl KnownContentPartType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Attachment => "attachment",
            Self::Document => "document",
            Self::Widget => "widget",
            Self::ResearchBundle => "research_bundle",
            Self::ResearchPaper => "research_paper",
            Self::CodingArtifact => "coding_artifact",
            Self::CodingResult => "coding_result",
            Self::Gaps => "gaps",
            Self::GenerationIncomplete => "generation_incomplete",
            Self::Tool => "tool",
            Self::AttachmentUsage => "attachment_usage",
            Self::Work => "work",
            Self::MemorySources => "memory_sources",
        }
    }
}

pub const KNOWN_CONTENT_PART_TYPES: [&str; 14] = [
    KnownContentPartType::Text.as_str(),
    KnownContentPartType::Attachment.as_str(),
    KnownContentPartType::Document.as_str(),
    KnownContentPartType::Widget.as_str(),
    KnownContentPartType::ResearchBundle.as_str(),
    KnownContentPartType::ResearchPaper.as_str(),
    KnownContentPartType::CodingArtifact.as_str(),
    KnownContentPartType::CodingResult.as_str(),
    KnownContentPartType::Gaps.as_str(),
    KnownContentPartType::GenerationIncomplete.as_str(),
    KnownContentPartType::Tool.as_str(),
    KnownContentPartType::AttachmentUsage.as_str(),
    KnownContentPartType::Work.as_str(),
    KnownContentPartType::MemorySources.as_str(),
];

/// Known discriminators decode to a typed enum; any later discriminator remains
/// available as its original string and does not make the whole message unreadable.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(untagged)]
pub enum ContentPartType {
    Known(KnownContentPartType),
    Unknown(String),
}

/// One ordered entry in a stored message content array. Unmodeled fields are
/// flattened into fields so decoding and re-encoding does not discard data.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct ContentPart {
    #[serde(rename = "type")]
    pub part_type: ContentPartType,
    #[serde(flatten)]
    pub fields: serde_json::Map<String, serde_json::Value>,
}

/// Parse only a valid JSON array of content parts. A non-array or malformed
/// content_json returns None, leaving the caller's raw string untouched.
pub fn parse_content_parts(content_json: &str) -> Option<Vec<ContentPart>> {
    let value: serde_json::Value = serde_json::from_str(content_json).ok()?;
    if !value.is_array() {
        return None;
    }
    serde_json::from_value(value).ok()
}

/// Encode a successfully parsed content-part array without inventing a row version.
pub fn encode_content_parts(parts: &[ContentPart]) -> Result<String, serde_json::Error> {
    serde_json::to_string(parts)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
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
    #[serde(default = "default_true")]
    pub model_ui: bool,
    /// Tier 3 MCP Apps plugin tools for new runs. Default off; historical
    /// widget parts still render when the flag is off.
    #[serde(default)]
    pub model_plugins: bool,
    #[serde(default)]
    pub page_id: Option<String>,
}

/// Conversation list response view; the live-generation marker is API-only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ConversationListEntry {
    #[serde(flatten)]
    pub conversation: ConversationSummary,
    pub generating: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct MessageRecord {
    pub id: String,
    pub conversation_id: String,
    pub branch_id: String,
    pub parent_id: Option<String>,
    pub role: String,
    pub content_json: String,
    pub created_at_ms: i64,
}

/// Bots M016: one message of a closed prefix. The archived timestamp is the
/// only difference from a live `MessageRecord`, and it is returned only by the
/// archived-transcript view.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ArchivedMessageRecord {
    pub id: String,
    pub conversation_id: String,
    pub branch_id: String,
    pub parent_id: Option<String>,
    pub role: String,
    pub content_json: String,
    pub created_at_ms: i64,
    pub archived_at_ms: i64,
}

/// A conversation branch as returned by the client API.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct BranchRecord {
    pub id: String,
    pub conversation_id: String,
    pub name: String,
    pub tip_message_id: Option<String>,
    pub created_at_ms: i64,
}

/// Conversation detail response view; deliberately separate from store-only rows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ConversationDetail {
    pub conversation: ConversationSummary,
    pub messages: Vec<MessageRecord>,
    pub branches: Vec<BranchRecord>,
}

/// Run response view used by the client. Store-only snapshots are not published.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct RunResponse {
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
    pub project_instructions_snapshot: Option<String>,
    #[serde(default)]
    pub memory_snapshot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    #[serde(default)]
    pub page_context_snapshot: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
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
    pub project_instructions_snapshot: Option<String>,
    #[serde(default)]
    pub memory_snapshot: Option<String>,
    /// Provider M004: the canonical thinking level sent as `reasoning_effort`.
    /// `None` means the request omitted the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    #[serde(default)]
    pub page_context_snapshot: Option<String>,
}

impl From<RunRecord> for RunResponse {
    fn from(run: RunRecord) -> Self {
        Self {
            id: run.id,
            conversation_id: run.conversation_id,
            branch_id: run.branch_id,
            parent_message_id: run.parent_message_id,
            model_connection_id: run.model_connection_id,
            model_id: run.model_id,
            status: run.status,
            last_sequence: run.last_sequence,
            partial_text: run.partial_text,
            partial_reasoning: run.partial_reasoning,
            instructions_snapshot: run.instructions_snapshot,
            project_instructions_snapshot: run.project_instructions_snapshot,
            memory_snapshot: run.memory_snapshot,
            thinking_level: run.thinking_level,
            created_at_ms: run.created_at_ms,
            updated_at_ms: run.updated_at_ms,
            page_context_snapshot: run.page_context_snapshot,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_research_paper_artifact_without_audit_still_parses() {
        let value = serde_json::json!({
            "attachment_id": "att_1",
            "name": "report.pdf",
            "bytes": 1024,
            "title": "Old report",
            "cited_sources": 3,
            "source_count": 5,
            "verification": "verified"
        });
        let artifact: ResearchPaperArtifact = serde_json::from_value(value).unwrap();
        assert!(artifact.audit.is_none());
        assert!(artifact.exports.is_empty());
        assert_eq!(artifact.verification, ResearchPaperVerification::Verified);
        let encoded = serde_json::to_value(&artifact).unwrap();
        assert!(encoded.get("audit").is_none());
        assert!(encoded.get("exports").is_none());
    }

    #[test]
    fn research_paper_exports_round_trip_and_tolerate_unknown_formats() {
        let artifact = ResearchPaperArtifact {
            attachment_id: "att_pdf".into(),
            name: "report.pdf".into(),
            bytes: 1024,
            title: "Report".into(),
            cited_sources: 2,
            source_count: 4,
            verification: ResearchPaperVerification::Verified,
            audit: None,
            exports: vec![
                ResearchPaperExport {
                    format: "pdf".into(),
                    attachment_id: "att_pdf".into(),
                    name: "report.pdf".into(),
                    media_type: "application/pdf".into(),
                    bytes: 1024,
                },
                ResearchPaperExport {
                    format: "markdown".into(),
                    attachment_id: "att_md".into(),
                    name: "report.md".into(),
                    media_type: "text/plain".into(),
                    bytes: 512,
                },
            ],
        };
        let value = serde_json::to_value(&artifact).unwrap();
        assert_eq!(value["exports"][1]["format"], "markdown");
        let decoded: ResearchPaperArtifact = serde_json::from_value(value).unwrap();
        assert_eq!(decoded, artifact);

        let unknown: ResearchPaperArtifact = serde_json::from_value(serde_json::json!({
            "attachment_id": "att_pdf",
            "name": "report.pdf",
            "bytes": 1024,
            "title": "Report",
            "cited_sources": 0,
            "source_count": 0,
            "verification": "draft",
            "exports": [{
                "format": "html",
                "attachment_id": "att_html",
                "name": "report.html",
                "media_type": "text/html",
                "bytes": 10
            }]
        }))
        .unwrap();
        assert_eq!(unknown.exports[0].format, "html");
    }

    #[test]
    fn audit_fields_round_trip_and_issue_count_is_bounded() {
        let audit = ResearchAudit {
            claims_checked: 4,
            claims_flagged: 2,
            unknown_citations: 1,
            uncited_paragraphs: 1,
            numeric_mismatches: 0,
            passed: false,
            issues: vec!["unknown citation: src_x".into()],
        };
        assert_eq!(audit.issue_count(), 2);
        let value = serde_json::to_value(&audit).unwrap();
        let decoded: ResearchAudit = serde_json::from_value(value).unwrap();
        assert_eq!(decoded, audit);
    }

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

    #[test]
    fn tool_activity_optional_metadata_is_additive_and_round_trips() {
        let legacy: GenerationEvent = serde_json::from_value(serde_json::json!({
            "version": 1,
            "run_id": "run-1",
            "sequence": 3,
            "event": {
                "type": "tool_activity",
                "phase": "search",
                "label": "Searching",
                "evidence_id": "ev-1"
            }
        }))
        .unwrap();
        let GenerationEventKind::ToolActivity {
            phase,
            label,
            evidence_id,
            aspect_id,
            memory_id,
            source_message_id,
        } = legacy.event
        else {
            panic!("expected a tool activity event");
        };
        assert_eq!(phase, "search");
        assert_eq!(label, "Searching");
        assert_eq!(evidence_id.as_deref(), Some("ev-1"));
        assert_eq!(aspect_id, None);
        assert_eq!(memory_id, None);
        assert_eq!(source_message_id, None);

        let encoded = serde_json::to_value(GenerationEvent {
            version: GENERATION_EVENT_VERSION,
            run_id: "run-1".into(),
            sequence: 4,
            event: GenerationEventKind::ToolActivity {
                phase: "read".into(),
                label: "Reading".into(),
                evidence_id: None,
                aspect_id: Some("architecture".into()),
                memory_id: Some("memory-1".into()),
                source_message_id: Some("message-1".into()),
            },
        })
        .unwrap();
        assert_eq!(encoded["event"]["aspect_id"], "architecture");
        assert_eq!(encoded["event"]["memory_id"], "memory-1");
        assert_eq!(encoded["event"]["source_message_id"], "message-1");
        assert!(encoded["event"].get("evidence_id").is_none());

        let decoded: GenerationEvent = serde_json::from_value(encoded).unwrap();
        assert!(matches!(
            decoded.event,
            GenerationEventKind::ToolActivity {
                aspect_id: Some(ref aspect),
                memory_id: Some(ref memory_id),
                source_message_id: Some(ref source_message_id),
                ..
            } if aspect == "architecture" && memory_id == "memory-1" && source_message_id == "message-1"
        ));
    }

    #[test]
    fn widget_ready_event_round_trips_typed_json_fields() {
        let event = GenerationEvent {
            version: GENERATION_EVENT_VERSION,
            run_id: "run-1".into(),
            sequence: 9,
            event: GenerationEventKind::WidgetReady {
                widget_id: "call_1".into(),
                plugin_id: "local-weather".into(),
                resource_uri: "ui://weather/current".into(),
                tool_call_id: "call_1".into(),
                tool_name: "get_weather".into(),
                input: serde_json::json!({"location": "Berlin"}),
                content_text: "18 C and cloudy in Berlin.".into(),
                structured_content: serde_json::json!({"temperature": 18}),
                meta: serde_json::json!({"source": "weather-api"}),
                ui_meta: WidgetUiMeta {
                    prefers_border: Some(true),
                    domain: None,
                    csp: Some(WidgetCspDomains {
                        connect_domains: vec!["https://api.example.com".into()],
                        resource_domains: Vec::new(),
                        frame_domains: Vec::new(),
                    }),
                },
            },
        };
        let encoded = serde_json::to_value(&event).unwrap();
        assert_eq!(encoded["event"]["type"], "widget_ready");
        assert_eq!(encoded["event"]["input"]["location"], "Berlin");
        assert_eq!(encoded["event"]["structured_content"]["temperature"], 18);
        assert_eq!(
            encoded["event"]["ui_meta"]["csp"]["connect_domains"][0],
            "https://api.example.com"
        );
        assert_eq!(
            serde_json::from_value::<GenerationEvent>(encoded).unwrap(),
            event
        );
    }

    #[test]
    fn completed_event_parses_legacy_json_without_gaps() {
        let event: GenerationEvent = serde_json::from_value(serde_json::json!({
            "version": 1,
            "run_id": "run-1",
            "sequence": 2,
            "event": {
                "type": "completed",
                "finish_reason": "stop",
                "final_text": "legacy answer"
            }
        }))
        .unwrap();
        let GenerationEventKind::Completed {
            gaps, final_text, ..
        } = event.event
        else {
            panic!("expected a completed event");
        };
        assert!(gaps.is_empty());
        assert_eq!(final_text.as_deref(), Some("legacy answer"));

        let encoded = serde_json::to_value(GenerationEvent {
            version: GENERATION_EVENT_VERSION,
            run_id: "run-1".into(),
            sequence: 2,
            event: GenerationEventKind::Completed {
                finish_reason: Some("stop".into()),
                final_text: None,
                research_paper: None,
                gaps: Vec::new(),
            },
        })
        .unwrap();
        assert!(encoded["event"].get("gaps").is_none());
    }

    #[test]
    fn research_bundle_defaults_missing_optional_fields() {
        let bundle: ResearchBundle = serde_json::from_value(serde_json::json!({
            "id": "bundle-1",
            "question": "What changed?",
            "tier": "standard",
            "summary": "A bounded summary."
        }))
        .unwrap();
        assert_eq!(bundle.aspect, None);
        assert!(bundle.claims.is_empty());
        assert!(bundle.sources.is_empty());
        assert!(bundle.coverage.is_empty());
        assert!(bundle.gaps.is_empty());
        assert!(bundle.provider_failures.is_empty());
        assert!(bundle.queries_tried.is_empty());
        assert_eq!(bundle.elapsed_ms, 0);
        assert_eq!(bundle.usage, BundleUsage::default());
        assert_eq!(bundle.usage.repo_reads, 0);

        let partial: BundleClaim = serde_json::from_value(serde_json::json!({
            "text": "Claim"
        }))
        .unwrap();
        assert!(partial.source_ids.is_empty());
        assert!(partial.confidence.is_empty());
        assert!(partial.conflicts.is_empty());
    }

    #[test]
    fn research_bundle_validate_applies_caps_and_trims_empty_values() {
        let long = "x".repeat(3_000);
        let mut bundle = ResearchBundle {
            id: "i".repeat(200),
            question: long.clone(),
            aspect: Some("   ".into()),
            tier: "standard".into(),
            summary: long.clone(),
            claims: (0..20)
                .map(|_| BundleClaim {
                    text: long.clone(),
                    source_ids: vec!["s".repeat(200), "   ".into()],
                    confidence: "high".into(),
                    conflicts: vec!["   ".into(), "conflict".into()],
                })
                .collect(),
            sources: (0..20)
                .map(|_| BundleSource {
                    id: "s".repeat(200),
                    title: long.clone(),
                    url: long.clone(),
                    role: "primary".into(),
                    authority: "high".into(),
                    confidence: "high".into(),
                    relevance: "strong".into(),
                    excerpt: long.clone(),
                })
                .collect(),
            coverage: (0..20)
                .map(|_| BundleCoverage {
                    aspect: "aspect".into(),
                    status: "covered".into(),
                    note: long.clone(),
                })
                .collect(),
            gaps: vec![long.clone(), "  ".into()],
            provider_failures: vec![ProviderFailure {
                provider: long.clone(),
                message: long.clone(),
            }],
            queries_tried: (0..20).map(|_| long.clone()).collect(),
            elapsed_ms: 42,
            usage: BundleUsage::default(),
        };
        bundle.validate();
        assert_eq!(bundle.id.chars().count(), 128);
        assert_eq!(bundle.question.chars().count(), 3_000);
        assert_eq!(bundle.aspect, None);
        assert_eq!(bundle.summary.chars().count(), 2_000);
        assert_eq!(bundle.claims.len(), 12);
        assert_eq!(bundle.claims[0].text.chars().count(), 1_000);
        assert_eq!(bundle.claims[0].source_ids.len(), 1);
        assert_eq!(bundle.claims[0].source_ids[0].chars().count(), 128);
        assert_eq!(bundle.claims[0].conflicts, vec!["conflict"]);
        assert_eq!(bundle.sources.len(), 12);
        assert_eq!(bundle.sources[0].id.chars().count(), 128);
        assert_eq!(bundle.sources[0].title.chars().count(), 500);
        assert_eq!(bundle.sources[0].url.chars().count(), 2_048);
        assert_eq!(bundle.sources[0].excerpt.chars().count(), 500);
        assert_eq!(bundle.coverage.len(), 8);
        assert_eq!(bundle.coverage[0].note.chars().count(), 500);
        assert_eq!(bundle.gaps.len(), 1);
        assert_eq!(bundle.queries_tried.len(), 16);
        assert_eq!(bundle.provider_failures[0].provider.chars().count(), 100);
        assert_eq!(bundle.provider_failures[0].message.chars().count(), 500);
    }

    #[test]
    fn research_bundle_message_part_is_bounded_and_portable() {
        let mut bundle = ResearchBundle {
            id: "bundle-1".into(),
            question: "What is the current state?".into(),
            aspect: Some("architecture".into()),
            tier: "thorough".into(),
            summary: "A summary.".into(),
            claims: (0..12)
                .map(|index| BundleClaim {
                    text: format!("{} {index}", "claim".repeat(200)),
                    source_ids: vec!["source-1".into()],
                    confidence: "high".into(),
                    conflicts: vec![],
                })
                .collect(),
            sources: (0..8)
                .map(|index| BundleSource {
                    id: format!("source-{index}"),
                    title: "Source".repeat(100),
                    url: format!("https://example.test/{}", "path".repeat(500)),
                    role: "primary".into(),
                    authority: "high".into(),
                    confidence: "high".into(),
                    relevance: "strong".into(),
                    excerpt: "excerpt".repeat(100),
                })
                .collect(),
            coverage: (0..8)
                .map(|index| BundleCoverage {
                    aspect: format!("aspect-{index}"),
                    status: "covered".into(),
                    note: "note".repeat(100),
                })
                .collect(),
            gaps: vec!["gap".repeat(100)],
            provider_failures: vec![],
            queries_tried: vec![],
            elapsed_ms: 1_500,
            usage: BundleUsage::default(),
        };
        bundle.validate();
        let part = bundle.to_message_part();
        let encoded = part.to_string();
        assert!(encoded.len() <= 8_000, "part was {} bytes", encoded.len());
        assert_eq!(part["type"], "research_bundle");
        assert_eq!(part["bundle_id"], "bundle-1");
        assert_eq!(part["question"], "What is the current state?");
        assert_eq!(part["aspect"], "architecture");
        assert_eq!(part["tier"], "thorough");
        assert_eq!(part["summary"], "A summary.");
        assert_eq!(
            part["source_count"].as_u64().unwrap() as usize,
            part["sources"].as_array().unwrap().len(),
            "source_count must follow the retained sources"
        );
        assert_eq!(part["elapsed_ms"], 1_500);
        assert!(part["claims"].is_array());
        assert!(part["sources"].is_array());
        assert!(part["coverage"].is_array());
        assert!(part["gaps"].is_array());
        assert!(
            part["sources"].as_array().unwrap().len() < 8,
            "the bounded part should drop sources before exceeding its cap"
        );
    }

    #[test]
    fn research_bundle_message_part_carries_conflicts_and_character_bounds() {
        let mut bundle = ResearchBundle {
            id: "bundle-conflict".into(),
            question: "Which claim wins?".into(),
            aspect: None,
            tier: "standard".into(),
            summary: "A summary.".into(),
            claims: vec![BundleClaim {
                text: "The flag defaults to on.".into(),
                source_ids: vec!["source-1".into()],
                confidence: "medium".into(),
                conflicts: vec!["A second source says it defaults to off.".into()],
            }],
            sources: vec![BundleSource {
                id: "source-1".into(),
                title: "Flag docs".into(),
                url: "https://example.test/flag".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        bundle.validate();
        let part = bundle.to_message_part();
        assert_eq!(
            part["claims"][0]["conflicts"],
            serde_json::json!(["A second source says it defaults to off."])
        );
        assert_eq!(part["source_count"].as_u64(), Some(1));
    }

    #[test]
    fn research_bundle_message_part_measures_the_limit_in_characters() {
        // This bundle is well over 8,000 UTF-8 bytes but under 8,000
        // characters. A byte-based cap would drop claims and sources here.
        let mut bundle = ResearchBundle {
            id: "bundle-nonascii".into(),
            question: "Non-ASCII bundle".into(),
            aspect: None,
            tier: "standard".into(),
            summary: "🙂".repeat(MAX_BUNDLE_SUMMARY_CHARS),
            claims: (0..3)
                .map(|index| BundleClaim {
                    text: "A claim about the evidence.".into(),
                    source_ids: vec![format!("source-{index}")],
                    confidence: "high".into(),
                    conflicts: Vec::new(),
                })
                .collect(),
            sources: (0..3)
                .map(|index| BundleSource {
                    id: format!("source-{index}"),
                    title: "🙂".repeat(MAX_BUNDLE_SOURCE_TITLE_CHARS),
                    url: format!("https://example.test/{index}"),
                    excerpt: "🙂".repeat(MAX_BUNDLE_EXCERPT_CHARS),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        bundle.validate();
        let part = bundle.to_message_part();
        let encoded = part.to_string();
        assert!(
            encoded.chars().count() <= MAX_BUNDLE_PART_CHARS,
            "part was {} characters",
            encoded.chars().count()
        );
        assert_eq!(
            part["sources"].as_array().unwrap().len(),
            3,
            "character-bounded part must keep all non-ASCII sources"
        );
        assert_eq!(part["claims"].as_array().unwrap().len(), 3);
        assert_eq!(part["source_count"].as_u64(), Some(3));
    }

    #[test]
    fn research_bundle_message_part_drops_claim_ids_outside_the_portable_sources() {
        let bundle = ResearchBundle {
            id: "bundle-portable".into(),
            question: "q".into(),
            tier: "standard".into(),
            summary: "s".into(),
            claims: vec![
                BundleClaim {
                    text: "kept".into(),
                    source_ids: vec!["source-0".into(), "source-12".into()],
                    confidence: "high".into(),
                    conflicts: vec![],
                },
                BundleClaim {
                    text: "orphan".into(),
                    source_ids: vec!["source-12".into()],
                    confidence: "low".into(),
                    conflicts: vec![],
                },
            ],
            sources: (0..13)
                .map(|index| BundleSource {
                    id: format!("source-{index}"),
                    title: "Source".into(),
                    url: format!("https://example.test/{index}"),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let part = bundle.to_message_part();
        assert_eq!(part["source_count"].as_u64(), Some(12));
        let claims = part["claims"].as_array().unwrap();
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0]["text"], "kept");
        assert_eq!(claims[0]["source_ids"], serde_json::json!(["source-0"]));
    }

    #[test]
    fn reconcile_part_claim_sources_drops_stale_ids_and_orphan_claims() {
        let mut part = serde_json::json!({
            "type": "research_bundle",
            "source_count": 9,
            "claims": [
                {"text": "kept", "source_ids": ["source-1", "source-missing"]},
                {"text": "orphan", "source_ids": ["source-missing"]},
                {"text": "no ids", "source_ids": []}
            ],
            "sources": [{"id": "source-1"}]
        });
        reconcile_part_claim_sources(&mut part);
        assert_eq!(part["source_count"].as_u64(), Some(1));
        let claims = part["claims"].as_array().unwrap();
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0]["source_ids"], serde_json::json!(["source-1"]));
    }
}
