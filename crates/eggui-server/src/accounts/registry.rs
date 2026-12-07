//! Hosting H002: the registry that keeps at most a bounded number of
//! account runtimes open.
//!
//! A runtime is opened lazily on the first request that needs it and closed
//! again when the least recently used one is idle and unpinned. A runtime
//! with a live run is pinned and is never evicted under it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eggui_control::{Account, ControlStore};

use super::paths::{AccountError, AccountPaths};
use super::runtime::AccountRuntime;

/// The bound on open account runtimes. The plan measures the descriptor
/// cost of one runtime; the bound keeps a public host inside it.
pub const MAX_OPEN_ACCOUNTS: usize = 32;

struct Entry {
    runtime: Arc<AccountRuntime>,
    /// How many live runs hold this runtime open.
    pinned: usize,
}

#[derive(Default)]
struct State {
    entries: HashMap<String, Entry>,
    /// The account ids from the least recently used to the most recent.
    order: Vec<String>,
}

struct Inner {
    control: Arc<ControlStore>,
    data_dir: PathBuf,
    limit: usize,
    state: Mutex<State>,
}

/// The open account runtimes.
pub struct AccountRegistry {
    inner: Arc<Inner>,
}

impl AccountRegistry {
    /// Build a registry over one data directory.
    pub fn new(control: Arc<ControlStore>, data_dir: impl Into<PathBuf>) -> Self {
        Self {
            inner: Arc::new(Inner {
                control,
                data_dir: data_dir.into(),
                limit: MAX_OPEN_ACCOUNTS,
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// The bound this registry holds to.
    pub fn limit(&self) -> usize {
        self.inner.limit
    }

    /// How many runtimes are open right now.
    pub fn open_count(&self) -> usize {
        self.inner
            .state
            .lock()
            .map(|state| state.entries.len())
            .unwrap_or(0)
    }

    /// The account ids that are currently open, least recently used first.
    pub fn open_accounts(&self) -> Vec<String> {
        self.inner
            .state
            .lock()
            .map(|state| state.order.clone())
            .unwrap_or_default()
    }

    /// The accounts that may serve content right now: the active ones.
    /// The workers enumerate through this, so a disabled account is skipped
    /// without starving the others.
    pub async fn service_accounts(&self) -> Result<Vec<Account>, AccountError> {
        self.inner
            .control
            .accounts_to_service()
            .await
            .map_err(|error| AccountError(format!("The control plane could not be read: {error}")))
    }

    /// The path an account owns.
    pub fn paths(&self, account_id: &str) -> Result<AccountPaths, AccountError> {
        AccountPaths::new(&self.inner.data_dir, account_id)
    }

    /// The account's runtime, opening it when it is not open yet.
    pub async fn runtime(&self, account_id: &str) -> Result<Arc<AccountRuntime>, AccountError> {
        {
            let mut state = self
                .inner
                .state
                .lock()
                .map_err(|_| AccountError("The account registry is not available.".into()))?;
            if let Some(entry) = state.entries.get(account_id) {
                let runtime = entry.runtime.clone();
                touch(&mut state, account_id);
                return Ok(runtime);
            }
        }
        let paths = self.paths(account_id)?;
        let runtime = Arc::new(AccountRuntime::open(account_id, paths).await?);
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| AccountError("The account registry is not available.".into()))?;
        if let Some(entry) = state.entries.get(account_id) {
            // Another request opened it first; keep the first runtime.
            let runtime = entry.runtime.clone();
            touch(&mut state, account_id);
            return Ok(runtime);
        }
        state.entries.insert(
            account_id.to_owned(),
            Entry {
                runtime: runtime.clone(),
                pinned: 0,
            },
        );
        state.order.push(account_id.to_owned());
        evict_over_limit(&mut state, self.inner.limit);
        Ok(runtime)
    }

    /// Close one account's runtime. A pinned runtime stays open.
    pub async fn close(&self, account_id: &str) -> Result<(), AccountError> {
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| AccountError("The account registry is not available.".into()))?;
        if let Some(entry) = state.entries.get(account_id)
            && entry.pinned > 0
        {
            return Ok(());
        }
        state.entries.remove(account_id);
        state.order.retain(|id| id != account_id);
        Ok(())
    }

    /// Pin an account runtime for the life of a run. The runtime is not
    /// evicted while the guard is alive.
    pub fn pin(&self, account_id: &str) -> ActiveAccount {
        if let Ok(mut state) = self.inner.state.lock()
            && let Some(entry) = state.entries.get_mut(account_id)
        {
            entry.pinned += 1;
        }
        ActiveAccount {
            inner: self.inner.clone(),
            account_id: account_id.to_owned(),
        }
    }
}

/// A pinned account runtime. Dropping it releases the pin.
pub struct ActiveAccount {
    inner: Arc<Inner>,
    account_id: String,
}

impl Drop for ActiveAccount {
    fn drop(&mut self) {
        if let Ok(mut state) = self.inner.state.lock()
            && let Some(entry) = state.entries.get_mut(&self.account_id)
        {
            entry.pinned = entry.pinned.saturating_sub(1);
        }
    }
}

/// Move an account to the most recently used end.
fn touch(state: &mut State, account_id: &str) {
    state.order.retain(|id| id != account_id);
    state.order.push(account_id.to_owned());
}

/// Close the least recently used unpinned runtimes until the bound holds.
///
/// A runtime with a live run is never evicted. When every runtime is pinned
/// the bound is soft: the overage is reported by `doctor` instead of
/// dropping a live run.
fn evict_over_limit(state: &mut State, limit: usize) {
    while state.entries.len() > limit {
        let victim = state
            .order
            .iter()
            .find(|id| {
                state
                    .entries
                    .get(*id)
                    .is_some_and(|entry| entry.pinned == 0)
            })
            .cloned();
        let Some(victim) = victim else {
            // Every runtime is busy. The bound is soft under load.
            return;
        };
        state.entries.remove(&victim);
        state.order.retain(|id| id != &victim);
    }
}
