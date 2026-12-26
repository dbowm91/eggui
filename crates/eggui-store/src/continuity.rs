//! Bounded evidence, durable bot questions, and extraction coverage for Agents 003/004.
use super::*;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const BOT_WAKE_MAX_RETRIES: u32 = 4;
pub const BOT_WAKE_RETRY_BACKOFF_MS: [i64; 4] = [60_000, 300_000, 1_800_000, 7_200_000];
const TOOL_EVIDENCE_MAX_ROWS: i64 = 32;
const TOOL_EVIDENCE_MAX_TOTAL_BYTES: i64 = 48 * 1024;
const TOOL_EVIDENCE_MAX_EXCERPT_BYTES: usize = 4096;
const TOOL_EVIDENCE_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const BOT_QUESTION_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const BOT_QUESTION_RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const MAX_MEMORY_JOB_ATTEMPTS: i64 = 3;

#[derive(Debug, Clone)]
pub struct NewRunToolEvidence {
    pub agent_id: String,
    pub run_id: String,
    pub tool_name: String,
    pub call_id: Option<String>,
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunToolEvidenceRecord {
    pub id: String,
    pub agent_id: String,
    pub run_id: String,
    pub tool_name: String,
    pub call_id: Option<String>,
    pub excerpt: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

fn row_run_tool_evidence(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunToolEvidenceRecord> {
    Ok(RunToolEvidenceRecord {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        run_id: row.get(2)?,
        tool_name: row.get(3)?,
        call_id: row.get(4)?,
        excerpt: row.get(5)?,
        created_at_ms: row.get(6)?,
        expires_at_ms: row.get(7)?,
    })
}

const RUN_TOOL_EVIDENCE_COLUMNS: &str =
    "id,agent_id,run_id,tool_name,call_id,excerpt,created_at_ms,expires_at_ms";

pub fn retry_delay_ms(attempt: u32) -> i64 {
    attempt
        .checked_sub(1)
        .and_then(|index| BOT_WAKE_RETRY_BACKOFF_MS.get(index as usize).copied())
        .unwrap_or(0)
}

/// Classifies only explicit transient failures or well-known transient messages.
/// Explicit terminal policy/cancel/auth/budget codes always take precedence.
pub fn is_transient_wake_failure(error_code: Option<&str>, original: Option<&str>) -> bool {
    let code = error_code.unwrap_or_default().trim().to_ascii_lowercase();
    let text = original.unwrap_or_default().trim().to_ascii_lowercase();
    let terminal_codes = [
        "cancelled",
        "cancel",
        "paused",
        "retired",
        "archived",
        "budget",
        "budget_paused",
        "no_model",
        "auth",
        "unauthorized",
        "forbidden",
        "policy",
        "invalid_request",
        "invalid",
        "owner",
        "connection_not_found",
        eggui_core::provider_failure::UNAUTHORIZED,
        eggui_core::provider_failure::FORBIDDEN,
        eggui_core::provider_failure::RESPONSE_TOO_LARGE,
        eggui_core::provider_failure::MALFORMED_RESPONSE,
        eggui_core::provider_failure::INVALID_CONNECTION,
        eggui_core::provider_failure::MISSING_SECRET,
    ];
    if terminal_codes.iter().any(|value| code == *value)
        || [
            "cancelled",
            "paused",
            "retired",
            "budget exhausted",
            "no model",
            "authentication",
            "unauthorized",
            "policy refused",
            "invalid request",
        ]
        .iter()
        .any(|value| text.contains(value))
    {
        return false;
    }
    if eggui_core::provider_failure::is_transient_code(&code)
        || matches!(code.as_str(), "watchdog" | "interrupted")
    {
        return true;
    }
    false
}

/// Returns an attempt-prefixed retry reason, bounded to 2,000 UTF-8 bytes.
pub fn retry_reason(attempt: u32, code: &str, original: &str) -> String {
    let code = bounded_utf8(code.trim(), 80);
    let prefix = format!("Retry attempt {attempt} after {code}: ");
    let safe_original = original
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect::<String>();
    let remaining = 2000usize.saturating_sub(prefix.len());
    format!(
        "{}{}",
        prefix,
        bounded_utf8(safe_original.trim(), remaining)
    )
}

fn bounded_utf8(value: impl AsRef<str>, max: usize) -> String {
    let value = value.as_ref();
    if value.len() <= max {
        return value.to_owned();
    }
    let mut end = max;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_owned()
}

#[derive(Debug, Clone)]
pub struct NewBotQuestion {
    pub bot_id: String,
    pub conversation_id: Option<String>,
    pub run_id: Option<String>,
    pub wake_id: Option<String>,
    pub questions_json: String,
    pub now_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotQuestionRecord {
    pub id: String,
    pub bot_id: String,
    pub conversation_id: Option<String>,
    pub run_id: Option<String>,
    pub wake_id: Option<String>,
    pub questions_json: String,
    pub answers_json: Option<String>,
    pub status: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    pub answered_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum BotQuestionAnswerOutcome {
    Answered(Box<BotQuestionRecord>),
    QuestionNotPending,
    QuestionExpired,
}

const BOT_QUESTION_COLUMNS: &str = "id,bot_id,conversation_id,run_id,wake_id,questions_json,answers_json,status,created_at_ms,expires_at_ms,answered_at_ms";
fn row_bot_question(row: &rusqlite::Row<'_>) -> rusqlite::Result<BotQuestionRecord> {
    Ok(BotQuestionRecord {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        conversation_id: row.get(2)?,
        run_id: row.get(3)?,
        wake_id: row.get(4)?,
        questions_json: row.get(5)?,
        answers_json: row.get(6)?,
        status: row.get(7)?,
        created_at_ms: row.get(8)?,
        expires_at_ms: row.get(9)?,
        answered_at_ms: row.get(10)?,
    })
}

impl Store {
    pub async fn record_run_tool_evidence(
        &self,
        input: NewRunToolEvidence,
    ) -> Result<Option<String>, StoreError> {
        if input.agent_id.is_empty()
            || input.run_id.is_empty()
            || input.tool_name.is_empty()
            || input.tool_name.len() > 120
            || input.excerpt.is_empty()
            || input.excerpt.len() > TOOL_EVIDENCE_MAX_EXCERPT_BYTES
        {
            return Err(StoreError("Invalid tool-result evidence.".into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let run_agent: Option<String> = tx.query_row("SELECT agent_id FROM runs WHERE id=?1", [&input.run_id], |r| r.get(0)).optional()?.flatten();
            if run_agent.as_deref() != Some(input.agent_id.as_str()) {
                tx.commit()?;
                return Ok(None);
            }
            if let Some(call_id) = input.call_id.as_deref() {
                let existing: Option<(String, String)> = tx
                    .query_row(
                        "SELECT id,excerpt FROM run_tool_evidence WHERE run_id=?1 AND call_id=?2",
                        params![input.run_id, call_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                if let Some((id, excerpt)) = existing {
                    tx.commit()?;
                    return Ok((excerpt == input.excerpt).then_some(id));
                }
            }
            let (rows, bytes): (i64, i64) = tx.query_row(
                "SELECT count(*),COALESCE(sum(length(CAST(excerpt AS BLOB))),0) FROM run_tool_evidence WHERE run_id=?1 AND agent_id=?2",
                params![input.run_id,input.agent_id], |r| Ok((r.get(0)?,r.get(1)?)),
            )?;
            if rows >= TOOL_EVIDENCE_MAX_ROWS || bytes + input.excerpt.len() as i64 > TOOL_EVIDENCE_MAX_TOTAL_BYTES {
                tx.commit()?; return Ok(None);
            }
            let id = format!("ev:{}", Uuid::new_v4());
            let created = now_ms();
            tx.execute("INSERT INTO run_tool_evidence(id,agent_id,run_id,tool_name,call_id,excerpt,created_at_ms,expires_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![id,input.agent_id,input.run_id,input.tool_name,input.call_id,input.excerpt,created,created.saturating_add(TOOL_EVIDENCE_TTL_MS)])?;
            tx.commit()?;
            Ok(Some(id))
        }).await
    }

    pub async fn run_tool_evidence(
        &self,
        id: String,
        agent_id: String,
        run_id: String,
        now_ms: i64,
    ) -> Result<Option<RunToolEvidenceRecord>, StoreError> {
        self.call(move |connection| Ok(connection.query_row(
            &format!("SELECT {RUN_TOOL_EVIDENCE_COLUMNS} FROM run_tool_evidence WHERE id=?1 AND agent_id=?2 AND run_id=?3 AND expires_at_ms>?4"),
            params![id,agent_id,run_id,now_ms],row_run_tool_evidence).optional()?)).await
    }

    pub async fn prune_run_tool_evidence(
        &self,
        now_ms: i64,
        limit: usize,
    ) -> Result<usize, StoreError> {
        let limit = limit.clamp(1, 1000) as i64;
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let changed = tx.execute("DELETE FROM run_tool_evidence WHERE id IN (SELECT id FROM run_tool_evidence WHERE expires_at_ms<=?1 ORDER BY expires_at_ms,id LIMIT ?2)",params![now_ms,limit])?;
            tx.commit()?; Ok(changed)
        }).await
    }

    pub async fn bot_wake_concurrency(&self) -> Result<i64, StoreError> {
        self.call(|connection| {
            let value: Option<String> = connection
                .query_row(
                    "SELECT value FROM app_settings WHERE key='bot_wake_concurrency'",
                    [],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(value
                .and_then(|v| v.parse::<i64>().ok())
                .filter(|v| (1..=8).contains(v))
                .unwrap_or(2))
        })
        .await
    }

    pub async fn set_bot_wake_concurrency(&self, value: i64) -> Result<(), StoreError> {
        if !(1..=8).contains(&value) {
            return Err(StoreError(
                "Bot wake concurrency must be between 1 and 8.".into(),
            ));
        }
        self.call(move |connection| {
            connection.execute("INSERT INTO app_settings(key,value) VALUES('bot_wake_concurrency',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[value.to_string()])?;
            Ok(())
        }).await
    }

    pub async fn create_bot_question(
        &self,
        input: NewBotQuestion,
    ) -> Result<BotQuestionRecord, StoreError> {
        if input.questions_json.is_empty() || input.questions_json.len() > 16_384 {
            return Err(StoreError("Invalid bot question set.".into()));
        }
        let parsed: serde_json::Value = serde_json::from_str(&input.questions_json)
            .map_err(|_| StoreError("Invalid bot question set.".into()))?;
        if !parsed
            .as_array()
            .is_some_and(|questions| !questions.is_empty() && questions.len() <= 5)
        {
            return Err(StoreError(
                "Bot question sets must contain 1 to 5 questions.".into(),
            ));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute("UPDATE bot_questions SET status='expired' WHERE bot_id=?1 AND status='pending' AND expires_at_ms<=?2",params![input.bot_id,input.now_ms])?;
            let existing: Option<String> = tx.query_row("SELECT id FROM bot_questions WHERE bot_id=?1 AND status='pending' LIMIT 1",[&input.bot_id],|r|r.get(0)).optional()?;
            if let Some(existing)=existing { let row=tx.query_row(&format!("SELECT {BOT_QUESTION_COLUMNS} FROM bot_questions WHERE id=?1"),[existing],row_bot_question)?; tx.commit()?; return Ok(row); }
            let id=Uuid::new_v4().to_string();
            tx.execute("INSERT INTO bot_questions(id,bot_id,conversation_id,run_id,wake_id,questions_json,status,created_at_ms,expires_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'pending',?7,?8)",params![id,input.bot_id,input.conversation_id,input.run_id,input.wake_id,input.questions_json,input.now_ms,input.now_ms.saturating_add(BOT_QUESTION_TTL_MS)])?;
            let row=tx.query_row(&format!("SELECT {BOT_QUESTION_COLUMNS} FROM bot_questions WHERE id=?1"),[&id],row_bot_question)?;
            tx.commit()?; Ok(row)
        }).await
    }

    pub async fn get_bot_question(
        &self,
        id: String,
        now_ms: i64,
    ) -> Result<Option<BotQuestionRecord>, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute("UPDATE bot_questions SET status='expired' WHERE id=?1 AND status='pending' AND expires_at_ms<=?2",params![id,now_ms])?;
            let row=tx.query_row(&format!("SELECT {BOT_QUESTION_COLUMNS} FROM bot_questions WHERE id=?1"),[&id],row_bot_question).optional()?;
            tx.commit()?; Ok(row)
        }).await
    }

    pub async fn pending_bot_questions(
        &self,
        conversation_id: String,
        now_ms: i64,
    ) -> Result<Vec<BotQuestionRecord>, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute("UPDATE bot_questions SET status='expired' WHERE conversation_id=?1 AND status='pending' AND expires_at_ms<=?2",params![conversation_id,now_ms])?;
            let mut q=tx.prepare(&format!("SELECT {BOT_QUESTION_COLUMNS} FROM bot_questions WHERE conversation_id=?1 AND status='pending' ORDER BY created_at_ms,id"))?;
            let rows=q.query_map(params![conversation_id],row_bot_question)?.collect::<Result<Vec<_>,_>>()?;
            drop(q); tx.commit()?; Ok(rows)
        }).await
    }

    pub async fn pending_bot_questions_for_bot(
        &self,
        bot_id: String,
        now_ms: i64,
    ) -> Result<Vec<BotQuestionRecord>, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute("UPDATE bot_questions SET status='expired' WHERE bot_id=?1 AND status='pending' AND expires_at_ms<=?2",params![bot_id,now_ms])?;
            let mut q=tx.prepare(&format!("SELECT {BOT_QUESTION_COLUMNS} FROM bot_questions WHERE bot_id=?1 AND status='pending' ORDER BY created_at_ms,id"))?;
            let rows=q.query_map(params![bot_id],row_bot_question)?.collect::<Result<Vec<_>,_>>()?;
            drop(q); tx.commit()?; Ok(rows)
        }).await
    }

    pub async fn answer_bot_question(
        &self,
        id: String,
        answers_json: String,
        now_ms: i64,
    ) -> Result<BotQuestionAnswerOutcome, StoreError> {
        if answers_json.is_empty()
            || answers_json.len() > 16_384
            || serde_json::from_str::<serde_json::Value>(&answers_json).is_err()
        {
            return Err(StoreError("Invalid bot question answers.".into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let current=tx.query_row(&format!("SELECT {BOT_QUESTION_COLUMNS} FROM bot_questions WHERE id=?1"),[&id],row_bot_question).optional()?;
            let Some(current)=current else { tx.commit()?; return Ok(BotQuestionAnswerOutcome::QuestionNotPending); };
            if current.status=="expired" || (current.status=="pending" && current.expires_at_ms<=now_ms) {
                tx.execute("UPDATE bot_questions SET status='expired' WHERE id=?1 AND status='pending'",[&id])?;
                tx.commit()?; return Ok(BotQuestionAnswerOutcome::QuestionExpired);
            }
            if current.status!="pending" { tx.commit()?; return Ok(BotQuestionAnswerOutcome::QuestionNotPending); }
            let changed=tx.execute("UPDATE bot_questions SET status='answered',answers_json=?2,answered_at_ms=?3 WHERE id=?1 AND status='pending' AND expires_at_ms>?3",params![id,answers_json,now_ms])?;
            if changed!=1 { tx.commit()?; return Ok(BotQuestionAnswerOutcome::QuestionExpired); }
            let row=tx.query_row(&format!("SELECT {BOT_QUESTION_COLUMNS} FROM bot_questions WHERE id=?1"),[&id],row_bot_question)?;
            tx.commit()?; Ok(BotQuestionAnswerOutcome::Answered(Box::new(row)))
        }).await
    }

    pub async fn prune_bot_questions(
        &self,
        now_ms: i64,
        limit: usize,
    ) -> Result<usize, StoreError> {
        let limit = limit.clamp(1, 1000) as i64;
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let cutoff=now_ms.saturating_sub(BOT_QUESTION_RETENTION_MS);
            let removed=tx.execute("DELETE FROM bot_questions WHERE id IN (SELECT id FROM bot_questions WHERE status IN ('answered','expired','cancelled') AND COALESCE(answered_at_ms,expires_at_ms,created_at_ms)<=?1 ORDER BY COALESCE(answered_at_ms,expires_at_ms,created_at_ms),id LIMIT ?2)",params![cutoff,limit])?;
            tx.commit()?; Ok(removed)
        }).await
    }

    /// Ensures that extraction covers this exact conversation branch/watermark.
    /// It inserts directly rather than coalescing over another branch or span.
    pub async fn ensure_compaction_extraction(
        &self,
        input: NewMemoryJob,
    ) -> Result<Option<MemoryJob>, StoreError> {
        if input.conversation_id.is_empty()
            || input.branch_id.is_empty()
            || input.through_message_id.is_empty()
            || input.model_connection_id.is_empty()
            || input.model_id.is_empty()
        {
            return Ok(None);
        }
        let key = memory_content_hash(
            &input.conversation_id,
            &format!("{}|{}", input.branch_id, input.through_message_id),
        );
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let existing: Option<(String, String, i64)> = tx
                .query_row(
                    "SELECT id,state,attempts FROM memory_jobs
                     WHERE conversation_id=?1 AND branch_id=?2 AND through_message_id=?3
                     ORDER BY created_at_ms DESC LIMIT 1",
                    params![
                        input.conversation_id,
                        input.branch_id,
                        input.through_message_id
                    ],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((id, state, attempts)) = existing {
                if matches!(state.as_str(), "queued" | "running" | "done") {
                    let job = load_memory_job(&tx, &id)?
                        .ok_or_else(|| StoreError("Memory job disappeared.".into()))?;
                    tx.commit()?;
                    return Ok(Some(job));
                }
                if attempts >= MAX_MEMORY_JOB_ATTEMPTS {
                    tx.commit()?;
                    return Ok(None);
                }
                let now = now_ms();
                let changed = tx.execute(
                    "UPDATE memory_jobs SET state='queued',last_error=NULL,
                        next_attempt_at_ms=?2,updated_at_ms=?2
                     WHERE id=?1 AND state IN ('failed','cancelled') AND attempts<?3",
                    params![id, now.saturating_add(90_000), MAX_MEMORY_JOB_ATTEMPTS],
                )?;
                if changed == 1 {
                    tx.execute(
                        "UPDATE memory_compaction_spans SET extraction_state='queued'
                         WHERE extraction_job_id=?1
                           AND extraction_state IN ('failed','unextractable')",
                        [&id],
                    )?;
                }
                let job = load_memory_job(&tx, &id)?
                    .ok_or_else(|| StoreError("Memory job disappeared.".into()))?;
                tx.commit()?;
                return Ok(Some(job));
            }
            let now=now_ms();
            let id=Uuid::new_v4().to_string();
            tx.execute("INSERT INTO memory_jobs(id,conversation_id,branch_id,through_message_id,run_id,model_connection_id,model_id,state,attempts,idempotency_key,next_attempt_at_ms,first_queued_at_ms,last_error,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,'queued',0,?8,?9,?9,NULL,?9,?9)",params![id,input.conversation_id,input.branch_id,input.through_message_id,input.run_id,input.model_connection_id,input.model_id,key,now.saturating_add(90_000)])?;
            let job=load_memory_job(&tx,&id)?.ok_or_else(||StoreError("Memory job disappeared.".into()))?;
            tx.commit()?; Ok(Some(job))
        }).await
    }

    /// Bounded repair for spans whose prior extraction failed or could not be
    /// enqueued. The existing extraction attempt counter is the retry cap.
    pub async fn retry_compaction_extraction_spans(
        &self,
        limit: usize,
    ) -> Result<usize, StoreError> {
        let limit = limit.clamp(1, 100) as i64;
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let rows = {
                let mut q = tx.prepare(
                    "SELECT s.id,s.conversation_id,s.branch_id,s.through_message_id,s.extraction_job_id,
                            COALESCE(b.model_connection_id,a.model_connection_id),
                            COALESCE(b.model_id,a.model_id)
                     FROM memory_compaction_spans s
                     JOIN agents a ON a.id=s.agent_id
                     LEFT JOIN bots b ON b.id=a.bot_id
                     WHERE s.extraction_state IN ('failed','unextractable')
                       AND (s.extraction_job_id IS NULL
                            OR EXISTS(SELECT 1 FROM memory_jobs j
                                      WHERE j.id=s.extraction_job_id
                                        AND j.state IN ('failed','cancelled')
                                        AND j.attempts<?1))
                     ORDER BY s.created_at_ms,s.id LIMIT ?2",
                )?;
                q.query_map(params![MAX_MEMORY_JOB_ATTEMPTS, limit], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<String>>(6)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?
            };
            let mut count = 0;
            for (span, conversation, branch, through, job, connection_id, model_id) in rows {
                let (Some(connection_id), Some(model_id)) = (connection_id, model_id) else {
                    continue;
                };
                if connection_id.trim().is_empty() || model_id.trim().is_empty() {
                    continue;
                }
                let now = now_ms();
                let next_attempt = now.saturating_add(90_000);
                let id = if let Some(id) = job {
                    let changed = tx.execute(
                        "UPDATE memory_jobs SET state='queued',last_error=NULL,
                            next_attempt_at_ms=?2,updated_at_ms=?2
                         WHERE id=?1 AND state IN ('failed','cancelled') AND attempts<?3",
                        params![id, next_attempt, MAX_MEMORY_JOB_ATTEMPTS],
                    )?;
                    if changed == 0 {
                        continue;
                    }
                    id
                } else {
                    let key = memory_content_hash(&conversation, &format!("{branch}|{through}"));
                    let candidate = Uuid::new_v4().to_string();
                    tx.execute(
                        "INSERT OR IGNORE INTO memory_jobs(id,conversation_id,branch_id,through_message_id,run_id,model_connection_id,model_id,state,attempts,idempotency_key,next_attempt_at_ms,first_queued_at_ms,last_error,created_at_ms,updated_at_ms)
                         VALUES(?1,?2,?3,?4,NULL,?5,?6,'queued',0,?7,?8,?8,NULL,?8,?8)",
                        params![
                            candidate,
                            conversation,
                            branch,
                            through,
                            connection_id,
                            model_id,
                            key,
                            next_attempt
                        ],
                    )?;
                    let (id, state, _attempts): (String, String, i64) = tx.query_row(
                        "SELECT id,state,attempts FROM memory_jobs WHERE idempotency_key=?1",
                        [&key],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )?;
                    if state == "done" {
                        tx.execute(
                            "UPDATE memory_compaction_spans SET extraction_job_id=?2,extraction_state='done'
                             WHERE id=?1 AND extraction_job_id IS NULL
                               AND extraction_state IN ('failed','unextractable')",
                            params![span, id],
                        )?;
                        continue;
                    }
                    if state != "queued" && state != "running" {
                        let changed = tx.execute(
                            "UPDATE memory_jobs SET state='queued',last_error=NULL,
                                next_attempt_at_ms=?2,updated_at_ms=?2
                             WHERE id=?1 AND state IN ('failed','cancelled') AND attempts<?3",
                            params![id, next_attempt, MAX_MEMORY_JOB_ATTEMPTS],
                        )?;
                        if changed == 0 {
                            continue;
                        }
                    }
                    id
                };
                let linked = tx.execute(
                    "UPDATE memory_compaction_spans SET extraction_job_id=?2,extraction_state='queued'
                     WHERE id=?1 AND extraction_state IN ('failed','unextractable')
                       AND (extraction_job_id IS NULL OR extraction_job_id=?2)",
                    params![span, id],
                )?;
                if linked == 1 {
                    count += 1;
                }
            }
            tx.commit()?;
            Ok(count)
        }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn setup() -> (tempfile::TempDir, Store) {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("continuity.sqlite3"))
            .await
            .unwrap();
        (directory, store)
    }

    async fn begin(store: &Store, conversation_id: &str) -> StartedRun {
        store
            .begin_run(BeginRun {
                conversation_id: conversation_id.into(),
                user_content: "The owner said the portal migration lands in March.".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap()
    }

    #[test]
    fn wake_retry_helpers_classify_and_bound_reasons() {
        assert_eq!(retry_delay_ms(0), 0);
        assert_eq!(retry_delay_ms(1), 60_000);
        assert_eq!(retry_delay_ms(2), 300_000);
        assert_eq!(retry_delay_ms(3), 1_800_000);
        assert_eq!(retry_delay_ms(4), 7_200_000);
        assert_eq!(retry_delay_ms(5), 0);
        assert!(is_transient_wake_failure(Some("TIMEOUT"), None));
        assert!(!is_transient_wake_failure(
            Some("timeout"),
            Some("budget exhausted")
        ));
        for code in [
            eggui_core::provider_failure::TIMEOUT,
            eggui_core::provider_failure::RATE_LIMITED,
            eggui_core::provider_failure::UNREACHABLE,
            eggui_core::provider_failure::UPSTREAM_5XX,
        ] {
            assert!(
                is_transient_wake_failure(Some(code), None),
                "{code} is transient"
            );
        }
        for code in [
            eggui_core::provider_failure::ERROR,
            eggui_core::provider_failure::UNAUTHORIZED,
            eggui_core::provider_failure::FORBIDDEN,
            eggui_core::provider_failure::RESPONSE_TOO_LARGE,
            eggui_core::provider_failure::MALFORMED_RESPONSE,
            eggui_core::provider_failure::INVALID_CONNECTION,
            eggui_core::provider_failure::MISSING_SECRET,
            "connection_not_found",
        ] {
            assert!(
                !is_transient_wake_failure(Some(code), None),
                "{code} is terminal"
            );
        }
        let reason = retry_reason(2, "provider_failed", &format!("{}\0", "é".repeat(2000)));
        assert!(reason.len() <= 2000);
        assert!(!reason.contains('\0'));
    }

    #[tokio::test]
    async fn tool_evidence_is_run_scoped_idempotent_and_prunable() {
        let (_directory, store) = setup().await;
        let bot = store.create_bot(Some("Evidence".into())).await.unwrap();
        let started = begin(&store, &bot.conversation_id).await;
        let run_id = started.run.id.clone();
        let agent_id = store
            .call(move |connection| {
                Ok(connection.query_row(
                    "SELECT agent_id FROM runs WHERE id=?1",
                    [run_id],
                    |row| row.get::<_, String>(0),
                )?)
            })
            .await
            .unwrap();
        let input = NewRunToolEvidence {
            agent_id: agent_id.clone(),
            run_id: started.run.id.clone(),
            tool_name: "read_file".into(),
            call_id: Some("call-1".into()),
            excerpt: "The deployment date is March.".into(),
        };
        let id = store
            .record_run_tool_evidence(input.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            store.record_run_tool_evidence(input.clone()).await.unwrap(),
            Some(id.clone()),
            "an identical retry reuses the same evidence id"
        );
        let mut duplicate = input.clone();
        duplicate.excerpt = "different retry result".into();
        assert_eq!(
            store.record_run_tool_evidence(duplicate).await.unwrap(),
            None,
            "different text under the same call id must not reuse the first id"
        );
        let mut wrong_owner = input.clone();
        wrong_owner.agent_id = "another-agent".into();
        assert_eq!(
            store.record_run_tool_evidence(wrong_owner).await.unwrap(),
            None
        );
        let record = store
            .run_tool_evidence(
                id.clone(),
                agent_id.clone(),
                started.run.id.clone(),
                now_ms(),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(record.excerpt, "The deployment date is March.");
        assert!(
            store
                .run_tool_evidence(id.clone(), "another-agent".into(), started.run.id, now_ms())
                .await
                .unwrap()
                .is_none()
        );
        store
            .call({
                let id = id.clone();
                move |connection| {
                    connection.execute(
                        "UPDATE run_tool_evidence SET expires_at_ms=0 WHERE id=?1",
                        [id],
                    )?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        assert_eq!(store.prune_run_tool_evidence(1, 10).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn bot_questions_are_durable_unique_and_answered_once() {
        let (_directory, store) = setup().await;
        let bot = store.create_bot(Some("Questions".into())).await.unwrap();
        let question = store
            .create_bot_question(NewBotQuestion {
                bot_id: bot.id.clone(),
                conversation_id: Some(bot.conversation_id.clone()),
                run_id: None,
                wake_id: None,
                questions_json: r#"["Which month?"]"#.into(),
                now_ms: 10,
            })
            .await
            .unwrap();
        let duplicate = store
            .create_bot_question(NewBotQuestion {
                bot_id: bot.id.clone(),
                conversation_id: Some(bot.conversation_id.clone()),
                run_id: None,
                wake_id: None,
                questions_json: r#"["A replacement question"]"#.into(),
                now_ms: 20,
            })
            .await
            .unwrap();
        assert_eq!(duplicate.id, question.id);
        assert_eq!(duplicate.questions_json, question.questions_json);
        assert_eq!(
            store
                .pending_bot_questions(bot.conversation_id.clone(), 30)
                .await
                .unwrap()
                .len(),
            1
        );
        let answered = store
            .answer_bot_question(question.id.clone(), r#"["March"]"#.into(), 30)
            .await
            .unwrap();
        assert!(matches!(answered, BotQuestionAnswerOutcome::Answered(_)));
        assert_eq!(
            store
                .answer_bot_question(question.id, r#"["April"]"#.into(), 31)
                .await
                .unwrap(),
            BotQuestionAnswerOutcome::QuestionNotPending
        );
        let expired = store
            .create_bot_question(NewBotQuestion {
                bot_id: bot.id,
                conversation_id: None,
                run_id: None,
                wake_id: None,
                questions_json: r#"["Still there?"]"#.into(),
                now_ms: 40,
            })
            .await
            .unwrap();
        assert_eq!(
            store
                .answer_bot_question(expired.id, r#"["No"]"#.into(), i64::MAX)
                .await
                .unwrap(),
            BotQuestionAnswerOutcome::QuestionExpired
        );
    }

    #[tokio::test]
    async fn extraction_jobs_and_compaction_nodes_cover_exact_spans() {
        let (_directory, store) = setup().await;
        let bot = store.create_bot(Some("Compaction".into())).await.unwrap();
        let started = begin(&store, &bot.conversation_id).await;
        let input = NewMemoryJob {
            conversation_id: bot.conversation_id.clone(),
            branch_id: started.run.branch_id.clone(),
            through_message_id: started.user_message.id.clone(),
            run_id: Some(started.run.id.clone()),
            model_connection_id: "connection".into(),
            model_id: "model".into(),
        };
        let job = store
            .ensure_compaction_extraction(input.clone())
            .await
            .unwrap()
            .unwrap();
        let duplicate = store
            .ensure_compaction_extraction(input.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(duplicate.id, job.id);
        let mut later = input;
        later.through_message_id = "later-watermark".into();
        let later_job = store
            .ensure_compaction_extraction(later)
            .await
            .unwrap()
            .unwrap();
        assert_ne!(later_job.id, job.id);

        let update = store
            .apply_compaction_summary(
                bot.conversation_id.clone(),
                started.run.branch_id.clone(),
                started.user_message.id.clone(),
                "The portal migration lands in March.".into(),
                1,
                Some(job.id.clone()),
                "queued".into(),
            )
            .await
            .unwrap();
        assert!(matches!(update, SummaryUpdate::Written(_)));
        let (count, job_id, state, summary): (i64, String, String, String) = store
            .call({
                let conversation_id = bot.conversation_id;
                let branch_id = started.run.branch_id;
                let through = started.user_message.id;
                move |connection| {
                    Ok(connection.query_row(
                        "SELECT s.message_count,s.extraction_job_id,s.extraction_state,n.summary FROM memory_compaction_spans s JOIN memory_summary_nodes n ON n.id=s.summary_node_id WHERE s.conversation_id=?1 AND s.branch_id=?2 AND s.through_message_id=?3",
                        params![conversation_id,branch_id,through],
                        |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)),
                    )?)
                }
            })
            .await
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(job_id, job.id);
        assert_eq!(state, "queued");
        assert_eq!(summary, "The portal migration lands in March.");
    }

    async fn compaction_span_state(
        store: &Store,
        conversation_id: &str,
        branch_id: &str,
        through_message_id: &str,
    ) -> String {
        let conversation_id = conversation_id.to_owned();
        let branch_id = branch_id.to_owned();
        let through_message_id = through_message_id.to_owned();
        store
            .call(move |connection| {
                Ok(connection.query_row(
                    "SELECT extraction_state FROM memory_compaction_spans
                     WHERE conversation_id=?1 AND branch_id=?2 AND through_message_id=?3",
                    params![conversation_id, branch_id, through_message_id],
                    |row| row.get(0),
                )?)
            })
            .await
            .unwrap()
    }

    async fn memory_job_state(store: &Store, id: &str) -> (String, i64) {
        let id = id.to_owned();
        store
            .call(move |connection| {
                Ok(connection.query_row(
                    "SELECT state,attempts FROM memory_jobs WHERE id=?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?)
            })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn compaction_span_tracks_done_and_failed_jobs() {
        let (_directory, store) = setup().await;
        let bot = store
            .create_bot(Some("Compaction sync".into()))
            .await
            .unwrap();
        let started = begin(&store, &bot.conversation_id).await;
        let branch = started.run.branch_id.clone();
        let through = started.user_message.id.clone();
        let job = store
            .ensure_compaction_extraction(NewMemoryJob {
                conversation_id: bot.conversation_id.clone(),
                branch_id: branch.clone(),
                through_message_id: through.clone(),
                run_id: Some(started.run.id.clone()),
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap()
            .unwrap();
        store
            .apply_compaction_summary(
                bot.conversation_id.clone(),
                branch.clone(),
                through.clone(),
                "The extraction succeeds.".into(),
                1,
                Some(job.id.clone()),
                "queued".into(),
            )
            .await
            .unwrap();
        assert_eq!(
            compaction_span_state(&store, &bot.conversation_id, &branch, &through).await,
            "queued"
        );
        let claimed = store
            .claim_memory_job(job.id.clone())
            .await
            .unwrap()
            .unwrap();
        store
            .finish_memory_job(claimed.id, "done".into(), None)
            .await
            .unwrap();
        assert_eq!(
            compaction_span_state(&store, &bot.conversation_id, &branch, &through).await,
            "done",
            "a successful job moves its span to done"
        );

        // Settle the first run marker so the fixture can add a real later
        // message on the same branch as the failed span watermark.
        store
            .call({
                let run_id = started.run.id.clone();
                move |connection| {
                    connection
                        .execute("UPDATE runs SET status='completed' WHERE id=?1", [run_id])?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let failed_started = begin(&store, &bot.conversation_id).await;
        assert_eq!(failed_started.run.branch_id, branch);
        let failed_through = failed_started.user_message.id.clone();
        let failed_job = store
            .ensure_compaction_extraction(NewMemoryJob {
                conversation_id: bot.conversation_id.clone(),
                branch_id: branch.clone(),
                through_message_id: failed_through.clone(),
                run_id: Some(started.run.id.clone()),
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap()
            .unwrap();
        let failed_update = store
            .apply_compaction_summary(
                bot.conversation_id.clone(),
                branch.clone(),
                failed_through.clone(),
                "The extraction fails.".into(),
                6,
                Some(failed_job.id.clone()),
                "queued".into(),
            )
            .await
            .unwrap();
        assert!(matches!(failed_update, SummaryUpdate::Written(_)));
        let claimed = store
            .claim_memory_job(failed_job.id.clone())
            .await
            .unwrap()
            .unwrap();
        store
            .finish_memory_job(claimed.id, "failed".into(), Some("provider_error".into()))
            .await
            .unwrap();
        assert_eq!(
            compaction_span_state(&store, &bot.conversation_id, &branch, &failed_through).await,
            "failed",
            "a failed job moves its span to failed"
        );
        let spans: i64 = store
            .call({
                let conversation_id = bot.conversation_id.clone();
                move |connection| {
                    Ok(connection.query_row(
                        "SELECT count(*) FROM memory_compaction_spans WHERE conversation_id=?1",
                        [conversation_id],
                        |row| row.get(0),
                    )?)
                }
            })
            .await
            .unwrap();
        assert_eq!(spans, 2, "job settlement never deletes a span");
    }

    async fn maintenance_job_state(store: &Store, id: &str) -> (String, i64) {
        let id = id.to_owned();
        store
            .call(move |connection| {
                Ok(connection.query_row(
                    "SELECT state,attempts FROM memory_maintenance_jobs WHERE id=?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?)
            })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn cancelled_extraction_job_ignores_late_finish_and_retry() {
        let (_directory, store) = setup().await;
        let bot = store
            .create_bot(Some("Cancelled extraction".into()))
            .await
            .unwrap();
        let started = begin(&store, &bot.conversation_id).await;
        let branch = started.run.branch_id.clone();
        let through = started.user_message.id.clone();
        let job = store
            .ensure_compaction_extraction(NewMemoryJob {
                conversation_id: bot.conversation_id.clone(),
                branch_id: branch.clone(),
                through_message_id: through.clone(),
                run_id: Some(started.run.id.clone()),
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap()
            .unwrap();
        store
            .apply_compaction_summary(
                bot.conversation_id.clone(),
                branch.clone(),
                through.clone(),
                "A cancelled extraction.".into(),
                1,
                Some(job.id.clone()),
                "queued".into(),
            )
            .await
            .unwrap();
        let claimed = store
            .claim_memory_job(job.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            memory_job_state(&store, &job.id).await,
            ("running".into(), 1)
        );
        assert_eq!(
            store
                .cancel_memory_jobs_for_conversation(bot.conversation_id.clone())
                .await
                .unwrap(),
            1
        );
        store
            .finish_memory_job(claimed.id.clone(), "done".into(), None)
            .await
            .unwrap();
        assert_eq!(
            memory_job_state(&store, &job.id).await,
            ("cancelled".into(), 1),
            "a late finish leaves the cancelled job and its attempts unchanged"
        );
        assert_eq!(
            compaction_span_state(&store, &bot.conversation_id, &branch, &through).await,
            "queued",
            "a 0-row finish never moves the compaction span"
        );
        store
            .retry_memory_job(job.id.clone(), Some("late_provider_error".into()))
            .await
            .unwrap();
        assert_eq!(
            memory_job_state(&store, &job.id).await,
            ("cancelled".into(), 1),
            "a late retry never requeues a cancelled job"
        );
        assert_eq!(
            compaction_span_state(&store, &bot.conversation_id, &branch, &through).await,
            "queued"
        );
    }

    #[tokio::test]
    async fn running_extraction_job_keeps_first_terminal_state_and_retries_until_cap() {
        let (_directory, store) = setup().await;
        let bot = store
            .create_bot(Some("Terminal extraction".into()))
            .await
            .unwrap();
        let started = begin(&store, &bot.conversation_id).await;
        let job = store
            .ensure_compaction_extraction(NewMemoryJob {
                conversation_id: bot.conversation_id.clone(),
                branch_id: started.run.branch_id.clone(),
                through_message_id: started.user_message.id.clone(),
                run_id: Some(started.run.id.clone()),
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap()
            .unwrap();
        let claimed = store
            .claim_memory_job(job.id.clone())
            .await
            .unwrap()
            .unwrap();
        store
            .finish_memory_job(claimed.id.clone(), "done".into(), None)
            .await
            .unwrap();
        store
            .finish_memory_job(claimed.id.clone(), "failed".into(), Some("late".into()))
            .await
            .unwrap();
        store
            .retry_memory_job(claimed.id.clone(), Some("late".into()))
            .await
            .unwrap();
        assert_eq!(
            memory_job_state(&store, &job.id).await,
            ("done".into(), 1),
            "only a running job may settle or retry"
        );

        let retry_bot = store
            .create_bot(Some("Retry extraction".into()))
            .await
            .unwrap();
        let retry_started = begin(&store, &retry_bot.conversation_id).await;
        let retry_job = store
            .ensure_compaction_extraction(NewMemoryJob {
                conversation_id: retry_bot.conversation_id.clone(),
                branch_id: retry_started.run.branch_id.clone(),
                through_message_id: retry_started.user_message.id.clone(),
                run_id: Some(retry_started.run.id.clone()),
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap()
            .unwrap();
        for attempt in 1..=3 {
            let claimed = store
                .claim_memory_job(retry_job.id.clone())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(claimed.attempts, attempt);
            store
                .retry_memory_job(retry_job.id.clone(), Some("provider_timeout".into()))
                .await
                .unwrap();
            let expected = if attempt < 3 { "queued" } else { "failed" };
            assert_eq!(
                memory_job_state(&store, &retry_job.id).await,
                (expected.into(), attempt)
            );
        }
    }

    #[tokio::test]
    async fn cancelled_maintenance_job_ignores_late_settlement_and_running_jobs_retry_atomic() {
        let (_directory, store) = setup().await;
        let job = store
            .enqueue_memory_maintenance("global".into(), None)
            .await
            .unwrap();
        let claimed = store
            .claim_memory_maintenance_job(job.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(claimed.attempts, 1);
        store
            .call({
                let id = job.id.clone();
                move |connection| {
                    connection.execute(
                        "UPDATE memory_maintenance_jobs SET state='cancelled' WHERE id=?1",
                        [id],
                    )?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        store
            .finish_memory_maintenance_job(job.id.clone(), "done".into(), None)
            .await
            .unwrap();
        store
            .retry_memory_maintenance_job(job.id.clone(), Some("late".into()))
            .await
            .unwrap();
        assert_eq!(
            maintenance_job_state(&store, &job.id).await,
            ("cancelled".into(), 1)
        );

        let retry_job = store
            .enqueue_memory_maintenance("global".into(), None)
            .await
            .unwrap();
        for attempt in 1..=3 {
            let claimed = store
                .claim_memory_maintenance_job(retry_job.id.clone())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(claimed.attempts, attempt);
            store
                .retry_memory_maintenance_job(retry_job.id.clone(), Some("provider_busy".into()))
                .await
                .unwrap();
            let expected = if attempt < 3 { "queued" } else { "failed" };
            assert_eq!(
                maintenance_job_state(&store, &retry_job.id).await,
                (expected.into(), attempt)
            );
        }
        store
            .finish_memory_maintenance_job(retry_job.id.clone(), "done".into(), None)
            .await
            .unwrap();
        assert_eq!(
            maintenance_job_state(&store, &retry_job.id).await,
            ("failed".into(), 3)
        );

        let first_terminal = store
            .enqueue_memory_maintenance("global".into(), None)
            .await
            .unwrap();
        let claimed = store
            .claim_memory_maintenance_job(first_terminal.id.clone())
            .await
            .unwrap()
            .unwrap();
        store
            .finish_memory_maintenance_job(claimed.id.clone(), "done".into(), None)
            .await
            .unwrap();
        store
            .finish_memory_maintenance_job(claimed.id.clone(), "failed".into(), None)
            .await
            .unwrap();
        assert_eq!(
            maintenance_job_state(&store, &first_terminal.id).await,
            ("done".into(), 1)
        );
    }

    #[tokio::test]
    async fn failed_span_sweep_retries_within_cap_and_skips_unextractable_without_model() {
        let (_directory, store) = setup().await;
        let bot = store
            .create_bot(Some("Span retry owner".into()))
            .await
            .unwrap();
        store
            .set_bot_model_binding(bot.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        let started = begin(&store, &bot.conversation_id).await;
        let branch = started.run.branch_id.clone();
        let through = started.user_message.id.clone();
        let job = store
            .ensure_compaction_extraction(NewMemoryJob {
                conversation_id: bot.conversation_id.clone(),
                branch_id: branch.clone(),
                through_message_id: through.clone(),
                run_id: Some(started.run.id.clone()),
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap()
            .unwrap();
        store
            .apply_compaction_summary(
                bot.conversation_id.clone(),
                branch.clone(),
                through.clone(),
                "Retry this extraction.".into(),
                1,
                Some(job.id.clone()),
                "queued".into(),
            )
            .await
            .unwrap();
        for attempt in 1..=3 {
            let claimed = store
                .claim_memory_job(job.id.clone())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(claimed.attempts, attempt);
            store
                .finish_memory_job(
                    job.id.clone(),
                    "failed".into(),
                    Some("provider_timeout".into()),
                )
                .await
                .unwrap();
            let retried = store.retry_compaction_extraction_spans(10).await.unwrap();
            if attempt < 3 {
                assert_eq!(retried, 1, "a failed span is selected for retry");
                assert_eq!(
                    compaction_span_state(&store, &bot.conversation_id, &branch, &through).await,
                    "queued"
                );
                assert_eq!(
                    memory_job_state(&store, &job.id).await,
                    ("queued".into(), attempt)
                );
            } else {
                assert_eq!(retried, 0, "the sweep stops at the fixed attempt cap");
                assert_eq!(
                    compaction_span_state(&store, &bot.conversation_id, &branch, &through).await,
                    "failed"
                );
                assert_eq!(
                    memory_job_state(&store, &job.id).await,
                    ("failed".into(), 3)
                );
            }
        }
        let jobs: i64 = store
            .call({
                let conversation_id = bot.conversation_id.clone();
                move |connection| {
                    Ok(connection.query_row(
                        "SELECT count(*) FROM memory_jobs WHERE conversation_id=?1",
                        [conversation_id],
                        |row| row.get(0),
                    )?)
                }
            })
            .await
            .unwrap();
        assert_eq!(jobs, 1, "the retry sweep never creates a replacement job");

        let no_model = store
            .create_bot(Some("No model span owner".into()))
            .await
            .unwrap();
        let no_model_started = begin(&store, &no_model.conversation_id).await;
        let no_model_branch = no_model_started.run.branch_id.clone();
        let no_model_through = no_model_started.user_message.id.clone();
        store
            .apply_compaction_summary(
                no_model.conversation_id.clone(),
                no_model_branch.clone(),
                no_model_through.clone(),
                "No model can extract this span.".into(),
                1,
                None,
                "unextractable".into(),
            )
            .await
            .unwrap();
        assert_eq!(
            store.retry_compaction_extraction_spans(10).await.unwrap(),
            0
        );
        assert_eq!(
            compaction_span_state(
                &store,
                &no_model.conversation_id,
                &no_model_branch,
                &no_model_through
            )
            .await,
            "unextractable",
            "an unextractable span with no model is never marked done"
        );
        let spans: i64 = store
            .call({
                let conversation_id = no_model.conversation_id.clone();
                move |connection| {
                    Ok(connection.query_row(
                        "SELECT count(*) FROM memory_compaction_spans WHERE conversation_id=?1",
                        [conversation_id],
                        |row| row.get(0),
                    )?)
                }
            })
            .await
            .unwrap();
        assert_eq!(spans, 1, "the sweep never deletes a span");
    }

    #[tokio::test]
    async fn due_wake_batch_respects_configured_concurrency() {
        let (_directory, store) = setup().await;
        store.set_bot_wake_concurrency(2).await.unwrap();
        let scheduled = now_ms() - 1;
        for name in ["Wake one", "Wake two", "Wake three"] {
            let bot = store.create_bot(Some(name.into())).await.unwrap();
            store
                .set_bot_model_binding(bot.id.clone(), "connection".into(), "model".into())
                .await
                .unwrap();
            store
                .set_bot_budget(bot.id.clone(), Some(100_000), Some(0))
                .await
                .unwrap();
            store
                .enqueue_bot_wake(
                    bot.id,
                    "timer".into(),
                    "Run the scheduled check.".into(),
                    scheduled,
                    0,
                    i64::MAX,
                )
                .await
                .unwrap();
        }
        let first = store
            .claim_due_bot_wakes(scheduled, "2099-12-31".into(), 8, 8)
            .await
            .unwrap();
        assert_eq!(first.len(), 2);
        assert!(first.iter().all(|wake| wake.state == "claimed"));
        assert!(
            store
                .claim_due_bot_wakes(scheduled, "2099-12-31".into(), 8, 8)
                .await
                .unwrap()
                .is_empty()
        );
        store.set_bot_wake_concurrency(3).await.unwrap();
        assert_eq!(
            store
                .claim_due_bot_wakes(scheduled, "2099-12-31".into(), 8, 8)
                .await
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn transient_wake_failure_schedules_a_linked_bounded_retry() {
        let (_directory, store) = setup().await;
        store.set_bot_wake_concurrency(2).await.unwrap();
        let bot = store.create_bot(Some("Retry".into())).await.unwrap();
        store
            .set_bot_model_binding(bot.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        store
            .set_bot_budget(bot.id.clone(), Some(100_000), Some(0))
            .await
            .unwrap();
        let scheduled = now_ms() - 1;
        let wake = store
            .enqueue_bot_wake(
                bot.id.clone(),
                "timer".into(),
                "Check for updates.".into(),
                scheduled,
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        let claimed = store
            .claim_due_bot_wake(scheduled, "2099-12-31".into(), 8)
            .await
            .unwrap()
            .unwrap();
        let settled_at = now_ms();
        let settlement = store
            .finish_bot_wake(
                claimed.id.clone(),
                claimed.lease_token,
                "failed".into(),
                None,
                Some("provider_timeout".into()),
                Some("Provider timed out".into()),
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        assert!(settlement.applied);
        let retry = store
            .list_bot_wakes(bot.id, 10)
            .await
            .unwrap()
            .into_iter()
            .find(|row| row.retry_of.as_deref() == Some(wake.id.as_str()))
            .unwrap();
        assert_eq!(retry.state, "queued");
        assert_eq!(retry.attempt, 1);
        assert!(retry.scheduled_for_ms >= settled_at + 60_000);
        assert!(
            retry.reason.starts_with("retry:1 after provider_timeout;"),
            "the linked retry carries the merged attempt-prefixed reason"
        );
    }

    async fn settled_wake(
        store: &Store,
        bot_id: &str,
        code: &str,
        message: Option<&str>,
    ) -> (String, Vec<BotWakeRecord>) {
        let wake = store
            .enqueue_bot_wake(
                bot_id.to_owned(),
                "timer".into(),
                "Check for updates.".into(),
                now_ms() - 1,
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        let claimed = store
            .claim_due_bot_wake(now_ms() - 1, "2099-12-31".into(), 8)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(claimed.id, wake.id);
        let settlement = store
            .finish_bot_wake(
                claimed.id,
                claimed.lease_token,
                "failed".into(),
                None,
                Some(code.into()),
                message.map(str::to_owned),
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        assert!(settlement.applied);
        let wakes = store.list_bot_wakes(bot_id.to_owned(), 10).await.unwrap();
        (wake.id, wakes)
    }

    async fn ready_bot(store: &Store, name: &str) -> BotRecord {
        let bot = store.create_bot(Some(name.to_owned())).await.unwrap();
        store
            .set_bot_model_binding(bot.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        store
            .set_bot_budget(bot.id.clone(), Some(100_000), Some(0))
            .await
            .unwrap();
        bot
    }

    #[tokio::test]
    async fn actual_provider_codes_schedule_only_transient_retries() {
        for code in [
            eggui_core::provider_failure::UNREACHABLE,
            eggui_core::provider_failure::TIMEOUT,
            eggui_core::provider_failure::RATE_LIMITED,
            eggui_core::provider_failure::UPSTREAM_5XX,
        ] {
            let (_directory, store) = setup().await;
            let bot = ready_bot(&store, "Transient owner").await;
            let (wake_id, wakes) =
                settled_wake(&store, &bot.id, code, Some("Provider failed.")).await;
            let retries: Vec<_> = wakes
                .iter()
                .filter(|wake| wake.retry_of.as_deref() == Some(wake_id.as_str()))
                .collect();
            assert_eq!(retries.len(), 1, "{code} schedules exactly one retry");
            assert_eq!(retries[0].state, "queued");
            assert_eq!(retries[0].attempt, 1);
            assert_eq!(
                wakes
                    .iter()
                    .filter(|wake| matches!(wake.state.as_str(), "queued" | "claimed" | "running"))
                    .count(),
                1,
                "{code} preserves one open wake"
            );
            assert_eq!(
                wakes.iter().find(|wake| wake.id == wake_id).unwrap().state,
                "failed"
            );
        }
        for code in [
            eggui_core::provider_failure::UNAUTHORIZED,
            eggui_core::provider_failure::FORBIDDEN,
            eggui_core::provider_failure::ERROR,
            eggui_core::provider_failure::MALFORMED_RESPONSE,
            "connection_not_found",
        ] {
            let (_directory, store) = setup().await;
            let bot = ready_bot(&store, "Terminal owner").await;
            let (_wake_id, wakes) =
                settled_wake(&store, &bot.id, code, Some("Provider failed.")).await;
            assert_eq!(wakes.len(), 1, "{code} never schedules a retry");
            assert_eq!(wakes[0].state, "failed");
            assert_eq!(wakes[0].retry_of, None);
        }
    }

    #[tokio::test]
    async fn retry_respects_daily_cap_and_bot_eligibility() {
        let (_directory, store) = setup().await;
        let capped = ready_bot(&store, "Capped owner").await;
        store
            .call({
                let bot_id = capped.id.clone();
                move |connection| {
                    connection
                        .execute("UPDATE bots SET wake_cap_per_day=1 WHERE id=?1", [&bot_id])?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let (wake_id, wakes) = settled_wake(
            &store,
            &capped.id,
            eggui_core::provider_failure::TIMEOUT,
            Some("Provider timed out."),
        )
        .await;
        assert_eq!(wakes.len(), 1, "cap=1 leaves one failed wake and no retry");
        assert_eq!(wakes[0].id, wake_id);
        assert_eq!(wakes[0].state, "failed");
        assert!(
            wakes[0]
                .error_message
                .as_deref()
                .unwrap_or_default()
                .contains("daily wake cap")
        );

        let (_directory, store) = setup().await;
        let over_budget = ready_bot(&store, "Over budget owner").await;
        let wake = store
            .enqueue_bot_wake(
                over_budget.id.clone(),
                "timer".into(),
                "Check for updates.".into(),
                now_ms() - 1,
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        let claimed = store
            .claim_due_bot_wake(now_ms() - 1, "2099-12-31".into(), 8)
            .await
            .unwrap()
            .unwrap();
        store
            .set_bot_budget(over_budget.id.clone(), Some(0), None)
            .await
            .unwrap();
        store
            .finish_bot_wake(
                claimed.id,
                claimed.lease_token,
                "failed".into(),
                None,
                Some(eggui_core::provider_failure::TIMEOUT.into()),
                Some("Provider timed out.".into()),
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        let wakes = store
            .list_bot_wakes(over_budget.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(wakes.len(), 1, "an over-budget bot does not retry");
        assert_eq!(wakes[0].id, wake.id);
        assert_eq!(wakes[0].state, "failed");

        let (_directory, store) = setup().await;
        let paused = ready_bot(&store, "Paused owner").await;
        let wake = store
            .enqueue_bot_wake(
                paused.id.clone(),
                "timer".into(),
                "Check for updates.".into(),
                now_ms() - 1,
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        let claimed = store
            .claim_due_bot_wake(now_ms() - 1, "2099-12-31".into(), 8)
            .await
            .unwrap()
            .unwrap();
        store
            .pause_bot(paused.id.clone(), Some("owner paused".into()))
            .await
            .unwrap();
        store
            .finish_bot_wake(
                claimed.id,
                claimed.lease_token,
                "failed".into(),
                None,
                Some(eggui_core::provider_failure::TIMEOUT.into()),
                Some("Provider timed out.".into()),
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        let wakes = store.list_bot_wakes(paused.id.clone(), 10).await.unwrap();
        assert_eq!(wakes.len(), 1, "an inactive bot does not retry");
        assert_eq!(wakes[0].id, wake.id);
        assert_eq!(wakes[0].state, "failed");
    }
}
