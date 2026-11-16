//! Builds the bounded prompt for a bot wake.
//!
//! It combines identity, instructions, trigger, context, open loops and budget,
//! then applies a final byte cap. Context comes from
//! [`super::context::build_bot_context`].

use eggui_store::{BotRecord, BotWakeRecord};

use super::context::{ContextProfile, build_bot_context};
use crate::AppState;

/// The wake brief cap. The composed context is bounded to 68 KiB inside this,
/// leaving room for identity, instructions, trigger, open loops and the rule.
pub(crate) const BOT_BRIEF_MAX_BYTES: usize = 96 * 1024;

/// The first line of every wake brief. The context builder skips a stored wake
/// brief in the recent tail: the brief's own context already carries those
/// facts, so including an earlier brief would duplicate them on every wake.
pub(crate) const WAKE_BRIEF_MARKER: &str = "[bot-wake-brief]";

const IDENTITY_MAX_BYTES: usize = 400;
const INSTRUCTIONS_MAX_BYTES: usize = 3_000;
const TRIGGER_MAX_BYTES: usize = 1_800;
const DREAM_MAX_BYTES: usize = 4_000;
const OPEN_LOOPS_MAX_BYTES: usize = 1_200;
const CLOSING_RULE: &str = "Do only what is due now. Then call bot_schedule_wake to schedule the next wake, or stop if there is nothing left to do.";
const DREAM_INSTRUCTIONS: &str = "This is a dream cycle: reconcile your own memory, then refresh your continuity note. Work only from stored memory and this conversation — never invent a fact.
- Consolidate duplicate facts. Deterministic consolidation also runs after this cycle, so do not create a second row for a fact you already hold.
- When a newer fact contradicts an older one, keep the older row and record the contradiction as a supersession with the exact evidence. Never overwrite or delete the older fact.
- Refresh the continuity note with set_bot_continuity. Keep it short: what matters, the work still open, and what to do next. It is bounded to 8192 bytes and must not repeat the whole transcript.
- Drop stale open loops from the continuity note. Keep a loop only while real work remains.
- This cycle may run again with the same inputs. Do not duplicate a memory, a supersession or a continuity change.";

/// The context a brief is rendered from. M004 fills `context` with the composed
/// summary + tail + continuity + memory block; the renderer never reads another
/// bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BriefContext {
    /// Identity and standing instructions for this bot only.
    pub identity: String,
    pub instructions: Option<String>,
    /// Up to five recent unfinished wakes, already formatted as short lines.
    pub open_loops: Vec<String>,
    /// The bounded memory/context composition from `bots::context`.
    pub context: String,
}

/// Build one wake brief, bounded to [`BOT_BRIEF_MAX_BYTES`].
pub(crate) async fn build_bot_brief(
    state: &AppState,
    bot: &BotRecord,
    wake: &BotWakeRecord,
    remaining_today: i64,
    recent_wakes: &[BotWakeRecord],
) -> String {
    let context = brief_context(state, bot, recent_wakes).await;
    render_brief(&context, wake, remaining_today)
}

/// The M004 seam. Reads the bot row, its recent wakes and the composed context;
/// the composition is bounded independently, so a huge conversation cannot
/// produce an unbounded prompt.
pub(crate) async fn brief_context(
    state: &AppState,
    bot: &BotRecord,
    recent_wakes: &[BotWakeRecord],
) -> BriefContext {
    let open_loops = recent_wakes
        .iter()
        .filter(|wake| matches!(wake.state.as_str(), "queued" | "claimed" | "running"))
        .take(5)
        .map(|wake| {
            format!(
                "- {} · {}: {}",
                wake.state,
                wake.trigger,
                truncate_chars(&wake.reason, 200)
            )
        })
        .collect();
    let context = build_bot_context(
        &state.store,
        bot,
        &bot.conversation_id,
        None,
        ContextProfile::Wake,
        None,
    )
    .await
    .rendered;
    BriefContext {
        identity: format!(
            "You are {}, the owner's bot. You are waking on your own; no owner message asked for this run.",
            bot.name
        ),
        instructions: bot.instructions.clone(),
        open_loops,
        context,
    }
}

fn render_brief(context: &BriefContext, wake: &BotWakeRecord, remaining_today: i64) -> String {
    let mut brief = String::from(WAKE_BRIEF_MARKER);
    brief.push('\n');
    push_section(&mut brief, &context.identity, IDENTITY_MAX_BYTES);
    brief.push_str("\n\n## Standing instructions\n");
    match context.instructions.as_deref() {
        Some(instructions) if !instructions.trim().is_empty() => {
            push_section(&mut brief, instructions.trim(), INSTRUCTIONS_MAX_BYTES);
        }
        _ => brief.push_str("None provided."),
    }
    brief.push_str("\n\n## Context\n");
    push_section(&mut brief, &context.context, BOT_BRIEF_MAX_BYTES);
    brief.push_str("\n\n## This wake\n");
    let trigger = format!("Trigger: {}\nReason: {}", wake.trigger, wake.reason.trim());
    push_section(&mut brief, &trigger, TRIGGER_MAX_BYTES);
    if wake.trigger == "dream" {
        brief.push_str("\n\n## Dreaming\n");
        push_section(&mut brief, DREAM_INSTRUCTIONS, DREAM_MAX_BYTES);
    }
    brief.push_str("\n\n## Open loops\n");
    if context.open_loops.is_empty() {
        brief.push_str("None.");
    } else {
        let loops = context.open_loops.join("\n");
        push_section(&mut brief, &loops, OPEN_LOOPS_MAX_BYTES);
    }
    let remaining = remaining_today.max(0);
    brief.push_str(&format!(
        "\n\n## Budget\nRemaining token budget today: {remaining} tokens."
    ));
    brief.push_str("\n\n## Rule\n");
    brief.push_str(CLOSING_RULE);
    truncate_bytes(&brief, BOT_BRIEF_MAX_BYTES)
}

fn push_section(output: &mut String, text: &str, max_bytes: usize) {
    output.push_str(&truncate_bytes(text, max_bytes));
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

/// Truncate on a character boundary so the result is always valid UTF-8 and at
/// most `max_bytes` bytes.
fn truncate_bytes(value: &str, max_bytes: usize) -> String {
    if value.len() <= max_bytes {
        return value.to_owned();
    }
    let mut end = 0;
    for (index, character) in value.char_indices() {
        let next = index.saturating_add(character.len_utf8());
        if next > max_bytes {
            break;
        }
        end = next;
    }
    value[..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bots::context::BOT_CONTEXT_MAX_BYTES;

    async fn test_state() -> (tempfile::TempDir, AppState) {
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

    fn bot(name: &str, instructions: Option<String>) -> BotRecord {
        BotRecord {
            id: format!("bot-{name}"),
            name: name.into(),
            icon: "sparkles".into(),
            color: "slate".into(),
            conversation_id: format!("conversation-{name}"),
            folder_id: format!("folder-{name}"),
            instructions,
            onboarding: "complete".into(),
            state: "active".into(),
            pause_reason: None,
            created_at_ms: 1,
            updated_at_ms: 1,
            retired_at_ms: None,
            unread_count: 0,
            last_activity_at_ms: None,
            daily_token_budget: 500_000_000,
            temp_budget_extra: 0,
            temp_budget_until_ms: None,
            budget_paused: false,
            usage_today: 10,
            allowance_today: 500_000_000,
            remaining_today: 499_999_990,
            unmetered_today: 0,
            next_wake_at_ms: None,
            wake_cap_per_day: 288,
            idle_wake_streak: 0,
            wakes_today: 1,
            wake_running: false,
            continuity_version: 0,
            dream_hour: 3,
            last_dream_at_ms: None,
            summary_version: 0,
            summary_updated_at_ms: None,
            summary_through_message_id: None,
            model_connection_id: None,
            model_id: None,
        }
    }

    fn wake(id: &str, state: &str, trigger: &str, reason: &str) -> BotWakeRecord {
        BotWakeRecord {
            id: id.into(),
            bot_id: "bot-Fixture".into(),
            trigger: trigger.into(),
            reason: reason.into(),
            state: state.into(),
            scheduled_for_ms: 1_000,
            claimed_at_ms: None,
            started_at_ms: None,
            heartbeat_at_ms: None,
            finished_at_ms: None,
            run_id: None,
            error_code: None,
            error_message: None,
            created_at_ms: 1,
            lease_token: 0,
        }
    }

    #[tokio::test]
    async fn a_huge_instruction_and_reason_still_fit_the_ninety_six_kib_bound() {
        let (_directory, state) = test_state().await;
        let bot = bot("Ada", Some("Σ".repeat(8_000)));
        let current = wake("wake-1", "queued", "timer", &"漢".repeat(2_000));
        let brief =
            build_bot_brief(&state, &bot, &current, 42, std::slice::from_ref(&current)).await;
        assert!(
            brief.len() <= BOT_BRIEF_MAX_BYTES,
            "the brief is {} bytes",
            brief.len()
        );
        assert!(brief.starts_with(WAKE_BRIEF_MARKER));
        assert!(brief.contains("Trigger: timer"));
        assert!(brief.contains("Remaining token budget today: 42 tokens."));
        assert!(brief.contains("bot_schedule_wake"));
        assert!(brief.contains("Standing instructions"));
    }

    #[tokio::test]
    async fn the_brief_contains_the_trigger_reason_budget_context_and_closing_rule() {
        let (_directory, state) = test_state().await;
        let bot = bot("Ada", Some("Keep the release notes short.".into()));
        let current = wake("wake-1", "queued", "standing", "Continue the changelog.");
        let loop_wake = wake("wake-0", "queued", "task", "The nightly task finished.");
        let brief = build_bot_brief(
            &state,
            &bot,
            &current,
            123_456,
            &[current.clone(), loop_wake],
        )
        .await;
        assert!(brief.contains("You are Ada"));
        assert!(brief.contains("Keep the release notes short."));
        assert!(brief.contains("Context"));
        assert!(brief.contains("Rolling summary"));
        assert!(brief.contains("Trigger: standing"));
        assert!(brief.contains("Continue the changelog."));
        assert!(brief.contains("The nightly task finished."));
        assert!(brief.contains("Remaining token budget today: 123456 tokens."));
        assert!(brief.contains("Do only what is due now."));
    }

    #[tokio::test]
    async fn a_dream_brief_instructs_reconciliation_and_continuity_without_inventing_facts() {
        let (_directory, state) = test_state().await;
        let bot = bot("Ada", None);
        let current = wake("wake-1", "queued", "dream", "Daily dream.");
        let brief = build_bot_brief(
            &state,
            &bot,
            &current,
            1_000,
            std::slice::from_ref(&current),
        )
        .await;
        assert!(brief.contains("## Dreaming"));
        assert!(brief.contains("never invent a fact"));
        assert!(brief.contains("supersession with the exact evidence"));
        assert!(brief.contains("set_bot_continuity"));
        assert!(brief.contains("Do not duplicate"));
    }

    #[tokio::test]
    async fn the_brief_never_mentions_another_bot() {
        let (_directory, state) = test_state().await;
        let own = bot("Ada", None);
        let other = bot("Nebula", Some("This belongs to Nebula.".into()));
        let current = wake("wake-1", "queued", "manual", "Wake now.");
        let brief =
            build_bot_brief(&state, &own, &current, 0, std::slice::from_ref(&current)).await;
        assert!(!brief.contains("Nebula"));
        assert!(!other.instructions.unwrap().is_empty());
        assert!(brief.contains("None provided."));
        assert!(brief.contains("Remaining token budget today: 0 tokens."));
    }

    #[tokio::test]
    async fn only_unfinished_recent_wakes_are_open_loops() {
        let (_directory, state) = test_state().await;
        let context = brief_context(
            &state,
            &bot("Ada", None),
            &[
                wake("done", "completed", "timer", "Finished work"),
                wake("live", "running", "manual", "Live work"),
                wake("later", "queued", "standing", "Later work"),
            ],
        )
        .await;
        assert_eq!(context.open_loops.len(), 2);
        assert!(context.open_loops[0].contains("running"));
        assert!(context.open_loops[1].contains("Later work"));
        assert!(context.context.len() <= BOT_CONTEXT_MAX_BYTES + 256);
    }
}
