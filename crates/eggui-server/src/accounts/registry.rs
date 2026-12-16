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
use crate::blob_ops::cache::BlobReadCache;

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
    /// Runtime opens that have reserved capacity but have not inserted yet.
    pending_open: usize,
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
    /// H033: the node-wide verified read cache cleared when an account
    /// runtime is closed or evicted.
    cache: Arc<BlobReadCache>,
}

/// The open account runtimes.
pub struct AccountRegistry {
    inner: Arc<Inner>,
}

impl AccountRegistry {
    /// Build a registry over one data directory.
    pub fn new(control: Arc<ControlStore>, data_dir: impl Into<PathBuf>) -> Self {
        Self::new_with_limit(control, data_dir, MAX_OPEN_ACCOUNTS)
    }

    /// Build a registry with an explicit, validated runtime bound.
    pub fn new_with_limit(
        control: Arc<ControlStore>,
        data_dir: impl Into<PathBuf>,
        limit: usize,
    ) -> Self {
        Self::new_with_limit_and_cache(
            control,
            data_dir,
            limit,
            crate::blob_service::node_read_cache(),
        )
    }

    /// Build a registry with an explicit runtime bound and read cache.
    pub fn new_with_limit_and_cache(
        control: Arc<ControlStore>,
        data_dir: impl Into<PathBuf>,
        limit: usize,
        cache: Arc<BlobReadCache>,
    ) -> Self {
        assert!(
            (1..=256).contains(&limit),
            "runtime limit must be in 1..=256"
        );
        Self {
            inner: Arc::new(Inner {
                control,
                data_dir: data_dir.into(),
                limit,
                state: Mutex::new(State::default()),
                opens: Mutex::new(HashMap::new()),
                recorded: Mutex::new(HashSet::new()),
                cache,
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
    pub async fn runtime(&self, account_id: &str) -> Result<Arc<AccountRuntime>, RuntimeError> {
        // Existing accounts remain serviceable at capacity.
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
        let mut reservation = self.reserve_slot()?;
        let started = std::time::Instant::now();
        let runtime =
            Arc::new(AccountRuntime::open(account_id, paths, self.inner.control.clone()).await?);
        self.record_content_schema_once(account_id).await;
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| AccountError("The account registry is not available.".into()))?;
        if let Some(entry) = state.entries.get(account_id) {
            let runtime = entry.runtime.clone();
            touch(&mut state, account_id);
            reservation.release_locked(&mut state);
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
        reservation.release_locked(&mut state);
        eggui_core::metrics::global()
            .account_runtime_open
            .set(state.entries.len() as i64);
        // H006: an open is the expensive event in this registry, because the
        // content store migrates and the provider file and MCP config load.
        let metrics = eggui_core::metrics::global();
        metrics
            .account_runtime_open_duration_ms
            .observe_ms(started.elapsed().as_secs_f64() * 1000.0);
        metrics.account_runtime_opens_total.inc();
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
        drop(state);
        self.inner.cache.remove_account_now(account_id);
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

    /// Atomically reserve a slot, evicting the least-recently-used idle runtime
    /// when needed. Pending opens count against the same hard bound.
    fn reserve_slot(&self) -> Result<RuntimeReservation, RuntimeError> {
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| AccountError("The account registry is not available.".into()))?;
        if state.entries.len().saturating_add(state.pending_open) >= self.inner.limit {
            let Some(victim) = evict_lru_unpinned(&mut state) else {
                return Err(RuntimeError::NodeCapacityReached);
            };
            self.inner.cache.remove_account_now(&victim);
            eggui_core::metrics::global()
                .account_runtime_open
                .set(state.entries.len() as i64);
        }
        state.pending_open += 1;
        Ok(RuntimeReservation {
            inner: self.inner.clone(),
            active: true,
        })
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

/// Evict one least-recently-used unpinned runtime, returning its account id.
fn evict_lru_unpinned(state: &mut State) -> Option<String> {
    let victim = state
        .order
        .iter()
        .find(|id| {
            state
                .entries
                .get(*id)
                .is_some_and(|entry| entry.pinned == 0)
        })
        .cloned()?;
    state.entries.remove(&victim);
    state.order.retain(|id| id != &victim);
    Some(victim)
}

/// A typed failure from opening a runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeError {
    /// Opening an account failed for a reason other than node capacity.
    Account(AccountError),
    /// Every runtime slot is occupied by a pinned runtime.
    NodeCapacityReached,
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Account(error) => write!(formatter, "{error}"),
            Self::NodeCapacityReached => write!(
                formatter,
                "The node has no available account runtime capacity."
            ),
        }
    }
}

impl std::error::Error for RuntimeError {}

impl From<AccountError> for RuntimeError {
    fn from(error: AccountError) -> Self {
        Self::Account(error)
    }
}

impl From<RuntimeError> for AccountError {
    fn from(error: RuntimeError) -> Self {
        match error {
            RuntimeError::Account(error) => error,
            RuntimeError::NodeCapacityReached => {
                AccountError("The node has no available account runtime capacity.".into())
            }
        }
    }
}

struct RuntimeReservation {
    inner: Arc<Inner>,
    active: bool,
}

impl RuntimeReservation {
    fn release_locked(&mut self, state: &mut State) {
        if self.active {
            state.pending_open = state.pending_open.saturating_sub(1);
            self.active = false;
        }
    }
}

impl Drop for RuntimeReservation {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.pending_open = state.pending_open.saturating_sub(1);
        self.active = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Barrier;

    fn registry(directory: &std::path::Path) -> AccountRegistry {
        registry_with_limit(directory, MAX_OPEN_ACCOUNTS)
    }

    fn registry_with_limit(directory: &std::path::Path, limit: usize) -> AccountRegistry {
        let control = Arc::new(
            ControlStore::open_sync(directory.join("control.sqlite3"))
                .expect("the control store opens"),
        );
        AccountRegistry::new_with_limit(control, directory.join("data"), limit)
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

    #[tokio::test]
    async fn pinned_runtime_refuses_new_account_but_keeps_existing_account_available() {
        let directory = tempfile::tempdir().unwrap();
        let registry = registry_with_limit(directory.path(), 1);
        let first = registry.runtime("tenant-a").await.unwrap();
        let pin = registry.pin("tenant-a");

        assert!(matches!(
            registry.runtime("tenant-b").await,
            Err(RuntimeError::NodeCapacityReached)
        ));
        let existing = registry.runtime("tenant-a").await.unwrap();
        assert!(Arc::ptr_eq(&first, &existing));
        assert_eq!(registry.open_count(), 1);

        drop(pin);
        registry.runtime("tenant-b").await.unwrap();
        assert_eq!(registry.open_count(), 1);
        assert_eq!(registry.open_accounts(), vec!["tenant-b"]);
    }

    #[tokio::test]
    async fn failed_open_releases_its_reserved_slot() {
        let directory = tempfile::tempdir().unwrap();
        let blocked_data = directory.path().join("not-a-directory");
        std::fs::write(&blocked_data, b"file").unwrap();
        let control = Arc::new(
            ControlStore::open_sync(directory.path().join("control.sqlite3"))
                .expect("the control store opens"),
        );
        let registry = AccountRegistry::new_with_limit(control, blocked_data.clone(), 1);

        assert!(matches!(
            registry.runtime("tenant-a").await,
            Err(RuntimeError::Account(_))
        ));
        assert_eq!(registry.open_count(), 0);
        assert_eq!(registry.inner.state.lock().unwrap().pending_open, 0);

        std::fs::remove_file(&blocked_data).unwrap();
        registry.runtime("tenant-a").await.unwrap();
        assert_eq!(registry.open_count(), 1);
        assert_eq!(registry.inner.state.lock().unwrap().pending_open, 0);
    }

    #[tokio::test]
    async fn concurrent_distinct_opens_never_exceed_the_configured_bound() {
        let directory = tempfile::tempdir().unwrap();
        let registry = Arc::new(registry_with_limit(directory.path(), 2));
        let barrier = Arc::new(Barrier::new(6));
        let mut handles = Vec::new();
        for index in 0..6 {
            let registry = registry.clone();
            let barrier = barrier.clone();
            handles.push(tokio::spawn(async move {
                barrier.wait().await;
                registry.runtime(&format!("tenant-{index}")).await
            }));
        }
        for handle in handles {
            if let Err(error) = handle.await.unwrap() {
                assert_eq!(error, RuntimeError::NodeCapacityReached);
            }
            assert!(registry.open_count() <= registry.limit());
        }
        assert!(registry.open_count() <= 2);
    }

    #[tokio::test]
    async fn h033_registry_close_and_eviction_invalidate_the_node_read_cache() {
        let directory = tempfile::tempdir().unwrap();
        let control = Arc::new(
            ControlStore::open_sync(directory.path().join("control.sqlite3"))
                .expect("the control store opens"),
        );
        let cache = Arc::new(crate::blob_ops::cache::BlobReadCache::new(1024));
        let registry = AccountRegistry::new_with_limit_and_cache(
            control,
            directory.path().join("data"),
            1,
            cache.clone(),
        );
        registry.runtime("tenant-a").await.unwrap();
        let bytes_a = b"tenant a cached bytes";
        let sha_a = crate::blob::sha256_hex(bytes_a);
        assert!(
            cache
                .put("tenant-a", &sha_a, bytes::Bytes::from_static(bytes_a))
                .await
        );
        registry.close("tenant-a").await.unwrap();
        assert!(
            cache.get("tenant-a", &sha_a).await.is_none(),
            "closing a runtime must clear that account's cached bytes"
        );

        registry.runtime("tenant-a").await.unwrap();
        assert!(
            cache
                .put("tenant-a", &sha_a, bytes::Bytes::from_static(bytes_a))
                .await
        );
        registry.runtime("tenant-b").await.unwrap();
        assert_eq!(registry.open_accounts(), vec!["tenant-b"]);
        assert!(
            cache.get("tenant-a", &sha_a).await.is_none(),
            "evicting a runtime must clear that account's cached bytes"
        );
        let bytes_b = b"tenant b cached bytes";
        let sha_b = crate::blob::sha256_hex(bytes_b);
        assert!(
            cache
                .put("tenant-b", &sha_b, bytes::Bytes::from_static(bytes_b))
                .await
        );
        assert!(cache.get("tenant-b", &sha_b).await.is_some());
    }
}
