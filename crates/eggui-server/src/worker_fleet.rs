//! Durable background-work claiming, account affinity, and web/worker separation.
//!
//! The control plane projects due schedule rows and immediate account events into
//! work items. Each handler opens the claimed account's runtime and runs one
//! per-account body; a worker process claims only work assigned to its node.

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use eggui_control::{
    ControlError, ControlStore, QueueDepth, SCHEDULE_KINDS, WorkItem, WorkItemFilter, WorkItemState,
};
use serde::Serialize;
use tokio::{
    task::{JoinHandle, JoinSet},
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use crate::{
    AppState, due_work,
    locks::RecoverPoison as _,
    node_agent::{OwnershipRefusal, PlacementGuard},
};

/// The due-work index's scheduled-task kind.
pub const KIND_TASKS: &str = due_work::KIND_TASKS;
/// Bot wake/reconciliation work.
pub const KIND_BOTS: &str = "bots";
/// Memory maintenance work.
pub const KIND_MAINTENANCE: &str = due_work::KIND_MAINTENANCE;
/// The due-work index's memory kind.
pub const KIND_MEMORY: &str = due_work::KIND_MEMORY;
/// The due-work index's Library kind.
pub const KIND_LIBRARY: &str = due_work::KIND_LIBRARY;
/// The due-work index's coding kind.
pub const KIND_CODING: &str = due_work::KIND_CODING;
/// The scheduled per-account backup kind.
pub const KIND_BACKUP: &str = crate::scheduled_backup::KIND_BACKUP;

/// All kinds understood by the queue projection.
pub const WORKER_KINDS: [&str; 7] = [
    KIND_TASKS,
    KIND_BOTS,
    KIND_MAINTENANCE,
    KIND_MEMORY,
    KIND_LIBRARY,
    KIND_CODING,
    KIND_BACKUP,
];

pub const DEFAULT_WORKER_CONCURRENCY: usize = 4;
pub const DEFAULT_WORK_ITEM_RETENTION_DAYS: u64 = 30;

/// Parse the bounded worker concurrency setting.
pub fn parse_worker_concurrency(value: Option<&str>) -> Result<usize, ()> {
    let Some(value) = value else {
        return Ok(DEFAULT_WORKER_CONCURRENCY);
    };
    let parsed = value.trim().parse::<usize>().map_err(|_| ())?;
    (1..=32).contains(&parsed).then_some(parsed).ok_or(())
}

/// Resolve worker concurrency from the environment, warning and falling back on invalid input.
pub fn worker_concurrency_from_env() -> usize {
    match std::env::var("EGGUI_WORKER_CONCURRENCY") {
        Ok(value) => match parse_worker_concurrency(Some(&value)) {
            Ok(value) => value,
            Err(()) => {
                tracing::warn!(value = %value, "Invalid EGGUI_WORKER_CONCURRENCY; using the default of 4");
                DEFAULT_WORKER_CONCURRENCY
            }
        },
        Err(_) => DEFAULT_WORKER_CONCURRENCY,
    }
}

/// Parse the bounded terminal-work retention setting.
pub fn parse_work_item_retention_days(value: Option<&str>) -> Result<u64, ()> {
    let Some(value) = value else {
        return Ok(DEFAULT_WORK_ITEM_RETENTION_DAYS);
    };
    let parsed = value.trim().parse::<u64>().map_err(|_| ())?;
    (1..=365).contains(&parsed).then_some(parsed).ok_or(())
}

fn work_item_retention_days_from_env() -> u64 {
    match std::env::var("EGGUI_WORK_ITEM_RETENTION_DAYS") {
        Ok(value) => match parse_work_item_retention_days(Some(&value)) {
            Ok(value) => value,
            Err(()) => {
                tracing::warn!(value = %value, "Invalid EGGUI_WORK_ITEM_RETENTION_DAYS; using the default of 30");
                DEFAULT_WORK_ITEM_RETENTION_DAYS
            }
        },
        Err(_) => DEFAULT_WORK_ITEM_RETENTION_DAYS,
    }
}

/// Worker lease length; crashed work becomes claimable after this interval.
pub const WORK_LEASE_MS: i64 = 60_000;
/// Account leases are renewed while handlers run.
pub const ACCOUNT_LEASE_MS: i64 = 60_000;
/// Queue poll and account-lease renewal cadence.
pub const POLL_INTERVAL: Duration = Duration::from_secs(1);
const ACCOUNT_LEASE_RENEW_INTERVAL: Duration = Duration::from_secs(15);
/// Graceful shutdown stops claiming immediately and allows at most ten seconds
/// for current handlers before aborting them and releasing their account leases.
pub const DRAIN_TIMEOUT: Duration = Duration::from_secs(10);
/// A kind whose oldest due item is older than this, and that holds no
/// unexpired lease, makes readiness stalled.
pub const STALLED_QUEUE_MS: i64 = 5 * 60 * 1_000;

/// Configurable timing knobs for a [`WorkerFleet`].
///
/// [`FleetTimings::default`] preserves the production values: a 60-second work
/// and account lease, a 15-second renewal cadence, a 1-second poll and the
/// 10-second drain bound. Tests shorten these to exercise a handler that
/// outlives its work-item lease.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FleetTimings {
    /// Work-item lease length; crashed work becomes claimable after this.
    pub work_lease_ms: i64,
    /// Account lease length; renewed while handlers run.
    pub account_lease_ms: i64,
    /// Queue poll and idle interval.
    pub poll_interval: Duration,
    /// Interval at which a running handler renews its work and account leases.
    pub renewal_interval: Duration,
    /// Graceful shutdown bound before aborting running handlers.
    pub drain_timeout: Duration,
}

impl Default for FleetTimings {
    fn default() -> Self {
        Self {
            work_lease_ms: WORK_LEASE_MS,
            account_lease_ms: ACCOUNT_LEASE_MS,
            poll_interval: POLL_INTERVAL,
            renewal_interval: ACCOUNT_LEASE_RENEW_INTERVAL,
            drain_timeout: DRAIN_TIMEOUT,
        }
    }
}

/// Result of running one claimed work item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkDisposition {
    /// The occurrence is complete and will not be scheduled again by this item.
    Complete,
    /// Return the item to the queue and advance the due instant.
    RescheduleAt(i64),
    /// The work failed. The error is recorded on the item and the
    /// item is armed again for the given instant, rather than retried on
    /// the queue's short backoff.
    Fail {
        /// What went wrong.
        error: String,
        /// When the item should be tried again.
        retry_at_ms: i64,
    },
}

type WorkFuture = Pin<Box<dyn Future<Output = Result<WorkDisposition, String>> + Send + 'static>>;
type WorkHandler = Arc<dyn Fn(WorkItem) -> WorkFuture + Send + Sync + 'static>;

/// Per-account cadence for work that runs less often than every queue visit.
///
/// The first visit starts the interval unless `run_first` is set, in which case
/// the first visit is due immediately. Wall-clock jumps backwards cannot make a
/// cadence run early because the elapsed subtraction saturates at zero.
struct CadenceGate {
    interval_ms: i64,
    run_first: bool,
    last_run_ms: Mutex<HashMap<String, i64>>,
}

impl CadenceGate {
    fn new(interval_ms: i64, run_first: bool) -> Self {
        Self {
            interval_ms,
            run_first,
            last_run_ms: Mutex::new(HashMap::new()),
        }
    }

    fn due(&self, account_id: &str, now_ms: i64) -> bool {
        let mut last_run = self.last_run_ms.lock().recover("maintenance cadence");
        let entry = last_run.entry(account_id.to_owned()).or_insert_with(|| {
            if self.run_first {
                now_ms.saturating_sub(self.interval_ms)
            } else {
                now_ms
            }
        });
        if now_ms.saturating_sub(*entry) >= self.interval_ms {
            *entry = now_ms;
            true
        } else {
            false
        }
    }
}

/// One-time per-account startup pass inside a worker process.
struct FirstVisit {
    accounts: Mutex<HashSet<String>>,
}

impl FirstVisit {
    fn new() -> Self {
        Self {
            accounts: Mutex::new(HashSet::new()),
        }
    }

    fn take(&self, account_id: &str) -> bool {
        self.accounts
            .lock()
            .recover("worker first visit")
            .insert(account_id.to_owned())
    }
}

/// Handler map keyed by the stable queue kinds.
///
/// Registration is explicit: each handler owns one account's work and every
/// enabled kind must have one before a fleet can start.
#[derive(Clone, Default)]
pub struct KindRegistry {
    handlers: HashMap<String, WorkHandler>,
}

impl KindRegistry {
    /// Create an empty registry. A fleet refuses to start if an enabled kind
    /// has no handler.
    pub fn new() -> Self {
        Self::default()
    }

    /// Map one known kind to its one-account handler.
    pub fn register<F, Fut>(&mut self, kind: &str, handler: F) -> Result<(), String>
    where
        F: Fn(WorkItem) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<WorkDisposition, String>> + Send + 'static,
    {
        if !WORKER_KINDS.contains(&kind) {
            return Err(format!("unknown worker kind: {kind}"));
        }
        if self.handlers.contains_key(kind) {
            return Err(format!("worker handler already registered: {kind}"));
        }
        self.handlers.insert(
            kind.to_owned(),
            Arc::new(move |item| Box::pin(handler(item))),
        );
        Ok(())
    }

    /// Register the per-account entry points of the five shipped loops.
    ///
    /// Each handler opens the claimed account's runtime, runs that kind's
    /// one-account work and answers with the disposition the queue expects.
    /// A kind with no per-account entry point is refused by `WorkerFleet::new`
    /// rather than silently claimed and dropped.
    pub fn register_existing_server_entrypoints(
        &mut self,
        base_state: AppState,
    ) -> Result<(), String> {
        let base_state = Arc::new(base_state);
        let task_base = base_state.clone();
        let task_recovery = Arc::new(FirstVisit::new());
        let task_maintenance = Arc::new(CadenceGate::new(
            crate::scheduled_tasks::MAINTENANCE_INTERVAL_MS,
            false,
        ));
        self.register(KIND_TASKS, move |item| {
            let base_state = task_base.clone();
            let task_recovery = task_recovery.clone();
            let task_maintenance = task_maintenance.clone();
            async move {
                let state = account_app_state(&base_state, &item.account_id).await?;
                if task_recovery.take(&item.account_id)
                    && let Err(error) = crate::scheduled_tasks::recover(&state).await
                {
                    tracing::warn!(
                        account_id = %item.account_id,
                        error = %error,
                        "Scheduled task recovery failed"
                    );
                }
                // A manual run arrives as a payload naming the task; an
                // ordinary occurrence is the account's due work.
                if let Some(task_id) = run_now_task_id(item.payload_json.as_deref()) {
                    if let Err((status, code, message)) =
                        crate::scheduled_tasks::run_now(&state, &task_id).await
                    {
                        tracing::warn!(
                            account_id = %item.account_id,
                            task_id = %task_id,
                            status = %status,
                            code = %code,
                            message = %message,
                            "The queued manual run did not start"
                        );
                    }
                } else {
                    crate::scheduled_tasks::reconcile_running(&state).await;
                    crate::scheduled_tasks::watchdog(&state).await;
                    if task_maintenance.due(&item.account_id, crate::now_ms()) {
                        crate::scheduled_tasks::maintenance(&state).await;
                    }
                    crate::scheduled_tasks::start_due(&state).await;
                }
                Ok(WorkDisposition::RescheduleAt(state.next_tasks_at().await))
            }
        })?;

        let bot_base = base_state.clone();
        let bot_recovery = Arc::new(FirstVisit::new());
        let bot_maintenance = Arc::new(CadenceGate::new(
            crate::scheduled_tasks::BOT_MAINTENANCE_INTERVAL_MS,
            false,
        ));
        self.register(KIND_BOTS, move |item| {
            let base_state = bot_base.clone();
            let bot_recovery = bot_recovery.clone();
            let bot_maintenance = bot_maintenance.clone();
            async move {
                let state = account_app_state(&base_state, &item.account_id).await?;
                crate::bots::wakes::reconcile(&state).await;
                if bot_recovery.take(&item.account_id) {
                    crate::bots::program_run::recover(&state).await;
                }
                crate::agents::reconcile(&state).await;
                if bot_maintenance.due(&item.account_id, crate::now_ms()) {
                    crate::scheduled_tasks::run_bot_maintenance(&state).await;
                }
                crate::bots::wakes::start_due(&state).await;
                crate::agents::start_due(&state).await;
                Ok(WorkDisposition::RescheduleAt(state.next_tasks_at().await))
            }
        })?;

        let memory_base = base_state.clone();
        self.register(KIND_MEMORY, move |item| {
            let base_state = memory_base.clone();
            async move {
                let state = account_app_state(&base_state, &item.account_id).await?;
                crate::memory_worker::run_account_work(&state).await?;
                Ok(WorkDisposition::Complete)
            }
        })?;

        let maintenance_base = base_state.clone();
        let memory_sweep = Arc::new(CadenceGate::new(
            crate::memory_worker::MAINTENANCE_SWEEP_MS,
            true,
        ));
        self.register(KIND_MAINTENANCE, move |item| {
            let base_state = maintenance_base.clone();
            let memory_sweep = memory_sweep.clone();
            async move {
                let state = account_app_state(&base_state, &item.account_id).await?;
                let sweep = memory_sweep.due(&item.account_id, crate::now_ms());
                crate::memory_worker::run_account_maintenance(&state, sweep).await;
                Ok(WorkDisposition::RescheduleAt(state.next_tasks_at().await))
            }
        })?;

        let library_base = base_state.clone();
        self.register(KIND_LIBRARY, move |item| {
            let base_state = library_base.clone();
            async move {
                let state = account_app_state(&base_state, &item.account_id).await?;
                crate::library::run_account_maintenance(&state).await;
                Ok(WorkDisposition::Complete)
            }
        })?;

        let coding_base = base_state;
        self.register(KIND_CODING, move |item| {
            let base_state = coding_base.clone();
            async move {
                let state = account_app_state(&base_state, &item.account_id).await?;
                crate::coding::maintenance::run_account_maintenance(&state).await;
                Ok(WorkDisposition::Complete)
            }
        })?;
        Ok(())
    }

    /// Register the scheduled per-account backup.
    ///
    /// The handler writes the account's bundle through the same
    /// export path the operator's backup command uses, so a bundle written
    /// by the scheduler restores exactly like one written by hand.
    pub fn register_backup_handler(
        &mut self,
        base_state: AppState,
        backup_dir: std::path::PathBuf,
    ) -> Result<(), String> {
        let base_state = Arc::new(base_state);
        self.register(KIND_BACKUP, move |item| {
            let base_state = base_state.clone();
            let backup_dir = backup_dir.clone();
            async move {
                crate::scheduled_backup::run_account_backup(&base_state, backup_dir, item).await
            }
        })
    }
}

/// The task a queued manual run names, when the item carries one.
fn run_now_task_id(payload_json: Option<&str>) -> Option<String> {
    let payload = serde_json::from_str::<serde_json::Value>(payload_json?).ok()?;
    payload.get("run_now_task_id")?.as_str().map(str::to_owned)
}

async fn account_app_state(
    base_state: &crate::AppState,
    account_id: &str,
) -> Result<crate::AppState, String> {
    let registry = base_state
        .auth
        .accounts
        .clone()
        .ok_or_else(|| "account registry is unavailable in the worker process".to_owned())?;
    let account = base_state
        .auth
        .control
        .account_by_id(account_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("account {account_id} does not exist"))?;
    let runtime = registry
        .runtime(account_id)
        .await
        .map_err(|error| error.to_string())?;
    Ok(base_state.for_runtime(account_id, &account.role, &runtime))
}

/// Process topology selected by the owner at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkersMode {
    /// Legacy single-host mode; in-process loops may spawn.
    InProcess,
    /// Durable queue worker role; only the fleet may do background work.
    Fleet,
    /// Web-only mode for serve --no-workers; no background work may spawn.
    Disabled,
}

/// Whether legacy in-process background loops should be spawned for a CLI flag.
pub fn workers_enabled(no_workers: bool) -> bool {
    !no_workers
}

/// Whether the legacy process-local scheduler loops are permitted in this mode.
pub fn in_process_loops_enabled(mode: WorkersMode) -> bool {
    mode == WorkersMode::InProcess
}

/// Refuse an unsafe mix of web, in-process and fleet modes rather than silently
/// running two schedulers or background work on a web-only node.
pub fn validate_startup_mode(
    mode: WorkersMode,
    fleet_enabled_elsewhere: bool,
    spawned_loops: &[&str],
) -> Result<(), String> {
    if mode == WorkersMode::InProcess && fleet_enabled_elsewhere {
        return Err(
            "in-process background loops cannot run while the worker fleet is enabled".into(),
        );
    }
    if mode != WorkersMode::InProcess && !spawned_loops.is_empty() {
        return Err(format!(
            "background loops must not spawn in {mode:?} mode: {}",
            spawned_loops.join(", ")
        ));
    }
    Ok(())
}

/// A worker process's liveness snapshot, suitable for readyz.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkerHeartbeat {
    pub node_id: String,
    pub owner_id: String,
    pub last_seen_at_ms: i64,
    pub in_flight_count: usize,
}

/// One serializable queue-depth row for the readiness response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QueueDepthView {
    pub kind: String,
    pub queued: i64,
    pub leased: i64,
    pub failed: i64,
    pub oldest_due_at_ms: Option<i64>,
}

/// Queue and worker fields to merge into the existing readiness response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkerReadiness {
    pub queue_depth: Vec<QueueDepthView>,
    pub oldest_due_age_ms: Option<i64>,
    pub leased_count: i64,
    pub worker_heartbeat: Option<WorkerHeartbeat>,
}

/// Build readiness fields. Stalled becomes true when a kind holds due
/// work (queued, or a lease that has run out) more than five minutes overdue
/// and holds no unexpired lease: overdue work that nothing is claiming is a
/// stalled queue, and the HTTP owner maps that to 503.
///
/// A kind with an unexpired lease is being drained, so an overdue backlog
/// behind it is progress in flight rather than a stall. The scheduled
/// per-account backup is exactly such a backlog: the first projection
/// after an upgrade arms every due account at once, and draining it takes
/// far longer than the stall window.
///
/// A lease that has run out is not a claimant. The claim path reclaims an
/// expired item only for a worker that asks for its kind, so a kind whose
/// worker died keeps its rows in the leased state; counting those rows as
/// a drain would hide the stall readiness exists to report.
pub async fn readiness(
    control: &ControlStore,
    node_id: &str,
    heartbeat: Option<WorkerHeartbeat>,
    now_ms: i64,
) -> Result<(WorkerReadiness, bool), ControlError> {
    let depths = control.queue_depth_for_node(node_id, now_ms).await?;
    let oldest_due_at_ms = depths
        .iter()
        .filter_map(|depth| depth.oldest_due_at_ms)
        .min();
    let oldest_due_age_ms = oldest_due_at_ms.map(|instant| now_ms.saturating_sub(instant).max(0));
    let draining = control
        .leased_kinds_with_live_lease(node_id, now_ms)
        .await?;
    let stalled = depths.iter().any(|depth| {
        !draining.iter().any(|kind| kind == &depth.kind)
            && depth
                .oldest_due_at_ms
                .is_some_and(|due| now_ms.saturating_sub(due).max(0) > STALLED_QUEUE_MS)
    });
    let leased_count = depths.iter().map(|depth| depth.leased).sum();
    Ok((
        WorkerReadiness {
            queue_depth: depths.into_iter().map(queue_depth_view).collect(),
            oldest_due_age_ms,
            leased_count,
            worker_heartbeat: heartbeat,
        },
        stalled,
    ))
}

fn queue_depth_view(depth: QueueDepth) -> QueueDepthView {
    QueueDepthView {
        kind: depth.kind,
        queued: depth.queued,
        leased: depth.leased,
        failed: depth.failed,
        oldest_due_at_ms: depth.oldest_due_at_ms,
    }
}

/// Stable ID for one account's recurring schedule projection.
pub fn schedule_work_item_id(account_id: &str, kind: &str) -> String {
    format!("schedule:{account_id}:{kind}")
}

async fn project_due_schedules_with_hook<F>(
    control: &ControlStore,
    lease_owner: &str,
    kinds: &[String],
    now_ms: i64,
    limit: usize,
    mut before_stage: F,
) -> Result<usize, ControlError>
where
    F: FnMut(ScheduleProjectionStage) -> Result<(), ControlError>,
{
    // The queue carries a backup kind that the schedule index
    // does not hold. The index claims only the kinds it keeps, so a kind
    // outside it is never claimed as a schedule row.
    let schedule_kinds: Vec<String> = kinds
        .iter()
        .filter(|kind| SCHEDULE_KINDS.contains(&kind.as_str()))
        .cloned()
        .collect();
    if schedule_kinds.is_empty() {
        // A worker that claims no schedule kind projects no schedule.
        return Ok(0);
    }
    before_stage(ScheduleProjectionStage::DueScheduleClaim)?;
    let rows = control
        .claim_due_schedules(
            schedule_kinds,
            lease_owner.to_owned(),
            now_ms,
            now_ms.saturating_add(WORK_LEASE_MS),
            limit,
        )
        .await?;
    let account_ids: Vec<String> = rows.iter().map(|row| row.account_id.clone()).collect();
    let placement_rows = if account_ids.is_empty() {
        Vec::new()
    } else {
        if let Err(error) = before_stage(ScheduleProjectionStage::PlacementRead) {
            release_claimed_schedules(control, &rows, lease_owner, now_ms).await;
            return Err(error);
        }
        match control.placements_for_accounts(&account_ids).await {
            Ok(placements) => placements,
            Err(error) => {
                release_claimed_schedules(control, &rows, lease_owner, now_ms).await;
                return Err(error);
            }
        }
    };
    let placements: HashMap<String, _> = placement_rows
        .into_iter()
        .map(|placement| (placement.account_id.clone(), placement))
        .collect();
    let ids: Vec<String> = rows
        .iter()
        .map(|row| schedule_work_item_id(&row.account_id, &row.kind))
        .collect();
    let existing_rows = if ids.is_empty() {
        Vec::new()
    } else {
        if let Err(error) = before_stage(ScheduleProjectionStage::ExistingWorkRead) {
            release_claimed_schedules(control, &rows, lease_owner, now_ms).await;
            return Err(error);
        }
        match control.work_items_by_ids(&ids).await {
            Ok(items) => items,
            Err(error) => {
                release_claimed_schedules(control, &rows, lease_owner, now_ms).await;
                return Err(error);
            }
        }
    };
    let existing: HashMap<String, WorkItem> = existing_rows
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect();

    let mut queued = Vec::new();
    for row in &rows {
        let Some(placement) = placements.get(&row.account_id) else {
            let _ = control
                .release_schedule(&row.account_id, &row.kind, lease_owner, now_ms)
                .await;
            continue;
        };
        if matches!(placement.state.as_str(), "moving" | "unreachable") {
            let _ = control
                .release_schedule(&row.account_id, &row.kind, lease_owner, now_ms)
                .await;
            continue;
        }
        let id = schedule_work_item_id(&row.account_id, &row.kind);
        if existing.get(&id).is_some_and(|item| {
            !matches!(
                item.state,
                WorkItemState::Done | WorkItemState::Cancelled | WorkItemState::Failed
            )
        }) {
            continue;
        }
        queued.push(WorkItem {
            id,
            kind: row.kind.clone(),
            account_id: row.account_id.clone(),
            node_id: placement.node_id.clone(),
            due_at_ms: row.next_at_ms,
            state: WorkItemState::Queued,
            attempts: 0,
            lease_owner: None,
            lease_until_ms: None,
            payload_json: None,
            last_error: None,
            updated_at_ms: now_ms,
        });
        // The schedule lease remains until expiry; the stable work id makes
        // a repeated projection idempotent without a per-row queue read.
    }
    let projected = queued.len();
    if !queued.is_empty() {
        if let Err(error) = before_stage(ScheduleProjectionStage::Enqueue) {
            release_claimed_schedules(control, &rows, lease_owner, now_ms).await;
            return Err(error);
        }
        if let Err(error) = control.enqueue_work_items(&queued).await {
            release_claimed_schedules(control, &rows, lease_owner, now_ms).await;
            return Err(error);
        }
    }
    Ok(projected)
}

async fn release_claimed_schedules(
    control: &ControlStore,
    rows: &[eggui_control::DueSchedule],
    lease_owner: &str,
    now_ms: i64,
) {
    for row in rows {
        if let Err(error) = control
            .release_schedule(&row.account_id, &row.kind, lease_owner, now_ms)
            .await
        {
            tracing::warn!(
                account_id = %row.account_id,
                kind = %row.kind,
                error = %error,
                "Could not release schedule claim after projection failure"
            );
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScheduleProjectionStage {
    AccountPage,
    AccountSelection,
    ScheduleSeed,
    DueScheduleClaim,
    PlacementRead,
    ExistingWorkRead,
    Enqueue,
}

/// Seed and project one bounded account page. The cursor is process memory; a
/// restart safely begins at the first page because seeding is idempotent.
pub async fn reconcile_due_schedules_page(
    control: &ControlStore,
    lease_owner: &str,
    kinds: &[String],
    now_ms: i64,
    limit: usize,
    cursor: &mut Option<String>,
) -> Result<usize, ControlError> {
    reconcile_due_schedules_page_hook(control, lease_owner, kinds, now_ms, limit, cursor, |_| {
        Ok(())
    })
    .await
}

async fn reconcile_due_schedules_page_hook<F>(
    control: &ControlStore,
    lease_owner: &str,
    kinds: &[String],
    now_ms: i64,
    limit: usize,
    cursor: &mut Option<String>,
    mut before_stage: F,
) -> Result<usize, ControlError>
where
    F: FnMut(ScheduleProjectionStage) -> Result<(), ControlError>,
{
    if limit == 0 {
        return Ok(0);
    }
    before_stage(ScheduleProjectionStage::AccountPage)?;
    let page = control.list_accounts_page(limit, cursor.as_deref()).await?;
    let next_cursor = page.next_cursor;
    let ids: Vec<String> = page
        .items
        .iter()
        .map(|account| account.id.clone())
        .collect();
    before_stage(ScheduleProjectionStage::AccountSelection)?;
    let serviceable = control.accounts_to_service_among(&ids).await?;
    let serviceable_ids: Vec<String> = serviceable.into_iter().map(|account| account.id).collect();
    if !serviceable_ids.is_empty() {
        before_stage(ScheduleProjectionStage::ScheduleSeed)?;
        control
            .seed_account_schedules_bulk(&serviceable_ids, now_ms)
            .await?;
    }
    let projected =
        project_due_schedules_with_hook(control, lease_owner, kinds, now_ms, limit, |stage| {
            before_stage(stage)
        })
        .await?;
    *cursor = next_cursor;
    Ok(projected)
}

/// Reconcile one bounded page (retained for callers without persistent state).
#[cfg(test)]
pub async fn reconcile_due_schedules(
    control: &ControlStore,
    lease_owner: &str,
    kinds: &[String],
    now_ms: i64,
    limit: usize,
) -> Result<usize, ControlError> {
    reconcile_due_schedules_page(control, lease_owner, kinds, now_ms, limit, &mut None).await
}

/// Project an immediate account operation (for example, an explicit run-now)
/// without opening account data on the producer. False means that no usable
/// placement exists; the caller must not run the work locally as a fallback.
pub async fn enqueue_for_placed_account(
    control: &ControlStore,
    account_id: &str,
    kind: &str,
    due_at_ms: i64,
    payload_json: Option<String>,
) -> Result<bool, ControlError> {
    let Some(placement) = control.placement_for(account_id).await? else {
        return Ok(false);
    };
    if matches!(placement.state.as_str(), "moving" | "unreachable") {
        return Ok(false);
    }
    let now = eggui_control::now_ms();
    control
        .enqueue_work_item(&WorkItem {
            id: format!("event:{account_id}:{kind}:{due_at_ms}"),
            kind: kind.to_owned(),
            account_id: account_id.to_owned(),
            node_id: placement.node_id,
            due_at_ms,
            state: WorkItemState::Queued,
            attempts: 0,
            lease_owner: None,
            lease_until_ms: None,
            payload_json,
            last_error: None,
            updated_at_ms: now,
        })
        .await?;
    Ok(true)
}

/// A bounded fleet serving one placement node.
pub struct WorkerFleet {
    control: Arc<ControlStore>,
    node_id: String,
    owner_id: String,
    enabled_kinds: Vec<String>,
    concurrency_limit: usize,
    timings: FleetTimings,
    handlers: HashMap<String, WorkHandler>,
    placement: PlacementGuard,
    shutdown: CancellationToken,
    heartbeat: tokio::sync::RwLock<WorkerHeartbeat>,
    task: tokio::sync::Mutex<Option<JoinHandle<()>>>,
}

impl WorkerFleet {
    /// Build a fleet with the production timing defaults. Every enabled kind
    /// must have an explicit handler, and the owner is unique across restarts
    /// of the same node process.
    pub fn new(
        control: Arc<ControlStore>,
        node_id: impl Into<String>,
        enabled_kinds: impl IntoIterator<Item = String>,
        concurrency_limit: usize,
        registry: KindRegistry,
    ) -> Result<Self, String> {
        Self::new_with_timings(
            control,
            node_id,
            enabled_kinds,
            concurrency_limit,
            registry,
            FleetTimings::default(),
        )
    }

    /// Build a fleet with explicit lease, renewal, poll and drain timings.
    ///
    /// [`WorkerFleet::new`] uses [`FleetTimings::default`]; tests shorten the
    /// lease and cadence to exercise long-running handlers.
    pub fn new_with_timings(
        control: Arc<ControlStore>,
        node_id: impl Into<String>,
        enabled_kinds: impl IntoIterator<Item = String>,
        concurrency_limit: usize,
        registry: KindRegistry,
        timings: FleetTimings,
    ) -> Result<Self, String> {
        let node_id = node_id.into();
        if concurrency_limit == 0 {
            return Err("worker concurrency limit must be at least one".into());
        }
        let mut kinds = Vec::new();
        for kind in enabled_kinds {
            if !WORKER_KINDS.contains(&kind.as_str()) {
                return Err(format!("unknown worker kind: {kind}"));
            }
            if !registry.handlers.contains_key(&kind) {
                return Err(format!("no per-account handler registered for {kind}"));
            }
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        if kinds.is_empty() {
            return Err("a worker fleet must enable at least one kind".into());
        }
        let owner_id = format!(
            "{}-{}-{}",
            node_id,
            std::process::id(),
            uuid::Uuid::new_v4()
        );
        let placement = PlacementGuard::new(control.clone(), node_id.clone());
        Ok(Self {
            control,
            node_id: node_id.clone(),
            owner_id: owner_id.clone(),
            enabled_kinds: kinds,
            concurrency_limit,
            timings,
            handlers: registry.handlers,
            placement,
            shutdown: CancellationToken::new(),
            heartbeat: tokio::sync::RwLock::new(WorkerHeartbeat {
                node_id,
                owner_id,
                last_seen_at_ms: eggui_control::now_ms(),
                in_flight_count: 0,
            }),
            task: tokio::sync::Mutex::new(None),
        })
    }

    fn poll_delay_ms(&self) -> i64 {
        (self.timings.poll_interval.as_millis() as i64).max(1)
    }

    /// The node this fleet serves.
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// Unique work-lease owner (node id, pid, and a random suffix).
    pub fn owner_id(&self) -> &str {
        &self.owner_id
    }

    /// Current heartbeat snapshot for readyz.
    pub async fn heartbeat(&self) -> WorkerHeartbeat {
        self.heartbeat.read().await.clone()
    }

    /// Start the single claim loop. Calling it twice is an error.
    pub async fn start(self: &Arc<Self>) -> Result<(), String> {
        let mut task = self.task.lock().await;
        if task.is_some() {
            return Err("worker fleet has already started".into());
        }
        let fleet = self.clone();
        *task = Some(tokio::spawn(async move { fleet.run_loop().await }));
        Ok(())
    }

    /// Stop claiming immediately and wait for the claim loop's ten-second
    /// bounded drain. Active account leases are explicitly released on finish
    /// and also released by a guard if the drain must abort a handler.
    pub async fn drain(&self) {
        self.shutdown.cancel();
        let task = self.task.lock().await.take();
        if let Some(task) = task {
            let _ = task.await;
        }
    }

    /// Claim one item per enabled kind in rotating order before giving any
    /// kind a second slot. The bounded per-kind queries cost at most
    /// `available * enabled_kinds` control calls per poll.
    async fn claim_fair_work_items(
        &self,
        available: usize,
        next_kind: &mut usize,
        now_ms: i64,
    ) -> Result<Vec<WorkItem>, ControlError> {
        let mut claimed = Vec::new();
        let kind_count = self.enabled_kinds.len();
        while claimed.len() < available {
            let start = *next_kind % kind_count;
            let mut found = None;
            for offset in 0..kind_count {
                let index = (start + offset) % kind_count;
                let kind = vec![self.enabled_kinds[index].clone()];
                let items = self
                    .control
                    .claim_work_items(
                        &self.node_id,
                        &self.owner_id,
                        &kind,
                        1,
                        now_ms,
                        self.timings.work_lease_ms,
                    )
                    .await?;
                if let Some(item) = items.into_iter().next() {
                    found = Some(item);
                    break;
                }
            }
            let Some(item) = found else { break };
            claimed.push(item);
            // Rotate the starting kind even when only one kind currently has
            // due work, so a newly-due kind is not perpetually checked last.
            *next_kind = (start + 1) % kind_count;
        }
        Ok(claimed)
    }

    async fn run_loop(self: Arc<Self>) {
        let mut tasks: JoinSet<()> = JoinSet::new();
        let mut active_accounts: HashSet<String> = HashSet::new();
        let mut task_accounts: HashMap<tokio::task::Id, String> = HashMap::new();
        let mut next_kind = 0usize;
        let retention_days = work_item_retention_days_from_env();
        let mut next_retention_sweep = Instant::now() + Duration::from_secs(3600);
        loop {
            if self.shutdown.is_cancelled() {
                break;
            }
            if Instant::now() >= next_retention_sweep {
                next_retention_sweep = Instant::now() + Duration::from_secs(3600);
                let cutoff = eggui_control::now_ms()
                    .saturating_sub((retention_days as i64).saturating_mul(86_400_000));
                for _ in 0..4 {
                    match self
                        .control
                        .delete_terminal_work_items(&self.node_id, cutoff, 500)
                        .await
                    {
                        Ok(removed) if removed > 0 => {}
                        Ok(_) => break,
                        Err(error) => {
                            tracing::warn!(node_id = %self.node_id, error = %error, "Terminal work-item retention sweep failed");
                            break;
                        }
                    }
                }
            }
            let available = self.concurrency_limit.saturating_sub(tasks.len());
            if available > 0 {
                let claim = tokio::select! {
                    _ = self.shutdown.cancelled() => break,
                    result = self.claim_fair_work_items(available, &mut next_kind, eggui_control::now_ms()) => result,
                };
                match claim {
                    Ok(items) => {
                        for item in items {
                            let account_id = item.account_id.clone();
                            if !active_accounts.insert(account_id.clone()) {
                                let now = eggui_control::now_ms();
                                let _ = self
                                    .control
                                    .reschedule_work_item(
                                        &item.id,
                                        &self.owner_id,
                                        item.attempts,
                                        now.saturating_add(self.poll_delay_ms()),
                                        now,
                                    )
                                    .await;
                                continue;
                            }
                            let fleet = self.clone();
                            let handle = tasks.spawn(async move {
                                fleet.process_item(item).await;
                            });
                            task_accounts.insert(handle.id(), account_id);
                        }
                    }
                    Err(error) => {
                        tracing::warn!(node_id = %self.node_id, error = %error, "Worker queue claim failed");
                    }
                }
            }
            self.update_heartbeat(tasks.len()).await;
            tokio::select! {
                _ = self.shutdown.cancelled() => break,
                joined = tasks.join_next_with_id(), if !tasks.is_empty() => {
                    match joined {
                        Some(Ok((task_id, ()))) => {
                            release_task_account(task_id, &mut task_accounts, &mut active_accounts);
                        }
                        Some(Err(error)) => {
                            release_task_account(error.id(), &mut task_accounts, &mut active_accounts);
                        }
                        None => {}
                    }
                }
                _ = tokio::time::sleep(self.timings.poll_interval) => {}
            }
        }

        let drain = async {
            while let Some(joined) = tasks.join_next_with_id().await {
                match joined {
                    Ok((task_id, ())) => {
                        release_task_account(task_id, &mut task_accounts, &mut active_accounts);
                    }
                    Err(error) => {
                        release_task_account(error.id(), &mut task_accounts, &mut active_accounts);
                    }
                }
                self.update_heartbeat(tasks.len()).await;
            }
        };
        if timeout(self.timings.drain_timeout, drain).await.is_err() {
            tasks.abort_all();
            while let Some(joined) = tasks.join_next_with_id().await {
                match joined {
                    Ok((task_id, ())) => {
                        release_task_account(task_id, &mut task_accounts, &mut active_accounts);
                    }
                    Err(error) => {
                        release_task_account(error.id(), &mut task_accounts, &mut active_accounts);
                    }
                }
            }
            task_accounts.clear();
            active_accounts.clear();
        }
        self.update_heartbeat(0).await;
    }

    async fn process_item(&self, item: WorkItem) {
        match self.placement.check(&item.account_id, None).await {
            Ok(()) => {}
            Err(OwnershipRefusal::WrongNode { owning_node }) => {
                // Re-partition the stable item before any account store can be
                // opened. This node never falls back to local execution, and
                // the redirect is fenced by this claim's owner and attempt so a
                // stale redirect cannot overwrite a row another worker
                // reclaimed in the meantime.
                let now = eggui_control::now_ms();
                match self
                    .control
                    .redirect_work_item(&item.id, &self.owner_id, item.attempts, &owning_node, now)
                    .await
                {
                    Ok(true) => {}
                    Ok(false) => {
                        tracing::warn!(
                            item_id = %item.id,
                            attempts = item.attempts,
                            "Work item redirect was fenced out by a newer claim"
                        );
                    }
                    Err(error) => {
                        tracing::warn!(
                            item_id = %item.id,
                            error = %error,
                            "Could not redirect work to its placement node"
                        );
                    }
                }
                return;
            }
            Err(refusal) => {
                let now = eggui_control::now_ms();
                let _ = self
                    .control
                    .reschedule_work_item(
                        &item.id,
                        &self.owner_id,
                        item.attempts,
                        now.saturating_add(self.poll_delay_ms()),
                        now,
                    )
                    .await;
                tracing::warn!(item_id = %item.id, refusal = ?refusal, "Worker refused unplaced or unavailable account");
                return;
            }
        }

        let now = eggui_control::now_ms();
        match self
            .control
            .acquire_account_lease(
                &item.account_id,
                &self.owner_id,
                now,
                self.timings.account_lease_ms,
            )
            .await
        {
            Ok(true) => {}
            Ok(false) => {
                let _ = self
                    .control
                    .reschedule_work_item(
                        &item.id,
                        &self.owner_id,
                        item.attempts,
                        now.saturating_add(self.poll_delay_ms()),
                        now,
                    )
                    .await;
                return;
            }
            Err(error) => {
                let _ = self
                    .control
                    .fail_work_item(
                        &item.id,
                        &self.owner_id,
                        item.attempts,
                        &error.to_string(),
                        now,
                    )
                    .await;
                return;
            }
        }

        let account_lease = AccountLeaseGuard::new(
            self.control.clone(),
            item.account_id.clone(),
            self.owner_id.clone(),
        );
        let handler = self
            .handlers
            .get(&item.kind)
            .expect("enabled kinds are validated at fleet construction")
            .clone();
        let mut work = Box::pin(handler(item.clone()));
        enum RunOutcome {
            Finished(Result<WorkDisposition, String>),
            LeaseLost,
        }
        let outcome = loop {
            tokio::select! {
                result = &mut work => break RunOutcome::Finished(result),
                _ = tokio::time::sleep(self.timings.renewal_interval) => {
                    let now = eggui_control::now_ms();
                    match self.control.renew_work_item_lease(
                        &item.id,
                        &self.owner_id,
                        item.attempts,
                        now,
                        self.timings.work_lease_ms,
                    ).await {
                        Ok(true) => {}
                        Ok(false) => {
                            tracing::warn!(
                                item_id = %item.id,
                                attempts = item.attempts,
                                "Work item lease was lost while the handler was running"
                            );
                            break RunOutcome::LeaseLost;
                        }
                        Err(error) => {
                            tracing::warn!(
                                item_id = %item.id,
                                attempts = item.attempts,
                                error = %error,
                                "Work item lease renewal failed while the handler was running"
                            );
                            break RunOutcome::LeaseLost;
                        }
                    }
                    match self.control.acquire_account_lease(
                        &item.account_id,
                        &self.owner_id,
                        now,
                        self.timings.account_lease_ms,
                    ).await {
                        Ok(true) => {}
                        Ok(false) => {
                            tracing::warn!(
                                item_id = %item.id,
                                account_id = %item.account_id,
                                "Account lease was lost while the work item was running"
                            );
                            break RunOutcome::LeaseLost;
                        }
                        Err(error) => {
                            tracing::warn!(
                                item_id = %item.id,
                                account_id = %item.account_id,
                                error = %error,
                                "Account lease renewal failed while the work item was running"
                            );
                            break RunOutcome::LeaseLost;
                        }
                    }
                }
            }
        };
        let outcome = match outcome {
            RunOutcome::Finished(result) => result,
            RunOutcome::LeaseLost => {
                drop(work);
                account_lease.release().await;
                return;
            }
        };
        let now = eggui_control::now_ms();
        match outcome {
            Ok(WorkDisposition::Complete) => {
                match self
                    .control
                    .complete_work_item(&item.id, &self.owner_id, item.attempts, now)
                    .await
                {
                    Ok(true) => {}
                    Ok(false) => {
                        tracing::warn!(
                            item_id = %item.id,
                            attempts = item.attempts,
                            "Work completion lost its lease claim"
                        );
                    }
                    Err(error) => {
                        tracing::warn!(item_id = %item.id, error = %error, "Work completion failed");
                    }
                }
            }
            Ok(WorkDisposition::RescheduleAt(next_due_at_ms)) => {
                match self
                    .control
                    .reschedule_work_item(
                        &item.id,
                        &self.owner_id,
                        item.attempts,
                        next_due_at_ms,
                        now,
                    )
                    .await
                {
                    Ok(true) => {
                        if SCHEDULE_KINDS.contains(&item.kind.as_str())
                            && let Err(error) = self
                                .control
                                .upsert_schedule(&item.account_id, &item.kind, next_due_at_ms, now)
                                .await
                        {
                            tracing::warn!(item_id = %item.id, error = %error, "Could not advance the schedule after a worker run");
                        }
                    }
                    Ok(false) => {
                        tracing::warn!(
                            item_id = %item.id,
                            attempts = item.attempts,
                            "Work reschedule lost its lease claim"
                        );
                    }
                    Err(error) => {
                        tracing::warn!(item_id = %item.id, error = %error, "Work reschedule failed");
                    }
                }
            }
            Ok(WorkDisposition::Fail { error, retry_at_ms }) => {
                // A failed backup keeps its error on the item and
                // waits a full interval before the next attempt. The item
                // is re-armed rather than failed, so a broken account keeps
                // trying at its own interval and stays visible in the
                // queue view with the reason it failed.
                match self
                    .control
                    .rearm_work_item(
                        &item.id,
                        &self.owner_id,
                        item.attempts,
                        retry_at_ms,
                        &error,
                        now,
                    )
                    .await
                {
                    Ok(true) => {}
                    Ok(false) => {
                        tracing::warn!(
                            item_id = %item.id,
                            attempts = item.attempts,
                            "The failed work item lost its lease claim and was not re-armed"
                        );
                    }
                    Err(error) => {
                        tracing::warn!(item_id = %item.id, error = %error, "The failed work item could not be re-armed");
                    }
                }
            }
            Err(error) => {
                match self
                    .control
                    .fail_work_item(&item.id, &self.owner_id, item.attempts, &error, now)
                    .await
                {
                    Ok(true) => {}
                    Ok(false) => {
                        tracing::warn!(
                            item_id = %item.id,
                            attempts = item.attempts,
                            "Work failure lost its lease claim"
                        );
                    }
                    Err(error) => {
                        tracing::warn!(item_id = %item.id, error = %error, "Recording the work failure failed");
                    }
                }
            }
        }
        // The existing transactional account-side task/run claim absorbs a
        // crash or an expired queue lease, so a repeated occurrence never
        // creates a second task run.
        account_lease.release().await;
    }

    async fn update_heartbeat(&self, in_flight_count: usize) {
        let mut heartbeat = self.heartbeat.write().await;
        heartbeat.last_seen_at_ms = eggui_control::now_ms();
        heartbeat.in_flight_count = in_flight_count;
    }
}

fn release_task_account(
    task_id: tokio::task::Id,
    task_accounts: &mut HashMap<tokio::task::Id, String>,
    active_accounts: &mut HashSet<String>,
) {
    if let Some(account_id) = task_accounts.remove(&task_id) {
        active_accounts.remove(&account_id);
    }
}

struct AccountLeaseGuard {
    control: Arc<ControlStore>,
    account_id: String,
    owner_id: String,
    active: bool,
}

impl AccountLeaseGuard {
    fn new(control: Arc<ControlStore>, account_id: String, owner_id: String) -> Self {
        Self {
            control,
            account_id,
            owner_id,
            active: true,
        }
    }

    async fn release(mut self) {
        let _ = self
            .control
            .release_account_lease(&self.account_id, &self.owner_id)
            .await;
        self.active = false;
    }
}

impl Drop for AccountLeaseGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let control = self.control.clone();
        let account_id = self.account_id.clone();
        let owner_id = self.owner_id.clone();
        drop(runtime.spawn(async move {
            let _ = control.release_account_lease(&account_id, &owner_id).await;
        }));
    }
}

/// List queue rows for an admin view. The HTTP owner enforces ServerRead.
pub async fn list_items(
    control: &ControlStore,
    filter: &WorkItemFilter,
) -> Result<Vec<WorkItem>, ControlError> {
    control.list_work_items(filter).await
}

/// Reset a terminal failed item to queued state. Returns false when no failed
/// item with this id exists.
pub async fn retry(control: &ControlStore, item_id: &str) -> Result<bool, ControlError> {
    let failed = control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: None,
            account_id: None,
            state: Some(WorkItemState::Failed),
            limit: None,
        })
        .await?;
    let Some(mut item) = failed.into_iter().find(|item| item.id == item_id) else {
        return Ok(false);
    };
    let now = eggui_control::now_ms();
    item.state = WorkItemState::Queued;
    item.attempts = 0;
    item.due_at_ms = now;
    item.lease_owner = None;
    item.lease_until_ms = None;
    item.last_error = None;
    item.updated_at_ms = now;
    control.enqueue_work_item(&item).await?;
    Ok(true)
}

/// Cancel an item and clear its queue lease.
pub async fn cancel(control: &ControlStore, item_id: &str) -> Result<bool, ControlError> {
    control.cancel_work_item(item_id).await
}

/// Aggregate queue depth for the admin view.
pub async fn queue_depth(control: &ControlStore) -> Result<Vec<QueueDepth>, ControlError> {
    control.queue_depth(eggui_control::now_ms()).await
}

#[cfg(test)]
mod gate;
