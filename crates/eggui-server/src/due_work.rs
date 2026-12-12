//! H009: due-work leases for the worker loops.
//!
//! Each loop used to enumerate every serviceable account on every tick, which
//! paid a runtime open per account per tick: the store and its migrations, the
//! provider file and the MCP configuration. The control plane answers instead.
//! One bounded query returns the accounts whose work of one kind is due, under a
//! lease, and the loop writes the row's next instant when it is done.
//!
//! The lease is what makes the same index safe for one process today and for a
//! worker fleet in H013: a second claim waits for the lease to expire, and the
//! owner is recorded even in a single-process build. Advancing a row is the last
//! step of a successful visit, so a crash after the work but before the advance
//! repeats the visit, which the existing transactional task claim absorbs.
//!
//! Two bounds keep a missed producer from becoming a lost occurrence. A loop
//! never advances a row further than `SAFETY_MS`, and `seed_missing_schedules`
//! gives every account a row on the first start after the migration.

use eggui_control::{DueSchedule, SCHEDULE_KINDS};

use crate::{AppState, now_ms};

/// The schedule kind the scheduled-task loop consumes. The migration stores
/// six; this server consumes one today and H013 adopts the rest, so the seeding
/// pass writes all six rather than one.
pub(crate) const KIND_TASKS: &str = "tasks";
/// The library maintenance loop.
pub(crate) const KIND_LIBRARY: &str = "library";
/// The memory extraction and memory maintenance loops.
pub(crate) const KIND_MEMORY: &str = "memory";
/// The coding workspace maintenance loop.
pub(crate) const KIND_CODING: &str = "coding";

/// The loop a kind is recorded under, so a due tick keeps the H006 metrics.
fn loop_label(kind: &str) -> eggui_core::metrics::ScheduleLoop {
    use eggui_core::metrics::ScheduleLoop;
    match kind {
        KIND_LIBRARY => ScheduleLoop::Library,
        KIND_MEMORY => ScheduleLoop::Memory,
        KIND_CODING => ScheduleLoop::Coding,
        _ => ScheduleLoop::Tasks,
    }
}

/// How long a claimed row stays invisible to every other loop and process.
pub(crate) const LEASE_MS: i64 = 60_000;

/// The longest an idle account may go unvisited. It bounds a producer that was
/// missed, and it is the cadence an account with nothing scheduled is given.
pub(crate) const SAFETY_MS: i64 = 60_000;

/// The cadence for an account with a task run in flight, so a crashed run is
/// recovered as quickly as the unbatched tick recovered it.
pub(crate) const ACTIVE_MS: i64 = 15_000;

/// Rows claimed per tick. Bounded so one tick cannot open the whole host.
pub(crate) const BATCH: usize = 32;

/// The lease owner. One process is one owner, and a test harness that forks has
/// a different pid, so a two-process lease can be asserted.
pub(crate) fn lease_owner() -> String {
    format!("pid-{}", std::process::id())
}

/// One account due for one kind, with the lease that made it visible.
pub(crate) struct DueVisit {
    pub(crate) state: AppState,
    row: Option<DueSchedule>,
}

impl DueVisit {
    /// Complete the visit and give the row its next instant.
    ///
    /// A single-account process has no row, so this is the no-op that leaves
    /// the loop behaving exactly as it did before the index existed.
    pub(crate) async fn finish(self, next_at_ms: i64) {
        let Some(row) = self.row else {
            return;
        };
        let now = now_ms();
        let _ = self
            .state
            .auth
            .control
            .advance_schedule(
                &row.account_id,
                &row.kind,
                &lease_owner(),
                next_at_ms.max(now),
                now,
            )
            .await;
    }

    /// Give the row back without advancing it, so the next tick retries it.
    pub(crate) async fn release(self) {
        let Some(row) = self.row else {
            return;
        };
        let _ = self
            .state
            .auth
            .control
            .release_schedule(&row.account_id, &row.kind, &lease_owner(), now_ms())
            .await;
    }
}

impl AppState {
    /// The accounts whose work of one kind is due now.
    ///
    /// A single-account process has no registry and therefore no index to
    /// consult, so the loop gets its one state every tick, exactly as before.
    /// A hosted process claims a bounded batch under a lease.
    pub(crate) async fn due_visits(&self, kind: &str) -> Vec<DueVisit> {
        let started = std::time::Instant::now();
        let visits = self.due_visits_inner(kind).await;
        // H006 keeps its numbers: a due tick records how many rows were due and
        // how many accounts it opened, under the same loop label as before.
        let metrics = eggui_core::metrics::global();
        let label = loop_label(kind);
        metrics.scheduler_due_total.add(label, visits.len() as u64);
        metrics
            .scheduler_accounts_visited_total
            .add(label, visits.len() as u64);
        metrics
            .scheduler_tick_duration_ms
            .observe_ms(label, started.elapsed().as_secs_f64() * 1000.0);
        visits
    }

    async fn due_visits_inner(&self, kind: &str) -> Vec<DueVisit> {
        let Some(registry) = self.auth.accounts.clone() else {
            return vec![DueVisit {
                state: self.clone(),
                row: None,
            }];
        };
        let now = now_ms();
        let owner = lease_owner();
        let Ok(rows) = self
            .auth
            .control
            .claim_due_schedules(
                vec![kind.to_owned()],
                owner.clone(),
                now,
                now + LEASE_MS,
                BATCH,
            )
            .await
        else {
            tracing::warn!(kind, "The due schedule could not be read.");
            return Vec::new();
        };
        if rows.is_empty() {
            return Vec::new();
        }
        let Ok(accounts) = registry.service_accounts().await else {
            tracing::warn!(kind, "The serviceable accounts could not be read.");
            return Vec::new();
        };
        let mut visits = Vec::with_capacity(rows.len());
        for row in rows {
            let Some(account) = accounts.iter().find(|account| account.id == row.account_id) else {
                // The account was disabled or removed between the claim and the
                // open. Advancing past it keeps it out of the next batch.
                let _ = self
                    .auth
                    .control
                    .advance_schedule(&row.account_id, &row.kind, &owner, now + SAFETY_MS, now)
                    .await;
                continue;
            };
            match registry.runtime(&row.account_id).await {
                Ok(runtime) => visits.push(DueVisit {
                    state: self.for_runtime(&row.account_id, &account.role, &runtime),
                    row: Some(row),
                }),
                Err(error) => {
                    tracing::warn!(
                        account_id = %row.account_id,
                        error = %error,
                        "The account runtime could not be opened."
                    );
                    let _ = self
                        .auth
                        .control
                        .advance_schedule(&row.account_id, &row.kind, &owner, now + SAFETY_MS, now)
                        .await;
                }
            }
        }
        visits
    }

    /// When the tasks loop must see this account again.
    ///
    /// A run in flight is revisited at the tick cadence. Otherwise the account's
    /// next task occurrence or bot wake decides, capped by the safety cadence so
    /// that a producer this server does not know about costs a minute rather
    /// than a day.
    pub(crate) async fn next_tasks_at(&self) -> i64 {
        let now = now_ms();
        let running = self
            .store
            .running_scheduled_task_run_count()
            .await
            .unwrap_or(0);
        if running > 0 {
            return now + ACTIVE_MS;
        }
        match self.store.next_schedule_instant().await {
            Ok(Some(at)) => at.clamp(now + 1, now + SAFETY_MS),
            _ => now + SAFETY_MS,
        }
    }

    /// Pull this account's tasks row to its new next instant.
    ///
    /// A producer that creates, changes, deletes or runs a task, or enqueues a
    /// bot wake, calls this so the loop wakes at the occurrence instead of
    /// waiting out the safety cadence.
    pub(crate) async fn reschedule_tasks(&self) {
        if self.auth.accounts.is_none() {
            return;
        }
        let now = now_ms();
        let next = self.next_tasks_at().await;
        let _ = self
            .auth
            .control
            .upsert_schedule(&self.account_id, KIND_TASKS, next, now)
            .await;
    }

    /// Pull this account's row for one kind to now.
    ///
    /// The cadence-driven kinds have no next occurrence to compute: work appears
    /// inside the account's own database. A producer that creates such work
    /// calls this so the loop visits at the next poll instead of waiting out the
    /// safety cadence.
    pub(crate) async fn reschedule_kind(&self, kind: &str) {
        if self.auth.accounts.is_none() {
            return;
        }
        let now = now_ms();
        let _ = self
            .auth
            .control
            .upsert_schedule(&self.account_id, kind, now, now)
            .await;
    }

    /// Give every account a row for every kind it has none for.
    ///
    /// An installation whose accounts predate the index would otherwise have no
    /// rows at all, and the due query can only return rows that exist. The pass
    /// is idempotent, so an interrupted run resumes on the next start, and it
    /// logs a count and never an account name.
    pub(crate) async fn seed_missing_schedules(&self) {
        if self.auth.accounts.is_none() {
            return;
        }
        let now = now_ms();
        let mut seeded = 0usize;
        for kind in SCHEDULE_KINDS {
            let Ok(accounts) = self.auth.control.accounts_without_schedule(kind).await else {
                continue;
            };
            for account_id in accounts {
                if self
                    .auth
                    .control
                    .upsert_schedule(&account_id, kind, now, now)
                    .await
                    .is_ok()
                {
                    seeded += 1;
                }
            }
        }
        if seeded > 0 {
            tracing::info!(seeded, kind = "all", "Account schedules seeded");
        }
    }
}
