//! Server lifecycle helpers: bounded shutdown coordination, shutdown-aware
//! background sleeps and a small rate limiter for repeated worker warnings.

use std::{
    future::Future,
    sync::Mutex,
    time::{Duration, Instant},
};

use tokio::sync::watch;

use crate::locks::RecoverPoison as _;

/// Total graceful shutdown budget for the server process.
pub(crate) const SHUTDOWN_BUDGET: Duration = Duration::from_secs(15);
/// Maximum time a single shutdown phase may consume inside the total budget.
pub(crate) const SHUTDOWN_PHASE_TIMEOUT: Duration = Duration::from_secs(5);

/// Create the process shutdown signal shared with background loops.
pub(crate) fn shutdown_channel() -> (watch::Sender<bool>, watch::Receiver<bool>) {
    watch::channel(false)
}

/// Sleeps for `duration`, returning `true` as soon as shutdown is requested.
///
/// A dropped sender is treated as shutdown so a loop can never outlive the
/// coordinator that owns the channel.
pub(crate) async fn sleep_or_shutdown(
    duration: Duration,
    shutdown: &mut watch::Receiver<bool>,
) -> bool {
    if *shutdown.borrow_and_update() {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(duration) => *shutdown.borrow_and_update(),
        changed = shutdown.changed() => changed.is_err() || *shutdown.borrow(),
    }
}

/// Bounded shutdown coordinator. Each phase is limited by the per-phase
/// timeout and the remaining total grace budget. The coordinator records the
/// first timed-out phase; the caller logs it and exits non-zero after all
/// phases have been attempted.
pub(crate) struct ShutdownCoordinator {
    deadline: Instant,
    phase_timeout: Duration,
    timed_out: Option<&'static str>,
}

impl ShutdownCoordinator {
    pub(crate) fn new(budget: Duration, phase_timeout: Duration) -> Self {
        Self {
            deadline: Instant::now() + budget,
            phase_timeout,
            timed_out: None,
        }
    }

    /// Runs one named phase. Returns `Some` when the phase completed inside
    /// the budget and `None` when it timed out or the budget was already
    /// spent. A timed-out future is dropped and the next phase still runs.
    pub(crate) async fn phase<F, T>(&mut self, name: &'static str, future: F) -> Option<T>
    where
        F: Future<Output = T>,
    {
        let started = Instant::now();
        if started >= self.deadline {
            tracing::warn!(
                phase = name,
                "shutdown phase skipped; grace budget already expired"
            );
            if self.timed_out.is_none() {
                self.timed_out = Some(name);
            }
            return None;
        }
        let wait = self
            .phase_timeout
            .min(self.deadline.saturating_duration_since(started));
        match tokio::time::timeout(wait, future).await {
            Ok(value) => {
                tracing::info!(
                    phase = name,
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "shutdown phase completed"
                );
                Some(value)
            }
            Err(_) => {
                tracing::warn!(
                    phase = name,
                    timeout_ms = wait.as_millis() as u64,
                    "shutdown phase timed out"
                );
                if self.timed_out.is_none() {
                    self.timed_out = Some(name);
                }
                None
            }
        }
    }

    pub(crate) fn timed_out(&self) -> Option<&'static str> {
        self.timed_out
    }
}

/// Rate limiter for repeated worker warnings. The first failure logs
/// immediately; repeats inside `interval` are counted and reported with the
/// next allowed warning. No content is stored.
pub(crate) struct RateLimitedWarn {
    interval: Duration,
    state: Mutex<(Option<Instant>, u64)>,
}

impl RateLimitedWarn {
    pub(crate) const fn new(interval: Duration) -> Self {
        Self {
            interval,
            state: Mutex::new((None, 0)),
        }
    }

    /// Returns `Some(suppressed)` when a warning should be emitted now.
    pub(crate) fn allow(&self, now: Instant) -> Option<u64> {
        let mut state = self.state.lock().recover("rate limited warning");
        match state.0 {
            Some(last) if now.saturating_duration_since(last) < self.interval => {
                state.1 = state.1.saturating_add(1);
                None
            }
            _ => {
                let suppressed = state.1;
                state.0 = Some(now);
                state.1 = 0;
                Some(suppressed)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use tokio::sync::watch;
    use tracing_subscriber::fmt::MakeWriter;

    use super::*;

    #[derive(Clone, Default)]
    struct SharedBuffer(std::sync::Arc<Mutex<Vec<u8>>>);

    struct BufferWriter(SharedBuffer);

    impl io::Write for BufferWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for SharedBuffer {
        type Writer = BufferWriter;

        fn make_writer(&'a self) -> Self::Writer {
            BufferWriter(self.clone())
        }
    }

    fn capture_subscriber(buffer: SharedBuffer) -> impl tracing::Subscriber + Send + Sync {
        tracing_subscriber::fmt()
            .with_writer(buffer)
            .with_ansi(false)
            .with_env_filter("eggui=debug")
            .finish()
    }

    #[test]
    fn stuck_phase_times_out_within_budget_and_names_the_phase() {
        let buffer = SharedBuffer::default();
        let subscriber = capture_subscriber(buffer.clone());
        tracing::subscriber::with_default(subscriber, || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .unwrap();
            runtime.block_on(async {
                let mut coordinator =
                    ShutdownCoordinator::new(Duration::from_millis(90), Duration::from_millis(25));
                let started = Instant::now();
                let outcome: Option<()> = coordinator
                    .phase("stuck_component", std::future::pending::<()>())
                    .await;
                assert!(outcome.is_none());
                assert_eq!(coordinator.timed_out(), Some("stuck_component"));
                assert!(
                    started.elapsed() < Duration::from_secs(2),
                    "bounded by the short test timeout: {:?}",
                    started.elapsed()
                );
            });
        });
        let rendered = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
        assert!(rendered.contains("stuck_component"), "{rendered}");
        assert!(rendered.contains("timed out"), "{rendered}");
    }

    #[tokio::test]
    async fn normal_phases_complete_and_later_phases_still_run_after_a_timeout() {
        let mut coordinator =
            ShutdownCoordinator::new(Duration::from_millis(120), Duration::from_millis(25));
        assert_eq!(coordinator.phase("first", async { 1 }).await, Some(1));
        let timed_out: Option<()> = coordinator
            .phase("slow", std::future::pending::<()>())
            .await;
        assert!(timed_out.is_none());
        assert_eq!(coordinator.phase("after", async { 2 }).await, Some(2));
        assert_eq!(coordinator.timed_out(), Some("slow"));
    }

    #[tokio::test]
    async fn expired_budget_skips_remaining_phases() {
        let mut coordinator = ShutdownCoordinator::new(Duration::ZERO, Duration::from_millis(10));
        let outcome: Option<()> = coordinator.phase("late", async {}).await;
        assert!(outcome.is_none());
        assert_eq!(coordinator.timed_out(), Some("late"));
    }

    #[tokio::test]
    async fn background_sleep_wakes_on_shutdown() {
        let (sender, mut receiver) = watch::channel(false);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            let _ = sender.send(true);
        });
        let started = Instant::now();
        assert!(
            sleep_or_shutdown(Duration::from_secs(30), &mut receiver).await,
            "shutdown wakes the sleep"
        );
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(
            sleep_or_shutdown(Duration::from_secs(1), &mut receiver).await,
            "an already-signalled channel returns immediately"
        );
    }

    #[tokio::test]
    async fn background_sleep_returns_false_when_duration_elapses() {
        let (_sender, mut receiver) = watch::channel(false);
        assert!(!sleep_or_shutdown(Duration::from_millis(5), &mut receiver).await);
    }

    #[test]
    fn rate_limited_warning_counts_suppressed_repeats() {
        let throttle = RateLimitedWarn::new(Duration::from_secs(10));
        let start = Instant::now();
        assert_eq!(throttle.allow(start), Some(0));
        assert_eq!(throttle.allow(start + Duration::from_secs(1)), None);
        assert_eq!(throttle.allow(start + Duration::from_secs(2)), None);
        assert_eq!(throttle.allow(start + Duration::from_secs(3)), None);
        assert_eq!(throttle.allow(start + Duration::from_secs(10)), Some(3));
        assert_eq!(throttle.allow(start + Duration::from_secs(11)), None);
        assert_eq!(throttle.allow(start + Duration::from_secs(20)), Some(1));
    }
}
