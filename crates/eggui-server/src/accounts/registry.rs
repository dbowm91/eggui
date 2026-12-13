//! Hosting H002: the registry that keeps at most a bounded number of
//! account runtimes open.
//!
//! A runtime is opened lazily on the first request that needs it and closed
//! again when the least recently used one is idle and unpinned. A runtime
//! with a live run is pinned and is never evicted under it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eggui_control::{Account, ControlStore};
use tokio::sync::Mutex as AsyncMutex;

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
    /// One opening lock per account. The content store runs its schema
    /// migration when the database is opened, so two callers that open one
    /// account at the same time would race that migration and one of them
    /// would fail. The lock makes the opening of an account single-flight.
    opens: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
    /// H009: the accounts whose content schema this process has already
    /// recorded. The first open is the only one that can change the recorded
    /// version, because the open is what runs the migration.
    recorded: Mutex<HashSet<String>>,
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
                opens: Mutex::new(HashMap::new()),
                recorded: Mutex::new(HashSet::new()),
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

    /// H009: the accounts among a claimed batch that may still serve content.
    ///
    /// The due query decides which accounts a tick visits, so the tick reads
    /// only those. Enumerating every account here would put back the per-account
    /// read the due index removes, and it is the warm tick where that shows.
    pub async fn service_accounts_among(
        &self,
        ids: &[String],
    ) -> Result<Vec<Account>, AccountError> {
        self.inner
            .control
            .accounts_to_service_among(ids)
            .await
            .map_err(|error| AccountError(format!("The control plane could not be read: {error}")))
    }

    /// The path an account owns.
    pub fn paths(&self, account_id: &str) -> Result<AccountPaths, AccountError> {
        AccountPaths::new(&self.inner.data_dir, account_id)
    }

    /// The data directory this registry serves.
    ///
    /// H016: a scheduled backup reads one account's directory through the
    /// export path, which is rooted at the data directory.
    pub fn data_dir(&self) -> &std::path::Path {
        &self.inner.data_dir
    }

    /// The account's runtime, opening it when it is not open yet.
    pub async fn runtime(&self, account_id: &str) -> Result<Arc<AccountRuntime>, AccountError> {
        if let Some(runtime) = self.open_runtime(account_id)? {
            return Ok(runtime);
        }
        // The account is not open yet. Only one caller opens it: the store
        // migrates the account database when it opens it, and two
        // concurrent migrations on one file make one of them fail.
        let opening = self.open_lock(account_id);
        let _opening = opening.lock().await;
        if let Some(runtime) = self.open_runtime(account_id)? {
            return Ok(runtime);
        }
        let paths = self.paths(account_id)?;
        let started = std::time::Instant::now();
        let runtime =
            Arc::new(AccountRuntime::open(account_id, paths, self.inner.control.clone()).await?);
        self.record_content_schema_once(account_id).await;
        // H006: an open is the expensive event in this registry, because the
        // content store migrates and the provider file and MCP config load.
        let metrics = eggui_core::metrics::global();
        metrics
            .account_runtime_open_duration_ms
            .observe_ms(started.elapsed().as_secs_f64() * 1000.0);
        metrics.account_runtime_opens_total.inc();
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
        eggui_core::metrics::global()
            .account_runtime_open
            .set(state.entries.len() as i64);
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
        eggui_core::metrics::global()
            .account_runtime_open
            .set(state.entries.len() as i64);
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

    /// The open runtime for an account, if it is already open.
    fn open_runtime(&self, account_id: &str) -> Result<Option<Arc<AccountRuntime>>, AccountError> {
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| AccountError("The account registry is not available.".into()))?;
        let Some(entry) = state.entries.get(account_id) else {
            return Ok(None);
        };
        let runtime = entry.runtime.clone();
        touch(&mut state, account_id);
        Ok(Some(runtime))
    }

    /// H009: record the account content schema once per process.
    ///
    /// The open above is what runs the content migration, so the first open in
    /// this process is the only one that can change what the inventory holds. A
    /// later open of the same account, after an eviction, would write the value
    /// already stored: one control write per open for no new information, and
    /// one network round trip per open once H011 moves the table to Postgres.
    /// A failed write is retried on the next open, so the inventory still
    /// converges.
    async fn record_content_schema_once(&self, account_id: &str) {
        let already = {
            let recorded = match self.inner.recorded.lock() {
                Ok(recorded) => recorded,
                Err(poisoned) => poisoned.into_inner(),
            };
            recorded.contains(account_id)
        };
        if already {
            return;
        }
        let written = self
            .inner
            .control
            .record_content_schema(
                account_id,
                eggui_store::SCHEMA_VERSION,
                eggui_control::now_ms(),
            )
            .await;
        if written.is_ok()
            && let Ok(mut recorded) = self.inner.recorded.lock()
        {
            recorded.insert(account_id.to_owned());
        }
    }

    /// The lock that makes the opening of one account single-flight.
    fn open_lock(&self, account_id: &str) -> Arc<AsyncMutex<()>> {
        let mut locks = match self.inner.opens.lock() {
            Ok(locks) => locks,
            Err(poisoned) => poisoned.into_inner(),
        };
        // A lock nobody waits for any more is dropped: the map holds its
        // last reference, so the count tells us that it is free.
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        locks
            .entry(account_id.to_owned())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Barrier;

    fn registry(directory: &std::path::Path) -> AccountRegistry {
        let control = Arc::new(
            ControlStore::open_sync(directory.join("control.sqlite3"))
                .expect("the control store opens"),
        );
        AccountRegistry::new(control, directory.join("data"))
    }

    #[tokio::test]
    async fn one_account_opens_once_under_concurrent_callers() {
        let directory = tempfile::tempdir().unwrap();
        let registry = Arc::new(registry(directory.path()));
        let callers = 8;
        let barrier = Arc::new(Barrier::new(callers));
        let mut handles = Vec::new();
        for _ in 0..callers {
            let registry = registry.clone();
            let barrier = barrier.clone();
            handles.push(tokio::spawn(async move {
                barrier.wait().await;
                registry.runtime("tenant-a").await
            }));
        }
        let mut runtimes = Vec::new();
        for handle in handles {
            runtimes.push(
                handle
                    .await
                    .expect("the task joins")
                    .expect("the account opens"),
            );
        }
        // Every caller gets the same runtime, and the account was opened
        // once: the store migrates the account database when it opens it,
        // so a second concurrent open would race that migration.
        for runtime in &runtimes[1..] {
            assert!(Arc::ptr_eq(&runtimes[0], runtime));
        }
        assert_eq!(registry.open_count(), 1);
    }

    #[tokio::test]
    async fn a_closed_account_opens_again() {
        let directory = tempfile::tempdir().unwrap();
        let registry = registry(directory.path());
        let first = registry.runtime("tenant-a").await.unwrap();
        registry.close("tenant-a").await.unwrap();
        assert_eq!(registry.open_count(), 0);
        let second = registry.runtime("tenant-a").await.unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(registry.open_count(), 1);
    }
}
