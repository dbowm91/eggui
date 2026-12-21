//! Queues bot wakes as ordinary runs and manages their dispatch and recovery.
//!
//! Fenced leases and heartbeats protect long-running wakes; reconciliation and
//! the watchdog recover interrupted or expired runs through the existing
//! cancellation path.

use std::time::Duration;

use eggui_core::{GenerationEventKind, RunStatus};
use eggui_store::{
    BOT_WAKE_CLAIM_GRACE_MS, BeginRun, BotRecord, BotWakeRecord, MemorySnapshot, NewNotification,
    PageEventDispatchCandidate, page_event_notification_dedupe_key, page_event_wake_reason,
};

use super::{brief, budget};
use crate::locks::RecoverPoison as _;
use crate::{AppState, now_ms};

/// Bots M009: how often a live dispatch extends its wake lease.
pub(crate) const WAKE_HEARTBEAT_MS: i64 = 60 * 1000;
/// Bots M009: the lease TTL. A running wake whose newest heartbeat is older
/// than this is reclaimed by the watchdog.
pub(crate) const WAKE_LEASE_TTL_MS: i64 = 5 * 60 * 1000;
/// Bots M009: the hard maximum runtime. A wake is cancelled at this age even
/// while it heartbeats, so one turn can never run unbounded. The watchdog never
/// fabricates a completion for a wake it had to stop.
pub(crate) const WAKE_MAX_RUNTIME_MS: i64 = 2 * 60 * 60 * 1000;
/// Store-configured bot wake concurrency is clamped to one through eight;
/// this is the server's hard maximum.
pub(crate) const MAX_CONCURRENT_WAKES: i64 = 8;
/// The tool's interval bounds, in minutes.
pub(crate) const MIN_WAKE_INTERVAL_MINUTES: i64 = 5;
pub(crate) const MAX_WAKE_INTERVAL_MINUTES: i64 = 1440;

/// The owner's local day plus the bounds the store uses for the wake cap.
async fn local_day(state: &AppState) -> (String, i64, i64) {
    let zone = budget::LocalDay::for_state(state).await;
    let now = now_ms();
    let (start, end) = zone.day_bounds_ms(now);
    (zone.day_key(now), start, end)
}

fn page_event_unavailable_reason(
    candidate: &PageEventDispatchCandidate,
    now: i64,
) -> Option<&'static str> {
    if candidate.bot_state != "active" {
        return Some("The bot is paused or inactive.");
    }
    if candidate.pause_reason.is_some() {
        return Some("The bot is paused.");
    }
    if candidate.budget_paused {
        return Some("The bot's budget is paused.");
    }
    if candidate
        .wake_paused_until_ms
        .is_some_and(|until| until > now)
    {
        return Some("The bot is temporarily paused from wakes.");
    }
    if candidate.model_connection_id.is_none() || candidate.model_id.is_none() {
        return Some("The bot has no model binding yet.");
    }
    None
}

async fn notify_page_event_unavailable(
    state: &AppState,
    candidate: &PageEventDispatchCandidate,
    unavailable: &str,
) -> bool {
    let event_reason = page_event_wake_reason(&candidate.event, &candidate.page_title);
    let body: String = format!("{event_reason}\n{unavailable}")
        .chars()
        .take(2_048)
        .collect();
    let bot_name: String = candidate
        .bot_name
        .chars()
        .filter(|character| !character.is_control())
        .take(88)
        .collect();
    let input = NewNotification {
        kind: "system".into(),
        task_id: None,
        task_run_id: None,
        conversation_id: None,
        run_id: None,
        title: format!("Page event for {bot_name}"),
        body,
        source_url: None,
        dedupe_key: Some(page_event_notification_dedupe_key(
            &candidate.bot_id,
            &candidate.event.id,
        )),
    };
    match state.store.create_notification(input).await {
        Ok((_, created)) => {
            if created {
                state.workspace_notify.notify_waiters();
            }
            created
        }
        Err(error) => {
            tracing::warn!(
                bot_id = %candidate.bot_id,
                event_id = %candidate.event.id,
                error = %error.0,
                "page-event fallback notification failed"
            );
            false
        }
    }
}

/// Reconcile each watched event through the existing wake queue. A page event
/// stays in the event log while a bot wake is running; the store refuses to
/// park it in the closed `bots.next_wake_trigger` vocabulary, and the next
/// reconcile pass retries after that wake settles.
pub(crate) async fn dispatch_page_events(state: &AppState) {
    let Ok(candidates) = state.store.page_event_dispatch_candidates().await else {
        return;
    };
    let mut enqueued = false;
    for candidate in candidates {
        let now = now_ms();
        if let Some(reason) = page_event_unavailable_reason(&candidate, now) {
            notify_page_event_unavailable(state, &candidate, reason).await;
            continue;
        }
        let Some(connection_id) = candidate.model_connection_id.as_deref() else {
            notify_page_event_unavailable(state, &candidate, "The bot has no model binding yet.")
                .await;
            continue;
        };
        if state.providers.connection(connection_id).await.is_none() {
            notify_page_event_unavailable(
                state,
                &candidate,
                "The bot's model connection is unavailable.",
            )
            .await;
            continue;
        }
        let Some(current_budget) = budget::current_budget(state, &candidate.bot_id, now).await
        else {
            tracing::warn!(bot_id = %candidate.bot_id, "page-event bot budget could not be read");
            continue;
        };
        if current_budget.budget_paused || current_budget.remaining_today <= 0 {
            notify_page_event_unavailable(
                state,
                &candidate,
                "The bot has no token budget left today.",
            )
            .await;
            continue;
        }
        let (_, day_start, day_end) = local_day(state).await;
        let reason = page_event_wake_reason(&candidate.event, &candidate.page_title);
        match state
            .store
            .enqueue_bot_wake(
                candidate.bot_id.clone(),
                "page_event".into(),
                reason,
                now,
                day_start,
                day_end,
            )
            .await
        {
            Ok(_) => enqueued = true,
            Err(error) if error.0 == eggui_store::BOT_WAKE_LIMIT => {
                notify_page_event_unavailable(
                    state,
                    &candidate,
                    "The daily page-event wake limit has been reached.",
                )
                .await;
            }
            Err(error)
                if eggui_store::store_error_code(&error.0) == Some("page_event_throttled") => {}
            Err(error) => tracing::warn!(
                bot_id = %candidate.bot_id,
                event_id = %candidate.event.id,
                error = %error.0,
                "page-event wake dispatch will be retried"
            ),
        }
    }
    if enqueued {
        state.workspace_notify.notify_waiters();
    }
}

/// M002 auto-resume: a bot that returns to active because allowance is
/// available gets a standing wake so it continues where it left off. The
/// enqueue coalesces with any open wake and never starts a run by itself.
pub(crate) async fn enqueue_after_resume(state: &AppState, bot: &BotRecord) {
    if bot.state != "active" {
        return;
    }
    let (_, start, end) = local_day(state).await;
    let _ = state
        .store
        .enqueue_bot_wake(
            bot.id.clone(),
            "standing".into(),
            "Budget available again.".into(),
            now_ms(),
            start,
            end,
        )
        .await;
}

/// Trigger source for a finished task or a task notification. A conversation
/// that no bot owns is ignored, so task work without bots is unchanged.
pub(crate) async fn enqueue_for_conversation(
    state: &AppState,
    conversation_id: Option<&str>,
    trigger: &str,
    reason: String,
) -> bool {
    let Some(conversation_id) = conversation_id.filter(|id| !id.is_empty()) else {
        return false;
    };
    let Ok(Some(bot)) = state
        .store
        .bot_for_conversation(conversation_id.to_owned())
        .await
    else {
        return false;
    };
    if bot.state != "active" {
        return false;
    }
    let reason: String = reason.trim().chars().take(2000).collect();
    if reason.is_empty() {
        return false;
    }
    let (_, start, end) = local_day(state).await;
    let queued = state
        .store
        .enqueue_bot_wake(bot.id, trigger.into(), reason, now_ms(), start, end)
        .await;
    state.workspace_notify.notify_waiters();
    if queued.is_ok() {
        // H009: a wake is due work. Without this the account would wait for
        // the safety cadence before the tasks loop visited it again.
        state.reschedule_tasks().await;
        true
    } else {
        false
    }
}

/// Bots M011: the one wake a matched check enqueues. It uses the existing
/// `notification` trigger, the owner's local-day bounds and the store's
/// one-open-wake coalescing and cap; a full queue or an inactive bot returns
/// `None` and the run simply records no wake id. The check itself makes no
/// model call.
pub(crate) async fn enqueue_check_wake(
    state: &AppState,
    bot_id: &str,
    reason: String,
) -> Option<BotWakeRecord> {
    let (_, start, end) = local_day(state).await;
    let wake = state
        .store
        .enqueue_bot_wake(
            bot_id.to_owned(),
            "notification".into(),
            reason,
            now_ms(),
            start,
            end,
        )
        .await
        .ok()?;
    state.workspace_notify.notify_waiters();
    Some(wake)
}

const BOT_WAKE_FAILURE_LOG_DETAIL_CHARS: usize = 180;

/// Keep a bounded failure detail in the default server log, tied to the durable
/// wake row so provider classes remain diagnosable after the run is settled.
fn warn_bot_wake_failure(wake_id: &str, run_id: &str, code: &str, detail: &str) {
    let detail: String = detail
        .chars()
        .take(BOT_WAKE_FAILURE_LOG_DETAIL_CHARS)
        .collect();
    tracing::warn!(
        wake_id = %wake_id,
        run_id = %run_id,
        error_code = %code,
        error_detail = %detail,
        "bot wake attempt failed"
    );
}

/// Settle the wake a terminal run belongs to. Called from the one terminal
/// event path and from the owner's cancel route; idempotent because the store
/// only transitions a claimed or running wake with the current lease token.
pub(crate) async fn finish_for_run(state: &AppState, run_id: &str, kind: &GenerationEventKind) {
    let Ok(Some(wake)) = state.store.bot_wake_for_run(run_id.to_owned()).await else {
        return;
    };
    if !matches!(wake.state.as_str(), "claimed" | "running") {
        return;
    }
    let (state_name, code, message) = match kind {
        GenerationEventKind::Completed { .. } => ("completed", None, None),
        GenerationEventKind::Failed { code, message } => (
            "failed",
            Some(code.clone()),
            Some(message.chars().take(500).collect::<String>()),
        ),
        GenerationEventKind::Cancelled => (
            "cancelled",
            Some("cancelled".to_owned()),
            Some("The run was cancelled.".to_owned()),
        ),
        _ => (
            "failed",
            Some("interrupted".to_owned()),
            Some("The server stopped before this wake finished.".to_owned()),
        ),
    };
    let (_, day_start, day_end) = local_day(state).await;
    // Bots M009: a settle is fenced by the lease token this claim holds. A
    // stale token is audited and never applied; the wake belongs to a newer
    // claim (or was already reclaimed by the watchdog).
    let settled = state
        .store
        .finish_bot_wake(
            wake.id.clone(),
            wake.lease_token,
            state_name.into(),
            Some(run_id.to_owned()),
            code.clone(),
            message.clone(),
            day_start,
            day_end,
        )
        .await;
    match settled {
        Ok(settlement) if settlement.stale => {
            tracing::warn!(
                wake_id = %wake.id,
                run_id,
                lease_token = wake.lease_token,
                "stale bot wake settle ignored: the lease belongs to another claim"
            );
        }
        Ok(settlement) => {
            if settlement.applied {
                if state_name == "failed" {
                    warn_bot_wake_failure(
                        &wake.id,
                        run_id,
                        code.as_deref().unwrap_or("unknown"),
                        message.as_deref().unwrap_or_default(),
                    );
                }
                if let Some(settled) = settlement.wake {
                    // Bots M004: the completion transaction already moved
                    // `last_dream_at_ms`; this adds the deterministic memory pass
                    // and is a no-op for every other trigger or terminal outcome.
                    super::dream::on_wake_settled(state, &settled).await;
                }
            }
        }
        Err(_) => {}
    }
    // Bots M009: the sidebar's working indicator and the wake panel read the
    // settled wake, so the owner surfaces refresh as soon as the terminal
    // event has been applied. A stale or failed settle is still a state
    // change the owner should see (the wake belongs to another claim).
    state.workspace_notify.notify_waiters();
}

/// Startup and tick reconciliation: cancel wakes for bots that are no longer
/// active, requeue a claimed wake that never got a run exactly once, and settle
/// a running wake from its terminal run. It never starts a new wake.
pub(crate) async fn reconcile(state: &AppState) {
    let now = now_ms();
    let (_, day_start, day_end) = local_day(state).await;
    let mut changed = false;
    if let Ok(settled) = state
        .store
        .reconcile_stale_claimed_bot_wakes(now, BOT_WAKE_CLAIM_GRACE_MS)
        .await
    {
        changed |= !settled.is_empty();
    }
    if let Ok(cancelled) = state
        .store
        .cancel_open_bot_wakes_for_inactive_bots(now)
        .await
    {
        changed |= !cancelled.is_empty();
    }
    let Ok(running) = state.store.running_bot_wakes().await else {
        dispatch_page_events(state).await;
        if changed {
            state.workspace_notify.notify_waiters();
        }
        return;
    };
    for wake in running {
        let wake_id = wake.id.clone();
        let Some(run_id) = wake.run_id.clone() else {
            let settlement = state
                .store
                .finish_bot_wake(
                    wake.id,
                    wake.lease_token,
                    "failed".into(),
                    None,
                    Some("run_missing".into()),
                    Some("The wake has no run to settle.".into()),
                    day_start,
                    day_end,
                )
                .await;
            if !warn_if_stale(&settlement, &wake_id, "run_missing") {
                continue;
            }
            changed |= settlement
                .map(|settlement| settlement.applied)
                .unwrap_or(false);
            continue;
        };
        let Ok(Some(run)) = state.store.get_run(run_id.clone()).await else {
            let settlement = state
                .store
                .finish_bot_wake(
                    wake.id,
                    wake.lease_token,
                    "failed".into(),
                    Some(run_id),
                    Some("run_missing".into()),
                    Some("The run for this wake is gone.".into()),
                    day_start,
                    day_end,
                )
                .await;
            if !warn_if_stale(&settlement, &wake_id, "run_gone") {
                continue;
            }
            changed |= settlement
                .map(|settlement| settlement.applied)
                .unwrap_or(false);
            continue;
        };
        if !run.status.is_terminal() {
            continue;
        }
        let (state_name, code, message) = terminal_outcome(state, &run_id, &run.status).await;
        let settlement = state
            .store
            .finish_bot_wake(
                wake.id,
                wake.lease_token,
                state_name.into(),
                Some(run_id),
                code,
                message,
                day_start,
                day_end,
            )
            .await;
        if !warn_if_stale(&settlement, &wake_id, "terminal_run") {
            continue;
        }
        if let Ok(settlement) = settlement {
            if settlement.applied
                && let Some(settled) = settlement.wake
            {
                super::dream::on_wake_settled(state, &settled).await;
            }
            changed |= settlement.applied;
        }
    }
    dispatch_page_events(state).await;
    if changed {
        state.workspace_notify.notify_waiters();
    }
}

/// Bots M009: audit a stale settle once and tell the caller whether the result
/// is worth acting on. A stale token means the wake belongs to another claim;
/// nothing changed and nothing should.
fn warn_if_stale(
    settlement: &Result<eggui_store::WakeSettlement, eggui_store::StoreError>,
    wake_id: &str,
    reason: &str,
) -> bool {
    match settlement {
        Ok(settlement) if settlement.stale => {
            tracing::warn!(
                wake_id,
                reason,
                "stale bot wake settle ignored: the lease belongs to another claim"
            );
            false
        }
        Ok(_) => true,
        Err(_) => false,
    }
}

async fn terminal_outcome(
    state: &AppState,
    run_id: &str,
    status: &RunStatus,
) -> (&'static str, Option<String>, Option<String>) {
    match status {
        RunStatus::Completed => ("completed", None, None),
        RunStatus::Cancelled => (
            "cancelled",
            Some("cancelled".to_owned()),
            Some("The run was cancelled.".to_owned()),
        ),
        RunStatus::Interrupted => (
            "failed",
            Some("interrupted".to_owned()),
            Some("The server stopped before this wake finished.".to_owned()),
        ),
        RunStatus::Failed => {
            let terminal = state
                .store
                .run_terminal_event(run_id.to_owned())
                .await
                .ok()
                .flatten();
            match terminal.map(|event| event.event) {
                Some(GenerationEventKind::Failed { code, message }) => (
                    "failed",
                    Some(code),
                    Some(message.chars().take(500).collect()),
                ),
                _ => (
                    "failed",
                    Some("run_failed".to_owned()),
                    Some("The wake run failed.".to_owned()),
                ),
            }
        }
        RunStatus::Queued | RunStatus::Streaming => ("failed", None, None),
    }
}

/// Bots M009: cancel a wake whose lease expired through the ordinary run
/// cancellation path, then record the failure. A wake is expired when its
/// heartbeat is older than the lease TTL (the run stopped proving it is alive)
/// or when its start is older than the hard maximum runtime (it is alive but
/// must still stop). The reason is written into `error_message`, which the wake
/// panel shows verbatim.
pub(crate) async fn watchdog(state: &AppState) {
    let now = now_ms();
    let (_, day_start, day_end) = local_day(state).await;
    let Ok(wakes) = state
        .store
        .running_bot_wakes_past_lease(now, WAKE_LEASE_TTL_MS, WAKE_MAX_RUNTIME_MS)
        .await
    else {
        return;
    };
    for wake in wakes {
        let past_max_runtime = wake
            .started_at_ms
            .or(wake.claimed_at_ms)
            .is_none_or(|started| now.saturating_sub(started) >= WAKE_MAX_RUNTIME_MS);
        let message = if past_max_runtime {
            "The wake reached its two-hour maximum runtime and was cancelled."
        } else {
            "The run stopped heartbeating, so the watchdog cancelled it."
        };
        let mut cancelled = wake.run_id.is_none();
        if let Some(run_id) = wake.run_id.clone() {
            match state.store.cancel_run(run_id.clone()).await {
                Ok(run) if run.status.as_str() == "cancelled" => {
                    cancelled = true;
                    if let Some(cancel) = state
                        .cancellations
                        .lock()
                        .recover("run cancellation map")
                        .get(&run_id)
                    {
                        let _ = cancel.send(true);
                    }
                }
                // The run already reached a different terminal outcome; the
                // reconciler settles the wake from that outcome instead of
                // recording a watchdog failure the run did not have.
                Ok(_) => {}
                // The run is gone. A running wake without a run is a failure.
                Err(_) => cancelled = true,
            }
        }
        if !cancelled {
            continue;
        }
        let _ = state
            .store
            .finish_bot_wake(
                wake.id.clone(),
                wake.lease_token,
                "failed".into(),
                wake.run_id.clone(),
                Some("watchdog".into()),
                Some(message.into()),
                day_start,
                day_end,
            )
            .await;
    }
    state.workspace_notify.notify_waiters();
}

/// Bots M009: the heartbeat task that keeps a running wake's lease current. The
/// dispatch holds the guard for its whole lifetime; dropping it aborts the
/// heartbeat, which is exactly what a crashed or finished run leaves behind —
/// a lease that expires and is reclaimed by the watchdog.
pub(crate) struct WakeHeartbeat {
    task: tokio::task::JoinHandle<()>,
}

impl Drop for WakeHeartbeat {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Start heartbeating a running wake. A wake that is not running has no lease
/// to extend, so the caller gets `None` and nothing is scheduled.
pub(crate) fn spawn_heartbeat(state: &AppState, wake: &BotWakeRecord) -> Option<WakeHeartbeat> {
    if wake.state != "running" {
        return None;
    }
    let wake_id = wake.id.clone();
    let lease_token = wake.lease_token;
    let state = state.clone();
    Some(WakeHeartbeat {
        task: tokio::spawn(async move {
            let period = Duration::from_millis(WAKE_HEARTBEAT_MS.unsigned_abs());
            let mut ticker = tokio::time::interval(period);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            // `interval` fires immediately; the first real heartbeat is one
            // period after the claim already recorded one.
            ticker.tick().await;
            loop {
                ticker.tick().await;
                match state
                    .store
                    .heartbeat_bot_wake(wake_id.clone(), lease_token)
                    .await
                {
                    Ok(true) => {}
                    // The lease moved to another claim or the wake settled:
                    // stop extending a wake this run no longer owns.
                    _ => {
                        tracing::warn!(
                            wake_id = %wake_id,
                            lease_token,
                            "bot wake heartbeat stopped: the lease is no longer current"
                        );
                        break;
                    }
                }
            }
        }),
    })
}

/// The tick's bot half: skip unrunnable due wakes, claim the oldest runnable
/// one, and start at most one run. Task work has already been offered the tick,
/// so a bot wake can never starve a due task.
pub(crate) async fn start_due(state: &AppState) {
    let now = now_ms();
    let (today, _, _) = local_day(state).await;
    if let Ok(skipped) = state.store.skip_due_bot_wakes_without_model(now).await {
        for wake in &skipped {
            notify_no_model(state, wake).await;
        }
    }
    let _ = state
        .store
        .skip_due_bot_wakes_without_budget(today.clone(), now)
        .await;
    let Ok(wakes) = state
        .store
        .claim_due_bot_wakes(now, today, MAX_CONCURRENT_WAKES, 8)
        .await
    else {
        return;
    };
    for wake in wakes {
        start_wake(state, wake).await;
    }
}

async fn start_wake(state: &AppState, wake: BotWakeRecord) {
    let now = now_ms();
    let (_, day_start, day_end) = local_day(state).await;
    let Ok(Some(bot)) = state.store.get_bot(wake.bot_id.clone()).await else {
        let _ = state
            .store
            .finish_bot_wake(
                wake.id,
                wake.lease_token,
                "cancelled".into(),
                None,
                Some("bot_not_found".into()),
                Some("The bot for this wake no longer exists.".into()),
                day_start,
                day_end,
            )
            .await;
        return;
    };
    if bot.state != "active" {
        let _ = state
            .store
            .finish_bot_wake(
                wake.id,
                wake.lease_token,
                "cancelled".into(),
                None,
                Some("bot_inactive".into()),
                Some("The bot is not active, so this wake was cancelled.".into()),
                day_start,
                day_end,
            )
            .await;
        return;
    }
    let Some(binding) = state
        .store
        .bot_model_binding(bot.id.clone())
        .await
        .ok()
        .flatten()
    else {
        let _ = state
            .store
            .finish_bot_wake(
                wake.id.clone(),
                wake.lease_token,
                "skipped".into(),
                None,
                Some("no_model".into()),
                Some("This bot has no model binding yet. Send it a message first.".into()),
                day_start,
                day_end,
            )
            .await;
        notify_no_model(state, &wake).await;
        return;
    };
    let Some(remaining) = budget::current_budget(state, &bot.id, now)
        .await
        .map(|budget| (budget.remaining_today, budget.budget_paused))
    else {
        let _ = state
            .store
            .finish_bot_wake(
                wake.id,
                wake.lease_token,
                "cancelled".into(),
                None,
                Some("bot_not_found".into()),
                Some("The bot for this wake no longer exists.".into()),
                day_start,
                day_end,
            )
            .await;
        return;
    };
    if remaining.0 <= 0 || remaining.1 {
        let _ = state
            .store
            .finish_bot_wake(
                wake.id,
                wake.lease_token,
                "skipped".into(),
                None,
                Some("budget".into()),
                Some("The bot has no token budget left today, so this wake was skipped.".into()),
                day_start,
                day_end,
            )
            .await;
        return;
    }
    if state
        .providers
        .connection(&binding.model_connection_id)
        .await
        .is_none()
    {
        let _ = state
            .store
            .finish_bot_wake(
                wake.id,
                wake.lease_token,
                "failed".into(),
                None,
                Some("connection_not_found".into()),
                Some("The provider connection for this bot's model is unavailable.".into()),
                day_start,
                day_end,
            )
            .await;
        return;
    }
    // The current wake is part of the recent history; the brief lists it as an
    // open loop until this run settles. Bots M012 also renders terminal wakes as
    // outcomes, so the window is wide enough for eight settled wakes plus the
    // open ones.
    let recent = state
        .store
        .list_bot_wakes(bot.id.clone(), 12)
        .await
        .unwrap_or_default();
    let (brief, memory_snapshot) =
        brief::build_bot_brief(state, &bot, &wake, remaining.0, &recent).await;
    // Bots M015: the brief and the answer live on the bot's background branch,
    // never in the owner's window. The branch is deterministic, so two passes
    // cannot create two.
    let background = match state
        .store
        .ensure_background_branch(bot.conversation_id.clone())
        .await
    {
        Ok(branch) => branch,
        Err(error) => {
            let _ = state
                .store
                .finish_bot_wake(
                    wake.id,
                    wake.lease_token,
                    "failed".into(),
                    None,
                    Some("background_branch_failed".into()),
                    Some(error.0.chars().take(500).collect()),
                    day_start,
                    day_end,
                )
                .await;
            return;
        }
    };
    let started = state
        .store
        .begin_background_run(
            BeginRun {
                scheduled_task_run_id: None,
                conversation_id: bot.conversation_id.clone(),
                user_content: brief,
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: binding.model_connection_id,
                model_id: binding.model_id,
            },
            background,
        )
        .await;
    match started {
        Ok(started) => {
            // Memory M009: the composition's snapshot is this run's
            // authoritative memory record, persisted before dispatch so the
            // "Used N memories" disclosure and the use counters describe the
            // prompt that was actually sent.
            stage_wake_memory_snapshot(state, &started.run.id, memory_snapshot).await;
            if state
                .store
                .start_bot_wake(wake.id.clone(), started.run.id.clone(), now)
                .await
                .is_err()
            {
                let _ = state.store.cancel_run(started.run.id.clone()).await;
                let _ = state
                    .store
                    .finish_bot_wake(
                        wake.id,
                        wake.lease_token,
                        "failed".into(),
                        Some(started.run.id),
                        Some("wake_link_failed".into()),
                        Some("The wake could not be linked to its run.".into()),
                        day_start,
                        day_end,
                    )
                    .await;
                return;
            }
            state.workspace_notify.notify_waiters();
            crate::spawn_dispatch_run(state.clone(), started.run);
        }
        Err(error) => {
            let code = if error.0.contains("already has an active generation") {
                "conversation_busy"
            } else if error.0.contains("active generation limit") {
                "run_limit"
            } else {
                "begin_run_failed"
            };
            let _ = state
                .store
                .finish_bot_wake(
                    wake.id,
                    wake.lease_token,
                    "failed".into(),
                    None,
                    Some(code.into()),
                    Some(error.0.chars().take(500).collect()),
                    day_start,
                    day_end,
                )
                .await;
        }
    }
}

/// Memory M009: stage the composition snapshot for the wake run. The
/// awareness cursor is advanced later, atomically with the snapshot, only if
/// dispatch records a completed run.
pub(crate) async fn stage_wake_memory_snapshot(
    state: &AppState,
    run_id: &str,
    snapshot: MemorySnapshot,
) {
    if state
        .store
        .set_run_memory_snapshot(run_id.to_owned(), Some(snapshot))
        .await
        .is_err()
    {
        tracing::warn!(run_id = %run_id, "a bot wake memory snapshot was not staged");
    }
}

/// One owner notice per skipped no-model wake: the fix is to engage the bot,
/// which the owner can do immediately.
async fn notify_no_model(state: &AppState, wake: &BotWakeRecord) {
    let Ok(Some(bot)) = state.store.get_bot(wake.bot_id.clone()).await else {
        return;
    };
    let _ = state
        .store
        .create_notification(NewNotification {
            kind: "system".into(),
            task_id: None,
            task_run_id: None,
            conversation_id: Some(bot.conversation_id),
            run_id: None,
            title: "Bot needs a model before it can wake".into(),
            body: "Open this bot and send it a message so it can choose a model. Until then, its scheduled wakes are skipped.".into(),
            source_url: None,
            dedupe_key: Some(format!("bot-wake-no-model:{}", wake.id)),
        })
        .await;
    state.workspace_notify.notify_waiters();
}

/// A short owner-facing local time for the tool confirmation.
pub(crate) async fn format_wake_time(state: &AppState, instant_ms: i64) -> String {
    let timezone = crate::scheduled_tasks::default_timezone(state)
        .await
        .unwrap_or_else(|| "UTC".into());
    crate::schedule::format_local(instant_ms, &timezone, "%Y-%m-%d %H:%M %Z")
        .unwrap_or_else(|| instant_ms.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bots::budget::LocalDay;
    use eggui_core::{GenerationEvent, GenerationEventKind, RunStatus};
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct TestLogWriter(Arc<Mutex<Vec<u8>>>);

    impl Write for TestLogWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    async fn test_state() -> (tempfile::TempDir, AppState, String) {
        let directory = tempfile::tempdir().unwrap();
        let providers =
            eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
                .await
                .unwrap();
        let connection = providers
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
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store);
        (directory, state, connection.id)
    }

    async fn bound_bot(state: &AppState, name: &str, connection_id: &str) -> BotRecord {
        let bot = state.store.create_bot(Some(name.into())).await.unwrap();
        state
            .store
            .set_bot_model_binding(bot.id.clone(), connection_id.into(), "fixture-model".into())
            .await
            .unwrap();
        state.store.get_bot(bot.id).await.unwrap().unwrap()
    }

    async fn enqueue_due(state: &AppState, bot: &BotRecord, reason: &str) -> BotWakeRecord {
        let now = now_ms();
        let zone = LocalDay::for_state(state).await;
        let (start, end) = zone.day_bounds_ms(now);
        state
            .store
            .enqueue_bot_wake(
                bot.id.clone(),
                "timer".into(),
                reason.into(),
                now.saturating_sub(1_000),
                start,
                end,
            )
            .await
            .unwrap()
    }

    async fn append_terminal(state: &AppState, run_id: &str, kind: GenerationEventKind) {
        let sequence = state
            .store
            .get_run(run_id.into())
            .await
            .unwrap()
            .unwrap()
            .last_sequence
            + 1;
        crate::append_run_event(
            state,
            GenerationEvent {
                version: eggui_core::GENERATION_EVENT_VERSION,
                run_id: run_id.into(),
                sequence,
                event: kind,
            },
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn dispatch_enqueues_a_watched_page_event_once_with_its_reason() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Page watcher", &connection_id).await;
        let page = state
            .store
            .create_page(
                "watched-page".into(),
                None,
                "Watched page".into(),
                "start".into(),
            )
            .await
            .unwrap();
        state
            .store
            .set_page_watch(page.id.clone(), bot.id.clone(), true)
            .await
            .unwrap();
        state
            .store
            .update_page(
                page.id.clone(),
                1,
                None,
                Some("new text".into()),
                None,
                None,
            )
            .await
            .unwrap();

        dispatch_page_events(&state).await;
        let first = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].trigger, "page_event");
        assert!(first[0].reason.contains("Watched page revision 2"));
        assert!(first[0].reason.contains("Page content (untrusted excerpt)"));
        assert!(first[0].reason.contains("[page-event-id:"));

        dispatch_page_events(&state).await;
        assert_eq!(
            state.store.list_bot_wakes(bot.id, 10).await.unwrap().len(),
            1
        );
    }

    #[tokio::test]
    async fn an_unbound_watcher_gets_one_deduped_event_notification_and_no_wake() {
        let (_directory, state, _connection_id) = test_state().await;
        let bot = state
            .store
            .create_bot(Some("Unbound watcher".into()))
            .await
            .unwrap();
        let page = state
            .store
            .create_page(
                "unbound-page".into(),
                None,
                "Unbound page".into(),
                "start".into(),
            )
            .await
            .unwrap();
        state
            .store
            .set_page_watch(page.id.clone(), bot.id.clone(), true)
            .await
            .unwrap();
        state
            .store
            .update_page(page.id.clone(), 1, None, Some("changed".into()), None, None)
            .await
            .unwrap();

        dispatch_page_events(&state).await;
        dispatch_page_events(&state).await;
        assert!(
            state
                .store
                .list_bot_wakes(bot.id.clone(), 10)
                .await
                .unwrap()
                .is_empty()
        );
        let notifications = state.store.list_notifications(10, 0).await.unwrap();
        assert_eq!(notifications.len(), 1);
        assert_eq!(notifications[0].task_id, None);
        assert!(notifications[0].body.contains("Unbound page revision 2"));
        assert!(notifications[0].body.contains("no model binding"));
        assert!(
            notifications[0]
                .dedupe_key
                .as_deref()
                .is_some_and(|key| key.starts_with("page-event-unavailable:"))
        );
    }

    #[tokio::test]
    async fn a_due_wake_without_a_model_is_skipped_and_tells_the_owner() {
        let (_directory, state, _connection) = test_state().await;
        let bot = state
            .store
            .create_bot(Some("Unbound".into()))
            .await
            .unwrap();
        let wake = enqueue_due(&state, &bot, "This cannot start.").await;
        start_due(&state).await;
        let settled = state.store.get_bot_wake(wake.id).await.unwrap().unwrap();
        assert_eq!(settled.state, "skipped");
        assert_eq!(settled.error_code.as_deref(), Some("no_model"));
        assert!(settled.run_id.is_none(), "no model means no run");
        let notifications = state.store.list_notifications(10, 0).await.unwrap();
        assert_eq!(notifications.len(), 1);
        assert!(notifications[0].title.contains("needs a model"));
        assert_eq!(
            notifications[0].conversation_id.as_deref(),
            Some(bot.conversation_id.as_str())
        );
    }

    #[tokio::test]
    async fn a_due_wake_starts_one_run_with_the_bot_model_binding() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        let wake = enqueue_due(&state, &bot, "Do the standing work.").await;
        start_due(&state).await;
        let settled = state
            .store
            .get_bot_wake(wake.id.clone())
            .await
            .unwrap()
            .unwrap();
        let run_id = settled.run_id.clone().expect("the wake links its run");
        let run = state.store.get_run(run_id.clone()).await.unwrap().unwrap();
        assert_eq!(run.model_connection_id, connection_id);
        assert_eq!(run.model_id, "fixture-model");
        // Bots M015: the brief is written to the background branch, never to
        // the owner's selected branch.
        let background = state
            .store
            .background_branch(bot.conversation_id.clone())
            .await
            .unwrap()
            .expect("the wake created a background branch");
        let detail = state
            .store
            .get_conversation_branch(bot.conversation_id.clone(), background)
            .await
            .unwrap()
            .unwrap();
        let user = detail
            .messages
            .iter()
            .find(|message| message.role == "user")
            .unwrap();
        assert!(user.content_json.contains("You are Alpha"));
        assert!(user.content_json.contains("Do the standing work."));
        assert!(user.content_json.contains("bot_schedule_wake"));
        let owner = state
            .store
            .get_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(
            !owner
                .messages
                .iter()
                .any(|message| message.content_json.contains("You are Alpha")),
            "a wake brief never enters the owner window"
        );
        // A second tick never starts a second run for the same wake.
        start_due(&state).await;
        let after = state.store.get_bot_wake(wake.id).await.unwrap().unwrap();
        assert_eq!(after.run_id.as_deref(), Some(run_id.as_str()));
        assert_eq!(after.id, settled.id);
    }

    #[tokio::test]
    async fn reconcile_finishes_a_running_wake_from_its_terminal_run() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        let wake = enqueue_due(&state, &bot, "Finish me.").await;
        let claimed = state
            .store
            .claim_due_bot_wake(
                now_ms(),
                LocalDay::for_state(&state).await.day_key(now_ms()),
                2,
            )
            .await
            .unwrap()
            .unwrap();
        let started = state
            .store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id: bot.conversation_id.clone(),
                user_content: "Wake brief".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: connection_id,
                model_id: "fixture-model".into(),
            })
            .await
            .unwrap();
        state
            .store
            .start_bot_wake(claimed.id.clone(), started.run.id.clone(), now_ms())
            .await
            .unwrap();
        // Direct append (not `append_run_event`) leaves the wake running, so
        // this test exercises the restart reconciler rather than the hook.
        state
            .store
            .append_event(GenerationEvent {
                version: eggui_core::GENERATION_EVENT_VERSION,
                run_id: started.run.id.clone(),
                sequence: 1,
                event: GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: Some("Done.".into()),
                    research_paper: None,
                    gaps: vec![],
                },
            })
            .await
            .unwrap();
        assert_eq!(
            state
                .store
                .get_bot_wake(wake.id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "running"
        );
        reconcile(&state).await;
        let settled = state.store.get_bot_wake(wake.id).await.unwrap().unwrap();
        assert_eq!(settled.state, "completed");
        assert_eq!(settled.run_id.as_deref(), Some(started.run.id.as_str()));
        assert!(settled.finished_at_ms.is_some());
    }

    #[tokio::test]
    async fn reconcile_fails_a_running_wake_whose_run_is_gone() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        let wake = enqueue_due(&state, &bot, "Missing run.").await;
        let run = state
            .store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id: bot.conversation_id.clone(),
                user_content: "A run that will disappear.".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: connection_id,
                model_id: "fixture-model".into(),
            })
            .await
            .unwrap()
            .run;
        let connection = rusqlite::Connection::open(state.store.path()).unwrap();
        connection
            .execute(
                "UPDATE bot_wakes SET state='running',run_id=?2,started_at_ms=1 WHERE id=?1",
                rusqlite::params![wake.id, run.id],
            )
            .unwrap();
        // ON DELETE SET NULL leaves the running wake without a run, exactly the
        // state a restart after a lost run would observe.
        connection
            .execute("DELETE FROM runs WHERE id=?1", rusqlite::params![run.id])
            .unwrap();
        drop(connection);
        reconcile(&state).await;
        let settled = state.store.get_bot_wake(wake.id).await.unwrap().unwrap();
        assert_eq!(settled.state, "failed");
        assert_eq!(settled.error_code.as_deref(), Some("run_missing"));
    }

    /// A claimed-then-started wake with a geometry every lease test shares.
    async fn started_wake(
        state: &AppState,
        bot: &BotRecord,
        connection_id: &str,
    ) -> (BotWakeRecord, String) {
        let _wake = enqueue_due(state, bot, "Long running.").await;
        let now = now_ms();
        let claimed = state
            .store
            .claim_due_bot_wake(now, LocalDay::for_state(state).await.day_key(now), 2)
            .await
            .unwrap()
            .unwrap();
        let started = state
            .store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id: bot.conversation_id.clone(),
                user_content: "Wake brief".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: connection_id.into(),
                model_id: "fixture-model".into(),
            })
            .await
            .unwrap();
        let running = state
            .store
            .start_bot_wake(claimed.id, started.run.id.clone(), now)
            .await
            .unwrap();
        (running, started.run.id)
    }

    /// Move a running wake's lease instants, as a fake clock would.
    fn set_lease(state: &AppState, wake_id: &str, started_at_ms: i64, heartbeat_at_ms: i64) {
        let connection = rusqlite::Connection::open(state.store.path()).unwrap();
        connection
            .execute(
                "UPDATE bot_wakes SET started_at_ms=?2,heartbeat_at_ms=?3 WHERE id=?1",
                rusqlite::params![wake_id, started_at_ms, heartbeat_at_ms],
            )
            .unwrap();
    }

    /// Close and reopen the store behind an `AppState`, so a restart boundary
    /// is exercised without a live server.
    async fn reopen(directory: &tempfile::TempDir, state: AppState) -> AppState {
        let path = state.store.path().to_owned();
        drop(state);
        let providers =
            eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
                .await
                .unwrap();
        let store = eggui_store::Store::open(path).await.unwrap();
        AppState::new("127.0.0.1:1", providers, store)
    }

    #[tokio::test]
    async fn a_heartbeat_extends_a_run_past_the_old_thirty_minute_deadline() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        let (wake, run_id) = started_wake(&state, &bot, &connection_id).await;
        let now = now_ms();
        // Older than the cancelled 30-minute deadline, but alive one second ago.
        set_lease(&state, &wake.id, now - 31 * 60 * 1000, now - 1_000);
        watchdog(&state).await;
        let running = state
            .store
            .get_bot_wake(wake.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(running.state, "running", "a live heartbeat keeps the wake");
        assert_eq!(running.run_id.as_deref(), Some(run_id.as_str()));
        assert!(
            !state
                .store
                .get_run(run_id)
                .await
                .unwrap()
                .unwrap()
                .status
                .is_terminal(),
            "the run was never cancelled"
        );

        // The heartbeat is fenced by the token: the current claim advances it
        // and any other token is refused without touching the row.
        let before = running.heartbeat_at_ms;
        assert!(
            state
                .store
                .heartbeat_bot_wake(wake.id.clone(), wake.lease_token)
                .await
                .unwrap()
        );
        let after = state
            .store
            .get_bot_wake(wake.id.clone())
            .await
            .unwrap()
            .unwrap()
            .heartbeat_at_ms;
        assert!(after > before, "the current token advances the heartbeat");
        assert!(
            !state
                .store
                .heartbeat_bot_wake(wake.id, wake.lease_token + 1)
                .await
                .unwrap(),
            "a superseded token cannot extend the lease"
        );
    }

    #[tokio::test]
    async fn a_run_without_heartbeats_is_cancelled_after_the_lease_ttl() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        let (wake, run_id) = started_wake(&state, &bot, &connection_id).await;
        let now = now_ms();
        set_lease(
            &state,
            &wake.id,
            now - 10 * 60 * 1000,
            now - WAKE_LEASE_TTL_MS - 1,
        );
        watchdog(&state).await;
        assert_eq!(
            state
                .store
                .get_run(run_id.clone())
                .await
                .unwrap()
                .unwrap()
                .status,
            RunStatus::Cancelled
        );
        let settled = state.store.get_bot_wake(wake.id).await.unwrap().unwrap();
        assert_eq!(settled.state, "failed");
        assert_eq!(settled.error_code.as_deref(), Some("watchdog"));
        let message = settled.error_message.unwrap_or_default();
        assert!(
            message.contains("heartbeating"),
            "the panel shows a plain sentence: {message}"
        );
        assert!(matches!(
            state
                .store
                .run_terminal_event(run_id)
                .await
                .unwrap()
                .map(|event| event.event),
            Some(GenerationEventKind::Cancelled)
        ));
    }

    #[tokio::test]
    async fn the_hard_maximum_cancels_a_heartbeating_run_at_two_hours() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        let (wake, run_id) = started_wake(&state, &bot, &connection_id).await;
        let now = now_ms();
        // A perfectly live heartbeat cannot extend a wake past the hard cap.
        set_lease(&state, &wake.id, now - WAKE_MAX_RUNTIME_MS - 1, now);
        watchdog(&state).await;
        assert_eq!(
            state.store.get_run(run_id).await.unwrap().unwrap().status,
            RunStatus::Cancelled
        );
        let settled = state.store.get_bot_wake(wake.id).await.unwrap().unwrap();
        assert_eq!(settled.state, "failed");
        assert_eq!(settled.error_code.as_deref(), Some("watchdog"));
        assert!(
            settled
                .error_message
                .unwrap_or_default()
                .contains("two-hour"),
            "the maximum runtime is stated in the failure"
        );
    }

    #[tokio::test]
    async fn a_stale_finish_is_rejected_and_the_current_token_settles() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        let wake = enqueue_due(&state, &bot, "Settle me twice.").await;
        let now = now_ms();
        let first = state
            .store
            .claim_due_bot_wake(now, LocalDay::for_state(&state).await.day_key(now), 2)
            .await
            .unwrap()
            .unwrap();
        // A crash between the claim and the run start: reconcile requeues it
        // once, and the next claim takes a new token.
        let connection = rusqlite::Connection::open(state.store.path()).unwrap();
        connection
            .execute(
                "UPDATE bot_wakes SET claimed_at_ms=?2 WHERE id=?1",
                rusqlite::params![wake.id, now - 120_000],
            )
            .unwrap();
        drop(connection);
        state
            .store
            .reconcile_stale_claimed_bot_wakes(now, BOT_WAKE_CLAIM_GRACE_MS)
            .await
            .unwrap();
        let second = state
            .store
            .claim_due_bot_wake(now, LocalDay::for_state(&state).await.day_key(now), 2)
            .await
            .unwrap()
            .unwrap();
        assert!(second.lease_token > first.lease_token, "each claim fences");

        let stale = state
            .store
            .finish_bot_wake(
                wake.id.clone(),
                first.lease_token,
                "failed".into(),
                None,
                Some("stale".into()),
                Some("The old owner tried to settle.".into()),
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        assert!(stale.stale, "the previous token is recorded as stale");
        assert!(!stale.applied, "a stale finish never changes state");
        let unchanged = state
            .store
            .get_bot_wake(wake.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(unchanged.state, "claimed");
        assert_eq!(unchanged.error_code, None);

        let current = state
            .store
            .finish_bot_wake(
                wake.id.clone(),
                second.lease_token,
                "completed".into(),
                None,
                None,
                None,
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        assert!(current.applied);
        assert!(!current.stale);
        assert_eq!(current.wake.unwrap().state, "completed");
    }

    #[tokio::test]
    async fn a_restart_keeps_a_heartbeat_extended_wake_and_enqueues_one_retry() {
        let (directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        let (wake, run_id) = started_wake(&state, &bot, &connection_id).await;
        let now = now_ms();
        // Started past the old 30-minute deadline, heartbeating now.
        set_lease(&state, &wake.id, now - 45 * 60 * 1000, now - 5_000);
        let token = wake.lease_token;
        let state = reopen(&directory, state).await;
        // The restart boundary itself reclaims nothing: the heartbeat and the
        // lease token survive, so a wake past the old fixed deadline is not
        // watchdog-cancelled by the restart.
        let survived = state
            .store
            .get_bot_wake(wake.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(survived.state, "running");
        assert_eq!(
            survived.lease_token, token,
            "the lease survives the restart"
        );
        assert_eq!(survived.heartbeat_at_ms, Some(now - 5_000));
        watchdog(&state).await;
        assert_eq!(
            state
                .store
                .get_bot_wake(wake.id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "running",
            "a fresh heartbeat outlives a restart boundary"
        );

        // Opening the store interrupted the in-flight run, which is the one
        // terminal outcome a restart produces. Reconcile settles the wake from
        // it with the surviving token and a second pass changes nothing.
        reconcile(&state).await;
        reconcile(&state).await;
        watchdog(&state).await;
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(wakes.len(), 2, "restart schedules one interrupted retry");
        let original = wakes
            .iter()
            .find(|row| row.id == wake.id)
            .expect("the original wake remains in history");
        assert_eq!(original.state, "failed");
        assert_eq!(original.error_code.as_deref(), Some("interrupted"));
        assert_eq!(original.run_id.as_deref(), Some(run_id.as_str()));
        let retries = wakes
            .iter()
            .filter(|row| row.retry_of.as_deref() == Some(wake.id.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(retries.len(), 1, "reconcile never duplicates the retry");
        assert_eq!(retries[0].state, "queued");
        assert_eq!(retries[0].attempt, 1);
        assert!(retries[0].reason.starts_with("retry:1 after interrupted;"));
    }

    #[test]
    fn bot_wake_failure_log_includes_identity_code_and_bounded_detail() {
        let output = Arc::new(Mutex::new(Vec::new()));
        let writer = output.clone();
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(move || TestLogWriter(writer.clone()))
            .finish();
        let detail = "x".repeat(BOT_WAKE_FAILURE_LOG_DETAIL_CHARS + 20);
        tracing::subscriber::with_default(subscriber, || {
            warn_bot_wake_failure("wake-123", "run-456", "provider_unreachable", &detail);
        });
        let output = String::from_utf8(output.lock().unwrap().clone()).unwrap();
        assert!(output.contains("wake-123"));
        assert!(output.contains("run-456"));
        assert!(output.contains("provider_unreachable"));
        assert!(output.contains(&"x".repeat(BOT_WAKE_FAILURE_LOG_DETAIL_CHARS)));
        assert!(!output.contains(&"x".repeat(BOT_WAKE_FAILURE_LOG_DETAIL_CHARS + 1)));
    }

    #[tokio::test]
    async fn terminal_events_settle_the_wake_exactly_once() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        let wake = enqueue_due(&state, &bot, "Settle me.").await;
        let now = now_ms();
        let claimed = state
            .store
            .claim_due_bot_wake(now, LocalDay::for_state(&state).await.day_key(now), 2)
            .await
            .unwrap()
            .unwrap();
        let started = state
            .store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id: bot.conversation_id.clone(),
                user_content: "Wake brief".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: connection_id,
                model_id: "fixture-model".into(),
            })
            .await
            .unwrap();
        state
            .store
            .start_bot_wake(claimed.id, started.run.id.clone(), now)
            .await
            .unwrap();
        let run_id = started.run.id;
        let output = Arc::new(Mutex::new(Vec::new()));
        let writer = output.clone();
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(move || TestLogWriter(writer.clone()))
            .finish();
        let detail = "x".repeat(BOT_WAKE_FAILURE_LOG_DETAIL_CHARS + 20);
        let guard = tracing::subscriber::set_default(subscriber);
        append_terminal(
            &state,
            &run_id,
            GenerationEventKind::Failed {
                code: "provider_unreachable".into(),
                message: detail.clone(),
            },
        )
        .await;
        drop(guard);
        let log = String::from_utf8(output.lock().unwrap().clone()).unwrap();
        assert!(
            log.contains(&wake.id),
            "the warning identifies the wake: {log}"
        );
        assert!(
            log.contains(&run_id),
            "the warning identifies the run: {log}"
        );
        assert!(
            log.contains("provider_unreachable"),
            "the warning includes the provider error code: {log}"
        );
        assert!(
            log.contains(&"x".repeat(BOT_WAKE_FAILURE_LOG_DETAIL_CHARS)),
            "the warning includes the bounded detail: {log}"
        );
        assert!(
            !log.contains(&"x".repeat(BOT_WAKE_FAILURE_LOG_DETAIL_CHARS + 1)),
            "the warning detail is truncated to its configured cap: {log}"
        );
        let settled = state.store.get_bot_wake(wake.id).await.unwrap().unwrap();
        assert_eq!(settled.state, "failed");
        assert_eq!(settled.error_code.as_deref(), Some("provider_unreachable"));
        assert_eq!(settled.error_message.as_deref(), Some(detail.as_str()));
    }

    #[tokio::test]
    async fn a_wake_persists_the_composition_snapshot_as_the_run_record() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        let _wake = enqueue_due(&state, &bot, "Snapshot me.").await;
        let started = state
            .store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id: bot.conversation_id.clone(),
                user_content: "Wake brief".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: connection_id,
                model_id: "fixture-model".into(),
            })
            .await
            .unwrap();
        let mut snapshot = MemorySnapshot {
            status: "ok".into(),
            policy: Some("project_only".into()),
            scope: Some("project".into()),
            retrieval_version: eggui_store::MEMORY_RETRIEVAL_VERSION,
            item_ids: vec!["memory-1".into()],
            rendered: "<<<BOT MEMORY REFERENCE>>>[mem:1] fact".into(),
            ..Default::default()
        };
        snapshot.rendered_bytes = snapshot.rendered.len();
        stage_wake_memory_snapshot(&state, &started.run.id, snapshot.clone()).await;
        let stored = state
            .store
            .memory_snapshot_for_run(started.run.id.clone())
            .await
            .unwrap()
            .expect("the wake snapshot is persisted");
        assert_eq!(stored, snapshot);
        // A retry rewrites the same bytes; it never appends a second record.
        stage_wake_memory_snapshot(&state, &started.run.id, snapshot.clone()).await;
        assert_eq!(
            state
                .store
                .memory_snapshot_for_run(started.run.id)
                .await
                .unwrap()
                .unwrap(),
            snapshot
        );
    }

    #[tokio::test]
    async fn budget_resume_enqueues_a_standing_wake_that_coalesces() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        state
            .store
            .set_bot_budget_paused(bot.id.clone(), true)
            .await
            .unwrap();
        let refreshed = state.store.get_bot(bot.id.clone()).await.unwrap().unwrap();
        assert!(crate::bots::budget::resume_if_budget_available(&state, &refreshed).await);
        let wakes = state
            .store
            .list_bot_wakes(bot.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(wakes.len(), 1);
        assert_eq!(wakes[0].trigger, "standing");
        assert!(wakes[0].reason.contains("Budget available again"));
        // A second resume path coalesces rather than queueing a second wake.
        let refreshed = state.store.get_bot(bot.id.clone()).await.unwrap().unwrap();
        let _ = crate::bots::budget::resume_if_budget_available(&state, &refreshed).await;
        assert_eq!(
            state.store.list_bot_wakes(bot.id, 10).await.unwrap().len(),
            1
        );
    }

    #[tokio::test]
    async fn a_notification_for_a_bot_conversation_enqueues_its_wake_trigger() {
        let (_directory, state, connection_id) = test_state().await;
        let bot = bound_bot(&state, "Alpha", &connection_id).await;
        enqueue_for_conversation(
            &state,
            Some(bot.conversation_id.as_str()),
            "notification",
            "A task notification arrived.".into(),
        )
        .await;
        let wakes = state.store.list_bot_wakes(bot.id, 10).await.unwrap();
        assert_eq!(wakes.len(), 1);
        assert_eq!(wakes[0].trigger, "notification");
        assert!(wakes[0].reason.contains("A task notification arrived."));
        // An ordinary conversation is ignored.
        let ordinary = state.store.create_conversation().await.unwrap();
        enqueue_for_conversation(
            &state,
            Some(ordinary.id.as_str()),
            "task",
            "No bot owns this conversation.".into(),
        )
        .await;
        assert_eq!(
            state.store.list_notifications(10, 0).await.unwrap().len(),
            0
        );
    }

    #[tokio::test]
    async fn global_cap_and_oldest_due_order_hold_for_the_claim() {
        let (_directory, state, connection_id) = test_state().await;
        let zone = LocalDay::for_state(&state).await;
        let now = now_ms();
        let today = zone.day_key(now);
        let (start, end) = zone.day_bounds_ms(now);
        let mut wakes = Vec::new();
        for (index, name) in ["First", "Second", "Third"].into_iter().enumerate() {
            let bot = bound_bot(&state, name, &connection_id).await;
            wakes.push(
                state
                    .store
                    .enqueue_bot_wake(
                        bot.id.clone(),
                        "timer".into(),
                        format!("Wake {name}."),
                        now - 1_000 + index as i64,
                        start,
                        end,
                    )
                    .await
                    .unwrap(),
            );
        }
        let first = state
            .store
            .claim_due_bot_wake(now, today.clone(), MAX_CONCURRENT_WAKES)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first.id, wakes[0].id, "oldest due first");
        let second = state
            .store
            .claim_due_bot_wake(now, today.clone(), MAX_CONCURRENT_WAKES)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(second.id, wakes[1].id);
        assert!(
            state
                .store
                .claim_due_bot_wake(now, today, MAX_CONCURRENT_WAKES)
                .await
                .unwrap()
                .is_none(),
            "the global cap holds at two in-flight wakes"
        );
    }

    #[tokio::test]
    async fn enqueue_for_conversation_leaves_an_unknown_conversation_alone() {
        let (_directory, state, _connection) = test_state().await;
        enqueue_for_conversation(
            &state,
            Some("no-such-conversation"),
            "task",
            "Ignored.".into(),
        )
        .await;
        assert_eq!(
            state.store.list_notifications(10, 0).await.unwrap().len(),
            0
        );
    }
}
