//! Owner-initiated, text-only capture of a completed agent run into a playbook draft.
//!
//! Capture evaluates deterministic admission without invoking its mutating endpoint.
//! The run event journal records tool inputs but no per-tool result bodies, status,
//! byte length, or sensitivity flags, so argument values stay withheld and these
//! result fields remain explicitly unavailable.
//!
//! One stored artifact ties a run to a verified outcome: a work item the run
//! executed that a verifier marked verified. Each of those becomes one captured
//! step with its own evidence reference, so no step borrows another step's
//! evidence and none is invented. The last verified item is held back as the
//! distinct baseline the admission check needs, so one stored artifact never
//! backs two claims.
//!
//! The run's tool calls are observed and reported, but they are not steps while
//! the run has verified work items: nothing persisted names an individual tool
//! call, so a tool call could not carry honest per-step evidence. A run without
//! a verified work item keeps its tool calls as steps, names the owner
//! instruction that asked for the work, and reports that those steps have no
//! verified outcome. The instruction never proves an outcome, so such a draft
//! is refused by admission with a named reason.

use crate::{AppState, api_error};
use axum::{
    Json,
    extract::Path,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_core::{GenerationEvent, GenerationEventKind, RunStatus};
use eggui_store::{
    AgentPlaybook, NewAgentPlaybook, PlaybookAdmission, PlaybookEvidenceRef, StoreError,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const MAX_CAPTURE_STEPS: usize = 32; // Existing playbook-store limit.
const MAX_CAPTURE_EVIDENCE: usize = 32; // Existing playbook-store limit.
const MAX_CAPTURE_EVENTS: usize = 500; // Existing events_after limit.
const MAX_CAPTURE_BYTES: usize = 16 * 1024;
const MAX_STEP_JSON_BYTES: usize = 8 * 1024; // Existing playbook-store limit.
const MAX_EVIDENCE_JSON_BYTES: usize = 8 * 1024; // Existing playbook-store limit.
/// Room left for the baseline and the JSON escaping the store adds.
const STEP_JSON_BUDGET: usize = 6 * 1024;
const EVIDENCE_JSON_BUDGET: usize = 6 * 1024;
const MAX_EXPECTED_CHARS: usize = 200; // Existing playbook-store limit.
const MAX_TASK_GROUPS_TO_SCAN: usize = 64;
const MAX_ANCESTORS_TO_SCAN: usize = 32;
const MAX_STEP_TITLE_CHARS: usize = 200;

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
    pub steps_mapped: usize,
    pub steps_unmapped: usize,
    pub steps_total: usize,
    pub first_missing_step: Option<usize>,
    pub fixture_id: Option<String>,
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

/// One captured step and the stored evidence that names it.
struct CaptureStep {
    /// The one-line step text the draft shows.
    text: String,
    /// The step-scoped evidence reference, when a stored artifact proves it.
    evidence: Option<PlaybookEvidenceRef>,
}

/// One verified work item the run executed, with the stored result that proves it.
struct VerifiedWorkItem {
    /// The stored task item id the evidence reference names.
    id: String,
    /// The owner-visible task title, used as the step text.
    title: String,
    /// The stored result the verification check compares against.
    result_json: String,
}

#[derive(Default)]
struct ExtractedCapture {
    /// The run's tool calls, in order, as fallback step texts.
    tool_steps: Vec<String>,
    tool_calls: usize,
    omitted_steps: usize,
    omitted_argument_bytes: usize,
    detected_redactions: usize,
    omitted_events: usize,
}

/// The draft the capture will write, and what it could not ground.
struct CapturePlan {
    steps: Vec<CaptureStep>,
    evidence: Vec<PlaybookEvidenceRef>,
    /// True when the steps are the run's tool calls rather than verified work items.
    tool_call_steps: bool,
    /// Verified work items whose stored result cannot state a matching outcome.
    without_usable_expected: usize,
    /// Verified work items whose title cannot be rendered safely.
    without_usable_title: usize,
    /// Verified work items whose stored outcome says the work failed.
    failed_outcomes: usize,
    /// True when no distinct baseline evidence was available.
    baseline_unavailable: bool,
    /// Items dropped because the draft was already at its bound.
    dropped: usize,
    /// True when the task-group scan stopped before it read every group.
    scan_limited: bool,
}

impl CapturePlan {
    fn step_texts(&self) -> Vec<String> {
        self.steps
            .iter()
            .map(|step| step.text.clone())
            .collect::<Vec<String>>()
    }
}

impl ExtractedCapture {
    fn omissions(&self, plan: &CapturePlan) -> Vec<CaptureOmission> {
        let mut counts = BTreeMap::<String, usize>::new();
        if self.tool_calls > 0 {
            counts.insert("argument_values_omitted".into(), self.tool_calls);
            counts.insert("tool_result_metadata_unavailable".into(), self.tool_calls);
        }
        if plan.tool_call_steps {
            // The owner instruction names the work but never proves an
            // outcome, so the admission refuses the draft.
            counts.insert("step_outcome_not_verified".into(), plan.steps.len());
        } else if self.tool_calls > 0 {
            counts.insert("tool_calls_are_not_steps".into(), self.tool_calls);
        }
        if plan.without_usable_expected > 0 {
            counts.insert(
                "work_items_without_usable_expected".into(),
                plan.without_usable_expected,
            );
        }
        if plan.without_usable_title > 0 {
            counts.insert(
                "work_item_step_text_unavailable".into(),
                plan.without_usable_title,
            );
        }
        if plan.failed_outcomes > 0 {
            counts.insert("work_item_outcome_failed".into(), plan.failed_outcomes);
        }
        if plan.baseline_unavailable {
            counts.insert("capture_baseline_unavailable".into(), 1);
        }
        if plan.dropped > 0 {
            counts.insert("step_limit".into(), plan.dropped);
        }
        if plan.scan_limited {
            counts.insert("task_evidence_scan_limit".into(), 1);
        }
        if self.omitted_steps > 0 {
            counts.insert("tool_call_limit".into(), self.omitted_steps);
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

    fn preview(&self, plan: &CapturePlan) -> CapturePreview {
        CapturePreview {
            steps_captured: plan.steps.len(),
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

/// Credential-shaped *values* only, for a stored result field.
///
/// A field name is not a secret, but a field value that is a key is. This
/// checks the value alone, so a task title such as "Rotate the API token"
/// is not mistaken for a credential.
fn looks_like_credential_value(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let prefixes = [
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
    if prefixes.iter().any(|prefix| lower.starts_with(prefix)) {
        return true;
    }
    // A long opaque token with no spaces is a credential, not prose.
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 24
        && compact
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '=' | '+' | '/'))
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
                if extracted.tool_steps.len() >= MAX_CAPTURE_STEPS {
                    extracted.omitted_steps = extracted.omitted_steps.saturating_add(1);
                    continue;
                }
                let tool_name = safe_tool_name(&call.name);
                extracted.tool_steps.push(format!(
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

/// Whether a stored result field holds a single scalar value.
fn is_scalar(value: &serde_json::Value) -> bool {
    matches!(
        value,
        serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_)
    )
}

/// Build the expected outcome a step's stored result has to match.
///
/// The admission check compares this value against the stored result, so it
/// must be a subset of what is actually stored: only scalar fields are kept,
/// credential-shaped fields and values are dropped, and the whole value stays
/// inside the store's own limit.
fn expected_subset(result_json: &str) -> Option<String> {
    let stored: serde_json::Value = serde_json::from_str(result_json).ok()?;
    let fields = stored.as_object()?;
    let mut selected = serde_json::Map::new();
    for (key, value) in fields {
        if key.is_empty() || !is_scalar(value) || looks_like_credential(key) {
            continue;
        }
        if let Some(text) = value.as_str()
            && (eggui_store::memory_content_looks_sensitive(text)
                || looks_like_credential_value(text))
        {
            continue;
        }
        selected.insert(key.clone(), value.clone());
    }
    if selected.is_empty() {
        return None;
    }
    loop {
        let text = serde_json::to_string(&selected).ok()?;
        if text.chars().count() <= MAX_EXPECTED_CHARS {
            return Some(text);
        }
        let last = selected.keys().next_back()?.clone();
        selected.remove(&last);
        if selected.is_empty() {
            return None;
        }
    }
}

/// Whether the stored result says the work failed.
///
/// This mirrors the store's own outcome check so the capture and the
/// admission check read one result the same way.
fn stored_outcome_failed(result_json: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(result_json) else {
        return false;
    };
    outcome_failed(&value)
}

fn outcome_failed(value: &serde_json::Value) -> bool {
    let Some(fields) = value.as_object() else {
        return false;
    };
    if fields.get("success").and_then(serde_json::Value::as_bool) == Some(false) {
        return true;
    }
    ["outcome", "status"].iter().any(|key| {
        fields
            .get(*key)
            .and_then(serde_json::Value::as_str)
            .is_some_and(|outcome| {
                ["failure", "failed", "regression", "error", "unsuccessful"]
                    .contains(&outcome.trim().to_ascii_lowercase().as_str())
            })
    }) || fields
        .values()
        .any(|value| value.is_object() && outcome_failed(value))
}

/// The step text for a verified work item, when it can be rendered safely.
fn safe_step_text(item: &VerifiedWorkItem) -> Option<String> {
    let title = item.title.trim();
    if title.is_empty() || title.chars().count() > MAX_STEP_TITLE_CHARS {
        return None;
    }
    if eggui_store::memory_content_looks_sensitive(title) {
        return None;
    }
    Some(title.to_owned())
}

fn json_len<T: Serialize>(value: &T) -> Option<usize> {
    serde_json::to_vec(value).ok().map(|bytes| bytes.len())
}

/// Decide what the draft says and what it can prove.
///
/// A verified work item that the run executed is the only artifact that ties
/// this run to an outcome, so each one becomes a step with its own evidence.
/// The last successful item is held back as the distinct baseline the
/// admission check needs. When no item can back a step, the run's tool calls
/// are the only observable steps and the owner instruction is the only stored
/// reference; those steps stay unmapped and the admission refuses the draft.
fn plan_capture(
    extracted: &ExtractedCapture,
    items: &[VerifiedWorkItem],
    owner_instruction: Option<&str>,
    scan_limited: bool,
) -> CapturePlan {
    // Only a verified item whose stored outcome did not fail can back a step.
    let successful: Vec<&VerifiedWorkItem> = items
        .iter()
        .filter(|item| !stored_outcome_failed(&item.result_json))
        .collect();
    let failed_outcomes = items.len() - successful.len();

    // The baseline is the last successful verified item. It is never also a
    // step, so one stored artifact never backs two claims.
    let (baseline, candidates): (Option<&VerifiedWorkItem>, &[&VerifiedWorkItem]) =
        if successful.len() >= 2 {
            let (last, rest) = successful.split_last().expect("two or more items");
            (Some(*last), rest)
        } else {
            (None, &successful)
        };

    let mut steps: Vec<CaptureStep> = Vec::new();
    let mut without_usable_expected = 0usize;
    let mut without_usable_title = 0usize;
    let mut dropped = 0usize;
    let step_cap = MAX_CAPTURE_EVIDENCE - usize::from(baseline.is_some());
    for item in candidates {
        let Some(expected) = expected_subset(&item.result_json) else {
            without_usable_expected += 1;
            continue;
        };
        let Some(text) = safe_step_text(item) else {
            without_usable_title += 1;
            continue;
        };
        if steps.len() >= step_cap {
            dropped = dropped.saturating_add(1);
            continue;
        }
        let index = steps.len();
        steps.push(CaptureStep {
            text,
            evidence: Some(PlaybookEvidenceRef {
                kind: "task_result".into(),
                id: item.id.clone(),
                step: Some(index),
                expected: Some(expected),
            }),
        });
    }

    // Keep the rendered draft inside the store's own JSON bounds.
    while !steps.is_empty()
        && (json_len(&steps_texts(&steps)).is_none_or(|len| len > STEP_JSON_BUDGET)
            || json_len(&steps_evidence(&steps)).is_none_or(|len| len > EVIDENCE_JSON_BUDGET))
    {
        steps.pop();
        dropped = dropped.saturating_add(1);
    }

    let mut tool_call_steps = false;
    let mut baseline_unavailable = false;
    let mut evidence: Vec<PlaybookEvidenceRef> = steps_evidence(&steps);

    if steps.is_empty() {
        // No stored artifact proves an individual step. The run's tool calls
        // are the only observable steps and the owner instruction is the only
        // stored reference; the instruction names the work but never proves
        // an outcome, so these steps carry no per-step evidence.
        tool_call_steps = true;
        let Some(instruction) = owner_instruction else {
            return CapturePlan {
                steps,
                evidence,
                tool_call_steps,
                without_usable_expected,
                without_usable_title,
                failed_outcomes,
                baseline_unavailable: true,
                dropped,
                scan_limited,
            };
        };
        steps = extracted
            .tool_steps
            .iter()
            .map(|text| CaptureStep {
                text: text.clone(),
                evidence: None,
            })
            .collect();
        evidence = vec![PlaybookEvidenceRef {
            kind: "owner_instruction".into(),
            id: instruction.to_owned(),
            step: None,
            expected: None,
        }];
    } else if let Some(baseline) = baseline {
        evidence.push(PlaybookEvidenceRef {
            kind: "task_result".into(),
            id: baseline.id.clone(),
            step: None,
            expected: None,
        });
    } else {
        // One artifact cannot be both the step's evidence and the baseline.
        baseline_unavailable = true;
    }

    CapturePlan {
        steps,
        evidence,
        tool_call_steps,
        without_usable_expected,
        without_usable_title,
        failed_outcomes,
        baseline_unavailable,
        dropped,
        scan_limited,
    }
}

fn steps_texts(steps: &[CaptureStep]) -> Vec<String> {
    steps.iter().map(|step| step.text.clone()).collect()
}

fn steps_evidence(steps: &[CaptureStep]) -> Vec<PlaybookEvidenceRef> {
    steps
        .iter()
        .filter_map(|step| step.evidence.clone())
        .collect()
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

/// The first safe line of the agent's own instructions.
///
/// The instruction names the work the owner asked for. It never proves an
/// outcome, so it can only stand beside the steps, never satisfy one.
fn owner_instruction_snippet(instructions: Option<&str>) -> Option<String> {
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
        return Some(snippet);
    }
    None
}

/// Collect the run's verified work items, in work order.
///
/// Each item is a stored artifact the run produced and a verifier marked
/// verified. The item id is what the evidence reference names, so every step
/// points at its own artifact.
async fn collect_verified_work_items(
    state: &AppState,
    run_id: &str,
    agent_id: &str,
    viewer_agent_id: &str,
    first_parent: Option<String>,
) -> Result<(Vec<VerifiedWorkItem>, bool), StoreError> {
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
    let mut items: Vec<VerifiedWorkItem> = Vec::new();
    let mut item_ids = HashSet::new();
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
                if !item_ids.insert(item_id.to_owned()) {
                    continue;
                }
                let Some(item) = detail.items.iter().find(|item| item.id == item_id) else {
                    continue;
                };
                if item.assignee_agent_id.as_deref() != Some(agent_id)
                    || item.state != "done"
                    || item.verification != "verified"
                {
                    continue;
                }
                let Some(result_json) = item.result_json.clone() else {
                    continue;
                };
                items.push(VerifiedWorkItem {
                    id: item.id.clone(),
                    title: item.title.clone(),
                    result_json,
                });
            }
        }
        if scanned_groups >= MAX_TASK_GROUPS_TO_SCAN {
            break;
        }
    }
    Ok((items, scan_limited))
}

fn response_for(
    run_id: &str,
    agent_id: &str,
    playbook: AgentPlaybook,
    reused: bool,
    extracted: &ExtractedCapture,
    plan: &CapturePlan,
    admission: CaptureAdmissionPreview,
) -> Response {
    let omissions = extracted.omissions(plan);
    Json(CapturePlaybookDraftResponse {
        run_id: run_id.to_owned(),
        agent_id: agent_id.to_owned(),
        draft_id: playbook.id.clone(),
        playbook,
        reused,
        preview: extracted.preview(plan),
        admission,
        omissions,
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

fn admission_preview(admission: PlaybookAdmission) -> CaptureAdmissionPreview {
    CaptureAdmissionPreview {
        evaluated: true,
        admitted: admission.admitted,
        reason: admission.reason,
        steps_mapped: admission.steps_mapped,
        steps_unmapped: admission.steps_unmapped,
        steps_total: admission.steps_total,
        first_missing_step: admission.first_missing_step,
        fixture_id: admission.fixture_id,
    }
}

async fn evaluate_capture_admission(
    state: &AppState,
    playbook_id: &str,
) -> Result<CaptureAdmissionPreview, Response> {
    match state
        .store
        .evaluate_agent_playbook_admission(playbook_id.to_owned(), None, None)
        .await
    {
        Ok(Some(admission)) => Ok(admission_preview(admission)),
        Ok(None) => Err(api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "capture_admission_unavailable",
            "The captured draft could not be evaluated.",
        )),
        Err(error) => Err(store_error(error)),
    }
}

/// POST /api/v1/runs/{run_id}/playbook-draft
///
/// The route must be registered by the server router. viewer_agent_id is the
/// authenticated owner's main/root agent id, following the existing
/// can_view_agent_memory authorization convention.
pub(crate) async fn capture_run_playbook_draft(
    state: AppState,
    Path(run_id): Path<String>,
    Json(request): Json<CapturePlaybookDraftRequest>,
) -> Response {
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
    let (work_items, scan_limited) = match collect_verified_work_items(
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
    let owner_instruction = owner_instruction_snippet(agent.instructions.as_deref());
    let plan = plan_capture(
        &extracted,
        &work_items,
        owner_instruction.as_deref(),
        scan_limited,
    );
    if plan.steps.is_empty() {
        return not_capturable(
            "This run has no stored tool-call steps or verified work items to capture.",
        );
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
                let admission = match evaluate_capture_admission(&state, &existing.id).await {
                    Ok(admission) => admission,
                    Err(response) => return response,
                };
                return response_for(
                    &run_id, &agent.id, existing, true, &extracted, &plan, admission,
                );
            }
        }
        Err(error) => return store_error(error),
    }

    let input = NewAgentPlaybook {
        name,
        goal,
        preconditions,
        steps: plan.step_texts(),
        evidence: plan.evidence.clone(),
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
        || input.evidence.len() > MAX_CAPTURE_EVIDENCE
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
        .create_or_get_agent_playbook_capture(
            agent.id.clone(),
            run_id.clone(),
            input,
            crate::now_ms(),
        )
        .await
    {
        Ok((playbook, reused)) => {
            let admission = match evaluate_capture_admission(&state, &playbook.id).await {
                Ok(admission) => admission,
                Err(response) => return response,
            };
            response_for(
                &run_id, &agent.id, playbook, reused, &extracted, &plan, admission,
            )
        }
        Err(error) => store_error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eggui_core::ToolCallReady;

    fn tool_event(count: usize) -> GenerationEvent {
        GenerationEvent {
            version: 1,
            run_id: "run-1".into(),
            sequence: 1,
            event: GenerationEventKind::ToolCallsReady {
                calls: (0..count)
                    .map(|index| ToolCallReady {
                        id: format!("call-{index}"),
                        name: format!("tool_{index}"),
                        arguments: "{}".into(),
                    })
                    .collect(),
            },
        }
    }

    fn work_item(id: &str, title: &str, result_json: &str) -> VerifiedWorkItem {
        VerifiedWorkItem {
            id: id.into(),
            title: title.into(),
            result_json: result_json.into(),
        }
    }

    async fn capture_state() -> (tempfile::TempDir, AppState) {
        let directory = tempfile::tempdir().unwrap();
        let providers =
            eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
                .await
                .unwrap();
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store);
        (directory, state)
    }

    async fn body_json(response: Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), 256 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// A completed run whose work items a verifier marked verified.
    async fn verified_capture_run(state: &AppState) -> (String, String) {
        let bot = state
            .store
            .create_bot(Some("Capture owner".into()))
            .await
            .unwrap();
        let owner = state
            .store
            .get_agent_for_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .expect("the bot main agent");
        let lead = state
            .store
            .create_agent(eggui_store::NewAgent {
                kind: "lead".into(),
                parent_agent_id: owner.id.clone(),
                lifetime: "persistent".into(),
                name: "Capture lead".into(),
                instructions: Some("Verify the stored work.".into()),
                slot_budget: 2,
                daily_token_budget: 1_000,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();
        let worker = state
            .store
            .create_agent(eggui_store::NewAgent {
                kind: "subagent".into(),
                parent_agent_id: lead.id.clone(),
                lifetime: "persistent".into(),
                name: "Capture worker".into(),
                instructions: Some("Ship the release notes.".into()),
                slot_budget: 0,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();
        let started = state
            .store
            .begin_run(eggui_store::BeginRun {
                conversation_id: worker
                    .conversation_id
                    .clone()
                    .expect("the worker conversation"),
                user_content: "Collect the release notes".into(),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "connection".into(),
                model_id: "model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap();
        let run_id = started.run.id.clone();
        for (sequence, event) in [
            (
                1u64,
                GenerationEventKind::ToolCallsReady {
                    calls: vec![ToolCallReady {
                        id: "call-1".into(),
                        name: "search".into(),
                        arguments: r#"{"query":"release notes"}"#.into(),
                    }],
                },
            ),
            (
                2u64,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: None,
                    research_paper: None,
                    gaps: Vec::new(),
                },
            ),
        ] {
            state
                .store
                .append_event(GenerationEvent {
                    version: eggui_core::GENERATION_EVENT_VERSION,
                    run_id: run_id.clone(),
                    sequence,
                    event,
                })
                .await
                .unwrap();
        }
        let group = state
            .store
            .create_task_group(eggui_store::NewTaskGroup {
                id: None,
                lead_agent_id: lead.id.clone(),
                parent_group_id: None,
                title: "Capture evidence".into(),
                goal: "Keep the stored evidence the capture names".into(),
                priority: 2,
                budget_tokens: 500,
                deadline_ms: None,
            })
            .await
            .unwrap();
        state
            .store
            .transition_task_group(group.id.clone(), "active".into())
            .await
            .unwrap();
        for (id, title, result) in [
            (
                "capture-item-1",
                "Collected the release notes",
                r#"{"status":"done","count":2}"#,
            ),
            (
                "capture-item-2",
                "Published the release notes",
                r#"{"status":"done"}"#,
            ),
        ] {
            let item = state
                .store
                .create_task_item(
                    group.id.clone(),
                    eggui_store::NewTaskItem {
                        id: Some(id.into()),
                        parent_item_id: None,
                        title: title.into(),
                        goal: "Do the work".into(),
                        acceptance: "The work is verified".into(),
                        assignee_agent_id: Some(worker.id.clone()),
                        budget_tokens: 100,
                        deadline_ms: None,
                    },
                )
                .await
                .unwrap();
            for state_name in ["queued", "running"] {
                state
                    .store
                    .patch_task_item(
                        item.id.clone(),
                        eggui_store::TaskItemPatch {
                            state: Some(state_name.into()),
                            ..Default::default()
                        },
                    )
                    .await
                    .unwrap();
            }
            state
                .store
                .report_agent_item(
                    worker.id.clone(),
                    item.id.clone(),
                    run_id.clone(),
                    result.into(),
                )
                .await
                .unwrap();
            state
                .store
                .verify_task_item(
                    lead.id.clone(),
                    item.id.clone(),
                    "verified".into(),
                    "Verified by the lead.".into(),
                )
                .await
                .unwrap();
        }
        (run_id, owner.id)
    }

    #[tokio::test]
    async fn a_captured_run_maps_each_verified_work_item_to_its_own_evidence() {
        let (_directory, state) = capture_state().await;
        let (run_id, owner_id) = verified_capture_run(&state).await;

        let response = capture_run_playbook_draft(
            state.clone(),
            Path(run_id.clone()),
            Json(CapturePlaybookDraftRequest {
                viewer_agent_id: owner_id.clone(),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["preview"]["steps_captured"], 1);
        let steps = body["playbook"]["steps"].as_array().expect("steps");
        assert_eq!(steps.len(), 1);
        let evidence = body["playbook"]["evidence"].as_array().expect("evidence");
        assert_eq!(evidence.len(), 2);
        let step_ref = evidence
            .iter()
            .find(|reference| reference["step"].is_number())
            .expect("a step reference");
        let baseline_ref = evidence
            .iter()
            .find(|reference| reference["step"].is_null())
            .expect("a baseline reference");
        assert_eq!(step_ref["kind"], "task_result");
        assert_eq!(step_ref["step"], 0);
        assert!(step_ref["expected"].is_string());
        assert_ne!(step_ref["id"], baseline_ref["id"]);
        assert!(
            ["capture-item-1".to_owned(), "capture-item-2".to_owned()]
                .contains(&step_ref["id"].as_str().unwrap_or_default().to_owned())
        );
        assert_eq!(body["admission"]["admitted"], true);
        assert_eq!(body["admission"]["reason"], "admitted");
        assert_eq!(body["admission"]["steps_mapped"], 1);
        assert_eq!(body["admission"]["steps_unmapped"], 0);
        let codes: Vec<String> = body["omissions"]
            .as_array()
            .expect("omissions")
            .iter()
            .map(|item| item["code"].as_str().unwrap_or_default().to_owned())
            .collect();
        assert!(codes.contains(&"tool_calls_are_not_steps".to_owned()));
        assert!(!codes.contains(&"step_outcome_not_verified".to_owned()));

        // A second capture of the same run returns the same draft.
        let second = capture_run_playbook_draft(
            state.clone(),
            Path(run_id.clone()),
            Json(CapturePlaybookDraftRequest {
                viewer_agent_id: owner_id,
            }),
        )
        .await;
        assert_eq!(second.status(), StatusCode::OK);
        let second_body = body_json(second).await;
        assert_eq!(second_body["reused"], true);
        assert_eq!(second_body["draft_id"], body["draft_id"]);
    }

    #[tokio::test]
    async fn a_run_without_verified_work_items_is_captured_without_a_verified_outcome() {
        let (_directory, state) = capture_state().await;
        let bot = state
            .store
            .create_bot(Some("Capture owner".into()))
            .await
            .unwrap();
        let owner = state
            .store
            .get_agent_for_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .expect("the bot main agent");
        let started = state
            .store
            .begin_run(eggui_store::BeginRun {
                conversation_id: bot.conversation_id.clone(),
                user_content: "Do the work".into(),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "connection".into(),
                model_id: "model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap();
        let run_id = started.run.id.clone();
        state
            .store
            .append_event(GenerationEvent {
                version: eggui_core::GENERATION_EVENT_VERSION,
                run_id: run_id.clone(),
                sequence: 1,
                event: GenerationEventKind::ToolCallsReady {
                    calls: vec![ToolCallReady {
                        id: "call-1".into(),
                        name: "search".into(),
                        arguments: r#"{"query":"notes"}"#.into(),
                    }],
                },
            })
            .await
            .unwrap();
        state
            .store
            .append_event(GenerationEvent {
                version: eggui_core::GENERATION_EVENT_VERSION,
                run_id: run_id.clone(),
                sequence: 2,
                event: GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: None,
                    research_paper: None,
                    gaps: Vec::new(),
                },
            })
            .await
            .unwrap();

        let response = capture_run_playbook_draft(
            state.clone(),
            Path(run_id.clone()),
            Json(CapturePlaybookDraftRequest {
                viewer_agent_id: owner.id.clone(),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["admission"]["admitted"], false);
        assert_eq!(body["admission"]["steps_mapped"], 0);
        assert_eq!(body["admission"]["steps_unmapped"], 1);
        let codes: Vec<String> = body["omissions"]
            .as_array()
            .expect("omissions")
            .iter()
            .map(|item| item["code"].as_str().unwrap_or_default().to_owned())
            .collect();
        assert!(codes.contains(&"step_outcome_not_verified".to_owned()));
    }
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
        let rendered = extracted.tool_steps.join("\n");
        assert!(rendered.contains("search"));
        assert!(!rendered.contains(secret));
        assert!(!rendered.contains("api_key"));
        assert!(!rendered.contains("private"));
        assert!(extracted.omitted_argument_bytes > 0);
        assert_eq!(extracted.detected_redactions, 1);
    }

    #[test]
    fn capture_is_ordered_and_step_bounded() {
        let event = tool_event(MAX_CAPTURE_STEPS + 2);
        let first = extract_capture(std::slice::from_ref(&event), 1);
        let second = extract_capture(&[event], 1);
        assert_eq!(first.tool_steps.len(), MAX_CAPTURE_STEPS);
        assert_eq!(first.omitted_steps, 2);
        assert_eq!(first.tool_steps, second.tool_steps);
    }

    #[test]
    fn the_expected_subset_keeps_only_stored_scalar_fields() {
        let expected = expected_subset(r#"{"status":"done","count":3,"detail":{"a":1}}"#)
            .expect("a scalar subset");
        let value: serde_json::Value = serde_json::from_str(&expected).expect("valid json");
        assert_eq!(value.get("status").and_then(|v| v.as_str()), Some("done"));
        assert_eq!(value.get("count").and_then(|v| v.as_i64()), Some(3));
        assert!(value.get("detail").is_none());
    }

    #[test]
    fn the_expected_subset_drops_credential_shaped_fields_and_values() {
        let expected = expected_subset(
            r#"{"status":"done","api_key":"sk-live-THIS-IS-A-SYNTHETIC-SECRET","token":"abcdefghijklmnopqrstuvwxyz012345"}"#,
        )
        .expect("a scalar subset");
        assert!(!expected.contains("api_key"));
        assert!(!expected.contains("sk-live"));
        assert!(!expected.contains("abcdefghijklmnopqrstuvwxyz"));
        assert!(expected.contains("status"));
    }

    #[test]
    fn the_expected_subset_is_empty_when_nothing_scalar_can_stay() {
        assert!(expected_subset(r#"{"detail":{"a":1}}"#).is_none());
        assert!(expected_subset("not json").is_none());
        assert!(expected_subset(r#"[1,2,3]"#).is_none());
    }

    #[test]
    fn a_verified_work_item_becomes_a_step_with_its_own_evidence() {
        let extracted = extract_capture(&[tool_event(2)], 1);
        let items = vec![work_item(
            "item-1",
            "Collected the release notes",
            r#"{"status":"done"}"#,
        )];
        let plan = plan_capture(&extracted, &items, Some("Ship the release"), false);
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.steps[0].text, "Collected the release notes");
        let evidence = plan.steps[0].evidence.as_ref().expect("step evidence");
        assert_eq!(evidence.kind, "task_result");
        assert_eq!(evidence.id, "item-1");
        assert_eq!(evidence.step, Some(0));
        assert!(evidence.expected.is_some());
        assert!(!plan.tool_call_steps);
    }

    #[test]
    fn the_baseline_is_the_last_successful_item_and_is_never_a_step() {
        let extracted = extract_capture(&[tool_event(1)], 1);
        let items = vec![
            work_item("item-1", "Wrote the migration", r#"{"status":"done"}"#),
            work_item("item-2", "Verified the migration", r#"{"status":"done"}"#),
        ];
        let plan = plan_capture(&extracted, &items, Some("Ship the migration"), false);
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.steps[0].evidence.as_ref().expect("step").id, "item-1");
        let baseline = plan
            .evidence
            .iter()
            .find(|reference| reference.step.is_none())
            .expect("a baseline");
        assert_eq!(baseline.id, "item-2");
        assert!(!plan.baseline_unavailable);
        assert!(
            !plan
                .evidence
                .iter()
                .filter(|reference| reference.step.is_some())
                .any(|reference| reference.id == baseline.id)
        );
    }

    #[test]
    fn a_failed_work_item_is_never_a_step_nor_the_baseline() {
        let extracted = extract_capture(&[tool_event(1)], 1);
        let items = vec![
            work_item("item-1", "Wrote the migration", r#"{"status":"done"}"#),
            work_item(
                "item-2",
                "Broke the migration",
                r#"{"success":false,"status":"failed"}"#,
            ),
        ];
        let plan = plan_capture(&extracted, &items, Some("Ship the migration"), false);
        assert_eq!(plan.failed_outcomes, 1);
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.steps[0].evidence.as_ref().expect("step").id, "item-1");
        assert!(
            plan.evidence
                .iter()
                .all(|reference| reference.id != "item-2")
        );
    }

    #[test]
    fn a_run_without_a_verified_work_item_keeps_its_tool_calls_as_steps() {
        let extracted = extract_capture(&[tool_event(2)], 1);
        let plan = plan_capture(&extracted, &[], Some("Ship the migration"), false);
        assert!(plan.tool_call_steps);
        assert_eq!(plan.steps.len(), 2);
        assert!(plan.steps.iter().all(|step| step.evidence.is_none()));
        assert_eq!(plan.evidence.len(), 1);
        assert_eq!(plan.evidence[0].kind, "owner_instruction");
        assert_eq!(plan.evidence[0].id, "Ship the migration");
        assert_eq!(plan.evidence[0].step, None);
    }

    #[test]
    fn a_run_without_any_stored_evidence_is_not_capturable() {
        let extracted = extract_capture(&[tool_event(2)], 1);
        let plan = plan_capture(&extracted, &[], None, false);
        assert!(plan.steps.is_empty());
    }

    #[test]
    fn the_tool_calls_are_reported_but_never_mapped_as_steps() {
        let extracted = extract_capture(&[tool_event(3)], 1);
        let items = vec![
            work_item("item-1", "Collected the notes", r#"{"status":"done"}"#),
            work_item("item-2", "Published the notes", r#"{"status":"done"}"#),
        ];
        let plan = plan_capture(&extracted, &items, Some("Publish the notes"), false);
        let omissions = extracted.omissions(&plan);
        let codes: Vec<&str> = omissions.iter().map(|item| item.code.as_str()).collect();
        assert!(codes.contains(&"tool_calls_are_not_steps"));
        assert!(!codes.contains(&"step_outcome_not_verified"));
    }

    #[test]
    fn the_fallback_reports_that_no_step_outcome_is_verified() {
        let extracted = extract_capture(&[tool_event(2)], 1);
        let plan = plan_capture(&extracted, &[], Some("Publish the notes"), false);
        let omissions = extracted.omissions(&plan);
        let code = omissions
            .iter()
            .find(|item| item.code == "step_outcome_not_verified")
            .expect("the named omission");
        assert_eq!(code.count, 2);
    }

    #[test]
    fn a_single_verified_item_is_a_step_and_reports_the_missing_baseline() {
        let extracted = extract_capture(&[tool_event(1)], 1);
        let items = vec![work_item(
            "item-1",
            "Collected the notes",
            r#"{"status":"done"}"#,
        )];
        let plan = plan_capture(&extracted, &items, Some("Publish the notes"), false);
        assert_eq!(plan.steps.len(), 1);
        assert!(plan.baseline_unavailable);
        assert!(
            plan.evidence
                .iter()
                .all(|reference| reference.step.is_some())
        );
    }

    #[test]
    fn the_draft_stays_inside_the_store_evidence_bound() {
        let extracted = extract_capture(&[tool_event(1)], 1);
        let items: Vec<VerifiedWorkItem> = (0..MAX_CAPTURE_EVIDENCE + 4)
            .map(|index| {
                work_item(
                    &format!("item-{index}"),
                    &format!("Completed the work item {index}"),
                    r#"{"status":"done"}"#,
                )
            })
            .collect();
        let plan = plan_capture(&extracted, &items, Some("Publish the notes"), false);
        assert!(plan.steps.len() <= MAX_CAPTURE_STEPS);
        assert!(plan.evidence.len() <= MAX_CAPTURE_EVIDENCE);
        assert!(plan.dropped > 0);
    }
}
