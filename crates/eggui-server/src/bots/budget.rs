//! Bot token accounting and local-day budget helpers.
//!
//! Budgets charge input plus output tokens (not cached tokens) and use the
//! owner's local timezone. Temporary increases expire at the next local midnight.

use chrono::{Duration as ChronoDuration, Local, LocalResult, TimeZone, Utc};
use chrono_tz::Tz;

use eggui_store::{BotBudget, BotRecord, BotUsageCharge, NewNotification, StoreError};

use crate::{AppState, now_ms};

pub(crate) const MAX_BOT_TOKEN_BUDGET: i64 = eggui_store::MAX_BOT_TOKEN_BUDGET;

/// One local-calendar zone. A configured owner timezone is used verbatim; an
/// installation that never chose one falls back to the system zone, never UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LocalDay {
    Named(Tz),
    System,
}

impl LocalDay {
    /// The scheduler's owner timezone setting, parsed with its own parser. The
    /// bot budget and a scheduled task therefore agree on what "today" means.
    pub(crate) async fn for_state(state: &AppState) -> Self {
        let name = crate::scheduled_tasks::default_timezone(state).await;
        Self::from_timezone_name(name.as_deref())
    }

    /// The same zone `for_state` reads, from the store alone, so a background
    /// worker that holds no `AppState` charges on the same local day as the
    /// dispatch loop.
    pub(crate) async fn for_store(store: &eggui_store::Store) -> Self {
        let name = store.task_timezone().await.ok().flatten();
        Self::from_timezone_name(name.as_deref())
    }

    pub(crate) fn from_timezone_name(name: Option<&str>) -> Self {
        name.and_then(crate::schedule::parse_timezone)
            .map(Self::Named)
            .unwrap_or(Self::System)
    }

    /// `YYYY-MM-DD` in this zone.
    pub(crate) fn day_key(self, instant_ms: i64) -> String {
        match self {
            Self::Named(zone) => utc_at(instant_ms)
                .with_timezone(&zone)
                .format("%Y-%m-%d")
                .to_string(),
            Self::System => local_at(instant_ms).format("%Y-%m-%d").to_string(),
        }
    }

    /// The first instant of the next local day. DST gaps and folds follow the
    /// scheduler's policy: the earliest occurrence, and the first valid instant
    /// after a spring-forward gap.
    pub(crate) fn next_midnight_ms(self, instant_ms: i64) -> i64 {
        match self {
            Self::Named(zone) => {
                let local = utc_at(instant_ms).with_timezone(&zone);
                next_midnight_named(zone, local.date_naive())
                    .unwrap_or_else(|| fallback_midnight(instant_ms))
            }
            Self::System => {
                let local = local_at(instant_ms);
                next_midnight_system(local.date_naive())
                    .unwrap_or_else(|| fallback_midnight(instant_ms))
            }
        }
    }

    /// The first instant of the local day that contains `instant_ms`. The wake
    /// daily cap counts wakes created inside these bounds, so a DST day is a
    /// real local day rather than a fixed 24 hours.
    pub(crate) fn day_start_ms(self, instant_ms: i64) -> i64 {
        match self {
            Self::Named(zone) => {
                let local = utc_at(instant_ms).with_timezone(&zone);
                midnight_named(zone, local.date_naive())
                    .unwrap_or_else(|| fallback_day_start(instant_ms))
            }
            Self::System => {
                let local = local_at(instant_ms);
                midnight_system(local.date_naive())
                    .unwrap_or_else(|| fallback_day_start(instant_ms))
            }
        }
    }

    /// `(start, end)` of the local day containing `instant_ms`. The end is the
    /// next local midnight, so it is exclusive.
    pub(crate) fn day_bounds_ms(self, instant_ms: i64) -> (i64, i64) {
        (
            self.day_start_ms(instant_ms),
            self.next_midnight_ms(instant_ms),
        )
    }
}

fn utc_at(instant_ms: i64) -> chrono::DateTime<Utc> {
    Utc.timestamp_millis_opt(instant_ms)
        .single()
        .unwrap_or_else(|| Utc.timestamp_millis_opt(0).single().expect("epoch"))
}

fn local_at(instant_ms: i64) -> chrono::DateTime<Local> {
    Local
        .timestamp_millis_opt(instant_ms)
        .single()
        .unwrap_or_else(|| Local.timestamp_millis_opt(0).single().expect("epoch"))
}

fn fallback_midnight(instant_ms: i64) -> i64 {
    instant_ms.saturating_add(86_400_000)
}

fn fallback_day_start(instant_ms: i64) -> i64 {
    instant_ms - instant_ms.rem_euclid(86_400_000)
}

fn next_midnight_named(zone: Tz, date: chrono::NaiveDate) -> Option<i64> {
    midnight_named(zone, date.succ_opt()?)
}

fn midnight_named(zone: Tz, date: chrono::NaiveDate) -> Option<i64> {
    let midnight = date.and_hms_opt(0, 0, 0)?;
    match zone.from_local_datetime(&midnight) {
        LocalResult::Single(value) => Some(value.timestamp_millis()),
        LocalResult::Ambiguous(earliest, _) => Some(earliest.timestamp_millis()),
        LocalResult::None => probe_named(zone, midnight),
    }
}

/// A spring-forward transition can erase local midnight (for example in
/// Santiago); probe minute by minute, bounded like the scheduler's resolver.
fn probe_named(zone: Tz, midnight: chrono::NaiveDateTime) -> Option<i64> {
    for step in 1..=180 {
        let shifted = midnight + ChronoDuration::minutes(step);
        match zone.from_local_datetime(&shifted) {
            LocalResult::Single(value) => return Some(value.timestamp_millis()),
            LocalResult::Ambiguous(earliest, _) => return Some(earliest.timestamp_millis()),
            LocalResult::None => {}
        }
    }
    None
}

fn next_midnight_system(date: chrono::NaiveDate) -> Option<i64> {
    midnight_system(date.succ_opt()?)
}

fn midnight_system(date: chrono::NaiveDate) -> Option<i64> {
    let midnight = date.and_hms_opt(0, 0, 0)?;
    match Local.from_local_datetime(&midnight) {
        LocalResult::Single(value) => Some(value.timestamp_millis()),
        LocalResult::Ambiguous(earliest, _) => Some(earliest.timestamp_millis()),
        LocalResult::None => {
            for step in 1..=180 {
                let shifted = midnight + ChronoDuration::minutes(step);
                match Local.from_local_datetime(&shifted) {
                    LocalResult::Single(value) => return Some(value.timestamp_millis()),
                    LocalResult::Ambiguous(earliest, _) => {
                        return Some(earliest.timestamp_millis());
                    }
                    LocalResult::None => {}
                }
            }
            None
        }
    }
}

/// Validate the owner-facing budget range. The message is the store's fixed
/// sentence so the route and the store never disagree.
pub(crate) fn validate_bot_budget(value: i64) -> Result<i64, String> {
    if (0..=MAX_BOT_TOKEN_BUDGET).contains(&value) {
        Ok(value)
    } else {
        Err(eggui_store::BOT_BUDGET_INVALID.to_owned())
    }
}

/// Everything a bot run needs to charge and pause: the bot, its conversation
/// for the pause notification, and the local day it is spending.
#[derive(Debug, Clone)]
pub(crate) struct BotChargeContext {
    pub bot_id: String,
    pub conversation_id: String,
    pub zone: LocalDay,
}

impl BotChargeContext {
    pub(crate) async fn for_bot(state: &AppState, bot: &BotRecord) -> Self {
        Self {
            bot_id: bot.id.clone(),
            conversation_id: bot.conversation_id.clone(),
            zone: LocalDay::for_state(state).await,
        }
    }

    pub(crate) fn day(&self, now: i64) -> String {
        self.zone.day_key(now)
    }
}

/// Charge one durable `Usage` event. The run-event sequence is the call index:
/// it is unique within the run and known at both charge and reconcile time, so
/// a replay or a restart cannot double-charge a call. The event's own counters
/// decide the source: a call whose provider reported nothing is recorded with
/// zero tokens and `usage_source = 'none'`, never estimated.
pub(crate) async fn charge_usage_event(
    state: &AppState,
    bot_id: &str,
    zone: LocalDay,
    run_id: &str,
    call_index: u64,
    usage: BotUsageCharge,
) {
    let Ok(call_index) = i64::try_from(call_index) else {
        tracing::warn!(run_id = %run_id, "a bot usage event could not be indexed");
        return;
    };
    if call_index <= 0 {
        return;
    }
    let day = zone.day_key(now_ms());
    match state
        .store
        .charge_bot_call(
            bot_id.to_owned(),
            run_id.to_owned(),
            eggui_store::BotWorkSource::Run,
            call_index,
            day,
            usage,
        )
        .await
    {
        // A new charge moves `usage_today` or `unmetered_today`, so
        // the sidebar row and the Settings budget block refresh as it lands.
        Ok(true) => state.workspace_notify.notify_waiters(),
        Ok(false) => {}
        Err(error) => {
            tracing::warn!(run_id = %run_id, error = %error.0, "a bot usage charge was not recorded");
        }
    }
}

/// The handle a subcall surface (deep research, the search worker)
/// uses to put one provider call on the owning bot's ledger.
///
/// The sink appends a `Usage` event to the bot run's durable log through the
/// same append path the dispatch loop uses, then charges that event's sequence.
/// The run-event sequence is therefore the charge key, exactly as it is for the
/// main loop, and a subcall can never collide with another: the append path
/// assigns the next sequence under the run's append lock.
///
/// For a run that does not belong to a bot the sink is a no-op, so an ordinary
/// chat is unchanged.
#[derive(Debug, Clone)]
pub(crate) struct BotUsageSink {
    run: Option<BotUsageSinkRun>,
}

#[derive(Debug, Clone)]
struct BotUsageSinkRun {
    bot_id: String,
    run_id: String,
}

impl BotUsageSink {
    /// A sink that records nothing.
    pub(crate) fn disabled() -> Self {
        Self { run: None }
    }

    /// The sink for one run: enabled only when the run's conversation belongs
    /// to a bot.
    pub(crate) fn for_run(bot_id: Option<&str>, run_id: &str) -> Self {
        match bot_id {
            Some(bot_id) if !bot_id.is_empty() => Self {
                run: Some(BotUsageSinkRun {
                    bot_id: bot_id.to_owned(),
                    run_id: run_id.to_owned(),
                }),
            },
            _ => Self::disabled(),
        }
    }

    /// Record one provider call the bot's behalf. `None` on both counters is a
    /// provider that reported no usage: the call is still recorded, with zero
    /// tokens and `usage_source = 'none'`. Nothing is recorded for a
    /// non-bot run.
    pub(crate) async fn record(
        &self,
        state: &AppState,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
    ) {
        let Some(run) = self.run.as_ref() else {
            return;
        };
        let Ok(call_index) =
            crate::append_usage_event(state, &run.run_id, input_tokens, output_tokens).await
        else {
            tracing::warn!(
                run_id = %run.run_id,
                "a bot subcall usage event could not be appended"
            );
            return;
        };
        let usage = BotUsageCharge::reported(input_tokens, output_tokens, None);
        let zone = LocalDay::for_state(state).await;
        charge_usage_event(state, &run.bot_id, zone, &run.run_id, call_index, usage).await;
    }
}

/// Recover charges a crash lost after the durable Usage event but before the
/// charge row. Returns how many charges were recovered.
pub(crate) async fn reconcile_bot_charges(state: &AppState, run_id: &str) -> u32 {
    let zone = LocalDay::for_state(state).await;
    reconcile_run_with_zone(state, run_id, zone).await
}

/// Startup/maintenance variant: every run that still has an uncharged Usage
/// event, so a crash between the append and the charge is repaired even when
/// the run is never dispatched again.
pub(crate) async fn reconcile_all_bot_charges(state: &AppState) -> u32 {
    let zone = LocalDay::for_state(state).await;
    let Ok(runs) = state.store.runs_with_uncharged_bot_usage().await else {
        return 0;
    };
    let mut recovered = 0;
    for run_id in runs {
        recovered += reconcile_run_with_zone(state, &run_id, zone).await;
    }
    recovered
}

async fn reconcile_run_with_zone(state: &AppState, run_id: &str, zone: LocalDay) -> u32 {
    let Ok(events) = state.store.uncharged_bot_usage(run_id.to_owned()).await else {
        return 0;
    };
    let mut recovered = 0;
    for event in events {
        let day = zone.day_key(event.created_at_ms);
        // The durable event's provenance is recovered with its counters, so a
        // `none` event is recorded as unmetered and never turned into a token
        // charge. An existing charge row is never touched at all: the scan
        // only returns calls without a row.
        let usage = BotUsageCharge {
            input_tokens: event.input_tokens,
            output_tokens: event.output_tokens,
            cached_tokens: 0,
            source: event.source,
        };
        if state
            .store
            .charge_bot_call(
                event.bot_id,
                event.run_id,
                eggui_store::BotWorkSource::Run,
                event.call_index,
                day,
                usage,
            )
            .await
            .unwrap_or(false)
        {
            recovered += 1;
        }
    }
    recovered
}

/// Whether the bot has room for another provider call today.
///
/// Fails closed: a missing budget row or a ledger read error counts as
/// exhausted so a bot-owned run cannot spend past an unreadable budget.
pub(crate) async fn budget_exhausted(
    state: &AppState,
    context: &BotChargeContext,
    now: i64,
) -> bool {
    let day = context.day(now);
    match state
        .store
        .bot_budget(context.bot_id.clone(), day.clone(), now)
        .await
    {
        Ok(Some(budget)) => budget.remaining_today <= 0,
        Ok(None) => {
            tracing::warn!(
                bot_id = %context.bot_id,
                day = %day,
                "bot budget row is missing; treating the budget as exhausted"
            );
            true
        }
        Err(error) => {
            tracing::error!(
                bot_id = %context.bot_id,
                day = %day,
                error = %error.0,
                "bot budget lookup failed; treating the budget as exhausted"
            );
            true
        }
    }
}

/// The system pause: set the flag and tell the owner once per local day why the
/// bot stopped. The run terminal event is appended by the caller, so a run
/// always ends with exactly one outcome.
pub(crate) async fn pause_for_budget(
    state: &AppState,
    context: &BotChargeContext,
    run_id: Option<String>,
    now: i64,
) {
    let day = context.day(now);
    let _ = state
        .store
        .set_bot_budget_paused(context.bot_id.clone(), true)
        .await;
    let _ = state
        .store
        .create_notification(NewNotification {
            kind: "system".into(),
            task_id: None,
            task_run_id: None,
            conversation_id: Some(context.conversation_id.clone()),
            run_id,
            title: "Bot paused for budget".into(),
            body: "This bot has used its daily token budget, so it paused. Raise the budget or add a temporary increase to let it continue.".into(),
            source_url: None,
            dedupe_key: Some(format!(
                "bot-budget-paused:{}:{day}",
                context.bot_id
            )),
        })
        .await;
    state.workspace_notify.notify_waiters();
}

/// Return a budget-paused active bot to work when allowance is available. The
/// maintenance tick and the two owner budget routes call this; retired and
/// owner-paused bots are never offered by the store query.
pub(crate) async fn resume_if_budget_available(state: &AppState, bot: &BotRecord) -> bool {
    if !bot.budget_paused {
        return false;
    }
    let zone = LocalDay::for_state(state).await;
    let now = now_ms();
    let day = zone.day_key(now);
    let Ok(Some(budget)) = state
        .store
        .bot_budget(bot.id.clone(), day.clone(), now)
        .await
    else {
        return false;
    };
    if budget.remaining_today <= 0 {
        return false;
    }
    if !state
        .store
        .set_bot_budget_paused(bot.id.clone(), false)
        .await
        .unwrap_or(false)
    {
        return false;
    }
    notify_budget_resumed(state, bot, &day).await;
    // A bot that was paused for budget continues where it left off.
    // The enqueue coalesces into any open wake and never starts a run here.
    super::wakes::enqueue_after_resume(state, bot).await;
    state.workspace_notify.notify_waiters();
    true
}

/// Maintenance entry point: every active, system-paused bot whose local day
/// still has room starts again. No wake is added here; the wake loop owns those.
pub(crate) async fn auto_resume_budget_paused(state: &AppState) {
    let Ok(bots) = state.store.budget_paused_bots().await else {
        return;
    };
    for bot in bots {
        resume_if_budget_available(state, &bot).await;
    }
}

async fn notify_budget_resumed(state: &AppState, bot: &BotRecord, day: &str) {
    let _ = state
        .store
        .create_notification(NewNotification {
            kind: "system".into(),
            task_id: None,
            task_run_id: None,
            conversation_id: Some(bot.conversation_id.clone()),
            run_id: None,
            title: "Budget available again".into(),
            body: "This bot can continue: its daily token budget has room again.".into(),
            source_url: None,
            dedupe_key: Some(format!("bot-budget-resumed:{}:{day}", bot.id)),
        })
        .await;
}

/// The budget numbers for one bot on the owner's current local day, preserving
/// store errors so a fail-closed gate can refuse rather than allow.
pub(crate) async fn current_budget_result(
    state: &AppState,
    bot_id: &str,
    now: i64,
) -> Result<Option<BotBudget>, StoreError> {
    let zone = LocalDay::for_state(state).await;
    let day = zone.day_key(now);
    state.store.bot_budget(bot_id.to_owned(), day, now).await
}

/// The budget numbers for one bot on the owner's current local day. Used by the
/// HTTP layer to fill `BotRecord`'s computed fields.
pub(crate) async fn current_budget(state: &AppState, bot_id: &str, now: i64) -> Option<BotBudget> {
    current_budget_result(state, bot_id, now)
        .await
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_york() -> LocalDay {
        LocalDay::Named("America/New_York".parse().unwrap())
    }

    fn utc_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
        Utc.with_ymd_and_hms(year, month, day, hour, minute, 0)
            .single()
            .unwrap()
            .timestamp_millis()
    }

    #[test]
    fn day_key_follows_the_configured_local_zone_not_utc() {
        let zone = new_york();
        // 2026-11-14 03:30 UTC is still 2026-11-13 22:30 in New York.
        let instant = utc_ms(2026, 11, 14, 3, 30);
        assert_eq!(zone.day_key(instant), "2026-11-13");
        // One hour later it is still the 13th; two hours later the local date
        // has rolled over (05:30 UTC = 00:30 EST on the 14th).
        assert_eq!(zone.day_key(instant + 3_600_000), "2026-11-13");
        assert_eq!(zone.day_key(instant + 7_200_000), "2026-11-14");
    }

    #[test]
    fn next_midnight_is_the_local_boundary_and_expires_exactly_there() {
        let zone = new_york();
        // 2026-11-13 23:30 EST.
        let instant = utc_ms(2026, 11, 14, 4, 30);
        let midnight = zone.next_midnight_ms(instant);
        assert_eq!(midnight, utc_ms(2026, 11, 14, 5, 0));
        assert_eq!(zone.day_key(midnight), "2026-11-14");
        assert!(midnight > instant);
        // The instant immediately before the boundary is still the old day.
        assert_eq!(zone.day_key(midnight - 1), "2026-11-13");
        // At exactly midnight the next local day begins.
        assert_eq!(zone.next_midnight_ms(midnight), utc_ms(2026, 11, 15, 5, 0));
    }

    #[test]
    fn next_midnight_respects_a_dst_offset_change() {
        let zone = new_york();
        // 2026-03-08 00:30 EST; the next midnight is EDT (UTC-4).
        let instant = utc_ms(2026, 3, 8, 5, 30);
        let midnight = zone.next_midnight_ms(instant);
        assert_eq!(midnight, utc_ms(2026, 3, 9, 4, 0));
        assert_eq!(zone.day_key(instant), "2026-03-08");
        assert_eq!(zone.day_key(midnight), "2026-03-09");
    }

    #[test]
    fn budget_validation_refuses_out_of_range_values() {
        assert_eq!(validate_bot_budget(0).unwrap(), 0);
        assert_eq!(
            validate_bot_budget(MAX_BOT_TOKEN_BUDGET).unwrap(),
            MAX_BOT_TOKEN_BUDGET
        );
        assert_eq!(
            validate_bot_budget(-1).unwrap_err(),
            eggui_store::BOT_BUDGET_INVALID
        );
        assert_eq!(
            validate_bot_budget(MAX_BOT_TOKEN_BUDGET + 1).unwrap_err(),
            eggui_store::BOT_BUDGET_INVALID
        );
    }

    #[test]
    fn an_unset_timezone_falls_back_to_the_system_zone() {
        assert_eq!(LocalDay::from_timezone_name(None), LocalDay::System);
        assert_eq!(
            LocalDay::from_timezone_name(Some("not a zone")),
            LocalDay::System
        );
        assert!(matches!(
            LocalDay::from_timezone_name(Some("America/New_York")),
            LocalDay::Named(_)
        ));
    }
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

    #[tokio::test]
    async fn auto_resume_clears_only_active_system_paused_bots_and_notifies_once() {
        let (_directory, state) = test_state().await;
        state
            .store
            .set_task_timezone(Some("America/New_York".into()))
            .await
            .unwrap();
        let active = state.store.create_bot(Some("Alpha".into())).await.unwrap();
        let paused = state.store.create_bot(Some("Beta".into())).await.unwrap();
        let retired = state.store.create_bot(Some("Gamma".into())).await.unwrap();
        for bot in [&active, &paused, &retired] {
            state
                .store
                .set_bot_budget_paused(bot.id.clone(), true)
                .await
                .unwrap();
        }
        state
            .store
            .pause_bot(paused.id.clone(), None)
            .await
            .unwrap();
        state.store.retire_bot(retired.id.clone()).await.unwrap();

        auto_resume_budget_paused(&state).await;
        assert!(
            !state
                .store
                .get_bot(active.id.clone())
                .await
                .unwrap()
                .unwrap()
                .budget_paused
        );
        assert!(
            state
                .store
                .get_bot(paused.id.clone())
                .await
                .unwrap()
                .unwrap()
                .budget_paused,
            "an owner-paused bot is never auto-resumed"
        );
        assert!(
            state
                .store
                .get_bot(retired.id.clone())
                .await
                .unwrap()
                .unwrap()
                .budget_paused,
            "a retired bot is never auto-resumed"
        );
        let notifications = state.store.list_notifications(10, 0).await.unwrap();
        assert_eq!(notifications.len(), 1);
        assert_eq!(notifications[0].title, "Budget available again");
        assert_eq!(
            notifications[0].conversation_id.as_deref(),
            Some(active.conversation_id.as_str())
        );

        // Repeating the maintenance tick creates no second notification.
        auto_resume_budget_paused(&state).await;
        assert_eq!(
            state.store.list_notifications(10, 0).await.unwrap().len(),
            1
        );

        // No allowance means no resume.
        state
            .store
            .set_bot_budget(active.id.clone(), Some(0), None)
            .await
            .unwrap();
        state
            .store
            .set_bot_budget_paused(active.id.clone(), true)
            .await
            .unwrap();
        auto_resume_budget_paused(&state).await;
        assert!(
            state
                .store
                .get_bot(active.id.clone())
                .await
                .unwrap()
                .unwrap()
                .budget_paused
        );
        state
            .store
            .set_bot_budget(active.id.clone(), Some(100), None)
            .await
            .unwrap();
        auto_resume_budget_paused(&state).await;
        assert!(
            !state
                .store
                .get_bot(active.id.clone())
                .await
                .unwrap()
                .unwrap()
                .budget_paused
        );
    }

    #[tokio::test]
    async fn reconcile_recovers_a_usage_event_whose_charge_was_lost() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        let started = state
            .store
            .begin_run(eggui_store::BeginRun {
                scheduled_task_run_id: None,
                conversation_id: bot.conversation_id.clone(),
                user_content: "continue".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "fixture".into(),
                model_id: "fixture-model".into(),
            })
            .await
            .unwrap();
        let run_id = started.run.id.clone();
        for (sequence, input, output) in [(1_u64, 10_u64, 5_u64), (2, 20, 7)] {
            state
                .store
                .append_event(eggui_core::GenerationEvent {
                    version: eggui_core::GENERATION_EVENT_VERSION,
                    run_id: run_id.clone(),
                    sequence,
                    event: eggui_core::GenerationEventKind::Usage {
                        input_tokens: Some(input),
                        output_tokens: Some(output),
                    },
                })
                .await
                .unwrap();
        }
        state
            .store
            .append_event(eggui_core::GenerationEvent {
                version: eggui_core::GENERATION_EVENT_VERSION,
                run_id: run_id.clone(),
                sequence: 3,
                event: eggui_core::GenerationEventKind::Completed {
                    finish_reason: None,
                    final_text: Some("done".into()),
                    research_paper: None,
                    gaps: vec![],
                },
            })
            .await
            .unwrap();
        let zone = LocalDay::for_state(&state).await;
        let day = zone.day_key(now_ms());
        state
            .store
            .charge_bot_call(
                bot.id.clone(),
                run_id.clone(),
                eggui_store::BotWorkSource::Run,
                1,
                day,
                eggui_store::BotUsageCharge {
                    input_tokens: 10,
                    output_tokens: 5,
                    cached_tokens: 0,
                    source: eggui_store::BotUsageSource::Provider,
                },
            )
            .await
            .unwrap();

        assert_eq!(reconcile_bot_charges(&state, &run_id).await, 1);
        assert_eq!(reconcile_bot_charges(&state, &run_id).await, 0);
        assert_eq!(reconcile_all_bot_charges(&state).await, 0);
        let budget = state
            .store
            .bot_budget(bot.id.clone(), zone.day_key(now_ms()), now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(budget.used_today, 42);
        let usage = state.store.list_bot_usage(bot.id.clone(), 1).await.unwrap();
        assert_eq!(usage[0].model_calls, 2);
    }

    #[tokio::test]
    async fn enforcement_pauses_once_and_resumes_when_allowance_returns() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        state
            .store
            .set_bot_budget(bot.id.clone(), Some(0), None)
            .await
            .unwrap();
        let context = BotChargeContext::for_bot(&state, &bot).await;
        let now = now_ms();
        assert!(budget_exhausted(&state, &context, now).await);

        pause_for_budget(&state, &context, None, now).await;
        pause_for_budget(&state, &context, None, now).await;
        assert!(
            state
                .store
                .get_bot(bot.id.clone())
                .await
                .unwrap()
                .unwrap()
                .budget_paused
        );
        let paused = state.store.list_notifications(10, 0).await.unwrap();
        assert_eq!(
            paused
                .iter()
                .filter(|notification| notification.title == "Bot paused for budget")
                .count(),
            1,
            "the pause notification is created once per local day"
        );

        state
            .store
            .set_bot_budget(bot.id.clone(), Some(100), None)
            .await
            .unwrap();
        assert!(!budget_exhausted(&state, &context, now).await);
        let stored = state.store.get_bot(bot.id.clone()).await.unwrap().unwrap();
        assert!(resume_if_budget_available(&state, &stored).await);
        assert!(
            !state
                .store
                .get_bot(bot.id)
                .await
                .unwrap()
                .unwrap()
                .budget_paused
        );
        let resumed = state.store.list_notifications(10, 0).await.unwrap();
        assert!(
            resumed
                .iter()
                .any(|notification| notification.title == "Budget available again")
        );
    }

    #[tokio::test]
    async fn a_usage_event_is_charged_with_its_exact_counters_and_key() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        let zone = LocalDay::for_state(&state).await;
        charge_usage_event(
            &state,
            &bot.id,
            zone,
            "run-9",
            7,
            eggui_store::BotUsageCharge {
                input_tokens: 3,
                output_tokens: 4,
                cached_tokens: 100,
                source: eggui_store::BotUsageSource::Provider,
            },
        )
        .await;
        let budget = state
            .store
            .bot_budget(bot.id.clone(), zone.day_key(now_ms()), now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(budget.used_today, 7, "cached tokens are never charged");
        let usage = state.store.list_bot_usage(bot.id.clone(), 1).await.unwrap();
        assert_eq!(usage[0].cached_tokens, 100);

        // The same call index is a replay, not a second charge.
        charge_usage_event(
            &state,
            &bot.id,
            zone,
            "run-9",
            7,
            eggui_store::BotUsageCharge {
                input_tokens: 3,
                output_tokens: 4,
                cached_tokens: 100,
                source: eggui_store::BotUsageSource::Provider,
            },
        )
        .await;
        let budget = state
            .store
            .bot_budget(bot.id.clone(), zone.day_key(now_ms()), now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(budget.used_today, 7);
    }

    /// The Usage events a run's durable log carries, oldest first.
    async fn usage_events(state: &AppState, run_id: &str) -> Vec<(u64, Option<u64>, Option<u64>)> {
        state
            .store
            .events_after(run_id.to_owned(), 0, 500)
            .await
            .unwrap()
            .into_iter()
            .filter_map(|event| match event.event {
                eggui_core::GenerationEventKind::Usage {
                    input_tokens,
                    output_tokens,
                } => Some((event.sequence, input_tokens, output_tokens)),
                _ => None,
            })
            .collect()
    }

    async fn bot_run(state: &AppState, name: &str) -> (BotRecord, eggui_core::RunRecord) {
        let bot = state.store.create_bot(Some(name.into())).await.unwrap();
        let started = state
            .store
            .begin_run(eggui_store::BeginRun {
                scheduled_task_run_id: None,
                conversation_id: bot.conversation_id.clone(),
                user_content: "continue".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "fixture".into(),
                model_id: "fixture-model".into(),
            })
            .await
            .unwrap();
        (bot, started.run)
    }

    #[tokio::test]
    async fn a_subcall_sink_appends_one_usage_event_and_charges_it_once() {
        let (_directory, state) = test_state().await;
        let (bot, run) = bot_run(&state, "Scout").await;
        let sink = BotUsageSink::for_run(Some(bot.id.as_str()), &run.id);

        sink.record(&state, Some(11), Some(7)).await;
        sink.record(&state, Some(3), Some(2)).await;

        let events = usage_events(&state, &run.id).await;
        assert_eq!(events.len(), 2, "one Usage event per subcall");
        assert_ne!(
            events[0].0, events[1].0,
            "each subcall owns a distinct call index"
        );
        assert_eq!(events[0].1, Some(11));
        assert_eq!(events[0].2, Some(7));

        let zone = LocalDay::for_state(&state).await;
        let budget = state
            .store
            .bot_budget(bot.id.clone(), zone.day_key(now_ms()), now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(budget.used_today, 23);
        let usage = state.store.list_bot_usage(bot.id.clone(), 1).await.unwrap();
        assert_eq!(usage[0].model_calls, 2);
        assert_eq!(usage[0].unmetered_calls, 0);
        // A replay of the same ledger recovers nothing and charges nothing.
        assert_eq!(reconcile_all_bot_charges(&state).await, 0);
    }

    #[tokio::test]
    async fn a_call_without_provider_usage_is_recorded_as_unmetered_once() {
        let (_directory, state) = test_state().await;
        let (bot, run) = bot_run(&state, "Scout").await;
        let sink = BotUsageSink::for_run(Some(bot.id.as_str()), &run.id);

        sink.record(&state, None, None).await;

        let events = usage_events(&state, &run.id).await;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1, None, "no token count is invented");
        assert_eq!(events[0].2, None);

        let zone = LocalDay::for_state(&state).await;
        let day = zone.day_key(now_ms());
        let budget = state
            .store
            .bot_budget(bot.id.clone(), day.clone(), now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(budget.used_today, 0, "an unmetered call charges zero");
        let usage = state.store.list_bot_usage(bot.id.clone(), 1).await.unwrap();
        assert_eq!(usage[0].model_calls, 1);
        assert_eq!(usage[0].unmetered_calls, 1);
        assert_eq!(
            state
                .store
                .bot_unmetered_calls(bot.id.clone(), day)
                .await
                .unwrap(),
            1
        );

        // A replay of the run log neither duplicates the row nor upgrades it.
        assert_eq!(reconcile_all_bot_charges(&state).await, 0);
        assert_eq!(reconcile_bot_charges(&state, &run.id).await, 0);
        let usage = state.store.list_bot_usage(bot.id, 1).await.unwrap();
        assert_eq!(usage[0].model_calls, 1);
        assert_eq!(usage[0].unmetered_calls, 1);
        assert_eq!(usage[0].input_tokens + usage[0].output_tokens, 0);
        assert_eq!(usage_events(&state, &run.id).await.len(), 1);
    }

    #[tokio::test]
    async fn main_subcall_and_coding_calls_charge_exactly_once_and_sum() {
        let (_directory, state) = test_state().await;
        let (bot, run) = bot_run(&state, "Scout").await;
        let zone = LocalDay::for_state(&state).await;
        let sink = BotUsageSink::for_run(Some(bot.id.as_str()), &run.id);

        // The main loop: provider-reported Usage event, charged by its sequence.
        let sequence = crate::append_usage_event(&state, &run.id, Some(40), Some(20))
            .await
            .unwrap();
        charge_usage_event(
            &state,
            &bot.id,
            zone,
            &run.id,
            sequence,
            eggui_store::BotUsageCharge::reported(Some(40), Some(20), None),
        )
        .await;
        // A tool subcall through the sink.
        sink.record(&state, Some(11), Some(7)).await;
        // A coding turn appends its Usage event from TurnUsage.
        let coding = Some(crate::coding::TurnUsage {
            input_tokens: Some(8),
            output_tokens: Some(2),
            cached_tokens: Some(5),
        });
        let sequence = crate::append_coding_usage_event(&state, &run.id, coding)
            .await
            .unwrap();
        charge_usage_event(
            &state,
            &bot.id,
            zone,
            &run.id,
            sequence,
            eggui_store::BotUsageCharge::reported(Some(8), Some(2), Some(5)),
        )
        .await;

        assert_eq!(usage_events(&state, &run.id).await.len(), 3);
        let budget = state
            .store
            .bot_budget(bot.id.clone(), zone.day_key(now_ms()), now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            budget.used_today,
            40 + 20 + 11 + 7 + 8 + 2,
            "usage_today is the sum of the three charged calls"
        );
        let usage = state.store.list_bot_usage(bot.id.clone(), 1).await.unwrap();
        assert_eq!(usage[0].model_calls, 3);
        assert_eq!(usage[0].cached_tokens, 5);
        assert_eq!(usage[0].unmetered_calls, 0);

        // Reconciliation finds no missing charge and never re-charges.
        assert_eq!(reconcile_all_bot_charges(&state).await, 0);
        let repeated = state
            .store
            .bot_budget(bot.id, zone.day_key(now_ms()), now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(repeated.used_today, budget.used_today);
    }

    #[tokio::test]
    async fn reconciliation_recovers_a_missing_subcall_charge_with_its_source() {
        let (_directory, state) = test_state().await;
        let (bot, run) = bot_run(&state, "Scout").await;

        // Two durable Usage events whose charges a crash could have lost.
        let provider_index = crate::append_usage_event(&state, &run.id, Some(11), Some(7))
            .await
            .unwrap();
        let unmetered_index = crate::append_usage_event(&state, &run.id, None, None)
            .await
            .unwrap();
        // Reconciliation reads the provenance straight from the events.
        let pending = state
            .store
            .uncharged_bot_usage(run.id.clone())
            .await
            .unwrap();
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].source, eggui_store::BotUsageSource::Provider);
        assert_eq!(pending[1].source, eggui_store::BotUsageSource::None);
        assert_eq!(
            (pending[0].call_index, pending[1].call_index),
            (
                i64::try_from(provider_index).unwrap(),
                i64::try_from(unmetered_index).unwrap()
            )
        );
        assert_eq!(reconcile_all_bot_charges(&state).await, 2);

        let zone = LocalDay::for_state(&state).await;
        let day = zone.day_key(now_ms());
        let budget = state
            .store
            .bot_budget(bot.id.clone(), day.clone(), now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(budget.used_today, 18);
        let usage = state.store.list_bot_usage(bot.id.clone(), 1).await.unwrap();
        assert_eq!(usage[0].model_calls, 2);
        assert_eq!(usage[0].unmetered_calls, 1);

        // The recovered `none` charge is never upgraded to tokens.
        assert!(
            !state
                .store
                .charge_bot_call(
                    bot.id.clone(),
                    run.id.clone(),
                    eggui_store::BotWorkSource::Run,
                    i64::try_from(unmetered_index).unwrap(),
                    day,
                    eggui_store::BotUsageCharge::reported(Some(500), Some(500), None),
                )
                .await
                .unwrap()
        );
        let usage = state.store.list_bot_usage(bot.id.clone(), 1).await.unwrap();
        assert_eq!(usage[0].input_tokens + usage[0].output_tokens, 18);
        assert_eq!(usage[0].unmetered_calls, 1);
        assert_eq!(
            state.store.list_bot_usage(bot.id, 1).await.unwrap().len(),
            1
        );
    }

    #[tokio::test]
    async fn a_charged_subcall_survives_a_restart_without_a_second_charge() {
        let (directory, state) = test_state().await;
        let (bot, run) = bot_run(&state, "Scout").await;
        let sink = BotUsageSink::for_run(Some(bot.id.as_str()), &run.id);
        sink.record(&state, Some(10), Some(5)).await;
        // The crash window: the event is durable, the charge is not.
        crate::append_usage_event(&state, &run.id, Some(20), Some(1))
            .await
            .unwrap();
        let zone = LocalDay::for_state(&state).await;
        let day = zone.day_key(now_ms());
        assert_eq!(
            state
                .store
                .bot_budget(bot.id.clone(), day.clone(), now_ms())
                .await
                .unwrap()
                .unwrap()
                .used_today,
            15
        );
        let run_id = run.id.clone();
        let bot_id = bot.id.clone();
        drop(state);

        // Reopen the same database: nothing is re-charged, the lost charge is
        // recovered exactly once.
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let providers =
            eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
                .await
                .unwrap();
        let restarted = AppState::new("127.0.0.1:1", providers, store);
        assert_eq!(reconcile_all_bot_charges(&restarted).await, 1);
        let budget = restarted
            .store
            .bot_budget(bot_id.clone(), day.clone(), now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(budget.used_today, 15 + 20 + 1);
        let usage = restarted
            .store
            .list_bot_usage(bot_id.clone(), 1)
            .await
            .unwrap();
        assert_eq!(usage[0].model_calls, 2);
        assert_eq!(usage[0].unmetered_calls, 0);
        assert_eq!(reconcile_all_bot_charges(&restarted).await, 0);
        assert_eq!(
            restarted.store.list_bot_usage(bot_id, 1).await.unwrap()[0].model_calls,
            2
        );
        assert_eq!(usage_events(&restarted, &run_id).await.len(), 2);
    }

    #[tokio::test]
    async fn budget_gate_fails_closed_when_the_bot_row_is_missing_or_deleted() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        let context = BotChargeContext::for_bot(&state, &bot).await;
        let now = now_ms();
        // A positive allowance still allows the run.
        assert!(!budget_exhausted(&state, &context, now).await);
        let budget = current_budget_result(&state, &bot.id, now)
            .await
            .unwrap()
            .unwrap();
        assert!(budget.remaining_today > 0);

        // A row deleted out from under a live context fails closed.
        let bot_id = bot.id.clone();
        let db = rusqlite::Connection::open(state.store.path()).unwrap();
        db.execute("DELETE FROM bots WHERE id=?1", [&bot_id])
            .unwrap();
        drop(db);
        assert!(budget_exhausted(&state, &context, now).await);
        assert!(
            current_budget_result(&state, &context.bot_id, now)
                .await
                .unwrap()
                .is_none()
        );

        // A bot id that never existed behaves the same way instead of being
        // treated as an unlimited bot.
        let missing = BotChargeContext {
            bot_id: "missing-bot".into(),
            conversation_id: "missing-conversation".into(),
            zone: context.zone,
        };
        assert!(budget_exhausted(&state, &missing, now).await);
    }

    #[tokio::test]
    async fn budget_gate_fails_closed_when_the_budget_store_errors() {
        let (_directory, state) = test_state().await;
        let bot = state.store.create_bot(Some("Scout".into())).await.unwrap();
        let context = BotChargeContext::for_bot(&state, &bot).await;
        let now = now_ms();
        assert!(!budget_exhausted(&state, &context, now).await);

        // Drop a table the budget query reads so the next lookup is a store
        // error rather than a missing row.
        let db = rusqlite::Connection::open(state.store.path()).unwrap();
        db.execute_batch("DROP TABLE bot_usage_days").unwrap();
        drop(db);
        assert!(budget_exhausted(&state, &context, now).await);
        assert!(current_budget_result(&state, &bot.id, now).await.is_err());
        assert!(current_budget(&state, &bot.id, now).await.is_none());
    }
}
