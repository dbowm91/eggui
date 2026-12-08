//! Evidence-backed, agent-scoped procedural memory. Playbooks are text only.
use super::*;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const PLAYBOOK_INVALID: &str = "The playbook details or evidence are invalid.";
pub const PLAYBOOK_FORBIDDEN: &str = "This agent cannot modify that playbook.";
pub const PLAYBOOK_REPLAY_REFUSED: &str =
    "Replay admission requires mapped stored evidence and matching expected outcomes.";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaybookEvidenceRef {
    pub kind: String,
    pub id: String,
    #[serde(default)]
    pub step: Option<usize>,
    #[serde(default)]
    pub expected: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentPlaybook {
    pub id: String,
    pub agent_id: String,
    pub folder_id: String,
    pub name: String,
    pub goal: String,
    pub preconditions: Vec<String>,
    pub steps: Vec<String>,
    pub evidence: Vec<PlaybookEvidenceRef>,
    pub version: i64,
    pub status: String,
    pub success_count: i64,
    pub failure_count: i64,
    pub last_verified_at_ms: Option<i64>,
    pub superseded_by: Option<String>,
    pub replay_result: serde_json::Value,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewAgentPlaybook {
    pub name: String,
    pub goal: String,
    #[serde(default)]
    pub preconditions: Vec<String>,
    pub steps: Vec<String>,
    pub evidence: Vec<PlaybookEvidenceRef>,
    #[serde(default)]
    pub creator_agent_id: Option<String>,
    #[serde(default)]
    pub run_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaybookRun {
    pub id: String,
    pub playbook_id: String,
    pub run_id: Option<String>,
    pub episode_id: Option<String>,
    pub outcome: String,
    pub evidence: Vec<PlaybookEvidenceRef>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaybookPromotionProposal {
    pub id: String,
    pub playbook_id: String,
    pub from_agent_id: Option<String>,
    pub to_agent_id: Option<String>,
    pub destination: String,
    pub status: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaybookAdmission {
    pub playbook: AgentPlaybook,
    pub admitted: bool,
    pub reason: String,
    pub step_coverage: usize,
    pub steps_mapped: usize,
    pub steps_unmapped: usize,
    pub steps_total: usize,
    pub first_missing_step: Option<usize>,
    pub fixture_id: Option<String>,
}

fn parse_json<T: for<'de> Deserialize<'de> + Default>(value: String) -> T {
    serde_json::from_str(&value).unwrap_or_default()
}
fn row_playbook(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentPlaybook> {
    Ok(AgentPlaybook {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        folder_id: row.get(2)?,
        name: row.get(3)?,
        goal: row.get(4)?,
        preconditions: parse_json(row.get(5)?),
        steps: parse_json(row.get(6)?),
        evidence: parse_json(row.get(7)?),
        version: row.get(8)?,
        status: row.get(9)?,
        success_count: row.get(10)?,
        failure_count: row.get(11)?,
        last_verified_at_ms: row.get(12)?,
        superseded_by: row.get(13)?,
        replay_result: parse_json(row.get(14)?),
        created_at_ms: row.get(15)?,
        updated_at_ms: row.get(16)?,
    })
}
const PLAYBOOK_COLUMNS: &str = "id,agent_id,folder_id,name,goal,preconditions_json,steps_json,evidence_json,version,status,success_count,failure_count,last_verified_at_ms,superseded_by,replay_result_json,created_at_ms,updated_at_ms";

fn bounded_text_list(
    values: &[String],
    max_items: usize,
    max_each: usize,
    allow_empty: bool,
) -> bool {
    values.len() <= max_items
        && (allow_empty || !values.is_empty())
        && values.iter().all(|v| {
            let value = v.trim();
            !value.is_empty() && value.len() <= max_each && !memory_content_looks_sensitive(value)
        })
}
fn validate_input(input: &NewAgentPlaybook) -> Result<(), StoreError> {
    if input.name.trim().is_empty()
        || input.name.len() > 120
        || input.goal.trim().is_empty()
        || input.goal.len() > 1000
        || !bounded_text_list(&input.preconditions, 16, 512, true)
        || !bounded_text_list(&input.steps, 32, 1024, false)
        || input.evidence.is_empty()
        || input.evidence.len() > 32
        || input.evidence.iter().any(|e| {
            e.id.trim().is_empty()
                || e.id.len() > 240
                || e.expected
                    .as_ref()
                    .is_some_and(|value| value.chars().count() > 200)
                || ![
                    "episode",
                    "task_result",
                    "verified_tool",
                    "owner_instruction",
                ]
                .contains(&e.kind.as_str())
        })
    {
        return Err(StoreError(PLAYBOOK_INVALID.into()));
    }
    let (pre, steps, evidence) = (
        serde_json::to_string(&input.preconditions),
        serde_json::to_string(&input.steps),
        serde_json::to_string(&input.evidence),
    );
    if pre.is_err()
        || steps.as_ref().is_err_and(|_| true)
        || evidence.is_err()
        || pre.unwrap().len() > 4096
        || steps.unwrap().len() > 8192
        || evidence.unwrap().len() > 8192
    {
        return Err(StoreError(PLAYBOOK_INVALID.into()));
    }
    Ok(())
}

fn agent_folder(
    tx: &rusqlite::Transaction<'_>,
    agent_id: &str,
) -> Result<(String, String), StoreError> {
    let row = tx.query_row(
        "SELECT a.lifetime,a.state,a.superseded_by,COALESCE(a.folder_id,bf.id) FROM agents a LEFT JOIN folders bf ON bf.bot_id=a.bot_id WHERE a.id=?1",
        [agent_id], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?))
    ).optional()?.ok_or_else(|| StoreError(AGENT_UNKNOWN.into()))?;
    if row.0 != "persistent" || row.1 != "active" || row.2.is_some() {
        return Err(StoreError(
            "Only active persistent agents can own playbooks.".into(),
        ));
    }
    row.3
        .map(|folder| (folder, row.1))
        .ok_or_else(|| StoreError("This agent has no persistent playbook folder.".into()))
}

fn actor_is_owner_or_subject(
    tx: &rusqlite::Transaction<'_>,
    subject: &str,
    actor: Option<&str>,
    run_id: Option<&str>,
) -> Result<bool, StoreError> {
    let Some(actor) = actor else {
        return Ok(true);
    }; // owner-facing route
    if actor != subject {
        return Ok(false);
    }
    let Some(run_id) = run_id else {
        return Ok(false);
    };
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM runs WHERE id=?1 AND agent_id=?2)",
        params![run_id, subject],
        |r| r.get(0),
    )?)
}

fn evidence_text(
    tx: &rusqlite::Transaction<'_>,
    agent_id: &str,
    folder_id: &str,
    evidence: &[PlaybookEvidenceRef],
    allow_owner_instruction: bool,
) -> Result<Vec<(PlaybookEvidenceRef, String)>, StoreError> {
    let mut resolved = Vec::new();
    for item in evidence {
        let text: Option<String> = match item.kind.as_str() {
            "episode" => tx.query_row("SELECT title||' '||summary FROM memory_episodes WHERE id=?1 AND agent_id=?2 AND folder_id=?3",params![item.id,agent_id,folder_id],|r|r.get(0)).optional()?,
            "task_result" => tx.query_row("SELECT ti.result_json FROM task_items ti JOIN agents a ON a.id=ti.assignee_agent_id LEFT JOIN folders f ON f.bot_id=a.bot_id WHERE ti.id=?1 AND ti.assignee_agent_id=?2 AND COALESCE(a.folder_id,f.id)=?3 AND ti.state='done' AND ti.verification='verified'",params![item.id,agent_id,folder_id],|r|r.get(0)).optional()?,
            "verified_tool" => tx.query_row("SELECT l.detail_json FROM agent_audit_log l JOIN agents a ON a.id=l.agent_id LEFT JOIN folders f ON f.bot_id=a.bot_id WHERE l.id=?1 AND l.agent_id=?2 AND COALESCE(a.folder_id,f.id)=?3 AND l.outcome='success' AND l.kind='tool_result_verified' AND json_extract(l.detail_json,'$.verified')=1",params![item.id,agent_id,folder_id],|r|r.get(0)).optional()?,
            "owner_instruction" if allow_owner_instruction => {
                let instructions: Option<String> = tx.query_row("SELECT instructions FROM agents WHERE id=?1",[agent_id],|r|r.get(0)).optional()?.flatten();
                instructions.filter(|value| value.contains(&item.id))
            }
            _ => None,
        };
        let Some(text) = text else {
            return Err(StoreError(MEMORY_EVIDENCE_INVALID.into()));
        };
        resolved.push((item.clone(), text));
    }
    Ok(resolved)
}

fn word_set(value: &str) -> std::collections::HashSet<String> {
    value
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 3)
        .map(str::to_lowercase)
        .collect()
}
fn scalar_object(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => {
            !fields.is_empty() && fields.values().all(scalar_object)
        }
        serde_json::Value::Array(_) => false,
        _ => true,
    }
}

fn json_subset(expected: &serde_json::Value, actual: &serde_json::Value) -> bool {
    let (Some(expected), Some(actual)) = (expected.as_object(), actual.as_object()) else {
        return false;
    };
    !expected.is_empty()
        && expected.iter().all(|(key, value)| {
            actual.get(key).is_some_and(|stored| match value {
                serde_json::Value::Object(_) => json_subset(value, stored),
                serde_json::Value::Array(_) => false,
                _ => value == stored,
            })
        })
}

fn expected_matches(reference: &PlaybookEvidenceRef, text: &str) -> bool {
    let Some(expected) = reference.expected.as_deref() else {
        return false;
    };
    let expected = expected.trim();
    if expected.is_empty() || expected.chars().count() > 200 {
        return false;
    }
    match reference.kind.as_str() {
        "task_result" => {
            let Ok(expected_value) = serde_json::from_str::<serde_json::Value>(expected) else {
                return false;
            };
            let Ok(stored_value) = serde_json::from_str::<serde_json::Value>(text) else {
                return false;
            };
            scalar_object(&expected_value) && json_subset(&expected_value, &stored_value)
        }
        "owner_instruction" => text.contains(expected),
        // Non-task evidence can support a mapped ref but never satisfies a step.
        _ => true,
    }
}

fn stored_outcome_failed(value: &serde_json::Value) -> bool {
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
        .any(|value| value.is_object() && stored_outcome_failed(value))
}

struct AdmissionEvaluation {
    admission: PlaybookAdmission,
    result: Option<serde_json::Value>,
}

/// Run the deterministic admission checks without changing the playbook or its history.
fn evaluate_admission_tx(
    tx: &Transaction<'_>,
    playbook: &AgentPlaybook,
    allow_owner_instruction: bool,
) -> Result<AdmissionEvaluation, StoreError> {
    let steps_total = playbook.steps.len();
    let steps_mapped = (0..steps_total)
        .filter(|step| {
            playbook
                .evidence
                .iter()
                .any(|reference| reference.step == Some(*step))
        })
        .count();
    let steps_unmapped = steps_total - steps_mapped;
    let first_missing_step = (0..steps_total).find(|step| {
        !playbook
            .evidence
            .iter()
            .any(|reference| reference.step == Some(*step))
    });

    if playbook.status == "active" {
        return Ok(AdmissionEvaluation {
            admission: PlaybookAdmission {
                playbook: playbook.clone(),
                admitted: true,
                reason: "Already admitted; replay is idempotent.".into(),
                step_coverage: steps_mapped,
                steps_mapped,
                steps_unmapped,
                steps_total,
                first_missing_step,
                fixture_id: None,
            },
            result: None,
        });
    }
    if playbook.status != "draft" {
        return Err(StoreError(PLAYBOOK_REPLAY_REFUSED.into()));
    }

    let mut reason = if first_missing_step.is_some() {
        "steps_unmapped"
    } else {
        "outcome_mismatch"
    };
    let mut with_outcome = "not_evaluated";
    let mut without_outcome = "unknown";
    let mut fixture_id = None;
    let mut resolved_step_refs: Vec<(PlaybookEvidenceRef, String)> = Vec::new();
    if first_missing_step.is_none() {
        let mut unresolved = false;
        for reference in playbook
            .evidence
            .iter()
            .filter(|reference| reference.step.is_some())
        {
            match evidence_text(
                tx,
                &playbook.agent_id,
                &playbook.folder_id,
                std::slice::from_ref(reference),
                allow_owner_instruction,
            ) {
                Ok(mut resolved) => resolved_step_refs.append(&mut resolved),
                Err(_) => {
                    unresolved = true;
                    break;
                }
            }
        }
        if unresolved {
            reason = "evidence_unresolved";
        } else {
            let mut satisfied = vec![false; steps_total];
            let mut expected_ok = true;
            for (reference, body) in &resolved_step_refs {
                let expected_valid = reference
                    .expected
                    .as_ref()
                    .is_some_and(|value| !value.trim().is_empty() && value.chars().count() <= 200);
                if !expected_valid {
                    expected_ok = false;
                    continue;
                }
                if ["task_result", "owner_instruction"].contains(&reference.kind.as_str()) {
                    let matches = expected_matches(reference, body);
                    if !matches {
                        expected_ok = false;
                    } else if let Some(step) = reference.step.filter(|step| *step < steps_total) {
                        satisfied[step] = true;
                    } else {
                        expected_ok = false;
                    }
                }
            }
            if playbook
                .evidence
                .iter()
                .any(|reference| reference.step.is_some_and(|step| step >= steps_total))
            {
                expected_ok = false;
            }
            if expected_ok && satisfied.iter().all(|matched| *matched) {
                with_outcome = "success";
                let baseline_ref = playbook
                    .evidence
                    .iter()
                    .find(|reference| reference.kind == "task_result" && reference.step.is_none())
                    .filter(|baseline| {
                        !playbook.evidence.iter().any(|reference| {
                            reference.kind == "task_result"
                                && reference.step.is_some()
                                && reference.id == baseline.id
                        })
                    });
                let baseline = if let Some(reference) = baseline_ref {
                    match evidence_text(
                        tx,
                        &playbook.agent_id,
                        &playbook.folder_id,
                        std::slice::from_ref(reference),
                        false,
                    ) {
                        Ok(mut resolved) => resolved.pop().map(|(_, body)| body),
                        Err(_) => {
                            reason = "evidence_unresolved";
                            None
                        }
                    }
                } else {
                    reason = "fixture_failed";
                    None
                };
                if reason != "evidence_unresolved" {
                    if let Some(body) = baseline {
                        fixture_id = baseline_ref.map(|reference| reference.id.clone());
                        let value =
                            serde_json::from_str::<serde_json::Value>(&body).unwrap_or_default();
                        if stored_outcome_failed(&value) {
                            without_outcome = "failure";
                            reason = "fixture_failed";
                        } else {
                            without_outcome = "success";
                            reason = "admitted";
                        }
                    } else if reason != "fixture_failed" {
                        reason = "outcome_mismatch";
                    }
                }
            } else {
                with_outcome = "mismatch";
                reason = "outcome_mismatch";
            }
        }
    }
    let admitted = reason == "admitted";
    let result = serde_json::json!({
        "method": "per_step_stored_evidence_v1",
        "steps_total": steps_total,
        "steps_mapped": steps_mapped,
        "steps_unmapped": steps_unmapped,
        "first_missing_step": first_missing_step,
        "with_outcome": with_outcome,
        "without_outcome": without_outcome,
        "fixture_id": fixture_id.clone(),
        "admitted": admitted,
        "provider_called": false,
        "executed": false,
        "reason": reason
    });
    Ok(AdmissionEvaluation {
        admission: PlaybookAdmission {
            playbook: playbook.clone(),
            admitted,
            reason: reason.into(),
            step_coverage: steps_mapped,
            steps_mapped,
            steps_unmapped,
            steps_total,
            first_missing_step,
            fixture_id,
        },
        result: Some(result),
    })
}

impl Store {
    pub async fn list_agent_playbooks(
        &self,
        agent_id: String,
    ) -> Result<Vec<AgentPlaybook>, StoreError> {
        self.call(move |c| { let mut q=c.prepare(&format!("SELECT {PLAYBOOK_COLUMNS} FROM memory_playbooks WHERE agent_id=?1 ORDER BY name,version DESC"))?; q.query_map([agent_id],row_playbook)?.collect::<Result<Vec<_>,_>>().map_err(Into::into) }).await
    }
    pub async fn agent_playbooks_prompt_read(
        &self,
        agent_id: String,
        prompt: String,
    ) -> Result<Vec<AgentPlaybook>, StoreError> {
        self.call(move |c| {
            let query=word_set(&prompt);
            let mut q=c.prepare(&format!("SELECT {PLAYBOOK_COLUMNS} FROM memory_playbooks WHERE agent_id=?1 AND status='active' ORDER BY updated_at_ms DESC,id LIMIT 100"))?;
            let rows=q.query_map([agent_id],row_playbook)?.collect::<Result<Vec<_>,_>>()?;
            let mut ranked:Vec<(usize,AgentPlaybook)>=rows.into_iter().map(|p| {
                let words=word_set(&format!("{} {} {} {}",p.name,p.goal,p.preconditions.join(" "),p.steps.join(" ")));
                let score=words.intersection(&query).count(); (score,p)
            }).filter(|(score,_)|*score>0).collect();
            ranked.sort_by(|a,b|b.0.cmp(&a.0).then_with(||b.1.updated_at_ms.cmp(&a.1.updated_at_ms)).then_with(||a.1.id.cmp(&b.1.id)));
            Ok(ranked.into_iter().take(2).map(|(_,p)|p).collect())
        }).await
    }
    pub async fn create_agent_playbook_draft(
        &self,
        agent_id: String,
        input: NewAgentPlaybook,
        now: i64,
    ) -> Result<AgentPlaybook, StoreError> {
        validate_input(&input)?;
        if input.evidence.iter().any(|e| e.kind == "owner_instruction")
            && input.creator_agent_id.is_some()
        {
            return Err(StoreError(MEMORY_EVIDENCE_INVALID.into()));
        }
        self.call(move |c| {
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if !actor_is_owner_or_subject(&tx,&agent_id,input.creator_agent_id.as_deref(),input.run_id.as_deref())? {return Err(StoreError(PLAYBOOK_FORBIDDEN.into()));}
            let (folder,_)=agent_folder(&tx,&agent_id)?;
            let evidence=evidence_text(&tx,&agent_id,&folder,&input.evidence,input.creator_agent_id.is_none())?;
            let _=evidence;
            let version: i64=tx.query_row("SELECT COALESCE(MAX(version),0)+1 FROM memory_playbooks WHERE agent_id=?1 AND name=?2",params![agent_id,input.name.trim()],|r|r.get(0))?;
            let id=Uuid::new_v4().to_string();
            tx.execute("INSERT INTO memory_playbooks(id,agent_id,folder_id,name,goal,preconditions_json,steps_json,evidence_json,version,status,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'draft',?10,?10)",params![id,agent_id,folder,input.name.trim(),input.goal.trim(),serde_json::to_string(&input.preconditions).unwrap_or_default(),serde_json::to_string(&input.steps).unwrap_or_default(),serde_json::to_string(&input.evidence).unwrap_or_default(),version,now])?;
            let p=tx.query_row(&format!("SELECT {PLAYBOOK_COLUMNS} FROM memory_playbooks WHERE id=?1"),[id],row_playbook)?;tx.commit()?;Ok(p)
        }).await
    }
    /// Atomically reuse or create a captured draft keyed by its persisted run marker.
    /// SQLite's immediate transaction serializes concurrent callers across store handles.
    pub async fn create_or_get_agent_playbook_capture(
        &self,
        agent_id: String,
        run_id: String,
        input: NewAgentPlaybook,
        now: i64,
    ) -> Result<(AgentPlaybook, bool), StoreError> {
        validate_input(&input)?;
        if input.run_id.as_deref() != Some(run_id.as_str())
            || (input.evidence.iter().any(|e| e.kind == "owner_instruction")
                && input.creator_agent_id.is_some())
        {
            return Err(StoreError(PLAYBOOK_INVALID.into()));
        }
        let marker = format!("captured_from_run={run_id}");
        if !input
            .preconditions
            .iter()
            .any(|condition| condition == &marker)
        {
            return Err(StoreError(PLAYBOOK_INVALID.into()));
        }
        self.call(move |c| {
            let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if !actor_is_owner_or_subject(
                &tx,
                &agent_id,
                input.creator_agent_id.as_deref(),
                Some(&run_id),
            )? {
                return Err(StoreError(PLAYBOOK_FORBIDDEN.into()));
            }
            let (folder, _) = agent_folder(&tx, &agent_id)?;
            let _ = evidence_text(
                &tx,
                &agent_id,
                &folder,
                &input.evidence,
                input.creator_agent_id.is_none(),
            )?;
            let existing = {
                let mut query = tx.prepare(&format!(
                    "SELECT {PLAYBOOK_COLUMNS} FROM memory_playbooks WHERE agent_id=?1 AND name=?2 AND goal=?3 ORDER BY created_at_ms,id"
                ))?;
                query
                    .query_map(params![agent_id, input.name.trim(), input.goal.trim()], row_playbook)?
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .find(|playbook| playbook.preconditions.iter().any(|value| value == &marker))
            };
            if let Some(playbook) = existing {
                tx.commit()?;
                return Ok((playbook, true));
            }
            let version: i64 = tx.query_row(
                "SELECT COALESCE(MAX(version),0)+1 FROM memory_playbooks WHERE agent_id=?1 AND name=?2",
                params![agent_id, input.name.trim()],
                |row| row.get(0),
            )?;
            let id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO memory_playbooks(id,agent_id,folder_id,name,goal,preconditions_json,steps_json,evidence_json,version,status,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'draft',?10,?10)",
                params![
                    id,
                    agent_id,
                    folder,
                    input.name.trim(),
                    input.goal.trim(),
                    serde_json::to_string(&input.preconditions).unwrap_or_default(),
                    serde_json::to_string(&input.steps).unwrap_or_default(),
                    serde_json::to_string(&input.evidence).unwrap_or_default(),
                    version,
                    now
                ],
            )?;
            let playbook = tx.query_row(
                &format!("SELECT {PLAYBOOK_COLUMNS} FROM memory_playbooks WHERE id=?1"),
                [id],
                row_playbook,
            )?;
            tx.commit()?;
            Ok((playbook, false))
        })
        .await
    }

    /// Evaluate admission without writing replay history or changing the draft.
    pub async fn evaluate_agent_playbook_admission(
        &self,
        id: String,
        actor_agent_id: Option<String>,
        run_id: Option<String>,
    ) -> Result<Option<PlaybookAdmission>, StoreError> {
        self.call(move |c| {
            let tx = c.transaction_with_behavior(TransactionBehavior::Deferred)?;
            let Some(playbook) = tx
                .query_row(
                    &format!("SELECT {PLAYBOOK_COLUMNS} FROM memory_playbooks WHERE id=?1"),
                    [&id],
                    row_playbook,
                )
                .optional()?
            else {
                return Ok(None);
            };
            if !actor_is_owner_or_subject(
                &tx,
                &playbook.agent_id,
                actor_agent_id.as_deref(),
                run_id.as_deref(),
            )? {
                return Err(StoreError(PLAYBOOK_FORBIDDEN.into()));
            }
            let evaluation = evaluate_admission_tx(&tx, &playbook, actor_agent_id.is_none())?;
            tx.commit()?;
            Ok(Some(evaluation.admission))
        })
        .await
    }

    pub async fn admit_agent_playbook(
        &self,
        id: String,
        actor_agent_id: Option<String>,
        run_id: Option<String>,
        now: i64,
    ) -> Result<Option<PlaybookAdmission>, StoreError> {
        self.call(move |c| {
            let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let Some(playbook) = tx
                .query_row(
                    &format!("SELECT {PLAYBOOK_COLUMNS} FROM memory_playbooks WHERE id=?1"),
                    [&id],
                    row_playbook,
                )
                .optional()?
            else {
                return Ok(None);
            };
            if !actor_is_owner_or_subject(
                &tx,
                &playbook.agent_id,
                actor_agent_id.as_deref(),
                run_id.as_deref(),
            )? {
                return Err(StoreError(PLAYBOOK_FORBIDDEN.into()));
            }
            let evaluation = evaluate_admission_tx(&tx, &playbook, actor_agent_id.is_none())?;
            if playbook.status == "active" {
                return Ok(Some(evaluation.admission));
            }
            let result = evaluation.result.ok_or_else(|| {
                StoreError("The deterministic admission result was unavailable.".into())
            })?;
            let result_json = result.to_string();
            let evidence_json = serde_json::to_string(&playbook.evidence).unwrap_or_default();
            let key_material = serde_json::json!({
                "playbook_id": id.as_str(),
                "evidence_json": evidence_json,
                "result": result
            })
            .to_string();
            let digest = format!("admission:{}", hex_digest(key_material.as_bytes()));
            let outcome = if evaluation.admission.admitted { "success" } else { "failure" };
            tx.execute(
                "INSERT OR IGNORE INTO memory_playbook_runs(id,playbook_id,run_id,episode_id,outcome,evidence_json,idempotency_key,created_at_ms) VALUES(?1,?2,NULL,NULL,?3,?4,?5,?6)",
                params![Uuid::new_v4().to_string(), id, outcome, result_json, digest, now],
            )?;
            if tx.changes() == 1 {
                if evaluation.admission.admitted {
                    tx.execute(
                        "UPDATE memory_playbooks SET success_count=success_count+1 WHERE id=?1",
                        [&id],
                    )?;
                } else {
                    tx.execute(
                        "UPDATE memory_playbooks SET failure_count=failure_count+1 WHERE id=?1",
                        [&id],
                    )?;
                }
            }
            tx.execute(
                "UPDATE memory_playbooks SET status=?2,last_verified_at_ms=CASE WHEN ?2='active' THEN ?3 ELSE last_verified_at_ms END,replay_result_json=?4,updated_at_ms=?3 WHERE id=?1",
                params![
                    id,
                    if evaluation.admission.admitted { "active" } else { "draft" },
                    now,
                    result_json
                ],
            )?;
            let mut admission = evaluation.admission;
            admission.playbook = tx.query_row(
                &format!("SELECT {PLAYBOOK_COLUMNS} FROM memory_playbooks WHERE id=?1"),
                [&id],
                row_playbook,
            )?;
            tx.commit()?;
            Ok(Some(admission))
        })
        .await
    }
    pub async fn record_agent_playbook_run(
        &self,
        id: String,
        actor_agent_id: String,
        run_id: String,
        outcome: String,
        evidence: Vec<PlaybookEvidenceRef>,
        now: i64,
    ) -> Result<Option<PlaybookRun>, StoreError> {
        // `evidence_json` is capped at 8192 characters by its column CHECK, so
        // the serialized payload is validated here instead of failing the insert
        // and surfacing as a server error.
        let Ok(evidence_json) = serde_json::to_string(&evidence) else {
            return Err(StoreError(PLAYBOOK_INVALID.into()));
        };
        if !["success", "failure", "partial"].contains(&outcome.as_str())
            || run_id.is_empty()
            || run_id.len() > 240
            || evidence.len() > 16
            || evidence_json.len() > 8192
            || evidence.iter().any(|e| {
                e.id.trim().is_empty()
                    || e.id.len() > 240
                    || e.expected
                        .as_ref()
                        .is_some_and(|value| value.chars().count() > 200)
            })
        {
            return Err(StoreError(PLAYBOOK_INVALID.into()));
        }
        self.call(move |c| {
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let owner:Option<(String,String)>=tx.query_row("SELECT p.agent_id,p.status FROM memory_playbooks p WHERE p.id=?1",[&id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
            let Some((owner,status))=owner else{return Ok(None)};
            if actor_agent_id!=owner || status!="active" || !tx.query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE id=?1 AND agent_id=?2)",params![run_id,owner],|r|r.get::<_,bool>(0))? {return Err(StoreError(PLAYBOOK_FORBIDDEN.into()));}
            if !evidence.is_empty() {let folder:String=tx.query_row("SELECT folder_id FROM memory_playbooks WHERE id=?1",[&id],|r|r.get(0))?;let _=evidence_text(&tx,&owner,&folder,&evidence,false)?;}
            let inserted=tx.execute("INSERT OR IGNORE INTO memory_playbook_runs(id,playbook_id,run_id,episode_id,outcome,evidence_json,idempotency_key,created_at_ms) VALUES(?1,?2,?3,NULL,?4,?5,?3,?6)",params![Uuid::new_v4().to_string(),id,run_id,outcome,evidence_json,now])?;
            if inserted==1 {match outcome.as_str(){"success"=>{tx.execute("UPDATE memory_playbooks SET success_count=success_count+1,updated_at_ms=?2 WHERE id=?1",params![id,now])?;},"failure"=>{tx.execute("UPDATE memory_playbooks SET failure_count=failure_count+1,updated_at_ms=?2 WHERE id=?1",params![id,now])?;},_=>{tx.execute("UPDATE memory_playbooks SET updated_at_ms=?2 WHERE id=?1",params![id,now])?;}}}
            let row=tx.query_row("SELECT id,playbook_id,run_id,episode_id,outcome,evidence_json,created_at_ms FROM memory_playbook_runs WHERE playbook_id=?1 AND run_id=?2",params![id,run_id],|r|Ok(PlaybookRun{id:r.get(0)?,playbook_id:r.get(1)?,run_id:r.get(2)?,episode_id:r.get(3)?,outcome:r.get(4)?,evidence:parse_json(r.get(5)?),created_at_ms:r.get(6)?}))?;
            tx.commit()?;Ok(Some(row))
        }).await
    }
    pub async fn supersede_agent_playbook(
        &self,
        id: String,
        actor_agent_id: Option<String>,
        run_id: Option<String>,
        input: NewAgentPlaybook,
        now: i64,
    ) -> Result<Option<AgentPlaybook>, StoreError> {
        validate_input(&input)?;
        if input.creator_agent_id.is_some() && input.creator_agent_id != actor_agent_id {
            return Err(StoreError(PLAYBOOK_FORBIDDEN.into()));
        }
        self.call(move |c| {
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let Some(old)=tx.query_row(&format!("SELECT {PLAYBOOK_COLUMNS} FROM memory_playbooks WHERE id=?1"),[&id],row_playbook).optional()? else{return Ok(None)};
            if !actor_is_owner_or_subject(&tx,&old.agent_id,actor_agent_id.as_deref(),run_id.as_deref())? {return Err(StoreError(PLAYBOOK_FORBIDDEN.into()));}
            if !["active","draft"].contains(&old.status.as_str()) {return Err(StoreError(PLAYBOOK_INVALID.into()));}
            let (folder,_)=agent_folder(&tx,&old.agent_id)?;
            let _=evidence_text(&tx,&old.agent_id,&folder,&input.evidence,actor_agent_id.is_none())?;
            let version=old.version+1;let new_id=Uuid::new_v4().to_string();
            tx.execute("INSERT INTO memory_playbooks(id,agent_id,folder_id,name,goal,preconditions_json,steps_json,evidence_json,version,status,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'draft',?10,?10)",params![new_id,old.agent_id,folder,input.name.trim(),input.goal.trim(),serde_json::to_string(&input.preconditions).unwrap_or_default(),serde_json::to_string(&input.steps).unwrap_or_default(),serde_json::to_string(&input.evidence).unwrap_or_default(),version,now])?;
            tx.execute("UPDATE memory_playbooks SET status='superseded',superseded_by=?2,updated_at_ms=?3 WHERE id=?1",params![id,new_id,now])?;
            let result=tx.query_row(&format!("SELECT {PLAYBOOK_COLUMNS} FROM memory_playbooks WHERE id=?1"),[new_id],row_playbook)?;
            tx.commit()?;Ok(Some(result))
        }).await
    }
    pub async fn retire_agent_playbook(
        &self,
        id: String,
        actor_agent_id: Option<String>,
        run_id: Option<String>,
        now: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |c| {let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let Some(agent):Option<String>=tx.query_row("SELECT agent_id FROM memory_playbooks WHERE id=?1",[&id],|r|r.get(0)).optional()? else{return Ok(false)};if !actor_is_owner_or_subject(&tx,&agent,actor_agent_id.as_deref(),run_id.as_deref())?{return Err(StoreError(PLAYBOOK_FORBIDDEN.into()));}tx.execute("UPDATE memory_playbooks SET status='retired',updated_at_ms=?2 WHERE id=?1 AND status IN ('active','draft')",params![id,now])?;let changed=tx.changes()==1;tx.commit()?;Ok(changed)}).await
    }
    pub async fn promote_agent_playbook(
        &self,
        id: String,
        actor_agent_id: Option<String>,
        run_id: Option<String>,
        now: i64,
    ) -> Result<Option<PlaybookPromotionProposal>, StoreError> {
        self.call(move |c| {let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let Some((agent,status)):Option<(String,String)>=tx.query_row("SELECT agent_id,status FROM memory_playbooks WHERE id=?1",[&id],|r|Ok((r.get(0)?,r.get(1)?))).optional()? else{return Ok(None)};if status!="active" || !actor_is_owner_or_subject(&tx,&agent,actor_agent_id.as_deref(),run_id.as_deref())?{return Err(StoreError(PLAYBOOK_FORBIDDEN.into()));}let (parent,kind):(Option<String>,String)=tx.query_row("SELECT parent_agent_id,kind FROM agents WHERE id=?1",[&agent],|r|Ok((r.get(0)?,r.get(1)?)))?;let destination=if parent.is_some(){"parent"}else{"owner"};let to_agent=if parent.is_some(){parent}else{None};let proposal_id=Uuid::new_v4().to_string();let _=kind;tx.execute("INSERT INTO memory_playbook_proposals(id,playbook_id,from_agent_id,to_agent_id,destination,status,created_at_ms) VALUES(?1,?2,?3,?4,?5,'pending',?6)",params![proposal_id,id,agent,to_agent,destination,now])?;let result=tx.query_row("SELECT id,playbook_id,from_agent_id,to_agent_id,destination,status,created_at_ms FROM memory_playbook_proposals WHERE id=?1",[proposal_id],|r|Ok(PlaybookPromotionProposal{id:r.get(0)?,playbook_id:r.get(1)?,from_agent_id:r.get(2)?,to_agent_id:r.get(3)?,destination:r.get(4)?,status:r.get(5)?,created_at_ms:r.get(6)?}))?;tx.commit()?;Ok(Some(result))}).await
    }
}

fn hex_digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    async fn fixture() -> (tempfile::TempDir, Store, AgentRecord, AgentRecord) {
        let directory = tempdir().unwrap();
        let store = Store::open(directory.path().join("playbooks.sqlite"))
            .await
            .unwrap();
        let bot = store
            .create_bot(Some("Playbook fixture".into()))
            .await
            .unwrap();
        let root = store
            .list_agents(None)
            .await
            .unwrap()
            .into_iter()
            .find(|node| node.agent.bot_id.as_deref() == Some(bot.id.as_str()))
            .unwrap()
            .agent;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(4),
                    daily_token_budget: Some(20_000),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let agent = store
            .create_agent(NewAgent {
                kind: "lead".into(),
                parent_agent_id: root.id.clone(),
                lifetime: "persistent".into(),
                name: "Release lead".into(),
                instructions: Some(
                    "Owner instruction: preserve the signed release package.".into(),
                ),
                slot_budget: 1,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();
        (directory, store, root, agent)
    }

    async fn verified_task(store: &Store, agent: &AgentRecord, id: &str, result: &str, now: i64) {
        let group = format!("group-{id}");
        let item = id.to_owned();
        let agent_id = agent.id.clone();
        let result = result.to_owned();
        store.call(move |c| {
            c.execute("INSERT INTO task_groups(id,lead_agent_id,parent_group_id,title,goal,state,priority,budget_tokens,spent_tokens,deadline_ms,created_at_ms,updated_at_ms) VALUES(?1,?2,NULL,'Release','Release work','active',3,1000,0,NULL,?3,?3)",params![group,agent_id,now])?;
            c.execute("INSERT INTO task_items(id,group_id,parent_item_id,title,goal,acceptance,state,assignee_agent_id,budget_tokens,spent_tokens,result_json,verification,verified_by_agent_id,attempts,created_at_ms,updated_at_ms) VALUES(?1,?2,NULL,'Verify signed package','Check signed release package','Verified package result','done',?3,100,10,?4,'verified',?3,1,?5,?5)",params![item,group,agent_id,result,now])?;
            Ok(())
        }).await.unwrap();
    }

    fn evidence_ref(
        kind: &str,
        id: &str,
        step: Option<usize>,
        expected: Option<&str>,
    ) -> PlaybookEvidenceRef {
        PlaybookEvidenceRef {
            kind: kind.into(),
            id: id.into(),
            step,
            expected: expected.map(str::to_owned),
        }
    }

    fn input_with_evidence(
        name: &str,
        steps: Vec<String>,
        evidence: Vec<PlaybookEvidenceRef>,
    ) -> NewAgentPlaybook {
        NewAgentPlaybook {
            name: name.into(),
            goal: "Prepare a verified release".into(),
            preconditions: vec!["package is ready".into()],
            steps,
            evidence,
            creator_agent_id: None,
            run_id: None,
        }
    }

    fn input(name: &str, evidence_kind: &str, evidence_id: &str) -> NewAgentPlaybook {
        input_with_evidence(
            name,
            vec!["check the signed package".into()],
            vec![evidence_ref(
                evidence_kind,
                evidence_id,
                Some(0),
                Some(r#"{"success":true}"#),
            )],
        )
    }

    async fn replace_evidence(
        store: &Store,
        playbook_id: &str,
        evidence: Vec<PlaybookEvidenceRef>,
    ) {
        let playbook_id = playbook_id.to_owned();
        let evidence_json = serde_json::to_string(&evidence).unwrap();
        store
            .call(move |c| {
                c.execute(
                    "UPDATE memory_playbooks SET evidence_json=?1 WHERE id=?2",
                    params![evidence_json, playbook_id],
                )?;
                Ok(())
            })
            .await
            .unwrap();
    }

    async fn admission_run(store: &Store, playbook_id: &str) -> (i64, String) {
        let playbook_id = playbook_id.to_owned();
        store.call(move |c| {
            c.query_row(
                "SELECT COUNT(*),COALESCE(MAX(evidence_json),'') FROM memory_playbook_runs WHERE playbook_id=?1 AND run_id IS NULL",
                [playbook_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            ).map_err(Into::into)
        }).await.unwrap()
    }

    #[tokio::test]
    async fn per_step_matching_stored_outcomes_admit_and_are_idempotent() {
        let (_directory, store, _root, agent) = fixture().await;
        verified_task(&store, &agent, "step-result-0", r#"{"success":true}"#, 1).await;
        verified_task(
            &store,
            &agent,
            "step-result-1",
            r#"{"outcome":"completed"}"#,
            2,
        )
        .await;
        verified_task(&store, &agent, "baseline-result", r#"{"success":true}"#, 3).await;
        let draft = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input_with_evidence(
                    "Two-step release",
                    vec!["check readiness".into(), "confirm completion".into()],
                    vec![
                        evidence_ref("task_result", "baseline-result", None, None),
                        evidence_ref(
                            "task_result",
                            "step-result-0",
                            Some(0),
                            Some(r#"{"success":true}"#),
                        ),
                        evidence_ref(
                            "task_result",
                            "step-result-1",
                            Some(1),
                            Some(r#"{"outcome":"completed"}"#),
                        ),
                    ],
                ),
                4,
            )
            .await
            .unwrap();

        let first = store
            .admit_agent_playbook(draft.id.clone(), None, None, 5)
            .await
            .unwrap()
            .unwrap();
        assert!(first.admitted, "{}", first.reason);
        assert_eq!(first.reason, "admitted");
        assert_eq!(
            (first.steps_mapped, first.steps_unmapped, first.steps_total),
            (2, 0, 2)
        );
        assert_eq!(first.first_missing_step, None);
        assert_eq!(first.playbook.status, "active");
        assert_eq!(first.playbook.last_verified_at_ms, Some(5));
        let result = &first.playbook.replay_result;
        assert_eq!(result["method"], "per_step_stored_evidence_v1");
        assert_eq!(result["with_outcome"], "success");
        assert_eq!(result["without_outcome"], "success");
        assert_eq!(result["provider_called"], false);
        assert_eq!(result["executed"], false);
        let (run_count, run_evidence_json) = admission_run(&store, &draft.id).await;
        assert_eq!(run_count, 1);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&run_evidence_json).unwrap(),
            *result
        );

        let second = store
            .admit_agent_playbook(draft.id.clone(), None, None, 6)
            .await
            .unwrap()
            .unwrap();
        assert!(second.admitted);
        assert_eq!(second.playbook.success_count, 1);
        assert_eq!(second.playbook.failure_count, 0);
        assert_eq!(admission_run(&store, &draft.id).await.0, 1);
        assert!(
            store
                .agent_playbooks_prompt_read(agent.id, "release readiness".into())
                .await
                .unwrap()
                .iter()
                .any(|p| p.id == draft.id)
        );
    }

    #[tokio::test]
    async fn unmapped_step_reports_first_missing_index_and_keeps_draft() {
        let (_directory, store, _root, agent) = fixture().await;
        verified_task(&store, &agent, "mapped-only-zero", r#"{"success":true}"#, 1).await;
        let draft = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input_with_evidence(
                    "Missing step",
                    vec!["step zero".into(), "step one".into()],
                    vec![evidence_ref(
                        "task_result",
                        "mapped-only-zero",
                        Some(0),
                        Some(r#"{"success":true}"#),
                    )],
                ),
                2,
            )
            .await
            .unwrap();
        let admission = store
            .admit_agent_playbook(draft.id, None, None, 3)
            .await
            .unwrap()
            .unwrap();
        assert!(!admission.admitted);
        assert_eq!(admission.reason, "steps_unmapped");
        assert_eq!(
            (
                admission.steps_mapped,
                admission.steps_unmapped,
                admission.steps_total
            ),
            (1, 1, 2)
        );
        assert_eq!(admission.first_missing_step, Some(1));
        assert_eq!(admission.playbook.status, "draft");
        assert_eq!(admission.playbook.replay_result["first_missing_step"], 1);
    }

    #[tokio::test]
    async fn missing_and_foreign_step_evidence_are_unresolved() {
        let (_directory, store, root, agent) = fixture().await;
        verified_task(
            &store,
            &agent,
            "local-missing-ref",
            r#"{"success":true}"#,
            1,
        )
        .await;
        verified_task(
            &store,
            &agent,
            "local-foreign-ref",
            r#"{"success":true}"#,
            2,
        )
        .await;
        verified_task(
            &store,
            &root,
            "foreign-task-result",
            r#"{"success":true}"#,
            3,
        )
        .await;

        let missing = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input("Missing evidence", "task_result", "local-missing-ref"),
                4,
            )
            .await
            .unwrap();
        replace_evidence(
            &store,
            &missing.id,
            vec![evidence_ref(
                "task_result",
                "missing-task-result",
                Some(0),
                Some(r#"{"success":true}"#),
            )],
        )
        .await;
        let missing_result = store
            .admit_agent_playbook(missing.id, None, None, 5)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(missing_result.reason, "evidence_unresolved");
        assert_eq!(missing_result.playbook.status, "draft");

        let foreign = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input("Foreign evidence", "task_result", "local-foreign-ref"),
                6,
            )
            .await
            .unwrap();
        replace_evidence(
            &store,
            &foreign.id,
            vec![evidence_ref(
                "task_result",
                "foreign-task-result",
                Some(0),
                Some(r#"{"success":true}"#),
            )],
        )
        .await;
        let foreign_result = store
            .admit_agent_playbook(foreign.id, None, None, 7)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(foreign_result.reason, "evidence_unresolved");
        assert_eq!(foreign_result.playbook.status, "draft");
    }

    #[tokio::test]
    async fn mismatched_expected_value_keeps_draft() {
        let (_directory, store, _root, agent) = fixture().await;
        verified_task(
            &store,
            &agent,
            "mismatch-result",
            r#"{"success":true,"outcome":"completed"}"#,
            1,
        )
        .await;
        let draft = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input_with_evidence(
                    "Mismatched outcome",
                    vec!["confirm completion".into()],
                    vec![evidence_ref(
                        "task_result",
                        "mismatch-result",
                        Some(0),
                        Some(r#"{"outcome":"failed"}"#),
                    )],
                ),
                2,
            )
            .await
            .unwrap();
        let admission = store
            .admit_agent_playbook(draft.id, None, None, 3)
            .await
            .unwrap()
            .unwrap();
        assert!(!admission.admitted);
        assert_eq!(admission.reason, "outcome_mismatch");
        assert_eq!(admission.playbook.status, "draft");
    }

    #[tokio::test]
    async fn stored_failing_baseline_keeps_draft() {
        let (_directory, store, _root, agent) = fixture().await;
        verified_task(&store, &agent, "failing-result", r#"{"success":false}"#, 1).await;
        verified_task(
            &store,
            &agent,
            "passing-step-result",
            r#"{"success":true}"#,
            1,
        )
        .await;
        // The failing stored result is the unmapped baseline, so it is the
        // without-candidate counterfactual the admission compares against.
        let draft = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input_with_evidence(
                    "Failing baseline",
                    vec!["check failure state".into()],
                    vec![
                        evidence_ref("task_result", "failing-result", None, None),
                        evidence_ref(
                            "task_result",
                            "passing-step-result",
                            Some(0),
                            Some(r#"{"success":true}"#),
                        ),
                    ],
                ),
                2,
            )
            .await
            .unwrap();
        let admission = store
            .admit_agent_playbook(draft.id, None, None, 3)
            .await
            .unwrap()
            .unwrap();
        assert!(!admission.admitted);
        assert_eq!(admission.reason, "fixture_failed");
        assert_eq!(admission.playbook.status, "draft");
        assert_eq!(
            admission.playbook.replay_result["without_outcome"],
            "failure"
        );
    }

    #[tokio::test]
    async fn legacy_evidence_without_step_does_not_promote() {
        let (_directory, store, _root, agent) = fixture().await;
        verified_task(&store, &agent, "legacy-result", r#"{"success":true}"#, 1).await;
        let legacy: PlaybookEvidenceRef =
            serde_json::from_str(r#"{"kind":"task_result","id":"legacy-result"}"#).unwrap();
        assert_eq!(legacy.step, None);
        assert_eq!(legacy.expected, None);
        let draft = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input_with_evidence("Legacy draft", vec!["check result".into()], vec![legacy]),
                2,
            )
            .await
            .unwrap();
        let admission = store
            .admit_agent_playbook(draft.id, None, None, 3)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(admission.reason, "steps_unmapped");
        assert_eq!(admission.first_missing_step, Some(0));
        assert_eq!(admission.playbook.status, "draft");
    }

    #[tokio::test]
    async fn a_step_mapped_result_cannot_stand_in_for_the_without_candidate_baseline() {
        let (_directory, store, _root, agent) = fixture().await;
        verified_task(&store, &agent, "only-step-result", r#"{"success":true}"#, 1).await;
        let draft = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input_with_evidence(
                    "No baseline",
                    vec!["check readiness".into()],
                    vec![evidence_ref(
                        "task_result",
                        "only-step-result",
                        Some(0),
                        Some(r#"{"success":true}"#),
                    )],
                ),
                2,
            )
            .await
            .unwrap();
        let admission = store
            .admit_agent_playbook(draft.id.clone(), None, None, 3)
            .await
            .unwrap()
            .unwrap();
        assert!(!admission.admitted, "{}", admission.reason);
        assert_eq!(admission.reason, "fixture_failed");
        assert_eq!(admission.playbook.status, "draft");
        assert_eq!(admission.playbook.success_count, 0);
        assert_eq!(admission.playbook.failure_count, 1);
        let result = &admission.playbook.replay_result;
        assert_eq!(result["without_outcome"], "unknown");
        assert_eq!(result["with_outcome"], "success");
        assert_eq!(result["admitted"], false);
    }

    #[tokio::test]
    async fn a_baseline_that_aliases_a_mapped_step_result_keeps_draft() {
        let (_directory, store, _root, agent) = fixture().await;
        verified_task(&store, &agent, "shared-result", r#"{"success":true}"#, 1).await;
        // The same stored row is submitted twice: once as the step evidence and
        // once as the unmapped baseline. That proves nothing, so it is refused.
        let draft = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input_with_evidence(
                    "Aliased baseline",
                    vec!["check readiness".into()],
                    vec![
                        evidence_ref(
                            "task_result",
                            "shared-result",
                            None,
                            Some(r#"{"success":true}"#),
                        ),
                        evidence_ref(
                            "task_result",
                            "shared-result",
                            Some(0),
                            Some(r#"{"success":true}"#),
                        ),
                    ],
                ),
                2,
            )
            .await
            .unwrap();
        let admission = store
            .admit_agent_playbook(draft.id, None, None, 3)
            .await
            .unwrap()
            .unwrap();
        assert!(!admission.admitted, "{}", admission.reason);
        assert_eq!(admission.reason, "fixture_failed");
        assert_eq!(admission.playbook.status, "draft");
    }

    #[tokio::test]
    async fn previously_active_legacy_playbook_stays_active_and_retrievable() {
        let (_directory, store, _root, agent) = fixture().await;
        verified_task(
            &store,
            &agent,
            "legacy-active-result",
            r#"{"success":true}"#,
            1,
        )
        .await;
        let draft = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input("Old active release", "task_result", "legacy-active-result"),
                2,
            )
            .await
            .unwrap();
        let id = draft.id.clone();
        store
            .call(move |c| {
                c.execute(
                    "UPDATE memory_playbooks SET status='active',evidence_json=?1 WHERE id=?2",
                    params![
                        r#"[{"kind":"task_result","id":"legacy-active-result"}]"#,
                        id
                    ],
                )?;
                Ok(())
            })
            .await
            .unwrap();
        let admission = store
            .admit_agent_playbook(draft.id.clone(), None, None, 3)
            .await
            .unwrap()
            .unwrap();
        assert!(admission.admitted);
        assert_eq!(admission.playbook.status, "active");
        assert_eq!(admission.steps_unmapped, 1);
        assert_eq!(admission.playbook.success_count, 0);
        assert_eq!(admission.playbook.evidence[0].step, None);
        assert!(
            store
                .agent_playbooks_prompt_read(agent.id, "verified release".into())
                .await
                .unwrap()
                .iter()
                .any(|p| p.id == draft.id)
        );
    }

    #[tokio::test]
    async fn drafts_require_stored_evidence_and_only_verified_task_replay_admits() {
        let (_directory, store, root, agent) = fixture().await;
        let folder = agent.folder_id.clone().unwrap();
        store.call({let agent=agent.id.clone();let folder=folder.clone();move |c|{
            c.execute("INSERT INTO memory_episodes(id,agent_id,scope,folder_id,title,summary,source,started_at_ms,ended_at_ms,created_at_ms) VALUES('episode-release',?1,'project',?2,'Release completed','The signed release package was checked and verified.','task',1,2,2)",params![agent,folder])?;Ok(())
        }}).await.unwrap();
        let episode = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input("Episode draft", "episode", "episode-release"),
                3,
            )
            .await
            .unwrap();
        assert_eq!(episode.status, "draft");
        assert!(
            store
                .agent_playbooks_prompt_read(agent.id.clone(), "release signed package".into())
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .create_agent_playbook_draft(
                    agent.id.clone(),
                    input("Prose only", "task_result", "agent prose only"),
                    3
                )
                .await
                .is_err()
        );

        verified_task(
            &store,
            &agent,
            "verified-release",
            r#"{"summary":"The signed package check passed and was verified.","success":true}"#,
            4,
        )
        .await;
        verified_task(
            &store,
            &agent,
            "verified-release-baseline",
            r#"{"summary":"The signed package check passed and was verified.","success":true}"#,
            4,
        )
        .await;
        let draft = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input_with_evidence(
                    "Verified release",
                    vec!["check the signed package".into()],
                    vec![
                        evidence_ref("task_result", "verified-release-baseline", None, None),
                        evidence_ref(
                            "task_result",
                            "verified-release",
                            Some(0),
                            Some(r#"{"success":true}"#),
                        ),
                    ],
                ),
                5,
            )
            .await
            .unwrap();
        let first = store
            .admit_agent_playbook(draft.id.clone(), None, None, 6)
            .await
            .unwrap()
            .unwrap();
        assert!(first.admitted, "{}", first.reason);
        assert_eq!(first.step_coverage, 1);
        assert_eq!(first.playbook.status, "active");
        assert_eq!(first.playbook.success_count, 1);
        let second = store
            .admit_agent_playbook(draft.id.clone(), None, None, 7)
            .await
            .unwrap()
            .unwrap();
        assert!(second.admitted);
        assert_eq!(
            second.playbook.success_count, 1,
            "replaying the same stored fixture must be idempotent"
        );
        assert!(
            store
                .agent_playbooks_prompt_read(agent.id.clone(), "signed package".into())
                .await
                .unwrap()
                .iter()
                .any(|p| p.id == draft.id)
        );
        assert!(
            !store
                .can_view_agent_memory(agent.id.clone(), root.id.clone())
                .await
                .unwrap()
        );
        assert!(
            store
                .can_view_agent_memory(root.id.clone(), agent.id.clone())
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn versions_retire_and_run_history_are_auditable_and_idempotent() {
        let (_directory, store, root, agent) = fixture().await;
        verified_task(
            &store,
            &agent,
            "version-task",
            r#"{"summary":"The signed package check passed.","success":true}"#,
            10,
        )
        .await;
        verified_task(
            &store,
            &agent,
            "version-task-baseline",
            r#"{"summary":"The signed package check passed.","success":true}"#,
            10,
        )
        .await;
        let draft = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input_with_evidence(
                    "Release",
                    vec!["check the signed package".into()],
                    vec![
                        evidence_ref("task_result", "version-task-baseline", None, None),
                        evidence_ref(
                            "task_result",
                            "version-task",
                            Some(0),
                            Some(r#"{"success":true}"#),
                        ),
                    ],
                ),
                11,
            )
            .await
            .unwrap();
        let admission = store
            .admit_agent_playbook(draft.id.clone(), None, None, 12)
            .await
            .unwrap()
            .unwrap();
        assert!(admission.admitted);
        let run = store
            .begin_run(BeginRun {
                conversation_id: agent.conversation_id.clone().unwrap(),
                user_content: "verify a release".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap();
        let logged = store
            .record_agent_playbook_run(
                draft.id.clone(),
                agent.id.clone(),
                run.run.id.clone(),
                "success".into(),
                vec![],
                13,
            )
            .await
            .unwrap()
            .unwrap();
        let retry = store
            .record_agent_playbook_run(
                draft.id.clone(),
                agent.id.clone(),
                run.run.id.clone(),
                "success".into(),
                vec![],
                14,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(logged.id, retry.id);
        let current = store
            .list_agent_playbooks(agent.id.clone())
            .await
            .unwrap()
            .into_iter()
            .find(|p| p.id == draft.id)
            .unwrap();
        assert_eq!(current.success_count, 2);
        let proposal = store
            .promote_agent_playbook(
                draft.id.clone(),
                Some(agent.id.clone()),
                Some(run.run.id.clone()),
                15,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(proposal.destination, "parent");
        assert_eq!(proposal.to_agent_id.as_deref(), Some(root.id.as_str()));
        assert!(
            store
                .list_agent_playbooks(root.id.clone())
                .await
                .unwrap()
                .is_empty(),
            "promotion is a proposal, never a copy"
        );

        let next = store
            .supersede_agent_playbook(
                draft.id.clone(),
                None,
                None,
                input("Release", "task_result", "version-task"),
                16,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(next.version, draft.version + 1);
        assert_eq!(next.status, "draft");
        let old = store
            .list_agent_playbooks(agent.id.clone())
            .await
            .unwrap()
            .into_iter()
            .find(|p| p.id == draft.id)
            .unwrap();
        assert_eq!(old.status, "superseded");
        assert_eq!(old.superseded_by.as_deref(), Some(next.id.as_str()));
        assert!(
            store
                .retire_agent_playbook(next.id.clone(), None, None, 17)
                .await
                .unwrap()
        );
        let rows = store.list_agent_playbooks(agent.id.clone()).await.unwrap();
        assert!(
            rows.iter()
                .any(|p| p.id == next.id && p.status == "retired")
        );
        assert!(
            store
                .agent_playbooks_prompt_read(agent.id, "release package".into())
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn run_evidence_outside_the_field_bounds_is_a_validation_error() {
        let (_directory, store, _root, agent) = fixture().await;
        // `expected` is capped at 200 characters and `evidence_json` at 8192;
        // oversized refs are refused before the insert can fail the column CHECK
        // and surface as a server error.
        let oversized = "x".repeat(9000);
        let error = store
            .record_agent_playbook_run(
                "any-playbook".into(),
                agent.id.clone(),
                "run-1".into(),
                "success".into(),
                vec![evidence_ref(
                    "task_result",
                    "shared-result",
                    None,
                    Some(oversized.as_str()),
                )],
                1,
            )
            .await
            .unwrap_err();
        assert_eq!(error.0, PLAYBOOK_INVALID);
    }

    #[tokio::test]
    async fn replay_fails_closed_on_unverified_or_non_regressing_evidence_gaps() {
        let (_directory, store, _root, agent) = fixture().await;
        let group = "group-unverified";
        store.call({let agent=agent.id.clone();move |c|{
            c.execute("INSERT INTO task_groups(id,lead_agent_id,title,goal,state,priority,budget_tokens,spent_tokens,created_at_ms,updated_at_ms) VALUES(?1,?2,'Unverified','Unverified work','active',3,100,0,1,1)",params![group,agent])?;
            c.execute("INSERT INTO task_items(id,group_id,title,goal,acceptance,state,assignee_agent_id,result_json,verification,attempts,created_at_ms,updated_at_ms) VALUES('unverified-task',?1,'Unverified','Goal','Check','done',?2,'{\"summary\":\"signed package checked\",\"success\":true}','unverified',1,1,1)",params![group,agent])?;Ok(())
        }}).await.unwrap();
        assert!(
            store
                .create_agent_playbook_draft(
                    agent.id.clone(),
                    input("Unverified", "task_result", "unverified-task"),
                    2
                )
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn deleting_a_bot_whose_lead_owns_an_admitted_playbook_succeeds() {
        let (_directory, store, root, agent) = fixture().await;
        let bot_id = root.bot_id.clone().unwrap();
        verified_task(&store, &agent, "baseline-result", r#"{"success":true}"#, 1).await;
        verified_task(&store, &agent, "step-result-0", r#"{"success":true}"#, 2).await;
        let draft = store
            .create_agent_playbook_draft(
                agent.id.clone(),
                input_with_evidence(
                    "Release playbook",
                    vec!["check the signed package".into()],
                    vec![
                        evidence_ref("task_result", "baseline-result", None, None),
                        evidence_ref(
                            "task_result",
                            "step-result-0",
                            Some(0),
                            Some(r#"{"success":true}"#),
                        ),
                    ],
                ),
                3,
            )
            .await
            .unwrap();
        let admitted = store
            .admit_agent_playbook(draft.id.clone(), None, None, 4)
            .await
            .unwrap()
            .unwrap();
        assert!(admitted.admitted, "{}", admitted.reason);
        let (run_count, _) = admission_run(&store, &draft.id).await;
        assert_eq!(run_count, 1);

        // The admission run must not block the bot's own deletion: a playbook
        // that lives on an agent goes with the agent.
        assert!(store.delete_bot(bot_id).await.unwrap());
        let remaining = store
            .call(|connection| {
                let playbooks: i64 =
                    connection.query_row("SELECT COUNT(*) FROM memory_playbooks", [], |row| {
                        row.get(0)
                    })?;
                let runs: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM memory_playbook_runs",
                    [],
                    |row| row.get(0),
                )?;
                let proposals: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM memory_playbook_proposals",
                    [],
                    |row| row.get(0),
                )?;
                Ok((playbooks, runs, proposals))
            })
            .await
            .unwrap();
        assert_eq!(remaining, (0, 0, 0));
    }
}
