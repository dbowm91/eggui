//! Compacts a conversation into a bounded rolling summary on the maintenance
//! pass. The closed prefix is archived in the same transaction as the summary:
//! messages are retained, exportable and searchable, but ordinary branch loads,
//! the chat timeline and accounting stop reading them. Nothing is deleted or
//! rewritten.

use std::{
    collections::HashSet,
    sync::{Mutex, OnceLock},
};

use eggui_core::MessageRecord;
use eggui_integrations::openai::ChatMessage;
use eggui_store::{BotUsageCharge, ConversationDetail, ConversationSummaryRecord, SummaryUpdate};
use tokio::sync::watch;

use super::brief::is_wake_brief;
use crate::locks::RecoverPoison as _;
use crate::{AppState, message_text};

/// The message count since the installed summary that triggers compaction.
pub(crate) const COMPACTION_MESSAGE_THRESHOLD: usize = 200;
/// The byte count since the installed summary that triggers compaction.
pub(crate) const COMPACTION_BYTE_THRESHOLD: usize = 96 * 1024;
/// Keep the newest visible owner/assistant turns live. Wake briefs
/// do not consume this count.
pub(crate) const COMPACTION_KEEP_VISIBLE_MESSAGES: usize = 8;
/// Bound the visible text retained after the summary watermark.
pub(crate) const COMPACTION_KEEP_TAIL_BYTES: usize = 64 * 1024;
/// The store's summary writer refuses more than this.
const SUMMARY_MAX_BYTES: usize = 4_096;
/// The part of the previous summary a replacement always carries verbatim, so
/// commitments survive repeated compaction.
const PREVIOUS_CARRY_BYTES: usize = 2 * 1024;
const DIGEST_LINE_CHARS: usize = 160;
const COMMITMENT_LINE_CHARS: usize = 200;
const MAX_COMMITMENT_LINES: usize = 24;
const DIGEST_HEADER: &str = "Recent turns:";
const COMMITMENTS_HEADER: &str = "Open commitments:";
const DECISIONS_HEADER: &str = "Decisions:";
const QUESTIONS_HEADER: &str = "Unresolved questions:";

static COMPACTING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn compacting() -> &'static Mutex<HashSet<String>> {
    COMPACTING.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Removes the branch from the in-process lock however the task exits.
struct CompactionLock(String);

impl Drop for CompactionLock {
    fn drop(&mut self) {
        compacting()
            .lock()
            .recover("bot compaction set")
            .remove(&self.0);
    }
}

fn try_lock(key: &str) -> Option<CompactionLock> {
    let mut set = compacting().lock().recover("bot compaction set");
    set.insert(key.to_owned())
        .then(|| CompactionLock(key.to_owned()))
}

/// Maintenance entry point: every active bot, then every other branch whose
/// live tail crossed the thresholds. One pass in this process.
pub(crate) async fn run(state: &AppState) {
    let Ok(bots) = state.store.list_bots().await else {
        return;
    };
    for bot in bots.into_iter().filter(|bot| bot.state == "active") {
        // Annotate stale proposal targets on the pass without resolving
        // them, so the owner can still review or reject the proposal.
        let _ = state.store.expire_memory_proposals(bot.id.clone()).await;
        let _ = compact_bot(state, &bot).await;
        // The background transcript is never sent to a provider, but
        // it must not grow without bound either. It is compacted with the same
        // rule, so the oversight surface keeps a recent window and a summary.
        if let Ok(Some(branch)) = state
            .store
            .background_branch(bot.conversation_id.clone())
            .await
        {
            let _ = compact_branch(state, &bot.conversation_id, &branch).await;
        }
    }
    // Ordinary, lead and subagent conversations compact on the same
    // cadence. The query is bounded to branches that actually crossed the
    // threshold, so the pass never loads every transcript.
    let candidates = state
        .store
        .branches_needing_compaction(
            COMPACTION_BYTE_THRESHOLD as i64,
            COMPACTION_MESSAGE_THRESHOLD as i64,
            32,
        )
        .await
        .unwrap_or_default();
    for (conversation_id, branch_id) in candidates {
        let _ = compact_branch(state, &conversation_id, &branch_id).await;
    }
    // A watermark that claims messages the store never archived is
    // closed on this pass, independently of the tail threshold. The query is
    // bounded to the branches that carry such a claim, so the pass still
    // never loads every transcript.
    let covered = state
        .store
        .branches_needing_prefix_close(32)
        .await
        .unwrap_or_default();
    for (conversation_id, branch_id) in covered {
        let _ = compact_branch(state, &conversation_id, &branch_id).await;
    }
}

/// Compact one bot if its conversation crossed the threshold. Returns None
/// when there was nothing to do or another pass already holds the lock.
pub(crate) async fn compact_bot(
    state: &AppState,
    bot: &eggui_store::BotRecord,
) -> Option<SummaryUpdate<ConversationSummaryRecord>> {
    let detail = state
        .store
        .get_conversation(bot.conversation_id.clone())
        .await
        .ok()
        .flatten()?;
    let branch_id = detail.conversation.selected_branch_id.clone();
    compact_branch_inner(state, &bot.conversation_id, &branch_id, Some(bot)).await
}

/// Compact a conversation's selected branch. Agent
/// wakes and ordinary chats use it at their own boundaries.
pub(crate) async fn compact_conversation(
    state: &AppState,
    conversation_id: &str,
) -> Option<SummaryUpdate<ConversationSummaryRecord>> {
    let detail = state
        .store
        .get_conversation(conversation_id.to_owned())
        .await
        .ok()
        .flatten()?;
    let branch_id = detail.conversation.selected_branch_id.clone();
    compact_branch(state, conversation_id, &branch_id).await
}

/// Compact one branch. The lock key is the conversation and branch, so a bot
/// pass and an ordinary pass cannot compact the same branch twice at once.
pub(crate) async fn compact_branch(
    state: &AppState,
    conversation_id: &str,
    branch_id: &str,
) -> Option<SummaryUpdate<ConversationSummaryRecord>> {
    compact_branch_inner(state, conversation_id, branch_id, None).await
}

/// Close a prefix the installed watermark claims but the store
/// never archived.
///
/// The keep-tail policy is the compaction's own: the newest visible turns stay
/// live, so the owner's own turns are never hidden and the branch still shows
/// its recent conversation. The prefix that can be closed is the claimed
/// prefix minus that keep-tail.
///
/// When the claimed prefix is inside the keep-tail there is nothing to close.
/// The boundary is then realigned to the end of the already archived prefix,
/// so the claim is honest and the turns a stolen boundary had hidden return
/// to the context. A branch that was never compacted has no archived prefix,
/// and its summary already covers those turns, so its boundary is left where
/// it is.
///
/// Returns the branch and its summary as they are after the repair.
async fn close_claimed_prefix(
    state: &AppState,
    conversation_id: &str,
    branch_id: &str,
) -> Option<(ConversationDetail, Option<ConversationSummaryRecord>)> {
    let detail = state
        .store
        .get_conversation_branch(conversation_id.to_owned(), branch_id.to_owned())
        .await
        .ok()
        .flatten()?;
    let summary = state
        .store
        .conversation_summary(conversation_id.to_owned(), branch_id.to_owned())
        .await
        .ok()
        .flatten();
    let Some(through) = summary
        .as_ref()
        .and_then(|summary| summary.through_message_id.as_deref())
    else {
        return Some((detail, summary));
    };
    let Some(position) = detail
        .messages
        .iter()
        .position(|message| message.id == through)
    else {
        // A watermark that is not a message of this branch is skipped and
        // logged, so one bad row cannot stall the pass.
        tracing::warn!(
            conversation_id,
            branch_id,
            "conversation summary watermark is not a message of its branch"
        );
        return Some((detail, summary));
    };
    let claimed = &detail.messages[..=position];
    let Some(keep_start) = visible_keep_tail_start(claimed) else {
        // No visible turn in the claimed prefix: nothing to summarize and
        // nothing to close.
        return Some((detail, summary));
    };
    let closed = &claimed[..keep_start];
    let Some(last) = closed.last() else {
        // The whole claimed prefix is the keep-tail: the owner's own turns
        // stay live, so nothing can be closed. The boundary is realigned to
        // the end of the archived prefix instead.
        let Some(archived_tip) = detail
            .messages
            .first()
            .and_then(|message| message.parent_id.clone())
        else {
            tracing::info!(
                conversation_id,
                branch_id,
                "the covered prefix is inside the keep tail and the branch has no archived prefix"
            );
            return Some((detail, summary));
        };
        if state
            .store
            .realign_covered_prefix(
                conversation_id.to_owned(),
                branch_id.to_owned(),
                None,
                archived_tip,
            )
            .await
            .is_err()
        {
            tracing::warn!(
                conversation_id,
                branch_id,
                "the covered prefix could not be realigned"
            );
            return Some((detail, summary));
        }
        tracing::info!(
            conversation_id,
            branch_id,
            "realigned a boundary that claimed more than the archive held"
        );
        return reread_branch(state, conversation_id, branch_id).await;
    };
    if state
        .store
        .realign_covered_prefix(
            conversation_id.to_owned(),
            branch_id.to_owned(),
            Some(last.id.clone()),
            last.id.clone(),
        )
        .await
        .is_err()
    {
        tracing::warn!(
            conversation_id,
            branch_id,
            "the covered prefix could not be closed"
        );
        return Some((detail, summary));
    }
    tracing::info!(
        conversation_id,
        branch_id,
        "closed a covered prefix the watermark had claimed"
    );
    // The archived rows leave the live branch, so it is read again.
    reread_branch(state, conversation_id, branch_id).await
}

/// Read a branch and its summary again, after a repair changed them.
async fn reread_branch(
    state: &AppState,
    conversation_id: &str,
    branch_id: &str,
) -> Option<(ConversationDetail, Option<ConversationSummaryRecord>)> {
    let detail = state
        .store
        .get_conversation_branch(conversation_id.to_owned(), branch_id.to_owned())
        .await
        .ok()
        .flatten()?;
    let summary = state
        .store
        .conversation_summary(conversation_id.to_owned(), branch_id.to_owned())
        .await
        .ok()
        .flatten();
    Some((detail, summary))
}

/// Write one summary candidate. A selected bot records the immutable
/// compaction span and extraction coverage; other branches only archive.
#[allow(clippy::too_many_arguments)]
async fn apply_summary_candidate(
    state: &AppState,
    conversation_id: &str,
    branch_id: &str,
    through_message_id: String,
    summary: String,
    message_count: usize,
    bot_path: bool,
    extraction_job_id: Option<String>,
    extraction_state: &'static str,
) -> Result<SummaryUpdate<ConversationSummaryRecord>, eggui_store::StoreError> {
    if bot_path {
        state
            .store
            .apply_compaction_summary(
                conversation_id.to_owned(),
                branch_id.to_owned(),
                through_message_id,
                summary,
                message_count as i64,
                extraction_job_id,
                extraction_state.to_owned(),
            )
            .await
    } else {
        state
            .store
            .apply_conversation_summary_archiving(
                conversation_id.to_owned(),
                branch_id.to_owned(),
                through_message_id,
                summary,
                0,
                message_count,
            )
            .await
    }
}

/// The selected bot branch is the only compaction path that may call a model.
/// Ordinary conversations, agent branches and background branches stay on the
/// deterministic candidate.
async fn compact_branch_inner(
    state: &AppState,
    conversation_id: &str,
    branch_id: &str,
    bot: Option<&eggui_store::BotRecord>,
) -> Option<SummaryUpdate<ConversationSummaryRecord>> {
    let key = format!("{conversation_id}:{branch_id}");
    let _lock = try_lock(&key)?;
    // A claimed prefix is closed here, before the threshold is
    // measured, so a branch whose prefix was never archived is repaired even
    // when its tail is small.
    let (detail, summary) = close_claimed_prefix(state, conversation_id, branch_id).await?;
    let through = summary
        .as_ref()
        .and_then(|summary| summary.through_message_id.as_deref());
    let start = through
        .and_then(|id| detail.messages.iter().position(|message| message.id == id))
        .map_or(0, |position| position + 1);
    let pending = &detail.messages[start..];
    if !threshold_crossed(pending) {
        return None;
    }
    // Keep a visible, byte-bounded suffix so wake briefs cannot displace owner
    // turns. A branch with no visible message has nothing useful to summarize.
    let keep_start = visible_keep_tail_start(pending)?;
    if keep_start == 0 {
        return None;
    }
    let closed = &pending[..keep_start];
    let last = closed.last()?;
    let deterministic = candidate_summary(
        summary.as_ref().map(|summary| summary.summary.as_str()),
        closed,
        summary.as_ref().map(|summary| summary.version),
    );
    let model_candidate = match bot {
        Some(bot) => {
            model_summary_candidate(
                state,
                bot,
                branch_id,
                &last.id,
                summary.as_ref().map(|summary| summary.summary.as_str()),
                closed,
            )
            .await
        }
        None => None,
    };
    let used_model = model_candidate.is_some();
    let candidate = model_candidate.unwrap_or_else(|| deterministic.clone());
    // A retired bot's root agent is retired by the store trigger and is
    // excluded from new memory writes. Its compaction still archives the
    // summary, but does not install a new memory span for the retired owner.
    let bot_path = match bot {
        Some(bot) => match state.store.get_bot(bot.id.clone()).await {
            Ok(current) => current.is_some_and(|current| current.state != "retired"),
            Err(error) => {
                tracing::warn!(
                    conversation_id,
                    branch_id,
                    error = %error,
                    "compaction could not read the bot; retrying later"
                );
                return None;
            }
        },
        None => false,
    };
    let mut extraction_error = false;
    let extraction_job = if bot_path && let Some(bot) = bot {
        match state.store.bot_model_binding(bot.id.clone()).await {
            Ok(Some(binding)) => match state
                .store
                .ensure_compaction_extraction(eggui_store::NewMemoryJob {
                    conversation_id: conversation_id.to_owned(),
                    branch_id: branch_id.to_owned(),
                    through_message_id: last.id.clone(),
                    run_id: None,
                    model_connection_id: binding.model_connection_id,
                    model_id: binding.model_id,
                })
                .await
            {
                Ok(job) => job,
                Err(error) => {
                    tracing::warn!(
                        conversation_id,
                        branch_id,
                        error = %error,
                        "compaction could not queue extraction; the span will be retried"
                    );
                    extraction_error = true;
                    None
                }
            },
            Ok(None) => None,
            Err(error) => {
                tracing::warn!(
                    conversation_id,
                    branch_id,
                    error = %error,
                    "compaction could not read the bot model binding; the span will be retried"
                );
                extraction_error = true;
                None
            }
        }
    } else {
        None
    };
    let (extraction_job_id, extraction_state) = match extraction_job {
        Some(job) if job.state == "done" => (Some(job.id), "done"),
        Some(job) => (Some(job.id), "queued"),
        None if extraction_error => (None, "failed"),
        None => (None, "unextractable"),
    };
    let first_update = apply_summary_candidate(
        state,
        conversation_id,
        branch_id,
        last.id.clone(),
        candidate,
        closed.len(),
        bot_path,
        extraction_job_id.clone(),
        extraction_state,
    )
    .await;
    // The store repeats the canonical drift guard in its archive transaction.
    // A concurrent memory change may invalidate the preflight; retry once with
    // the deterministic candidate rather than losing compaction progress.
    let update = match first_update {
        Ok(update) if used_model && matches!(&update, SummaryUpdate::Rejected { .. }) => {
            apply_summary_candidate(
                state,
                conversation_id,
                branch_id,
                last.id.clone(),
                deterministic,
                closed.len(),
                bot_path,
                extraction_job_id,
                extraction_state,
            )
            .await
        }
        Err(_) if used_model => {
            apply_summary_candidate(
                state,
                conversation_id,
                branch_id,
                last.id.clone(),
                deterministic,
                closed.len(),
                bot_path,
                extraction_job_id,
                extraction_state,
            )
            .await
        }
        result => result,
    }
    .ok()?;
    if let SummaryUpdate::Rejected { tokens } = &update {
        tracing::info!(
            conversation_id,
            branch_id,
            dropped = tokens.len(),
            "conversation summary was refused by the drift guard"
        );
    }
    Some(update)
}

/// Try the metered summary handoff for a selected bot branch. Every gate is
/// checked before opening a provider stream; a failed gate returns None and
/// leaves the deterministic candidate in charge.
async fn model_summary_candidate(
    state: &AppState,
    bot: &eggui_store::BotRecord,
    branch_id: &str,
    through_message_id: &str,
    previous_summary: Option<&str>,
    closed: &[MessageRecord],
) -> Option<String> {
    let current_bot = state.store.get_bot(bot.id.clone()).await.ok().flatten()?;
    if current_bot.state != "active" {
        return None;
    }
    let binding = state
        .store
        .bot_model_binding(bot.id.clone())
        .await
        .ok()
        .flatten()?;
    state
        .providers
        .connection(&binding.model_connection_id)
        .await
        .as_ref()?;
    let now = crate::now_ms();
    let zone = super::budget::LocalDay::for_state(state).await;
    let day = zone.day_key(now);
    let budget = state
        .store
        .bot_budget(bot.id.clone(), day.clone(), now)
        .await
        .ok()
        .flatten()?;
    if budget.budget_paused || budget.remaining_today <= 0 {
        return None;
    }

    let prompt = crate::bots::summary_model::build_summary_prompt(
        previous_summary,
        &closed_summary_segment(closed),
    );
    let messages = vec![
        ChatMessage {
            role: "system".into(),
            content: serde_json::Value::String(prompt.system_instruction.into()),
            ..Default::default()
        },
        ChatMessage {
            role: "user".into(),
            content: serde_json::Value::String(prompt.user_message),
            ..Default::default()
        },
    ];
    let run_id = format!("summary:{}:{branch_id}:{through_message_id}", bot.id);
    let request = crate::bounded_generation::BoundedRequest {
        model_connection_id: binding.model_connection_id,
        model_id: binding.model_id,
        messages,
        max_chars: crate::bots::summary_model::SUMMARY_OUTPUT_CAP_BYTES,
        timeout: crate::bots::summary_model::SUMMARY_TIMEOUT,
        temperature: Some(crate::bots::summary_model::SUMMARY_TEMPERATURE),
    };
    let (_cancel_sender, mut cancel_receiver) = watch::channel(false);
    let result = crate::bounded_generation::generate_ids(
        state,
        &run_id,
        &bot.conversation_id,
        request,
        &mut cancel_receiver,
    )
    .await;

    // A connection disappearing between the gate and generator means no call
    // reached the provider. Every other result is an attempted call, including
    // a provider failure or an empty/oversized response.
    if !matches!(
        &result,
        Err(failure)
            if failure.error == crate::bounded_generation::BoundedError::ConnectionMissing
    ) {
        let usage = match &result {
            Ok(text) => BotUsageCharge::reported(text.input_tokens, text.output_tokens, None),
            Err(failure) => {
                BotUsageCharge::reported(failure.input_tokens, failure.output_tokens, None)
            }
        };
        match state
            .store
            .charge_bot_call(
                bot.id.clone(),
                run_id.clone(),
                eggui_store::BotWorkSource::Maintenance,
                1,
                day,
                usage,
            )
            .await
        {
            Ok(true) => state.workspace_notify.notify_waiters(),
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(
                    bot_id = %bot.id,
                    run_id,
                    error = %error.0,
                    "bot summary usage was not recorded"
                );
                return None;
            }
        }
    }

    let text = result.ok()?.text;
    let candidate = text.trim();
    if candidate.is_empty()
        || candidate.len() > crate::bots::summary_model::SUMMARY_OUTPUT_CAP_BYTES
    {
        return None;
    }
    let drift_allowed = state
        .store
        .conversation_summary_drift_allowed(
            bot.conversation_id.clone(),
            previous_summary.map(str::to_owned),
            candidate.to_owned(),
        )
        .await
        .ok()?;
    crate::bots::summary_model::validate_summary_output(
        previous_summary,
        &text,
        |previous, accepted| previous == previous_summary && accepted == candidate && drift_allowed,
    )
    .ok()
}

/// Render only visible transcript messages into the model's bounded segment.
/// The prompt helper applies the canonical byte cap again after adding labels.
fn closed_summary_segment(messages: &[MessageRecord]) -> String {
    let mut segment = String::new();
    for message in messages {
        if !matches!(message.role.as_str(), "user" | "assistant") {
            continue;
        }
        let text = message_text(&message.content_json);
        if is_wake_brief(&text) {
            continue;
        }
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let separator = if segment.is_empty() { "" } else { "\n\n" };
        let prefix = format!("{}{role}: ", separator, role = short_role(&message.role));
        let remaining = crate::bots::summary_model::SUMMARY_INPUT_BUDGET_BYTES
            .saturating_sub(segment.len() + prefix.len());
        if remaining == 0 {
            break;
        }
        let bounded = truncate_bytes(text, remaining);
        segment.push_str(&prefix);
        segment.push_str(&bounded);
        if bounded.len() < text.len() {
            break;
        }
    }
    segment
}

/// Return the oldest visible message retained in the live suffix. Rows after
/// it (including wake briefs) remain live without consuming either budget;
/// older briefs are closed with the prefix instead of blocking progress.
fn visible_keep_tail_start(pending: &[MessageRecord]) -> Option<usize> {
    let mut visible_count = 0;
    let mut visible_bytes = 0usize;
    let mut oldest_visible = None;

    for (index, message) in pending.iter().enumerate().rev() {
        if visible_count >= COMPACTION_KEEP_VISIBLE_MESSAGES
            || (visible_count > 0 && visible_bytes >= COMPACTION_KEEP_TAIL_BYTES)
        {
            break;
        }

        if matches!(message.role.as_str(), "user" | "assistant") {
            let text = message_text(&message.content_json);
            if !is_wake_brief(&text) {
                let next_bytes = visible_bytes.saturating_add(text.len());
                if visible_count > 0 && next_bytes > COMPACTION_KEEP_TAIL_BYTES {
                    break;
                }
                visible_count += 1;
                visible_bytes = next_bytes;
                oldest_visible = Some(index);
            }
        }
    }

    (visible_count > 0).then_some(oldest_visible).flatten()
}

/// Force-close every live row before a run's pending message. This uses the
/// same per-branch lock and atomic summary/archive writer as maintenance.
/// Ok(None) means there was no earlier live prefix to close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompactBeforeError {
    Busy,
    Store,
}

pub(crate) async fn compact_before(
    state: &AppState,
    conversation_id: &str,
    branch_id: &str,
    before_message_id: &str,
) -> Result<Option<SummaryUpdate<ConversationSummaryRecord>>, CompactBeforeError> {
    let key = format!("{conversation_id}:{branch_id}");
    let _lock = try_lock(&key).ok_or(CompactBeforeError::Busy)?;
    let detail = state
        .store
        .get_conversation_branch(conversation_id.to_owned(), branch_id.to_owned())
        .await
        .map_err(|_| CompactBeforeError::Store)?
        .ok_or(CompactBeforeError::Store)?;
    let Some(before_index) = detail
        .messages
        .iter()
        .position(|message| message.id == before_message_id)
    else {
        return Ok(None);
    };
    let closed = &detail.messages[..before_index];
    let Some(last) = closed.last() else {
        return Ok(None);
    };
    let summary = state
        .store
        .conversation_summary(conversation_id.to_owned(), branch_id.to_owned())
        .await
        .map_err(|_| CompactBeforeError::Store)?;
    let candidate = candidate_summary(
        summary.as_ref().map(|summary| summary.summary.as_str()),
        closed,
        summary.as_ref().map(|summary| summary.version),
    );
    let update = state
        .store
        .apply_conversation_summary_archiving(
            conversation_id.to_owned(),
            branch_id.to_owned(),
            last.id.clone(),
            candidate,
            0,
            closed.len(),
        )
        .await
        .map_err(|_| CompactBeforeError::Store)?;
    if let SummaryUpdate::Rejected { tokens } = &update {
        tracing::info!(
            conversation_id,
            branch_id,
            dropped = tokens.len(),
            "forced conversation summary was refused by the drift guard"
        );
    }
    Ok(Some(update))
}

fn threshold_crossed(pending: &[MessageRecord]) -> bool {
    if pending.len() > COMPACTION_MESSAGE_THRESHOLD {
        return true;
    }
    let bytes: usize = pending
        .iter()
        .map(|message| message_text(&message.content_json).len())
        .sum();
    bytes > COMPACTION_BYTE_THRESHOLD
}

/// Deterministic, commitment-oriented replacement text. It never invents a
/// fact: it carries the previous summary, then extracts the lines that name a
/// decision, an open commitment or an unresolved question, then appends a
/// bounded line digest. It remains the reproducible, unmetered fallback when a
/// bot summary call is unavailable, refused, or cannot be safely installed.
pub(crate) fn candidate_summary(
    previous: Option<&str>,
    messages: &[MessageRecord],
    version: Option<i64>,
) -> String {
    let previous = previous.map(str::trim).unwrap_or_default();
    let carry = truncate_bytes(previous, PREVIOUS_CARRY_BYTES);
    let mut text = carry;
    let header = if version.is_some() {
        DIGEST_HEADER
    } else {
        "Compacted conversation turns:"
    };

    let (commitments, decisions, questions) = commitment_lines(messages);
    // Commitments get at most half the budget and always leave room for at
    // least a short digest. A line that does not fit is dropped, never the
    // whole section, so a refusal cannot come from an oversized candidate.
    let digest_reserve = SUMMARY_MAX_BYTES / 2;
    for (heading, lines) in [
        (COMMITMENTS_HEADER, commitments),
        (DECISIONS_HEADER, decisions),
        (QUESTIONS_HEADER, questions),
    ] {
        if lines.is_empty() {
            continue;
        }
        let mut section = format!("\n{heading}\n");
        let mut added = false;
        for line in lines {
            if text.len() + section.len() + line.len() + 1 + digest_reserve > SUMMARY_MAX_BYTES {
                break;
            }
            section.push_str(&line);
            section.push('\n');
            added = true;
        }
        if added {
            text.push_str(&section);
        }
    }

    let header_line = format!("\n{header}\n");
    let mut lines: Vec<String> = Vec::new();
    let mut used = text.len() + header_line.len();
    for message in messages.iter().rev() {
        let content = message_text(&message.content_json);
        let content = content.trim();
        if content.is_empty() || is_wake_brief(content) {
            continue;
        }
        let line = format!(
            "- {}: {}",
            short_role(&message.role),
            truncate_chars(content, DIGEST_LINE_CHARS)
        );
        let next = used + line.len() + 1;
        if next > SUMMARY_MAX_BYTES {
            break;
        }
        used = next;
        lines.push(line);
    }
    if !lines.is_empty() {
        lines.reverse();
        text.push_str(&header_line);
        text.push_str(&lines.join("\n"));
    }
    let text = text.trim().to_owned();
    if text.is_empty() {
        return format!(
            "Compaction covered {} stored messages. No textual content was available.",
            messages.len()
        );
    }
    text
}

/// Extract the commitment surface deterministically. A line is a decision when
/// it says one was made, an open commitment when it names pending work, a due
/// date or a person, and an unresolved question when it ends in a question
/// mark. Exact duplicates are kept once; the newest line wins.
fn commitment_lines(messages: &[MessageRecord]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut commitments: Vec<String> = Vec::new();
    let mut decisions: Vec<String> = Vec::new();
    let mut questions: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for message in messages.iter().rev() {
        let content = message_text(&message.content_json);
        if is_wake_brief(&content) {
            continue;
        }
        for raw in content.lines().flat_map(split_sentences) {
            let line = raw.trim().trim_start_matches(['-', '*', '•']).trim();
            if line.len() < 8 {
                continue;
            }
            let line = truncate_chars(line, COMMITMENT_LINE_CHARS);
            let lower = line.to_ascii_lowercase();
            let question = line.ends_with('?');
            let decision = contains_any(
                &lower,
                &[
                    "decided",
                    "decision",
                    "approved",
                    "agreed",
                    "we will use",
                    "settled on",
                ],
            );
            let commitment = contains_any(
                &lower,
                &[
                    "todo",
                    "fixme",
                    "need to",
                    "needs to",
                    "must ",
                    "will ",
                    "commit",
                    "deadline",
                    "due ",
                    "follow up",
                    "next step",
                    "by ",
                ],
            ) || has_date(&line);
            if !(question || decision || commitment) {
                continue;
            }
            let entry = format!("- {}: {line}", short_role(&message.role));
            if !seen.insert(entry.clone()) {
                continue;
            }
            if question {
                questions.push(entry);
            } else if decision {
                decisions.push(entry);
            } else {
                commitments.push(entry);
            }
            if commitments.len() + decisions.len() + questions.len() >= MAX_COMMITMENT_LINES {
                break;
            }
        }
    }
    // Scanning backwards produced newest first; a handoff reads oldest first
    // so a later line visibly supersedes an earlier one.
    commitments.reverse();
    decisions.reverse();
    questions.reverse();
    (commitments, decisions, questions)
}

fn split_sentences(line: &str) -> Vec<&str> {
    line.split_inclusive(['.', '!', '?'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

fn has_date(line: &str) -> bool {
    // Byte scanning only: a date is ASCII, and slicing the string at an
    // arbitrary byte would land inside a multi-byte character.
    let bytes = line.as_bytes();
    if bytes.len() < 10 {
        return false;
    }
    (0..=bytes.len() - 10).any(|index| {
        let window = &bytes[index..index + 10];
        window[0..4].iter().all(u8::is_ascii_digit)
            && window[4] == b'-'
            && window[7] == b'-'
            && window[5].is_ascii_digit()
            && window[6].is_ascii_digit()
            && window[8].is_ascii_digit()
            && window[9].is_ascii_digit()
    })
}

fn short_role(role: &str) -> &str {
    match role {
        "assistant" => "bot",
        "user" => "owner",
        other => other,
    }
}

fn truncate_chars(value: &str, limit: usize) -> String {
    let trimmed = value.trim();
    if trimmed.chars().count() <= limit {
        return trimmed.to_owned();
    }
    let mut text: String = trimmed.chars().take(limit.saturating_sub(1)).collect();
    text.push('…');
    text
}

fn truncate_bytes(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        return value.to_owned();
    }
    let mut end = limit;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Timelike};
    use eggui_core::{GENERATION_EVENT_VERSION, GenerationEvent, GenerationEventKind};
    use eggui_integrations::{
        ModelBackend, ProviderManager,
        catalog::{ConnectionInput, ProviderConnection},
        openai::{ChatRequest, ModelDescriptor, ProviderError},
    };
    use eggui_store::{NewMemory, Store};
    use std::{
        future::Future,
        pin::Pin,
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
    };

    struct CaptureBackend {
        output: String,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        fail: bool,
        calls: AtomicUsize,
        requests: Mutex<Vec<Vec<ChatMessage>>>,
    }

    impl CaptureBackend {
        fn new(
            output: &str,
            input_tokens: Option<u64>,
            output_tokens: Option<u64>,
            fail: bool,
        ) -> Self {
            Self {
                output: output.into(),
                input_tokens,
                output_tokens,
                fail,
                calls: AtomicUsize::new(0),
                requests: Mutex::new(Vec::new()),
            }
        }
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
        ) -> Result<tokio::sync::mpsc::Receiver<eggui_core::GenerationEvent>, ProviderError>
        {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.requests.lock().unwrap().push(request.messages);
            let (sender, receiver) = tokio::sync::mpsc::channel(8);
            {
                let mut sequence = 0;
                let mut send = |event| {
                    sequence += 1;
                    sender
                        .try_send(GenerationEvent {
                            version: GENERATION_EVENT_VERSION,
                            run_id: run_id.clone(),
                            sequence,
                            event,
                        })
                        .unwrap();
                };
                if self.input_tokens.is_some() || self.output_tokens.is_some() {
                    send(GenerationEventKind::Usage {
                        input_tokens: self.input_tokens,
                        output_tokens: self.output_tokens,
                    });
                }
                if !self.output.is_empty() {
                    send(GenerationEventKind::TextDelta {
                        text: self.output.clone(),
                    });
                }
                if self.fail {
                    send(GenerationEventKind::Failed {
                        code: "fixture_failure".into(),
                        message: "fixture provider failure".into(),
                    });
                } else {
                    send(GenerationEventKind::Completed {
                        finish_reason: None,
                        final_text: None,
                        research_paper: None,
                        gaps: Vec::new(),
                    });
                }
            }
            drop(sender);
            Ok(receiver)
        }
    }

    async fn test_state() -> (tempfile::TempDir, AppState) {
        let directory = tempfile::tempdir().unwrap();
        let providers =
            eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
                .await
                .unwrap();
        let store = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store);
        (directory, state)
    }

    fn test_connection(store: &Store) -> rusqlite::Connection {
        use rusqlite::functions::FunctionFlags;
        let connection = rusqlite::Connection::open(store.path()).unwrap();
        connection
            .create_scalar_function(
                "strip_widget_fences",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| context.get::<Option<String>>(0),
            )
            .unwrap();
        connection
    }

    fn append_messages(
        store: &Store,
        conversation_id: &str,
        branch_id: &str,
        count: usize,
        text: &str,
    ) {
        let connection = test_connection(store);
        let mut tip: Option<String> = connection
            .query_row(
                "SELECT tip_message_id FROM branches WHERE id=?1",
                [branch_id],
                |row| row.get(0),
            )
            .unwrap();
        // A distinct prefix per call keeps repeated batches on one branch from
        // colliding on the message primary key.
        let batch = uuid::Uuid::new_v4().simple().to_string();
        for index in 0..count {
            let id = format!("{branch_id}-compaction-{batch}-{index}");
            let role = if index % 2 == 0 { "user" } else { "assistant" };
            let content = serde_json::json!([{ "type": "text", "text": text }]).to_string();
            connection
                .execute(
                    "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    rusqlite::params![id, conversation_id, branch_id, tip, role, content, index as i64 + 1],
                )
                .unwrap();
            connection
                .execute(
                    "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
                    rusqlite::params![branch_id, id],
                )
                .unwrap();
            tip = Some(id);
        }
    }

    fn append_test_rows(
        store: &Store,
        conversation_id: &str,
        branch_id: &str,
        rows: &[(String, String)],
    ) -> Vec<String> {
        let connection = test_connection(store);
        let mut tip: Option<String> = connection
            .query_row(
                "SELECT tip_message_id FROM branches WHERE id=?1",
                [branch_id],
                |row| row.get(0),
            )
            .unwrap();
        let batch = uuid::Uuid::new_v4().simple().to_string();
        let mut ids = Vec::with_capacity(rows.len());
        for (index, (role, text)) in rows.iter().enumerate() {
            let id = format!("{branch_id}-test-{batch}-{index}");
            let content = serde_json::json!([{ "type": "text", "text": text }]).to_string();
            connection
                .execute(
                    "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    rusqlite::params![id, conversation_id, branch_id, tip, role, content, index as i64 + 1],
                )
                .unwrap();
            connection
                .execute(
                    "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
                    rusqlite::params![branch_id, id],
                )
                .unwrap();
            tip = Some(id.clone());
            ids.push(id);
        }
        ids
    }

    async fn fixture(name: &str) -> (tempfile::TempDir, AppState, eggui_store::BotRecord, String) {
        let (directory, state) = test_state().await;
        let bot = state.store.create_bot(Some(name.into())).await.unwrap();
        let detail = state
            .store
            .get_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        let branch_id = detail.conversation.selected_branch_id;
        (directory, state, bot, branch_id)
    }

    async fn model_fixture(
        output: &str,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        fail: bool,
        bind: bool,
    ) -> (
        tempfile::TempDir,
        AppState,
        eggui_store::BotRecord,
        String,
        String,
        Arc<CaptureBackend>,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let catalog = ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .unwrap();
        let connection = catalog
            .create(ConnectionInput {
                name: "Capture".into(),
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
        let backend = Arc::new(CaptureBackend::new(
            output,
            input_tokens,
            output_tokens,
            fail,
        ));
        let providers = ProviderManager {
            catalog: catalog.catalog,
            backend: backend.clone(),
        };
        let store = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store);
        let bot = state
            .store
            .create_bot(Some("Summary fixture".into()))
            .await
            .unwrap();
        state
            .store
            .set_bot_budget(bot.id.clone(), Some(100_000), None)
            .await
            .unwrap();
        if bind {
            assert!(
                state
                    .store
                    .set_bot_model_binding(
                        bot.id.clone(),
                        connection.id.clone(),
                        "capture-model".into(),
                    )
                    .await
                    .unwrap()
            );
        }
        let detail = state
            .store
            .get_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        (
            directory,
            state,
            bot,
            detail.conversation.selected_branch_id,
            connection.id,
            backend,
        )
    }

    fn usage_row(
        store: &Store,
        bot_id: &str,
    ) -> (String, String, i64, String, i64, i64, i64, String) {
        rusqlite::Connection::open(store.path())
            .unwrap()
            .query_row(
                "SELECT run_id,work_source,call_index,day,input_tokens,output_tokens,cached_tokens,usage_source FROM bot_usage_calls WHERE bot_id=?1",
                [bot_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .unwrap()
    }

    fn usage_row_count(store: &Store, bot_id: &str) -> i64 {
        rusqlite::Connection::open(store.path())
            .unwrap()
            .query_row(
                "SELECT count(*) FROM bot_usage_calls WHERE bot_id=?1",
                [bot_id],
                |row| row.get(0),
            )
            .unwrap()
    }

    #[tokio::test]
    async fn the_threshold_triggers_once_and_the_watermark_keeps_a_live_tail() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A stored turn.",
        );
        let pending_before = state
            .store
            .get_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap()
            .messages
            .len();
        let first = compact_bot(&state, &bot).await.expect("compaction runs");
        let SummaryUpdate::Written(record) = first else {
            panic!("the first pass writes a summary: {first:?}");
        };
        assert_eq!(record.version, 1);
        assert!(record.through_message_id.is_some());
        let detail = state
            .store
            .get_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.messages.len(), COMPACTION_KEEP_VISIBLE_MESSAGES);
        let (_, archived) = state
            .store
            .conversation_message_counts(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap();
        assert_eq!(
            archived as usize,
            pending_before - COMPACTION_KEEP_VISIBLE_MESSAGES
        );
        let second = compact_bot(&state, &bot).await;
        assert!(second.is_none(), "the watermark leaves nothing to compact");
    }

    /// A watermark that claims messages the store never archived is
    /// closed on the next pass, even when the tail is below both thresholds.
    /// The keep-tail stays live, the summary text is not rewritten, and a
    /// second pass archives nothing.
    #[tokio::test]
    async fn a_claimed_prefix_is_closed_below_the_threshold() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        let rows: Vec<(String, String)> = (0..12)
            .map(|index| ("user".to_owned(), format!("Turn {index}.")))
            .collect();
        let ids = append_test_rows(&state.store, &bot.conversation_id, &branch_id, &rows);
        let tip = ids.last().cloned().unwrap();
        // The legacy shape: a summary that claims the branch tip while the
        // store never archived it. A non-archiving writer used to produce it.
        let connection = test_connection(&state.store);
        connection
            .execute(
                "INSERT INTO conversation_summaries(conversation_id,branch_id,through_message_id,summary,version,updated_at_ms) VALUES(?1,?2,?3,'The owner asked twelve questions.',1,1)",
                rusqlite::params![bot.conversation_id, branch_id, tip],
            )
            .unwrap();
        let live_before = state
            .store
            .get_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap()
            .messages
            .len();
        let expected_closed = live_before - COMPACTION_KEEP_VISIBLE_MESSAGES;
        assert!(
            expected_closed > 0,
            "the branch holds more than the keep tail"
        );
        // The tail is below both thresholds, so no compaction would run.
        assert!(
            compact_bot(&state, &bot).await.is_none(),
            "the tail is below the message and byte thresholds"
        );
        let detail = state
            .store
            .get_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            detail.messages.len(),
            COMPACTION_KEEP_VISIBLE_MESSAGES,
            "the keep tail stays live"
        );
        let summary = state
            .store
            .conversation_summary(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            summary.summary, "The owner asked twelve questions.",
            "the repair does not rewrite the summary"
        );
        assert_eq!(
            summary.through_message_id.as_deref(),
            Some(ids[3].as_str()),
            "the boundary is the end of the archived prefix"
        );
        let (_, archived) = state
            .store
            .conversation_message_counts(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap();
        assert_eq!(
            archived as usize, expected_closed,
            "the claimed prefix is archived"
        );
        // The repair is idempotent: a second pass archives nothing.
        assert!(compact_bot(&state, &bot).await.is_none());
        let (_, archived_again) = state
            .store
            .conversation_message_counts(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap();
        assert_eq!(archived_again as usize, expected_closed);
    }

    /// When the claimed prefix is inside the keep-tail there is
    /// nothing to close, so the boundary is realigned to the end of the
    /// archived prefix. The turns a stolen boundary had hidden return to the
    /// context and the claim is honest again.
    #[tokio::test]
    async fn a_stolen_boundary_is_realigned_to_the_archived_prefix() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A stored turn.",
        );
        let update = compact_bot(&state, &bot)
            .await
            .expect("the compaction runs");
        let SummaryUpdate::Written(compacted) = update else {
            panic!("the compaction writes a summary: {update:?}");
        };
        let boundary = compacted.through_message_id.clone().unwrap();
        let (_, archived_before) = state
            .store
            .conversation_message_counts(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap();
        // The legacy shape: a non-archiving writer moved the boundary to the
        // branch tip without archiving anything.
        let connection = test_connection(&state.store);
        connection
            .execute(
                "UPDATE conversation_summaries SET through_message_id=(SELECT tip_message_id FROM branches WHERE id=?1) WHERE conversation_id=?2 AND branch_id=?1",
                rusqlite::params![branch_id, bot.conversation_id],
            )
            .unwrap();
        assert!(compact_bot(&state, &bot).await.is_none());
        let after = state
            .store
            .conversation_summary(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            after.through_message_id.as_deref(),
            Some(boundary.as_str()),
            "the boundary is the end of the archived prefix"
        );
        assert_eq!(
            after.summary, compacted.summary,
            "the repair does not rewrite the summary"
        );
        let (_, archived_after) = state
            .store
            .conversation_message_counts(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap();
        assert_eq!(
            archived_after, archived_before,
            "the realign archives nothing new"
        );
    }

    /// After any sequence of writers the boundary the row
    /// advertises is the boundary the store holds. A seed never claims one, a
    /// compaction archives what it claims, and an extraction on a claimed
    /// branch changes nothing.
    #[tokio::test]
    async fn the_watermark_and_the_archived_prefix_always_agree() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A stored turn.",
        );
        let seeded = "The owner asked about the rollout and wants it on Friday.";
        let seed = state
            .store
            .apply_conversation_summary(
                bot.conversation_id.clone(),
                branch_id.clone(),
                seeded.into(),
                1,
                6,
            )
            .await
            .unwrap();
        assert!(matches!(seed, SummaryUpdate::Written(_)));
        let summary = state
            .store
            .conversation_summary(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            summary.through_message_id, None,
            "a seed never claims a boundary"
        );
        let update = compact_bot(&state, &bot)
            .await
            .expect("the threshold triggers");
        let SummaryUpdate::Written(compacted) = update else {
            panic!("the compaction writes a summary: {update:?}");
        };
        assert!(compacted.through_message_id.is_some());
        assert!(
            compacted.summary.contains(seeded),
            "the seeded prose is carried into the first digest"
        );
        // The extraction runs again on the claimed branch and changes nothing.
        let refused = state
            .store
            .apply_conversation_summary(
                bot.conversation_id.clone(),
                branch_id.clone(),
                "The owner's own note.".into(),
                1,
                6,
            )
            .await
            .unwrap();
        assert_eq!(refused, SummaryUpdate::Claimed);
        let after = state
            .store
            .conversation_summary(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            after.summary, compacted.summary,
            "the compaction's digest survives the extraction"
        );
        assert_eq!(after.through_message_id, compacted.through_message_id);
        // The invariant: everything up to the boundary is archived.
        let watermark = compacted.through_message_id.clone().unwrap();
        let archived = state
            .store
            .archived_branch_messages(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap();
        assert!(
            archived.iter().any(|message| message.id == watermark),
            "the boundary is the end of the archived prefix"
        );
        let live = state
            .store
            .get_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(
            !live.messages.iter().any(|message| message.id == watermark),
            "the boundary is not a live message"
        );
    }

    /// The seeded prose is carried into the compaction's first
    /// digest, so seeding a branch the compaction has never claimed is not a
    /// dead end.
    #[tokio::test]
    async fn the_first_digest_carries_the_seeded_prose() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A stored turn.",
        );
        let seeded = "The owner asked about the rollout and wants it on Friday.".to_owned();
        state
            .store
            .apply_conversation_summary(
                bot.conversation_id.clone(),
                branch_id.clone(),
                seeded.clone(),
                1,
                6,
            )
            .await
            .unwrap();
        let update = compact_bot(&state, &bot)
            .await
            .expect("the threshold triggers");
        let SummaryUpdate::Written(compacted) = update else {
            panic!("the compaction writes a summary: {update:?}");
        };
        assert!(
            compacted.summary.contains(&seeded),
            "the first digest carries the seeded prose"
        );
        assert_ne!(
            compacted.summary, seeded,
            "the digest is the compaction's own text"
        );
    }

    #[tokio::test]
    async fn below_the_threshold_nothing_is_written() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD - 1,
            "A stored turn.",
        );
        assert!(compact_bot(&state, &bot).await.is_none());
        assert!(
            state
                .store
                .conversation_summary(bot.conversation_id.clone(), branch_id)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn the_byte_threshold_triggers_below_the_message_count() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            40,
            &"x".repeat(3_000),
        );
        let result = compact_bot(&state, &bot).await.expect("bytes trigger");
        assert!(matches!(result, SummaryUpdate::Written(_)));
    }

    #[tokio::test]
    async fn the_summary_carries_commitments_decisions_and_questions() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        let connection = test_connection(&state.store);
        let mut tip: Option<String> = connection
            .query_row(
                "SELECT tip_message_id FROM branches WHERE id=?1",
                [&branch_id],
                |row| row.get(0),
            )
            .unwrap();
        let lines = [
            "Decision: we approved the Zephyr migration on 2026-12-01.",
            "Ada must send the signed contract to Legal by 2026-12-05.",
            "Open question: who owns the Quasar rollback?",
            "A stored turn with no commitment.",
        ];
        for index in 0..=COMPACTION_MESSAGE_THRESHOLD {
            let id = format!("{branch_id}-commit-{index}");
            let role = if index % 2 == 0 { "user" } else { "assistant" };
            let text = lines[index % lines.len()];
            let content = serde_json::json!([{ "type": "text", "text": text }]).to_string();
            connection
                .execute(
                    "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    rusqlite::params![id, bot.conversation_id, branch_id, tip, role, content, index as i64 + 1],
                )
                .unwrap();
            connection
                .execute(
                    "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
                    rusqlite::params![branch_id, id],
                )
                .unwrap();
            tip = Some(id);
        }
        let update = compact_bot(&state, &bot).await.expect("compaction runs");
        let SummaryUpdate::Written(record) = update else {
            panic!("the pass writes a summary: {update:?}");
        };
        assert!(record.summary.contains(COMMITMENTS_HEADER));
        assert!(record.summary.contains("Legal"));
        assert!(record.summary.contains(DECISIONS_HEADER));
        assert!(record.summary.contains(QUESTIONS_HEADER));
        assert!(record.summary.contains("Zephyr"));
    }

    #[tokio::test]
    async fn archived_messages_stay_exportable_and_searchable_but_not_live() {
        // An ordinary conversation: global message search deliberately excludes
        // bot conversations, so this proves the archive remains indexed.
        let (_directory, state) = test_state().await;
        let conversation = state.store.create_conversation().await.unwrap();
        let detail = state
            .store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        let branch_id = detail.conversation.selected_branch_id;
        append_messages(
            &state.store,
            &conversation.id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "The searchable archive phrase.",
        );
        assert!(matches!(
            compact_branch(&state, &conversation.id, &branch_id).await,
            Some(SummaryUpdate::Written(_))
        ));
        let archived = state
            .store
            .archived_branch_messages(conversation.id.clone(), branch_id.clone())
            .await
            .unwrap();
        assert!(!archived.is_empty());
        assert!(archived.iter().all(|message| message.archived_at_ms > 0));
        let all = state
            .store
            .get_conversation_branch_all(conversation.id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            all.messages.len(),
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "the all read returns every row"
        );
        let hits = state
            .store
            .search_messages("searchable".into(), 0, 10, false)
            .await
            .unwrap();
        assert!(
            !hits.is_empty(),
            "message FTS keeps archived messages searchable"
        );
    }

    #[tokio::test]
    async fn a_drift_rejected_update_keeps_the_previous_summary_and_every_message() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        for (title, content) in [
            ("Zephyr", "The Zephyr release is the current plan."),
            ("Quasar", "The Quasar migration was approved."),
        ] {
            state
                .store
                .create_memory(NewMemory {
                    scope: "project".into(),
                    folder_id: Some(bot.folder_id.clone()),
                    kind: "fact".into(),
                    title: title.into(),
                    content: content.into(),
                    retrieval_keys: None,
                    confidence: None,
                    importance: Some(5),
                    sensitivity: None,
                    pinned: Some(true),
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
        }
        let previous = format!("{} Zephyr Quasar", "filler ".repeat(340));
        state
            .store
            .apply_conversation_summary(
                bot.conversation_id.clone(),
                branch_id.clone(),
                previous.clone(),
                0,
                0,
            )
            .await
            .unwrap();
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A stored turn.",
        );
        let result = compact_bot(&state, &bot).await.expect("compaction runs");
        assert!(
            matches!(result, SummaryUpdate::Rejected { .. }),
            "the guard refuses the truncation: {result:?}"
        );
        let installed = state
            .store
            .conversation_summary(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(installed.summary, previous, "the previous summary stays");
        let (live, archived) = state
            .store
            .conversation_message_counts(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap();
        assert_eq!(archived, 0, "a refusal closes no prefix");
        assert_eq!(
            live as usize,
            COMPACTION_MESSAGE_THRESHOLD + 2,
            "no message is archived by a refusal"
        );
    }

    #[tokio::test]
    async fn a_restart_keeps_the_installed_summary_and_the_archive() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A stored turn.",
        );
        assert!(matches!(
            compact_bot(&state, &bot).await,
            Some(SummaryUpdate::Written(_))
        ));
        let path = state.store.path().to_owned();
        drop(state);
        let reopened = Store::open(path).await.unwrap();
        let installed = reopened
            .conversation_summary(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(installed.version, 1);
        assert!(installed.summary.contains("A stored turn."));
        let (live, archived) = reopened
            .conversation_message_counts(bot.conversation_id, branch_id)
            .await
            .unwrap();
        assert_eq!(live as usize, COMPACTION_KEEP_VISIBLE_MESSAGES);
        assert!(archived > 0);
    }

    #[tokio::test]
    async fn the_five_minute_pass_compacts_and_dreams_after_the_summary_commits() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        state
            .store
            .set_task_timezone(Some("UTC".into()))
            .await
            .unwrap();
        // The dream scheduler only enqueues for a bot whose connection exists.
        let connection = state
            .providers
            .create(eggui_integrations::catalog::ConnectionInput {
                name: "fixture".into(),
                base_url: "http://127.0.0.1:9/v1".into(),
                models_url: None,
                api_key_env: None,
                api_key: None,
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .await
            .unwrap();
        state
            .store
            .set_bot_model_binding(bot.id.clone(), connection.id, "model".into())
            .await
            .unwrap();
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A stored turn.",
        );
        let now = crate::now_ms();
        let hour = chrono::Utc
            .timestamp_millis_opt(now)
            .single()
            .unwrap()
            .hour();
        let next_hour = (hour + 1) % 24;
        let connection = rusqlite::Connection::open(state.store.path()).unwrap();
        connection
            .execute(
                "UPDATE bots SET dream_hour=?2,last_dream_at_ms=?3 WHERE id=?1",
                rusqlite::params![bot.id, i64::from(next_hour), now - 2 * 86_400_000],
            )
            .unwrap();
        drop(connection);

        crate::bots::maintain(&state).await;

        let installed = state
            .store
            .conversation_summary(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(installed.version, 1, "the pass installed a summary");
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(wakes.len(), 1, "the same pass enqueued one dream");
        assert_eq!(wakes[0].trigger, "dream");
        assert_eq!(wakes[0].state, "queued");
    }

    #[tokio::test]
    async fn two_concurrent_compactions_write_once() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A stored turn.",
        );
        let (first, second) = tokio::join!(compact_bot(&state, &bot), compact_bot(&state, &bot));
        let writes = [first, second]
            .iter()
            .filter(|result| matches!(result, Some(SummaryUpdate::Written(_))))
            .count();
        assert_eq!(writes, 1, "the per-branch lock and the watermark agree");
        let installed = state
            .store
            .conversation_summary(bot.conversation_id, branch_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(installed.version, 1);
    }

    #[tokio::test]
    async fn wake_briefs_do_not_consume_the_visible_keep_tail() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        let mut rows = Vec::new();
        for index in 0..9 {
            rows.push((
                if index % 2 == 0 { "user" } else { "assistant" }.to_owned(),
                format!("Visible owner turn {index}"),
            ));
            for brief in 0..24 {
                rows.push((
                    if brief % 2 == 0 { "assistant" } else { "user" }.to_owned(),
                    format!(
                        "[bot-wake-brief]
Hidden brief {index}-{brief}"
                    ),
                ));
            }
        }
        append_test_rows(&state.store, &bot.conversation_id, &branch_id, &rows);

        let update = compact_branch(&state, &bot.conversation_id, &branch_id)
            .await
            .expect("the row threshold triggers compaction");
        assert!(matches!(update, SummaryUpdate::Written(_)));
        let detail = state
            .store
            .get_conversation_branch(bot.conversation_id, branch_id)
            .await
            .unwrap()
            .unwrap();
        let visible: Vec<_> = detail
            .messages
            .iter()
            .filter(|message| {
                matches!(message.role.as_str(), "user" | "assistant")
                    && !is_wake_brief(&message_text(&message.content_json))
            })
            .collect();
        assert_eq!(visible.len(), COMPACTION_KEEP_VISIBLE_MESSAGES);
        assert_eq!(detail.messages.len(), 8 * 25);
        assert!(visible.iter().all(|message| {
            let text = message_text(&message.content_json);
            !text.contains("turn 0")
        }));
        assert!(
            detail
                .messages
                .iter()
                .any(|message| is_wake_brief(&message_text(&message.content_json)))
        );
    }

    #[tokio::test]
    async fn visible_keep_tail_obeys_the_64_kibibyte_budget() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        let rows: Vec<_> = (0..30)
            .map(|index| {
                (
                    if index % 2 == 0 { "user" } else { "assistant" }.to_owned(),
                    format!("{index}:{}", "x".repeat(10_000)),
                )
            })
            .collect();
        append_test_rows(&state.store, &bot.conversation_id, &branch_id, &rows);
        let update = compact_branch(&state, &bot.conversation_id, &branch_id)
            .await
            .expect("the byte threshold triggers compaction");
        assert!(matches!(update, SummaryUpdate::Written(_)));
        let live = state
            .store
            .get_conversation_branch(bot.conversation_id, branch_id)
            .await
            .unwrap()
            .unwrap()
            .messages;
        let visible_bytes: usize = live
            .iter()
            .map(|message| message_text(&message.content_json).len())
            .sum();
        assert_eq!(live.len(), 6, "six 10 KiB turns fit below 64 KiB");
        assert!(visible_bytes <= COMPACTION_KEEP_TAIL_BYTES);
    }

    #[tokio::test]
    async fn newest_visible_message_stays_live_when_it_exceeds_the_byte_budget() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        let mut rows: Vec<_> = (0..COMPACTION_MESSAGE_THRESHOLD)
            .map(|index| {
                (
                    if index % 2 == 0 { "user" } else { "assistant" }.to_owned(),
                    format!("Earlier turn {index}"),
                )
            })
            .collect();
        rows.push(("user".into(), "x".repeat(COMPACTION_KEEP_TAIL_BYTES + 1)));
        let ids = append_test_rows(&state.store, &bot.conversation_id, &branch_id, &rows);
        let update = compact_branch(&state, &bot.conversation_id, &branch_id)
            .await
            .expect("the count threshold triggers compaction");
        assert!(matches!(update, SummaryUpdate::Written(_)));
        let live = state
            .store
            .get_conversation_branch(bot.conversation_id, branch_id)
            .await
            .unwrap()
            .unwrap()
            .messages;
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].id, *ids.last().unwrap());
        assert_eq!(
            message_text(&live[0].content_json).len(),
            COMPACTION_KEEP_TAIL_BYTES + 1
        );
    }

    #[tokio::test]
    async fn all_brief_prefixes_leave_the_marker_alone_until_a_visible_turn_exists() {
        let (_directory, state) = test_state().await;
        let conversation = state.store.create_conversation().await.unwrap();
        let detail = state
            .store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        let branch_id = detail.conversation.selected_branch_id;
        state
            .store
            .apply_conversation_summary(
                conversation.id.clone(),
                branch_id.clone(),
                "Existing marker.".into(),
                0,
                0,
            )
            .await
            .unwrap();
        let briefs: Vec<_> = (0..=COMPACTION_MESSAGE_THRESHOLD)
            .map(|index| {
                (
                    "assistant".to_owned(),
                    format!(
                        "[bot-wake-brief]
Hidden brief {index}"
                    ),
                )
            })
            .collect();
        let brief_ids = append_test_rows(&state.store, &conversation.id, &branch_id, &briefs);
        assert!(
            compact_branch(&state, &conversation.id, &branch_id)
                .await
                .is_none()
        );
        let marker = state
            .store
            .conversation_summary(conversation.id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(marker.summary, "Existing marker.");
        assert!(marker.through_message_id.is_none());
        assert_eq!(
            state
                .store
                .get_conversation_branch(conversation.id.clone(), branch_id.clone())
                .await
                .unwrap()
                .unwrap()
                .messages
                .len(),
            briefs.len()
        );

        let visible_id = append_test_rows(
            &state.store,
            &conversation.id,
            &branch_id,
            &[("user".into(), "Newest owner turn.".into())],
        )
        .pop()
        .unwrap();
        let update = compact_branch(&state, &conversation.id, &branch_id)
            .await
            .expect("the visible message lets the brief prefix progress");
        assert!(matches!(update, SummaryUpdate::Written(_)));
        let live = state
            .store
            .get_conversation_branch(conversation.id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap()
            .messages;
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].id, visible_id);
        let counts = state
            .store
            .conversation_message_counts(conversation.id.clone(), branch_id.clone())
            .await
            .unwrap();
        assert_eq!(counts, (1, briefs.len() as i64));
        assert_eq!(brief_ids.len(), briefs.len());
    }

    #[tokio::test]
    async fn summary_digest_output_is_unchanged_and_skips_wake_briefs() {
        let (_directory, state) = test_state().await;
        let conversation = state.store.create_conversation().await.unwrap();
        let detail = state
            .store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        let branch_id = detail.conversation.selected_branch_id;
        append_test_rows(
            &state.store,
            &conversation.id,
            &branch_id,
            &[
                ("user".into(), "First visible turn.".into()),
                (
                    "assistant".into(),
                    "[bot-wake-brief]
Hidden reminder."
                        .into(),
                ),
                ("assistant".into(), "Second visible turn.".into()),
            ],
        );
        let messages = state
            .store
            .get_conversation_branch(conversation.id, branch_id)
            .await
            .unwrap()
            .unwrap()
            .messages;
        assert_eq!(
            candidate_summary(None, &messages, None),
            "Compacted conversation turns:
- owner: First visible turn.
- bot: Second visible turn."
        );
    }

    #[tokio::test]
    async fn compact_before_archives_the_prefix_and_keeps_the_pending_message_live() {
        let (_directory, state) = test_state().await;
        let conversation = state.store.create_conversation().await.unwrap();
        let detail = state
            .store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        let branch_id = detail.conversation.selected_branch_id;
        let prefix_ids = append_test_rows(
            &state.store,
            &conversation.id,
            &branch_id,
            &[
                ("user".into(), "Earlier owner turn.".into()),
                ("assistant".into(), "Earlier reply.".into()),
            ],
        );
        let started = state
            .store
            .begin_run(eggui_store::BeginRun {
                scheduled_task_run_id: None,
                conversation_id: conversation.id.clone(),
                user_content: "Pending owner turn.".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        let pending_id = started.run.parent_message_id.unwrap();
        let result = compact_before(&state, &conversation.id, &branch_id, &pending_id)
            .await
            .unwrap()
            .expect("the earlier prefix is closed");
        let SummaryUpdate::Written(summary) = result else {
            panic!("the prefix summary is installed: {result:?}");
        };
        assert_eq!(
            summary.through_message_id.as_deref(),
            prefix_ids.last().map(String::as_str)
        );
        let live = state
            .store
            .get_conversation_branch(conversation.id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap()
            .messages;
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].id, pending_id);
        assert_eq!(
            state
                .store
                .conversation_message_counts(conversation.id, branch_id)
                .await
                .unwrap(),
            (1, prefix_ids.len() as i64)
        );
    }

    #[tokio::test]
    async fn compact_before_is_a_noop_without_an_earlier_live_message() {
        let (_directory, state) = test_state().await;
        let conversation = state.store.create_conversation().await.unwrap();
        let detail = state
            .store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        let branch_id = detail.conversation.selected_branch_id;
        let started = state
            .store
            .begin_run(eggui_store::BeginRun {
                scheduled_task_run_id: None,
                conversation_id: conversation.id.clone(),
                user_content: "First owner turn.".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        let pending_id = started.run.parent_message_id.unwrap();
        assert!(
            compact_before(&state, &conversation.id, &branch_id, &pending_id)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            state
                .store
                .conversation_summary(conversation.id.clone(), branch_id.clone())
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            state
                .store
                .conversation_message_counts(conversation.id, branch_id)
                .await
                .unwrap(),
            (1, 0)
        );
    }

    #[tokio::test]
    async fn compact_before_returns_immediately_when_the_branch_lock_is_held() {
        let (_directory, state) = test_state().await;
        let conversation = state.store.create_conversation().await.unwrap();
        let detail = state
            .store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        let branch_id = detail.conversation.selected_branch_id;
        append_test_rows(
            &state.store,
            &conversation.id,
            &branch_id,
            &[("user".into(), "Earlier turn.".into())],
        );
        let started = state
            .store
            .begin_run(eggui_store::BeginRun {
                scheduled_task_run_id: None,
                conversation_id: conversation.id.clone(),
                user_content: "Pending turn.".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        let pending_id = started.run.parent_message_id.unwrap();
        let key = format!("{}:{branch_id}", conversation.id);
        let lock = try_lock(&key).expect("test holds the branch lock");
        assert!(matches!(
            compact_before(&state, &conversation.id, &branch_id, &pending_id).await,
            Err(CompactBeforeError::Busy)
        ));
        drop(lock);
        assert_eq!(
            state
                .store
                .conversation_message_counts(conversation.id, branch_id)
                .await
                .unwrap(),
            (2, 0)
        );
    }

    #[tokio::test]
    async fn a_commitment_survives_three_compactions() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "Ada must send the signed contract to Legal by 2026-12-05.",
        );
        for version in 1..=3 {
            let update = compact_bot(&state, &bot).await.expect("compaction runs");
            assert!(
                matches!(update, SummaryUpdate::Written(_)),
                "round {version} writes a summary: {update:?}"
            );
            let installed = state
                .store
                .conversation_summary(bot.conversation_id.clone(), branch_id.clone())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(installed.version, version);
            assert!(
                installed.summary.contains("Legal"),
                "round {version} keeps the commitment"
            );
            if version < 3 {
                append_messages(
                    &state.store,
                    &bot.conversation_id,
                    &branch_id,
                    COMPACTION_MESSAGE_THRESHOLD + 1,
                    "Another bounded turn.",
                );
            }
        }
    }

    #[tokio::test]
    async fn selected_bot_summary_uses_model_once_and_charges_reported_usage() {
        let (_directory, state, bot, branch_id, _, backend) = model_fixture(
            "Model handoff preserves the owner's open commitments.",
            Some(12),
            Some(7),
            false,
            true,
        )
        .await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A stored turn for the selected bot branch.",
        );

        let update = compact_bot(&state, &bot).await.expect("compaction runs");
        let SummaryUpdate::Written(record) = update else {
            panic!("the model handoff writes a summary: {update:?}");
        };
        assert_eq!(
            record.summary,
            "Model handoff preserves the owner's open commitments."
        );
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
        {
            let requests = backend.requests.lock().unwrap();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].len(), 2);
            assert_eq!(requests[0][0].role, "system");
            assert!(
                requests[0][0]
                    .content
                    .as_str()
                    .unwrap()
                    .contains("open commitments")
            );
            let user_prompt = requests[0][1].content.as_str().unwrap();
            assert!(user_prompt.contains("A stored turn for the selected bot branch."));
            assert!(
                user_prompt.len()
                    <= crate::bots::summary_model::SUMMARY_INPUT_BUDGET_BYTES
                        + crate::bots::summary_model::SUMMARY_PREVIOUS_CARRY_BYTES
                        + 128
            );
        }

        let day = super::super::budget::LocalDay::for_state(&state)
            .await
            .day_key(crate::now_ms());
        assert_eq!(
            usage_row(&state.store, &bot.id),
            (
                format!(
                    "summary:{}:{branch_id}:{}",
                    bot.id,
                    record.through_message_id.as_deref().unwrap()
                ),
                "maintenance".into(),
                1,
                day.clone(),
                12,
                7,
                0,
                "provider".into(),
            )
        );
        let budget = state
            .store
            .bot_budget(bot.id.clone(), day, crate::now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(budget.used_today, 19);

        assert!(
            compact_bot(&state, &bot).await.is_none(),
            "the replay has no new closed content"
        );
        assert_eq!(
            backend.calls.load(Ordering::SeqCst),
            1,
            "replay skips provider call"
        );
        assert_eq!(
            usage_row_count(&state.store, &bot.id),
            1,
            "replay adds no ledger row"
        );
        assert_eq!(
            state
                .store
                .conversation_summary(bot.conversation_id, branch_id)
                .await
                .unwrap()
                .unwrap()
                .version,
            1
        );
    }

    #[tokio::test]
    async fn empty_model_output_falls_back_and_records_explicit_unmetered_usage() {
        let (_directory, state, bot, branch_id, _, backend) =
            model_fixture("", None, None, false, true).await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A deterministic fallback turn.",
        );
        let update = compact_bot(&state, &bot)
            .await
            .expect("digest fallback writes");
        let SummaryUpdate::Written(record) = update else {
            panic!("the deterministic fallback is written: {update:?}");
        };
        assert!(!record.summary.is_empty());
        assert!(record.summary.contains("A deterministic fallback turn."));
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
        let (_, source, index, _, input, output, cached, usage_source) =
            usage_row(&state.store, &bot.id);
        assert_eq!(source, "maintenance");
        assert_eq!(index, 1);
        assert_eq!((input, output, cached), (0, 0, 0));
        assert_eq!(
            usage_source, "none",
            "an attempted call without usage is explicit"
        );
    }

    #[tokio::test]
    async fn failed_provider_call_falls_back_and_keeps_reported_usage() {
        let (_directory, state, bot, branch_id, _, backend) =
            model_fixture("partial model text", Some(11), Some(5), true, true).await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A provider failure fallback turn.",
        );
        let update = compact_bot(&state, &bot)
            .await
            .expect("digest fallback writes");
        let SummaryUpdate::Written(record) = update else {
            panic!("the deterministic fallback is written: {update:?}");
        };
        assert!(!record.summary.is_empty());
        assert!(!record.summary.contains("partial model text"));
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
        let (_, source, index, _, input, output, cached, usage_source) =
            usage_row(&state.store, &bot.id);
        assert_eq!(source, "maintenance");
        assert_eq!(index, 1);
        assert_eq!(
            (input, output, cached, usage_source.as_str()),
            (11, 5, 0, "provider")
        );
    }

    #[tokio::test]
    async fn every_model_gate_failure_uses_the_digest_without_a_provider_call() {
        for gate in [
            "unbound",
            "missing_connection",
            "budget_paused",
            "no_allowance",
            "owner_paused",
            "retired",
        ] {
            let bind = gate != "unbound";
            let (_directory, state, bot, branch_id, connection_id, backend) =
                model_fixture("must not be used", Some(3), Some(2), false, bind).await;
            match gate {
                "missing_connection" => {
                    assert!(
                        state
                            .store
                            .set_bot_model_binding(
                                bot.id.clone(),
                                "missing-provider-connection".into(),
                                "capture-model".into()
                            )
                            .await
                            .unwrap()
                    );
                }
                "budget_paused" => {
                    state
                        .store
                        .set_bot_budget_paused(bot.id.clone(), true)
                        .await
                        .unwrap();
                }
                "no_allowance" => {
                    state
                        .store
                        .set_bot_budget(bot.id.clone(), Some(0), None)
                        .await
                        .unwrap();
                }
                "owner_paused" => {
                    state.store.pause_bot(bot.id.clone(), None).await.unwrap();
                }
                "retired" => {
                    state.store.retire_bot(bot.id.clone()).await.unwrap();
                }
                "unbound" => assert!(!connection_id.is_empty()),
                _ => unreachable!(),
            }
            append_messages(
                &state.store,
                &bot.conversation_id,
                &branch_id,
                COMPACTION_MESSAGE_THRESHOLD + 1,
                "A gate fallback turn.",
            );
            let update = compact_bot(&state, &bot)
                .await
                .unwrap_or_else(|| panic!("{gate} still uses deterministic compaction"));
            let SummaryUpdate::Written(record) = update else {
                panic!("{gate} writes the deterministic candidate: {update:?}");
            };
            assert!(!record.summary.is_empty(), "{gate}");
            assert!(record.summary.contains("A gate fallback turn."), "{gate}");
            assert_eq!(backend.calls.load(Ordering::SeqCst), 0, "{gate}");
            assert_eq!(usage_row_count(&state.store, &bot.id), 0, "{gate}");
        }
    }

    #[tokio::test]
    async fn branch_and_conversation_compaction_never_call_the_model() {
        let (_directory, state, bot, branch_id, _, backend) = model_fixture(
            "model output must be ignored",
            Some(9),
            Some(4),
            false,
            true,
        )
        .await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A model-free branch turn.",
        );
        assert!(matches!(
            compact_branch(&state, &bot.conversation_id, &branch_id).await,
            Some(SummaryUpdate::Written(_))
        ));
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A model-free conversation turn.",
        );
        assert!(matches!(
            compact_conversation(&state, &bot.conversation_id).await,
            Some(SummaryUpdate::Written(_))
        ));
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
        assert_eq!(usage_row_count(&state.store, &bot.id), 0);
    }

    #[tokio::test]
    async fn model_drift_refusal_falls_back_to_the_guarded_digest() {
        let (_directory, state, bot, branch_id, _, backend) = model_fixture(
            "The owner prefers concise Rust answers.",
            Some(8),
            Some(5),
            false,
            true,
        )
        .await;
        for (title, content) in [
            ("Zephyr", "The Zephyr release is the current plan."),
            ("Quasar", "The Quasar migration was approved."),
        ] {
            state
                .store
                .create_memory(NewMemory {
                    scope: "project".into(),
                    folder_id: Some(bot.folder_id.clone()),
                    kind: "fact".into(),
                    title: title.into(),
                    content: content.into(),
                    retrieval_keys: None,
                    confidence: None,
                    importance: Some(5),
                    sensitivity: None,
                    pinned: Some(true),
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
        }
        let previous = format!("{} Zephyr Quasar", "filler ".repeat(340));
        state
            .store
            .apply_conversation_summary(
                bot.conversation_id.clone(),
                branch_id.clone(),
                previous.clone(),
                0,
                0,
            )
            .await
            .unwrap();
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A turn without either protected memory token.",
        );

        let update = compact_bot(&state, &bot)
            .await
            .expect("drift refusal is observable");
        assert!(
            matches!(update, SummaryUpdate::Rejected { .. }),
            "the digest cannot drop the protected tokens: {update:?}"
        );
        let installed = state
            .store
            .conversation_summary(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(installed.summary, previous);
        assert!(installed.through_message_id.is_none());
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
        assert_eq!(usage_row_count(&state.store, &bot.id), 1);
        assert_eq!(
            state
                .store
                .conversation_message_counts(bot.conversation_id, branch_id)
                .await
                .unwrap()
                .1,
            0
        );
    }
}
