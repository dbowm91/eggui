//! Atomic owner proposal batches. The HTTP layer remains responsible for owner auth.
use super::*;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryProposalBatchItemError {
    pub id: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum MemoryProposalBatchOutcome {
    Applied {
        memory_ids: Vec<String>,
    },
    Rejected {
        count: usize,
    },
    Failed {
        errors: Vec<MemoryProposalBatchItemError>,
    },
}

fn item_error(id: &str, code: &str, message: &str) -> MemoryProposalBatchItemError {
    MemoryProposalBatchItemError {
        id: id.to_owned(),
        code: code.to_owned(),
        message: message.to_owned(),
    }
}

fn batch_shape_errors(ids: &[String]) -> Vec<MemoryProposalBatchItemError> {
    if ids.is_empty() {
        return vec![item_error(
            "",
            "batch_empty",
            "Select at least one proposal.",
        )];
    }
    if ids.len() > 100 {
        return vec![item_error(
            "",
            "batch_too_large",
            "A proposal batch may contain at most 100 items.",
        )];
    }
    let mut seen = HashSet::new();
    let mut duplicate = HashSet::new();
    for id in ids {
        if !seen.insert(id.as_str()) {
            duplicate.insert(id.clone());
        }
    }
    duplicate
        .into_iter()
        .map(|id| {
            item_error(
                &id,
                "duplicate_id",
                "The proposal id appears more than once in this batch.",
            )
        })
        .collect()
}

fn resolve_quote_role_tx(
    tx: &Transaction<'_>,
    bot_id: &str,
    quote: &str,
) -> Result<Option<String>, StoreError> {
    if quote.is_empty() {
        return Ok(None);
    }
    let conversation:Option<(String,String)>=tx.query_row("SELECT b.conversation_id,c.selected_branch_id FROM bots b JOIN conversations c ON c.id=b.conversation_id WHERE b.id=?1",[bot_id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    let Some((conversation, branch)) = conversation else {
        return Ok(None);
    };
    let mut statement=tx.prepare("SELECT role,content_json FROM messages WHERE conversation_id=?1 AND branch_id=?2 AND role IN ('user','assistant') ORDER BY created_at_ms,id")?;
    let rows = statement
        .query_map(params![conversation, branch], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut owner = false;
    let mut assistant = false;
    for (role, raw) in rows {
        let contains = serde_json::from_str::<serde_json::Value>(&raw)
            .map(|v| json_contains_text(&v, quote))
            .unwrap_or_else(|_| raw.contains(quote));
        if contains {
            if role == "user" {
                owner = true;
            } else {
                assistant = true;
            }
        }
    }
    Ok(match (owner, assistant) {
        (true, true) => Some("mixed".into()),
        (true, false) => Some("owner".into()),
        (false, true) => Some("assistant".into()),
        _ => None,
    })
}

fn json_contains_text(value: &serde_json::Value, quote: &str) -> bool {
    match value {
        serde_json::Value::String(text) => text.contains(quote),
        serde_json::Value::Array(values) => values.iter().any(|v| json_contains_text(v, quote)),
        serde_json::Value::Object(values) => values.values().any(|v| json_contains_text(v, quote)),
        _ => false,
    }
}

fn preflight_apply(
    tx: &Transaction<'_>,
    bot_id: &str,
    proposal: &MemoryProposal,
    confirm_protected: bool,
    now: i64,
) -> Result<Option<MemoryProposalBatchItemError>, StoreError> {
    let id = proposal.id.as_str();
    if proposal.bot_id != bot_id {
        return Ok(Some(item_error(
            id,
            "proposal_not_found",
            "That proposal does not belong to this bot.",
        )));
    }
    if proposal.status == "expired" || proposal.expires_at_ms.is_some_and(|expiry| expiry <= now) {
        return Ok(Some(item_error(
            id,
            MEMORY_PROPOSAL_EXPIRED,
            "That proposal has expired.",
        )));
    }
    if proposal.status != "pending" {
        return Ok(Some(item_error(
            id,
            MEMORY_PROPOSAL_RESOLVED,
            "That proposal is no longer pending.",
        )));
    }
    if proposal.requires_owner && !confirm_protected {
        return Ok(Some(item_error(
            id,
            MEMORY_PROPOSAL_NEEDS_CONFIRMATION,
            "This protected proposal requires explicit confirmation.",
        )));
    }
    let Some(role) = resolve_quote_role_tx(tx, bot_id, &proposal.evidence_quote)? else {
        return Ok(Some(item_error(
            id,
            "proposal_quote_unresolved",
            "The stored evidence quote no longer resolves on the current branch.",
        )));
    };
    if !MEMORY_EVIDENCE_ROLES.contains(&role.as_str()) {
        return Ok(Some(item_error(
            id,
            "proposal_quote_unresolved",
            "The stored evidence quote no longer resolves.",
        )));
    }
    if proposal.target_memory_id.is_none()
        && matches!(proposal.action.as_str(), "supersede" | "merge")
    {
        return Ok(Some(item_error(
            id,
            MEMORY_PROPOSAL_TARGET_MISSING,
            "The target memory no longer exists.",
        )));
    }
    if let Some(target_id) = proposal.target_memory_id.as_deref() {
        let target:Option<(String,String,String,String,Option<String>,String)>=tx.query_row("SELECT title,content,status,scope,folder_id,evidence_role FROM memories WHERE id=?1",[target_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?;
        let Some((title, content, status, scope, folder, role_target)) = target else {
            return Ok(Some(item_error(
                id,
                MEMORY_PROPOSAL_TARGET_MISSING,
                "The target memory no longer exists.",
            )));
        };
        if status != "active" {
            return Ok(Some(item_error(
                id,
                MEMORY_PROPOSAL_TARGET_SUPERSEDED,
                "The target memory is no longer active.",
            )));
        }
        if scope != "project" || folder.as_deref() != Some(proposal.folder_id.as_str()) {
            return Ok(Some(item_error(
                id,
                MEMORY_PROPOSAL_TARGET_OUT_OF_SCOPE,
                "The target memory is outside this proposal's folder.",
            )));
        }
        let expected: Option<String> = tx.query_row(
            "SELECT target_hash FROM memory_proposals WHERE id=?1",
            [id],
            |r| r.get(0),
        )?;
        if expected.is_some_and(|hash| hash != memory_content_hash(&title, &content)) {
            return Ok(Some(item_error(
                id,
                MEMORY_PROPOSAL_TARGET_CHANGED,
                "The target memory changed after this proposal was created.",
            )));
        }
        if role == "assistant" && role_target != "assistant" {
            return Ok(Some(item_error(
                id,
                "assistant_owner_evidence",
                "Assistant-derived evidence cannot supersede owner evidence.",
            )));
        }
    }
    Ok(None)
}

fn apply_one_tx(
    tx: &Transaction<'_>,
    proposal: &MemoryProposal,
    bot_id: &str,
    confirm_protected: bool,
    now: i64,
) -> Result<String, StoreError> {
    let role = resolve_quote_role_tx(tx, bot_id, &proposal.evidence_quote)?
        .unwrap_or_else(|| "unknown".into());
    let new_id = Uuid::new_v4().to_string();
    let hash = memory_content_hash(&proposal.title, &proposal.content);
    tx.execute("INSERT INTO memories(id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,source_conversation_id,source_message_id,source_run_id,source_label,source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,use_count,user_edited,content_hash,evidence_role) VALUES(?1,'project',?2,?3,?4,?5,?6,?7,?8,'normal',0,'inferred','active',?9,NULL,NULL,NULL,?10,NULL,?11,?12,?9,?9,NULL,0,0,?13,?14)",params![new_id,proposal.folder_id,proposal.kind,proposal.title,proposal.content,proposal.retrieval_keys,proposal.confidence,proposal.importance,now,proposal.evidence_message_id,"Dream memory proposal, applied by the owner",proposal.evidence_quote,hash,role])?;
    insert_memory_entities(tx, &new_id, &proposal.entities)?;
    if let Some(target) = proposal.target_memory_id.as_deref()
        && matches!(proposal.action.as_str(), "merge" | "supersede")
    {
        tx.execute("UPDATE memories SET status='superseded',valid_to_ms=?2,superseded_by=?3,superseded_reason=?4,updated_at_ms=?2 WHERE id=?1",params![target,now,new_id,if proposal.action=="merge"{"duplicate"}else{"contradicted"}])?;
    }
    tx.execute("UPDATE memory_proposals SET status='applied',resolved_at_ms=?2,resolution_note=?3,stale_reason=NULL WHERE id=?1 AND status='pending'",params![proposal.id,now,format!("applied as memory {new_id}")])?;
    let _ = confirm_protected;
    Ok(new_id)
}

impl Store {
    pub async fn bulk_apply_memory_proposals(
        &self,
        bot_id: String,
        ids: Vec<String>,
        confirm_protected: bool,
        now_ms: i64,
    ) -> Result<MemoryProposalBatchOutcome, StoreError> {
        let shape = batch_shape_errors(&ids);
        if !shape.is_empty() {
            return Ok(MemoryProposalBatchOutcome::Failed { errors: shape });
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut proposals = Vec::new();
            let mut errors = Vec::new();
            for id in &ids {
                match load_memory_proposal(&tx, id)? {
                    None => errors.push(item_error(
                        id,
                        MEMORY_PROPOSAL_NOT_FOUND,
                        "That proposal was not found.",
                    )),
                    Some(p) => {
                        if let Some(error) =
                            preflight_apply(&tx, &bot_id, &p, confirm_protected, now_ms)?
                        {
                            errors.push(error);
                        }
                        proposals.push(p);
                    }
                }
            }
            let mut targets: HashMap<&str, Vec<&str>> = HashMap::new();
            for p in &proposals {
                if let Some(target) = p.target_memory_id.as_deref()
                    && matches!(p.action.as_str(), "merge" | "supersede")
                {
                    targets.entry(target).or_default().push(&p.id);
                }
            }
            for (target, items) in targets {
                if items.len() > 1 {
                    for id in items {
                        errors.push(item_error(
                            id,
                            "conflicting_target",
                            &format!("Multiple selected proposals target memory {target}."),
                        ));
                    }
                }
            }
            if !errors.is_empty() {
                tx.rollback()?;
                return Ok(MemoryProposalBatchOutcome::Failed { errors });
            }
            let mut memory_ids = Vec::with_capacity(proposals.len());
            for proposal in &proposals {
                memory_ids.push(apply_one_tx(
                    &tx,
                    proposal,
                    &bot_id,
                    confirm_protected,
                    now_ms,
                )?);
            }
            tx.commit()?;
            Ok(MemoryProposalBatchOutcome::Applied { memory_ids })
        })
        .await
    }

    pub async fn bulk_reject_memory_proposals(
        &self,
        bot_id: String,
        ids: Vec<String>,
        note: Option<String>,
        now_ms: i64,
    ) -> Result<MemoryProposalBatchOutcome, StoreError> {
        let shape = batch_shape_errors(&ids);
        if !shape.is_empty() {
            return Ok(MemoryProposalBatchOutcome::Failed { errors: shape });
        }
        let note = bounded_optional(note, 500)?;
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut errors=Vec::new();
            for id in &ids {
                let p=load_memory_proposal(&tx,id)?;
                match p {
                    None=>errors.push(item_error(id,MEMORY_PROPOSAL_NOT_FOUND,"That proposal was not found.")),
                    Some(p) if p.bot_id!=bot_id=>errors.push(item_error(id,MEMORY_PROPOSAL_NOT_FOUND,"That proposal does not belong to this bot.")),
                    Some(p) if p.status=="expired" || p.expires_at_ms.is_some_and(|expiry|expiry<=now_ms)=>errors.push(item_error(id,MEMORY_PROPOSAL_EXPIRED,"That proposal has expired.")),
                    Some(p) if p.status!="pending"=>errors.push(item_error(id,MEMORY_PROPOSAL_RESOLVED,"That proposal is no longer pending.")),
                    _=>{}
                }
            }
            if !errors.is_empty(){tx.rollback()?;return Ok(MemoryProposalBatchOutcome::Failed{errors});}
            for id in &ids {tx.execute("UPDATE memory_proposals SET status='rejected',resolved_at_ms=?2,resolution_note=?3 WHERE id=?1 AND bot_id=?4 AND status='pending'",params![id,now_ms,note,bot_id])?;}
            tx.commit()?;Ok(MemoryProposalBatchOutcome::Rejected{count:ids.len()})
        }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn setup() -> (tempfile::TempDir, Store, BotRecord) {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("proposal-batch.sqlite3"))
            .await
            .unwrap();
        let bot = store.create_bot(Some("Batch owner".into())).await.unwrap();
        store
            .begin_run(BeginRun {
                conversation_id: bot.conversation_id.clone(),
                user_content: "The owner said the portal migration lands in March.".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap();
        (directory, store, bot)
    }

    fn proposal(bot: &BotRecord, title: &str) -> NewMemoryProposal {
        NewMemoryProposal {
            bot_id: bot.id.clone(),
            folder_id: bot.folder_id.clone(),
            action: "promote".into(),
            target_memory_id: None,
            title: title.into(),
            content: format!("{title} content."),
            kind: "fact".into(),
            retrieval_keys: None,
            entities: Vec::new(),
            importance: Some(4),
            confidence: Some(0.7),
            evidence_quote: "The owner said the portal migration lands in March.".into(),
            evidence_message_id: None,
            evidence_role: Some("owner".into()),
            rationale: "A grounded candidate.".into(),
            requires_owner: false,
        }
    }

    #[tokio::test]
    async fn proposal_batches_validate_before_apply_and_reject() {
        let (_directory, store, bot) = setup().await;
        let first = store
            .create_memory_proposal(proposal(&bot, "First candidate"))
            .await
            .unwrap();
        let second = store
            .create_memory_proposal(proposal(&bot, "Second candidate"))
            .await
            .unwrap();
        let failed = store
            .bulk_apply_memory_proposals(
                bot.id.clone(),
                vec![first.id.clone(), "missing-proposal".into()],
                false,
                now_ms(),
            )
            .await
            .unwrap();
        assert!(matches!(failed, MemoryProposalBatchOutcome::Failed { .. }));
        assert_eq!(
            store
                .memory_proposal(first.id.clone())
                .await
                .unwrap()
                .unwrap()
                .status,
            "pending",
            "one missing item prevents partial application"
        );
        assert!(
            store
                .list_memories(MemoryQuery::default())
                .await
                .unwrap()
                .is_empty()
        );

        let applied = store
            .bulk_apply_memory_proposals(
                bot.id.clone(),
                vec![first.id.clone(), second.id.clone()],
                false,
                now_ms(),
            )
            .await
            .unwrap();
        match applied {
            MemoryProposalBatchOutcome::Applied { memory_ids } => {
                assert_eq!(memory_ids.len(), 2);
            }
            other => panic!("expected an applied batch, got {other:?}"),
        }
        assert_eq!(
            store
                .memory_proposal(second.id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "applied"
        );

        let third = store
            .create_memory_proposal(proposal(&bot, "Rejected candidate"))
            .await
            .unwrap();
        let failed = store
            .bulk_reject_memory_proposals(
                bot.id.clone(),
                vec![third.id.clone(), "missing-proposal".into()],
                None,
                now_ms(),
            )
            .await
            .unwrap();
        assert!(matches!(failed, MemoryProposalBatchOutcome::Failed { .. }));
        assert_eq!(
            store
                .memory_proposal(third.id.clone())
                .await
                .unwrap()
                .unwrap()
                .status,
            "pending",
            "one missing item prevents partial rejection"
        );
        assert_eq!(
            store
                .bulk_reject_memory_proposals(
                    bot.id,
                    vec![third.id.clone()],
                    Some("Not needed".into()),
                    now_ms(),
                )
                .await
                .unwrap(),
            MemoryProposalBatchOutcome::Rejected { count: 1 }
        );
        assert_eq!(
            store
                .memory_proposal(third.id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "rejected"
        );
    }
}
