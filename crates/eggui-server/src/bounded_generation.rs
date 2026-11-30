//! One bounded, non-tool provider request for the M010 search worker.
//!
//! The worker's planner, assessor, and synthesizer calls use this helper so
//! they never append generation events to the main run, never expose a tool
//! surface, and always stop on cancellation, timeout, or an oversized
//! response. Only timing, token counts, and an error category are logged; the
//! prompt text is never logged.

use std::time::{Duration, Instant};

use eggui_core::{GenerationEvent, GenerationEventKind, RunRecord};
use eggui_integrations::openai::{ChatMessage, ChatRequest};
use tokio::sync::{mpsc, watch};

use crate::AppState;

#[derive(Debug, Clone)]
pub struct BoundedRequest {
    pub model_connection_id: String,
    pub model_id: String,
    pub messages: Vec<ChatMessage>,
    pub max_chars: usize,
    pub timeout: Duration,
    pub temperature: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundedText {
    pub text: String,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

/// Failure categories for one bounded provider call. They are safe to log and
/// to surface as a bounded warning; they never include prompt or page text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundedError {
    Cancelled,
    Timeout,
    Oversized,
    Empty,
    Interrupted,
    ProviderFailed,
    ToolCalls,
    ConnectionMissing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoundedFailure {
    pub error: BoundedError,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

impl BoundedFailure {
    fn new(error: BoundedError, input_tokens: Option<u64>, output_tokens: Option<u64>) -> Self {
        Self {
            error,
            input_tokens,
            output_tokens,
        }
    }
}

impl BoundedError {
    fn category(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Timeout => "timeout",
            Self::Oversized => "response_too_large",
            Self::Empty => "empty_response",
            Self::Interrupted => "interrupted",
            Self::ProviderFailed => "provider_failed",
            Self::ToolCalls => "unexpected_tool_calls",
            Self::ConnectionMissing => "connection_missing",
        }
    }

    /// A bounded, prompt-free message safe to show in a warning.
    pub fn message(self) -> &'static str {
        match self {
            Self::Cancelled => "The bounded generation request was cancelled.",
            Self::Timeout => "The bounded generation request timed out.",
            Self::Oversized => "The bounded generation response exceeded its size limit.",
            Self::Empty => "The bounded generation provider returned no text.",
            Self::Interrupted => "The bounded generation stream ended before completion.",
            Self::ProviderFailed => "The bounded generation provider request failed.",
            Self::ToolCalls => "The bounded generation provider returned tool calls unexpectedly.",
            Self::ConnectionMissing => "The provider connection for this run is unavailable.",
        }
    }

    /// A transient provider failure may be retried once. Cancellation, a
    /// malformed/oversized/empty answer, unexpected tool calls, and a missing
    /// connection are not retryable.
    pub fn retryable(self) -> bool {
        matches!(
            self,
            Self::Timeout | Self::ProviderFailed | Self::Interrupted
        )
    }
}

/// Compatibility wrapper for callers that already have a run. The bounded
/// request itself needs only the two stream/log identifiers, so background
/// callers can use generate_ids without constructing a synthetic run row.
///
/// Every in-tree caller has moved to `generate_ids`, so this wrapper has no
/// caller today. It stays as the run-based entry point the bounded contract
/// is specified around, and it delegates rather than duplicating the call.
#[allow(dead_code)]
pub async fn generate(
    state: &AppState,
    run: &RunRecord,
    request: BoundedRequest,
    cancel: &mut watch::Receiver<bool>,
) -> Result<BoundedText, BoundedFailure> {
    generate_ids(state, &run.id, &run.conversation_id, request, cancel).await
}

/// One non-tool provider request keyed only by its stream/log identifiers.
/// Reported provider usage remains available even when collection fails.
pub async fn generate_ids(
    state: &AppState,
    run_id: &str,
    conversation_id: &str,
    request: BoundedRequest,
    cancel: &mut watch::Receiver<bool>,
) -> Result<BoundedText, BoundedFailure> {
    let started = Instant::now();
    let Some(connection) = state
        .providers
        .connection(&request.model_connection_id)
        .await
    else {
        let failure = BoundedFailure::new(BoundedError::ConnectionMissing, None, None);
        log_failure(run_id, started, failure);
        return Err(failure);
    };
    let chat = ChatRequest {
        model: request.model_id.clone(),
        messages: request.messages,
        temperature: request.temperature,
        tools: None,
        tool_choice: None,
        next_sequence: None,
        reasoning_effort: None,
        retry_transient_failures: false,
    };
    let mut receiver = match state.providers.backend.stream_chat(
        connection,
        chat,
        run_id.to_owned(),
        conversation_id.to_owned(),
    ) {
        Ok(receiver) => receiver,
        Err(_error) => {
            let failure = BoundedFailure::new(BoundedError::ProviderFailed, None, None);
            log_failure(run_id, started, failure);
            return Err(failure);
        }
    };

    match collect_bounded(&mut receiver, request.max_chars, request.timeout, cancel).await {
        Ok(text) => {
            tracing::info!(
                run_id,
                elapsed_ms = started.elapsed().as_millis() as u64,
                input_tokens = text.input_tokens.unwrap_or_default(),
                output_tokens = text.output_tokens.unwrap_or_default(),
                "bounded generation completed"
            );
            Ok(text)
        }
        Err(failure) => {
            log_failure(run_id, started, failure);
            Err(failure)
        }
    }
}

fn log_failure(run_id: &str, started: Instant, failure: BoundedFailure) {
    tracing::warn!(
        run_id,
        elapsed_ms = started.elapsed().as_millis() as u64,
        input_tokens = failure.input_tokens.unwrap_or_default(),
        output_tokens = failure.output_tokens.unwrap_or_default(),
        category = failure.error.category(),
        "bounded generation failed"
    );
}

/// Accumulates text deltas without ever exceeding `max_chars`.
fn append_bounded(text: &mut String, delta: &str, max_chars: usize) -> Result<(), BoundedError> {
    let current = text.chars().count();
    let added = delta.chars().count();
    if current.saturating_add(added) > max_chars {
        return Err(BoundedError::Oversized);
    }
    text.push_str(delta);
    Ok(())
}

/// Pure event collector over a provider event stream. Kept separate from
/// `generate` so the cap and cancellation paths can be tested without a
/// provider or a store.
async fn collect_bounded(
    receiver: &mut mpsc::Receiver<GenerationEvent>,
    max_chars: usize,
    timeout: Duration,
    cancel: &mut watch::Receiver<bool>,
) -> Result<BoundedText, BoundedFailure> {
    if *cancel.borrow() {
        return Err(BoundedFailure::new(BoundedError::Cancelled, None, None));
    }
    let mut text = String::new();
    let mut input_tokens = None;
    let mut output_tokens = None;
    let deadline = tokio::time::Instant::now() + timeout;
    let sleep = tokio::time::sleep_until(deadline);
    tokio::pin!(sleep);

    loop {
        let event = tokio::select! {
            changed = cancel.changed() => {
                if changed.is_err() || *cancel.borrow() {
                    return Err(BoundedFailure::new(BoundedError::Cancelled, input_tokens, output_tokens));
                }
                continue;
            }
            _ = &mut sleep => return Err(BoundedFailure::new(BoundedError::Timeout, input_tokens, output_tokens)),
            event = receiver.recv() => event,
        };
        let Some(event) = event else {
            return Err(BoundedFailure::new(
                BoundedError::Interrupted,
                input_tokens,
                output_tokens,
            ));
        };
        match event.event {
            GenerationEventKind::TextDelta { text: delta } => {
                if let Err(error) = append_bounded(&mut text, &delta, max_chars) {
                    return Err(BoundedFailure::new(error, input_tokens, output_tokens));
                }
            }
            GenerationEventKind::Completed { .. } => break,
            GenerationEventKind::Cancelled => {
                return Err(BoundedFailure::new(
                    BoundedError::Cancelled,
                    input_tokens,
                    output_tokens,
                ));
            }
            GenerationEventKind::Interrupted => {
                return Err(BoundedFailure::new(
                    BoundedError::Interrupted,
                    input_tokens,
                    output_tokens,
                ));
            }
            GenerationEventKind::Failed { .. } => {
                return Err(BoundedFailure::new(
                    BoundedError::ProviderFailed,
                    input_tokens,
                    output_tokens,
                ));
            }
            GenerationEventKind::ToolCallsReady { .. } => {
                return Err(BoundedFailure::new(
                    BoundedError::ToolCalls,
                    input_tokens,
                    output_tokens,
                ));
            }
            // Coding M004: not part of a plain bounded provider stream.
            GenerationEventKind::CodingArtifact { .. } => {}
            // Questions M001: the server emits this, never the provider.
            GenerationEventKind::QuestionReady { .. } => {}
            GenerationEventKind::Usage {
                input_tokens: input,
                output_tokens: output,
            } => {
                input_tokens = input;
                output_tokens = output;
            }
            GenerationEventKind::ReasoningDelta { .. }
            | GenerationEventKind::ToolActivity { .. }
            | GenerationEventKind::WidgetReady { .. }
            | GenerationEventKind::AttachmentGrounding { .. } => {}
        }
    }
    if text.trim().is_empty() {
        return Err(BoundedFailure::new(
            BoundedError::Empty,
            input_tokens,
            output_tokens,
        ));
    }
    Ok(BoundedText {
        text,
        input_tokens,
        output_tokens,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eggui_core::GENERATION_EVENT_VERSION;

    fn event(sequence: u64, event: GenerationEventKind) -> GenerationEvent {
        GenerationEvent {
            version: GENERATION_EVENT_VERSION,
            run_id: "run-1".into(),
            sequence,
            event,
        }
    }

    #[test]
    fn response_cap_rejects_oversized_deltas_and_accepts_the_boundary() {
        let mut text = String::new();
        assert!(append_bounded(&mut text, "1234", 4).is_ok());
        assert_eq!(text, "1234");
        assert_eq!(
            append_bounded(&mut text, "5", 4).unwrap_err(),
            BoundedError::Oversized
        );
        let mut empty = String::new();
        assert!(append_bounded(&mut empty, "12345", 4).is_err());
    }

    #[tokio::test]
    async fn collector_returns_text_on_completion_and_usage() {
        let (sender, mut receiver) = mpsc::channel(4);
        let (_cancel_sender, mut cancel) = watch::channel(false);
        sender
            .try_send(event(
                1,
                GenerationEventKind::TextDelta {
                    text: "bundle".into(),
                },
            ))
            .unwrap();
        sender
            .try_send(event(
                2,
                GenerationEventKind::Usage {
                    input_tokens: Some(7),
                    output_tokens: Some(3),
                },
            ))
            .unwrap();
        sender
            .try_send(event(
                3,
                GenerationEventKind::Completed {
                    finish_reason: None,
                    final_text: None,
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .unwrap();
        let result = collect_bounded(&mut receiver, 64, Duration::from_secs(1), &mut cancel)
            .await
            .unwrap();
        assert_eq!(
            result,
            BoundedText {
                text: "bundle".into(),
                input_tokens: Some(7),
                output_tokens: Some(3),
            }
        );
    }

    #[tokio::test]
    async fn collector_rejects_capped_and_cancelled_responses() {
        let (sender, mut receiver) = mpsc::channel(4);
        let (_cancel_sender, mut cancel) = watch::channel(false);
        sender
            .try_send(event(
                1,
                GenerationEventKind::TextDelta {
                    text: "12345".into(),
                },
            ))
            .unwrap();
        let result = collect_bounded(&mut receiver, 4, Duration::from_secs(1), &mut cancel).await;
        assert_eq!(result.unwrap_err().error, BoundedError::Oversized);

        let (sender, mut receiver) = mpsc::channel(4);
        let (cancel_sender, mut cancel) = watch::channel(false);
        sender
            .try_send(event(
                1,
                GenerationEventKind::TextDelta {
                    text: "partial".into(),
                },
            ))
            .unwrap();
        cancel_sender.send(true).unwrap();
        let result = collect_bounded(&mut receiver, 64, Duration::from_secs(1), &mut cancel).await;
        assert_eq!(result.unwrap_err().error, BoundedError::Cancelled);
    }

    #[tokio::test]
    async fn collector_returns_reported_usage_with_timeout_failure() {
        let (sender, mut receiver) = mpsc::channel(2);
        let (_cancel_sender, mut cancel) = watch::channel(false);
        sender
            .try_send(event(
                1,
                GenerationEventKind::Usage {
                    input_tokens: Some(13),
                    output_tokens: Some(5),
                },
            ))
            .unwrap();

        let failure = collect_bounded(&mut receiver, 64, Duration::from_millis(10), &mut cancel)
            .await
            .unwrap_err();
        assert_eq!(failure.error, BoundedError::Timeout);
        assert_eq!(failure.input_tokens, Some(13));
        assert_eq!(failure.output_tokens, Some(5));
    }

    #[tokio::test]
    async fn collector_returns_reported_usage_with_oversized_failure() {
        let (sender, mut receiver) = mpsc::channel(2);
        let (_cancel_sender, mut cancel) = watch::channel(false);
        sender
            .try_send(event(
                1,
                GenerationEventKind::Usage {
                    input_tokens: Some(21),
                    output_tokens: Some(8),
                },
            ))
            .unwrap();
        sender
            .try_send(event(
                2,
                GenerationEventKind::TextDelta {
                    text: "too long".into(),
                },
            ))
            .unwrap();

        let failure = collect_bounded(&mut receiver, 4, Duration::from_secs(1), &mut cancel)
            .await
            .unwrap_err();
        assert_eq!(failure.error, BoundedError::Oversized);
        assert_eq!(failure.input_tokens, Some(21));
        assert_eq!(failure.output_tokens, Some(8));
    }

    #[tokio::test]
    async fn collector_times_out_when_no_terminal_event_arrives() {
        let (_sender, mut receiver) = mpsc::channel::<GenerationEvent>(1);
        let (_cancel_sender, mut cancel) = watch::channel(false);
        let result =
            collect_bounded(&mut receiver, 64, Duration::from_millis(10), &mut cancel).await;
        assert_eq!(result.unwrap_err().error, BoundedError::Timeout);
    }

    #[tokio::test]
    async fn collector_rejects_completion_without_text() {
        let (sender, mut receiver) = mpsc::channel(2);
        let (_cancel_sender, mut cancel) = watch::channel(false);
        sender
            .try_send(event(
                1,
                GenerationEventKind::Completed {
                    finish_reason: None,
                    final_text: None,
                    research_paper: None,
                    gaps: vec![],
                },
            ))
            .unwrap();
        let result = collect_bounded(&mut receiver, 64, Duration::from_secs(1), &mut cancel).await;
        assert_eq!(result.unwrap_err().error, BoundedError::Empty);
    }

    #[test]
    fn only_transient_categories_are_retryable() {
        for failure in [
            BoundedError::Timeout,
            BoundedError::ProviderFailed,
            BoundedError::Interrupted,
        ] {
            assert!(failure.retryable(), "{failure:?} should be retryable");
        }
        for failure in [
            BoundedError::Cancelled,
            BoundedError::Oversized,
            BoundedError::Empty,
            BoundedError::ToolCalls,
            BoundedError::ConnectionMissing,
        ] {
            assert!(!failure.retryable(), "{failure:?} should not be retryable");
        }
        assert_eq!(
            BoundedError::Timeout.message(),
            "The bounded generation request timed out."
        );
        assert_eq!(
            BoundedError::ConnectionMissing.message(),
            "The provider connection for this run is unavailable."
        );
    }

    #[tokio::test]
    async fn collector_maps_terminal_events_to_categories() {
        for (kind, expected) in [
            (GenerationEventKind::Cancelled, BoundedError::Cancelled),
            (GenerationEventKind::Interrupted, BoundedError::Interrupted),
            (
                GenerationEventKind::Failed {
                    code: "provider".into(),
                    message: "no".into(),
                },
                BoundedError::ProviderFailed,
            ),
            (
                GenerationEventKind::ToolCallsReady { calls: vec![] },
                BoundedError::ToolCalls,
            ),
        ] {
            let (sender, mut receiver) = mpsc::channel(2);
            let (_cancel_sender, mut cancel) = watch::channel(false);
            sender.try_send(event(1, kind)).unwrap();
            let result =
                collect_bounded(&mut receiver, 64, Duration::from_secs(1), &mut cancel).await;
            assert_eq!(result.unwrap_err().error, expected);
        }
    }
}
