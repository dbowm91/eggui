//! Owner-initiated, text-only capture of a completed agent run into a playbook draft.
//!
//! This adapter intentionally does not invoke admission: admission mutates a
//! successful draft to active. The run event journal records tool inputs but
//! does not retain per-tool result bodies, status, byte length, or sensitivity
//! flags, so every argument value is withheld and those result fields stay
//! explicitly unavailable.

use crate::{AppState, api_error};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_core::{GenerationEvent, GenerationEventKind, RunStatus};
use eggui_store::{AgentPlaybook, NewAgentPlaybook, PlaybookEvidenceRef, StoreError};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    sync::OnceLock,
};
use tokio::sync::Mutex;

const MAX_CAPTURE_STEPS: usize = 32; // Existing playbook-store limit.
const MAX_CAPTURE_EVENTS: usize = 500; // Existing events_after limit.
const MAX_CAPTURE_BYTES: usize = 16 * 1024;
const MAX_STEP_JSON_BYTES: usize = 8 * 1024; // Existing playbook-store limit.
const MAX_EVIDENCE_JSON_BYTES: usize = 8 * 1024; // Existing playbook-store limit.
const MAX_TASK_GROUPS_TO_SCAN: usize = 64;
const MAX_ANCESTORS_TO_SCAN: usize = 32;

// The store has no unique capture key. This process-local lock makes concurrent
// requests to this server converge; existing rows are also found after restart.
// Cross-process uniqueness still requires a store constraint/API change.
static CAPTURE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

#[derive(Debug, Deserialize)]
pub(crate) struct CapturePlaybookDraftRequest {
    /// The main/root agent that owns the UI request and may view this subtree.
    viewer_agent_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CaptureOmission {
    pub code: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CaptureAdmissionPreview {
    pub evaluated: bool,
    pub admitted: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CapturePreview {
    pub steps_captured: usize,
    /// Exact bytes in the observed raw argument strings that were not copied.
    pub omitted_argument_bytes: usize,
    /// Count of observed argument blobs flagged by the existing memory-secret
    /// detector. All values are withheld whether or not the detector matches.
    pub detected_redactions: usize,
    pub result_metadata_available: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CapturePlaybookDraftResponse {
    pub run_id: String,
    pub agent_id: String,
    pub draft_id: String,
    pub playbook: AgentPlaybook,
    pub reused: bool,
    pub preview: CapturePreview,
    pub admission: CaptureAdmissionPreview,
    pub omissions: Vec<CaptureOmission>,
}

#[derive(Default)]
struct ExtractedCapture {
    steps: Vec<String>,
    tool_calls: usize,
    omitted_steps: usize,
    omitted_argument_bytes: usize,
    detected_redactions: usize,
    omitted_events: usize,
}

impl ExtractedCapture {
    fn omissions(&self) -> Vec<CaptureOmission> {
        let mut counts = BTreeMap::<String, usize>::new();
        if self.tool_calls > 0 {
            counts.insert("argument_values_omitted".into(), self.tool_calls);
            counts.insert("tool_result_metadata_unavailable".into(), self.tool_calls);
            counts.insert("step_evidence_unavailable".into(), self.steps.len());
        }
        if self.omitted_steps > 0 {
            counts.insert("step_limit".into(), self.omitted_steps);
        }
        if self.omitted_events > 0 {
            counts.insert("event_history_limit".into(), self.omitted_events);
        }
        if self.detected_redactions > 0 {
            counts.insert(
                "credential_shaped_arguments_withheld".into(),
                self.detected_redactions,
            );
        }
        counts
            .into_iter()
            .map(|(code, count)| CaptureOmission { code, count })
            .collect()
    }

    fn preview(&self) -> CapturePreview {
        CapturePreview {
            steps_captured: self.steps.len(),
            omitted_argument_bytes: self.omitted_argument_bytes,
            detected_redactions: self.detected_redactions,
            result_metadata_available: false,
        }
    }
}

/// A bounded credential-shaped deny list.
///
/// The capture never copies an argument value, so this only decides how many
/// arguments are *reported* as credential-shaped. It looks for the field
/// names a tool argument uses for a secret and for the provider key shapes
/// that are worth naming in a preview.
fn looks_like_credential(text: &str) -> bool {
    let lower = text.to_lowercase();
    let names = [
        "api_key",
        "api-key",
        "apikey",
        "access_token",
        "refresh_token",
        "secret",
        "password",
        "passwd",
        "authorization",
        "bearer ",
        "credential",
        "private_key",
        "client_secret",
    ];
    if names.iter().any(|name| lower.contains(name)) {
        return true;
    }
    let shapes = [
        "sk-",
        "sk_live",
        "ghp_",
        "gho_",
        "github_pat_",
        "akia",
        "xoxb-",
        "xoxp-",
        "eyj",
    ];
    shapes.iter().any(|shape| lower.contains(shape))
}

fn extract_capture(events: &[GenerationEvent], last_sequence: u64) -> ExtractedCapture {
    let mut extracted = ExtractedCapture::default();
    for event in events {
        if let GenerationEventKind::ToolCallsReady { calls } = &event.event {
            for call in calls {
                extracted.tool_calls = extracted.tool_calls.saturating_add(1);
                extracted.omitted_argument_bytes = extracted
                    .omitted_argument_bytes
                    .saturating_add(call.arguments.len());
                if eggui_store::memory_content_looks_sensitive(&call.arguments)
                    || looks_like_credential(&call.arguments)
                {
                    extracted.detected_redactions = extracted.detected_redactions.saturating_add(1);
                }
                if extracted.steps.len() >= MAX_CAPTURE_STEPS {
                    extracted.omitted_steps = extracted.omitted_steps.saturating_add(1);
                    continue;
                }
                let tool_name = safe_tool_name(&call.name);
                extracted.steps.push(format!(
                    "Invoked {tool_name}; all argument values were withheld; result status and length are unavailable."
                ));
            }
        }
    }
    let last_seen = events
        .last()
        .map(|event| event.sequence)
        .unwrap_or_default();
    extracted.omitted_events = last_sequence.saturating_sub(last_seen) as usize;
    extracted
}

fn safe_tool_name(value: &str) -> String {
    if value.is_empty() || eggui_store::memory_content_looks_sensitive(value) {
        return "tool".into();
    }
    let safe = value
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
        .take(80)
        .collect::<String>();
    if safe.is_empty() { "tool".into() } else { safe }
}

fn capture_identity(run_id: &str) -> (String, String, String) {
    (
        format!("Captured run {run_id}"),
        format!(
            "Read-only procedural capture from run {run_id}. Tool results and argument values are not stored."
        ),
        format!("captured_from_run={run_id}"),
    )
}

fn matches_capture(playbook: &AgentPlaybook, run_id: &str) -> bool {
    let (name, goal, marker) = capture_identity(run_id);
    playbook.name == name
        && playbook.goal == goal
        && playbook.preconditions.iter().any(|item| item == &marker)
}

fn owner_instruction_evidence(instructions: Option<&str>) -> Option<PlaybookEvidenceRef> {
    let instructions = instructions?;
    for line in instructions.lines() {
        let line = line.trim();
        if line.is_empty() || line.chars().any(char::is_control) {
            continue;
        }
        let mut snippet = String::new();
        for character in line.chars() {
            if snippet.chars().count() >= 200 || snippet.len() + character.len_utf8() > 240 {
                break;
            }
            snippet.push(character);
        }
        if snippet.is_empty() || eggui_store::memory_content_looks_sensitive(&snippet) {
            continue;
        }
        return Some(PlaybookEvidenceRef {
            kind: "owner_instruction".into(),
            id: snippet,
            step: None,
            expected: None,
        });
    }
    None
}

/// Locate one real, run-linked, verified task result for baseline evidence.
/// It is deliberately not mapped to an individual tool step: run/task APIs do
/// not establish which tool result belongs to which call.
async fn run_task_baseline_evidence(
    state: &AppState,
    run_id: &str,
    agent_id: &str,
    viewer_agent_id: &str,
    first_parent: Option<String>,
) -> Result<(Option<PlaybookEvidenceRef>, bool), StoreError> {
    let mut leads = Vec::new();
    let mut seen = HashSet::new();
    for id in [Some(agent_id.to_owned()), Some(viewer_agent_id.to_owned())]
        .into_iter()
        .flatten()
    {
        if seen.insert(id.clone()) {
            leads.push(id);
        }
    }
    let mut parent = first_parent;
    while let Some(id) = parent {
        if leads.len() >= MAX_ANCESTORS_TO_SCAN || !seen.insert(id.clone()) {
            break;
        }
        let record = state.store.get_agent(id.clone()).await?;
        leads.push(id);
        parent = record.and_then(|agent| agent.parent_agent_id);
    }

    let mut scanned_groups = 0usize;
    let mut scan_limited = false;
    for lead_id in leads {
        let groups = state.store.list_task_groups(Some(lead_id), None).await?;
        let remaining = MAX_TASK_GROUPS_TO_SCAN.saturating_sub(scanned_groups);
        if groups.len() > remaining {
            scan_limited = true;
        }
        for group in groups.into_iter().take(remaining) {
            scanned_groups = scanned_groups.saturating_add(1);
            let Some(detail) = state.store.get_task_group(group.id).await? else {
                continue;
            };
            for event in detail
                .events
                .iter()
                .filter(|event| event.run_id.as_deref() == Some(run_id) && event.item_id.is_some())
            {
                let Some(item_id) = event.item_id.as_deref() else {
                    continue;
                };
                let Some(item) = detail.items.iter().find(|item| item.id == item_id) else {
                    continue;
                };
                if item.assignee_agent_id.as_deref() != Some(agent_id)
                    || item.state != "done"
                    || item.verification != "verified"
                    || item.result_json.is_none()
                {
                    continue;
                }
                return Ok((
                    Some(PlaybookEvidenceRef {
                        kind: "task_result".into(),
                        id: item.id.clone(),
                        step: None,
                        expected: None,
                    }),
                    scan_limited,
                ));
            }
        }
        if scanned_groups >= MAX_TASK_GROUPS_TO_SCAN {
            break;
        }
    }
    Ok((None, scan_limited))
}

fn response_for(
    run_id: &str,
    agent_id: &str,
    playbook: AgentPlaybook,
    reused: bool,
    extracted: &ExtractedCapture,
) -> Response {
    Json(CapturePlaybookDraftResponse {
        run_id: run_id.to_owned(),
        agent_id: agent_id.to_owned(),
        draft_id: playbook.id.clone(),
        playbook,
        reused,
        preview: extracted.preview(),
        admission: CaptureAdmissionPreview {
            evaluated: false,
            admitted: false,
            reason: "Not evaluated: the admission endpoint can activate a successful draft, and capture never promotes. Per-tool results and per-step evidence are unavailable.".into(),
        },
        omissions: extracted.omissions(),
    })
    .into_response()
}

fn store_error(error: StoreError) -> Response {
    let (status, code, message) = match error.0.as_str() {
        eggui_store::AGENT_UNKNOWN => (
            StatusCode::NOT_FOUND,
            "agent_unknown",
            "The capture agent was not found.",
        ),
        eggui_store::PLAYBOOK_FORBIDDEN => (
            StatusCode::FORBIDDEN,
            "capture_forbidden",
            "The viewer cannot capture for this agent.",
        ),
        eggui_store::MEMORY_EVIDENCE_INVALID => (
            StatusCode::CONFLICT,
            "run_not_capturable",
            "No valid stored evidence can support this capture.",
        ),
        eggui_store::PLAYBOOK_INVALID => (
            StatusCode::PAYLOAD_TOO_LARGE,
            "capture_too_large",
            "The captured draft exceeds the existing playbook-store bounds.",
        ),
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "capture_store_error",
            "The playbook draft could not be stored.",
        ),
    };
    api_error(status, code, message)
}

fn not_capturable(message: &'static str) -> Response {
    api_error(StatusCode::CONFLICT, "run_not_capturable", message)
}

/// POST /api/v1/runs/{run_id}/playbook-draft
///
/// The route must be registered by the server router. viewer_agent_id is the
/// authenticated owner's main/root agent id, following the existing
/// can_view_agent_memory authorization convention.
pub(crate) async fn capture_run_playbook_draft(
    State(state): State<AppState>,
    Path(run_id): Path<String>,
    Json(request): Json<CapturePlaybookDraftRequest>,
) -> Response {
    let _capture_guard = CAPTURE_LOCK.get_or_init(|| Mutex::new(())).lock().await;

    let run = match state.store.get_run(run_id.clone()).await {
        Ok(Some(run)) => run,
        Ok(None) => {
            return api_error(
                StatusCode::NOT_FOUND,
                "run_unknown",
                "That run was not found.",
            );
        }
        Err(error) => return store_error(error),
    };
    let agent = match state
        .store
        .get_agent_for_conversation(run.conversation_id.clone())
        .await
    {
        Ok(Some(agent)) => agent,
        Ok(None) => return not_capturable("This run is not linked to a persistent agent."),
        Err(error) => return store_error(error),
    };
    let viewer = match state.store.get_agent(request.viewer_agent_id.clone()).await {
        Ok(Some(viewer)) if viewer.kind == "main" => viewer,
        Ok(_) => {
            return api_error(
                StatusCode::FORBIDDEN,
                "capture_forbidden",
                "Only the owner root can capture this run.",
            );
        }
        Err(error) => return store_error(error),
    };
    match state
        .store
        .can_view_agent_memory(viewer.id.clone(), agent.id.clone())
        .await
    {
        Ok(true) => {}
        Ok(false) => {
            return api_error(
                StatusCode::FORBIDDEN,
                "capture_forbidden",
                "The owner root cannot view this agent subtree.",
            );
        }
        Err(error) => return store_error(error),
    }
    if agent.lifetime != "persistent" || agent.state != "active" {
        return not_capturable("Only an active persistent agent run can be captured.");
    }
    if run.status != RunStatus::Completed {
        return not_capturable("Only completed successful runs can be captured.");
    }
    let terminal = match state.store.run_terminal_event(run_id.clone()).await {
        Ok(Some(event))
            if event.run_id == run_id
                && matches!(&event.event, GenerationEventKind::Completed { .. }) =>
        {
            event
        }
        Ok(_) => return not_capturable("The run has no successful completed terminal event."),
        Err(error) => return store_error(error),
    };
    let events = match state
        .store
        .events_after(run_id.clone(), 0, MAX_CAPTURE_EVENTS)
        .await
    {
        Ok(events) => events,
        Err(error) => return store_error(error),
    };
    let extracted = extract_capture(&events, terminal.sequence);
    if extracted.steps.is_empty() {
        return not_capturable("No stored tool-call steps are available for this run.");
    }

    let (name, goal, marker) = capture_identity(&run_id);
    let preconditions = vec![
        marker.clone(),
        "Tool output and argument values were withheld.".into(),
    ];
    if name.len() > 120 || goal.len() > 1000 || marker.len() > 512 {
        return api_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "capture_too_large",
            "The run identifier exceeds playbook field bounds.",
        );
    }
    match state.store.list_agent_playbooks(agent.id.clone()).await {
        Ok(rows) => {
            if let Some(existing) = rows
                .into_iter()
                .find(|playbook| matches_capture(playbook, &run_id))
            {
                return response_for(&run_id, &agent.id, existing, true, &extracted);
            }
        }
        Err(error) => return store_error(error),
    }

    let (task_evidence, scan_limited) = match run_task_baseline_evidence(
        &state,
        &run_id,
        &agent.id,
        &viewer.id,
        agent.parent_agent_id.clone(),
    )
    .await
    {
        Ok(result) => result,
        Err(error) => return store_error(error),
    };
    let evidence =
        task_evidence.or_else(|| owner_instruction_evidence(agent.instructions.as_deref()));
    let Some(evidence) = evidence else {
        return not_capturable(
            "No verified run-linked task result or safe stored owner-instruction reference is available.",
        );
    };

    let input = NewAgentPlaybook {
        name,
        goal,
        preconditions,
        steps: extracted.steps.clone(),
        evidence: vec![evidence],
        creator_agent_id: None,
        run_id: Some(run_id.clone()),
    };
    let step_bytes = match serde_json::to_vec(&input.steps) {
        Ok(bytes) => bytes.len(),
        Err(_) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "capture_serialization_error",
                "The captured draft could not be serialized.",
            );
        }
    };
    let evidence_bytes = match serde_json::to_vec(&input.evidence) {
        Ok(bytes) => bytes.len(),
        Err(_) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "capture_serialization_error",
                "The captured evidence could not be serialized.",
            );
        }
    };
    let total_bytes = input.name.len()
        + input.goal.len()
        + input.preconditions.iter().map(String::len).sum::<usize>()
        + step_bytes
        + evidence_bytes;
    if input.steps.len() > MAX_CAPTURE_STEPS
        || step_bytes > MAX_STEP_JSON_BYTES
        || evidence_bytes > MAX_EVIDENCE_JSON_BYTES
        || total_bytes > MAX_CAPTURE_BYTES
    {
        return api_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "capture_too_large",
            "The captured draft exceeds the existing playbook-store bounds.",
        );
    }

    match state
        .store
        .create_agent_playbook_draft(agent.id.clone(), input, crate::now_ms())
        .await
    {
        Ok(playbook) => {
            let mut omissions = extracted.omissions();
            if scan_limited {
                omissions.push(CaptureOmission {
                    code: "task_evidence_scan_limit".into(),
                    count: 1,
                });
            }
            Json(CapturePlaybookDraftResponse {
                run_id: run_id.clone(),
                agent_id: agent.id,
                draft_id: playbook.id.clone(),
                playbook,
                reused: false,
                preview: extracted.preview(),
                admission: CaptureAdmissionPreview {
                    evaluated: false,
                    admitted: false,
                    reason: "Not evaluated: the admission endpoint can activate a successful draft, and capture never promotes. Per-tool results and per-step evidence are unavailable.".into(),
                },
                omissions,
            })
            .into_response()
        }
        Err(error) => store_error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eggui_core::ToolCallReady;

    #[test]
    fn capture_steps_never_copy_argument_values_or_field_names() {
        let secret = "sk-live-THIS-IS-A-SYNTHETIC-SECRET";
        let event = GenerationEvent {
            version: 1,
            run_id: "run-1".into(),
            sequence: 1,
            event: GenerationEventKind::ToolCallsReady {
                calls: vec![ToolCallReady {
                    id: "call-1".into(),
                    name: "search".into(),
                    arguments: format!(r#"{{"api_key":"{secret}","query":"private"}}"#),
                }],
            },
        };
        let extracted = extract_capture(&[event], 1);
        let rendered = extracted.steps.join("\n");
        assert!(rendered.contains("search"));
        assert!(!rendered.contains(secret));
        assert!(!rendered.contains("api_key"));
        assert!(!rendered.contains("private"));
        assert!(extracted.omitted_argument_bytes > 0);
        assert_eq!(extracted.detected_redactions, 1);
    }

    #[test]
    fn capture_is_ordered_and_step_bounded() {
        let event = GenerationEvent {
            version: 1,
            run_id: "run-1".into(),
            sequence: 1,
            event: GenerationEventKind::ToolCallsReady {
                calls: (0..MAX_CAPTURE_STEPS + 2)
                    .map(|index| ToolCallReady {
                        id: format!("call-{index}"),
                        name: format!("tool_{index}"),
                        arguments: "{}".into(),
                    })
                    .collect(),
            },
        };
        let first = extract_capture(std::slice::from_ref(&event), 1);
        let second = extract_capture(&[event], 1);
        assert_eq!(first.steps.len(), MAX_CAPTURE_STEPS);
        assert_eq!(first.omitted_steps, 2);
        assert_eq!(first.steps, second.steps);
    }
}
