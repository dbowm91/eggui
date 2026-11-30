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
use eggui_store::{ConversationSummaryRecord, SummaryUpdate};

use super::brief::is_wake_brief;
use crate::{AppState, message_text};

/// The message count since the installed summary that triggers compaction.
pub(crate) const COMPACTION_MESSAGE_THRESHOLD: usize = 200;
/// The byte count since the installed summary that triggers compaction.
pub(crate) const COMPACTION_BYTE_THRESHOLD: usize = 96 * 1024;
/// Bots M016: the live tail a closed prefix always leaves behind. The owner
/// keeps reading the newest turns; everything older is summarized.
pub(crate) const COMPACTION_KEEP_TAIL_MESSAGES: usize = 8;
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
        if let Ok(mut set) = compacting().lock() {
            set.remove(&self.0);
        }
    }
}

fn try_lock(key: &str) -> Option<CompactionLock> {
    let mut set = compacting().lock().expect("compaction lock poisoned");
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
        // A006: annotate stale proposal targets on the pass without resolving
        // them, so the owner can still review or reject the proposal.
        let _ = state.store.expire_memory_proposals(bot.id.clone()).await;
        let _ = compact_bot(state, &bot).await;
        // Bots M015: the background transcript is never sent to a provider, but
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
    // Chat M010: ordinary, lead and subagent conversations compact on the same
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
}

/// Compact one bot if its conversation crossed the threshold. Returns None
/// when there was nothing to do or another pass already holds the lock.
pub(crate) async fn compact_bot(
    state: &AppState,
    bot: &eggui_store::BotRecord,
) -> Option<SummaryUpdate<ConversationSummaryRecord>> {
    if bot.state != "active" {
        return None;
    }
    let detail = state
        .store
        .get_conversation(bot.conversation_id.clone())
        .await
        .ok()
        .flatten()?;
    let branch_id = detail.conversation.selected_branch_id.clone();
    compact_branch(state, &bot.conversation_id, &branch_id).await
}

/// Bots M017 / Chat M010: compact a conversation's selected branch. Agent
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
    let key = format!("{conversation_id}:{branch_id}");
    let _lock = try_lock(&key)?;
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
    // Keep the newest turns live so the owner's timeline does not collapse
    // into a marker. At least one message must be closed.
    if pending.len() <= COMPACTION_KEEP_TAIL_MESSAGES {
        return None;
    }
    let closed = &pending[..pending.len() - COMPACTION_KEEP_TAIL_MESSAGES];
    let last = closed.last()?;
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
            Some(last.id.clone()),
            candidate,
            0,
            closed.len(),
        )
        .await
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
/// bounded line digest. Bots M016 defers the model-assisted handoff: it cannot
/// be metered against the bot's daily budget yet, and this digest is
/// reproducible and spends no owner tokens.
fn candidate_summary(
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
        assert_eq!(detail.messages.len(), COMPACTION_KEEP_TAIL_MESSAGES);
        let (_, archived) = state
            .store
            .conversation_message_counts(bot.conversation_id.clone(), branch_id.clone())
            .await
            .unwrap();
        assert_eq!(
            archived as usize,
            pending_before - COMPACTION_KEEP_TAIL_MESSAGES
        );
        let second = compact_bot(&state, &bot).await;
        assert!(second.is_none(), "the watermark leaves nothing to compact");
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
        assert_eq!(live as usize, COMPACTION_KEEP_TAIL_MESSAGES);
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
}
