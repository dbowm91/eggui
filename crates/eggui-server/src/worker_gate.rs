//! Bounded concurrency for the M011 parallel search workers.
//!
//! A [`ConcurrencyGate`] is a small dynamic semaphore: it tracks a limit and
//! an active count, and hands out permits that release on drop. Waiting is
//! cancellation-aware, deadline-aware, and never holds a mutex across an
//! `await`. A 100 ms notification backstop keeps a released permit from being
//! missed between a waiter's limit check and its `Notify` registration.
//!
//! [`WorkerRegistry`] owns a process-wide aggregate gate and lazily created
//! per-account, per-run gates. The server applies Settings limits at dispatch
//! start and removes the scoped gate when the run ends.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use tokio::sync::{Notify, watch};

use crate::locks::RecoverPoison as _;

pub const MAX_GLOBAL_WORKERS: usize = 20;
pub const MAX_PER_RUN_WORKERS: usize = 5;

/// A dynamic-count semaphore. The limit can be raised or lowered while it is
/// in use; lowering never cancels permits that are already held.
pub struct ConcurrencyGate {
    limit: AtomicUsize,
    active: AtomicUsize,
    notify: Notify,
}

/// A held slot. Dropping it releases the slot and wakes waiters.
pub struct ConcurrencyPermit {
    gate: Arc<ConcurrencyGate>,
}

impl ConcurrencyGate {
    pub fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            limit: AtomicUsize::new(limit.clamp(1, MAX_GLOBAL_WORKERS)),
            active: AtomicUsize::new(0),
            notify: Notify::new(),
        })
    }

    pub fn set_limit(&self, limit: usize) {
        self.limit
            .store(limit.clamp(1, MAX_GLOBAL_WORKERS), Ordering::SeqCst);
        // A raised limit may immediately admit queued waiters.
        self.notify.notify_waiters();
    }

    pub fn limit(&self) -> usize {
        self.limit.load(Ordering::SeqCst)
    }

    pub fn active(&self) -> usize {
        self.active.load(Ordering::SeqCst)
    }

    /// Acquires one slot. Returns `Err("cancelled")` when the run cancellation
    /// flag is set, and `Err("capacity")` when the deadline elapses first.
    pub async fn acquire(
        self: &Arc<Self>,
        cancel: &mut watch::Receiver<bool>,
        deadline: tokio::time::Instant,
    ) -> Result<ConcurrencyPermit, String> {
        loop {
            if *cancel.borrow() {
                return Err("cancelled".into());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err("capacity".into());
            }
            let limit = self.limit();
            let active = self.active();
            if active < limit
                && self
                    .active
                    .compare_exchange(active, active + 1, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                return Ok(ConcurrencyPermit { gate: self.clone() });
            }
            // Wait for a release, a limit change, cancellation, or the
            // deadline. The 100 ms timeout is a backstop for a release that
            // lands between the check above and the `notified()` registration.
            let wake_at =
                (tokio::time::Instant::now() + std::time::Duration::from_millis(100)).min(deadline);
            tokio::select! {
                changed = cancel.changed() => {
                    if changed.is_err() || *cancel.borrow() {
                        return Err("cancelled".into());
                    }
                }
                _ = tokio::time::sleep_until(wake_at) => {}
                _ = self.notify.notified() => {}
            }
        }
    }
}

impl Drop for ConcurrencyPermit {
    fn drop(&mut self) {
        self.gate.active.fetch_sub(1, Ordering::AcqRel);
        self.gate.notify.notify_waiters();
    }
}

type RunKey = (String, String);
type RunGates = HashMap<RunKey, Arc<ConcurrencyGate>>;

/// A process-wide aggregate gate plus account-scoped per-run worker gates.
/// The per-run gate is created on first use and removed when its run ends.
#[derive(Clone)]
pub struct WorkerRegistry {
    pub global: Arc<ConcurrencyGate>,
    per_run_limit: Arc<AtomicUsize>,
    runs: Arc<Mutex<RunGates>>,
    account_id: Option<Arc<str>>,
}

impl WorkerRegistry {
    pub fn new(global_limit: usize, per_run_limit: usize) -> Self {
        Self {
            global: ConcurrencyGate::new(global_limit),
            per_run_limit: Arc::new(AtomicUsize::new(
                per_run_limit.clamp(1, MAX_PER_RUN_WORKERS),
            )),
            runs: Arc::new(Mutex::new(HashMap::new())),
            account_id: None,
        }
    }

    /// Bind lookups to one account while retaining the shared aggregate gate.
    pub fn for_account(&self, account_id: &str) -> Self {
        let mut registry = self.clone();
        registry.account_id = Some(account_id.into());
        registry
    }

    fn run_key(&self, run_id: &str) -> (String, String) {
        (
            self.account_id.as_deref().unwrap_or_default().to_owned(),
            run_id.to_owned(),
        )
    }

    /// Applies Settings limits. Global is clamped to 1–20 and per-run to 1–5.
    pub fn set_limits(&self, global: usize, per_run: usize) {
        self.global.set_limit(global.clamp(1, MAX_GLOBAL_WORKERS));
        let per_run = per_run.clamp(1, MAX_PER_RUN_WORKERS);
        self.per_run_limit.store(per_run, Ordering::SeqCst);
        let runs = self.runs.lock().recover("worker registry");
        for gate in runs.values() {
            gate.set_limit(per_run);
        }
    }

    /// Returns the run's gate, creating it with the current per-run limit.
    pub fn per_run(&self, run_id: &str) -> Arc<ConcurrencyGate> {
        let limit = self.per_run_limit.load(Ordering::SeqCst);
        let mut runs = self.runs.lock().recover("worker registry");
        runs.entry(self.run_key(run_id))
            .or_insert_with(|| ConcurrencyGate::new(limit))
            .clone()
    }

    /// Drops the run's gate. Safe to call for a run that never created one.
    pub fn remove_run(&self, run_id: &str) {
        self.runs
            .lock()
            .recover("worker registry")
            .remove(&self.run_key(run_id));
    }

    #[cfg(test)]
    fn run_count(&self) -> usize {
        self.runs.lock().recover("worker registry").len()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn deadline_in(millis: u64) -> tokio::time::Instant {
        tokio::time::Instant::now() + Duration::from_millis(millis)
    }

    #[tokio::test]
    async fn enforces_the_limit_and_releases_on_drop() {
        let gate = ConcurrencyGate::new(2);
        let (_cancel_sender, mut cancel) = watch::channel(false);
        let first = gate
            .acquire(&mut cancel, deadline_in(200))
            .await
            .expect("first");
        let second = gate
            .acquire(&mut cancel, deadline_in(200))
            .await
            .expect("second");
        assert_eq!(gate.active(), 2);
        assert_eq!(gate.limit(), 2);
        assert_eq!(
            gate.acquire(&mut cancel, deadline_in(20)).await.err(),
            Some("capacity".into())
        );
        drop(first);
        assert_eq!(gate.active(), 1);
        let third = gate
            .acquire(&mut cancel, deadline_in(200))
            .await
            .expect("third after release");
        drop(second);
        drop(third);
        assert_eq!(gate.active(), 0);
    }

    #[tokio::test]
    async fn cancel_wakes_a_queued_waiter() {
        let gate = ConcurrencyGate::new(1);
        let (_cancel_sender, mut cancel) = watch::channel(false);
        let _held = gate
            .acquire(&mut cancel, deadline_in(500))
            .await
            .expect("held");
        let (cancel_sender, mut queued_cancel) = watch::channel(false);
        let waiting = tokio::spawn({
            let gate = gate.clone();
            async move {
                gate.acquire(&mut queued_cancel, deadline_in(5_000))
                    .await
                    .err()
            }
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        cancel_sender.send(true).unwrap();
        let error = tokio::time::timeout(Duration::from_secs(1), waiting)
            .await
            .expect("waiter must settle")
            .unwrap();
        assert_eq!(error, Some("cancelled".into()));
    }

    #[tokio::test]
    async fn deadline_ends_a_queued_wait() {
        let gate = ConcurrencyGate::new(1);
        let (_cancel_sender, mut cancel) = watch::channel(false);
        let _held = gate
            .acquire(&mut cancel, deadline_in(500))
            .await
            .expect("held");
        let started = tokio::time::Instant::now();
        let error = gate.acquire(&mut cancel, deadline_in(40)).await.err();
        assert_eq!(error, Some("capacity".into()));
        assert!(started.elapsed() >= Duration::from_millis(30));
        assert_eq!(gate.active(), 1);
    }

    #[tokio::test]
    async fn raising_the_limit_admits_a_waiter_without_a_release() {
        let gate = ConcurrencyGate::new(1);
        let (_cancel_sender, mut cancel) = watch::channel(false);
        let _held = gate
            .acquire(&mut cancel, deadline_in(500))
            .await
            .expect("held");
        let waiting = tokio::spawn({
            let gate = gate.clone();
            async move {
                let (_cancel_sender, mut cancel) = watch::channel(false);
                gate.acquire(&mut cancel, deadline_in(2_000))
                    .await
                    .map(|_permit| ())
            }
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        gate.set_limit(2);
        tokio::time::timeout(Duration::from_secs(1), waiting)
            .await
            .expect("waiter must wake")
            .unwrap()
            .expect("raised limit admits the waiter");
    }

    #[tokio::test]
    async fn ten_waiters_finish_without_deadlock() {
        let gate = ConcurrencyGate::new(2);
        let mut handles = Vec::new();
        for _ in 0..10 {
            let gate = gate.clone();
            handles.push(tokio::spawn(async move {
                let (_cancel_sender, mut cancel) = watch::channel(false);
                let permit = gate
                    .acquire(&mut cancel, deadline_in(5_000))
                    .await
                    .expect("permit");
                tokio::time::sleep(Duration::from_millis(2)).await;
                drop(permit);
            }));
        }
        for handle in handles {
            tokio::time::timeout(Duration::from_secs(5), handle)
                .await
                .expect("no deadlock")
                .unwrap();
        }
        assert_eq!(gate.active(), 0);
    }

    #[tokio::test]
    async fn registry_tracks_per_run_gates_and_updates_limits() {
        let registry = WorkerRegistry::new(10, 3);
        assert_eq!(registry.global.limit(), 10);
        let gate = registry.per_run("run-1");
        assert_eq!(gate.limit(), 3);
        assert_eq!(registry.run_count(), 1);
        assert!(Arc::ptr_eq(&gate, &registry.per_run("run-1")));
        registry.set_limits(50, 9);
        assert_eq!(registry.global.limit(), 20);
        assert_eq!(gate.limit(), 5);
        registry.remove_run("run-1");
        assert_eq!(registry.run_count(), 0);
        assert_eq!(registry.per_run("run-1").limit(), 5);
    }
}
