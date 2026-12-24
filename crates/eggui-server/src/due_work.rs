//! Due-work leases for the worker loops.
//!
//! Each loop used to enumerate every serviceable account on every tick, which
//! paid a runtime open per account per tick: the store and its migrations, the
//! provider file and the MCP configuration. The control plane answers instead.
//! One bounded query returns the accounts whose work of one kind is due, under a
//! lease, and the loop writes the row's next instant when it is done.
//!
//! The lease is what makes the same index safe for one process today and for a
//! worker fleet: a second claim waits for the lease to expire, and the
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
/// six; this server consumes one today, but the seeding pass writes all six
/// rather than one so the remaining kinds stay available.
pub(crate) const KIND_TASKS: &str = "tasks";
/// The library maintenance loop.
pub(crate) const KIND_LIBRARY: &str = "library";
/// The memory extraction loop.
pub(crate) const KIND_MEMORY: &str = "memory";
/// The memory maintenance loop.
pub(crate) const KIND_MAINTENANCE: &str = "maintenance";
/// The coding workspace maintenance loop.
pub(crate) const KIND_CODING: &str = "coding";

/// The loop a kind is recorded under, so a due tick keeps the metrics.
fn loop_label(kind: &str) -> eggui_core::metrics::ScheduleLoop {
    use eggui_core::metrics::ScheduleLoop;
    match kind {
        KIND_LIBRARY => ScheduleLoop::Library,
        KIND_MEMORY => ScheduleLoop::Memory,
        KIND_MAINTENANCE => ScheduleLoop::Maintenance,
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
        let (due, visits) = self.due_visits_inner(kind).await;
        // The metrics keep their numbers: a due tick records how many rows were due and
        // how many accounts it opened, under the same loop label as before.
        let metrics = eggui_core::metrics::global();
        let label = loop_label(kind);
        metrics.scheduler_due_total.add(label, due as u64);
        metrics
            .scheduler_accounts_visited_total
            .add(label, visits.len() as u64);
        metrics
            .scheduler_tick_duration_ms
            .observe_ms(label, started.elapsed().as_secs_f64() * 1000.0);
        visits
    }

    async fn due_visits_inner(&self, kind: &str) -> (usize, Vec<DueVisit>) {
        let Some(registry) = self.auth.accounts.clone() else {
            return (
                1,
                vec![DueVisit {
                    state: self.clone(),
                    row: None,
                }],
            );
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
            return (0, Vec::new());
        };
        if rows.is_empty() {
            return (0, Vec::new());
        }
        // The rows the control plane said were due. A row whose account cannot
        // be opened still counts as due: it was due, and this tick decided not
        // to visit it.
        let due = rows.len();
        let claimed: Vec<String> = rows.iter().map(|row| row.account_id.clone()).collect();
        let Ok(accounts) = registry.service_accounts_among(&claimed).await else {
            tracing::warn!(kind, "The serviceable accounts could not be read.");
            return (due, Vec::new());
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
        (due, visits)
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
        self.reschedule_kind_at(kind, now_ms()).await;
    }

    /// Point this account's row for one kind at a known due instant.
    ///
    /// A producer that knows when its work becomes due, such as a debounced
    /// extraction job, calls this so the loop visits at the due instant instead
    /// of waking immediately and parking for another cadence before the job is
    /// ready.
    pub(crate) async fn reschedule_kind_at(&self, kind: &str, at_ms: i64) {
        if self.auth.accounts.is_none() {
            return;
        }
        let now = now_ms();
        let _ = self
            .auth
            .control
            .upsert_schedule(&self.account_id, kind, at_ms.max(now), now)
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use eggui_control::{Account, SCHEDULE_KINDS};

    use super::*;
    use crate::accounts::AccountRegistry;

    /// One control plane, one content store and the registry over both.
    async fn fixture() -> (tempfile::TempDir, AppState) {
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path();
        let providers = eggui_integrations::ProviderManager::open(data.join("providers.toml"))
            .await
            .unwrap();
        let store = eggui_store::Store::open(data.join("eggui.sqlite3"))
            .await
            .unwrap();
        let mut state = AppState::new("127.0.0.1:1", providers, store);
        let control = state.auth.control.clone();
        state.auth.accounts = Some(Arc::new(AccountRegistry::new(control, data)));
        (directory, state)
    }

    fn registry(state: &AppState) -> &AccountRegistry {
        state
            .auth
            .accounts
            .as_ref()
            .expect("the fixture registers one")
    }

    async fn add_account(state: &AppState, id: &str, state_name: &str) -> Account {
        let now = now_ms();
        let account = Account {
            id: id.to_owned(),
            username: format!("{id}@example.test"),
            display_name: id.to_owned(),
            password_hash: "test-hash".into(),
            role: "admin".into(),
            role_id: "admin".into(),
            state: state_name.into(),
            data_root: String::new(),
            disabled_at_ms: (state_name == "disabled").then_some(now),
            must_change_password: false,
            created_at_ms: now,
            updated_at_ms: now,
            last_login_at_ms: None,
        };
        state.auth.control.insert_account(&account).await.unwrap();
        account
    }

    /// The cold cost of one tick over a given number of accounts, and the
    /// median of twenty warm ones.
    ///
    /// Only the first account is due; the rest are parked an hour ahead, so a
    /// tick has one row to visit no matter how many accounts exist. The cold
    /// tick opens that account, the warm ticks find it open, and a warm tick is
    /// the steady state of a hosted process: the due lookup is the only work the
    /// account count can still add. One sample would be dominated by first-query
    /// overhead, so the warm figure is a median.
    async fn measure(accounts: u32) -> (f64, f64, usize) {
        let (_directory, state) = fixture().await;
        for index in 0..accounts {
            add_account(&state, &format!("bulk{index:03}"), "active").await;
        }
        let parked = now_ms() + 3_600_000;
        for index in 1..accounts {
            state
                .auth
                .control
                .upsert_schedule(&format!("bulk{index:03}"), KIND_TASKS, parked, now_ms())
                .await
                .unwrap();
        }

        let started = std::time::Instant::now();
        let visits = state.due_visits(KIND_TASKS).await;
        let cold = started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(
            visits.len(),
            1,
            "{accounts} account(s) hold one due row between them"
        );
        let open = registry(&state).open_count();
        for visit in visits {
            visit.finish(now_ms()).await;
        }
        assert_eq!(
            registry(&state).open_count(),
            open,
            "the account stays open across the warm ticks"
        );

        let mut warm = Vec::new();
        for _ in 0..20 {
            let started = std::time::Instant::now();
            let visits = state.due_visits(KIND_TASKS).await;
            warm.push(started.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(visits.len(), 1);
            assert_eq!(
                registry(&state).open_count(),
                open,
                "a warm tick opens nothing"
            );
            for visit in visits {
                visit.finish(now_ms()).await;
            }
        }
        assert_eq!(registry(&state).open_count(), open);
        warm.sort_by(|left, right| left.total_cmp(right));
        (cold, warm[warm.len() / 2], open)
    }

    #[tokio::test]
    async fn a_tick_over_two_hundred_accounts_opens_at_most_two_runtimes() {
        let (cold_one, warm_one, open_one) = measure(1).await;
        let (cold_many, warm_many, open_many) = measure(200).await;
        assert_eq!(open_one, 1);
        assert!(
            open_many <= 2,
            "a due tick opens at most two runtimes, saw {open_many}"
        );
        eprintln!(
            "tick, one account: cold {cold_one:.3} ms, warm {warm_one:.3} ms, open {open_one}"
        );
        eprintln!(
            "tick, two hundred accounts: cold {cold_many:.3} ms, warm {warm_many:.3} ms, open {open_many}"
        );
        eprintln!(
            "warm ratio over the one-account tick: {:.2}x",
            warm_many / warm_one.max(0.000_1)
        );
    }

    #[tokio::test]
    async fn a_disabled_account_is_skipped_and_an_unopenable_one_is_advanced_past() {
        let (directory, state) = fixture().await;
        add_account(&state, "due-one", "active").await;
        add_account(&state, "disabled-one", "disabled").await;
        add_account(&state, "broken-one", "active").await;
        // The account's data root is a regular file, so its runtime cannot open.
        std::fs::create_dir_all(directory.path().join("accounts")).unwrap();
        std::fs::write(directory.path().join("accounts/broken-one"), "not a dir").unwrap();

        let visits = state.due_visits(KIND_TASKS).await;
        assert_eq!(visits.len(), 1, "one sound account of the three is visited");
        assert_eq!(visits[0].state.account_id, "due-one");
        assert_eq!(registry(&state).open_count(), 1);
        for visit in visits {
            visit.finish(now_ms() + SAFETY_MS * 2).await;
        }

        // The unopenable account was advanced by the safety window rather than
        // released, so this tick does not retry it.
        assert!(state.due_visits(KIND_TASKS).await.is_empty());

        // Once the window has passed it is due again, and the disabled account
        // still is not: being unopenable costs a retry, being disabled does not.
        let later = now_ms() + SAFETY_MS + 1;
        let retried = state
            .auth
            .control
            .claim_due_schedules(
                vec![KIND_TASKS.to_owned()],
                "probe".into(),
                later,
                later + LEASE_MS,
                BATCH,
            )
            .await
            .unwrap();
        assert_eq!(retried.len(), 1);
        assert_eq!(retried[0].account_id, "broken-one");
    }

    #[tokio::test]
    async fn the_seeding_pass_converges_at_scale_and_resumes_after_an_interruption() {
        let (_directory, state) = fixture().await;
        for index in 0..50u32 {
            add_account(&state, &format!("seed{index:02}"), "active").await;
        }
        let path = state
            .auth
            .control
            .path()
            .expect("the fixture is a sqlite control plane")
            .to_path_buf();
        // An installation whose accounts predate the index, or a restore from
        // before it: the accounts exist and no schedule row does.
        {
            let connection = rusqlite::Connection::open(&path).unwrap();
            connection
                .execute("DELETE FROM account_schedule", [])
                .unwrap();
        }
        for kind in SCHEDULE_KINDS {
            assert_eq!(
                state
                    .auth
                    .control
                    .accounts_without_schedule(kind)
                    .await
                    .unwrap()
                    .len(),
                50
            );
        }

        state.seed_missing_schedules().await;
        for kind in SCHEDULE_KINDS {
            assert!(
                state
                    .auth
                    .control
                    .accounts_without_schedule(kind)
                    .await
                    .unwrap()
                    .is_empty(),
                "{kind} is seeded for every account"
            );
        }

        // The pass died after seventeen accounts, so the next start has to finish
        // the rest and leave the finished ones alone.
        {
            let connection = rusqlite::Connection::open(&path).unwrap();
            for index in 0..17u32 {
                connection
                    .execute(
                        "DELETE FROM account_schedule WHERE account_id = ?1",
                        [format!("seed{index:02}")],
                    )
                    .unwrap();
            }
        }
        for kind in SCHEDULE_KINDS {
            assert_eq!(
                state
                    .auth
                    .control
                    .accounts_without_schedule(kind)
                    .await
                    .unwrap()
                    .len(),
                17
            );
        }
        state.seed_missing_schedules().await;
        for kind in SCHEDULE_KINDS {
            assert!(
                state
                    .auth
                    .control
                    .accounts_without_schedule(kind)
                    .await
                    .unwrap()
                    .is_empty(),
                "{kind} converges on the second start"
            );
        }
        let now = now_ms();
        let due = state
            .auth
            .control
            .claim_due_schedules(
                vec![KIND_TASKS.to_owned()],
                "probe".into(),
                now,
                now + LEASE_MS,
                BATCH,
            )
            .await
            .unwrap();
        assert_eq!(due.len(), BATCH, "every account is due after the pass");
    }

    #[tokio::test]
    async fn memory_extraction_and_maintenance_claim_independent_rows() {
        let (_directory, state) = fixture().await;
        add_account(&state, "due-one", "active").await;
        state.seed_missing_schedules().await;

        let extraction = state.due_visits(KIND_MEMORY).await;
        assert_eq!(extraction.len(), 1, "the extraction row is due");
        let maintenance = state.due_visits(KIND_MAINTENANCE).await;
        assert_eq!(
            maintenance.len(),
            1,
            "claiming the extraction row must not starve memory maintenance"
        );
        assert_eq!(
            extraction[0].state.account_id,
            maintenance[0].state.account_id
        );
        for visit in extraction.into_iter().chain(maintenance) {
            visit.finish(now_ms() + SAFETY_MS).await;
        }
        assert!(state.due_visits(KIND_MEMORY).await.is_empty());
        assert!(state.due_visits(KIND_MAINTENANCE).await.is_empty());
    }

    #[tokio::test]
    async fn rescheduling_a_kind_parks_the_row_until_the_work_is_due() {
        let (_directory, state) = fixture().await;
        add_account(&state, "due-one", "active").await;
        state.seed_missing_schedules().await;
        let visits = state.due_visits(KIND_MEMORY).await;
        let account = visits[0].state.clone();
        for visit in visits {
            visit.finish(now_ms() + SAFETY_MS).await;
        }

        let due_at = now_ms() + 90_000;
        account.reschedule_kind_at(KIND_MEMORY, due_at).await;
        assert!(
            state.due_visits(KIND_MEMORY).await.is_empty(),
            "the row stays parked until its due instant"
        );
        let claimed = state
            .auth
            .control
            .claim_due_schedules(
                vec![KIND_MEMORY.to_owned()],
                "probe".into(),
                due_at,
                due_at + LEASE_MS,
                BATCH,
            )
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].next_at_ms, due_at);
    }
}
