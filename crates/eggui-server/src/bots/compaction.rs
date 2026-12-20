//! Compacts bot conversations into bounded rolling summaries on the maintenance
//! pass. Updates use the store's drift guard; messages are never rewritten or
//! deleted, and context assembly does not wait for compaction.

use std::{collections::HashSet, sync::Mutex, sync::OnceLock};

use eggui_core::MessageRecord;
use eggui_store::{BotRecord, ConversationSummaryRecord, SummaryUpdate};

use super::brief::is_wake_brief;
use crate::locks::RecoverPoison as _;
use crate::{AppState, message_text};

/// The message count since the installed summary that triggers compaction.
pub(crate) const COMPACTION_MESSAGE_THRESHOLD: usize = 200;
/// The byte count since the installed summary that triggers compaction.
pub(crate) const COMPACTION_BYTE_THRESHOLD: usize = 96 * 1024;
/// The store's summary writer refuses more than this.
const SUMMARY_MAX_BYTES: usize = 4_096;
/// The part of the previous summary a replacement always carries verbatim.
const PREVIOUS_CARRY_BYTES: usize = 2 * 1024;
const DIGEST_LINE_CHARS: usize = 160;
const DIGEST_HEADER: &str = "Recent turns:";

static COMPACTING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn compacting() -> &'static Mutex<HashSet<String>> {
    COMPACTING.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Removes the bot from the in-process lock however the task exits.
struct CompactionLock(String);

impl Drop for CompactionLock {
    fn drop(&mut self) {
        compacting()
            .lock()
            .recover("bot compaction set")
            .remove(&self.0);
    }
}

fn try_lock(bot_id: &str) -> Option<CompactionLock> {
    let mut set = compacting().lock().recover("bot compaction set");
    set.insert(bot_id.to_owned())
        .then(|| CompactionLock(bot_id.to_owned()))
}

/// Maintenance entry point: every active bot, one at a time in this process.
pub(crate) async fn run(state: &AppState) {
    let Ok(bots) = state.store.list_bots().await else {
        return;
    };
    for bot in bots.into_iter().filter(|bot| bot.state == "active") {
        // A006: annotate stale proposal targets on the pass without resolving
        // them, so the owner can still review or reject the proposal.
        let _ = state.store.expire_memory_proposals(bot.id.clone()).await;
        let _ = compact_bot(state, &bot).await;
    }
}

/// Compact one bot if its conversation crossed the threshold. Returns `None`
/// when there was nothing to do or another pass already holds the lock.
pub(crate) async fn compact_bot(
    state: &AppState,
    bot: &BotRecord,
) -> Option<SummaryUpdate<ConversationSummaryRecord>> {
    if bot.state != "active" {
        return None;
    }
    let _lock = try_lock(&bot.id)?;
    let detail = state
        .store
        .get_conversation(bot.conversation_id.clone())
        .await
        .ok()
        .flatten()?;
    let branch_id = detail.conversation.selected_branch_id.clone();
    let summary = state
        .store
        .conversation_summary(bot.conversation_id.clone(), branch_id.clone())
        .await
        .ok()
        .flatten();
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
    let last = pending.last()?;
    let candidate = candidate_summary(
        summary.as_ref().map(|summary| summary.summary.as_str()),
        pending,
        summary.as_ref().map(|summary| summary.version),
    );
    let extraction = state
        .store
        .bot_model_binding(bot.id.clone())
        .await
        .ok()
        .flatten();
    let extraction_job = if let Some(binding) = extraction {
        state
            .store
            .ensure_compaction_extraction(eggui_store::NewMemoryJob {
                conversation_id: bot.conversation_id.clone(),
                branch_id: branch_id.clone(),
                through_message_id: last.id.clone(),
                run_id: None,
                model_connection_id: binding.model_connection_id,
                model_id: binding.model_id,
            })
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let (extraction_job_id, extraction_state) = match extraction_job {
        Some(job) if job.state == "done" => (Some(job.id), "done"),
        Some(job) => (Some(job.id), "queued"),
        None => (None, "unextractable"),
    };
    let update = state
        .store
        .apply_compaction_summary(
            bot.conversation_id.clone(),
            branch_id,
            last.id.clone(),
            candidate,
            pending.len() as i64,
            extraction_job_id,
            extraction_state.into(),
        )
        .await
        .ok()?;
    if let SummaryUpdate::Rejected { tokens } = &update {
        tracing::info!(
            bot_id = %bot.id,
            dropped = tokens.len(),
            "bot summary compaction was refused by the drift guard"
        );
    }
    Some(update)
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

/// Deterministic replacement text. It never pretends to be a model summary:
/// it carries the previous summary and appends bounded recent turns, so the
/// watermark can advance without inventing a fact.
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
    use eggui_store::{NewMemory, Store};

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

    /// A raw connection carrying the one custom function the message insert
    /// trigger calls. The fixture text never contains a widget fence.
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
        for index in 0..count {
            let id = format!("{branch_id}-compaction-{index}");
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

    async fn fixture(name: &str) -> (tempfile::TempDir, AppState, BotRecord, String) {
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

    #[tokio::test]
    async fn the_threshold_triggers_once_and_the_watermark_is_the_last_message() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        append_messages(
            &state.store,
            &bot.conversation_id,
            &branch_id,
            COMPACTION_MESSAGE_THRESHOLD + 1,
            "A stored turn.",
        );
        let first = compact_bot(&state, &bot).await.expect("compaction runs");
        let SummaryUpdate::Written(record) = first else {
            panic!("the first pass writes a summary: {first:?}");
        };
        assert_eq!(record.version, 1);
        assert!(record.through_message_id.is_some());
        let second = compact_bot(&state, &bot).await;
        assert!(second.is_none(), "the watermark leaves nothing to compact");
        let installed = state
            .store
            .conversation_summary(bot.conversation_id.clone(), branch_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(installed.version, 1, "one threshold crossing, one write");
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
        // Forty messages are well below the 200-message threshold; only the
        // bytes can have triggered this pass.
        let result = compact_bot(&state, &bot).await.expect("bytes trigger");
        assert!(matches!(result, SummaryUpdate::Written(_)));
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
        // The two grounded facts sit beyond the 2 KiB carry boundary, so the
        // candidate would drop them and the drift guard must refuse.
        let previous = format!("{} Zephyr Quasar", "filler ".repeat(340));
        state
            .store
            .apply_conversation_summary(
                bot.conversation_id.clone(),
                branch_id.clone(),
                None,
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
        assert_eq!(installed.version, 1);
        assert_eq!(installed.rejected_updates, 1);
        let detail = state
            .store
            .get_conversation(bot.conversation_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            detail.messages.len(),
            COMPACTION_MESSAGE_THRESHOLD + 2,
            "no message is deleted by a compaction attempt"
        );
    }

    #[tokio::test]
    async fn a_restart_keeps_the_installed_summary() {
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
            .conversation_summary(bot.conversation_id, branch_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(installed.version, 1);
        assert!(installed.summary.contains("A stored turn."));
    }

    #[tokio::test]
    async fn the_five_minute_pass_compacts_and_dreams_after_the_summary_commits() {
        let (_directory, state, bot, branch_id) = fixture("Ada").await;
        state
            .store
            .set_task_timezone(Some("UTC".into()))
            .await
            .unwrap();
        // A dream is only scheduled for a bot that could actually start one.
        state
            .store
            .set_bot_model_binding(bot.id.clone(), "connection".into(), "model".into())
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
        // The next local hour has not arrived, so the daily floor cannot be the
        // trigger; only the compaction this pass installs can make a dream due.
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
            .conversation_summary(bot.conversation_id.clone(), branch_id)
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
        // The open dream wake keeps a second pass from duplicating it.
        crate::bots::maintain(&state).await;
        assert_eq!(
            state
                .store
                .list_bot_wakes(bot.id.clone(), 10)
                .await
                .unwrap()
                .len(),
            1
        );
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
        assert_eq!(writes, 1, "the per-bot lock and the watermark agree");
        let installed = state
            .store
            .conversation_summary(bot.conversation_id, branch_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(installed.version, 1);
    }
}
