//! Coding 008: the CodeGG embedding host client and the delegation loop.
//!
//! CodeGG runs as the guest process of a workspace VM, spoken to
//! over the helper's piped stdio with CodeGG's embedding host protocol:
//! JSON-RPC 2.0, one object per line, `apiVersion: 1`. There is no ACP, no seed
//! configuration file, no in-VM relay and no shell wrapper: one
//! `codegg host --stdio` process per workspace, one session, one active turn.
//!
//! The provider connection is supplied inline in `session/open` as a descriptor
//! on stdin. It is never an argv value, never a file and never persisted. The
//! reader bounds one frame at 1 MiB (the stricter bound; the
//! contract's own limit is 8 MiB), the writer is serialized, stdout carries
//! protocol frames only and the helper's stderr ring is redacted before it can
//! reach a log line.
//!
//! Secrets: the provider key lives in [`Secret`], which has no `Display` and a
//! redacting `Debug`. It is exposed exactly once, when the descriptor frame is
//! serialized, and again when the stderr redaction list is built. No progress
//! label, tool result, stored row or log line carries it.

use std::{
    collections::{HashMap, VecDeque},
    fmt,
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use eggui_integrations::{catalog::ProviderConnection, openai::ModelDescriptor};
use serde_json::{Map, Value, json};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    process::ChildStdin,
    sync::{Mutex, mpsc, oneshot, watch},
};

use crate::locks::RecoverPoison as _;

use super::{
    CODEGG_GUEST_COMMAND, CODEGG_GUEST_HOME, CODEGG_INPUT_DIR, CODING_DEADLINE_MS, CODING_IMAGE,
    CODING_MAX_WALL_MS, CodingImagePin, coding_call_budget_seconds,
    runtime_manager::NetworkMode,
    supervisor::{CodingLaunch, WorkspaceError, WorkspaceSupervisor},
    workspace::{self, WorkspaceLayout},
};

/// One host-protocol frame may not exceed 1 MiB. Bound is kept: a larger
/// line drops the connection instead of buffering without a limit.
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
/// The helper's stderr ring is bounded at 64 KiB and only feeds a redacted
/// debug line.
pub const STDERR_RING_BYTES: usize = 64 * 1024;
/// The handshake, session-open and session-close timeouts.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
pub const SESSION_OPEN_TIMEOUT: Duration = Duration::from_secs(30);
pub const SESSION_CLOSE_TIMEOUT: Duration = Duration::from_secs(10);
/// The contract bounds admission acknowledgement; a host that waits longer
/// treats the helper as unresponsive.
pub const TURN_SUBMIT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a cancelled turn may take to end before the helper is stopped.
pub const CANCEL_GRACE: Duration = Duration::from_secs(10);
/// The cancel request's acknowledgement is not worth the whole grace; a slow
/// ack must still leave room for `turn/done` inside the 15 s acceptance bound.
pub const CANCEL_ACK_TIMEOUT: Duration = Duration::from_secs(2);
/// Bounded summary and file list in the tool result.
pub const MAX_SUMMARY_CHARS: usize = 4_000;
pub const MAX_RESULT_PATHS: usize = 50;
pub const MAX_RESULT_ARTIFACTS: usize = 20;
/// The brief is bounded so the prompt stays small and predictable.
pub const MAX_BRIEF_BYTES: usize = 8 * 1024;
/// Activity rows per coding call, and the minimum spacing between them.
pub const MAX_ACTIVITY_ROWS: u32 = 120;
pub const ACTIVITY_INTERVAL: Duration = Duration::from_secs(1);
/// Bounded capacity of the coding-progress channel. One slot stays reserved
/// for the final label so a burst can never crowd it out.
pub const PROGRESS_CHANNEL_CAPACITY: usize = 64;
/// Bounded capacity of the per-session guest notification queue. When full,
/// the reader stops draining the pipe until the turn pump catches up, so a
/// notification flood backpressures the guest instead of growing host memory.
pub const EVENT_CHANNEL_CAPACITY: usize = 64;
/// One label is a single bounded line.
pub const MAX_ACTIVITY_LABEL_CHARS: usize = 240;

/// The embedding host's contract version.
pub const API_VERSION: u64 = 1;
/// The descriptor's provider id. It is registered for one session only.
pub const DESCRIPTOR_ID: &str = "eggui";
pub const DESCRIPTOR_DISPLAY_NAME: &str = "EggUI";
/// The descriptor wire surface this build declares.
pub const DESCRIPTOR_PROTOCOL: &str = "chat_completions";
/// Capabilities EggUI requires of CodeGG. `usage` is not required: a host may
/// legitimately receive `reported: false`.
pub const REQUIRED_CAPABILITIES: [&str; 3] = ["descriptor", "streaming", "cancellation"];
/// The provider-only header an OpenCode Go gateway uses for sticky routing.
pub const OPENCODE_SESSION_HEADER: &str = "x-opencode-session";
/// Descriptor bounds from the contract.
pub const MAX_DESCRIPTOR_HEADERS: usize = 16;
pub const MAX_DESCRIPTOR_HEADER_BYTES: usize = 8 * 1024;

/// The sentinel the reader pushes when stdout closes or the protocol is
/// violated, so a turn pump learns it without polling an atomic.
fn closed_event() -> Value {
    json!({ "__host_closed": true })
}

/// True for the notifications that end a turn. While the `turn/submit`
/// acknowledgement is pending, the first terminal event is kept in its own
/// slot so queue overflow can never drop it.
fn is_terminal_event(event: &Value) -> bool {
    matches!(
        event.get("method").and_then(Value::as_str),
        Some("turn/done" | "turn/error")
    )
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Why a coding call could not start, keep running or finish. Every variant has
/// a stable tool code and no variant carries a key, a host path or raw output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodingError {
    /// The configured provider connection does not exist, or CodeGG rejected
    /// the credential.
    ProviderUnconfigured,
    /// The connection has no usable key.
    ProviderKeyMissing,
    /// The model is empty, malformed or not accepted by the provider.
    ModelUnavailable,
    /// `coding_agent` is missing or malformed.
    AgentUnavailable,
    /// The proxy URL is invalid, has credentials or uses plain HTTP off-host.
    ProxyInvalid(String),
    /// Network mode `proxy` without a proxy URL.
    ProxyMissing,
    /// The host handshake did not advertise `apiVersion: 1` and the required
    /// capabilities.
    ProtocolMismatch,
    /// CodeGG rejected the provider descriptor or reported an upstream error.
    ProviderUnsupported,
    /// The request exceeded the model's context window.
    ContextTooLarge,
    /// The upstream is throttling.
    RateLimited,
    /// The helper or CodeGG went away mid-turn.
    RuntimeCrashed,
    /// The prompt exceeded its per-call timeout.
    Timeout,
    /// The owner cancelled the run.
    Cancelled,
    /// The workspace mutex, or the host session, already had an active turn.
    Busy,
    /// A workspace lifecycle operation failed.
    Workspace(WorkspaceError),
    /// CodeGG returned a JSON-RPC error that names no `data.class`.
    Rpc { code: i64, message: String },
    /// The per-run budget is exhausted.
    BudgetExhausted(String),
    /// Starting the call would run past the scheduled deadline.
    DeadlineReached,
}

impl CodingError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::ProviderUnconfigured | Self::ProviderKeyMissing => "coding_provider_unconfigured",
            Self::ModelUnavailable => "coding_model_unavailable",
            Self::AgentUnavailable => "coding_agent_unavailable",
            Self::ProxyInvalid(_) | Self::ProxyMissing => "coding_proxy_invalid",
            Self::ProtocolMismatch => "coding_protocol_mismatch",
            Self::ProviderUnsupported | Self::Rpc { .. } => "coding_provider_unsupported",
            Self::ContextTooLarge => "coding_context_too_large",
            Self::RateLimited => "coding_rate_limited",
            Self::RuntimeCrashed => "coding_runtime_crashed",
            Self::Timeout => "coding_timeout",
            Self::Cancelled => "coding_cancelled",
            Self::Busy => "coding_busy",
            Self::Workspace(_) => "coding_runtime_error",
            Self::BudgetExhausted(_) => "coding_budget_exhausted",
            Self::DeadlineReached => "coding_deadline_reached",
        }
    }

    /// An actionable, secret-free sentence for the model and the owner.
    pub fn message(&self) -> String {
        match self {
            Self::ProviderUnconfigured => {
                "The coding provider connection was not found or rejected the credential. Choose a provider in Settings → Coding."
                    .to_owned()
            }
            Self::ProviderKeyMissing => {
                "The coding provider has no API key. Add one to its provider connection in Settings."
                    .to_owned()
            }
            Self::ModelUnavailable => {
                "The coding model is not available. Choose a model in Settings → Coding."
                    .to_owned()
            }
            Self::AgentUnavailable => {
                "The coding agent name is not valid. Set it in Settings → Coding.".to_owned()
            }
            Self::ProxyInvalid(detail) | Self::BudgetExhausted(detail) => detail.clone(),
            Self::ProxyMissing => {
                "Coding network mode is \"proxy\" but no proxy URL is configured.".to_owned()
            }
            Self::ProtocolMismatch => {
                "The coding runtime returned an incompatible protocol. Coding is disabled until it is updated."
                    .to_owned()
            }
            Self::ProviderUnsupported => {
                "CodeGG rejected this provider configuration. Check the base URL and key in Settings → Providers."
                    .to_owned()
            }
            Self::ContextTooLarge => {
                "The coding request exceeded the model's context window. Start a new workspace or use a model with a larger context."
                    .to_owned()
            }
            Self::RateLimited => {
                "The coding provider is rate limiting requests. Try again shortly.".to_owned()
            }
            Self::RuntimeCrashed => {
                "The coding VM stopped unexpectedly. The workspace and its files are kept; the turn was not retried."
                    .to_owned()
            }
            Self::Timeout => "The coding call exceeded its time limit and was cancelled.".to_owned(),
            Self::Cancelled => {
                "The coding call was cancelled. The workspace remains available.".to_owned()
            }
            Self::Busy => "This workspace is already running a coding call.".to_owned(),
            Self::Workspace(error) => error.message(),
            Self::Rpc { code, message } => {
                format!("CodeGG rejected the request ({code}): {}", bounded(message, 300))
            }
            Self::DeadlineReached => {
                "The scheduled run's coding deadline is too close to start another call.".to_owned()
            }
        }
    }
}

impl From<WorkspaceError> for CodingError {
    fn from(error: WorkspaceError) -> Self {
        match error {
            WorkspaceError::Busy => Self::Busy,
            other => Self::Workspace(other),
        }
    }
}

/// Map the contract's `data.class` onto the stable tool code. The class is the
/// actionable signal; the message is only a fallback for `workspace`.
pub fn map_failure_class(class: Option<&str>, message: &str) -> CodingError {
    match class
        .map(|class| class.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("auth") => CodingError::ProviderUnconfigured,
        Some("model_not_found" | "model_not_supported") => CodingError::ModelUnavailable,
        Some("context_length") => CodingError::ContextTooLarge,
        Some("rate_limit") => CodingError::RateLimited,
        // `transport` and `protocol` are both "the runtime cannot carry this
        // turn"; the workspace and its files survive untouched.
        Some("transport" | "protocol" | "internal") => CodingError::RuntimeCrashed,
        Some("busy") => CodingError::Busy,
        Some("cancelled") => CodingError::Cancelled,
        Some("workspace") => {
            let detail = bounded(message, 300);
            CodingError::Workspace(WorkspaceError::Runtime(if detail.is_empty() {
                "The coding workspace is not accessible.".to_owned()
            } else {
                detail
            }))
        }
        Some("invalid_request" | "upstream") => CodingError::ProviderUnsupported,
        Some("not_initialized" | "unsupported_capability") => CodingError::ProtocolMismatch,
        // A class added after this build is additive; it is not actionable here.
        Some(_) | None => CodingError::ProviderUnsupported,
    }
}

// ---------------------------------------------------------------------------
// Secrets and the provider descriptor
// ---------------------------------------------------------------------------

/// A credential wrapper whose `Debug` never prints the value. The only way to
/// read it is [`Secret::expose`], used at the descriptor-frame and redaction
/// sites.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret([redacted])")
    }
}

/// The factual model metadata a descriptor may carry. EggUI's discovery
/// publishes model ids, modalities and capability strings; the numeric bounds
/// are accepted here so a future discovery source can supply them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModelMetadata {
    pub context_window: Option<u64>,
    pub max_output_tokens: Option<u64>,
    pub supports_tools: Option<bool>,
}

impl ModelMetadata {
    /// True when there is at least one fact worth sending.
    pub fn is_empty(&self) -> bool {
        self.context_window.is_none()
            && self.max_output_tokens.is_none()
            && self.supports_tools.is_none()
    }
}

/// The inline provider descriptor for one session. It travels inside
/// `session/open`; it is never a file, never an argv value and never persisted.
#[derive(Clone, PartialEq, Eq)]
pub struct ProviderDescriptor {
    base_url: String,
    headers: Vec<(String, String)>,
    model_id: String,
    metadata: Option<ModelMetadata>,
    credential: Secret,
}

impl ProviderDescriptor {
    /// Validate and build a descriptor. `headers` are the provider-only headers
    /// the connection needs; the credential travels separately so it can never
    /// be mistaken for a header.
    pub fn new(
        base_url: &str,
        model_id: &str,
        headers: Vec<(String, String)>,
        metadata: Option<ModelMetadata>,
        key: &Secret,
    ) -> Result<Self, CodingError> {
        let model_id = model_id.trim();
        if model_id.is_empty()
            || model_id.chars().count() > 200
            || model_id.chars().any(char::is_control)
        {
            return Err(CodingError::ModelUnavailable);
        }
        let parsed =
            url::Url::parse(base_url.trim()).map_err(|_| CodingError::ProviderUnconfigured)?;
        if !matches!(parsed.scheme(), "http" | "https")
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
        {
            return Err(CodingError::ProviderUnconfigured);
        }
        if key.is_empty() {
            return Err(CodingError::ProviderKeyMissing);
        }
        validate_descriptor_headers(&headers)?;
        let metadata = metadata.filter(|metadata| !metadata.is_empty());
        if let Some(metadata) = metadata {
            validate_model_metadata(metadata)?;
        }
        Ok(Self {
            base_url: base_url.trim().to_owned(),
            headers,
            model_id: model_id.to_owned(),
            metadata,
            credential: key.clone(),
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Header names only. Values are secrets and are never exposed here.
    pub fn header_names(&self) -> Vec<&str> {
        self.headers.iter().map(|(name, _)| name.as_str()).collect()
    }

    pub fn model_id(&self) -> &str {
        &self.model_id
    }

    pub fn metadata(&self) -> Option<ModelMetadata> {
        self.metadata
    }

    pub fn credential(&self) -> &Secret {
        &self.credential
    }

    /// The exact frame value. The caller serializes it straight into the
    /// `session/open` request; it is never formatted or logged.
    pub fn to_json(&self) -> Value {
        let mut provider = Map::new();
        provider.insert("id".to_owned(), json!(DESCRIPTOR_ID));
        provider.insert("displayName".to_owned(), json!(DESCRIPTOR_DISPLAY_NAME));
        provider.insert("baseUrl".to_owned(), json!(self.base_url));
        provider.insert("protocol".to_owned(), json!(DESCRIPTOR_PROTOCOL));
        if !self.headers.is_empty() {
            provider.insert(
                "headers".to_owned(),
                Value::Array(
                    self.headers
                        .iter()
                        .map(|(name, value)| json!({ "name": name, "value": value }))
                        .collect(),
                ),
            );
        }
        provider.insert(
            "credential".to_owned(),
            json!({ "kind": "api_key", "value": self.credential.expose() }),
        );
        if let Some(metadata) = self.metadata {
            let mut model = Map::new();
            model.insert("id".to_owned(), json!(self.model_id));
            if let Some(context_window) = metadata.context_window {
                model.insert("contextWindow".to_owned(), json!(context_window));
            }
            if let Some(max_output_tokens) = metadata.max_output_tokens {
                model.insert("maxOutputTokens".to_owned(), json!(max_output_tokens));
            }
            if let Some(supports_tools) = metadata.supports_tools {
                model.insert("supportsTools".to_owned(), json!(supports_tools));
            }
            provider.insert(
                "models".to_owned(),
                Value::Array(vec![Value::Object(model)]),
            );
        }
        Value::Object(provider)
    }
}

impl fmt::Debug for ProviderDescriptor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderDescriptor")
            .field("base_url", &self.base_url)
            .field("model_id", &self.model_id)
            .field("headers", &self.header_names())
            .field("metadata", &self.metadata)
            .field("credential", &self.credential)
            .finish()
    }
}

/// Build the descriptor for one connection and the conversation's exact model
/// id. The key comes from the same resolution as every other provider call.
pub fn provider_descriptor(
    connection: &ProviderConnection,
    model_id: &str,
    key: &Secret,
    metadata: Option<ModelMetadata>,
) -> Result<ProviderDescriptor, CodingError> {
    let mut headers = Vec::new();
    if connection.send_opencode_session {
        headers.push((
            OPENCODE_SESSION_HEADER.to_owned(),
            uuid::Uuid::new_v4().to_string(),
        ));
    }
    ProviderDescriptor::new(&connection.base_url, model_id, headers, metadata, key)
}

/// Read model facts from EggUI's discovery data when the endpoint published the
/// exact model. Discovery carries modalities and capability strings, not
/// context or output-token bounds, so the numeric fields stay absent; an entry
/// with no useful fact is omitted entirely.
pub fn discovery_metadata(models: &[ModelDescriptor], model_id: &str) -> Option<ModelMetadata> {
    let model_id = model_id.trim();
    let model = models.iter().find(|model| model.id == model_id)?;
    let supports_tools = model.capabilities.as_ref().and_then(|capabilities| {
        capabilities
            .iter()
            .any(|capability| {
                matches!(
                    capability.trim().to_ascii_lowercase().as_str(),
                    "tools" | "tool_call" | "tool_calls" | "function_calling" | "functions"
                )
            })
            .then_some(true)
    });
    let metadata = ModelMetadata {
        context_window: None,
        max_output_tokens: None,
        supports_tools,
    };
    (!metadata.is_empty()).then_some(metadata)
}

fn validate_model_metadata(metadata: ModelMetadata) -> Result<(), CodingError> {
    for value in [metadata.context_window, metadata.max_output_tokens]
        .into_iter()
        .flatten()
    {
        if value == 0 || value > 100_000_000 {
            return Err(CodingError::ModelUnavailable);
        }
    }
    if let (Some(context), Some(output)) = (metadata.context_window, metadata.max_output_tokens)
        && output > context
    {
        return Err(CodingError::ModelUnavailable);
    }
    Ok(())
}

fn validate_descriptor_headers(headers: &[(String, String)]) -> Result<(), CodingError> {
    if headers.len() > MAX_DESCRIPTOR_HEADERS {
        return Err(CodingError::ProviderUnsupported);
    }
    let mut total = 0usize;
    let mut seen = std::collections::HashSet::new();
    for (name, value) in headers {
        if !valid_header_name(name)
            || reserved_header(name)
            || !seen.insert(name.to_ascii_lowercase())
        {
            return Err(CodingError::ProviderUnsupported);
        }
        if value
            .chars()
            .any(|character| character.is_control() || character == '\r' || character == '\n')
        {
            return Err(CodingError::ProviderUnsupported);
        }
        total = total.saturating_add(name.len()).saturating_add(value.len());
    }
    if total > MAX_DESCRIPTOR_HEADER_BYTES {
        return Err(CodingError::ProviderUnsupported);
    }
    Ok(())
}

fn valid_header_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

/// Header families the contract reserves. A credential belongs in
/// `credential`, never in a header.
fn reserved_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(
        name.as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "content-type"
            | "content-length"
            | "host"
            | "user-agent"
    )
}

/// Resolve the connection's key exactly as the provider client does: an inline
/// key wins, otherwise the referenced environment variable. The value is never
/// logged and never returned in an error.
pub fn resolve_provider_key(connection: &ProviderConnection) -> Result<Secret, CodingError> {
    if let Some(key) = connection.api_key.as_ref().map(|key| key.trim())
        && !key.is_empty()
    {
        return Ok(Secret::new(key));
    }
    let Some(name) = connection.api_key_env.as_deref() else {
        return Err(CodingError::ProviderKeyMissing);
    };
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => Ok(Secret::new(value)),
        _ => Err(CodingError::ProviderKeyMissing),
    }
}

// ---------------------------------------------------------------------------
// Framing
// ---------------------------------------------------------------------------

/// One decoded line from the helper's stdout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameEvent {
    /// One complete line, without its terminator.
    Frame(String),
    /// One line exceeded [`MAX_FRAME_BYTES`]; the connection is dropped.
    Oversized,
    /// One line was not valid UTF-8; the connection is dropped.
    Invalid,
}

/// A bounded newline splitter. It tolerates arbitrary chunk boundaries, several
/// frames in one read, and a line that never ends.
#[derive(Debug, Default)]
pub struct FrameBuffer {
    pending: Vec<u8>,
    discarding: bool,
}

impl FrameBuffer {
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<FrameEvent> {
        let mut events = Vec::new();
        self.pending.extend_from_slice(chunk);
        loop {
            let Some(position) = self.pending.iter().position(|byte| *byte == b'\n') else {
                if self.pending.len() > MAX_FRAME_BYTES {
                    self.pending.clear();
                    if !self.discarding {
                        self.discarding = true;
                        events.push(FrameEvent::Oversized);
                    }
                }
                break;
            };
            let mut line: Vec<u8> = self.pending.drain(..=position).collect();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if self.discarding {
                // The tail of an oversized line; its event was already emitted.
                self.discarding = false;
                continue;
            }
            if line.is_empty() {
                continue;
            }
            // A newline can arrive in the same read that crosses the bound, so
            // the completed line is checked too. The buffer never grows past
            // one frame plus one read.
            if line.len() > MAX_FRAME_BYTES {
                events.push(FrameEvent::Oversized);
                continue;
            }
            match String::from_utf8(line) {
                Ok(text) => events.push(FrameEvent::Frame(text)),
                Err(_) => events.push(FrameEvent::Invalid),
            }
        }
        events
    }
}

/// One parsed inbound frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Response {
        id: u64,
        result: Result<Value, RpcError>,
    },
    Notification {
        method: String,
        params: Value,
    },
    /// A request *from* CodeGG. The host protocol allows none; receiving one is
    /// a protocol violation.
    Request {
        method: String,
    },
}

/// A JSON-RPC error object. `class` is the contract's actionable field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub class: Option<String>,
    pub retryable: Option<bool>,
}

/// Parse one frame. A missing shape, a non-object or a non-numeric response id
/// yields `None`, which is a protocol violation for the reader.
pub fn parse_incoming(text: &str) -> Option<Incoming> {
    let value: Value = serde_json::from_str(text).ok()?;
    let object = value.as_object()?;
    let method = object.get("method").and_then(Value::as_str);
    match (method, object.get("id")) {
        (Some(method), Some(_)) => Some(Incoming::Request {
            method: method.to_owned(),
        }),
        (Some(method), None) => Some(Incoming::Notification {
            method: method.to_owned(),
            params: object.get("params").cloned().unwrap_or(Value::Null),
        }),
        (None, Some(id)) => {
            let id = id.as_u64()?;
            let result = match object.get("error") {
                Some(error) => {
                    let data = error.get("data");
                    Err(RpcError {
                        code: error.get("code").and_then(Value::as_i64).unwrap_or(-32000),
                        message: bounded(
                            error
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("CodeGG returned an error."),
                            300,
                        ),
                        class: data
                            .and_then(|data| data.get("class"))
                            .and_then(Value::as_str)
                            .map(|class| class.to_owned()),
                        retryable: data
                            .and_then(|data| data.get("retryable"))
                            .and_then(Value::as_bool),
                    })
                }
                None => Ok(object.get("result").cloned().unwrap_or(Value::Null)),
            };
            Some(Incoming::Response { id, result })
        }
        (None, None) => None,
    }
}

// ---------------------------------------------------------------------------
// Request routing
// ---------------------------------------------------------------------------

/// One reply from CodeGG: a result value or a JSON-RPC error it reported. A
/// JSON-RPC error is data, not a transport failure.
#[derive(Debug, Clone, PartialEq)]
pub enum HostReply {
    Result(Value),
    Rpc(RpcError),
}

/// One transport-level failure: the connection is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostTransportError {
    Closed,
}

type ReplySender = oneshot::Sender<Result<HostReply, HostTransportError>>;

/// Pending request ids. One entry per in-flight request; a response for an id
/// that is not pending is a duplicate and is ignored, never fatal.
#[derive(Debug, Default)]
pub struct RequestRouter {
    pending: HashMap<u64, ReplySender>,
    next_id: u64,
}

impl RequestRouter {
    pub fn register(
        &mut self,
    ) -> (
        u64,
        oneshot::Receiver<Result<HostReply, HostTransportError>>,
    ) {
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        let (sender, receiver) = oneshot::channel();
        self.pending.insert(id, sender);
        (id, receiver)
    }

    pub fn cancel(&mut self, id: u64) {
        self.pending.remove(&id);
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Route one response. A duplicate id matches nothing and is reported so
    /// the caller can log it once; it never resolves another request.
    pub fn resolve(&mut self, id: u64, result: Result<Value, RpcError>) -> bool {
        match self.pending.remove(&id) {
            Some(sender) => {
                let reply = match result {
                    Ok(value) => HostReply::Result(value),
                    Err(error) => HostReply::Rpc(error),
                };
                let _ = sender.send(Ok(reply));
                true
            }
            None => false,
        }
    }

    /// Fail every pending request. Called when stdout closes or the pipe drops.
    pub fn fail_all(&mut self) {
        for (_, sender) in self.pending.drain() {
            let _ = sender.send(Err(HostTransportError::Closed));
        }
    }
}

// ---------------------------------------------------------------------------
// Turns and usage
// ---------------------------------------------------------------------------

/// Provider usage for one turn. Each counter is optional because a provider may
/// report a subset; absence is never coerced to zero.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TurnUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cached_tokens: Option<u64>,
}

impl TurnUsage {
    fn is_empty(&self) -> bool {
        self.input_tokens.is_none() && self.output_tokens.is_none() && self.cached_tokens.is_none()
    }
}

fn merge_usage(previous: Option<TurnUsage>, next: Option<TurnUsage>) -> Option<TurnUsage> {
    match (previous, next) {
        (Some(previous), Some(next)) => Some(TurnUsage {
            input_tokens: next.input_tokens.or(previous.input_tokens),
            output_tokens: next.output_tokens.or(previous.output_tokens),
            cached_tokens: next.cached_tokens.or(previous.cached_tokens),
        }),
        (previous, next) => previous.or(next),
    }
}

fn parse_usage(value: &Value) -> Option<TurnUsage> {
    if value.get("reported").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let usage = TurnUsage {
        input_tokens: value.get("inputTokens").and_then(Value::as_u64),
        output_tokens: value.get("outputTokens").and_then(Value::as_u64),
        cached_tokens: value.get("cachedTokens").and_then(Value::as_u64),
    };
    (!usage.is_empty()).then_some(usage)
}

/// What one accepted turn produced. The delegate adds the git status read and
/// the artifact manifest read before composing the tool result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnReport {
    pub stop_reason: String,
    pub usage: Option<TurnUsage>,
    pub summary: String,
    pub truncated: bool,
}

/// One bounded activity label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodingProgress {
    pub label: String,
}

/// The end state of one coding turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodingTurnStatus {
    Completed,
    Cancelled,
    TimedOut,
    Crashed,
    Failed,
}

#[derive(Debug, Clone)]
pub struct CodingTurnOutcome {
    pub status: CodingTurnStatus,
    pub summary: String,
    pub changed_files: Vec<String>,
    pub changed_truncated: bool,
    pub artifacts: Vec<String>,
    pub warnings: Vec<String>,
    pub elapsed_ms: i64,
    pub model: String,
    pub agent: String,
    pub error_code: Option<&'static str>,
    pub error_message: Option<String>,
    /// The host session this turn used, so the workspace row can remember it.
    pub session_id: Option<String>,
    /// True when the workspace session survived and the next call can reuse it.
    pub session_reusable: bool,
    /// `turn/done`'s stop reason, when the turn completed.
    pub stop_reason: Option<String>,
    /// `turn/usage`, or `turn/done`'s repeat of it, when the provider reported
    /// any counter.
    pub usage: Option<TurnUsage>,
}

impl CodingTurnOutcome {
    fn failure(
        error: &CodingError,
        elapsed_ms: i64,
        session_id: Option<String>,
        session_reusable: bool,
    ) -> Self {
        Self {
            status: match error {
                CodingError::Cancelled => CodingTurnStatus::Cancelled,
                CodingError::Timeout => CodingTurnStatus::TimedOut,
                CodingError::RuntimeCrashed => CodingTurnStatus::Crashed,
                _ => CodingTurnStatus::Failed,
            },
            summary: String::new(),
            changed_files: Vec::new(),
            changed_truncated: false,
            artifacts: Vec::new(),
            warnings: Vec::new(),
            elapsed_ms,
            model: String::new(),
            agent: String::new(),
            error_code: Some(error.code()),
            error_message: Some(error.message()),
            session_id,
            session_reusable,
            stop_reason: None,
            usage: None,
        }
    }
}

/// The exact bounded result shape the model receives.
pub fn format_result(title: &str, outcome: &CodingTurnOutcome) -> String {
    let summary = if outcome.summary.trim().is_empty() {
        "(no summary returned)".to_owned()
    } else {
        outcome
            .summary
            .trim()
            .chars()
            .take(MAX_SUMMARY_CHARS)
            .collect::<String>()
    };
    let changed = if outcome.changed_files.is_empty() {
        "none".to_owned()
    } else {
        let mut list = outcome.changed_files.join(", ");
        if outcome.changed_truncated {
            list.push_str(" (truncated)");
        }
        list
    };
    let artifacts = if outcome.artifacts.is_empty() {
        "none".to_owned()
    } else {
        outcome
            .artifacts
            .iter()
            .take(MAX_RESULT_ARTIFACTS)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    };
    let warnings = if outcome.warnings.is_empty() {
        "none".to_owned()
    } else {
        outcome.warnings.join("; ")
    };
    let mut text = format!(
        "Built in workspace \"{}\".\nSummary: {}\nChanged files: {}\nArtifacts: {}\nElapsed: {}s\nWarnings: {}",
        sanitize_label(title),
        summary,
        changed,
        artifacts,
        outcome.elapsed_ms.max(0) / 1_000,
        warnings
    );
    if let Some(usage) = outcome.usage {
        let mut parts = Vec::new();
        if let Some(input) = usage.input_tokens {
            parts.push(format!("{input} input"));
        }
        if let Some(output) = usage.output_tokens {
            parts.push(format!("{output} output"));
        }
        if let Some(cached) = usage.cached_tokens {
            parts.push(format!("{cached} cached"));
        }
        if !parts.is_empty() {
            text.push_str(&format!("\nUsage: {} tokens", parts.join(", ")));
        }
    }
    if let Some(code) = outcome.error_code {
        text.push_str(&format!("\nError: {code}"));
    }
    text
}

/// The persisted `coding_result` message part. It is what the result card reads
/// after a reload; its shape is unchanged and it carries no host path,
/// credential or raw output.
pub fn coding_result_part(
    workspace_id: &str,
    workspace_title: &str,
    outcome: &CodingTurnOutcome,
) -> Value {
    let summary: String = outcome
        .summary
        .trim()
        .chars()
        .take(MAX_SUMMARY_CHARS)
        .collect();
    let warnings = outcome
        .warnings
        .iter()
        .take(8)
        .map(|warning| warning.trim().chars().take(300).collect::<String>())
        .filter(|warning| !warning.is_empty())
        .collect::<Vec<_>>();
    let mut part = json!({
        "type": "coding_result",
        "workspace_id": workspace_id,
        "workspace_title": sanitize_label(workspace_title),
        "summary": summary,
        "changed_files": outcome.changed_files.iter().take(MAX_RESULT_PATHS).cloned().collect::<Vec<_>>(),
        "changed_files_total": outcome.changed_files.len().min(MAX_RESULT_PATHS),
        "artifacts": outcome.artifacts.iter().take(MAX_RESULT_ARTIFACTS).cloned().collect::<Vec<_>>(),
        "elapsed_seconds": outcome.elapsed_ms.max(0) / 1_000,
        "warnings": warnings,
    });
    if outcome.changed_truncated
        && let Some(object) = part.as_object_mut()
    {
        object.insert("changed_truncated".into(), Value::Bool(true));
    }
    part
}

/// One coding call's request. It never borrows run state that outlives the call
/// and the credential lives only inside the descriptor.
pub struct CodingTurnRequest {
    pub workspace_id: String,
    pub stored_session_id: Option<String>,
    pub brief: String,
    pub model: String,
    pub agent: String,
    pub network: CodingNetwork,
    pub proxy_url: String,
    pub turn_timeout_seconds: u64,
    pub deadline_ms: Option<i64>,
    pub provider: ProviderDescriptor,
}

/// What `session/open` needs beyond the descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSpec {
    pub model: String,
    pub agent: String,
    /// A host-chosen stable id. The protocol persists nothing, so a stored id
    /// names a new session rather than resuming old state.
    pub session_id: Option<String>,
}

/// What `session/open` answered, with the exact model and agent EggUI asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedSession {
    pub session_id: String,
    pub model: String,
    pub agent: String,
}

// ---------------------------------------------------------------------------
// The host session
// ---------------------------------------------------------------------------

/// The bounded agent text and its truncation flag.
#[derive(Debug, Default, Clone)]
struct Projection {
    text: String,
    truncated: bool,
}

impl Projection {
    fn push_text(&mut self, chunk: &str) {
        if self.truncated || chunk.is_empty() {
            return;
        }
        let remaining = 64 * 1024usize.saturating_sub(self.text.len());
        if remaining == 0 {
            self.truncated = true;
            return;
        }
        let mut end = chunk.len().min(remaining);
        while !chunk.is_char_boundary(end) {
            end -= 1;
        }
        self.text.push_str(&chunk[..end]);
        if end < chunk.len() {
            self.truncated = true;
        }
    }

    fn tail(&self, chars: usize) -> String {
        let mut tail = self
            .text
            .chars()
            .rev()
            .take(chars)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<String>();
        while let Some(position) = tail.find('\n') {
            tail.replace_range(..=position, " ");
        }
        tail.trim().to_owned()
    }
}

#[derive(Debug, Default)]
struct StderrRing {
    lines: VecDeque<String>,
    bytes: usize,
}

impl StderrRing {
    fn push(&mut self, line: String) {
        self.bytes = self.bytes.saturating_add(line.len());
        self.lines.push_back(line);
        while self.bytes > STDERR_RING_BYTES || self.lines.len() > 512 {
            let Some(front) = self.lines.pop_front() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(front.len());
        }
    }

    fn text(&self) -> String {
        self.lines.iter().cloned().collect::<Vec<_>>().join("\n")
    }
}

/// A live `codegg host --stdio` process, spoken to over the helper's pipes.
///
/// The reader half is generic so tests can drive the whole protocol over
/// [`tokio::io::duplex`]; production constructs it from the supervisor's
/// [`tokio::process::ChildStdout`] and [`tokio::process::ChildStdin`].
pub struct HostSession<W> {
    writer: Mutex<Option<W>>,
    router: StdMutex<RequestRouter>,
    next_id: AtomicU64,
    closed: AtomicBool,
    protocol_violation: AtomicBool,
    projection: StdMutex<Projection>,
    events: mpsc::Sender<Value>,
    receiver: Mutex<mpsc::Receiver<Value>>,
    stderr: StdMutex<StderrRing>,
    redactions: Vec<String>,
    session_id: StdMutex<Option<String>>,
    opened: StdMutex<Option<OpenedSession>>,
    capabilities: StdMutex<Vec<String>>,
    reader: StdMutex<Option<tokio::task::JoinHandle<()>>>,
}

impl<W> HostSession<W>
where
    W: AsyncWrite + Send + Unpin + 'static,
{
    /// Wrap one connection's pipes and start the single stdout reader loop.
    pub fn new<R>(reader: R, writer: W, redactions: Vec<String>) -> Arc<Self>
    where
        R: AsyncRead + Send + Unpin + 'static,
    {
        let (events, receiver) = mpsc::channel(EVENT_CHANNEL_CAPACITY);
        let session = Arc::new(HostSession {
            writer: Mutex::new(Some(writer)),
            router: StdMutex::new(RequestRouter::default()),
            next_id: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            protocol_violation: AtomicBool::new(false),
            projection: StdMutex::new(Projection::default()),
            events,
            receiver: Mutex::new(receiver),
            stderr: StdMutex::new(StderrRing::default()),
            redactions,
            session_id: StdMutex::new(None),
            opened: StdMutex::new(None),
            capabilities: StdMutex::new(Vec::new()),
            reader: StdMutex::new(None),
        });
        session.clone().start_reader(reader);
        session
    }

    fn start_reader<R>(self: Arc<Self>, mut reader: R)
    where
        R: AsyncRead + Send + Unpin + 'static,
    {
        let session = Arc::clone(&self);
        let handle = tokio::spawn(async move {
            let mut buffer = FrameBuffer::default();
            let mut chunk = vec![0u8; 8 * 1024];
            'read: loop {
                let count = match reader.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(count) => count,
                };
                for event in buffer.feed(&chunk[..count]) {
                    match event {
                        FrameEvent::Frame(text) => {
                            if !session.handle_frame(&text).await {
                                session.protocol_violation.store(true, Ordering::SeqCst);
                                break 'read;
                            }
                        }
                        FrameEvent::Oversized => {
                            tracing::debug!("coding host frame exceeded its 1 MiB bound");
                            session.protocol_violation.store(true, Ordering::SeqCst);
                            break 'read;
                        }
                        FrameEvent::Invalid => {
                            tracing::debug!("coding host frame was not valid UTF-8");
                            session.protocol_violation.store(true, Ordering::SeqCst);
                            break 'read;
                        }
                    }
                }
            }
            // EOF or a protocol violation: every waiter learns it at once.
            session.mark_closed();
        });
        *lock_std(&self.reader) = Some(handle);
    }

    /// Route one frame. `false` means the stream cannot be resynchronized and
    /// the connection must be dropped. Turn notifications await a slot in the
    /// bounded queue, so a full queue blocks the reader (and the guest) instead
    /// of growing host memory.
    async fn handle_frame(&self, text: &str) -> bool {
        let Some(incoming) = parse_incoming(text) else {
            tracing::debug!("coding host received an unparseable frame");
            return false;
        };
        match incoming {
            Incoming::Response { id, result } => {
                let resolved = lock_std(&self.router).resolve(id, result);
                if !resolved {
                    tracing::debug!(id, "coding host ignored a duplicate response id");
                }
                true
            }
            Incoming::Notification { method, params } => {
                if method.starts_with("turn/") {
                    // Everything the turn produces, in order. Unknown turn
                    // notifications are forwarded and ignored by the pump, so an
                    // additive notification kind is harmless.
                    let _ = self
                        .events
                        .send(json!({ "method": method, "params": params }))
                        .await;
                } else {
                    tracing::debug!("coding host ignored notification {method}");
                }
                true
            }
            Incoming::Request { method } => {
                // The host protocol has no server-to-host request.
                tracing::debug!("coding host received an unexpected {method} request");
                false
            }
        }
    }

    fn mark_closed(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.fail_all();
        // The close marker must trail the queued notifications, and callers
        // (a failed write, shutdown) must not block on a full queue. `try_send`
        // covers the common case; when the queue is full a task waits for the
        // next free slot and enqueues the marker after the backlog.
        match self.events.try_send(closed_event()) {
            Ok(()) | Err(mpsc::error::TrySendError::Closed(_)) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                let events = self.events.clone();
                tokio::spawn(async move {
                    let _ = events.send(closed_event()).await;
                });
            }
        }
    }

    fn fail_all(&self) {
        lock_std(&self.router).fail_all();
    }

    fn closed_error(&self) -> CodingError {
        if self.protocol_violation.load(Ordering::SeqCst) {
            CodingError::ProtocolMismatch
        } else {
            CodingError::RuntimeCrashed
        }
    }

    async fn send_value(&self, value: &Value) -> Result<(), CodingError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(self.closed_error());
        }
        let mut line = serde_json::to_vec(value).map_err(|_| CodingError::ProtocolMismatch)?;
        line.push(b'\n');
        let mut slot = self.writer.lock().await;
        let Some(writer) = slot.as_mut() else {
            return Err(self.closed_error());
        };
        let written = writer.write_all(&line).await.is_ok() && writer.flush().await.is_ok();
        drop(slot);
        if !written {
            // A broken pipe is a typed failure, never a panic or a hang.
            self.mark_closed();
            return Err(CodingError::RuntimeCrashed);
        }
        Ok(())
    }

    fn register(
        &self,
    ) -> Result<
        (
            u64,
            oneshot::Receiver<Result<HostReply, HostTransportError>>,
        ),
        CodingError,
    > {
        if self.closed.load(Ordering::SeqCst) {
            return Err(self.closed_error());
        }
        let id = self
            .next_id
            .fetch_add(1, Ordering::SeqCst)
            .saturating_add(1);
        let (sender, receiver) = oneshot::channel();
        lock_std(&self.router).pending.insert(id, sender);
        Ok((id, receiver))
    }

    fn forget(&self, id: u64) {
        lock_std(&self.router).cancel(id);
    }

    /// Send one request and await its reply under `timeout`. A classed
    /// JSON-RPC error becomes its documented tool code; an unclassed one keeps
    /// CodeGG's code and message.
    async fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, CodingError> {
        let (id, reply) = self.register()?;
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        if let Err(error) = self.send_value(&payload).await {
            self.forget(id);
            return Err(error);
        }
        match tokio::time::timeout(timeout, reply).await {
            Err(_) => {
                self.forget(id);
                Err(CodingError::Timeout)
            }
            Ok(Err(_)) | Ok(Ok(Err(_))) => Err(self.closed_error()),
            Ok(Ok(Ok(HostReply::Result(value)))) => Ok(value),
            Ok(Ok(Ok(HostReply::Rpc(error)))) => Err(coding_error_from_rpc(&error)),
        }
    }

    /// `initialize` must be the first request. It is how a version mismatch is
    /// detected: `apiVersion` and every required capability are checked
    /// explicitly rather than assumed.
    pub async fn initialize(&self) -> Result<Vec<String>, CodingError> {
        let value = self
            .request(
                "initialize",
                json!({
                    "clientName": "EggUI",
                    "clientVersion": env!("CARGO_PKG_VERSION"),
                    "capabilities": REQUIRED_CAPABILITIES,
                }),
                HANDSHAKE_TIMEOUT,
            )
            .await?;
        let api_version = value
            .get("apiVersion")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        if api_version != API_VERSION {
            tracing::debug!(api_version, "coding host reported an unknown apiVersion");
            return Err(CodingError::ProtocolMismatch);
        }
        let capabilities = value
            .get("capabilities")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .take(64)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if REQUIRED_CAPABILITIES
            .iter()
            .any(|required| !capabilities.iter().any(|capability| capability == required))
        {
            tracing::debug!(
                ?capabilities,
                "coding host is missing a required capability"
            );
            return Err(CodingError::ProtocolMismatch);
        }
        *lock_std(&self.capabilities) = capabilities.clone();
        Ok(capabilities)
    }

    /// The capabilities `initialize` advertised. Used by diagnostics and tests.
    pub fn capabilities(&self) -> Vec<String> {
        lock_std(&self.capabilities).clone()
    }

    /// `session/open` with the inline descriptor. The descriptor frame is the
    /// only place the credential is serialized.
    pub async fn open(
        &self,
        spec: &SessionSpec,
        provider: &ProviderDescriptor,
    ) -> Result<OpenedSession, CodingError> {
        let session_id = spec
            .session_id
            .clone()
            .filter(|id| valid_session_id(id))
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let value = self
            .request(
                "session/open",
                json!({
                    "workspace": "/workspace",
                    "model": spec.model,
                    "agent": spec.agent,
                    "approval": "yolo",
                    "sandbox": "workspace-write",
                    "sessionId": session_id,
                    "provider": provider.to_json(),
                }),
                SESSION_OPEN_TIMEOUT,
            )
            .await?;
        let opened = OpenedSession {
            session_id: value
                .get("sessionId")
                .and_then(Value::as_str)
                .filter(|id| !id.trim().is_empty())
                .ok_or(CodingError::ProtocolMismatch)?
                .to_owned(),
            model: spec.model.clone(),
            agent: spec.agent.clone(),
        };
        *lock_std(&self.session_id) = Some(opened.session_id.clone());
        *lock_std(&self.opened) = Some(opened.clone());
        Ok(opened)
    }

    pub fn session_id(&self) -> Option<String> {
        lock_std(&self.session_id).clone()
    }

    pub fn opened(&self) -> Option<OpenedSession> {
        lock_std(&self.opened).clone()
    }

    /// True when the session was opened for this exact model and agent. The
    /// model is fixed at `session/open`, so a changed conversation model must
    /// reopen the session.
    pub fn matches_open(&self, model: &str, agent: &str) -> bool {
        lock_std(&self.opened)
            .as_ref()
            .is_some_and(|opened| opened.model == model && opened.agent == agent)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub fn is_live(&self) -> bool {
        !self.is_closed() && !self.protocol_violation.load(Ordering::SeqCst)
    }

    pub fn protocol_violation(&self) -> bool {
        self.protocol_violation.load(Ordering::SeqCst)
    }

    /// Keep a redacted, bounded tail of whatever the helper wrote to stderr.
    /// The raw text never reaches a result, a row or a log line.
    fn note_stderr(&self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let redacted = redact(text, &self.redactions);
        if let Ok(mut ring) = self.stderr.lock() {
            for line in redacted.lines().take(64) {
                ring.push(truncate_for_log(line));
            }
        }
        tracing::debug!("coding helper stderr: {}", truncate_for_log(&redacted));
    }

    /// Redacted stderr. It is only used for a debug line and the crash
    /// diagnostic; it never enters a tool result.
    fn stderr_text(&self) -> String {
        let raw = self
            .stderr
            .lock()
            .map(|ring| ring.text())
            .unwrap_or_default();
        redact(&raw, &self.redactions)
    }

    /// Drop the pipe immediately: the helper sees stdin close and stops the VM
    /// without waiting for a protocol close. Used after a cancelled or
    /// timed-out turn that did not end within its grace.
    async fn drop_pipe(&self) {
        self.writer.lock().await.take();
        if let Some(handle) = lock_std(&self.reader).take() {
            handle.abort();
        }
        // A closed session never pumps again: release whatever is still queued
        // so a bounded backlog does not outlive the pipe. `try_lock` keeps a
        // concurrent pump from blocking shutdown.
        if let Ok(mut events) = self.receiver.try_lock() {
            while events.try_recv().is_ok() {}
        }
        self.mark_closed();
    }

    /// Close the session where possible, then close stdin, which is the
    /// helper's documented graceful stop.
    pub async fn shutdown(&self) {
        if let Some(session_id) = self.session_id() {
            let _ = self
                .request(
                    "session/close",
                    json!({ "sessionId": session_id }),
                    SESSION_CLOSE_TIMEOUT,
                )
                .await;
        }
        self.drop_pipe().await;
    }

    /// Acknowledge one turn and pump its notifications until it ends.
    ///
    /// The session keeps at most one active turn; the delegate's per-workspace
    /// mutex is the authoritative busy guard and CodeGG's `busy` class is the
    /// second line of defence.
    pub async fn turn(
        &self,
        session_id: &str,
        brief: &str,
        budget_seconds: u64,
        cancel: &watch::Receiver<bool>,
        progress: &ProgressSink,
    ) -> Result<TurnReport, CodingError> {
        if !self.is_live() {
            return Err(self.closed_error());
        }
        let turn_id = uuid::Uuid::new_v4().to_string();
        // A late notification from a previous turn must not be attributed here.
        // Hold the receiver for the whole turn: while the `turn/submit`
        // acknowledgement is pending, the sole stdout reader can only be
        // unblocked by draining this queue.
        let mut events = self.receiver.lock().await;
        while events.try_recv().is_ok() {}
        let (id, mut reply) = self.register()?;
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "turn/submit",
            "params": {
                "sessionId": session_id,
                "turnId": turn_id,
                "prompt": brief,
            },
        });
        if let Err(error) = self.send_value(&payload).await {
            self.forget(id);
            return Err(error);
        }
        // Drain the bounded queue while the acknowledgement is in flight. The
        // reader awaits `send` when the queue is full, so waiting on the reply
        // alone would deadlock once more than EVENT_CHANNEL_CAPACITY
        // notifications arrive first. The pre-ACK buffer is bounded at the same
        // capacity: on overflow the oldest non-terminal notification is
        // dropped, which preserves the arrival order of everything retained.
        // The first terminal (`turn/done` or `turn/error`) has its own slot
        // and is never dropped by overflow.
        let submit_deadline = tokio::time::Instant::now() + TURN_SUBMIT_TIMEOUT;
        let mut buffered = VecDeque::new();
        let mut terminal_event = None;
        let acknowledged = loop {
            tokio::select! {
                biased;
                result = &mut reply => break Some(result),
                event = events.recv() => {
                    let Some(event) = event else {
                        self.forget(id);
                        return Err(self.closed_error());
                    };
                    if event.get("__host_closed").is_some() {
                        self.forget(id);
                        return Err(self.closed_error());
                    }
                    if is_terminal_event(&event) {
                        if terminal_event.is_none() {
                            terminal_event = Some(event);
                        }
                    } else {
                        if buffered.len() >= EVENT_CHANNEL_CAPACITY {
                            let _ = buffered.pop_front();
                        }
                        buffered.push_back(event);
                    }
                }
                _ = tokio::time::sleep_until(submit_deadline) => break None,
            }
        };
        let active_turn_id = match acknowledged {
            None => {
                self.forget(id);
                return Err(CodingError::Timeout);
            }
            Some(Err(_)) | Some(Ok(Err(_))) => return Err(self.closed_error()),
            Some(Ok(Ok(HostReply::Rpc(error)))) => return Err(coding_error_from_rpc(&error)),
            // The acknowledgement echoes the turn id. Adopting it means a host
            // that generated its own id still correlates its notifications.
            Some(Ok(Ok(HostReply::Result(value)))) => value
                .get("turnId")
                .and_then(Value::as_str)
                .filter(|id| !id.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| turn_id.clone()),
        };

        let deadline = tokio::time::Instant::now() + Duration::from_secs(budget_seconds.max(60));
        let mut usage = None;
        let mut cancelled = false;
        // Replay pre-ACK notifications in arrival order before the normal pump.
        // They go through the same `apply_event` path, so text, usage, progress
        // and terminal handling behave exactly as if they arrived after the ACK.
        let mut early_terminal = None;
        for event in buffered.into_iter().chain(terminal_event.into_iter()) {
            match self.apply_event(&event, session_id, &active_turn_id, progress, &mut usage) {
                Some(PumpEnd::Done { stop_reason }) => {
                    early_terminal = Some(Ok(stop_reason));
                    break;
                }
                Some(PumpEnd::Failed(error)) => {
                    early_terminal = Some(Err(error));
                    break;
                }
                None => {}
            }
        }
        let terminal = match early_terminal {
            Some(terminal) => Some(terminal),
            None => loop {
                tokio::select! {
                    biased;
                    changed = wait_for_cancel(cancel) => {
                        if changed {
                            cancelled = true;
                            break None;
                        }
                    }
                    event = events.recv() => {
                        let Some(event) = event else {
                            return Err(self.closed_error());
                        };
                        if event.get("__host_closed").is_some() {
                            return Err(self.closed_error());
                        }
                        match self.apply_event(&event, session_id, &active_turn_id, progress, &mut usage) {
                            Some(PumpEnd::Done { stop_reason }) => break Some(Ok(stop_reason)),
                            Some(PumpEnd::Failed(error)) => break Some(Err(error)),
                            None => {}
                        }
                    }
                    _ = tokio::time::sleep_until(deadline) => {
                        break None;
                    }
                }
            },
        };

        if let Some(terminal) = terminal {
            drop(events);
            return match terminal {
                Ok(stop_reason) if stop_reason == "cancelled" => Err(CodingError::Cancelled),
                Ok(stop_reason) => {
                    let (summary, truncated) = {
                        let projection = lock_std(&self.projection);
                        (projection.text.clone(), projection.truncated)
                    };
                    progress.emit_final("CodeGG · finished").await;
                    Ok(TurnReport {
                        stop_reason,
                        usage,
                        summary,
                        truncated,
                    })
                }
                Err(error) => Err(error),
            };
        }

        // Cancelled or over its deadline: ask CodeGG to stop cooperatively and
        // give it the documented grace before the helper is stopped.
        let _ = self
            .request(
                "turn/cancel",
                json!({ "sessionId": session_id, "turnId": turn_id }),
                CANCEL_ACK_TIMEOUT,
            )
            .await;
        let grace = tokio::time::Instant::now() + CANCEL_GRACE;
        loop {
            tokio::select! {
                event = events.recv() => {
                    let Some(event) = event else { break };
                    if event.get("__host_closed").is_some() {
                        break;
                    }
                    if self
                        .apply_event(&event, session_id, &active_turn_id, progress, &mut usage)
                        .is_some()
                    {
                        break;
                    }
                }
                _ = tokio::time::sleep_until(grace) => break,
            }
        }
        drop(events);
        // The plan's bound is explicit: after the grace the helper is stopped,
        // so a cancelled turn never leaves a write in flight. The workspace and
        // its files remain; the next call starts a fresh helper.
        self.drop_pipe().await;
        Err(if cancelled {
            CodingError::Cancelled
        } else {
            CodingError::Timeout
        })
    }

    /// Apply one `turn/*` notification. Unknown methods, other sessions and
    /// other turns are ignored; they are additive and never fatal.
    fn apply_event(
        &self,
        event: &Value,
        session_id: &str,
        turn_id: &str,
        progress: &ProgressSink,
        usage: &mut Option<TurnUsage>,
    ) -> Option<PumpEnd> {
        let method = event.get("method").and_then(Value::as_str)?;
        let params = event.get("params")?;
        if let Some(other) = params.get("sessionId").and_then(Value::as_str)
            && other != session_id
        {
            return None;
        }
        if let Some(other) = params.get("turnId").and_then(Value::as_str)
            && other != turn_id
        {
            return None;
        }
        match method {
            "turn/text" => {
                let delta = params.get("delta").and_then(Value::as_str)?;
                let mut projection = lock_std(&self.projection);
                projection.push_text(delta);
                let tail = projection.tail(120);
                drop(projection);
                if !tail.is_empty() {
                    progress.emit(&redact(&format!("CodeGG · {tail}"), &self.redactions));
                }
                None
            }
            "turn/tool" => {
                let phase = params
                    .get("phase")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let name = bounded(
                    params
                        .get("toolName")
                        .and_then(Value::as_str)
                        .unwrap_or("tool"),
                    64,
                );
                let label = match phase {
                    "started" => format!("CodeGG · {name}"),
                    "finished" if params.get("success").and_then(Value::as_bool) == Some(false) => {
                        format!("CodeGG · {name} failed")
                    }
                    _ => return None,
                };
                progress.emit(&redact(&label, &self.redactions));
                None
            }
            "turn/usage" => {
                *usage = parse_usage(params);
                None
            }
            "turn/done" => {
                if let Some(value) = params.get("usage") {
                    // `turn/done` repeats `turn/usage`, but a provider may
                    // report a different subset. Absence of a counter is not
                    // zero, so the earlier value is kept.
                    *usage = if value.get("reported").and_then(Value::as_bool) == Some(false) {
                        None
                    } else {
                        merge_usage(*usage, parse_usage(value))
                    };
                }
                let stop_reason = bounded(
                    params
                        .get("stopReason")
                        .and_then(Value::as_str)
                        .unwrap_or("error"),
                    32,
                );
                Some(PumpEnd::Done { stop_reason })
            }
            "turn/error" => {
                let class = params.get("class").and_then(Value::as_str);
                let message = params
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                Some(PumpEnd::Failed(map_failure_class(class, message)))
            }
            _ => {
                tracing::debug!("coding host ignored notification {method}");
                None
            }
        }
    }
}

enum PumpEnd {
    Done { stop_reason: String },
    Failed(CodingError),
}

fn coding_error_from_rpc(error: &RpcError) -> CodingError {
    match error.class.as_deref() {
        Some(class) => map_failure_class(Some(class), &error.message),
        None => CodingError::Rpc {
            code: error.code,
            message: error.message.clone(),
        },
    }
}

fn valid_session_id(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && id.chars().count() <= 128 && !id.chars().any(char::is_control)
}

// ---------------------------------------------------------------------------
// Network mode
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodingNetwork {
    Allow,
    Proxy,
    Offline,
}

impl CodingNetwork {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "allow" => Some(Self::Allow),
            "proxy" => Some(Self::Proxy),
            "offline" => Some(Self::Offline),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Proxy => "proxy",
            Self::Offline => "offline",
        }
    }
}

/// Translate the owner's mode into the helper's network flag and the guest
/// proxy variables. Only `proxy` sets variables, and a proxy URL that embeds
/// credentials is refused because `--env` argv is visible to `ps`.
pub fn network_env(
    network: CodingNetwork,
    proxy_url: &str,
) -> Result<(NetworkMode, Vec<(String, String)>), CodingError> {
    match network {
        CodingNetwork::Allow => Ok((NetworkMode::Nat, Vec::new())),
        CodingNetwork::Offline => Ok((NetworkMode::None, Vec::new())),
        CodingNetwork::Proxy => {
            let proxy = validate_proxy_url(proxy_url)?;
            Ok((
                NetworkMode::Nat,
                vec![
                    ("HTTP_PROXY".to_owned(), proxy.clone()),
                    ("HTTPS_PROXY".to_owned(), proxy.clone()),
                    ("ALL_PROXY".to_owned(), proxy),
                    ("NO_PROXY".to_owned(), "localhost,127.0.0.1,::1".to_owned()),
                ],
            ))
        }
    }
}

/// `https` anywhere, `http` only for a loopback proxy. Credentials in the URL
/// are refused with the actionable remedy, never accepted and stripped.
pub fn validate_proxy_url(value: &str) -> Result<String, CodingError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(CodingError::ProxyMissing);
    }
    let parsed = url::Url::parse(value).map_err(|_| {
        CodingError::ProxyInvalid(
            "The coding proxy URL is not a valid URL. Use http:// or https://.".to_owned(),
        )
    })?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(CodingError::ProxyInvalid(
            "The coding proxy URL must not contain credentials. Configure a credential-free proxy."
                .to_owned(),
        ));
    }
    let Some(host) = parsed.host() else {
        return Err(CodingError::ProxyInvalid(
            "The coding proxy URL needs a host.".to_owned(),
        ));
    };
    let loopback = match host {
        url::Host::Domain(name) => name.eq_ignore_ascii_case("localhost"),
        url::Host::Ipv4(address) => address.is_loopback(),
        url::Host::Ipv6(address) => address.is_loopback(),
    };
    match parsed.scheme() {
        "https" => Ok(parsed.to_string()),
        "http" if loopback => Ok(parsed.to_string()),
        _ => Err(CodingError::ProxyInvalid(
            "A plain-HTTP coding proxy is only allowed on loopback. Use https:// for a remote proxy."
                .to_owned(),
        )),
    }
}

// ---------------------------------------------------------------------------
// Brief and labels
// ---------------------------------------------------------------------------

/// Build the guest brief. It is a task description, not a conversation dump:
/// the request, the owner's constraints, the last relevant instruction, the
/// attachment paths, environment facts and the artifact-manifest instruction.
/// Memory and secrets are never included unless the request quotes them.
pub fn build_brief(
    request: &str,
    constraints: Option<&str>,
    last_instruction: Option<&str>,
    attachments: &[String],
) -> String {
    let mut brief = String::new();
    brief.push_str("You are building software in an isolated Linux workspace.\n");
    brief.push_str("Work in /workspace and keep every deliverable below it.\n");
    brief.push_str(
        "Environment: Linux arm64, Node 22, Python 3, Git, curl, build-essential, ripgrep.\n",
    );
    let push = |label: &str, value: &str, brief: &mut String| {
        if value.trim().is_empty() {
            return;
        }
        let remaining = MAX_BRIEF_BYTES.saturating_sub(brief.len() + 32);
        if remaining == 0 {
            return;
        }
        brief.push_str(label);
        brief.push('\n');
        let mut end = value.len().min(remaining);
        while !value.is_char_boundary(end) {
            end -= 1;
        }
        brief.push_str(&value[..end]);
        if end < value.len() {
            brief.push('…');
        }
        brief.push('\n');
    };
    push("Request:", request, &mut brief);
    push("Constraints:", constraints.unwrap_or_default(), &mut brief);
    push(
        "Last instruction from the conversation:",
        last_instruction.unwrap_or_default(),
        &mut brief,
    );
    if !attachments.is_empty() {
        brief.push_str("Attachments (read them from these paths):\n");
        for path in attachments {
            let remaining = MAX_BRIEF_BYTES.saturating_sub(brief.len() + 2);
            if remaining == 0 {
                break;
            }
            let line = format!("- {path}");
            brief.push_str(&line.chars().take(remaining).collect::<String>());
            brief.push('\n');
        }
    }
    let manifest = format!(
        "When you finish, write {} with the deliverables so EggUI can offer them.\n\
         Use exactly this shape:\n\
         {{\"version\":1,\"deliverables\":[{{\"path\":\"relative/path\",\"title\":\"Short display title\",\"kind\":\"html\",\"entrypoint\":true}}]}}\n\
         - path is relative to /workspace, uses / separators, and must not contain .. or point through a symlink.\n\
         - kind is one of html, image, pdf, file, archive. An html, image or pdf file must match its kind.\n\
         - title is 1-120 display characters. At most one deliverable may set entrypoint true, and it must be html.\n\
         - Keep each file at 25 MiB or less; list at most 32 deliverables.\n\
         Finish with a short plain-text summary of what you built and where.",
        "/workspace/.eggui/artifacts.json"
    );
    if brief.len() + manifest.len() + 2 <= MAX_BRIEF_BYTES {
        brief.push_str(&manifest);
    }
    if brief.len() > MAX_BRIEF_BYTES {
        while !brief.is_char_boundary(MAX_BRIEF_BYTES) {
            brief.pop();
        }
        brief.truncate(MAX_BRIEF_BYTES);
    }
    brief
}

/// One line, no control characters, at most 240 characters. Tool arguments and
/// raw output never travel here.
pub fn sanitize_label(text: &str) -> String {
    let collapsed = text
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let collapsed = collapsed.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(MAX_ACTIVITY_LABEL_CHARS).collect()
}

/// Replace every occurrence of each secret with `[redacted]`. Short entries are
/// ignored so a missing key never blanks unrelated text.
pub fn redact(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_owned();
    for secret in secrets {
        let secret = secret.trim();
        if secret.len() < 8 {
            continue;
        }
        out = out.replace(secret, "[redacted]");
    }
    out
}

/// A bounded progress sender. It sends at most one row per interval and at
/// most 120 intermediate rows per call into a bounded channel; a label that
/// repeats the last one is coalesced, and a full queue drops the update and
/// counts it instead of growing memory. The final label bypasses the interval
/// and awaits a reserved slot, so run completion is never lost.
pub struct ProgressSink {
    sender: mpsc::Sender<CodingProgress>,
    last: StdMutex<Instant>,
    count: StdMutex<u32>,
    last_label: StdMutex<String>,
    dropped: AtomicU64,
    coalesced: AtomicU64,
    interval: Duration,
}

impl ProgressSink {
    pub fn new(sender: mpsc::Sender<CodingProgress>) -> Self {
        Self::with_interval(sender, ACTIVITY_INTERVAL)
    }

    fn with_interval(sender: mpsc::Sender<CodingProgress>, interval: Duration) -> Self {
        Self {
            sender,
            // The first row is always emitted.
            last: StdMutex::new(Instant::now() - interval),
            count: StdMutex::new(0),
            last_label: StdMutex::new(String::new()),
            dropped: AtomicU64::new(0),
            coalesced: AtomicU64::new(0),
            interval,
        }
    }

    /// A sink whose rows go nowhere, for tests.
    pub fn silent() -> Self {
        let (sender, _receiver) = mpsc::channel(1);
        Self::new(sender)
    }

    /// A test-only sink that never throttles, so notification order can be
    /// asserted exactly.
    #[cfg(test)]
    pub(crate) fn unthrottled(sender: mpsc::Sender<CodingProgress>) -> Self {
        Self::with_interval(sender, Duration::ZERO)
    }

    pub fn emit(&self, label: &str) {
        let label = sanitize_label(label);
        if label.is_empty() {
            return;
        }
        let mut count = lock_std(&self.count);
        if *count >= MAX_ACTIVITY_ROWS {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if *lock_std(&self.last_label) == label {
            self.coalesced.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let mut last = lock_std(&self.last);
        if last.elapsed() < self.interval {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        }
        match self.sender.try_send(CodingProgress {
            label: label.clone(),
        }) {
            Ok(()) => {
                *last = Instant::now();
                *lock_std(&self.last_label) = label;
                *count += 1;
            }
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {}
        }
    }

    /// Emits the turn's final progress label. It waits for the reserved slot
    /// in the bounded channel, so the final activity state is preserved even
    /// after a burst. A repeated label is not sent twice.
    pub async fn emit_final(&self, label: &str) {
        let label = sanitize_label(label);
        if label.is_empty() {
            return;
        }
        if *lock_std(&self.last_label) == label {
            return;
        }
        if self
            .sender
            .send(CodingProgress {
                label: label.clone(),
            })
            .await
            .is_ok()
        {
            *lock_std(&self.last_label) = label;
            *lock_std(&self.last) = Instant::now();
        }
    }

    #[cfg(test)]
    pub(crate) fn dropped_count(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn coalesced_count(&self) -> u64 {
        self.coalesced.load(Ordering::Relaxed)
    }
}

impl Drop for ProgressSink {
    fn drop(&mut self) {
        let dropped = self.dropped.load(Ordering::Relaxed);
        let coalesced = self.coalesced.load(Ordering::Relaxed);
        if dropped > 0 || coalesced > 0 {
            tracing::debug!(
                dropped,
                coalesced,
                "Coding progress updates were coalesced or dropped"
            );
        }
    }
}

pub fn truncate_for_log(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_control() || *character == '\n')
        .take(600)
        .collect()
}

fn bounded(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|character| !character.is_control())
        .take(limit)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn lock_std<T>(mutex: &StdMutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().recover("coding host state")
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or_default()
}

async fn wait_for_cancel(cancel: &watch::Receiver<bool>) -> bool {
    if *cancel.borrow() {
        return true;
    }
    let mut receiver = cancel.clone();
    match receiver.changed().await {
        Ok(()) => *receiver.borrow(),
        Err(_) => true,
    }
}

// ---------------------------------------------------------------------------
// Model and agent settings
// ---------------------------------------------------------------------------

/// `coding_model` is empty (use the conversation model) or
/// `<connection_id>::<model_id>`. A double colon keeps model ids containing `/`
/// unambiguous.
pub fn resolve_coding_model(
    setting: &str,
    run_connection_id: &str,
    run_model_id: &str,
) -> Result<(String, String), CodingError> {
    let setting = setting.trim();
    if setting.is_empty() {
        if run_connection_id.trim().is_empty() || run_model_id.trim().is_empty() {
            return Err(CodingError::ModelUnavailable);
        }
        return Ok((run_connection_id.to_owned(), run_model_id.to_owned()));
    }
    let Some((connection_id, model_id)) = setting.split_once(super::CODING_MODEL_SEPARATOR) else {
        return Err(CodingError::ModelUnavailable);
    };
    let (connection_id, model_id) = (connection_id.trim(), model_id.trim());
    if connection_id.is_empty()
        || model_id.is_empty()
        || model_id.contains(super::CODING_MODEL_SEPARATOR)
        || setting.chars().count() > 400
        || setting.chars().any(char::is_control)
    {
        return Err(CodingError::ModelUnavailable);
    }
    Ok((connection_id.to_owned(), model_id.to_owned()))
}

/// Validate the configured agent. Empty falls back to `build`; a name with
/// whitespace or control characters is refused rather than passed through.
pub fn resolve_coding_agent(setting: &str) -> Result<String, CodingError> {
    let agent = setting.trim();
    if agent.is_empty() {
        return Ok(super::DEFAULT_CODING_AGENT.to_owned());
    }
    if agent.chars().count() > 64
        || !agent
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err(CodingError::AgentUnavailable);
    }
    Ok(agent.to_owned())
}

/// The last user instruction that is short enough to be useful in the brief.
pub fn last_relevant_instruction(messages: &[eggui_core::MessageRecord]) -> Option<String> {
    messages
        .iter()
        .rev()
        .filter(|message| message.role == "user")
        .find_map(|message| {
            let text = message_text(&message.content_json);
            let text = text.trim();
            (!text.is_empty() && text.chars().count() <= 600).then(|| text.to_owned())
        })
}

fn message_text(content_json: &str) -> String {
    let Ok(value) = serde_json::from_str::<Value>(content_json) else {
        return String::new();
    };
    let mut text = String::new();
    if let Some(parts) = value.as_array() {
        for part in parts {
            if part.get("type").and_then(Value::as_str) == Some("text")
                && let Some(part_text) = part.get("text").and_then(Value::as_str)
            {
                text.push_str(part_text);
                text.push(' ');
            }
        }
    }
    text
}

/// The guest path of one staged input.
pub fn guest_input_path(name: &str) -> String {
    format!("/workspace/{CODEGG_INPUT_DIR}/{name}")
}

/// A description for the run's coding note, used by the scheduled notification.
pub fn coding_note(title: &str, summary: &str) -> String {
    let title = sanitize_label(title);
    let summary: String = summary.trim().chars().take(200).collect();
    if summary.is_empty() {
        format!("Coding: {title}")
    } else {
        format!("Coding: {title} — {summary}")
    }
}

/// Deadline for a run's first coding call.
pub fn coding_deadline(started_at_ms: i64) -> i64 {
    started_at_ms.saturating_add(CODING_DEADLINE_MS)
}

// ---------------------------------------------------------------------------
// The delegate
// ---------------------------------------------------------------------------

/// Owns the live host sessions, the per-workspace turn mutex and the pinned
/// image. Cheap to clone (shared state).
#[derive(Clone)]
pub struct CodingDelegate {
    inner: Arc<DelegateInner>,
}

struct DelegateInner {
    supervisor: WorkspaceSupervisor,
    image: CodingImagePin,
    command: Vec<String>,
    sessions: Mutex<HashMap<String, Arc<HostSession<ChildStdin>>>>,
    turns: StdMutex<HashMap<String, Arc<Mutex<()>>>>,
    /// Set once `initialize` proves the pinned helper speaks another contract.
    /// Coding is then never advertised or attempted again in this process.
    protocol_disabled: AtomicBool,
}

impl CodingDelegate {
    pub fn new(supervisor: WorkspaceSupervisor) -> Self {
        Self {
            inner: Arc::new(DelegateInner {
                supervisor,
                image: CODING_IMAGE,
                command: CODEGG_GUEST_COMMAND
                    .iter()
                    .map(|part| (*part).to_owned())
                    .collect(),
                sessions: Mutex::new(HashMap::new()),
                turns: StdMutex::new(HashMap::new()),
                protocol_disabled: AtomicBool::new(false),
            }),
        }
    }

    /// Test seam: a pinned image and a guest command the fixture can execute.
    /// Production construction never calls this.
    pub fn with_fixture(self, image: CodingImagePin, command: Vec<String>) -> Self {
        Self {
            inner: Arc::new(DelegateInner {
                supervisor: self.inner.supervisor.clone(),
                image,
                command,
                sessions: Mutex::new(HashMap::new()),
                turns: StdMutex::new(HashMap::new()),
                protocol_disabled: AtomicBool::new(false),
            }),
        }
    }

    pub fn image(&self) -> CodingImagePin {
        self.inner.image
    }

    /// True when a pinned coding image exists and the runtime's image store
    /// already holds that exact digest. A pin alone would advertise a tool
    /// whose first call fails on a pull the store cannot satisfy.
    pub fn image_ready(&self) -> bool {
        self.inner.image.is_pinned()
            && self
                .inner
                .supervisor
                .runtime()
                .image_present(self.inner.image.reference, self.inner.image.digest)
    }

    /// False after the pinned helper reported a contract this build cannot
    /// speak. A mismatch disables coding; there is no fallback transport.
    pub fn protocol_available(&self) -> bool {
        !self.inner.protocol_disabled.load(Ordering::SeqCst)
    }

    /// The advertisement gate: a ready image and a usable host protocol.
    pub fn available(&self) -> bool {
        self.protocol_available() && self.image_ready()
    }

    pub fn supervisor(&self) -> &WorkspaceSupervisor {
        &self.inner.supervisor
    }

    /// True when no coding turn currently holds the workspace. The tool checks
    /// it before staging inputs so a busy workspace is refused cheaply; the
    /// authoritative check is still the turn mutex inside [`Self::run_turn`].
    #[cfg(test)]
    pub(crate) fn turn_lock_for_test(&self, workspace_id: &str) -> Arc<Mutex<()>> {
        self.turn_lock(workspace_id)
    }

    pub fn turn_available(&self, workspace_id: &str) -> bool {
        let lock = self.turn_lock(workspace_id);
        lock.try_lock().is_ok()
    }

    fn turn_lock(&self, id: &str) -> Arc<Mutex<()>> {
        let mut turns = lock_std(&self.inner.turns);
        Arc::clone(
            turns
                .entry(id.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    /// Drop a dead session and its helper. The workspace, its files and its
    /// stored session id remain; the next call starts fresh.
    pub async fn discard_session(&self, workspace_id: &str) {
        let tail = self
            .inner
            .supervisor
            .helper_stderr_tail(workspace_id, 32)
            .await;
        let session = self.inner.sessions.lock().await.remove(workspace_id);
        if let Some(session) = session {
            session.note_stderr(&tail.join("\n"));
            let stderr = session.stderr_text();
            if !stderr.trim().is_empty() {
                tracing::debug!(tail = %truncate_for_log(&stderr), "coding host session ended");
            }
            session.shutdown().await;
        }
        let _ = self.inner.supervisor.stop_coding(workspace_id).await;
    }

    /// Stop every helper and host process. Called on server shutdown: each
    /// session closes where possible, then the supervisor stops the helper.
    pub async fn shutdown(&self) {
        let sessions: Vec<(String, Arc<HostSession<ChildStdin>>)> = {
            let mut map = self.inner.sessions.lock().await;
            map.drain().collect()
        };
        for (workspace_id, session) in sessions {
            session.shutdown().await;
            let _ = self.inner.supervisor.stop_coding(&workspace_id).await;
        }
        self.inner.supervisor.shutdown().await;
    }

    async fn session_for(
        &self,
        request: &CodingTurnRequest,
        progress: &ProgressSink,
    ) -> Result<Arc<HostSession<ChildStdin>>, CodingError> {
        let workspace_id = request.workspace_id.as_str();
        {
            let sessions = self.inner.sessions.lock().await;
            if let Some(existing) = sessions.get(workspace_id)
                && existing.is_live()
                && existing.matches_open(&request.model, &request.agent)
            {
                return Ok(Arc::clone(existing));
            }
        }
        // A stale session must not keep a helper alive.
        if let Some(stale) = self.inner.sessions.lock().await.remove(workspace_id) {
            stale.shutdown().await;
            let _ = self.inner.supervisor.stop_coding(workspace_id).await;
        }

        let (network, mut env) = network_env(request.network, &request.proxy_url)?;
        env.push(("HOME".to_owned(), CODEGG_GUEST_HOME.to_owned()));
        let launch = CodingLaunch {
            image: self.inner.image.spawn_reference(),
            image_digest: {
                let digest = self.inner.image.digest.trim();
                (!digest.is_empty()).then(|| digest.to_owned())
            },
            command: self.inner.command.clone(),
            env,
            network,
        };
        progress.emit("CodeGG · starting the workspace VM");
        let pipes = self
            .inner
            .supervisor
            .start_coding(workspace_id, &launch)
            .await
            .map_err(CodingError::from)?;
        let redactions = vec![request.provider.credential().expose().to_owned()];
        let session = HostSession::new(pipes.stdout, pipes.stdin, redactions);

        let spec = SessionSpec {
            model: request.model.clone(),
            agent: request.agent.clone(),
            session_id: request.stored_session_id.clone(),
        };
        let opened = async {
            session.initialize().await?;
            session.open(&spec, &request.provider).await
        }
        .await;
        if let Err(error) = opened {
            session.shutdown().await;
            match error {
                CodingError::ProtocolMismatch => {
                    self.inner.protocol_disabled.store(true, Ordering::SeqCst);
                }
                CodingError::Timeout | CodingError::RuntimeCrashed => {
                    let _ = self
                        .inner
                        .supervisor
                        .record_helper_crash(
                            workspace_id,
                            "CodeGG did not answer the host handshake.",
                        )
                        .await;
                }
                _ => {}
            }
            let _ = self.inner.supervisor.stop_coding(workspace_id).await;
            return Err(error);
        }
        self.inner
            .sessions
            .lock()
            .await
            .insert(workspace_id.to_owned(), Arc::clone(&session));
        Ok(session)
    }

    /// Run one turn. The turn mutex is held for the whole call so a second call
    /// returns `coding_busy` instead of queueing.
    pub async fn run_turn(
        &self,
        request: CodingTurnRequest,
        cancel: &watch::Receiver<bool>,
        progress: ProgressSink,
    ) -> CodingTurnOutcome {
        let started = Instant::now();
        let workspace_id = request.workspace_id.clone();
        let lock = self.turn_lock(&workspace_id);
        let Ok(guard) = lock.try_lock_owned() else {
            return CodingTurnOutcome::failure(
                &CodingError::Busy,
                started.elapsed().as_millis() as i64,
                None,
                true,
            );
        };
        if !self.protocol_available() {
            return CodingTurnOutcome::failure(
                &CodingError::ProtocolMismatch,
                started.elapsed().as_millis() as i64,
                None,
                true,
            );
        }
        let budget = coding_call_budget_seconds(
            request.turn_timeout_seconds,
            CODING_MAX_WALL_MS,
            request
                .deadline_ms
                .map(|deadline| deadline.saturating_sub(now_ms())),
        );
        let Some(budget_seconds) = budget else {
            drop(guard);
            return CodingTurnOutcome::failure(
                &CodingError::DeadlineReached,
                started.elapsed().as_millis() as i64,
                None,
                true,
            );
        };
        // Keep the workspace active for the whole turn: a 30-minute prompt must
        // not be reclaimed by idle stop, TTL pruning or LRU eviction.
        let _activity = self.inner.supervisor.hold_active(&workspace_id).await;
        let mut outcome = self
            .run_prompt(&request, budget_seconds, cancel, &progress)
            .await;
        outcome.elapsed_ms = started.elapsed().as_millis() as i64;
        if !outcome.session_reusable {
            // A cancelled, timed-out or crashed turn leaves no usable session.
            self.discard_session(&workspace_id).await;
        }
        drop(guard);
        outcome
    }

    async fn run_prompt(
        &self,
        request: &CodingTurnRequest,
        budget_seconds: u64,
        cancel: &watch::Receiver<bool>,
        progress: &ProgressSink,
    ) -> CodingTurnOutcome {
        let started = Instant::now();
        let fail = |error: CodingError, session_id: Option<String>, reusable: bool| {
            CodingTurnOutcome::failure(
                &error,
                started.elapsed().as_millis() as i64,
                session_id,
                reusable,
            )
        };
        let session = match self.session_for(request, progress).await {
            Ok(session) => session,
            Err(error) => return fail(error, None, true),
        };
        let Some(session_id) = session.session_id() else {
            return fail(CodingError::ProtocolMismatch, None, true);
        };
        let report = match session
            .turn(
                &session_id,
                &request.brief,
                budget_seconds,
                cancel,
                progress,
            )
            .await
        {
            Ok(report) => report,
            Err(error) => {
                let reusable = session.is_live()
                    && !matches!(
                        error,
                        CodingError::RuntimeCrashed | CodingError::ProtocolMismatch
                    );
                if matches!(error, CodingError::ProtocolMismatch) {
                    self.inner.protocol_disabled.store(true, Ordering::SeqCst);
                }
                match error {
                    // A helper or CodeGG exit ends the VM. Record it so the
                    // workspace is honest before the next call starts a new one.
                    CodingError::RuntimeCrashed => {
                        self.inner
                            .supervisor
                            .record_helper_crash(
                                &request.workspace_id,
                                "The coding VM exited during the turn.",
                            )
                            .await;
                    }
                    CodingError::ProtocolMismatch => {
                        self.inner
                            .supervisor
                            .record_helper_crash(
                                &request.workspace_id,
                                "CodeGG answered with an incompatible host protocol.",
                            )
                            .await;
                    }
                    _ => {}
                }
                return fail(error, Some(session_id), reusable);
            }
        };

        let mut warnings = Vec::new();
        if report.truncated {
            warnings.push("output truncated".to_owned());
        }
        match report.stop_reason.as_str() {
            "max_tokens" => warnings
                .push("the model hit its output limit; the result may be incomplete".to_owned()),
            "max_turns" => {
                warnings.push("CodeGG hit its turn limit; the result may be incomplete".to_owned())
            }
            _ => {}
        }
        let root = supervisor_root(&self.inner.supervisor, &request.workspace_id);
        let changed = workspace::changed_paths(&root, MAX_RESULT_PATHS).await;
        if !changed.available {
            warnings.push(
                "changed files unavailable (the workspace is not a git repository)".to_owned(),
            );
        }
        let artifacts = match workspace::read_artifact_manifest(&root, MAX_RESULT_ARTIFACTS) {
            Some(artifacts) => artifacts,
            None => {
                warnings.push("no readable .eggui/artifacts.json manifest".to_owned());
                Vec::new()
            }
        };
        CodingTurnOutcome {
            status: CodingTurnStatus::Completed,
            summary: report.summary,
            changed_files: changed.paths,
            changed_truncated: changed.truncated,
            artifacts,
            warnings,
            elapsed_ms: started.elapsed().as_millis() as i64,
            model: request.model.clone(),
            agent: request.agent.clone(),
            error_code: None,
            error_message: None,
            session_id: session.session_id(),
            session_reusable: session.is_live(),
            stop_reason: Some(report.stop_reason),
            usage: report.usage,
        }
    }
}

fn supervisor_root(supervisor: &WorkspaceSupervisor, workspace_id: &str) -> std::path::PathBuf {
    WorkspaceLayout::new(supervisor.workspaces_dir(), workspace_id).root()
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
