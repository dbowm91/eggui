//! Durable M019 candidate, edit and canary lifecycle storage.
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{MemoryHarnessConfig, Store, StoreError, now_ms};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryHarnessCandidate {
    pub id: String,
    pub bot_id: String,
    pub base_profile_id: String,
    pub candidate_config_json: String,
    pub model_key: String,
    pub group_id: Option<String>,
    pub item_id: Option<String>,
    pub problem_key: String,
    pub rationale: String,
    pub predicted_outcome: String,
    pub status: String,
    pub evaluation_run_id: Option<String>,
    pub applied_profile_id: Option<String>,
    pub previous_profile_id: Option<String>,
    pub canary_until_ms: Option<i64>,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    pub settled_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryHarnessEdit {
    pub id: String,
    pub candidate_id: Option<String>,
    pub bot_id: String,
    pub profile_id: Option<String>,
    pub previous_profile_id: Option<String>,
    pub model_key: String,
    pub group_id: Option<String>,
    pub item_id: Option<String>,
    pub problem_key: String,
    pub rationale: String,
    pub predicted_outcome: String,
    pub observed_outcome: Option<String>,
    pub evaluation_context_json: String,
    pub evidence_json: String,
    pub decision: String,
    pub canary_result: Option<String>,
    pub created_at_ms: i64,
    pub applied_at_ms: Option<i64>,
    pub settled_at_ms: Option<i64>,
}

fn candidate_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryHarnessCandidate> {
    Ok(MemoryHarnessCandidate {
        id: r.get(0)?,
        bot_id: r.get(1)?,
        base_profile_id: r.get(2)?,
        candidate_config_json: r.get(3)?,
        model_key: r.get(4)?,
        group_id: r.get(5)?,
        item_id: r.get(6)?,
        problem_key: r.get(7)?,
        rationale: r.get(8)?,
        predicted_outcome: r.get(9)?,
        status: r.get(10)?,
        evaluation_run_id: r.get(11)?,
        applied_profile_id: r.get(12)?,
        previous_profile_id: r.get(13)?,
        canary_until_ms: r.get(14)?,
        created_at_ms: r.get(15)?,
        expires_at_ms: r.get(16)?,
        settled_at_ms: r.get(17)?,
    })
}
fn edit_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryHarnessEdit> {
    Ok(MemoryHarnessEdit {
        id: r.get(0)?,
        candidate_id: r.get(1)?,
        bot_id: r.get(2)?,
        profile_id: r.get(3)?,
        previous_profile_id: r.get(4)?,
        model_key: r.get(5)?,
        group_id: r.get(6)?,
        item_id: r.get(7)?,
        problem_key: r.get(8)?,
        rationale: r.get(9)?,
        predicted_outcome: r.get(10)?,
        observed_outcome: r.get(11)?,
        evaluation_context_json: r.get(12)?,
        evidence_json: r.get(13)?,
        decision: r.get(14)?,
        canary_result: r.get(15)?,
        created_at_ms: r.get(16)?,
        applied_at_ms: r.get(17)?,
        settled_at_ms: r.get(18)?,
    })
}
const CANDIDATE_COLUMNS: &str = "id,bot_id,base_profile_id,candidate_config_json,model_key,group_id,item_id,problem_key,rationale,predicted_outcome,status,evaluation_run_id,applied_profile_id,previous_profile_id,canary_until_ms,created_at_ms,expires_at_ms,settled_at_ms";
const EDIT_COLUMNS: &str = "id,candidate_id,bot_id,profile_id,previous_profile_id,model_key,group_id,item_id,problem_key,rationale,predicted_outcome,observed_outcome,evaluation_context_json,evidence_json,decision,canary_result,created_at_ms,applied_at_ms,settled_at_ms";

impl Store {
    #[allow(clippy::too_many_arguments)]
    pub async fn create_memory_harness_candidate(
        &self,
        bot_id: String,
        base_profile_id: String,
        config_json: String,
        model_key: String,
        group_id: Option<String>,
        problem_key: String,
        rationale: String,
        predicted: String,
        now_ms: i64,
        expires_at_ms: i64,
    ) -> Result<MemoryHarnessCandidate, StoreError> {
        let id = Uuid::new_v4().to_string();
        let edit_id = Uuid::new_v4().to_string();
        self.call(move |c| {
            if MemoryHarnessConfig::parse_json(&config_json).is_err()
                || model_key.is_empty() || model_key.len()>240
                || problem_key.is_empty() || problem_key.len()>200 || rationale.is_empty()
                || rationale.len()>2000 || predicted.is_empty() || predicted.len()>2000
                || expires_at_ms<=now_ms { return Err(StoreError("Invalid memory harness candidate.".into())); }
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute("INSERT INTO memory_harness_candidates(id,bot_id,base_profile_id,candidate_config_json,model_key,group_id,problem_key,rationale,predicted_outcome,status,created_at_ms,expires_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'candidate',?10,?11)",params![id,bot_id,base_profile_id,config_json,model_key,group_id,problem_key,rationale,predicted,now_ms,expires_at_ms])?;
            tx.execute("INSERT INTO memory_harness_edits(id,candidate_id,bot_id,model_key,group_id,problem_key,rationale,predicted_outcome,decision,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'proposed',?9)",params![edit_id,id,bot_id,model_key,group_id,problem_key,rationale,predicted,now_ms])?;
            let row=tx.query_row(&format!("SELECT {CANDIDATE_COLUMNS} FROM memory_harness_candidates WHERE id=?1"),[&id],candidate_row)?;
            tx.commit()?; Ok(row)
        }).await
    }

    pub async fn link_memory_harness_candidate_item(
        &self,
        candidate_id: String,
        item_id: String,
    ) -> Result<bool, StoreError> {
        self.call(move |c| { let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let changed=tx.execute("UPDATE memory_harness_candidates SET item_id=?2 WHERE id=?1 AND status='candidate'",params![candidate_id,item_id])?;
            if changed==1 { tx.execute("UPDATE memory_harness_edits SET item_id=?2 WHERE candidate_id=?1",params![candidate_id,item_id])?; }
            tx.commit()?; Ok(changed==1)
        }).await
    }

    pub async fn mark_memory_harness_candidate_evaluating(
        &self,
        candidate_id: String,
        run_id: String,
    ) -> Result<bool, StoreError> {
        self.call(move |c| { Ok(c.execute("UPDATE memory_harness_candidates SET status='evaluating',evaluation_run_id=?2 WHERE id=?1 AND status='candidate'",params![candidate_id,run_id])?==1) }).await
    }

    pub async fn reject_memory_harness_candidate(
        &self,
        candidate_id: String,
        observed: String,
        context: String,
        evidence: String,
        now_ms: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |c| { if observed.len()>2000||context.len()>8192||evidence.len()>16384 { return Err(StoreError("Invalid memory harness evaluation record.".into())); }
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let n=tx.execute("UPDATE memory_harness_candidates SET status='rejected',settled_at_ms=?2 WHERE id=?1 AND status IN ('candidate','evaluating')",params![candidate_id,now_ms])?;
            if n==1 { tx.execute("UPDATE memory_harness_edits SET decision='rejected',observed_outcome=?2,evaluation_context_json=?3,evidence_json=?4,settled_at_ms=?5 WHERE candidate_id=?1",params![candidate_id,observed,context,evidence,now_ms])?; }
            tx.commit()?; Ok(n==1)
        }).await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn apply_memory_harness_candidate(
        &self,
        bot_id: String,
        candidate_id: String,
        profile_id: String,
        run_id: String,
        model_key: String,
        now_ms: i64,
        canary_until_ms: i64,
    ) -> Result<Option<MemoryHarnessCandidate>, StoreError> {
        self.call(move |c| { let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let candidate=tx.query_row(&format!("SELECT {CANDIDATE_COLUMNS} FROM memory_harness_candidates WHERE id=?1 AND bot_id=?2"),params![candidate_id,bot_id],candidate_row).optional()?;
            let Some(candidate)=candidate else{return Ok(None)};
            if candidate.status!="evaluating"||candidate.model_key!=model_key||canary_until_ms<=now_ms{return Err(StoreError("Memory harness candidate is no longer applicable.".into()));}
            let bot_key:(Option<String>,Option<String>)=tx.query_row("SELECT model_connection_id,model_id FROM bots WHERE id=?1",[&bot_id],|r|Ok((r.get(0)?,r.get(1)?)))?;
            let live_key=match bot_key{(Some(a),Some(b))=>format!("{a}:{b}"),_=>String::new()};
            let settings=tx.query_row("SELECT enabled,paused,active_profile_id,previous_profile_id,model_key FROM bot_memory_profiles WHERE bot_id=?1",[&bot_id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,String>(4)?))).optional()?;
            let Some((enabled,paused,active,_previous,settings_key))=settings else{return Err(StoreError("Memory harness settings are unavailable.".into()));};
            let base=active.clone().unwrap_or_else(||"default".into());
            let run_ok:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM memory_harness_runs WHERE id=?1 AND bot_id=?2 AND model_key=?3 AND status='completed' AND kind='shadow')",params![run_id,bot_id,model_key],|r|r.get(0))?;
            let profile_ok:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM memory_harness_profiles WHERE id=?1 AND status='draft' AND model_key=?2)",params![profile_id,model_key],|r|r.get(0))?;
            if live_key!=model_key||enabled==0||paused!=0||settings_key!=model_key||base!=candidate.base_profile_id||candidate.evaluation_run_id.as_deref()!=Some(run_id.as_str())||!run_ok||!profile_ok{return Err(StoreError("Memory harness candidate failed apply revalidation.".into()));}
            let prior=active.filter(|x|x!="default");
            if let Some(old)=prior.as_deref(){tx.execute("UPDATE memory_harness_profiles SET status='previous' WHERE id=?1 AND status!='retired'",[old])?;}
            tx.execute("UPDATE memory_harness_profiles SET status='active',applied_at_ms=?2,canary_until_ms=?3 WHERE id=?1",params![profile_id,now_ms,canary_until_ms])?;
            tx.execute("UPDATE bot_memory_profiles SET previous_profile_id=?2,active_profile_id=?3,updated_at_ms=?4 WHERE bot_id=?1",params![bot_id,prior,profile_id,now_ms])?;
            tx.execute("UPDATE memory_harness_candidates SET status='applied',applied_profile_id=?2,previous_profile_id=?3,canary_until_ms=?4 WHERE id=?1",params![candidate_id,profile_id,prior,canary_until_ms])?;
            tx.execute("UPDATE memory_harness_edits SET profile_id=?2,previous_profile_id=?3,decision='applied',canary_result='pending',applied_at_ms=?4 WHERE candidate_id=?1",params![candidate_id,profile_id,prior,now_ms])?;
            let updated=tx.query_row(&format!("SELECT {CANDIDATE_COLUMNS} FROM memory_harness_candidates WHERE id=?1"),[&candidate_id],candidate_row)?;
            tx.commit()?; Ok(Some(updated))
        }).await
    }

    pub async fn create_automated_memory_harness_profile(
        &self,
        name: String,
        model_key: String,
        parent_profile_id: String,
        config_json: String,
        now_ms: i64,
    ) -> Result<crate::MemoryHarnessProfile, StoreError> {
        let id = Uuid::new_v4().to_string();
        self.call(move |c| {
            if name.trim().is_empty()||name.len()>80||model_key.is_empty()||model_key.len()>240||MemoryHarnessConfig::parse_json(&config_json).is_err(){return Err(StoreError("Invalid automated memory harness profile.".into()));}
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let version:i64=tx.query_row("SELECT COALESCE(MAX(version),0)+1 FROM memory_harness_profiles WHERE name=?1 AND model_key=?2",params![name,model_key],|r|r.get(0))?;
            tx.execute("INSERT INTO memory_harness_profiles(id,name,version,status,model_key,parent_profile_id,config_json,created_by,created_at_ms) VALUES(?1,?2,?3,'draft',?4,?5,?6,'system',?7)",params![id,name.trim(),version,model_key,parent_profile_id,config_json,now_ms])?;
            let profile=tx.query_row("SELECT id,name,version,status,model_key,parent_profile_id,config_json,created_by,created_at_ms,applied_at_ms,canary_until_ms,retired_at_ms FROM memory_harness_profiles WHERE id=?1",[&id],|r|Ok(crate::MemoryHarnessProfile{id:r.get(0)?,name:r.get(1)?,version:r.get(2)?,status:r.get(3)?,model_key:r.get(4)?,parent_profile_id:r.get(5)?,config_json:r.get(6)?,created_by:r.get(7)?,created_at_ms:r.get(8)?,applied_at_ms:r.get(9)?,canary_until_ms:r.get(10)?,retired_at_ms:r.get(11)?}))?;
            tx.commit()?;Ok(profile)
        }).await
    }

    pub async fn list_memory_harness_canaries(
        &self,
        bot_id: String,
    ) -> Result<Vec<MemoryHarnessCandidate>, StoreError> {
        self.call(move |c| {let mut s=c.prepare(&format!("SELECT {CANDIDATE_COLUMNS} FROM memory_harness_candidates WHERE bot_id=?1 AND status='applied' AND canary_until_ms IS NOT NULL ORDER BY canary_until_ms,id LIMIT 3"))?;s.query_map([bot_id],candidate_row)?.collect::<Result<Vec<_>,_>>().map_err(Into::into)}).await
    }

    pub async fn pending_memory_harness_canaries(
        &self,
        bot_id: String,
        now_ms: i64,
    ) -> Result<Vec<MemoryHarnessCandidate>, StoreError> {
        self.call(move |c| { let mut s=c.prepare(&format!("SELECT {CANDIDATE_COLUMNS} FROM memory_harness_candidates WHERE bot_id=?1 AND status='applied' AND canary_until_ms<=?2 ORDER BY canary_until_ms,id LIMIT 3"))?;
            s.query_map(params![bot_id,now_ms],candidate_row)?.collect::<Result<Vec<_>,_>>().map_err(Into::into)
        }).await
    }

    pub async fn extend_memory_harness_canary_once(
        &self,
        candidate_id: String,
        evidence: String,
        now_ms: i64,
    ) -> Result<bool, StoreError> {
        const CANARY_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;
        self.call(move |connection| {
            if evidence.len() > 8192 {
                return Err(StoreError("Invalid canary extension evidence.".into()));
            }
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let state = tx
                .query_row(
                    "SELECT c.applied_profile_id,c.canary_until_ms,c.status,p.applied_at_ms,p.status
                     FROM memory_harness_candidates c
                     LEFT JOIN memory_harness_profiles p ON p.id=c.applied_profile_id
                     WHERE c.id=?1",
                    [&candidate_id],
                    |row| {
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get::<_, Option<i64>>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, Option<i64>>(3)?,
                            row.get::<_, Option<String>>(4)?,
                        ))
                    },
                )
                .optional()?;
            let Some((Some(profile_id), Some(until), status, Some(applied_at), Some(profile_status))) = state else {
                return Ok(false);
            };
            let original_deadline = applied_at.checked_add(CANARY_WINDOW_MS);
            if status != "applied"
                || profile_status != "active"
                || until > now_ms
                || original_deadline != Some(until)
            {
                return Ok(false);
            }
            let Some(extended_until) = until.checked_add(CANARY_WINDOW_MS) else {
                return Err(StoreError("Canary deadline overflow.".into()));
            };
            tx.execute(
                "UPDATE memory_harness_profiles SET canary_until_ms=?2 WHERE id=?1 AND status='active'",
                params![profile_id, extended_until],
            )?;
            tx.execute(
                "UPDATE memory_harness_candidates SET canary_until_ms=?2 WHERE id=?1 AND status='applied'",
                params![candidate_id, extended_until],
            )?;
            let changed = tx.execute(
                "UPDATE memory_harness_edits SET evaluation_context_json=?2,evidence_json=?2
                 WHERE candidate_id=?1 AND decision='applied' AND settled_at_ms IS NULL",
                params![candidate_id, evidence],
            )?;
            if changed != 1 {
                return Err(StoreError("Canary edit is unavailable for extension.".into()));
            }
            tx.commit()?;
            Ok(true)
        })
        .await
    }

    /// Read the persisted decision after a transient atomic-settlement failure.
    pub async fn memory_harness_canary_settlement_pending(
        &self,
        candidate_id: String,
    ) -> Result<Option<(String, String, bool, u32, i64)>, StoreError> {
        self.call(move |connection| {
            let encoded: Option<String> = connection
                .query_row(
                    "SELECT evaluation_context_json FROM memory_harness_edits WHERE candidate_id=?1",
                    [&candidate_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(encoded) = encoded else { return Ok(None) };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&encoded) else {
                return Ok(None);
            };
            let Some(marker) = value.get("settlement_pending") else { return Ok(None) };
            if marker.get("pending").and_then(serde_json::Value::as_bool) != Some(true) {
                return Ok(None);
            }
            let observed = marker
                .get("observed")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("Canary settlement is pending.")
                .to_owned();
            let decision_context = marker.get("decision_context").cloned().unwrap_or_default();
            let context = match decision_context {
                serde_json::Value::String(value) => value,
                value => serde_json::to_string(&value)
                    .map_err(|_| StoreError("Invalid pending canary decision.".into()))?,
            };
            let regressed = marker
                .get("regressed")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let failed_passes = marker
                .get("failed_passes")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1)
                .min(u32::MAX as u64) as u32;
            let first_failed_at_ms = marker
                .get("first_failed_at_ms")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            Ok(Some((observed, context, regressed, failed_passes, first_failed_at_ms)))
        })
        .await
    }

    /// Persist a small retry marker without changing the candidate's applied state.
    pub async fn mark_memory_harness_canary_settlement_pending(
        &self,
        candidate_id: String,
        observed: String,
        context: String,
        regressed: bool,
        now_ms: i64,
    ) -> Result<u32, StoreError> {
        self.call(move |connection| {
            if observed.len() > 2000 || context.len() > 8192 {
                return Err(StoreError("Invalid pending canary decision.".into()));
            }
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let previous: Option<String> = tx
                .query_row(
                    "SELECT evaluation_context_json FROM memory_harness_edits WHERE candidate_id=?1",
                    [&candidate_id],
                    |row| row.get(0),
                )
                .optional()?;
            let previous_value = previous
                .as_deref()
                .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok());
            let previous_marker = previous_value
                .as_ref()
                .and_then(|value| value.get("settlement_pending"));
            let previous_failures = previous_marker
                .and_then(|marker| marker.get("failed_passes"))
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
                .min(u32::MAX as u64) as u32;
            let failed_passes = previous_failures.saturating_add(1);
            let first_failed_at_ms = previous_marker
                .and_then(|marker| marker.get("first_failed_at_ms"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(now_ms);
            let decision_context = serde_json::from_str::<serde_json::Value>(&context)
                .unwrap_or(serde_json::Value::String(context));
            let encoded = serde_json::json!({
                "settlement_pending": {
                    "pending": true,
                    "failed_passes": failed_passes,
                    "first_failed_at_ms": first_failed_at_ms,
                    "observed": observed,
                    "decision_context": decision_context,
                    "regressed": regressed,
                    "failure": "atomic_settlement_failed"
                }
            })
            .to_string();
            if encoded.len() > 8192 {
                return Err(StoreError("Pending canary marker exceeds its limit.".into()));
            }
            let changed = tx.execute(
                "UPDATE memory_harness_edits SET evaluation_context_json=?2
                 WHERE candidate_id=?1 AND decision='applied' AND settled_at_ms IS NULL",
                params![candidate_id, encoded],
            )?;
            tx.commit()?;
            if changed == 0 { Ok(0) } else { Ok(failed_passes) }
        })
        .await
    }

    pub async fn settle_memory_harness_canary(
        &self,
        candidate_id: String,
        observed: String,
        context: String,
        regressed: bool,
        now_ms: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |c| {
            if observed.len() > 2000 || context.len() > 8192 {
                return Err(StoreError("Invalid canary result.".into()));
            }
            let decision = serde_json::from_str::<serde_json::Value>(&context)
                .ok()
                .and_then(|value| value.get("decision").and_then(serde_json::Value::as_str).map(str::to_owned));
            let canary_result = if regressed {
                "regressed"
            } else if decision.as_deref() == Some("unmeasured") {
                "unmeasured"
            } else {
                "passed"
            };
            let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let data = tx
                .query_row(
                    "SELECT bot_id,applied_profile_id,previous_profile_id,model_key,canary_until_ms,status
                     FROM memory_harness_candidates WHERE id=?1",
                    [&candidate_id],
                    |row| Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                        row.get::<_, String>(5)?,
                    )),
                )
                .optional()?;
            let Some((bot, profile, previous, key, until, status)) = data else { return Ok(false) };
            if status != "applied" || (!regressed && until.is_none_or(|deadline| deadline > now_ms)) {
                return Ok(false);
            }
            let profile = profile.ok_or_else(|| StoreError("Canary profile is missing.".into()))?;
            let live: (Option<String>, Option<String>) = tx.query_row(
                "SELECT model_connection_id,model_id FROM bots WHERE id=?1",
                [&bot],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let live_key = match live {
                (Some(connection), Some(model)) => format!("{connection}:{model}"),
                _ => String::new(),
            };
            let (active, enabled): (Option<String>, i64) = tx.query_row(
                "SELECT active_profile_id,enabled FROM bot_memory_profiles WHERE bot_id=?1",
                [&bot],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            // A candidate that is no longer the active overlay was superseded by
            // a newer apply. It may settle, but it must never move the owner's
            // active pointer back to its own previous profile.
            let owns_active = active.as_deref() == Some(profile.as_str());
            let revert = regressed || enabled == 0 || live_key != key;
            if revert {
                let safe = if owns_active && live_key == key {
                    if let Some(id) = previous.as_deref() {
                        let valid: bool = tx.query_row(
                            "SELECT EXISTS(SELECT 1 FROM memory_harness_profiles WHERE id=?1 AND model_key=?2 AND status='previous')",
                            params![id, key],
                            |row| row.get(0),
                        )?;
                        if valid { Some(id.to_owned()) } else { None }
                    } else { None }
                } else { None };
                if owns_active {
                    tx.execute(
                        "UPDATE memory_harness_profiles SET status='reverted',canary_until_ms=NULL WHERE id=?1",
                        [&profile],
                    )?;
                    if let Some(id) = safe.as_deref() {
                        tx.execute("UPDATE memory_harness_profiles SET status='active' WHERE id=?1", [id])?;
                    }
                    tx.execute(
                        "UPDATE bot_memory_profiles SET active_profile_id=?2,previous_profile_id=NULL,model_key=?3,updated_at_ms=?4 WHERE bot_id=?1",
                        params![bot, safe, live_key, now_ms],
                    )?;
                } else {
                    // Superseded: retire this candidate's own profile and leave
                    // the newer overlay and the bot's active pointer untouched.
                    tx.execute(
                        "UPDATE memory_harness_profiles SET status='reverted',canary_until_ms=NULL WHERE id=?1 AND status!='active'",
                        [&profile],
                    )?;
                }
                tx.execute(
                    "UPDATE memory_harness_candidates SET status='reverted',settled_at_ms=?2 WHERE id=?1",
                    params![candidate_id, now_ms],
                )?;
                tx.execute(
                    "UPDATE memory_harness_edits SET decision='reverted',canary_result=?5,observed_outcome=?2,evaluation_context_json=?3,evidence_json=?3,settled_at_ms=?4 WHERE candidate_id=?1",
                    params![candidate_id, observed, context, now_ms, canary_result],
                )?;
            } else {
                tx.execute(
                    "UPDATE memory_harness_profiles SET canary_until_ms=NULL WHERE id=?1",
                    [&profile],
                )?;
                tx.execute(
                    "UPDATE memory_harness_candidates SET status='kept',settled_at_ms=?2 WHERE id=?1",
                    params![candidate_id, now_ms],
                )?;
                tx.execute(
                    "UPDATE memory_harness_edits SET decision='kept',canary_result=?5,observed_outcome=?2,evaluation_context_json=?3,evidence_json=?3,settled_at_ms=?4 WHERE candidate_id=?1",
                    params![candidate_id, observed, context, now_ms, canary_result],
                )?;
            }
            tx.commit()?;
            Ok(true)
        })
        .await
    }

    pub async fn list_memory_harness_edits(
        &self,
        bot_id: String,
        limit: usize,
    ) -> Result<Vec<MemoryHarnessEdit>, StoreError> {
        let limit = limit.clamp(1, 20) as i64;
        self.call(move |c| {let mut s=c.prepare(&format!("SELECT {EDIT_COLUMNS} FROM memory_harness_edits WHERE bot_id=?1 ORDER BY created_at_ms DESC,id DESC LIMIT ?2"))?;s.query_map(params![bot_id,limit],edit_row)?.collect::<Result<Vec<_>,_>>().map_err(Into::into)}).await
    }

    pub async fn claim_memory_harness_development(
        &self,
        bot_id: String,
        model_key: String,
        day_start_ms: i64,
        now_ms: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |c| {if model_key.is_empty()||model_key.len()>240{return Ok(false)};
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let active:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE id=?1 AND state='active')",[&bot_id],|r|r.get(0))?;if !active{return Ok(false)}
            tx.execute("INSERT OR IGNORE INTO bot_memory_profiles(bot_id,enabled,paused,active_profile_id,previous_profile_id,model_key,updated_at_ms) VALUES(?1,1,0,NULL,NULL,?2,?3)",params![bot_id,model_key,now_ms])?;
            let (enabled,paused,key,last):(i64,i64,String,Option<i64>)=tx.query_row("SELECT enabled,paused,model_key,development_last_at_ms FROM bot_memory_profiles WHERE bot_id=?1",[&bot_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
            if key!=model_key{tx.execute("UPDATE bot_memory_profiles SET active_profile_id=NULL,previous_profile_id=COALESCE(active_profile_id,previous_profile_id),model_key=?2,updated_at_ms=?3 WHERE bot_id=?1",params![bot_id,model_key,now_ms])?;}
            if enabled==0||paused!=0||last.is_some_and(|v|v>=day_start_ms){tx.commit()?;return Ok(false)}
            tx.execute("UPDATE bot_memory_profiles SET development_last_at_ms=?2,updated_at_ms=?2 WHERE bot_id=?1",params![bot_id,now_ms])?;tx.commit()?;Ok(true)
        }).await
    }

    /// Grant only the read-only M019 log tool to its persistent, direct-child lead.
    pub async fn ensure_memory_harness_log_tool(
        &self,
        root_id: String,
        lead_id: String,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let root_kind: Option<String> = tx.query_row(
                "SELECT kind FROM agents WHERE id=?1 AND parent_agent_id IS NULL AND bot_id IS NOT NULL",
                [&root_id], |row| row.get(0),
            ).optional()?;
            if root_kind.as_deref() != Some("main") { tx.commit()?; return Ok(false); }
            let lead: Option<(Option<String>, String, String, String, String, String)> = tx.query_row(
                "SELECT parent_agent_id,kind,lifetime,name,state,tools_json FROM agents WHERE id=?1",
                [&lead_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
            ).optional()?;
            let Some((parent, kind, lifetime, name, agent_state, tools_json)) = lead else { tx.commit()?; return Ok(false); };
            if parent.as_deref() != Some(root_id.as_str()) || kind != "lead" || lifetime != "persistent" || name != "Harness engineer" || agent_state != "active" {
                tx.commit()?;
                return Ok(false);
            }
            let mut tools: Vec<String> = serde_json::from_str(&tools_json).map_err(|_| StoreError("Agent tool list is invalid.".into()))?;
            if !tools.iter().any(|tool| tool == "memory_harness_log") {
                tools.push("memory_harness_log".into());
                let encoded = serde_json::to_string(&tools).map_err(|_| StoreError("Agent tool list is invalid.".into()))?;
                tx.execute("UPDATE agents SET tools_json=?2,updated_at_ms=?3 WHERE id=?1", params![lead_id, encoded, now_ms()])?;
            }
            tx.commit()?;
            Ok(true)
        }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn harness_config_writes_validate_shared_cases_and_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("config-validation.sqlite3"))
            .await
            .unwrap();
        let bot = store
            .create_bot(Some("config validation".into()))
            .await
            .unwrap();
        let default = store
            .memory_harness_profile("default".into())
            .await
            .unwrap()
            .unwrap();
        let cases = crate::memory_harness_config::test_fixtures::config_cases();
        let valid_case = cases.iter().find(|case| case.accepted).unwrap();
        let config_json = valid_case.json.clone();
        let expected_config = MemoryHarnessConfig::parse_json(&config_json).unwrap();
        let profile = store
            .create_memory_harness_profile(
                "fixture-profile".into(),
                "connection:model".into(),
                Some(default.id.clone()),
                config_json.clone(),
                100,
            )
            .await
            .unwrap();
        assert_eq!(
            MemoryHarnessConfig::parse_json(&profile.config_json).unwrap(),
            expected_config
        );
        let automated = store
            .create_automated_memory_harness_profile(
                "fixture-automated".into(),
                "connection:model".into(),
                default.id.clone(),
                config_json.clone(),
                101,
            )
            .await
            .unwrap();
        assert_eq!(
            MemoryHarnessConfig::parse_json(&automated.config_json).unwrap(),
            expected_config
        );
        let candidate = store
            .create_memory_harness_candidate(
                bot.id.clone(),
                default.id,
                config_json.clone(),
                "connection:model".into(),
                None,
                "fixture".into(),
                "A valid shared fixture.".into(),
                "Retain the valid configuration.".into(),
                102,
                200,
            )
            .await
            .unwrap();
        assert_eq!(
            MemoryHarnessConfig::parse_json(&candidate.candidate_config_json).unwrap(),
            expected_config
        );

        let profiles_before = store.list_memory_harness_profiles().await.unwrap();
        let connection = rusqlite::Connection::open(store.path()).unwrap();
        let candidate_before = connection
            .query_row(
                "SELECT candidate_config_json,status,problem_key FROM memory_harness_candidates WHERE id=?1",
                [&candidate.id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)),
            )
            .unwrap();
        let candidate_count_before: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM memory_harness_candidates WHERE bot_id=?1",
                [&bot.id],
                |row| row.get(0),
            )
            .unwrap();
        drop(connection);

        for case in cases.iter().filter(|case| !case.accepted) {
            let error = store
                .create_memory_harness_profile(
                    "rejected-profile".into(),
                    "connection:model".into(),
                    Some("default".into()),
                    case.json.clone(),
                    103,
                )
                .await
                .unwrap_err();
            assert_eq!(error.0, "Invalid memory harness profile.", "{}", case.name);

            let error = store
                .create_automated_memory_harness_profile(
                    "rejected-automated".into(),
                    "connection:model".into(),
                    "default".into(),
                    case.json.clone(),
                    103,
                )
                .await
                .unwrap_err();
            assert_eq!(
                error.0, "Invalid automated memory harness profile.",
                "{}",
                case.name
            );

            let error = store
                .create_memory_harness_candidate(
                    bot.id.clone(),
                    "default".into(),
                    case.json.clone(),
                    "connection:model".into(),
                    None,
                    "rejected-fixture".into(),
                    "Invalid fixture must not persist.".into(),
                    "No candidate should be created.".into(),
                    104,
                    200,
                )
                .await
                .unwrap_err();
            assert_eq!(
                error.0, "Invalid memory harness candidate.",
                "{}",
                case.name
            );
        }

        assert_eq!(
            store.list_memory_harness_profiles().await.unwrap(),
            profiles_before
        );
        let connection = rusqlite::Connection::open(store.path()).unwrap();
        let candidate_after = connection
            .query_row(
                "SELECT candidate_config_json,status,problem_key FROM memory_harness_candidates WHERE id=?1",
                [&candidate.id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)),
            )
            .unwrap();
        let candidate_count_after: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM memory_harness_candidates WHERE bot_id=?1",
                [&bot.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(candidate_after, candidate_before);
        assert_eq!(candidate_count_after, candidate_count_before);
    }

    #[tokio::test]
    async fn bot_memory_policy_store_validation_preserves_previous_row() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("policy-validation.sqlite3"))
            .await
            .unwrap();
        let bot = store
            .create_bot(Some("policy validation".into()))
            .await
            .unwrap();
        let saved = store
            .set_bot_memory_policy(crate::BotMemoryPolicyRecord::defaults(bot.id.clone()))
            .await
            .unwrap();

        let mut invalid = Vec::new();
        let mut policy = saved.clone();
        policy.quota_items = 0;
        invalid.push(policy);
        let mut policy = saved.clone();
        policy.quota_episodes = -1;
        invalid.push(policy);
        let mut policy = saved.clone();
        policy.quota_items = 1_000_001;
        invalid.push(policy);
        let mut policy = saved.clone();
        policy.quota_episodes = 10_000_001;
        invalid.push(policy);
        let mut policy = saved.clone();
        policy.quota_nodes = 1_000_001;
        invalid.push(policy);
        let mut policy = saved.clone();
        policy.quota_bytes = 1_073_741_825;
        invalid.push(policy);
        let mut policy = saved.clone();
        policy.warm_episode_days = 0;
        invalid.push(policy);
        let mut policy = saved.clone();
        policy.warm_episode_days = 100;
        policy.cold_episode_days = 99;
        invalid.push(policy);
        let mut policy = saved.clone();
        policy.cold_episode_days = 3_651;
        invalid.push(policy);

        for policy in invalid {
            let error = store.set_bot_memory_policy(policy).await.unwrap_err();
            assert_eq!(error.0, "Invalid bot memory policy.");
            assert_eq!(
                store.bot_memory_policy(bot.id.clone()).await.unwrap(),
                saved
            );
        }
    }

    async fn evaluated_canary_fixture() -> (
        tempfile::TempDir,
        Store,
        String,
        String,
        String,
        String,
        crate::MemoryItem,
        String,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("memory-harness-development.sqlite3"))
            .await
            .unwrap();
        let bot = store.create_bot(Some("M019 canary".into())).await.unwrap();
        store
            .set_bot_model_binding(bot.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        let model_key = "connection:model";
        let default = store
            .memory_harness_profile("default".into())
            .await
            .unwrap()
            .unwrap();
        let baseline = store
            .create_memory_harness_profile(
                "M019 baseline".into(),
                model_key.into(),
                Some(default.id.clone()),
                default.config_json.clone(),
                100,
            )
            .await
            .unwrap();
        store
            .assign_bot_memory_harness_profile(
                bot.id.clone(),
                Some(baseline.id.clone()),
                model_key.into(),
                101,
            )
            .await
            .unwrap()
            .unwrap();

        let memory = store
            .create_memory(crate::NewMemory {
                scope: "project".into(),
                folder_id: Some(bot.folder_id.clone()),
                kind: "fact".into(),
                title: "M019 must not rewrite this".into(),
                content: "The harness changes configuration, not memory rows.".into(),
                retrieval_keys: None,
                confidence: None,
                importance: None,
                sensitivity: None,
                pinned: None,
                origin: None,
                entities: Vec::new(),
                source_conversation_id: None,
                source_message_id: None,
                source_run_id: None,
                source_label: None,
                source_excerpt: None,
                evidence_role: None,
            })
            .await
            .unwrap();

        let profile = store
            .create_automated_memory_harness_profile(
                "M019 candidate".into(),
                model_key.into(),
                baseline.id.clone(),
                default.config_json.clone(),
                102,
            )
            .await
            .unwrap();
        let candidate = store
            .create_memory_harness_candidate(
                bot.id.clone(),
                baseline.id.clone(),
                profile.config_json.clone(),
                model_key.into(),
                None,
                "synthetic_gate".into(),
                "A deterministic held-out result motivates a bounded profile experiment.".into(),
                "Validate the profile and monitor a short canary.".into(),
                103,
                1_000,
            )
            .await
            .unwrap();
        let run = store
            .create_memory_harness_run(
                profile.id.clone(),
                Some(bot.id.clone()),
                model_key.into(),
                "shadow".into(),
                104,
                104,
                104,
            )
            .await
            .unwrap();
        assert!(
            store
                .mark_memory_harness_candidate_evaluating(candidate.id.clone(), run.id.clone())
                .await
                .unwrap()
        );
        assert!(
            store
                .finish_memory_harness_run(run.id.clone(), "{}".into(), "completed".into(), 0)
                .await
                .unwrap()
        );
        (
            directory,
            store,
            bot.id,
            baseline.id,
            profile.id,
            candidate.id,
            memory,
            run.id,
        )
    }

    async fn applied_canary_fixture() -> (
        tempfile::TempDir,
        Store,
        String,
        String,
        String,
        String,
        crate::MemoryItem,
    ) {
        let (directory, store, bot_id, baseline_id, profile_id, candidate_id, memory, run_id) =
            evaluated_canary_fixture().await;
        let applied = store
            .apply_memory_harness_candidate(
                bot_id.clone(),
                candidate_id.clone(),
                profile_id.clone(),
                run_id,
                "connection:model".into(),
                105,
                200,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(applied.status, "applied");
        (
            directory,
            store,
            bot_id,
            baseline_id,
            profile_id,
            candidate_id,
            memory,
        )
    }

    #[tokio::test]
    async fn a_candidate_cannot_borrow_another_candidates_evaluation_run() {
        let (_directory, store, bot_id, baseline_id, profile_id, _candidate_id, _memory, run_id) =
            evaluated_canary_fixture().await;
        let second_profile = store
            .create_automated_memory_harness_profile(
                "M019 second candidate".into(),
                "connection:model".into(),
                baseline_id.clone(),
                store
                    .memory_harness_profile(profile_id)
                    .await
                    .unwrap()
                    .unwrap()
                    .config_json,
                300,
            )
            .await
            .unwrap();
        let second = store
            .create_memory_harness_candidate(
                bot_id.clone(),
                baseline_id,
                second_profile.config_json.clone(),
                "connection:model".into(),
                None,
                "synthetic_gate".into(),
                "A second bounded experiment.".into(),
                "Stay inside the hard-metric gate.".into(),
                301,
                1_000,
            )
            .await
            .unwrap();
        let own_run = store
            .create_memory_harness_run(
                second_profile.id.clone(),
                Some(bot_id.clone()),
                "connection:model".into(),
                "shadow".into(),
                302,
                302,
                302,
            )
            .await
            .unwrap();
        assert!(
            store
                .mark_memory_harness_candidate_evaluating(second.id.clone(), own_run.id.clone())
                .await
                .unwrap()
        );
        assert!(
            store
                .finish_memory_harness_run(own_run.id.clone(), "{}".into(), "completed".into(), 0)
                .await
                .unwrap()
        );
        let error = store
            .apply_memory_harness_candidate(
                bot_id,
                second.id,
                second_profile.id,
                run_id,
                "connection:model".into(),
                303,
                400,
            )
            .await
            .unwrap_err();
        assert!(
            error.0.contains("apply revalidation"),
            "a foreign evaluation run must not apply a candidate: {error:?}"
        );
    }

    #[tokio::test]
    async fn canary_settlement_retries_count_and_clear_idempotently() {
        let (_directory, store, bot_id, _baseline_id, _profile_id, candidate_id, _memory_before) =
            applied_canary_fixture().await;
        let first_context = r#"{"decision":"passed"}"#;
        assert_eq!(
            store
                .mark_memory_harness_canary_settlement_pending(
                    candidate_id.clone(),
                    "Canary passed.".into(),
                    first_context.into(),
                    false,
                    210,
                )
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            store
                .memory_harness_canary_settlement_pending(candidate_id.clone())
                .await
                .unwrap(),
            Some(("Canary passed.".into(), first_context.into(), false, 1, 210))
        );

        assert_eq!(
            store
                .mark_memory_harness_canary_settlement_pending(
                    candidate_id.clone(),
                    "Canary passed.".into(),
                    first_context.into(),
                    false,
                    220,
                )
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            store
                .memory_harness_canary_settlement_pending(candidate_id.clone())
                .await
                .unwrap(),
            Some(("Canary passed.".into(), first_context.into(), false, 2, 210))
        );

        let settled = store
            .settle_memory_harness_canary(
                candidate_id.clone(),
                "Canary passed.".into(),
                first_context.into(),
                false,
                300,
            )
            .await
            .unwrap();
        assert!(settled);
        assert_eq!(
            store
                .memory_harness_canary_settlement_pending(candidate_id.clone())
                .await
                .unwrap(),
            None
        );
        assert!(
            !store
                .settle_memory_harness_canary(
                    candidate_id,
                    "Duplicate settlement.".into(),
                    first_context.into(),
                    false,
                    301,
                )
                .await
                .unwrap()
        );
        let edit = store
            .list_memory_harness_edits(bot_id, 1)
            .await
            .unwrap()
            .remove(0);
        assert_eq!(edit.decision, "kept");
        assert_eq!(edit.observed_outcome.as_deref(), Some("Canary passed."));
    }

    #[tokio::test]
    async fn memory_harness_canary_keeps_a_passing_overlay_and_leaves_memory_untouched() {
        let (_directory, store, bot_id, baseline_id, profile_id, candidate_id, memory_before) =
            applied_canary_fixture().await;
        assert!(
            store
                .settle_memory_harness_canary(
                    candidate_id,
                    "Held-out metrics remained non-regressing.".into(),
                    r#"{"provider_free":true}"#.into(),
                    false,
                    200,
                )
                .await
                .unwrap()
        );
        let settings = store
            .bot_memory_harness(bot_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            settings.active_profile_id.as_deref(),
            Some(profile_id.as_str())
        );
        assert_eq!(
            settings.previous_profile_id.as_deref(),
            Some(baseline_id.as_str())
        );
        let profile = store
            .memory_harness_profile(profile_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(profile.status, "active");
        assert_eq!(profile.canary_until_ms, None);
        let edit = store
            .list_memory_harness_edits(bot_id.clone(), 1)
            .await
            .unwrap()
            .remove(0);
        assert_eq!(edit.decision, "kept");
        assert_eq!(edit.canary_result.as_deref(), Some("passed"));
        assert_eq!(
            store.memory_item(memory_before.id.clone()).await.unwrap(),
            Some(memory_before)
        );
    }

    #[tokio::test]
    async fn an_unmeasured_canary_is_kept_and_records_its_outcome() {
        // Memory M022: a window whose production sample cannot be measured is
        // kept, not reverted, and the edit says `unmeasured` so the owner can
        // see that the window was never measured.
        let (_directory, store, bot_id, _baseline_id, profile_id, candidate_id, memory_before) =
            applied_canary_fixture().await;
        assert!(
            store
                .settle_memory_harness_canary(
                    candidate_id,
                    "Production health sample remained unmeasured after its one extension; profile kept."
                        .into(),
                    r#"{"decision":"unmeasured","unmeasured_reason":"fewer_than_20_snapshots"}"#
                        .into(),
                    false,
                    200,
                )
                .await
                .unwrap()
        );
        let settings = store
            .bot_memory_harness(bot_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            settings.active_profile_id.as_deref(),
            Some(profile_id.as_str()),
            "an unmeasured window keeps the overlay"
        );
        let profile = store
            .memory_harness_profile(profile_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(profile.status, "active");
        let edit = store
            .list_memory_harness_edits(bot_id.clone(), 1)
            .await
            .unwrap()
            .remove(0);
        assert_eq!(edit.decision, "kept");
        assert_eq!(edit.canary_result.as_deref(), Some("unmeasured"));
        assert_eq!(
            store.memory_item(memory_before.id.clone()).await.unwrap(),
            Some(memory_before)
        );
    }

    #[tokio::test]
    async fn memory_harness_canary_reverts_a_regression_to_the_previous_overlay() {
        let (_directory, store, bot_id, baseline_id, profile_id, candidate_id, memory_before) =
            applied_canary_fixture().await;
        assert!(
            store
                .settle_memory_harness_canary(
                    candidate_id,
                    "Held-out metric regressed.".into(),
                    r#"{"provider_free":true}"#.into(),
                    true,
                    200,
                )
                .await
                .unwrap()
        );
        let settings = store
            .bot_memory_harness(bot_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            settings.active_profile_id.as_deref(),
            Some(baseline_id.as_str())
        );
        assert_eq!(settings.previous_profile_id, None);
        assert_eq!(
            store
                .memory_harness_profile(profile_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "reverted"
        );
        let edit = store
            .list_memory_harness_edits(bot_id.clone(), 1)
            .await
            .unwrap()
            .remove(0);
        assert_eq!(edit.decision, "reverted");
        assert_eq!(edit.canary_result.as_deref(), Some("regressed"));
        assert_eq!(
            store.memory_item(memory_before.id.clone()).await.unwrap(),
            Some(memory_before)
        );
    }
}
