//! Memory M003 ephemeral incognito chat.
//!
//! Sessions live only in process memory. No store, attachment, draft, FTS,
//! memory, summary, job or export/backup path is touched. Process exit, TTL
//! expiry or explicit deletion discards everything.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use eggui_core::{GenerationEvent, GenerationEventKind};
use eggui_integrations::{
    ProviderManager,
    openai::{ChatMessage, ChatRequest},
};
use uuid::Uuid;

pub(crate) const MAX_SESSIONS: usize = 8;
const MAX_ACTIVE_RUNS: usize = 4;
const MAX_INPUT_BYTES: usize = 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_EVENT_BYTES: usize = 128 * 1024;
const MAX_EVENTS: usize = 2_000;
const MAX_CONTEXT_BYTES: usize = 64 * 1024;
const IDLE_TTL_MS: i64 = 30 * 60 * 1000;
const ABSOLUTE_TTL_MS: i64 = 4 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IncognitoLimits {
    pub max_sessions: usize,
    pub max_input_bytes: usize,
    pub max_output_bytes: usize,
    pub idle_ttl_ms: i64,
    pub absolute_ttl_ms: i64,
}

pub(crate) const LIMITS: IncognitoLimits = IncognitoLimits {
    max_sessions: MAX_SESSIONS,
    max_input_bytes: MAX_INPUT_BYTES,
    max_output_bytes: MAX_OUTPUT_BYTES,
    idle_ttl_ms: IDLE_TTL_MS,
    absolute_ttl_ms: ABSOLUTE_TTL_MS,
};

struct Message {
    role: &'static str,
    text: String,
}

struct Run {
    id: String,
    sequence: u64,
    events: Vec<GenerationEvent>,
    text: String,
    terminal: bool,
    cancel: tokio::sync::watch::Sender<bool>,
}

struct Session {
    created_at_ms: i64,
    last_activity_ms: i64,
    messages: Vec<Message>,
    run: Option<Run>,
    active: bool,
}

#[derive(Clone)]
pub(crate) struct IncognitoRegistry {
    sessions: Arc<Mutex<HashMap<String, Session>>>,
}

#[derive(Debug)]
pub(crate) struct CreatedSession {
    pub id: String,
    pub expires_at_ms: i64,
}

#[derive(Debug)]
pub(crate) struct StartedIncognitoRun {
    pub run_id: String,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

fn is_terminal(event: &GenerationEventKind) -> bool {
    matches!(
        event,
        GenerationEventKind::Completed { .. }
            | GenerationEventKind::Cancelled
            | GenerationEventKind::Failed { .. }
            | GenerationEventKind::Interrupted
    )
}

impl Default for IncognitoRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl IncognitoRegistry {
    pub(crate) fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub(crate) fn create(&self) -> Result<CreatedSession, &'static str> {
        let now = now_ms();
        let mut sessions = self.sessions.lock().expect("incognito registry poisoned");
        sessions.retain(|_, session| !expired_at(session, now));
        if sessions.len() >= MAX_SESSIONS {
            return Err("too_many_sessions");
        }
        let id = Uuid::new_v4().to_string();
        sessions.insert(
            id.clone(),
            Session {
                created_at_ms: now,
                last_activity_ms: now,
                messages: Vec::new(),
                run: None,
                active: false,
            },
        );
        Ok(CreatedSession {
            id,
            expires_at_ms: now + IDLE_TTL_MS,
        })
    }

    pub(crate) fn exists(&self, id: &str) -> bool {
        let now = now_ms();
        let mut sessions = self.sessions.lock().expect("incognito registry poisoned");
        if let Some(session) = sessions.get(id)
            && expired_at(session, now)
        {
            if let Some(session) = sessions.remove(id)
                && let Some(run) = session.run
            {
                let _ = run.cancel.send(true);
            }
            return false;
        }
        if let Some(session) = sessions.get_mut(id) {
            session.last_activity_ms = now;
        }
        sessions.contains_key(id)
    }

    pub(crate) fn delete(&self, id: &str) -> bool {
        let removed = self
            .sessions
            .lock()
            .expect("incognito registry poisoned")
            .remove(id);
        if let Some(session) = removed {
            if let Some(run) = session.run {
                let _ = run.cancel.send(true);
            }
            true
        } else {
            false
        }
    }

    pub(crate) fn cancel(&self, id: &str) -> bool {
        let mut sessions = self.sessions.lock().expect("incognito registry poisoned");
        let Some(session) = sessions.get_mut(id) else {
            return false;
        };
        session.last_activity_ms = now_ms();
        if let Some(run) = session.run.as_ref() {
            let _ = run.cancel.send(true);
            true
        } else {
            false
        }
    }

    pub(crate) fn events_after(
        &self,
        id: &str,
        after: u64,
    ) -> Option<(Vec<GenerationEvent>, bool)> {
        let now = now_ms();
        let mut sessions = self.sessions.lock().expect("incognito registry poisoned");
        let session = sessions.get_mut(id)?;
        if expired_at(session, now) {
            sessions.remove(id);
            return None;
        }
        session.last_activity_ms = now;
        let run = session.run.as_ref()?;
        Some((
            run.events
                .iter()
                .filter(|event| event.sequence > after)
                .cloned()
                .collect(),
            run.terminal,
        ))
    }

    pub(crate) fn cleanup_expired(&self) {
        let now = now_ms();
        let mut sessions = self.sessions.lock().expect("incognito registry poisoned");
        let expired = sessions
            .iter()
            .filter(|(_, session)| expired_at(session, now))
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in expired {
            if let Some(session) = sessions.remove(&id)
                && let Some(run) = session.run
            {
                let _ = run.cancel.send(true);
            }
        }
    }

    #[cfg(test)]
    fn expire_for_test(&self, id: &str) {
        if let Some(session) = self
            .sessions
            .lock()
            .expect("incognito registry poisoned")
            .get_mut(id)
        {
            session.last_activity_ms = 0;
        }
    }

    pub(crate) async fn start_run(
        &self,
        providers: ProviderManager,
        id: &str,
        prompt: String,
        model_connection_id: String,
        model_id: String,
    ) -> Result<StartedIncognitoRun, &'static str> {
        if prompt.trim().is_empty() || prompt.len() > MAX_INPUT_BYTES {
            return Err("invalid_prompt");
        }
        if model_connection_id.is_empty()
            || model_connection_id.len() > 128
            || model_id.trim().is_empty()
            || model_id.len() > 512
        {
            return Err("invalid_model");
        }
        let now = now_ms();
        let mut sessions = self.sessions.lock().expect("incognito registry poisoned");
        if sessions
            .get(id)
            .is_some_and(|session| expired_at(session, now))
        {
            sessions.remove(id);
            return Err("session_not_found");
        }
        let active_runs = sessions.values().filter(|session| session.active).count();
        let Some(session) = sessions.get_mut(id) else {
            return Err("session_not_found");
        };
        if session.active {
            return Err("run_in_progress");
        }
        if active_runs >= MAX_ACTIVE_RUNS {
            return Err("too_many_runs");
        }
        session.messages.push(Message {
            role: "user",
            text: prompt.clone(),
        });
        let messages = provider_messages(&session.messages);
        let run_id = Uuid::new_v4().to_string();
        let (cancel, cancel_rx) = tokio::sync::watch::channel(false);
        session.run = Some(Run {
            id: run_id.clone(),
            sequence: 0,
            events: Vec::new(),
            text: String::new(),
            terminal: false,
            cancel,
        });
        session.active = true;
        session.last_activity_ms = now;
        drop(sessions);

        let registry = self.clone();
        let session_id = id.to_owned();
        let run_id_task = run_id.clone();
        tokio::spawn(async move {
            ephemeral_provider_run(
                registry,
                providers,
                session_id,
                run_id_task,
                messages,
                model_connection_id,
                model_id,
                cancel_rx,
            )
            .await;
        });
        Ok(StartedIncognitoRun { run_id })
    }
}

pub(crate) fn spawn_cleanup(registry: IncognitoRegistry) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            registry.cleanup_expired();
        }
    });
}

fn expired_at(session: &Session, now: i64) -> bool {
    now.saturating_sub(session.last_activity_ms) > IDLE_TTL_MS
        || now.saturating_sub(session.created_at_ms) > ABSOLUTE_TTL_MS
}

fn truncate_to_bytes(value: &str, limit: usize) -> &str {
    if value.len() <= limit {
        return value;
    }
    let mut end = limit;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

fn provider_messages(messages: &[Message]) -> Vec<ChatMessage> {
    let mut budget = MAX_CONTEXT_BYTES;
    let mut selected = Vec::new();
    for message in messages.iter().rev() {
        let text = if message.text.len() <= budget {
            message.text.clone()
        } else if selected.is_empty() {
            truncate_to_bytes(&message.text, budget).to_owned()
        } else {
            break;
        };
        budget = budget.saturating_sub(text.len());
        selected.push(ChatMessage {
            role: message.role.into(),
            content: serde_json::Value::String(text),
            ..Default::default()
        });
        if budget == 0 {
            break;
        }
    }
    selected.reverse();
    selected
}

fn append_event(
    registry: &IncognitoRegistry,
    session_id: &str,
    run_id: &str,
    kind: GenerationEventKind,
) {
    let mut sessions = registry
        .sessions
        .lock()
        .expect("incognito registry poisoned");
    let Some(session) = sessions.get_mut(session_id) else {
        return;
    };
    let mut completed_text = None;
    {
        let Some(run) = session.run.as_mut() else {
            return;
        };
        if run.id != run_id || run.terminal {
            return;
        }
        if run.events.len() >= MAX_EVENTS {
            let sequence = run.sequence + 1;
            run.sequence = sequence;
            run.terminal = true;
            session.active = false;
            run.events.push(GenerationEvent {
                version: eggui_core::GENERATION_EVENT_VERSION,
                run_id: run_id.to_owned(),
                sequence,
                event: GenerationEventKind::Failed {
                    code: "incognito_event_limit".into(),
                    message: "The incognito response exceeded its event limit.".into(),
                },
            });
            return;
        }
        if let GenerationEventKind::TextDelta { text } = &kind {
            run.text.push_str(text);
        }
        let sequence = run.sequence + 1;
        let event = GenerationEvent {
            version: eggui_core::GENERATION_EVENT_VERSION,
            run_id: run_id.to_owned(),
            sequence,
            event: kind,
        };
        let Ok(encoded) = serde_json::to_vec(&event) else {
            return;
        };
        if encoded.len() > MAX_EVENT_BYTES {
            run.sequence = sequence;
            run.terminal = true;
            session.active = false;
            run.events.push(GenerationEvent {
                version: eggui_core::GENERATION_EVENT_VERSION,
                run_id: run_id.to_owned(),
                sequence,
                event: GenerationEventKind::Failed {
                    code: "incognito_event_too_large".into(),
                    message: "The incognito response produced an oversized event.".into(),
                },
            });
            return;
        }
        if matches!(event.event, GenerationEventKind::Completed { .. }) {
            completed_text = Some(run.text.clone());
        }
        if is_terminal(&event.event) {
            run.terminal = true;
            session.active = false;
        }
        run.sequence = sequence;
        run.events.push(event);
    }
    if let Some(text) = completed_text
        && !text.is_empty()
    {
        session.messages.push(Message {
            role: "assistant",
            text,
        });
    }
}

#[allow(clippy::too_many_arguments)]
async fn ephemeral_provider_run(
    registry: IncognitoRegistry,
    providers: ProviderManager,
    session_id: String,
    run_id: String,
    messages: Vec<ChatMessage>,
    model_connection_id: String,
    model_id: String,
    mut cancel: tokio::sync::watch::Receiver<bool>,
) {
    let Some(connection) = providers.connection(&model_connection_id).await else {
        append_event(
            &registry,
            &session_id,
            &run_id,
            GenerationEventKind::Failed {
                code: "connection_not_found".into(),
                message: "The provider connection for this run is no longer available.".into(),
            },
        );
        return;
    };
    let request = ChatRequest::new(model_id, messages, None);
    let mut receiver = match providers.backend.stream_chat(
        connection,
        request,
        run_id.clone(),
        "incognito".to_owned(),
    ) {
        Ok(receiver) => receiver,
        Err(error) => {
            append_event(
                &registry,
                &session_id,
                &run_id,
                GenerationEventKind::Failed {
                    code: error.code().into(),
                    message: error.user_message(),
                },
            );
            return;
        }
    };
    let mut output_bytes = 0usize;
    loop {
        tokio::select! {
            _ = cancel.changed() => {
                if *cancel.borrow() {
                    append_event(&registry, &session_id, &run_id, GenerationEventKind::Cancelled);
                    return;
                }
            }
            event = receiver.recv() => {
                let Some(event) = event else {
                    append_event(
                        &registry,
                        &session_id,
                        &run_id,
                        GenerationEventKind::Interrupted,
                    );
                    return;
                };
                match &event.event {
                    GenerationEventKind::TextDelta { text }
                    | GenerationEventKind::ReasoningDelta { text } => {
                        output_bytes = output_bytes.saturating_add(text.len());
                        if output_bytes > MAX_OUTPUT_BYTES {
                            append_event(
                                &registry,
                                &session_id,
                                &run_id,
                                GenerationEventKind::Failed {
                                    code: "generation_output_too_large".into(),
                                    message: "The generated response exceeded EggUI's output limit.".into(),
                                },
                            );
                            return;
                        }
                    }
                    GenerationEventKind::ToolCallsReady { .. } => {
                        append_event(
                            &registry,
                            &session_id,
                            &run_id,
                            GenerationEventKind::Failed {
                                code: "incognito_tools_unavailable".into(),
                                message: "Incognito chat does not support model tools.".into(),
                            },
                        );
                        return;
                    }
                    _ => {}
                }
                let terminal = is_terminal(&event.event);
                append_event(&registry, &session_id, &run_id, event.event);
                if terminal {
                    return;
                }
            }
        }
    }
}

pub(crate) fn sse_stream(
    registry: IncognitoRegistry,
    session_id: String,
    after: u64,
) -> impl futures_util::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    futures_util::stream::unfold(
        (registry, session_id, after, false),
        |(registry, session_id, cursor, done)| async move {
            if done {
                return None;
            }
            let Some((events, terminal)) = registry.events_after(&session_id, cursor) else {
                return Some((
                    Err(std::io::Error::other("incognito session unavailable")),
                    (registry, session_id, cursor, true),
                ));
            };
            if let Some(event) = events.first() {
                let data = serde_json::to_string(event).unwrap_or_default();
                let more = events.len() > 1;
                return Some((
                    Ok::<_, std::io::Error>(bytes::Bytes::from(format!(
                        "id: {}\ndata: {}\n\n",
                        event.sequence, data
                    ))),
                    (registry, session_id, event.sequence, terminal && !more),
                ));
            }
            if terminal {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
            Some((
                Ok(bytes::Bytes::new()),
                (registry, session_id, cursor, false),
            ))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_are_bounded_isolated_and_expire_without_persistence() {
        let registry = IncognitoRegistry::new();
        let first = registry.create().unwrap();
        let second = registry.create().unwrap();
        assert_ne!(first.id, second.id);
        assert!(registry.exists(&first.id));
        assert!(registry.delete(&second.id));
        assert!(!registry.exists(&second.id));
        registry.expire_for_test(&first.id);
        assert!(!registry.exists(&first.id));

        for _ in 0..MAX_SESSIONS {
            registry.create().unwrap();
        }
        assert_eq!(registry.create().unwrap_err(), "too_many_sessions");
    }

    #[test]
    fn context_is_bounded_and_contains_only_chat_text() {
        let messages = (0..40)
            .map(|index| Message {
                role: if index % 2 == 0 { "user" } else { "assistant" },
                text: format!("message {index} {}", "x".repeat(4_000)),
            })
            .collect::<Vec<_>>();
        let provider = provider_messages(&messages);
        let bytes = provider
            .iter()
            .map(|message| message.content.as_str().map(str::len).unwrap_or(0))
            .sum::<usize>();
        assert!(bytes <= MAX_CONTEXT_BYTES);
        assert!(
            provider
                .iter()
                .all(|message| { message.role == "user" || message.role == "assistant" })
        );
        assert!(
            provider
                .iter()
                .filter_map(|message| message.content.as_str())
                .all(|text| !text.contains("OWNER MEMORY"))
        );
    }

    use std::future::Future;
    use std::pin::Pin;

    use eggui_integrations::{
        ModelBackend,
        catalog::{ConnectionInput, ProviderConnection},
        openai::{ChatRequest, ModelDescriptor, ProviderError},
    };

    struct CaptureBackend {
        requests: Arc<Mutex<Vec<ChatRequest>>>,
        delay: Duration,
    }

    impl ModelBackend for CaptureBackend {
        fn list_models<'a>(
            &'a self,
            _connection: &'a ProviderConnection,
        ) -> Pin<Box<dyn Future<Output = Result<Vec<ModelDescriptor>, ProviderError>> + Send + 'a>>
        {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn stream_chat(
            &self,
            _connection: ProviderConnection,
            request: ChatRequest,
            run_id: String,
            _conversation_id: String,
        ) -> Result<tokio::sync::mpsc::Receiver<GenerationEvent>, ProviderError> {
            self.requests.lock().unwrap().push(request);
            let (sender, receiver) = tokio::sync::mpsc::channel(4);
            let delay = self.delay;
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                for (sequence, event) in [
                    GenerationEventKind::TextDelta {
                        text: "ephemeral hello".into(),
                    },
                    GenerationEventKind::Completed {
                        finish_reason: None,
                        final_text: None,
                        research_paper: None,
                        gaps: vec![],
                    },
                ]
                .into_iter()
                .enumerate()
                {
                    let _ = sender
                        .send(GenerationEvent {
                            version: eggui_core::GENERATION_EVENT_VERSION,
                            run_id: run_id.clone(),
                            sequence: sequence as u64 + 1,
                            event,
                        })
                        .await;
                }
            });
            Ok(receiver)
        }
    }

    async fn mock_providers(
        directory: &tempfile::TempDir,
        delay: Duration,
    ) -> (ProviderManager, Arc<Mutex<Vec<ChatRequest>>>, String) {
        let catalog = ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .unwrap();
        let connection = catalog
            .create(ConnectionInput {
                name: "Mock".into(),
                base_url: "http://127.0.0.1:1/v1".into(),
                models_url: None,
                api_key_env: None,
                api_key: None,
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .await
            .unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        (
            ProviderManager {
                catalog: catalog.catalog,
                backend: Arc::new(CaptureBackend {
                    requests: requests.clone(),
                    delay,
                }),
            },
            requests,
            connection.id,
        )
    }

    async fn wait_terminal(registry: &IncognitoRegistry, session_id: &str) {
        for _ in 0..100 {
            if let Some((events, terminal)) = registry.events_after(session_id, 0)
                && terminal
                && !events.is_empty()
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("incognito run did not finish");
    }

    #[tokio::test]
    async fn incognito_prompts_contain_only_ephemeral_chat_text() {
        let directory = tempfile::tempdir().unwrap();
        let (providers, requests, connection_id) =
            mock_providers(&directory, Duration::from_millis(5)).await;
        let registry = IncognitoRegistry::new();
        let session = registry.create().unwrap();
        registry
            .start_run(
                providers.clone(),
                &session.id,
                "Remember this in incognito only.".into(),
                connection_id.clone(),
                "model".into(),
            )
            .await
            .unwrap();
        wait_terminal(&registry, &session.id).await;
        let events = registry.events_after(&session.id, 0).unwrap().0;
        assert!(events.iter().any(|event| matches!(
            &event.event,
            GenerationEventKind::TextDelta { text } if text == "ephemeral hello"
        )));

        registry
            .start_run(
                providers,
                &session.id,
                "Second incognito turn.".into(),
                connection_id,
                "model".into(),
            )
            .await
            .unwrap();
        wait_terminal(&registry, &session.id).await;
        let captured = requests.lock().unwrap();
        let second = captured.last().unwrap();
        assert_eq!(second.messages.len(), 3);
        assert_eq!(second.messages[0].role, "user");
        assert_eq!(second.messages[1].role, "assistant");
        assert_eq!(second.messages[2].role, "user");
        for message in &second.messages {
            let text = message.content.as_str().unwrap_or_default();
            assert!(!text.contains("OWNER MEMORY"));
            assert!(!text.contains("CONVERSATION INSTRUCTIONS"));
            assert!(!text.contains("PROJECT"));
        }
    }

    #[tokio::test]
    async fn one_active_run_per_session_and_cancel_is_idempotent() {
        let directory = tempfile::tempdir().unwrap();
        let (providers, _requests, connection_id) =
            mock_providers(&directory, Duration::from_millis(300)).await;
        let registry = IncognitoRegistry::new();
        let session = registry.create().unwrap();
        registry
            .start_run(
                providers.clone(),
                &session.id,
                "First.".into(),
                connection_id.clone(),
                "model".into(),
            )
            .await
            .unwrap();
        assert_eq!(
            registry
                .start_run(
                    providers,
                    &session.id,
                    "Second.".into(),
                    connection_id,
                    "model".into()
                )
                .await
                .unwrap_err(),
            "run_in_progress"
        );
        assert!(registry.cancel(&session.id));
        wait_terminal(&registry, &session.id).await;
        let events = registry.events_after(&session.id, 0).unwrap().0;
        assert!(
            events
                .iter()
                .any(|event| matches!(event.event, GenerationEventKind::Cancelled))
        );
        assert!(!registry.exists("not-a-session"));
    }
}
