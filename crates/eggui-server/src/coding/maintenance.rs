//! Coding M002 maintenance.
//!
//! One in-process loop, wired at startup like the Library and scheduled-task
//! loops. It reaps helpers that died, stops idle helpers, prunes workspaces
//! past the TTL and purges old tombstones. It never touches an active
//! workspace and never runs on the request path.

use std::collections::HashMap;
use std::time::Duration;

use crate::AppState;
use crate::lifecycle::sleep_or_shutdown;

/// Idle stop cadence.
pub const TICK: Duration = Duration::from_secs(5 * 60);
/// TTL pruning cadence.
pub const TTL_INTERVAL_MS: i64 = 6 * 60 * 60 * 1000;
/// How long a deleted row stays visible as a tombstone.
pub const TOMBSTONE_RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const MINUTE_MS: i64 = 60 * 1000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Startup reconciliation. It runs once before the server accepts requests.
pub async fn startup(state: &AppState) {
    // H002: every account reconciles its own coding workspaces.
    for account in state
        .account_states_timed(eggui_core::metrics::ScheduleLoop::Coding)
        .await
    {
        if let Err(error) = account.coding_workspaces.reconcile().await {
            tracing::warn!(
                account_id = %account.account_id,
                code = error.code(),
                "Coding workspace reconciliation failed."
            );
        }
    }
}

/// The idle-stop cutoff, or `None` when the owner disabled idle stop (0).
pub fn idle_cutoff_ms(now_ms: i64, minutes: u64) -> Option<i64> {
    if minutes == 0 {
        return None;
    }
    Some(now_ms.saturating_sub((minutes.min(240) as i64).saturating_mul(MINUTE_MS)))
}

/// The TTL cutoff, or `None` when the owner disabled pruning (0).
pub fn ttl_cutoff_ms(now_ms: i64, days: u64) -> Option<i64> {
    if days == 0 {
        return None;
    }
    Some(now_ms.saturating_sub((days.min(3_650) as i64).saturating_mul(DAY_MS)))
}

/// H013: one account's coding maintenance for one claim.
///
/// The worker fleet claims the account's coding item and calls this: the
/// helper reaper, the idle stop and the TTL prune.
pub(crate) async fn run_account_maintenance(state: &AppState) {
    state.coding_workspaces.reap_exited_helpers().await;
    run_idle(state).await;
    run_ttl(state).await;
}

pub(crate) fn spawn(
    state: AppState,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // H002: the tick visits every account that may serve content, and the
        // TTL cadence is per account.
        let mut last_ttl: HashMap<String, i64> = HashMap::new();
        let mut first = true;
        loop {
            if !first && sleep_or_shutdown(TICK, &mut shutdown).await {
                break;
            }
            first = false;
            // H009: the due index decides which accounts are visited, so a tick
            // opens the workspaces whose idle-stop cadence has come round rather
            // than every workspace on the host.
            let next = crate::now_ms() + TICK.as_millis() as i64;
            for visit in state.due_visits(crate::due_work::KIND_CODING).await {
                let account = visit.state.clone();
                account.coding_workspaces.reap_exited_helpers().await;
                run_idle(&account).await;
                let last = last_ttl
                    .entry(account.account_id.clone())
                    .or_insert(now_ms().saturating_sub(TTL_INTERVAL_MS));
                if now_ms().saturating_sub(*last) >= TTL_INTERVAL_MS {
                    run_ttl(&account).await;
                    *last = now_ms();
                }
                visit.finish(next).await;
            }
        }
    })
}

async fn run_idle(state: &AppState) {
    let Ok(minutes) = state.store.coding_idle_stop_minutes().await else {
        return;
    };
    let Some(cutoff) = idle_cutoff_ms(now_ms(), minutes) else {
        return;
    };
    let stopped = state.coding_workspaces.idle_stop(cutoff).await;
    if stopped > 0 {
        tracing::info!(stopped, "Coding idle stop released workspace helpers");
    }
}

async fn run_ttl(state: &AppState) {
    let Ok(days) = state.store.coding_workspace_ttl_days().await else {
        return;
    };
    if let Some(cutoff) = ttl_cutoff_ms(now_ms(), days) {
        let pruned = state.coding_workspaces.prune(cutoff).await;
        if pruned > 0 {
            tracing::info!(pruned, "Coding TTL pruned unused workspaces");
        }
    }
    let cutoff = now_ms().saturating_sub(TOMBSTONE_RETENTION_MS);
    if let Ok(purged) = state
        .store
        .purge_deleted_coding_workspaces_before(cutoff)
        .await
        && purged > 0
    {
        tracing::info!(purged, "Coding workspace tombstones purged");
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ttl_and_idle_cutoffs_honor_zero() {
        assert_eq!(ttl_cutoff_ms(100_000_000, 0), None);
        assert_eq!(idle_cutoff_ms(100_000_000, 0), None);
        assert_eq!(
            ttl_cutoff_ms(10 * DAY_MS, 1),
            Some(9 * DAY_MS),
            "one day of TTL is one day before now"
        );
        assert_eq!(
            idle_cutoff_ms(10 * MINUTE_MS, 15),
            Some(-5 * MINUTE_MS),
            "the cutoff may precede the epoch; it is only a comparison value"
        );
    }

    #[test]
    fn tombstone_retention_is_thirty_days() {
        assert_eq!(TOMBSTONE_RETENTION_MS, 30 * DAY_MS);
        assert_eq!(TTL_INTERVAL_MS, 6 * 60 * MINUTE_MS);
    }
}
