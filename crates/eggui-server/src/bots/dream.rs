//! Schedules memory dreams as ordinary bot wakes. They become due after the
//! daily floor, a compaction, or twelve completed wakes, with a one-hour minimum
//! interval. Only a completed dream advances the schedule.

use chrono::{Local, LocalResult, TimeZone, Utc};
use eggui_store::{
    BotRecord, BotWakeRecord, ConsolidationOutcome, MEMORY_MAINTENANCE_MAX_SCAN,
    MEMORY_MAINTENANCE_MAX_SUPERSESSIONS, MEMORY_MAINTENANCE_TIMEOUT, NewNotification,
};

use super::budget::LocalDay;
use crate::{AppState, now_ms};

pub(crate) const DREAM_TRIGGER: &str = "dream";
pub(crate) const DREAM_REASON: &str =
    "Dream cycle: reconcile memory, record contradictions, and refresh continuity.";
pub(crate) const OWNER_DREAM_REASON: &str = "Dream cycle requested by the owner.";
/// The minimum interval between two dreams, whatever the trigger.
pub(crate) const DREAM_MIN_INTERVAL_MS: i64 = 60 * 60 * 1000;
/// The number of completed wakes since the last dream that makes the
/// next pass due.
pub(crate) const DREAM_COMPLETED_WAKES: i64 = 12;
/// Consecutive failed dreams after which dreaming pauses until the
/// model binding changes.
pub(crate) const DREAM_MAX_CONSECUTIVE_FAILURES: i64 = 5;

/// The three dream triggers, all measured against `last_dream_at_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct DreamTriggers {
    /// (a) The `dream_hour` floor has passed since the last dream.
    pub floor: bool,
    /// (b) A compaction installed a summary newer than the last dream.
    pub compaction: bool,
    /// (c) Completed wakes since the last dream.
    pub completed_wakes: i64,
}

impl DreamTriggers {
    /// Whichever trigger is true, or the wake threshold is met.
    pub(crate) fn any(&self) -> bool {
        self.floor || self.compaction || self.completed_wakes >= DREAM_COMPLETED_WAKES
    }
}

/// The three triggers at one instant. `summary_updated_at_ms` is the installed
/// summary's write time, so it tells us a compaction landed after the last
/// dream. A NULL `last_dream_at_ms` means nothing has run, so any summary or
/// twelve completed wakes are due immediately.
pub(crate) fn dream_triggers(
    now_ms: i64,
    dream_hour: i64,
    last_dream_at_ms: Option<i64>,
    summary_updated_at_ms: Option<i64>,
    completed_wakes: i64,
    zone: LocalDay,
) -> DreamTriggers {
    DreamTriggers {
        floor: floor_passed(now_ms, dream_hour, last_dream_at_ms, zone),
        compaction: summary_updated_at_ms
            .is_some_and(|updated| last_dream_at_ms.is_none_or(|last| updated > last)),
        completed_wakes,
    }
}

/// Whether a dream is due at this instant: at least one trigger is true and the
/// one-hour interval since the last completed dream has elapsed.
pub(crate) fn dream_due_at(
    now_ms: i64,
    dream_hour: i64,
    last_dream_at_ms: Option<i64>,
    summary_updated_at_ms: Option<i64>,
    completed_wakes: i64,
    zone: LocalDay,
) -> bool {
    if last_dream_at_ms.is_some_and(|last| now_ms.saturating_sub(last) < DREAM_MIN_INTERVAL_MS) {
        return false;
    }
    dream_triggers(
        now_ms,
        dream_hour,
        last_dream_at_ms,
        summary_updated_at_ms,
        completed_wakes,
        zone,
    )
    .any()
}

/// Whether this instant has passed today's dream hour and no dream has run
/// since it. A NULL `last_dream_at_ms` is due as soon as the hour passes.
fn floor_passed(
    now_ms: i64,
    dream_hour: i64,
    last_dream_at_ms: Option<i64>,
    zone: LocalDay,
) -> bool {
    let Some(today) = today_dream_at(now_ms, dream_hour, zone) else {
        return false;
    };
    if now_ms < today {
        return false;
    }
    last_dream_at_ms.is_none_or(|last| last < today)
}

/// Enqueue a dream whenever the three triggers make one due and the bot has no
/// open wake. A dream is skipped while any wake is open: the queue coalesces by
/// keeping the first trigger, so enqueueing into a timer wake would lose the
/// dream brief and its completion semantics. The next pass retries once the
/// slot is free.
///
/// A bot that could not start a wake at all — no model binding, or no allowance
/// today — is left alone. Its wake could only be skipped, and repeating it every
/// five minutes would spend the daily wake cap and notify the owner on each pass.
/// A dream that actually ran and failed is still retried, because its trigger
/// stays true until a dream completes.
pub(crate) async fn schedule_due(state: &AppState) {
    let Ok(bots) = state.store.list_bots().await else {
        return;
    };
    let zone = LocalDay::for_state(state).await;
    let now = now_ms();
    let (day_start, day_end) = zone.day_bounds_ms(now);
    let mut enqueued = false;
    for bot in bots.into_iter().filter(|bot| bot.state == "active") {
        // A dream this bot could only skip must not be enqueued every five
        // minutes: each pass would spend one of the bot's 48 daily wakes and
        // notify the owner, starving its other triggers. A wake the bot can
        // start is still retried on the next pass when the dream itself fails.
        let Some(binding) = state
            .store
            .bot_model_binding(bot.id.clone())
            .await
            .ok()
            .flatten()
        else {
            continue;
        };
        // A dream that could only fail on a missing connection is
        // never enqueued. It writes no transcript, spends no wake cap and does
        // not count as a failure; the next pass retries once the connection is
        // valid again.
        if state
            .providers
            .connection(&binding.model_connection_id)
            .await
            .is_none()
        {
            continue;
        }
        // A paused dream waits for a binding change (which resets the episode)
        // or for its backoff instant to pass. Without this guard a failed dream
        // would retry every five minutes forever.
        if bot.dream_consecutive_failures >= DREAM_MAX_CONSECUTIVE_FAILURES
            || bot.dream_paused_until_ms.is_some_and(|until| until > now)
        {
            continue;
        }
        let Ok(Some(allowance)) = state
            .store
            .bot_budget(bot.id.clone(), zone.day_key(now), now)
            .await
        else {
            continue;
        };
        if allowance.remaining_today <= 0 || allowance.budget_paused {
            continue;
        }
        let completed_wakes = state
            .store
            .count_bot_completed_wakes_since(bot.id.clone(), bot.last_dream_at_ms.unwrap_or(0))
            .await
            .unwrap_or(0);
        if !dream_due_at(
            now,
            bot.dream_hour,
            bot.last_dream_at_ms,
            bot.summary_updated_at_ms,
            completed_wakes,
            zone,
        ) {
            continue;
        }
        if state
            .store
            .bot_has_open_wake(bot.id.clone())
            .await
            .unwrap_or(true)
        {
            continue;
        }
        if state
            .store
            .enqueue_bot_wake(
                bot.id,
                DREAM_TRIGGER.into(),
                DREAM_REASON.into(),
                now,
                day_start,
                day_end,
            )
            .await
            .is_ok()
        {
            enqueued = true;
        }
    }
    if enqueued {
        state.workspace_notify.notify_waiters();
    }
}

/// A completed dream reconciles the bot folder through the existing
/// deterministic consolidation path. Other terminal outcomes do nothing: the
/// clock and the continuity note are left exactly as they were.
pub(crate) async fn on_wake_settled(state: &AppState, wake: &BotWakeRecord) {
    if wake.trigger != DREAM_TRIGGER {
        return;
    }
    if wake.state != "completed" {
        // A dream that ran and failed backs off in the store; the
        // fifth consecutive failure pauses dreaming and earns one notice.
        if matches!(wake.state.as_str(), "failed" | "cancelled") {
            notify_dream_paused(state, wake).await;
        }
        return;
    }
    let Ok(Some(bot)) = state.store.get_bot(wake.bot_id.clone()).await else {
        return;
    };
    match consolidate_bot_memory(state, &bot).await {
        BotConsolidationOutcome::Consolidated(outcome) => {
            tracing::info!(
                bot_id = %bot.id,
                scanned = outcome.scanned,
                groups = outcome.groups,
                superseded = outcome.superseded.len(),
                elapsed_ms = outcome.elapsed_ms,
                "bot dream consolidation finished"
            );
            match state
                .store
                .mark_cold_candidates(now_ms(), MEMORY_MAINTENANCE_MAX_SCAN)
                .await
            {
                Ok(cold) => tracing::info!(
                    bot_id = %bot.id,
                    scanned = cold.scanned,
                    cold_marked = cold.cold_marked,
                    elapsed_ms = cold.elapsed_ms,
                    "bot dream cold maintenance finished"
                ),
                Err(_) => tracing::warn!(
                    bot_id = %bot.id,
                    "bot dream cold maintenance failed"
                ),
            }
        }
        BotConsolidationOutcome::Skipped(reason) => tracing::info!(
            bot_id = %bot.id,
            reason,
            "bot dream consolidation skipped"
        ),
        BotConsolidationOutcome::Failed(class) => tracing::warn!(
            bot_id = %bot.id,
            failure = class,
            "bot dream consolidation failed"
        ),
    }
    state.workspace_notify.notify_waiters();
}

/// Exactly one owner notice when consecutive failures pause
/// dreaming. The settlement transaction writes `dream_notice_at_ms` at the same
/// instant as `finished_at_ms`, so the equality check identifies the crossing
/// settle and a retry, restart or re-settle cannot repeat the notice.
async fn notify_dream_paused(state: &AppState, wake: &BotWakeRecord) {
    let Ok(Some(bot)) = state.store.get_bot(wake.bot_id.clone()).await else {
        return;
    };
    if bot.dream_consecutive_failures < DREAM_MAX_CONSECUTIVE_FAILURES {
        return;
    }
    let Some(notice) = bot.dream_notice_at_ms else {
        return;
    };
    if wake.finished_at_ms != Some(notice) {
        return;
    }
    let _ = state
        .store
        .create_notification(NewNotification {
            kind: "system".into(),
            task_id: None,
            task_run_id: None,
            conversation_id: Some(bot.conversation_id),
            run_id: None,
            title: "Bot dreaming paused".into(),
            body: "Five dreams in a row failed, so this bot stopped retrying. Dreaming resumes when its model connection is fixed or its model is changed.".into(),
            source_url: None,
            dedupe_key: Some(format!("bot-dream-paused:{}:{notice}", bot.id)),
        })
        .await;
    state.workspace_notify.notify_waiters();
}

/// The result of one bot dream consolidation pass.
///
/// Policy skips and store failures used to collapse into `None`, which made a
/// skipped pass indistinguishable from an outage. The outcome keeps them
/// separate and carries only bounded, safe reason and failure classes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BotConsolidationOutcome {
    /// Memory is paused, the conversation is incognito, or the bot's folder is
    /// set to `off`; nothing was read or written.
    Skipped(&'static str),
    /// The pass committed; counts describe the bounded consolidation window.
    Consolidated(ConsolidationOutcome),
    /// A policy read or the consolidation pass failed.
    Failed(&'static str),
}

/// Run one consolidation pass over the bot's hidden folder. The same scope
/// checks as retrieval apply: a paused memory, an incognito conversation or a
/// folder set to `off` is skipped, and a store failure is reported separately
/// from a policy skip.
pub(crate) async fn consolidate_bot_memory(
    state: &AppState,
    bot: &BotRecord,
) -> BotConsolidationOutcome {
    match state.store.memory_enabled().await {
        Ok(true) => {}
        Ok(false) => return BotConsolidationOutcome::Skipped("memory_paused"),
        Err(_) => return BotConsolidationOutcome::Failed("memory_policy_unavailable"),
    }
    match state
        .store
        .conversation_memory_enabled(bot.conversation_id.clone())
        .await
    {
        Ok(Some(false)) => {
            return BotConsolidationOutcome::Skipped("conversation_incognito");
        }
        Ok(_) => {}
        Err(_) => {
            return BotConsolidationOutcome::Failed("conversation_memory_unavailable");
        }
    }
    match state.store.folder_memory_mode(bot.folder_id.clone()).await {
        Ok(Some(mode)) if mode == "off" => {
            return BotConsolidationOutcome::Skipped("folder_memory_off");
        }
        Ok(_) => {}
        Err(_) => return BotConsolidationOutcome::Failed("folder_memory_unavailable"),
    }
    match state
        .store
        .consolidate_memories(
            "project".into(),
            Some(bot.folder_id.clone()),
            MEMORY_MAINTENANCE_MAX_SCAN,
            MEMORY_MAINTENANCE_MAX_SUPERSESSIONS,
            MEMORY_MAINTENANCE_TIMEOUT,
        )
        .await
    {
        Ok(outcome) => BotConsolidationOutcome::Consolidated(outcome),
        Err(_) => BotConsolidationOutcome::Failed("consolidation_failed"),
    }
}

/// Whether one dream run reached `min(remaining_today, dream_token_cap)`.
/// The charge ledger is authoritative; this is not an estimate.
pub(crate) async fn run_cap_exhausted(
    state: &AppState,
    bot: &BotRecord,
    run_id: &str,
    cap_tokens: i64,
) -> bool {
    let zone = LocalDay::for_state(state).await;
    let now = now_ms();
    let day = zone.day_key(now);
    let Ok(Some(budget)) = state.store.bot_budget(bot.id.clone(), day, now).await else {
        return false;
    };
    let cap = cap_tokens.min(budget.remaining_today).max(0);
    let used = state
        .store
        .bot_run_usage(run_id.to_owned())
        .await
        .unwrap_or(0);
    used >= cap
}

/// The local instant of today's dream hour. A DST gap is probed minute by
/// minute, mirroring the scheduler's midnight policy; an unresolvable instant
/// falls back to the local day start plus the whole hours.
fn today_dream_at(now_ms: i64, dream_hour: i64, zone: LocalDay) -> Option<i64> {
    let hour = u32::try_from(dream_hour).ok().filter(|hour| *hour <= 23)?;
    let instant = match zone {
        LocalDay::Named(tz) => {
            let local = Utc
                .timestamp_millis_opt(now_ms)
                .single()?
                .with_timezone(&tz);
            let naive = local.date_naive().and_hms_opt(hour, 0, 0)?;
            match tz.from_local_datetime(&naive) {
                LocalResult::Single(value) => Some(value.timestamp_millis()),
                LocalResult::Ambiguous(earliest, _) => Some(earliest.timestamp_millis()),
                LocalResult::None => (1..=180).find_map(|step| {
                    let shifted = naive + chrono::Duration::minutes(step);
                    match tz.from_local_datetime(&shifted) {
                        LocalResult::Single(value) => Some(value.timestamp_millis()),
                        LocalResult::Ambiguous(earliest, _) => Some(earliest.timestamp_millis()),
                        LocalResult::None => None,
                    }
                }),
            }
        }
        LocalDay::System => {
            let local = Local.timestamp_millis_opt(now_ms).single()?;
            let naive = local.date_naive().and_hms_opt(hour, 0, 0)?;
            match Local.from_local_datetime(&naive) {
                LocalResult::Single(value) => Some(value.timestamp_millis()),
                LocalResult::Ambiguous(earliest, _) => Some(earliest.timestamp_millis()),
                LocalResult::None => (1..=180).find_map(|step| {
                    let shifted = naive + chrono::Duration::minutes(step);
                    match Local.from_local_datetime(&shifted) {
                        LocalResult::Single(value) => Some(value.timestamp_millis()),
                        LocalResult::Ambiguous(earliest, _) => Some(earliest.timestamp_millis()),
                        LocalResult::None => None,
                    }
                }),
            }
        }
    };
    instant.or_else(|| Some(zone.day_start_ms(now_ms) + dream_hour * 3_600_000))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;
    use eggui_store::{BeginRun, BotUsageCharge, MemoryCandidate, MemoryQuery, NewMemory, Store};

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

    fn consolidated(outcome: BotConsolidationOutcome) -> ConsolidationOutcome {
        match outcome {
            BotConsolidationOutcome::Consolidated(outcome) => outcome,
            other => panic!("expected consolidation to run, got {other:?}"),
        }
    }

    fn utc() -> LocalDay {
        LocalDay::Named("UTC".parse().unwrap())
    }

    fn utc_ms(year: i32, month: u32, day: u32, hour: u32) -> i64 {
        Utc.with_ymd_and_hms(year, month, day, hour, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis()
    }

    fn memory(
        scope: &str,
        folder_id: Option<&str>,
        title: &str,
        content: &str,
        entities: Vec<String>,
    ) -> NewMemory {
        NewMemory {
            scope: scope.into(),
            folder_id: folder_id.map(str::to_owned),
            kind: "fact".into(),
            title: title.into(),
            content: content.into(),
            retrieval_keys: None,
            confidence: Some(0.9),
            importance: Some(4),
            sensitivity: None,
            pinned: Some(false),
            origin: None,
            entities,
            source_conversation_id: None,
            source_message_id: None,
            source_run_id: None,
            source_label: None,
            source_excerpt: None,
            evidence_role: None,
        }
    }

    async fn enqueue_dream(state: &AppState, bot: &BotRecord) -> BotWakeRecord {
        let now = now_ms();
        let zone = LocalDay::for_state(state).await;
        let (start, end) = zone.day_bounds_ms(now);
        state
            .store
            .enqueue_bot_wake(
                bot.id.clone(),
                DREAM_TRIGGER.into(),
                DREAM_REASON.into(),
                now,
                start,
                end,
            )
            .await
            .unwrap()
    }

    async fn claim(state: &AppState, now: i64) -> BotWakeRecord {
        let zone = LocalDay::for_state(state).await;
        state
            .store
            .claim_due_bot_wake(now, zone.day_key(now), 2)
            .await
            .unwrap()
            .unwrap()
    }

    #[test]
    fn a_dream_is_due_at_the_floor_after_a_compaction_or_after_twelve_wakes() {
        let hour = 3;
        let before = utc_ms(2026, 11, 14, 2);
        let at = utc_ms(2026, 11, 14, 3);
        let after = utc_ms(2026, 11, 14, 4);
        // (a) The daily floor: nothing has dreamed, so the hour makes it due.
        assert!(!dream_due_at(before, hour, None, None, 0, utc()));
        assert!(dream_due_at(at, hour, None, None, 0, utc()));
        assert!(dream_due_at(after, hour, None, None, 0, utc()));
        // A dream after the floor clears the floor until the next day.
        assert!(!dream_due_at(after, hour, Some(at), None, 0, utc()));
        assert!(dream_due_at(
            utc_ms(2026, 11, 15, 3),
            hour,
            Some(at),
            None,
            0,
            utc()
        ));
        // An invalid stored hour is never due rather than silently midnight.
        assert!(!dream_due_at(after, 24, None, None, 0, utc()));

        // (b) A compaction newer than the last dream is due once the one-hour
        // interval allows it. The floor is already covered by the last dream,
        // so only the summary can make this instant due.
        let now = utc_ms(2026, 11, 14, 12);
        let within = now - 30 * 60 * 1000;
        let elapsed = now - DREAM_MIN_INTERVAL_MS;
        let compacted = now - 5 * 60 * 1000;
        assert!(
            !dream_due_at(now, hour, Some(within), Some(compacted), 0, utc()),
            "the one-hour interval holds a compaction dream back"
        );
        assert!(
            dream_due_at(now, hour, Some(elapsed), Some(compacted), 0, utc()),
            "a compaction newer than the last dream is due"
        );
        assert!(
            !dream_due_at(now, hour, Some(elapsed), Some(elapsed - 1), 0, utc()),
            "a summary older than the last dream is not a trigger"
        );

        // (c) Twelve completed wakes since the last dream are due, and the
        // interval bounds them like every other trigger.
        assert!(!dream_due_at(
            now,
            hour,
            Some(elapsed),
            None,
            DREAM_COMPLETED_WAKES - 1,
            utc()
        ));
        assert!(dream_due_at(
            now,
            hour,
            Some(elapsed),
            None,
            DREAM_COMPLETED_WAKES,
            utc()
        ));
        assert!(
            !dream_due_at(now, hour, Some(within), None, DREAM_COMPLETED_WAKES, utc()),
            "the interval also bounds the wake trigger"
        );
    }

    /// The bot's model binding, budget and timezone every scheduling test needs.
    async fn scheduled_bot(state: &AppState, name: &str) -> BotRecord {
        state
            .store
            .set_task_timezone(Some("UTC".into()))
            .await
            .unwrap();
        let bot = state.store.create_bot(Some(name.into())).await.unwrap();
        // The scheduler now pre-checks the provider connection, so
        // a test binding must name a real one.
        let connection = state
            .providers
            .create(eggui_integrations::catalog::ConnectionInput {
                name: format!("fixture-{name}"),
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
        bot
    }

    fn set_dream_schedule(state: &AppState, bot_id: &str, dream_hour: i64, last: Option<i64>) {
        let connection = rusqlite::Connection::open(state.store.path()).unwrap();
        connection
            .execute(
                "UPDATE bots SET dream_hour=?2,last_dream_at_ms=?3 WHERE id=?1",
                rusqlite::params![bot_id, dream_hour, last],
            )
            .unwrap();
    }

    /// One completed ordinary wake, so `count_bot_completed_wakes_since` sees
    /// a real finish rather than a hand-written row.
    async fn complete_one_wake(state: &AppState, bot: &BotRecord, now: i64) -> BotWakeRecord {
        let zone = LocalDay::for_state(state).await;
        let (start, end) = zone.day_bounds_ms(now);
        state
            .store
            .enqueue_bot_wake(
                bot.id.clone(),
                "timer".into(),
                "A completed ordinary wake.".into(),
                now,
                start,
                end,
            )
            .await
            .unwrap();
        let claimed = claim(state, now).await;
        state
            .store
            .finish_bot_wake(
                claimed.id,
                claimed.lease_token,
                "completed".into(),
                None,
                None,
                None,
                0,
                i64::MAX,
            )
            .await
            .unwrap()
            .wake
            .unwrap()
    }

    #[tokio::test]
    async fn the_pass_schedules_one_dream_at_the_floor_and_moves_the_clock_on_completion() {
        let (_directory, state) = test_state().await;
        let bot = scheduled_bot(&state, "Ada").await;
        let now = now_ms();
        let hour = Utc.timestamp_millis_opt(now).single().unwrap().hour();
        set_dream_schedule(&state, &bot.id, i64::from(hour), Some(now - 2 * 86_400_000));

        schedule_due(&state).await;
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(wakes.len(), 1);
        assert_eq!(wakes[0].trigger, DREAM_TRIGGER);
        assert_eq!(wakes[0].state, "queued");
        // The open wake is what keeps a second dream out of the same pass.
        schedule_due(&state).await;
        assert_eq!(
            state
                .store
                .list_bot_wakes(bot.id.clone(), 10)
                .await
                .unwrap()
                .len(),
            1
        );

        let claimed = claim(&state, now_ms()).await;
        let settled = state
            .store
            .finish_bot_wake(
                claimed.id,
                claimed.lease_token,
                "completed".into(),
                None,
                None,
                None,
                0,
                i64::MAX,
            )
            .await
            .unwrap()
            .wake
            .unwrap();
        on_wake_settled(&state, &settled).await;
        let refreshed = state.store.get_bot(bot.id.clone()).await.unwrap().unwrap();
        assert!(refreshed.last_dream_at_ms.is_some());
        // The floor is cleared for today, so the next pass is quiet.
        schedule_due(&state).await;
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
    async fn a_dream_waits_for_the_open_wake_slot_and_runs_on_the_next_pass() {
        let (_directory, state) = test_state().await;
        let bot = scheduled_bot(&state, "Ada").await;
        let now = now_ms();
        let hour = Utc.timestamp_millis_opt(now).single().unwrap().hour();
        set_dream_schedule(&state, &bot.id, i64::from(hour), Some(now - 2 * 86_400_000));
        let zone = LocalDay::for_state(&state).await;
        let (start, end) = zone.day_bounds_ms(now);
        state
            .store
            .enqueue_bot_wake(
                bot.id.clone(),
                "timer".into(),
                "A wake owns the open slot.".into(),
                now,
                start,
                end,
            )
            .await
            .unwrap();

        schedule_due(&state).await;
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(wakes.len(), 1);
        assert_eq!(wakes[0].trigger, "timer", "no dream while a wake is open");

        let claimed = claim(&state, now_ms()).await;
        state
            .store
            .finish_bot_wake(
                claimed.id,
                claimed.lease_token,
                "completed".into(),
                None,
                None,
                None,
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        // The floor trigger is still true because no dream completed.
        schedule_due(&state).await;
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(wakes.len(), 2);
        assert_eq!(wakes[0].trigger, DREAM_TRIGGER, "newest first");
        assert_eq!(wakes[0].state, "queued");
    }

    #[tokio::test]
    async fn a_dream_is_not_enqueued_for_a_bot_that_could_only_skip_it() {
        let (_directory, state) = test_state().await;
        let now = now_ms();
        let hour = Utc.timestamp_millis_opt(now).single().unwrap().hour();
        // No model binding: a wake could only be skipped with `no_model`, and
        // repeating it every five minutes would spend the wake cap and notify
        // the owner on each pass.
        let unbound = state
            .store
            .create_bot(Some("Unbound".into()))
            .await
            .unwrap();
        set_dream_schedule(
            &state,
            &unbound.id,
            i64::from(hour),
            Some(now - 2 * 86_400_000),
        );
        schedule_due(&state).await;
        assert!(
            state
                .store
                .list_bot_wakes(unbound.id.clone(), 10)
                .await
                .unwrap()
                .is_empty(),
            "a bot that cannot start a wake gets no dream"
        );

        // No allowance: a wake could only be skipped with `budget`.
        let spent = scheduled_bot(&state, "Spent").await;
        state
            .store
            .set_bot_budget(spent.id.clone(), Some(0), None)
            .await
            .unwrap();
        set_dream_schedule(
            &state,
            &spent.id,
            i64::from(hour),
            Some(now - 2 * 86_400_000),
        );
        schedule_due(&state).await;
        assert!(
            state
                .store
                .list_bot_wakes(spent.id.clone(), 10)
                .await
                .unwrap()
                .is_empty(),
            "a bot with no allowance gets no dream"
        );

        // A binding that points at a missing connection is not a wake either:
        // the dream would fail before writing anything, and enqueueing it would
        // spend the wake cap every five minutes.
        let dangling = state
            .store
            .create_bot(Some("Dangling".into()))
            .await
            .unwrap();
        state
            .store
            .set_bot_model_binding(
                dangling.id.clone(),
                "missing-connection".into(),
                "model".into(),
            )
            .await
            .unwrap();
        set_dream_schedule(
            &state,
            &dangling.id,
            i64::from(hour),
            Some(now - 2 * 86_400_000),
        );
        schedule_due(&state).await;
        assert!(
            state
                .store
                .list_bot_wakes(dangling.id.clone(), 10)
                .await
                .unwrap()
                .is_empty(),
            "an invalid connection gets no dream and spends no cap"
        );
    }

    #[tokio::test]
    async fn twelve_completed_wakes_make_a_dream_due_without_the_floor() {
        let (_directory, state) = test_state().await;
        let bot = scheduled_bot(&state, "Ada").await;
        let now = now_ms();
        let hour = Utc.timestamp_millis_opt(now).single().unwrap().hour();
        // The next local hour has not arrived, so today's floor cannot trigger.
        let next_hour = (hour + 1) % 24;
        set_dream_schedule(
            &state,
            &bot.id,
            i64::from(next_hour),
            Some(now - DREAM_MIN_INTERVAL_MS - 60_000),
        );
        for _ in 0..DREAM_COMPLETED_WAKES - 1 {
            complete_one_wake(&state, &bot, now).await;
        }
        schedule_due(&state).await;
        assert_eq!(
            state
                .store
                .list_bot_wakes(bot.id.clone(), 20)
                .await
                .unwrap()
                .len() as i64,
            DREAM_COMPLETED_WAKES - 1,
            "eleven completed wakes are not a trigger"
        );
        complete_one_wake(&state, &bot, now).await;
        schedule_due(&state).await;
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 20)
            .await
            .unwrap();
        assert_eq!(wakes.len() as i64, DREAM_COMPLETED_WAKES + 1);
        assert_eq!(wakes[0].trigger, DREAM_TRIGGER);
        assert_eq!(wakes[0].state, "queued");
    }

    #[tokio::test]
    async fn a_completed_dream_runs_cold_maintenance_after_consolidation() {
        let (_directory, state) = test_state().await;
        let bot = scheduled_bot(&state, "Ada").await;
        state.store.set_memory_cold_after_days(1).await.unwrap();
        let stale = state
            .store
            .create_memory(memory(
                "global",
                None,
                "Aged maintenance candidate",
                "This unedited fact is old enough for cold maintenance.",
                Vec::new(),
            ))
            .await
            .unwrap();
        let connection = rusqlite::Connection::open(state.store.path()).unwrap();
        connection
            .execute(
                "UPDATE memories SET updated_at_ms=1,last_cited_at_ms=NULL,status='active',cold_at_ms=NULL,pinned=0,kind='fact',sensitivity='normal',user_edited=0 WHERE id=?1",
                [&stale.id],
            )
            .unwrap();
        drop(connection);

        let wake = enqueue_dream(&state, &bot).await;
        let claimed = claim(&state, now_ms()).await;
        let completed = state
            .store
            .finish_bot_wake(
                wake.id.clone(),
                claimed.lease_token,
                "completed".into(),
                None,
                None,
                None,
                0,
                i64::MAX,
            )
            .await
            .unwrap()
            .wake
            .unwrap();
        on_wake_settled(&state, &completed).await;

        let refreshed = state.store.memory_item(stale.id).await.unwrap().unwrap();
        assert!(refreshed.cold_at_ms.is_some());
        assert_eq!(
            state
                .store
                .memory_health("global".into(), None)
                .await
                .unwrap()
                .last_maintenance
                .unwrap()
                .kind,
            "cold"
        );
    }

    #[tokio::test]
    async fn a_failed_dream_leaves_the_clock_and_continuity_untouched() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Ada".into())).await.unwrap();
        state
            .store
            .set_bot_model_binding(bot.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        state
            .store
            .set_bot_continuity(bot.id.clone(), "KEEP-THIS".into(), false)
            .await
            .unwrap();
        let wake = enqueue_dream(&state, &bot).await;
        let claimed = claim(&state, now_ms()).await;
        assert_eq!(claimed.id, wake.id);
        let failed = state
            .store
            .finish_bot_wake(
                wake.id.clone(),
                claimed.lease_token,
                "failed".into(),
                None,
                Some("provider_failed".into()),
                Some("The provider refused.".into()),
                0,
                i64::MAX,
            )
            .await
            .unwrap()
            .wake
            .unwrap();
        on_wake_settled(&state, &failed).await;
        let refreshed = state.store.get_bot(bot.id.clone()).await.unwrap().unwrap();
        assert_eq!(refreshed.last_dream_at_ms, None);
        let memory = state
            .store
            .bot_memory_state(bot.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(memory.continuity.as_deref(), Some("KEEP-THIS"));
        assert_eq!(memory.continuity_version, 1);
    }

    #[tokio::test]
    async fn a_contradiction_supersedes_with_evidence_and_keeps_the_old_row() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Ada".into())).await.unwrap();
        let old = state
            .store
            .create_memory(memory(
                "project",
                Some(&bot.folder_id),
                "Garden opening",
                "The garden opens at eight in the morning.",
                vec!["garden".into()],
            ))
            .await
            .unwrap();
        let outcome = state
            .store
            .apply_memory_candidates(
                "project".into(),
                Some(bot.folder_id.clone()),
                vec![MemoryCandidate {
                    memory: NewMemory {
                        source_excerpt: Some(
                            "Owner: the garden now opens at nine, not eight.".into(),
                        ),
                        evidence_role: Some("owner".into()),
                        ..memory(
                            "project",
                            Some(&bot.folder_id),
                            "Garden opening",
                            "The garden now opens at nine in the morning.",
                            vec!["garden".into()],
                        )
                    },
                    supersede_id: Some(old.id.clone()),
                }],
            )
            .await
            .unwrap();
        assert_eq!(outcome.superseded, vec![old.id.clone()]);
        let items = state
            .store
            .list_memories(MemoryQuery::default())
            .await
            .unwrap();
        let old_row = items.iter().find(|item| item.id == old.id).unwrap();
        let new_row = items
            .iter()
            .find(|item| item.title == "Garden opening" && item.id != old.id);
        let new_row = new_row.expect("the replacement row exists");
        assert_eq!(old_row.status, "superseded", "the older fact is kept");
        assert_eq!(old_row.superseded_by.as_deref(), Some(new_row.id.as_str()));
        assert!(old_row.valid_to_ms.is_some());
        assert_eq!(
            new_row.source_excerpt.as_deref(),
            Some("Owner: the garden now opens at nine, not eight.")
        );
        assert_eq!(new_row.evidence_role, "owner");
        let reason = state
            .store
            .list_memories_with_reasons(MemoryQuery::default())
            .await
            .unwrap()
            .into_iter()
            .find(|entry| entry.memory.id == old.id)
            .unwrap()
            .superseded_reason;
        assert_eq!(reason.as_deref(), Some("contradicted"));
    }

    #[tokio::test]
    async fn duplicate_facts_consolidate_once_and_the_second_pass_is_idempotent() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Ada".into())).await.unwrap();
        let shared = "garden opens early morning visitors tours flowers planting watering pruning harvesting seeding compost greenhouse orchard benches pathways lighting security parking";
        let left = state
            .store
            .create_memory(NewMemory {
                confidence: Some(0.92),
                entities: vec!["garden".into()],
                ..memory(
                    "project",
                    Some(&bot.folder_id),
                    "Garden notes",
                    &format!("{shared} weekday"),
                    Vec::new(),
                )
            })
            .await
            .unwrap();
        let right = state
            .store
            .create_memory(NewMemory {
                confidence: Some(0.80),
                entities: vec!["garden".into()],
                ..memory(
                    "project",
                    Some(&bot.folder_id),
                    "Garden notes",
                    &format!("{shared} weekend"),
                    Vec::new(),
                )
            })
            .await
            .unwrap();
        let first = consolidated(consolidate_bot_memory(&state, &bot).await);
        assert_eq!(first.groups, 1);
        assert_eq!(first.superseded, vec![right.id.clone()]);
        let second = consolidated(consolidate_bot_memory(&state, &bot).await);
        assert_eq!(second.superseded, Vec::<String>::new());
        let items = state
            .store
            .list_memories(MemoryQuery::default())
            .await
            .unwrap();
        assert_eq!(
            items.iter().filter(|item| item.status == "active").count(),
            1
        );
        assert_eq!(
            items.iter().find(|item| item.id == left.id).unwrap().status,
            "active"
        );
        assert_eq!(
            items
                .iter()
                .find(|item| item.id == right.id)
                .unwrap()
                .status,
            "superseded"
        );
    }

    #[tokio::test]
    async fn dream_consolidation_distinguishes_skips_success_and_store_failure() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Ada".into())).await.unwrap();

        state.store.set_memory_enabled(false).await.unwrap();
        assert_eq!(
            consolidate_bot_memory(&state, &bot).await,
            BotConsolidationOutcome::Skipped("memory_paused")
        );
        state.store.set_memory_enabled(true).await.unwrap();

        state
            .store
            .patch_conversation(
                bot.conversation_id.clone(),
                None,
                None,
                None,
                Some(false),
                None,
                None,
            )
            .await
            .unwrap();
        assert_eq!(
            consolidate_bot_memory(&state, &bot).await,
            BotConsolidationOutcome::Skipped("conversation_incognito")
        );
        state
            .store
            .patch_conversation(
                bot.conversation_id.clone(),
                None,
                None,
                None,
                Some(true),
                None,
                None,
            )
            .await
            .unwrap();

        state
            .store
            .set_folder_memory_mode(bot.folder_id.clone(), "off".into())
            .await
            .unwrap();
        assert_eq!(
            consolidate_bot_memory(&state, &bot).await,
            BotConsolidationOutcome::Skipped("folder_memory_off")
        );
        state
            .store
            .set_folder_memory_mode(bot.folder_id.clone(), "inherit_global".into())
            .await
            .unwrap();

        assert!(matches!(
            consolidate_bot_memory(&state, &bot).await,
            BotConsolidationOutcome::Consolidated(_)
        ));

        let connection = rusqlite::Connection::open(state.store.path()).unwrap();
        connection
            .busy_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        connection
            .execute("DROP TABLE memory_maintenance_runs", [])
            .unwrap();
        let failed = consolidate_bot_memory(&state, &bot).await;
        assert_eq!(
            failed,
            BotConsolidationOutcome::Failed("consolidation_failed")
        );
        assert!(
            !format!("{failed:?}").contains("no such table"),
            "failure carries a safe class, not raw store text"
        );
    }

    #[tokio::test]
    async fn the_per_dream_cap_is_min_of_remaining_and_the_bot_cap() {
        let (_directory, state) = test_state().await;
        state
            .store
            .set_task_timezone(Some("UTC".into()))
            .await
            .unwrap();
        let bot = state.store.create_bot(Some("Ada".into())).await.unwrap();
        state
            .store
            .set_bot_budget(bot.id.clone(), Some(1_000_000), None)
            .await
            .unwrap();
        let zone = LocalDay::for_state(&state).await;
        let now = now_ms();
        let day = zone.day_key(now);
        state
            .store
            .charge_bot_call(
                bot.id.clone(),
                "run-dream".into(),
                eggui_store::BotWorkSource::Run,
                1,
                day.clone(),
                BotUsageCharge {
                    input_tokens: 60,
                    output_tokens: 40,
                    cached_tokens: 0,
                    source: eggui_store::BotUsageSource::Provider,
                },
            )
            .await
            .unwrap();
        assert!(
            run_cap_exhausted(&state, &bot, "run-dream", 100).await,
            "100 charged at a 100 cap"
        );
        assert!(
            !run_cap_exhausted(&state, &bot, "run-dream", 101).await,
            "one more token is still allowed"
        );
        assert!(!run_cap_exhausted(&state, &bot, "run-other", 100).await);
        // The daily remaining is the other half of `min`.
        state
            .store
            .set_bot_budget(bot.id.clone(), Some(120), None)
            .await
            .unwrap();
        assert!(
            run_cap_exhausted(&state, &bot, "run-dream", 1_000).await,
            "100 charged leaves 20 today; the run cap becomes 20"
        );
    }

    #[tokio::test]
    async fn a_failed_dream_backs_off_and_pauses_with_one_notice_until_rebound() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Ada".into())).await.unwrap();
        state
            .store
            .set_bot_model_binding(bot.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        // A wake may only name a real run, so one fixture run carries every
        // failed attempt. It lives in its own conversation: an active run in the
        // bot conversation would block the wake claim itself.
        let scratch = state.store.create_conversation().await.unwrap();
        let started = state
            .store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id: scratch.id.clone(),
                user_content: "A dream attempt.".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        let run_id = started.run.id.clone();
        let schedule = [5i64, 15, 60, 360];
        for (index, minutes) in schedule.iter().enumerate() {
            let wake = enqueue_dream(&state, &bot).await;
            let claimed = claim(&state, now_ms()).await;
            assert_eq!(claimed.id, wake.id);
            let settled = state
                .store
                .finish_bot_wake(
                    wake.id,
                    claimed.lease_token,
                    "failed".into(),
                    Some(run_id.clone()),
                    Some("invalid_connection".into()),
                    Some("The provider refused.".into()),
                    0,
                    i64::MAX,
                )
                .await
                .unwrap()
                .wake
                .unwrap();
            let refreshed = state.store.get_bot(bot.id.clone()).await.unwrap().unwrap();
            assert_eq!(refreshed.dream_consecutive_failures, index as i64 + 1);
            let until = refreshed.dream_paused_until_ms.expect("a backoff instant");
            assert_eq!(
                until,
                settled.finished_at_ms.unwrap() + minutes * 60_000,
                "the {index}th failure waits {minutes} minutes"
            );
            assert!(
                refreshed.dream_notice_at_ms.is_none(),
                "no notice before five"
            );
            on_wake_settled(&state, &settled).await;
        }
        // The fifth failure pauses dreaming instead of scheduling another, and
        // writes exactly one owner notice.
        let wake = enqueue_dream(&state, &bot).await;
        let claimed = claim(&state, now_ms()).await;
        let settled = state
            .store
            .finish_bot_wake(
                wake.id,
                claimed.lease_token,
                "failed".into(),
                Some(run_id),
                Some("invalid_connection".into()),
                Some("The provider refused.".into()),
                0,
                i64::MAX,
            )
            .await
            .unwrap()
            .wake
            .unwrap();
        on_wake_settled(&state, &settled).await;
        let paused = state.store.get_bot(bot.id.clone()).await.unwrap().unwrap();
        assert_eq!(paused.dream_consecutive_failures, 5);
        assert_eq!(
            paused.dream_paused_until_ms, None,
            "a pause is not an instant"
        );
        assert_eq!(paused.dream_notice_at_ms, settled.finished_at_ms);
        let notifications = state.store.list_notifications(10, 0).await.unwrap();
        assert_eq!(notifications.len(), 1, "exactly one notice");
        assert!(notifications[0].title.contains("paused"));
        // Re-reporting the same settle cannot repeat the notice.
        on_wake_settled(&state, &settled).await;
        assert_eq!(
            state.store.list_notifications(10, 0).await.unwrap().len(),
            1
        );
        // A new model binding is the documented resume path.
        state
            .store
            .set_bot_model_binding(bot.id.clone(), "connection".into(), "other-model".into())
            .await
            .unwrap();
        let resumed = state.store.get_bot(bot.id).await.unwrap().unwrap();
        assert_eq!(resumed.dream_consecutive_failures, 0);
        assert!(resumed.dream_paused_until_ms.is_none());
        assert!(resumed.dream_notice_at_ms.is_none());
    }
}
