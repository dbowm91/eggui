//! Integration M014: the accessibility-first browser.
//!
//! Nine tools, one owner-installed Chrome-family browser, one dedicated profile
//! under the data directory and a closed action budget. The module is split so
//! each risk class has one home:
//!
//! - [`launch`] discovers, starts and reaps the browser process.
//! - [`cdp`] is the minimal DevTools client (websocket framing, request ids,
//!   timeouts, bounded frames).
//! - [`url_policy`] decides whether a URL may load, including redirects and a
//!   top-level navigation started by page script.
//! - [`snapshot`] turns the accessibility tree into bounded text with refs.
//! - [`session`] owns one live browser, its tab and its budgets.
//! - [`deliver`] stores screenshots and downloads as attachments.
//! - [`tools`] holds the nine definitions and their handlers.
//!
//! Nothing here evaluates model-authored JavaScript. The only `Runtime.evaluate`
//! call is a fixed server-authored readiness probe; every other observation is
//! the DOM, accessibility or input domains.

pub(crate) mod cdp;
pub(crate) mod deliver;
pub(crate) mod launch;
pub(crate) mod session;
pub(crate) mod snapshot;
pub(crate) mod tools;
pub(crate) mod url_policy;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Per-run action budget. Every tool call except `browser_snapshot` counts;
/// a snapshot only spends snapshot bytes.
pub(crate) const MAX_ACTIONS: u32 = 40;
/// Per-run screenshots.
pub(crate) const MAX_SCREENSHOTS: u32 = 4;
/// One snapshot's cap.
pub(crate) const MAX_SNAPSHOT_BYTES: usize = 64 * 1024;
/// All snapshot text in one run.
pub(crate) const MAX_RUN_SNAPSHOT_BYTES: usize = 1024 * 1024;
/// Wall clock for one browser session.
pub(crate) const MAX_RUN_MS: i64 = 10 * 60 * 1000;
/// A single CDP call.
pub(crate) const CALL_TIMEOUT_MS: u64 = 30_000;
/// How long the process gets to exit after `Browser.close`.
pub(crate) const CLOSE_GRACE_MS: u64 = 3_000;

/// The typed refusals of ADR-0022. The string is the tool-result code; the
/// message is one bounded sentence the model can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BrowserError {
    Unavailable,
    Busy,
    UrlBlocked,
    NavigationFailed,
    StaleRef,
    CredentialField,
    Timeout,
    Unsupported,
    BudgetExhausted,
}

impl BrowserError {
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::Unavailable => "browser_unavailable",
            Self::Busy => "browser_busy",
            Self::UrlBlocked => "browser_url_blocked",
            Self::NavigationFailed => "browser_navigation_failed",
            Self::StaleRef => "browser_stale_ref",
            Self::CredentialField => "browser_credential_field",
            Self::Timeout => "browser_timeout",
            Self::Unsupported => "browser_unsupported",
            Self::BudgetExhausted => "budget_exhausted",
        }
    }

    pub(crate) const fn message(self) -> &'static str {
        match self {
            Self::Unavailable => {
                "The browser is not available. It needs Chrome, Chromium, Edge or Brave installed and the browser setting on."
            }
            Self::Busy => "Another conversation is using the browser. Try again when its run ends.",
            Self::UrlBlocked => {
                "That URL is refused by the browser policy. Only public http and https pages load."
            }
            Self::NavigationFailed => "The page could not be loaded.",
            Self::StaleRef => "That element ref is stale. Take a fresh snapshot and use its refs.",
            Self::CredentialField => {
                "EggUI never types into a password field. Fill it in yourself in a headed browser."
            }
            Self::Timeout => "The browser did not answer in time.",
            Self::Unsupported => "The page uses something this browser tool does not support.",
            Self::BudgetExhausted => "The browser budget for this run is exhausted.",
        }
    }
}

/// One live session per profile, process-wide. The lease is a compare-and-swap
/// so a second conversation is refused immediately with `browser_busy` instead
/// of queueing behind a run that may last ten minutes.
#[derive(Debug, Default)]
pub(crate) struct BrowserManager {
    in_use: AtomicBool,
    /// Set by the profile reset route while a session exists.
    resetting: AtomicBool,
}

/// Held for the life of one browser session. Dropping it (run end, cancel,
/// failure) releases the profile even if the session teardown panics.
#[derive(Debug, Clone)]
pub(crate) struct BrowserLease {
    manager: Arc<BrowserManager>,
}

impl Drop for BrowserLease {
    fn drop(&mut self) {
        self.manager.in_use.store(false, Ordering::SeqCst);
    }
}

impl BrowserManager {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// `None` means another conversation owns the profile.
    pub(crate) fn acquire(self: &Arc<Self>) -> Option<BrowserLease> {
        self.in_use
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| BrowserLease {
                manager: Arc::clone(self),
            })
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.in_use.load(Ordering::SeqCst)
    }

    pub(crate) fn begin_reset(&self) -> bool {
        !self.in_use.load(Ordering::SeqCst)
            && self
                .resetting
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
    }

    pub(crate) fn end_reset(&self) {
        self.resetting.store(false, Ordering::SeqCst);
    }
}

/// One run's browser state. It owns the session, so the process is a function
/// of the run: the `Drop` of [`session::BrowserSession`] reaps it.
#[derive(Default)]
pub(crate) struct BrowserRunState {
    /// The nine tools are in this run's resolved set. A stale provider call is
    /// refused before any process starts.
    pub(crate) allowed: bool,
    pub(crate) session: Option<session::BrowserSession>,
    pub(crate) actions: u32,
    pub(crate) screenshots: u32,
    pub(crate) snapshot_bytes: usize,
    pub(crate) started_ms: Option<i64>,
    /// Downloads already captured this run, so a second scan cannot store the
    /// same file twice.
    pub(crate) delivered_downloads: Vec<String>,
}

impl BrowserRunState {
    /// Counts one action and refuses the 41st. `browser_snapshot` is not an
    /// action; it only spends snapshot bytes.
    pub(crate) fn spend_action(&mut self) -> Result<(), BrowserError> {
        if self.actions >= MAX_ACTIONS {
            return Err(BrowserError::BudgetExhausted);
        }
        self.actions = self.actions.saturating_add(1);
        Ok(())
    }

    pub(crate) fn spend_screenshot(&mut self) -> Result<(), BrowserError> {
        if self.screenshots >= MAX_SCREENSHOTS {
            return Err(BrowserError::BudgetExhausted);
        }
        self.screenshots = self.screenshots.saturating_add(1);
        Ok(())
    }

    /// Adds one snapshot's bytes to the run total. Returns the bytes that may
    /// still be delivered, so the 1 MiB cap truncates instead of failing.
    pub(crate) fn spend_snapshot(&mut self, bytes: usize) -> usize {
        let remaining = MAX_RUN_SNAPSHOT_BYTES.saturating_sub(self.snapshot_bytes);
        let allowed = bytes.min(remaining);
        self.snapshot_bytes = self.snapshot_bytes.saturating_add(allowed);
        allowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_are_closed_at_the_documented_limits() {
        let mut state = BrowserRunState::default();
        for _ in 0..MAX_ACTIONS {
            assert!(state.spend_action().is_ok());
        }
        assert_eq!(state.spend_action(), Err(BrowserError::BudgetExhausted));

        let mut state = BrowserRunState::default();
        for _ in 0..MAX_SCREENSHOTS {
            assert!(state.spend_screenshot().is_ok());
        }
        assert_eq!(state.spend_screenshot(), Err(BrowserError::BudgetExhausted));

        assert_eq!(MAX_ACTIONS, 40);
        assert_eq!(MAX_SCREENSHOTS, 4);
        assert_eq!(MAX_SNAPSHOT_BYTES, 65_536);
        assert_eq!(MAX_RUN_SNAPSHOT_BYTES, 1_048_576);
        assert_eq!(MAX_RUN_MS, 600_000);
    }

    #[test]
    fn snapshot_bytes_stop_at_one_mebibyte_without_failing() {
        let mut state = BrowserRunState::default();
        assert_eq!(state.spend_snapshot(MAX_SNAPSHOT_BYTES), MAX_SNAPSHOT_BYTES);
        let mut delivered = MAX_SNAPSHOT_BYTES;
        while delivered < MAX_RUN_SNAPSHOT_BYTES {
            delivered += state.spend_snapshot(MAX_SNAPSHOT_BYTES);
        }
        assert_eq!(state.spend_snapshot(1), 0);
        assert_eq!(state.snapshot_bytes, MAX_RUN_SNAPSHOT_BYTES);
    }

    #[test]
    fn one_profile_has_one_lease() {
        let manager = BrowserManager::new();
        let first = manager.acquire().expect("first lease");
        assert!(manager.acquire().is_none());
        drop(first);
        assert!(manager.acquire().is_some());
    }

    #[test]
    fn a_reset_is_refused_while_the_profile_is_in_use() {
        let manager = BrowserManager::new();
        let lease = manager.acquire().expect("lease");
        assert!(!manager.begin_reset());
        drop(lease);
        assert!(manager.begin_reset());
        manager.end_reset();
    }

    #[test]
    fn every_refusal_has_a_plan_code() {
        for (error, code) in [
            (BrowserError::Unavailable, "browser_unavailable"),
            (BrowserError::Busy, "browser_busy"),
            (BrowserError::UrlBlocked, "browser_url_blocked"),
            (BrowserError::NavigationFailed, "browser_navigation_failed"),
            (BrowserError::StaleRef, "browser_stale_ref"),
            (BrowserError::CredentialField, "browser_credential_field"),
            (BrowserError::Timeout, "browser_timeout"),
            (BrowserError::Unsupported, "browser_unsupported"),
            (BrowserError::BudgetExhausted, "budget_exhausted"),
        ] {
            assert_eq!(error.code(), code);
            assert!(!error.message().is_empty());
        }
    }
}
