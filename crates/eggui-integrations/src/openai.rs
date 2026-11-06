use std::env;

use eggfetch_core::{Client, Timeout};
use eggui_core::{GENERATION_EVENT_VERSION, GenerationEvent, GenerationEventKind};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::{
    catalog::ProviderConnection,
    sse::{SseDecoder, SseError},
};

const MAX_CHAT_REQUEST_BYTES: usize = 1024 * 1024;
const EVENT_CHANNEL_CAPACITY: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelDescriptor {
    pub id: String,
    pub owned_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    pub role: String,
    pub content: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub temperature: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    InvalidProfile,
    MissingSecret,
    Unauthorized,
    Forbidden,
    RateLimited,
    Upstream { status: u16 },
    Timeout,
    Transport,
    ResponseTooLarge,
    MalformedResponse,
}

impl ProviderError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidProfile => "invalid_connection",
            Self::MissingSecret => "missing_secret",
            Self::Unauthorized => "provider_unauthorized",
            Self::Forbidden => "provider_forbidden",
            Self::RateLimited => "provider_rate_limited",
            Self::Upstream { .. } => "provider_error",
            Self::Timeout => "provider_timeout",
            Self::Transport => "provider_unreachable",
            Self::ResponseTooLarge => "provider_response_too_large",
            Self::MalformedResponse => "provider_malformed_response",
        }
    }

    pub fn user_message(&self) -> String {
        match self {
            Self::InvalidProfile => "Check the connection URL and settings.".into(),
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
        let client = Client::builder()
            .timeout(Timeout::from_secs(60))
            .follow_redirects(false)
            .automatic_decompression(false)
            .retry_canceled_requests(false)
            .user_agent("EggUI/0.1")
            .build();
        Self { client }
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
}

#[derive(Debug, Serialize)]
struct WireChatRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
    stream_options: StreamOptions,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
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
                Ok(ModelDescriptor {
                    id: model.id,
                    owned_by: model.owned_by.filter(|value| value.len() <= 256),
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
    let payload = WireChatRequest {
        model: &request.model,
        messages: &request.messages,
        stream: true,
        stream_options: StreamOptions {
            include_usage: true,
        },
        temperature: request.temperature,
    };
    let request_builder = match client.post(endpoint.as_str()) {
        Ok(builder) => builder
            .header("Accept", "text/event-stream")
            .header("Content-Type", "application/json")
            .timeout(Timeout::from_secs(connection.timeout_seconds))
            .json(&payload),
        Err(_) => {
            send_terminal(&sender, &run_id, 1, failed(ProviderError::InvalidProfile)).await;
            return;
        }
    };
    let mut builder = match request_builder {
        Ok(builder) => builder,
        Err(_) => {
            send_terminal(&sender, &run_id, 1, failed(ProviderError::InvalidProfile)).await;
            return;
        }
    };
    if let Some(secret) = secret_value {
        builder = builder.header("Authorization", &format!("Bearer {secret}"));
    }
    if connection.send_opencode_session
        && let Some(session) = session_header_value(&conversation_id)
    {
        builder = builder.header("x-opencode-session", session);
    }
    let send = builder.send();
    let mut response = tokio::select! {
        _ = sender.closed() => return,
        result = send => match result {
            Ok(response) => response,
            Err(error) => { send_terminal(&sender, &run_id, 1, failed(classify_transport(error))).await; return; }
        }
    };
    if let Err(error) = check_status(response.status().as_u16()) {
        send_terminal(&sender, &run_id, 1, failed(error)).await;
        return;
    }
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
    let mut sequence = 1_u64;
    let mut finish_reason = None;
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
            if frame.data == "[DONE]" {
                send_terminal(
                    &sender,
                    &run_id,
                    sequence,
                    GenerationEventKind::Completed { finish_reason },
                )
                .await;
                return;
            }
            match parse_chat_frame(&frame.data) {
                Ok(parsed) => {
                    for event in parsed.events {
                        if !send_event(&sender, &run_id, &mut sequence, event).await {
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
    send_terminal(&sender, &run_id, sequence, GenerationEventKind::Interrupted).await;
}

#[derive(Default)]
struct ParsedFrame {
    events: Vec<GenerationEventKind>,
    finish_reason: Option<String>,
}

fn parse_chat_frame(data: &str) -> Result<ParsedFrame, ProviderError> {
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
        }
    }
    Ok(parsed)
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

fn secret(connection: &ProviderConnection) -> Result<Option<String>, ProviderError> {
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

fn classify_transport(error: impl std::fmt::Display) -> ProviderError {
    if error.to_string().to_ascii_lowercase().contains("timeout") {
        ProviderError::Timeout
    } else {
        ProviderError::Transport
    }
}

fn check_status(status: u16) -> Result<(), ProviderError> {
    match status {
        200..=299 => Ok(()),
        401 => Err(ProviderError::Unauthorized),
        403 => Err(ProviderError::Forbidden),
        429 => Err(ProviderError::RateLimited),
        status => Err(ProviderError::Upstream { status }),
    }
}

async fn read_bounded(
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
    if request.model.trim().is_empty()
        || request.model.len() > 512
        || request.messages.is_empty()
        || request.messages.len() > 256
    {
        return Err(ProviderError::InvalidProfile);
    }
    if request
        .temperature
        .is_some_and(|value| !value.is_finite() || !(0.0..=2.0).contains(&value))
    {
        return Err(ProviderError::InvalidProfile);
    }
    if request
        .messages
        .iter()
        .any(|message| !matches!(message.role.as_str(), "system" | "user" | "assistant"))
    {
        return Err(ProviderError::InvalidProfile);
    }
    let bytes = serde_json::to_vec(request).map_err(|_| ProviderError::InvalidProfile)?;
    if bytes.len() > MAX_CHAT_REQUEST_BYTES {
        return Err(ProviderError::InvalidProfile);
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
        if model == "timeout" {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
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
                owned_by: Some("test".into())
            }]
        );

        let mut events = provider
            .stream_chat(
                connection,
                ChatRequest {
                    model: "small-model".into(),
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("say hello"),
                    }],
                    temperature: Some(0.4),
                },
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
        assert!(matches!(
            received[1].event,
            GenerationEventKind::Completed { .. }
        ));
        assert_eq!(
            received
                .iter()
                .map(|event| event.sequence)
                .collect::<Vec<_>>(),
            vec![1, 2]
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
                ChatRequest {
                    model: "truncated".into(),
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("partial"),
                    }],
                    temperature: None,
                },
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
                ChatRequest {
                    model: "throttle".into(),
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("rate limit"),
                    }],
                    temperature: None,
                },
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
            ("upstream-error", "provider_error"),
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
                    ChatRequest {
                        model: model.into(),
                        messages: vec![ChatMessage {
                            role: "user".into(),
                            content: serde_json::json!("failure"),
                        }],
                        temperature: None,
                    },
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
                ChatRequest {
                    model: "timeout".into(),
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("timeout"),
                    }],
                    temperature: None,
                },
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

    #[derive(Default)]
    struct Probe {
        catalog_hits: u32,
        default_model_hits: u32,
        catalog_session: Option<String>,
        chat_session: Option<String>,
        chat_user_agent: String,
        include_usage: bool,
        has_tools: bool,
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
                br#"data: {"choices":[{"delta":{"tool_calls":[{"function":{"arguments":"secret"}}]}}]}"#,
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
                owned_by: None
            }]
        );
        assert_eq!(probe.lock().await.catalog_hits, 1);
        assert_eq!(probe.lock().await.default_model_hits, 0);
        assert!(probe.lock().await.catalog_session.is_none());

        let mut events = provider
            .stream_chat(
                enabled,
                ChatRequest {
                    model: "glm-5.3-flash".into(),
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("hello"),
                    }],
                    temperature: None,
                },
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
                ChatRequest {
                    model: "glm-5.3-flash".into(),
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("hello"),
                    }],
                    temperature: None,
                },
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
                ChatRequest {
                    model: "unauthorized".into(),
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("nope"),
                    }],
                    temperature: None,
                },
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
                ChatRequest {
                    model: "plain".into(),
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("nope"),
                    }],
                    temperature: None,
                },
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
                ChatRequest {
                    model: "truncated".into(),
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("partial"),
                    }],
                    temperature: None,
                },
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

        let mut toolish = provider
            .stream_chat(
                disabled,
                ChatRequest {
                    model: "toolish".into(),
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: serde_json::json!("tools"),
                    }],
                    temperature: None,
                },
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
        assert!(matches!(
            tool_events.last().unwrap().event,
            GenerationEventKind::Completed { .. }
        ));
        server.abort();
    }
}
