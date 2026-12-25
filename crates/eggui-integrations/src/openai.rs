use std::{borrow::Cow, collections::BTreeMap, env, time::Duration};

use eggfetch_core::{Client, Timeout};
use eggui_core::{
    GENERATION_EVENT_VERSION, GenerationEvent, GenerationEventKind, ToolCallReady, provider_failure,
};
use futures_util::StreamExt;
use serde::{Deserialize, Deserializer, Serialize, de::IgnoredAny};
use tokio::sync::mpsc;

use crate::{
    catalog::ProviderConnection,
    sse::{SseDecoder, SseError},
};

const MAX_CHAT_REQUEST_BYTES: usize = 1024 * 1024;
/// The hard ceiling on the serialized `tools` array alone.
///
/// Derived from the request ceiling rather than invented: a request must still
/// fit `MAX_CHAT_REQUEST_BYTES` for its model, messages and options, so the
/// tool surface may not consume the whole budget. Half the request leaves room
/// for the conversation the tools are meant to serve.
pub const MAX_TOOL_SURFACE_BYTES: usize = MAX_CHAT_REQUEST_BYTES / 2;
const EVENT_CHANNEL_CAPACITY: usize = 32;
const MAX_STREAM_TOOL_CALLS: usize = 8;
const MAX_TOOL_ARGUMENTS_BYTES: usize = 4096;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelDescriptor {
    pub id: String,
    pub owned_by: Option<String>,
    /// Provider-reported `architecture.input_modalities`, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_modalities: Option<Vec<String>>,
    /// Provider-reported `capabilities` strings, when the endpoint returns an
    /// array. Kept server-side; the app reads the resolved capability fields.
    #[serde(default, skip_serializing)]
    pub capabilities: Option<Vec<String>>,
    /// Provider-published thinking controls, when the endpoint returns the
    /// object-shaped `capabilities.reasoning` metadata. Only an effort scale is
    /// represented; toggle and token-budget controls are not exposed yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingCapability>,
}

/// One model's provider-published thinking levels.
///
/// `levels` is ordered low to high and contains only names the provider
/// advertised. `default` is present only when the provider declared one and it
/// is also in `levels`. `source` is `provider` for parsed catalog data; an
/// owner override, when one is added, would carry a different value.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThinkingCapability {
    pub levels: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    pub source: String,
}

/// The only level names that may cross the API boundary or the wire.
const CANONICAL_THINKING_LEVELS: [&str; 7] =
    ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

pub fn is_canonical_thinking_level(level: &str) -> bool {
    CANONICAL_THINKING_LEVELS.contains(&level)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolDefinition {
    #[serde(rename = "type")]
    pub tool_type: String,
    pub function: ToolFunctionDefinition,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolFunctionDefinition {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCallMessage {
    pub id: String,
    #[serde(rename = "type")]
    pub call_type: String,
    pub function: ToolCallFunctionMessage,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCallFunctionMessage {
    pub name: String,
    pub arguments: String,
}

fn skip_json_null(value: &serde_json::Value) -> bool {
    value.is_null()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    pub role: String,
    #[serde(default, skip_serializing_if = "skip_json_null")]
    pub content: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCallMessage>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub temperature: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ToolDefinition>>,
    /// `"none"` forces a final answer; omitted means `auto` when tools exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<String>,
    /// When set, the provider starts its event sequence at this number (multi-round runs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_sequence: Option<u64>,
    /// An advertised thinking level sent as `reasoning_effort`.
    /// Omitted entirely when the caller did not choose one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    /// Retry a transient provider failure instead of ending the run.
    ///
    /// A bot wake sets this: nobody is watching it, so a provider that is
    /// briefly busy must not end the bot's turn. An ordinary chat does not set
    /// it: the owner is watching, sees the failure, and retries the response
    /// by hand.
    #[serde(default)]
    pub retry_transient_failures: bool,
}

impl ChatRequest {
    pub fn new(model: String, messages: Vec<ChatMessage>, temperature: Option<f32>) -> Self {
        Self {
            model,
            messages,
            temperature,
            tools: None,
            tool_choice: None,
            next_sequence: None,
            reasoning_effort: None,
            retry_transient_failures: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// The connection profile itself is unusable: a bad endpoint, a failed
    /// `validate()`, or an unresolved URL. This is the only variant that may be
    /// reported as a connection problem.
    InvalidProfile,
    /// The request names no usable model.
    InvalidModel,
    /// The messages array is not a valid provider request.
    InvalidMessages,
    /// One tool definition is malformed. `name` is the offending
    /// definition, empty when the name itself is the problem.
    InvalidToolDefinition {
        name: String,
    },
    /// The serialized `tools` array is over the hard ceiling.
    ToolSurfaceTooLarge {
        bytes: usize,
        ceiling: usize,
        /// The three largest definitions, largest first, for the message.
        largest: Vec<(String, usize)>,
    },
    /// The whole request body is over `MAX_CHAT_REQUEST_BYTES`.
    RequestTooLarge {
        bytes: usize,
        ceiling: usize,
    },
    /// A request option is out of range or absent. The detail is a
    /// fixed, human-readable reason, so no provider value reaches the message.
    InvalidRequestOptions {
        detail: &'static str,
    },
    MissingSecret,
    Unauthorized,
    Forbidden,
    RateLimited,
    Upstream {
        status: u16,
    },
    Timeout,
    Transport,
    ResponseTooLarge,
    MalformedResponse,
}

impl ProviderError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidProfile => provider_failure::INVALID_CONNECTION,
            Self::InvalidModel => "invalid_model",
            Self::InvalidMessages => "invalid_messages",
            Self::InvalidToolDefinition { .. } => "invalid_tool_definition",
            Self::ToolSurfaceTooLarge { .. } => "tool_surface_too_large",
            Self::RequestTooLarge { .. } => "request_too_large",
            Self::InvalidRequestOptions { .. } => "invalid_request_options",
            Self::MissingSecret => provider_failure::MISSING_SECRET,
            Self::Unauthorized => provider_failure::UNAUTHORIZED,
            Self::Forbidden => provider_failure::FORBIDDEN,
            Self::RateLimited => provider_failure::RATE_LIMITED,
            Self::Upstream { status } if *status >= 500 => provider_failure::UPSTREAM_5XX,
            Self::Upstream { .. } => provider_failure::ERROR,
            Self::Timeout => provider_failure::TIMEOUT,
            Self::Transport => provider_failure::UNREACHABLE,
            Self::ResponseTooLarge => provider_failure::RESPONSE_TOO_LARGE,
            Self::MalformedResponse => provider_failure::MALFORMED_RESPONSE,
        }
    }

    /// True when retrying the provider request could succeed. Transport,
    /// timeout, rate limiting and HTTP 5xx upstream failures are transient;
    /// configuration, auth, malformed and oversized failures are permanent.
    pub fn retryable(&self) -> bool {
        match self {
            Self::Transport | Self::Timeout | Self::RateLimited => true,
            Self::Upstream { status } => *status >= 500,
            _ => false,
        }
    }

    pub fn user_message(&self) -> String {
        match self {
            Self::InvalidProfile => "Check the connection URL and settings.".into(),
            Self::InvalidModel => {
                "Choose a model for this connection before starting a run.".into()
            }
            Self::InvalidMessages => {
                "The conversation could not be expressed as a valid provider request.".into()
            }
            Self::InvalidToolDefinition { name } => {
                let shown: String = name.chars().take(64).collect();
                if shown.trim().is_empty() {
                    "A tool definition in this request is not valid.".into()
                } else {
                    format!("The tool definition `{shown}` is not valid for this provider.")
                }
            }
            Self::ToolSurfaceTooLarge {
                bytes,
                ceiling,
                largest,
            } => {
                let names = largest
                    .iter()
                    .map(|(name, size)| format!("{name} ({size} bytes)"))
                    .collect::<Vec<_>>()
                    .join(", ");
                if names.is_empty() {
                    format!(
                        "This run offers {bytes} bytes of tool definitions and the provider accepts at most {ceiling}."
                    )
                } else {
                    format!(
                        "This run offers {bytes} bytes of tool definitions and the provider accepts at most {ceiling}. The largest definitions are {names}."
                    )
                }
            }
            Self::RequestTooLarge { bytes, ceiling } => {
                format!("The request is {bytes} bytes and the limit is {ceiling}.")
            }
            Self::InvalidRequestOptions { detail } => (*detail).into(),
            Self::MissingSecret => {
                "Save an API key for this connection or set its configured environment variable."
                    .into()
            }
            Self::Unauthorized => "The provider rejected the API key (401).".into(),
            Self::Forbidden => {
                "The provider denied access (403). Check the key permissions.".into()
            }
            Self::RateLimited => {
                "The provider is rate limiting requests (429). Try again later.".into()
            }
            Self::Upstream { status } => format!("The provider returned HTTP {status}."),
            Self::Timeout => "The provider request timed out.".into(),
            Self::Transport => "EggUI could not connect to the provider.".into(),
            Self::ResponseTooLarge => {
                "The provider response exceeded EggUI's configured size limit.".into()
            }
            Self::MalformedResponse => {
                "The provider returned an unsupported or malformed response.".into()
            }
        }
    }
}

#[derive(Clone)]
pub struct OpenAiCompatible {
    client: Client,
}

impl Default for OpenAiCompatible {
    fn default() -> Self {
        // Local Ops 004: eggfetch-core's native client never reads ambient
        // proxy environment variables, so provider egress is direct by default.
        // An explicit proxy feature needs its own owner settings and plan.
        Self {
            client: bounded_client(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct ModelList {
    data: Vec<ModelRecord>,
}

#[derive(Debug, Deserialize)]
struct ModelRecord {
    id: String,
    #[serde(default)]
    owned_by: Option<String>,
    #[serde(default)]
    architecture: Option<ModelArchitecture>,
    #[serde(default)]
    capabilities: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct ModelArchitecture {
    #[serde(default)]
    input_modalities: Option<Vec<String>>,
}

fn bounded_string_list(value: Option<Vec<String>>) -> Option<Vec<String>> {
    let values = value?;
    let values = values
        .into_iter()
        .filter(|value| !value.trim().is_empty() && value.len() <= 64)
        .take(64)
        .collect::<Vec<_>>();
    (!values.is_empty()).then_some(values)
}

fn capabilities_list(value: Option<serde_json::Value>) -> Option<Vec<String>> {
    let array = value?.as_array()?.clone();
    let values = array
        .into_iter()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .filter(|value| !value.trim().is_empty() && value.len() <= 64)
        .take(64)
        .collect::<Vec<_>>();
    (!values.is_empty()).then_some(values)
}

/// Read the object-shaped `capabilities.reasoning` metadata.
///
/// Only the effort scale is represented. `supported: false`, a non-object
/// `reasoning` value, or an effort list with no canonical name yields `None`,
/// which the UI renders as "no control" rather than guessing.
fn thinking_capability(value: &serde_json::Value) -> Option<ThinkingCapability> {
    let reasoning = value.as_object()?.get("reasoning")?.as_object()?;
    if reasoning
        .get("supported")
        .and_then(serde_json::Value::as_bool)
        == Some(false)
    {
        return None;
    }
    let levels = bounded_thinking_levels(reasoning.get("effort"));
    let levels = levels?;
    let default = reasoning
        .get("default")
        .and_then(serde_json::Value::as_object)
        .filter(|default| default.get("type").and_then(serde_json::Value::as_str) == Some("effort"))
        .and_then(|default| default.get("value").and_then(serde_json::Value::as_str))
        .map(str::to_owned)
        .filter(|value| levels.contains(value));
    Some(ThinkingCapability {
        levels,
        default,
        source: "provider".into(),
    })
}

/// Keep only canonical level names, deduplicated and ordered low to high.
fn bounded_thinking_levels(value: Option<&serde_json::Value>) -> Option<Vec<String>> {
    let array = value?.as_array()?;
    let mut ranked = Vec::new();
    for item in array.iter().take(64) {
        let Some(name) = item.as_str() else {
            continue;
        };
        let Some(rank) = CANONICAL_THINKING_LEVELS
            .iter()
            .position(|level| *level == name)
        else {
            continue;
        };
        if !ranked.contains(&rank) {
            ranked.push(rank);
        }
    }
    ranked.sort_unstable();
    ranked.truncate(16);
    let levels = ranked
        .into_iter()
        .map(|rank| CANONICAL_THINKING_LEVELS[rank].to_owned())
        .collect::<Vec<_>>();
    (!levels.is_empty()).then_some(levels)
}

#[derive(Debug, Serialize)]
struct WireChatRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
    stream_options: StreamOptions,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<&'a [ToolDefinition]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'a str>,
}

#[derive(Debug, Serialize)]
struct StreamOptions {
    include_usage: bool,
}

impl OpenAiCompatible {
    pub async fn list_models(
        &self,
        connection: &ProviderConnection,
    ) -> Result<Vec<ModelDescriptor>, ProviderError> {
        connection
            .validate()
            .map_err(|_| ProviderError::InvalidProfile)?;
        let endpoint = connection
            .models_endpoint()
            .map_err(|_| ProviderError::InvalidProfile)?;
        let mut request = self
            .client
            .get(endpoint.as_str())
            .map_err(|_| ProviderError::InvalidProfile)?
            .timeout(Timeout::from_secs(connection.timeout_seconds));
        if let Some(secret) = secret(connection)? {
            request = request.header("Authorization", &format!("Bearer {secret}"));
        }
        let mut response = request.send().await.map_err(classify_transport)?;
        check_status(response.status().as_u16())?;
        let body = read_bounded(&mut response, connection.max_response_bytes).await?;
        let models: ModelList =
            serde_json::from_slice(&body).map_err(|_| ProviderError::MalformedResponse)?;
        if models.data.len() > 10_000 {
            return Err(ProviderError::ResponseTooLarge);
        }
        models
            .data
            .into_iter()
            .map(|model| {
                if model.id.trim().is_empty() || model.id.len() > 512 {
                    return Err(ProviderError::MalformedResponse);
                }
                let capabilities = model.capabilities;
                let thinking = capabilities.as_ref().and_then(thinking_capability);
                Ok(ModelDescriptor {
                    id: model.id,
                    owned_by: model.owned_by.filter(|value| value.len() <= 256),
                    input_modalities: bounded_string_list(
                        model
                            .architecture
                            .and_then(|architecture| architecture.input_modalities),
                    ),
                    capabilities: capabilities_list(capabilities),
                    thinking,
                })
            })
            .collect()
    }

    /// Starts one upstream attempt. Dropping the receiver cancels the request
    /// or drops the active Eggfetch body stream; no automatic retry occurs.
    pub fn stream_chat(
        &self,
        connection: ProviderConnection,
        request: ChatRequest,
        run_id: String,
        conversation_id: String,
    ) -> Result<mpsc::Receiver<GenerationEvent>, ProviderError> {
        connection
            .validate()
            .map_err(|_| ProviderError::InvalidProfile)?;
        validate_chat_request(&request)?;
        let (sender, receiver) = mpsc::channel(EVENT_CHANNEL_CAPACITY);
        let client = self.client.clone();
        tokio::spawn(async move {
            stream_chat_task(client, connection, request, run_id, conversation_id, sender).await;
        });
        Ok(receiver)
    }
}

impl crate::ModelBackend for OpenAiCompatible {
    fn list_models<'a>(
        &'a self,
        connection: &'a ProviderConnection,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<Vec<ModelDescriptor>, ProviderError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(OpenAiCompatible::list_models(self, connection))
    }

    fn stream_chat(
        &self,
        connection: ProviderConnection,
        request: ChatRequest,
        run_id: String,
        conversation_id: String,
    ) -> Result<mpsc::Receiver<GenerationEvent>, ProviderError> {
        OpenAiCompatible::stream_chat(self, connection, request, run_id, conversation_id)
    }
}

async fn stream_chat_task(
    client: Client,
    connection: ProviderConnection,
    request: ChatRequest,
    run_id: String,
    conversation_id: String,
    sender: mpsc::Sender<GenerationEvent>,
) {
    let endpoint = match connection.endpoint("chat/completions") {
        Ok(url) => url,
        Err(_) => {
            send_terminal(&sender, &run_id, 1, failed(ProviderError::InvalidProfile)).await;
            return;
        }
    };
    let secret_value = match secret(&connection) {
        Ok(value) => value,
        Err(error) => {
            send_terminal(&sender, &run_id, 1, failed(error)).await;
            return;
        }
    };
    let tools = request.tools.as_deref();
    let tool_choice =
        request
            .tool_choice
            .as_deref()
            .or(if tools.is_some() { Some("auto") } else { None });
    let payload = WireChatRequest {
        model: &request.model,
        messages: &request.messages,
        stream: true,
        stream_options: StreamOptions {
            include_usage: true,
        },
        temperature: request.temperature,
        tools,
        tool_choice,
        reasoning_effort: request.reasoning_effort.as_deref(),
    };
    let session = if connection.send_opencode_session {
        session_header_value(&conversation_id)
    } else {
        None
    };
    // A provider that is briefly unreachable must not end a bot's turn. The
    // retry happens before the first byte of the stream is read, so it never
    // duplicates output the model already sent. An ordinary chat does not
    // retry: its owner sees the failure and retries the response by hand.
    let mut attempt: u32 = 1;
    let mut delay = PROVIDER_RETRY_BASE_DELAY;
    let mut response = loop {
        let result = tokio::select! {
            _ = sender.closed() => return,
            result = provider_request(
                &client,
                endpoint.as_str(),
                &payload,
                secret_value.as_deref(),
                session,
                connection.timeout_seconds,
            ) => result,
        };
        match result {
            Ok(response) => break response,
            Err(error) => {
                if !request.retry_transient_failures
                    || attempt >= PROVIDER_RETRY_ATTEMPTS
                    || !error.retryable()
                {
                    send_terminal(&sender, &run_id, 1, failed(error)).await;
                    return;
                }
                // The wait grows, so a struggling provider is not hammered.
                tokio::select! {
                    _ = sender.closed() => return,
                    _ = tokio::time::sleep(delay) => {}
                }
                delay = (delay * 2).min(PROVIDER_RETRY_MAX_DELAY);
                attempt += 1;
            }
        }
    };
    if !response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().contains("text/event-stream"))
    {
        send_terminal(
            &sender,
            &run_id,
            1,
            failed(ProviderError::MalformedResponse),
        )
        .await;
        return;
    }
    let mut stream = match response.bytes_stream() {
        Ok(stream) => stream,
        Err(_) => {
            send_terminal(
                &sender,
                &run_id,
                1,
                failed(ProviderError::MalformedResponse),
            )
            .await;
            return;
        }
    };
    let mut decoder = SseDecoder::default();
    let mut sequence = request.next_sequence.unwrap_or(1).max(1);
    let mut finish_reason = None;
    let mut pending_tools: BTreeMap<u32, PendingToolFragment> = BTreeMap::new();
    // Exactly one `Usage` event is sent for this streamed provider call. A
    // provider that never reports usage still gets one event with both
    // counters absent, so the call is recorded (and chargeable to a bot as an
    // unmetered call) instead of vanishing from the durable run log.
    let mut usage_sent = false;
    loop {
        let chunk =
            tokio::select! { _ = sender.closed() => return, result = stream.next() => result };
        let Some(chunk) = chunk else { break };
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(error) => {
                send_terminal(
                    &sender,
                    &run_id,
                    sequence,
                    failed(classify_transport(error)),
                )
                .await;
                return;
            }
        };
        let frames = match decoder.push(&chunk) {
            Ok(frames) => frames,
            Err(SseError::EventTooLarge | SseError::InvalidUtf8) => {
                send_terminal(
                    &sender,
                    &run_id,
                    sequence,
                    failed(ProviderError::MalformedResponse),
                )
                .await;
                return;
            }
        };
        for frame in frames {
            if is_done_frame(&frame.data) {
                if !send_usage_once(&sender, &run_id, &mut sequence, &mut usage_sent).await {
                    return;
                }
                if finish_reason.as_deref() == Some("tool_calls") {
                    match finalize_tool_calls(&pending_tools) {
                        Ok(calls) if !calls.is_empty() => {
                            if !send_event(
                                &sender,
                                &run_id,
                                &mut sequence,
                                GenerationEventKind::ToolCallsReady { calls },
                            )
                            .await
                            {
                                return;
                            }
                        }
                        _ => {
                            send_terminal(
                                &sender,
                                &run_id,
                                sequence,
                                failed(ProviderError::MalformedResponse),
                            )
                            .await;
                            return;
                        }
                    }
                } else {
                    send_terminal(
                        &sender,
                        &run_id,
                        sequence,
                        GenerationEventKind::Completed {
                            finish_reason,
                            final_text: None,
                            research_paper: None,
                            gaps: Vec::new(),
                        },
                    )
                    .await;
                }
                return;
            }
            match parse_chat_frame(&frame.data) {
                Ok(parsed) => {
                    for event in parsed.events {
                        if matches!(event, GenerationEventKind::Usage { .. }) {
                            usage_sent = true;
                        }
                        if !send_event(&sender, &run_id, &mut sequence, event).await {
                            return;
                        }
                    }
                    for delta in parsed.tool_deltas {
                        if let Err(error) = merge_tool_delta(&mut pending_tools, delta) {
                            send_terminal(&sender, &run_id, sequence, failed(error)).await;
                            return;
                        }
                    }
                    if parsed.finish_reason.is_some() {
                        finish_reason = parsed.finish_reason;
                    }
                }
                Err(error) => {
                    send_terminal(&sender, &run_id, sequence, failed(error)).await;
                    return;
                }
            }
        }
    }
    // An EOF, even after finish_reason, is not terminal protocol evidence.
    let _incomplete = decoder.has_incomplete_event();
    if !send_usage_once(&sender, &run_id, &mut sequence, &mut usage_sent).await {
        return;
    }
    send_terminal(&sender, &run_id, sequence, GenerationEventKind::Interrupted).await;
}

#[derive(Debug, Default, PartialEq)]
struct ParsedFrame {
    events: Vec<GenerationEventKind>,
    finish_reason: Option<String>,
    tool_deltas: Vec<ToolDelta>,
}

#[derive(Debug, Default, PartialEq)]
struct ToolDelta {
    index: u32,
    id: Option<String>,
    name: Option<String>,
    arguments: Option<String>,
}

#[derive(Debug, Default)]
struct PendingToolFragment {
    id: String,
    name: String,
    arguments: String,
}

/// Narrow frame shapes for the common OpenAI-compatible chat chunks. Unknown
/// fields are ignored; shapes these structs cannot represent fall back to the
/// tolerant `Value` parser below so error classification never changes.
#[derive(Deserialize)]
struct ChatFrame<'a> {
    #[serde(default, deserialize_with = "deserialize_present_error")]
    error: Option<IgnoredAny>,
    #[serde(default)]
    usage: Option<UsageFrame>,
    #[serde(default, borrow)]
    choices: Option<Vec<ChoiceFrame<'a>>>,
}

#[derive(Deserialize)]
struct UsageFrame {
    #[serde(default)]
    prompt_tokens: Option<u64>,
    #[serde(default)]
    completion_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct ChoiceFrame<'a> {
    #[serde(default, borrow)]
    finish_reason: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    delta: Option<DeltaFrame<'a>>,
}

#[derive(Deserialize)]
struct DeltaFrame<'a> {
    #[serde(default, borrow)]
    content: Option<Cow<'a, str>>,
    #[serde(default, deserialize_with = "deserialize_strict_cow")]
    reasoning_content: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    reasoning: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    tool_calls: Option<Vec<ToolCallFrame<'a>>>,
}

#[derive(Deserialize)]
struct ToolCallFrame<'a> {
    #[serde(default)]
    index: Option<u64>,
    #[serde(default, borrow)]
    id: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    function: Option<FunctionFrame<'a>>,
}

#[derive(Deserialize)]
struct FunctionFrame<'a> {
    #[serde(default, borrow)]
    name: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    arguments: Option<Cow<'a, str>>,
}

fn deserialize_present_error<'de, D>(deserializer: D) -> Result<Option<IgnoredAny>, D::Error>
where
    D: Deserializer<'de>,
{
    IgnoredAny::deserialize(deserializer).map(|_| Some(IgnoredAny))
}

/// A present `reasoning_content` suppresses the legacy `reasoning` alias even
/// when its value is null, so reject null here and let the fallback parser
/// preserve that exact behavior.
fn deserialize_strict_cow<'de, D>(deserializer: D) -> Result<Option<Cow<'de, str>>, D::Error>
where
    D: Deserializer<'de>,
{
    Cow::<'de, str>::deserialize(deserializer).map(Some)
}

/// A terminal frame may carry surrounding whitespace or an empty trailing
/// data line from multiline framing; compare after trimming.
fn is_done_frame(data: &str) -> bool {
    data.trim() == "[DONE]"
}

fn parse_chat_frame(data: &str) -> Result<ParsedFrame, ProviderError> {
    match serde_json::from_str::<ChatFrame<'_>>(data) {
        Ok(frame) => parse_typed_chat_frame(frame),
        Err(error) if error.is_data() => parse_chat_frame_fallback(data),
        Err(_) => Err(ProviderError::MalformedResponse),
    }
}

fn parse_typed_chat_frame(frame: ChatFrame<'_>) -> Result<ParsedFrame, ProviderError> {
    if frame.error.is_some() {
        return Err(ProviderError::MalformedResponse);
    }
    let mut parsed = ParsedFrame::default();
    if let Some(usage) = frame.usage {
        let input_tokens = usage.prompt_tokens;
        let output_tokens = usage.completion_tokens;
        if input_tokens.is_some() || output_tokens.is_some() {
            parsed.events.push(GenerationEventKind::Usage {
                input_tokens,
                output_tokens,
            });
        }
    }
    if let Some(choices) = frame.choices {
        for choice in choices {
            if let Some(reason) = choice.finish_reason {
                parsed.finish_reason = Some(reason.chars().take(80).collect());
            }
            let Some(delta) = choice.delta else {
                continue;
            };
            if let Some(text) = delta.content
                && !text.is_empty()
            {
                parsed.events.push(GenerationEventKind::TextDelta {
                    text: text.into_owned(),
                });
            }
            if let Some(text) = delta.reasoning_content.or(delta.reasoning)
                && !text.is_empty()
            {
                parsed.events.push(GenerationEventKind::ReasoningDelta {
                    text: text.into_owned(),
                });
            }
            if let Some(tool_calls) = delta.tool_calls {
                for tool_call in tool_calls {
                    let Some(index) = tool_call.index else {
                        continue;
                    };
                    let index: u32 = index
                        .try_into()
                        .map_err(|_| ProviderError::MalformedResponse)?;
                    let id = tool_call
                        .id
                        .filter(|value| !value.is_empty())
                        .map(|value| value.chars().take(128).collect());
                    let (name, arguments) = tool_call
                        .function
                        .map(|function| {
                            (
                                function
                                    .name
                                    .filter(|value| !value.is_empty())
                                    .map(|value| value.chars().take(128).collect()),
                                function.arguments.map(Cow::into_owned),
                            )
                        })
                        .unwrap_or((None, None));
                    parsed.tool_deltas.push(ToolDelta {
                        index,
                        id,
                        name,
                        arguments,
                    });
                }
            }
        }
    }
    Ok(parsed)
}

/// Tolerant fallback for frame shapes the typed structs do not cover (for
/// example wrong-typed extension fields or non-object frames). Malformed JSON
/// never reaches this path.
fn parse_chat_frame_fallback(data: &str) -> Result<ParsedFrame, ProviderError> {
    let value: serde_json::Value =
        serde_json::from_str(data).map_err(|_| ProviderError::MalformedResponse)?;
    if value.get("error").is_some() {
        return Err(ProviderError::MalformedResponse);
    }
    let mut parsed = ParsedFrame::default();
    if let Some(usage) = value.get("usage") {
        let input_tokens = usage
            .get("prompt_tokens")
            .and_then(serde_json::Value::as_u64);
        let output_tokens = usage
            .get("completion_tokens")
            .and_then(serde_json::Value::as_u64);
        if input_tokens.is_some() || output_tokens.is_some() {
            parsed.events.push(GenerationEventKind::Usage {
                input_tokens,
                output_tokens,
            });
        }
    }
    if let Some(choices) = value.get("choices").and_then(serde_json::Value::as_array) {
        for choice in choices {
            if let Some(reason) = choice
                .get("finish_reason")
                .and_then(serde_json::Value::as_str)
            {
                parsed.finish_reason = Some(reason.chars().take(80).collect());
            }
            let Some(delta) = choice.get("delta") else {
                continue;
            };
            if let Some(text) = delta.get("content").and_then(serde_json::Value::as_str)
                && !text.is_empty()
            {
                parsed.events.push(GenerationEventKind::TextDelta {
                    text: text.to_owned(),
                });
            }
            if let Some(text) = delta
                .get("reasoning_content")
                .or_else(|| delta.get("reasoning"))
                .and_then(serde_json::Value::as_str)
                && !text.is_empty()
            {
                parsed.events.push(GenerationEventKind::ReasoningDelta {
                    text: text.to_owned(),
                });
            }
            if let Some(tool_calls) = delta
                .get("tool_calls")
                .and_then(serde_json::Value::as_array)
            {
                for tool_call in tool_calls {
                    let Some(index) = tool_call.get("index").and_then(serde_json::Value::as_u64)
                    else {
                        continue;
                    };
                    let index: u32 = index
                        .try_into()
                        .map_err(|_| ProviderError::MalformedResponse)?;
                    let id = tool_call
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .filter(|value| !value.is_empty())
                        .map(|value| value.chars().take(128).collect());
                    let (name, arguments) = tool_call
                        .get("function")
                        .map(|function| {
                            (
                                function
                                    .get("name")
                                    .and_then(serde_json::Value::as_str)
                                    .filter(|value| !value.is_empty())
                                    .map(|value| value.chars().take(128).collect()),
                                function
                                    .get("arguments")
                                    .and_then(serde_json::Value::as_str)
                                    .map(|value| value.to_owned()),
                            )
                        })
                        .unwrap_or((None, None));
                    parsed.tool_deltas.push(ToolDelta {
                        index,
                        id,
                        name,
                        arguments,
                    });
                }
            }
        }
    }
    Ok(parsed)
}

fn merge_tool_delta(
    pending: &mut BTreeMap<u32, PendingToolFragment>,
    delta: ToolDelta,
) -> Result<(), ProviderError> {
    let entry = pending.entry(delta.index).or_default();
    if let Some(id) = delta.id
        && !id.is_empty()
    {
        entry.id = id;
    }
    if let Some(name) = delta.name
        && !name.is_empty()
    {
        entry.name = name;
    }
    if let Some(chunk) = delta.arguments {
        if entry.arguments.len().saturating_add(chunk.len()) > MAX_TOOL_ARGUMENTS_BYTES {
            return Err(ProviderError::MalformedResponse);
        }
        entry.arguments.push_str(&chunk);
    }
    if pending.len() > MAX_STREAM_TOOL_CALLS {
        return Err(ProviderError::MalformedResponse);
    }
    Ok(())
}

fn finalize_tool_calls(
    pending: &BTreeMap<u32, PendingToolFragment>,
) -> Result<Vec<ToolCallReady>, ProviderError> {
    let mut calls = Vec::new();
    for fragment in pending.values() {
        if fragment.id.is_empty() || fragment.name.is_empty() {
            return Err(ProviderError::MalformedResponse);
        }
        if fragment.arguments.len() > MAX_TOOL_ARGUMENTS_BYTES {
            return Err(ProviderError::MalformedResponse);
        }
        calls.push(ToolCallReady {
            id: fragment.id.clone(),
            name: fragment.name.clone(),
            arguments: fragment.arguments.clone(),
        });
    }
    Ok(calls)
}

async fn send_event(
    sender: &mpsc::Sender<GenerationEvent>,
    run_id: &str,
    sequence: &mut u64,
    event: GenerationEventKind,
) -> bool {
    let current = *sequence;
    *sequence = sequence.saturating_add(1);
    tokio::select! {
        _ = sender.closed() => false,
        result = sender.send(GenerationEvent { version: GENERATION_EVENT_VERSION, run_id: run_id.to_owned(), sequence: current, event }) => result.is_ok(),
    }
}

/// Send the one `Usage` event a streamed provider call must always produce.
/// When the provider already reported usage this is a no-op; otherwise the call
/// is recorded with both counters absent, never estimated.
async fn send_usage_once(
    sender: &mpsc::Sender<GenerationEvent>,
    run_id: &str,
    sequence: &mut u64,
    usage_sent: &mut bool,
) -> bool {
    if *usage_sent {
        return true;
    }
    if !send_event(
        sender,
        run_id,
        sequence,
        GenerationEventKind::Usage {
            input_tokens: None,
            output_tokens: None,
        },
    )
    .await
    {
        return false;
    }
    *usage_sent = true;
    true
}

async fn send_terminal(
    sender: &mpsc::Sender<GenerationEvent>,
    run_id: &str,
    sequence: u64,
    event: GenerationEventKind,
) {
    tokio::select! {
        _ = sender.closed() => {},
        _ = sender.send(GenerationEvent { version: GENERATION_EVENT_VERSION, run_id: run_id.to_owned(), sequence, event }) => {},
    }
}

fn failed(error: ProviderError) -> GenerationEventKind {
    GenerationEventKind::Failed {
        code: error.code().into(),
        message: error.user_message(),
    }
}

fn session_header_value(value: &str) -> Option<&str> {
    if !value.is_empty() && value.len() <= 128 && value.bytes().all(|byte| byte.is_ascii_graphic())
    {
        Some(value)
    } else {
        None
    }
}

/// The shared bounded provider HTTP client: direct egress, no redirects, no
/// automatic decompression, and no request retry at the transport layer.
pub(crate) fn bounded_client() -> Client {
    Client::builder()
        .timeout(Timeout::from_secs(60))
        .follow_redirects(false)
        .automatic_decompression(false)
        .retry_canceled_requests(false)
        .user_agent("EggUI/0.1")
        .build()
}

pub(crate) fn secret(connection: &ProviderConnection) -> Result<Option<String>, ProviderError> {
    if let Some(api_key) = &connection.api_key {
        return Ok(Some(api_key.clone()));
    }
    connection
        .api_key_env
        .as_ref()
        .map(|name| {
            env::var(name)
                .ok()
                .filter(|value| !value.is_empty())
                .ok_or(ProviderError::MissingSecret)
        })
        .transpose()
}

/// How many times a provider request is tried before the run fails.
const PROVIDER_RETRY_ATTEMPTS: u32 = 3;
/// The first backoff wait. Each further wait doubles it.
const PROVIDER_RETRY_BASE_DELAY: Duration = Duration::from_millis(750);
/// The ceiling on one backoff wait.
const PROVIDER_RETRY_MAX_DELAY: Duration = Duration::from_secs(8);

/// One provider request: build it, send it, and check the status.
///
/// The body is sent whole, so a failed attempt leaves nothing half-written
/// for the next one to inherit.
async fn provider_request(
    client: &Client,
    endpoint: &str,
    payload: &WireChatRequest<'_>,
    secret_value: Option<&str>,
    session: Option<&str>,
    timeout_seconds: u64,
) -> Result<eggfetch_core::Response, ProviderError> {
    let builder = client
        .post(endpoint)
        .map_err(|_| ProviderError::InvalidProfile)?
        .header("Accept", "text/event-stream")
        .header("Content-Type", "application/json")
        .timeout(Timeout::from_secs(timeout_seconds))
        .json(payload)
        .map_err(|_| ProviderError::InvalidProfile)?;
    let mut builder = builder;
    if let Some(secret) = secret_value {
        builder = builder.header("Authorization", &format!("Bearer {secret}"));
    }
    if let Some(session) = session {
        builder = builder.header("x-opencode-session", session);
    }
    let response = builder.send().await.map_err(classify_transport)?;
    check_status(response.status().as_u16())?;
    Ok(response)
}

pub(crate) fn classify_transport(error: impl std::fmt::Display) -> ProviderError {
    if error.to_string().to_ascii_lowercase().contains("timeout") {
        ProviderError::Timeout
    } else {
        ProviderError::Transport
    }
}

pub(crate) fn check_status(status: u16) -> Result<(), ProviderError> {
    match status {
        200..=299 => Ok(()),
        401 => Err(ProviderError::Unauthorized),
        403 => Err(ProviderError::Forbidden),
        429 => Err(ProviderError::RateLimited),
        status => Err(ProviderError::Upstream { status }),
    }
}

pub(crate) async fn read_bounded(
    response: &mut eggfetch_core::Response,
    limit: usize,
) -> Result<Vec<u8>, ProviderError> {
    let mut stream = response
        .bytes_stream()
        .map_err(|_| ProviderError::MalformedResponse)?;
    let mut body = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(classify_transport)?;
        if body.len().saturating_add(chunk.len()) > limit {
            return Err(ProviderError::ResponseTooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn validate_chat_request(request: &ChatRequest) -> Result<(), ProviderError> {
    if request.model.trim().is_empty() || request.model.len() > 512 {
        return Err(ProviderError::InvalidModel);
    }
    if request.messages.is_empty() || request.messages.len() > 256 {
        return Err(ProviderError::InvalidMessages);
    }
    if request
        .next_sequence
        .is_some_and(|value| value == 0 || value > u64::MAX - 10_000)
    {
        return Err(ProviderError::InvalidRequestOptions {
            detail: "The request sequence number is out of range.",
        });
    }
    if request
        .temperature
        .is_some_and(|value| !value.is_finite() || !(0.0..=2.0).contains(&value))
    {
        return Err(ProviderError::InvalidRequestOptions {
            detail: "The sampling temperature is out of range.",
        });
    }
    if request
        .reasoning_effort
        .as_deref()
        .is_some_and(|level| !is_canonical_thinking_level(level))
    {
        return Err(ProviderError::InvalidRequestOptions {
            detail: "The requested thinking level is not supported.",
        });
    }
    if let Some(tools) = &request.tools {
        validate_tool_surface(tools)?;
    }
    for message in &request.messages {
        validate_chat_message(message)?;
    }
    let bytes = serde_json::to_vec(request).map_err(|_| ProviderError::InvalidRequestOptions {
        detail: "The request could not be serialized.",
    })?;
    if bytes.len() > MAX_CHAT_REQUEST_BYTES {
        return Err(ProviderError::RequestTooLarge {
            bytes: bytes.len(),
            ceiling: MAX_CHAT_REQUEST_BYTES,
        });
    }
    Ok(())
}

/// The request-shaped checks on the tool surface.
///
/// The number of definitions is deliberately not checked: a catalog may grow
/// and an owner may install plugin or MCP tools, and none of that makes a
/// request malformed. What is checked is each definition's shape and the
/// serialized size of the array, which is the thing a provider actually pays
/// for and the thing this server can name when it is too large.
fn validate_tool_surface(tools: &[ToolDefinition]) -> Result<(), ProviderError> {
    if tools.is_empty() {
        return Err(ProviderError::InvalidRequestOptions {
            detail: "The request's tool list is empty.",
        });
    }
    for tool in tools {
        let name = tool.function.name.clone();
        if tool.tool_type != "function" {
            return Err(ProviderError::InvalidToolDefinition { name });
        }
        if tool.function.name.trim().is_empty() || tool.function.name.len() > 128 {
            return Err(ProviderError::InvalidToolDefinition { name });
        }
        if tool.function.description.len() > 2048 {
            return Err(ProviderError::InvalidToolDefinition { name });
        }
        if !tool.function.parameters.is_object() {
            return Err(ProviderError::InvalidToolDefinition { name });
        }
    }
    let bytes = serde_json::to_vec(tools).map_err(|_| ProviderError::InvalidRequestOptions {
        detail: "The tool list could not be serialized.",
    })?;
    if bytes.len() > MAX_TOOL_SURFACE_BYTES {
        let mut largest = tools
            .iter()
            .map(|tool| {
                (
                    tool.function.name.clone(),
                    serde_json::to_vec(tool).map_or(0, |bytes| bytes.len()),
                )
            })
            .collect::<Vec<_>>();
        largest.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
        largest.truncate(3);
        return Err(ProviderError::ToolSurfaceTooLarge {
            bytes: bytes.len(),
            ceiling: MAX_TOOL_SURFACE_BYTES,
            largest,
        });
    }
    Ok(())
}

fn validate_chat_message(message: &ChatMessage) -> Result<(), ProviderError> {
    match message.role.as_str() {
        "system" | "user" => {
            if message.tool_calls.is_some() || message.tool_call_id.is_some() {
                return Err(ProviderError::InvalidMessages);
            }
            if message.content.is_null() {
                return Err(ProviderError::InvalidMessages);
            }
        }
        "assistant" => {
            if message.tool_call_id.is_some() {
                return Err(ProviderError::InvalidMessages);
            }
            let has_calls = message
                .tool_calls
                .as_ref()
                .is_some_and(|calls| !calls.is_empty());
            if has_calls {
                for call in message.tool_calls.as_ref().unwrap() {
                    if call.call_type != "function" {
                        return Err(ProviderError::InvalidMessages);
                    }
                    if call.id.is_empty() || call.id.len() > 128 {
                        return Err(ProviderError::InvalidMessages);
                    }
                    if call.function.name.is_empty() || call.function.name.len() > 128 {
                        return Err(ProviderError::InvalidMessages);
                    }
                    if call.function.arguments.len() > 256 * 1024 {
                        return Err(ProviderError::InvalidMessages);
                    }
                }
            } else if message.content.is_null() {
                return Err(ProviderError::InvalidMessages);
            }
        }
        "tool" => {
            if message.tool_calls.is_some() {
                return Err(ProviderError::InvalidMessages);
            }
            let Some(id) = message.tool_call_id.as_deref() else {
                return Err(ProviderError::InvalidMessages);
            };
            if id.is_empty() || id.len() > 128 {
                return Err(ProviderError::InvalidMessages);
            }
            if !message.content.is_string() {
                return Err(ProviderError::InvalidMessages);
            }
        }
        _ => return Err(ProviderError::InvalidMessages),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        body::{Body, Bytes},
        extract::State,
        http::header,
        response::Response,
        routing::{get, post},
    };
    use serde_json::{Value, json};
    use std::{convert::Infallible, net::SocketAddr};
    use tokio::net::TcpListener;

    #[test]
    fn thinking_capability_reads_only_published_canonical_levels() {
        let graded = json!({
            "tools": {"supported": true},
            "reasoning": {
                "supported": true,
                "effort": ["high", "low", "bogus", "low"],
                "toggle": true
            }
        });
        assert_eq!(
            thinking_capability(&graded),
            Some(ThinkingCapability {
                levels: vec!["low".into(), "high".into()],
                default: None,
                source: "provider".into(),
            })
        );

        let with_default = json!({
            "reasoning": {
                "supported": true,
                "effort": ["low", "high"],
                "default": {"type": "effort", "value": "high"}
            }
        });
        assert_eq!(
            thinking_capability(&with_default).and_then(|capability| capability.default),
            Some("high".into())
        );

        for value in [
            json!({"reasoning": {"supported": false, "effort": ["low"]}}),
            json!({"reasoning": {"supported": true, "toggle": true}}),
            json!({"reasoning": true}),
            json!(["vision"]),
            json!("nope"),
        ] {
            assert_eq!(thinking_capability(&value), None, "{value}");
        }

        let mixed = json!({"reasoning": {"effort": ["medium", 7, null, "max"]}});
        assert_eq!(
            thinking_capability(&mixed).unwrap().levels,
            vec!["medium".to_string(), "max".to_string()]
        );
    }

    #[test]
    fn chat_request_carries_only_canonical_reasoning_effort() {
        let mut request = ChatRequest::new(
            "model".into(),
            vec![ChatMessage {
                role: "user".into(),
                content: json!("hi"),
                ..Default::default()
            }],
            None,
        );
        assert_eq!(validate_chat_request(&request), Ok(()));
        request.reasoning_effort = Some("high".into());
        assert_eq!(validate_chat_request(&request), Ok(()));
        request.reasoning_effort = Some("ultra".into());
        assert_eq!(
            validate_chat_request(&request),
            Err(ProviderError::InvalidRequestOptions {
                detail: "The requested thinking level is not supported."
            })
        );
    }

    fn tool_definition(name: &str) -> ToolDefinition {
        ToolDefinition {
            tool_type: "function".into(),
            function: ToolFunctionDefinition {
                name: name.into(),
                description: "A test definition.".into(),
                parameters: json!({"type": "object", "properties": {}}),
            },
        }
    }

    fn request_with(tools: Vec<ToolDefinition>) -> ChatRequest {
        let mut request = ChatRequest::new(
            "model".into(),
            vec![ChatMessage {
                role: "user".into(),
                content: json!("hi"),
                ..Default::default()
            }],
            None,
        );
        request.tools = Some(tools);
        request
    }

    #[test]
    fn a_tool_surface_is_bounded_by_size_not_by_count() {
        // 35 definitions is the surface that broke Eggbot. The
        // count is not a property of a valid request, so every one of these
        // passes and only the serialized size can refuse one.
        for count in [1usize, 33, 35, 64] {
            let tools = (0..count)
                .map(|index| tool_definition(&format!("tool_{index}")))
                .collect();
            assert_eq!(
                validate_chat_request(&request_with(tools)),
                Ok(()),
                "{count} definitions"
            );
        }
    }

    #[test]
    fn an_oversized_tool_surface_names_its_largest_definitions() {
        let padding = "x".repeat(2048);
        let tools = (0..300)
            .map(|index| {
                let mut tool = tool_definition(&format!("tool_{index:03}"));
                tool.function.description = padding.clone();
                tool
            })
            .collect();
        match validate_chat_request(&request_with(tools)) {
            Err(error) => {
                let ProviderError::ToolSurfaceTooLarge {
                    bytes,
                    ceiling,
                    largest,
                } = &error
                else {
                    panic!("{error:?}");
                };
                assert!(*bytes > *ceiling);
                assert_eq!(*ceiling, MAX_TOOL_SURFACE_BYTES);
                assert_eq!(largest.len(), 3);
                assert!(largest.iter().all(|(name, _)| name.starts_with("tool_")));
                let message = error.user_message();
                assert!(message.contains("tool_000"), "{message}");
                assert_eq!(error.code(), "tool_surface_too_large");
            }
            Ok(()) => panic!("an oversized surface must be refused"),
        }
    }

    #[test]
    fn an_oversized_request_body_is_a_request_failure_not_a_connection_one() {
        let request = ChatRequest::new(
            "model".into(),
            vec![ChatMessage {
                role: "user".into(),
                content: json!("hi".repeat(600_000)),
                ..Default::default()
            }],
            None,
        );
        match validate_chat_request(&request) {
            Err(error @ ProviderError::RequestTooLarge { bytes, ceiling }) => {
                assert!(bytes > ceiling);
                assert_eq!(error.code(), "request_too_large");
                assert_ne!(error.code(), "invalid_connection");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_malformed_definition_names_the_tool() {
        let mut tool = tool_definition("broken_tool");
        tool.function.parameters = json!([]);
        assert_eq!(
            validate_chat_request(&request_with(vec![tool])),
            Err(ProviderError::InvalidToolDefinition {
                name: "broken_tool".into()
            })
        );
        let mut oversized = tool_definition("long_description");
        oversized.function.description = "x".repeat(2049);
        assert_eq!(
            validate_chat_request(&request_with(vec![oversized])),
            Err(ProviderError::InvalidToolDefinition {
                name: "long_description".into()
            })
        );
    }

    #[test]
    fn every_request_shape_failure_has_its_own_code() {
        let cases = [
            ProviderError::InvalidProfile,
            ProviderError::InvalidModel,
            ProviderError::InvalidMessages,
            ProviderError::InvalidToolDefinition {
                name: "tool".into(),
            },
            ProviderError::ToolSurfaceTooLarge {
                bytes: 1,
                ceiling: 0,
                largest: Vec::new(),
            },
            ProviderError::RequestTooLarge {
                bytes: 1,
                ceiling: 0,
            },
            ProviderError::InvalidRequestOptions { detail: "detail" },
        ];
        let codes = cases.iter().map(ProviderError::code).collect::<Vec<_>>();
        let mut unique = codes.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), codes.len(), "{codes:?}");
        assert_eq!(codes[0], "invalid_connection");
        assert!(codes[1..].iter().all(|code| *code != "invalid_connection"));
        for case in &cases {
            assert!(!case.user_message().trim().is_empty());
        }
    }

    #[test]
    fn wire_request_omits_reasoning_effort_unless_selected() {
        let messages = vec![ChatMessage {
            role: "user".into(),
            content: json!("hi"),
            ..Default::default()
        }];
        let base = WireChatRequest {
            model: "model",
            messages: &messages,
            stream: true,
            stream_options: StreamOptions {
                include_usage: true,
            },
            temperature: None,
            tools: None,
            tool_choice: None,
            reasoning_effort: None,
        };
        let value = serde_json::to_value(&base).unwrap();
        assert!(value.get("reasoning_effort").is_none());
        let selected = WireChatRequest {
            reasoning_effort: Some("high"),
            ..base
        };
        let value = serde_json::to_value(&selected).unwrap();
        assert_eq!(value["reasoning_effort"], "high");
    }

    #[test]
    fn status_taxonomy_is_distinct_and_unknown_payloads_are_not_text() {
        assert_eq!(check_status(401), Err(ProviderError::Unauthorized));
        assert_eq!(check_status(403), Err(ProviderError::Forbidden));
        assert_eq!(check_status(429), Err(ProviderError::RateLimited));
        assert_eq!(
            check_status(503),
            Err(ProviderError::Upstream { status: 503 })
        );
        let parsed = parse_chat_frame(
            r#"{"choices":[{"delta":{"tool_calls":[{"function":{"arguments":"secret"}}]}}]}"#,
        )
        .unwrap();
        assert!(parsed.events.is_empty());
    }

    #[test]
    fn chat_terminal_requires_done_and_reasoning_is_capability_observed() {
        let parsed = parse_chat_frame(r#"{"choices":[{"delta":{"content":"hi","reasoning_content":"think"},"finish_reason":"stop"}]}"#).unwrap();
        assert_eq!(
            parsed.events,
            vec![
                GenerationEventKind::TextDelta { text: "hi".into() },
                GenerationEventKind::ReasoningDelta {
                    text: "think".into()
                }
            ]
        );
        assert_eq!(parsed.finish_reason.as_deref(), Some("stop"));
        assert!(parse_chat_frame("[DONE]").is_err());
    }

    #[test]
    fn done_frame_accepts_whitespace_and_multiline_framing() {
        for data in ["[DONE]", " [DONE] ", "[DONE]\n", "[DONE]\r\n", "\n[DONE]\n"] {
            assert!(is_done_frame(data), "{data:?}");
        }
        for data in ["[DONE]x", "", "[done]", "{}"] {
            assert!(!is_done_frame(data), "{data:?}");
        }
    }

    fn chat_frame_fixtures() -> Vec<&'static str> {
        vec![
            r#"{"choices":[{"delta":{"content":"hello"},"finish_reason":null}]}"#,
            r#"{"choices":[{"delta":{"reasoning_content":"think"}}]}"#,
            r#"{"choices":[{"delta":{"reasoning":"think"}}]}"#,
            r#"{"choices":[{"delta":{"content":"escaped \"quote\" and\nnewline","reasoning":"r"}}]}"#,
            r#"{"choices":[{"delta":{"content":"hi","reasoning_content":"think"},"finish_reason":"stop"}],"vendor":{"x":1}}"#,
            r#"{"choices":[],"usage":{"prompt_tokens":7,"completion_tokens":3,"total_tokens":10}}"#,
            r#"{"usage":{"prompt_tokens":7}}"#,
            r#"{"choices":[],"usage":{"prompt_tokens":0,"completion_tokens":0}}"#,
            "{}",
            r#"{"choices":[]}"#,
            r#"{"error":{"message":"bad"}}"#,
            r#"{"error":null}"#,
            r#"{"choices":[{"delta":{"content":"hi","vendor_extension":{"nested":[1,2]}},"extra":true}],"top":"ignored"}"#,
            r#"{"choices":[{"delta":{}}]}"#,
            r#"{"choices":[{}]}"#,
            "[DONE]",
            "{not json",
            "",
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"web_search"}}]},"finish_reason":null}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"query\":"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"x\"}"}}]}}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
            r#"{"choices":[{"delta":{"content":"first","content":"second"}}]}"#,
            "[]",
            "null",
            "42",
            "\"text\"",
            r#"{"choices":"not-an-array"}"#,
            r#"{"usage":"not-an-object"}"#,
            r#"{"choices":[5]}"#,
            r#"{"choices":[null]}"#,
            r#"{"choices":[{"delta":{"content":5}}]}"#,
            r#"{"choices":[{"finish_reason":7}]}"#,
            r#"{"choices":[{"delta":{"reasoning_content":null,"reasoning":"suppressed"}}]}"#,
            r#"{"choices":[{"delta":{"reasoning_content":5,"reasoning":"suppressed"}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":"zero"}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":4294967296}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":5,"function":{"name":7,"arguments":8}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":2.0}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":null}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"a","arguments":"{\"x\":\"é\\n\"}"}}]}}]}"#,
        ]
    }

    #[test]
    fn common_chat_frames_parse_into_the_typed_structs() {
        for fixture in [
            r#"{"choices":[{"delta":{"content":"hello"},"finish_reason":"stop"}]}"#,
            r#"{"choices":[{"delta":{"reasoning_content":"think"}}]}"#,
            r#"{"choices":[{"delta":{"reasoning":"think"}}]}"#,
            r#"{"choices":[{"delta":{"content":"escaped \"quote\" and\nnewline"}}]}"#,
            r#"{"choices":[],"usage":{"prompt_tokens":7,"completion_tokens":3}}"#,
            "{}",
            r#"{"choices":[{"delta":{"content":"hi","vendor_extension":{"x":1}},"extra":true}],"top":1}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"web_search","arguments":"{\"query\":"}}]}}]}"#,
        ] {
            assert!(
                serde_json::from_str::<ChatFrame<'_>>(fixture).is_ok(),
                "typed path rejected: {fixture}"
            );
        }
    }

    #[test]
    fn typed_chat_frames_match_the_tolerant_parser_for_every_fixture() {
        for fixture in chat_frame_fixtures() {
            assert_eq!(
                parse_chat_frame(fixture).map_err(|error| format!("{error:?}")),
                parse_chat_frame_fallback(fixture).map_err(|error| format!("{error:?}")),
                "fixture: {fixture}"
            );
        }
    }

    #[test]
    fn typed_chat_frame_fixtures_preserve_events_errors_and_split_tool_deltas() {
        let text = parse_chat_frame(
            r#"{"choices":[{"delta":{"content":"hi","reasoning_content":"think"},"finish_reason":"stop"}]}"#,
        )
        .unwrap();
        assert_eq!(text.finish_reason.as_deref(), Some("stop"));
        assert_eq!(
            text.events,
            vec![
                GenerationEventKind::TextDelta { text: "hi".into() },
                GenerationEventKind::ReasoningDelta {
                    text: "think".into()
                }
            ]
        );

        let usage = parse_chat_frame(r#"{"choices":[],"usage":{"prompt_tokens":7}}"#).unwrap();
        assert_eq!(
            usage.events,
            vec![GenerationEventKind::Usage {
                input_tokens: Some(7),
                output_tokens: None,
            }]
        );

        let empty = parse_chat_frame("{}").unwrap();
        assert!(empty.events.is_empty());
        assert!(empty.tool_deltas.is_empty());
        assert!(empty.finish_reason.is_none());

        assert!(parse_chat_frame(r#"{"error":{"message":"bad"}}"#).is_err());
        assert!(parse_chat_frame(r#"{"error":null}"#).is_err());
        assert!(parse_chat_frame("{broken").is_err());
        assert!(parse_chat_frame("").is_err());

        let first = parse_chat_frame(
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"web_search"}}]}}]}"#,
        )
        .unwrap();
        assert_eq!(
            first.tool_deltas,
            vec![ToolDelta {
                index: 0,
                id: Some("call_1".into()),
                name: Some("web_search".into()),
                arguments: None,
            }]
        );
        let second = parse_chat_frame(
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"query\":"}}]}}]}"#,
        )
        .unwrap();
        assert_eq!(
            second.tool_deltas,
            vec![ToolDelta {
                index: 0,
                id: None,
                name: None,
                arguments: Some("{\"query\":".into()),
            }]
        );
        let third = parse_chat_frame(
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"x\"}"}}]}}]}"#,
        )
        .unwrap();
        assert_eq!(third.tool_deltas[0].arguments.as_deref(), Some("\"x\"}"));

        let mut pending = BTreeMap::new();
        for delta in first
            .tool_deltas
            .into_iter()
            .chain(second.tool_deltas)
            .chain(third.tool_deltas)
        {
            merge_tool_delta(&mut pending, delta).unwrap();
        }
        let calls = finalize_tool_calls(&pending).unwrap();
        assert_eq!(calls[0].id, "call_1");
        assert_eq!(calls[0].name, "web_search");
        assert_eq!(calls[0].arguments, "{\"query\":\"x\"}");
    }

    #[test]
    fn typed_chat_frame_parsing_loop_counts_fixture_events() {
        const ITERATIONS: usize = 1_000;
        let fixture = r#"{"choices":[{"delta":{"content":"hi","reasoning_content":"think"},"finish_reason":"stop"}]}"#;
        let mut events = 0;
        for _ in 0..ITERATIONS {
            events += parse_chat_frame(fixture).unwrap().events.len();
        }
        assert_eq!(events, ITERATIONS * 2);
    }

    async fn models() -> Json<Value> {
        Json(json!({"data":[{"id":"small-model","owned_by":"test"}]}))
    }

    async fn chat(
        State(seen): State<std::sync::Arc<tokio::sync::Mutex<Option<Value>>>>,
        Json(request): Json<Value>,
    ) -> Response {
        *seen.lock().await = Some(request);
        let model = seen
            .lock()
            .await
            .as_ref()
            .and_then(|value| value["model"].as_str())
            .unwrap_or_default()
            .to_owned();
        if model == "throttle" {
            return Response::builder().status(429).body(Body::empty()).unwrap();
        }
        if model == "unauthorized" {
            return Response::builder().status(401).body(Body::empty()).unwrap();
        }
        if model == "forbidden" {
            return Response::builder().status(403).body(Body::empty()).unwrap();
        }
        if model == "upstream-error" {
            return Response::builder().status(503).body(Body::empty()).unwrap();
        }
        if model == "bad-request" {
            return Response::builder().status(400).body(Body::empty()).unwrap();
        }
        if model == "timeout" {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
        if model == "done-variant" {
            return sse(vec![
                br#"data: {"choices":[{"delta":{"content":"hi"},"finish_reason":"stop"}]}"#,
                b"\r",
                b"\n\r",
                b"\ndata: [DONE] \r\n",
                b"data:\n\n",
            ]);
        }
        if model == "reporting" {
            let chunks = vec![
                Ok::<_, Infallible>(Bytes::from_static(
                    b"data: {\"choices\":[{\"delta\":{\"content\":\"hello\"},\"finish_reason\":\"stop\"}]}\n\n",
                )),
                Ok(Bytes::from_static(
                    b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":3,\"total_tokens\":10}}\n\n",
                )),
                Ok(Bytes::from_static(b"data: [DONE]\n\n")),
            ];
            return Response::builder()
                .header(header::CONTENT_TYPE, "text/event-stream")
                .body(Body::from_stream(futures_util::stream::iter(chunks)))
                .unwrap();
        }
        let mut chunks = vec![Ok::<_, Infallible>(Bytes::from_static(
            b"data: {\"choices\":[{\"delta\":{\"content\":\"hello\"},\"finish_reason\":\"stop\"}]}\n\n",
        ))];
        if model != "truncated" {
            chunks.push(Ok(Bytes::from_static(b"data: [DONE]\n\n")));
        }
        let chunks = futures_util::stream::iter(chunks);
        Response::builder()
            .header(header::CONTENT_TYPE, "text/event-stream")
            .body(Body::from_stream(chunks))
            .unwrap()
    }

    /// A bot wake retries a rate-limited provider, because
    /// nobody is watching it. An ordinary chat does not: its owner sees the
    /// failure and retries the response by hand.
    #[tokio::test]
    async fn only_a_bot_request_retries_a_rate_limited_provider() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let attempts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = attempts.clone();
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move || {
                let counter = counter.clone();
                async move {
                    if counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                        return Response::builder()
                            .status(429)
                            .body(Body::empty())
                            .unwrap();
                    }
                    let chunks = vec![
                        Ok::<_, Infallible>(Bytes::from_static(
                            b"data: {\"choices\":[{\"delta\":{\"content\":\"hello\"},\"finish_reason\":\"stop\"}]}\n\n",
                        )),
                        Ok(Bytes::from_static(b"data: [DONE]\n\n")),
                    ];
                    Response::builder()
                        .header(header::CONTENT_TYPE, "text/event-stream")
                        .body(Body::from_stream(futures_util::stream::iter(chunks)))
                        .unwrap()
                }
            }),
        );
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let provider = OpenAiCompatible::default();
        let connection = ProviderConnection::from_input(crate::catalog::ConnectionInput {
            name: "Flaky".into(),
            base_url: format!("http://{address}/v1"),
            models_url: None,
            api_key_env: None,
            api_key: None,
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: None,
        })
        .unwrap();
        let request = |retry: bool| ChatRequest {
            model: "flaky".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: serde_json::json!("hello"),
                ..Default::default()
            }],
            temperature: None,
            tools: None,
            tool_choice: None,
            next_sequence: None,
            reasoning_effort: None,
            retry_transient_failures: retry,
        };

        // An ordinary chat: the rate limit ends the run and the owner retries.
        let mut ordinary = provider
            .stream_chat(
                connection.clone(),
                request(false),
                "run-ordinary".into(),
                "conversation-test".into(),
            )
            .unwrap();
        assert!(
            matches!(ordinary.recv().await.unwrap().event, GenerationEventKind::Failed { ref code, .. } if code == "provider_rate_limited")
        );
        assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 1);

        // A bot wake: the provider is tried again and the answer arrives.
        let mut bot = provider
            .stream_chat(
                connection,
                request(true),
                "run-bot".into(),
                "conversation-test".into(),
            )
            .unwrap();
        let mut answered = false;
        while let Some(event) = bot.recv().await {
            if matches!(event.event, GenerationEventKind::TextDelta { .. }) {
                answered = true;
            }
        }
        assert!(answered, "the retried request streams the answer");
        assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 2);
        server.abort();
    }

    async fn mock_provider() -> (
        SocketAddr,
        tokio::task::JoinHandle<()>,
        std::sync::Arc<tokio::sync::Mutex<Option<Value>>>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let seen = std::sync::Arc::new(tokio::sync::Mutex::new(None));
        let app = Router::new()
            .route("/v1/models", get(models))
            .route("/v1/chat/completions", post(chat))
            .with_state(seen.clone());
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (address, task, seen)
    }

    #[tokio::test]
    async fn eggfetch_discovers_models_and_streams_openai_chat_completions() {
        let (address, server, seen) = mock_provider().await;
        let connection = ProviderConnection::from_input(crate::catalog::ConnectionInput {
            name: "Mock".into(),
            base_url: format!("http://{address}/v1"),
            models_url: None,
            api_key_env: None,
            api_key: None,
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: None,
        })
        .unwrap();
        let provider = OpenAiCompatible::default();
        assert_eq!(
            provider.list_models(&connection).await.unwrap(),
            vec![ModelDescriptor {
                id: "small-model".into(),
                owned_by: Some("test".into()),
                input_modalities: None,
                capabilities: None,
                thinking: None
            }]
        );

        let mut events = provider
            .stream_chat(
                connection,
                ChatRequest::new(
                    "small-model".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("say hello"),
                        ..Default::default()
                    }],
                    Some(0.4),
                ),
                "run-local-1".into(),
                "conversation-test".into(),
            )
            .unwrap();
        let mut received = Vec::new();
        while let Some(event) = events.recv().await {
            received.push(event);
        }
        assert!(
            matches!(received[0].event, GenerationEventKind::TextDelta { ref text } if text == "hello")
        );
        assert!(
            matches!(
                received[1].event,
                GenerationEventKind::Usage {
                    input_tokens: None,
                    output_tokens: None,
                }
            ),
            "a provider that omits usage still yields one empty Usage event"
        );
        assert!(matches!(
            received[2].event,
            GenerationEventKind::Completed { .. }
        ));
        assert_eq!(
            received
                .iter()
                .map(|event| event.sequence)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert!(
            seen.lock().await.as_ref().unwrap()["stream"]
                .as_bool()
                .unwrap()
        );

        let truncated_connection =
            ProviderConnection::from_input(crate::catalog::ConnectionInput {
                name: "Truncated".into(),
                base_url: format!("http://{address}/v1"),
                models_url: None,
                api_key_env: None,
                api_key: None,
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .unwrap();
        let mut incomplete = provider
            .stream_chat(
                truncated_connection,
                ChatRequest::new(
                    "truncated".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("partial"),
                        ..Default::default()
                    }],
                    None,
                ),
                "run-local-2".into(),
                "conversation-test".into(),
            )
            .unwrap();
        let mut incomplete_events = Vec::new();
        while let Some(event) = incomplete.recv().await {
            incomplete_events.push(event);
        }
        assert!(matches!(
            incomplete_events.last().unwrap().event,
            GenerationEventKind::Interrupted
        ));

        let mut throttled = provider
            .stream_chat(
                ProviderConnection::from_input(crate::catalog::ConnectionInput {
                    name: "Throttled".into(),
                    base_url: format!("http://{address}/v1"),
                    models_url: None,
                    api_key_env: None,
                    api_key: None,
                    clear_credentials: false,
                    clear_models_url: false,
                    send_opencode_session: None,
                })
                .unwrap(),
                ChatRequest::new(
                    "throttle".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("rate limit"),
                        ..Default::default()
                    }],
                    None,
                ),
                "run-local-3".into(),
                "conversation-test".into(),
            )
            .unwrap();
        assert!(
            matches!(throttled.recv().await.unwrap().event, GenerationEventKind::Failed { ref code, .. } if code == "provider_rate_limited")
        );

        for (model, expected_code) in [
            ("unauthorized", "provider_unauthorized"),
            ("forbidden", "provider_forbidden"),
            ("bad-request", "provider_error"),
            ("upstream-error", "provider_error_5xx"),
        ] {
            let mut failed = provider
                .stream_chat(
                    ProviderConnection::from_input(crate::catalog::ConnectionInput {
                        name: format!("Status {model}"),
                        base_url: format!("http://{address}/v1"),
                        models_url: None,
                        api_key_env: None,
                        api_key: None,
                        clear_credentials: false,
                        clear_models_url: false,
                        send_opencode_session: None,
                    })
                    .unwrap(),
                    ChatRequest::new(
                        model.into(),
                        vec![ChatMessage {
                            role: "user".into(),
                            content: serde_json::json!("failure"),
                            ..Default::default()
                        }],
                        None,
                    ),
                    format!("run-{model}"),
                    "conversation-test".into(),
                )
                .unwrap();
            assert!(
                matches!(failed.recv().await.unwrap().event, GenerationEventKind::Failed { ref code, .. } if code == expected_code)
            );
        }

        let mut timeout_connection =
            ProviderConnection::from_input(crate::catalog::ConnectionInput {
                name: "Timeout".into(),
                base_url: format!("http://{address}/v1"),
                models_url: None,
                api_key_env: None,
                api_key: None,
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .unwrap();
        timeout_connection.timeout_seconds = 1;
        let mut timed_out = provider
            .stream_chat(
                timeout_connection,
                ChatRequest::new(
                    "timeout".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("timeout"),
                        ..Default::default()
                    }],
                    None,
                ),
                "run-timeout".into(),
                "conversation-test".into(),
            )
            .unwrap();
        assert!(matches!(
            timed_out.recv().await.unwrap().event,
            GenerationEventKind::Failed { ref code, .. } if code == "provider_timeout"
        ));

        let missing_secret = ProviderConnection::from_input(crate::catalog::ConnectionInput {
            name: "Secret not set".into(),
            base_url: format!("http://{address}/v1"),
            models_url: None,
            api_key_env: Some("EGGUI_TEST_KEY_SHOULD_NOT_EXIST_7C2E".into()),
            api_key: None,
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: None,
        })
        .unwrap();
        assert_eq!(
            provider.list_models(&missing_secret).await,
            Err(ProviderError::MissingSecret)
        );
        server.abort();
    }

    fn mock_connection(address: SocketAddr, name: &str) -> ProviderConnection {
        ProviderConnection::from_input(crate::catalog::ConnectionInput {
            name: name.into(),
            base_url: format!("http://{address}/v1"),
            models_url: None,
            api_key_env: None,
            api_key: None,
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: None,
        })
        .unwrap()
    }
    static PROXY_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct RestoreProxyEnv(Vec<(&'static str, Option<std::ffi::OsString>)>);

    impl Drop for RestoreProxyEnv {
        fn drop(&mut self) {
            for (name, value) in self.0.drain(..) {
                unsafe {
                    if let Some(value) = value {
                        std::env::set_var(name, value);
                    } else {
                        std::env::remove_var(name);
                    }
                }
            }
        }
    }

    // The std mutex serializes process-wide proxy environment mutation across
    // tests, so it is intentionally held until the fixture restores the
    // variables after the awaited request. It guards no async data.
    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn ambient_proxy_variables_do_not_route_loopback_provider_requests() {
        use tokio::io::AsyncWriteExt as _;

        let _serial = PROXY_ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let names = [
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "http_proxy",
            "https_proxy",
            "NO_PROXY",
            "no_proxy",
        ];
        let restore = RestoreProxyEnv(
            names
                .iter()
                .map(|name| (*name, std::env::var_os(name)))
                .collect(),
        );
        let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_address = proxy_listener.local_addr().unwrap();
        let proxy_hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let proxy_hits_task = proxy_hits.clone();
        let proxy = tokio::spawn(async move {
            if let Ok((mut stream, _)) = proxy_listener.accept().await {
                proxy_hits_task.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = stream
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            }
        });
        let (provider_address, provider_server, _) = mock_provider().await;
        let proxy_url = format!("http://{proxy_address}");
        unsafe {
            std::env::set_var("HTTP_PROXY", &proxy_url);
            std::env::set_var("HTTPS_PROXY", &proxy_url);
            std::env::set_var("http_proxy", &proxy_url);
            std::env::set_var("https_proxy", &proxy_url);
            std::env::set_var("NO_PROXY", "");
            std::env::set_var("no_proxy", "");
        }

        let provider = OpenAiCompatible::default();
        let models = provider
            .list_models(&mock_connection(provider_address, "Direct fixture"))
            .await
            .unwrap();
        assert_eq!(
            models.first().map(|model| model.id.as_str()),
            Some("small-model")
        );
        assert_eq!(proxy_hits.load(std::sync::atomic::Ordering::SeqCst), 0);
        provider_server.abort();
        proxy.abort();
        drop(restore);
    }

    fn usage_events(received: &[GenerationEvent]) -> Vec<(Option<u64>, Option<u64>)> {
        received
            .iter()
            .filter_map(|event| match &event.event {
                GenerationEventKind::Usage {
                    input_tokens,
                    output_tokens,
                } => Some((*input_tokens, *output_tokens)),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn done_frame_accepts_trailing_whitespace_and_multiline_framing() {
        let (address, server, _seen) = mock_provider().await;
        let provider = OpenAiCompatible::default();
        let mut events = provider
            .stream_chat(
                mock_connection(address, "DONE variant"),
                ChatRequest::new(
                    "done-variant".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("say hello"),
                        ..Default::default()
                    }],
                    None,
                ),
                "run-done-variant".into(),
                "conversation-test".into(),
            )
            .unwrap();
        let mut received = Vec::new();
        while let Some(event) = events.recv().await {
            received.push(event);
        }
        assert_eq!(usage_events(&received), vec![(None, None)]);
        assert!(matches!(
            received.last().unwrap().event,
            GenerationEventKind::Completed { .. }
        ));
        assert_eq!(
            received
                .iter()
                .map(|event| event.sequence)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        server.abort();
    }

    #[tokio::test]
    async fn a_stream_without_a_usage_chunk_emits_one_empty_usage_event() {
        let (address, server, _seen) = mock_provider().await;
        let provider = OpenAiCompatible::default();
        let mut events = provider
            .stream_chat(
                mock_connection(address, "No usage"),
                ChatRequest::new(
                    "small-model".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("say hello"),
                        ..Default::default()
                    }],
                    None,
                ),
                "run-usage-none".into(),
                "conversation-test".into(),
            )
            .unwrap();
        let mut received = Vec::new();
        while let Some(event) = events.recv().await {
            received.push(event);
        }
        assert_eq!(
            usage_events(&received),
            vec![(None, None)],
            "a provider that omits usage yields exactly one empty Usage event"
        );
        assert!(matches!(
            received.last().unwrap().event,
            GenerationEventKind::Completed { .. }
        ));
        assert_eq!(
            received
                .iter()
                .map(|event| event.sequence)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        server.abort();
    }

    #[tokio::test]
    async fn a_stream_with_a_usage_chunk_emits_exactly_one_reported_usage_event() {
        let (address, server, _seen) = mock_provider().await;
        let provider = OpenAiCompatible::default();
        let mut events = provider
            .stream_chat(
                mock_connection(address, "Reports usage"),
                ChatRequest::new(
                    "reporting".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("say hello"),
                        ..Default::default()
                    }],
                    None,
                ),
                "run-usage-provider".into(),
                "conversation-test".into(),
            )
            .unwrap();
        let mut received = Vec::new();
        while let Some(event) = events.recv().await {
            received.push(event);
        }
        assert_eq!(
            usage_events(&received),
            vec![(Some(7), Some(3))],
            "a reported Usage event is not duplicated"
        );
        assert!(matches!(
            received.last().unwrap().event,
            GenerationEventKind::Completed { .. }
        ));
        assert_eq!(
            received
                .iter()
                .map(|event| event.sequence)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        server.abort();
    }

    #[derive(Default)]
    struct Probe {
        catalog_hits: u32,
        default_model_hits: u32,
        catalog_session: Option<String>,
        chat_session: Option<String>,
        chat_user_agent: String,
        include_usage: bool,
        has_tools: bool,
        tool_choice: Option<String>,
    }

    async fn go_catalog(
        State(probe): State<std::sync::Arc<tokio::sync::Mutex<Probe>>>,
        headers: axum::http::HeaderMap,
    ) -> Json<Value> {
        let mut probe = probe.lock().await;
        probe.catalog_hits += 1;
        probe.catalog_session = headers
            .get("x-opencode-session")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Json(json!({"data":[{"id":"glm-5.3-flash"}]}))
    }

    async fn default_models(
        State(probe): State<std::sync::Arc<tokio::sync::Mutex<Probe>>>,
    ) -> Response {
        probe.lock().await.default_model_hits += 1;
        Response::builder().status(404).body(Body::empty()).unwrap()
    }

    fn sse(chunks: Vec<&'static [u8]>) -> Response {
        let chunks = futures_util::stream::iter(
            chunks
                .into_iter()
                .map(|chunk| Ok::<_, Infallible>(Bytes::from_static(chunk))),
        );
        Response::builder()
            .header(header::CONTENT_TYPE, "text/event-stream")
            .body(Body::from_stream(chunks))
            .unwrap()
    }

    async fn go_chat(
        State(probe): State<std::sync::Arc<tokio::sync::Mutex<Probe>>>,
        headers: axum::http::HeaderMap,
        Json(body): Json<Value>,
    ) -> Response {
        {
            let mut probe = probe.lock().await;
            probe.chat_session = headers
                .get("x-opencode-session")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            probe.chat_user_agent = headers
                .get(header::USER_AGENT)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .to_owned();
            probe.include_usage = body["stream_options"]["include_usage"]
                .as_bool()
                .unwrap_or(false);
            probe.has_tools = body.get("tools").is_some();
            probe.tool_choice = body
                .get("tool_choice")
                .and_then(|value| value.as_str())
                .map(str::to_owned);
        }
        match body["model"].as_str().unwrap_or("") {
            "unauthorized" => Response::builder().status(401).body(Body::empty()).unwrap(),
            "plain" => Response::builder()
                .status(200)
                .header(header::CONTENT_TYPE, "text/plain")
                .body(Body::from("not a stream"))
                .unwrap(),
            "truncated" => sse(vec![
                br#"data: {"choices":[{"delta":{"content":"partial"},"finish_reason":"stop"}]}"#,
                b"\n\n",
            ]),
            "toolish" => sse(vec![
                br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_fixture","type":"function","function":{"name":"web_search"}}]},"finish_reason":null}]}"#,
                b"\n\n",
                br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"query\":\"example\"}"}}]}}]}"#,
                b"\n\n",
                br#"data: {"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
                b"\n\n",
                b"data: [DONE]\n\n",
            ]),
            _ => sse(vec![
                br#"data: {"choices":[{"delta":{"content":"hel"}}]}"#,
                b"\n\n",
                br#"data: {"choices":[{"delta":{"content":"lo"},"finish_reason":"stop"}]}"#,
                b"\n\n",
                b"data: [DONE]\n\n",
            ]),
        }
    }

    #[tokio::test]
    async fn go_shaped_catalog_is_separate_from_chat_and_session_header_is_opt_in() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let probe = std::sync::Arc::new(tokio::sync::Mutex::new(Probe::default()));
        let app = Router::new()
            .route("/go/v1/models", get(go_catalog))
            .route("/openai/v1/models", get(default_models))
            .route("/openai/v1/chat/completions", post(go_chat))
            .with_state(probe.clone());
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let provider = OpenAiCompatible::default();
        let enabled = ProviderConnection::from_input(crate::catalog::ConnectionInput {
            name: "Go fixture".into(),
            base_url: format!("http://{address}/openai/v1"),
            models_url: Some(format!("http://{address}/go/v1/models")),
            api_key_env: None,
            api_key: Some("sk-fixture-not-a-real-go-key".into()),
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: Some(true),
        })
        .unwrap();
        assert_eq!(
            provider.list_models(&enabled).await.unwrap(),
            vec![ModelDescriptor {
                id: "glm-5.3-flash".into(),
                owned_by: None,
                input_modalities: None,
                capabilities: None,
                thinking: None
            }]
        );
        assert_eq!(probe.lock().await.catalog_hits, 1);
        assert_eq!(probe.lock().await.default_model_hits, 0);
        assert!(probe.lock().await.catalog_session.is_none());

        let mut events = provider
            .stream_chat(
                enabled,
                ChatRequest::new(
                    "glm-5.3-flash".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("hello"),
                        ..Default::default()
                    }],
                    None,
                ),
                "run-go-1".into(),
                "conv-go-session".into(),
            )
            .unwrap();
        let mut received = Vec::new();
        while let Some(event) = events.recv().await {
            received.push(event);
        }
        assert!(
            matches!(received[0].event, GenerationEventKind::TextDelta { ref text } if text == "hel")
        );
        assert!(
            matches!(received[1].event, GenerationEventKind::TextDelta { ref text } if text == "lo")
        );
        assert!(matches!(
            received.last().unwrap().event,
            GenerationEventKind::Completed { .. }
        ));
        {
            let probe = probe.lock().await;
            assert_eq!(probe.chat_session.as_deref(), Some("conv-go-session"));
            assert_eq!(probe.chat_user_agent, "EggUI/0.1");
            assert!(probe.include_usage);
            assert!(!probe.has_tools);
            assert!(probe.tool_choice.is_none());
        }

        let disabled = ProviderConnection::from_input(crate::catalog::ConnectionInput {
            name: "Go fixture off".into(),
            base_url: format!("http://{address}/openai/v1"),
            models_url: Some(format!("http://{address}/go/v1/models")),
            api_key_env: None,
            api_key: None,
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: Some(false),
        })
        .unwrap();
        let mut silent = provider
            .stream_chat(
                disabled.clone(),
                ChatRequest::new(
                    "glm-5.3-flash".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("hello"),
                        ..Default::default()
                    }],
                    None,
                ),
                "run-go-2".into(),
                "conv-should-stay-off".into(),
            )
            .unwrap();
        while silent.recv().await.is_some() {}
        assert!(probe.lock().await.chat_session.is_none());
        provider.list_models(&disabled).await.unwrap();
        assert!(probe.lock().await.catalog_session.is_none());

        let mut unauthorized = provider
            .stream_chat(
                disabled.clone(),
                ChatRequest::new(
                    "unauthorized".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("nope"),
                        ..Default::default()
                    }],
                    None,
                ),
                "run-go-401".into(),
                "conv-should-not-leak".into(),
            )
            .unwrap();
        let failed = unauthorized.recv().await.unwrap();
        match failed.event {
            GenerationEventKind::Failed { code, message } => {
                assert_eq!(code, "provider_unauthorized");
                assert!(!message.contains("conv-should-not-leak"));
                assert!(!message.contains("sk-fixture"));
            }
            other => panic!("expected unauthorized failure, got {other:?}"),
        }

        let mut plain = provider
            .stream_chat(
                disabled.clone(),
                ChatRequest::new(
                    "plain".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("nope"),
                        ..Default::default()
                    }],
                    None,
                ),
                "run-go-plain".into(),
                "conversation-test".into(),
            )
            .unwrap();
        assert!(matches!(
            plain.recv().await.unwrap().event,
            GenerationEventKind::Failed { ref code, .. } if code == "provider_malformed_response"
        ));

        let mut truncated = provider
            .stream_chat(
                disabled.clone(),
                ChatRequest::new(
                    "truncated".into(),
                    vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("partial"),
                        ..Default::default()
                    }],
                    None,
                ),
                "run-go-truncated".into(),
                "conversation-test".into(),
            )
            .unwrap();
        let mut truncated_events = Vec::new();
        while let Some(event) = truncated.recv().await {
            truncated_events.push(event);
        }
        assert!(matches!(
            truncated_events.last().unwrap().event,
            GenerationEventKind::Interrupted
        ));

        let tool_request = ChatRequest {
            model: "toolish".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: serde_json::json!("tools"),
                ..Default::default()
            }],
            temperature: None,
            tools: Some(vec![ToolDefinition {
                tool_type: "function".into(),
                function: ToolFunctionDefinition {
                    name: "web_search".into(),
                    description: "Search the web.".into(),
                    parameters: json!({"type":"object","properties":{"query":{"type":"string"}},"required":["query"]}),
                },
            }]),
            tool_choice: None,
            next_sequence: None,
            reasoning_effort: None,
            retry_transient_failures: false,
        };
        let mut toolish = provider
            .stream_chat(
                disabled.clone(),
                tool_request,
                "run-go-tools".into(),
                "conversation-test".into(),
            )
            .unwrap();
        let mut tool_events = Vec::new();
        while let Some(event) = toolish.recv().await {
            tool_events.push(event);
        }
        assert!(
            tool_events
                .iter()
                .all(|event| !matches!(event.event, GenerationEventKind::TextDelta { .. }))
        );
        match &tool_events.last().unwrap().event {
            GenerationEventKind::ToolCallsReady { calls } => {
                assert_eq!(calls.len(), 1);
                assert_eq!(calls[0].id, "call_fixture");
                assert_eq!(calls[0].name, "web_search");
                assert_eq!(calls[0].arguments, "{\"query\":\"example\"}");
            }
            other => panic!("expected tool_calls_ready, got {other:?}"),
        }
        {
            let probe = probe.lock().await;
            assert!(probe.has_tools);
            assert_eq!(probe.tool_choice.as_deref(), Some("auto"));
        }

        let mut finalization = provider
            .stream_chat(
                disabled,
                ChatRequest {
                    model: "glm-5.3-flash".into(),
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("answer now"),
                        ..Default::default()
                    }],
                    temperature: None,
                    tools: None,
                    tool_choice: Some("none".into()),
                    next_sequence: None,
                    reasoning_effort: None,
                    retry_transient_failures: false,
                },
                "run-go-finalize".into(),
                "conversation-test".into(),
            )
            .unwrap();
        while finalization.recv().await.is_some() {}
        {
            let probe = probe.lock().await;
            assert!(!probe.has_tools);
            assert_eq!(probe.tool_choice.as_deref(), Some("none"));
        }
        server.abort();
    }
}
