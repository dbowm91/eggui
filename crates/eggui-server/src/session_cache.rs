//! Node-local session reads bounded by a shared revocation epoch.
//!
//! Session rows are cached briefly to avoid a control-database read on every
//! authenticated request. The shared epoch lets each node discard those rows
//! promptly when any node revokes a session.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use eggui_control::{ControlError, ControlStore, Session};

/// The maximum age of a cached session row before it is read again.
pub const SESSION_CACHE_TTL_MS: i64 = 30_000;

/// The maximum interval between reads of the shared session revocation epoch.
pub const SESSION_EPOCH_POLL_MS: i64 = 5_000;

/// The minimum wait before retrying the epoch after a failed control read.
///
/// A healthy node still polls every five seconds; during an outage this bounds
/// how often requests retry the control plane, while unexpired cached rows
/// keep serving until their TTL.
pub const SESSION_EPOCH_RETRY_MS: i64 = 1_000;

/// The maximum number of session token hashes retained by one node.
pub const SESSION_CACHE_CAPACITY: usize = 4_096;

/// A millisecond clock used to bound cached session and epoch state.
pub trait MillisClock: Send + Sync {
    fn now_ms(&self) -> i64;
}

/// The production clock backed by the control crate's millisecond clock.
#[derive(Debug, Default)]
pub struct SystemMillisClock;

impl MillisClock for SystemMillisClock {
    fn now_ms(&self) -> i64 {
        eggui_control::now_ms()
    }
}

#[derive(Clone)]
struct Cached {
    session: Option<Session>,
    fetched_at_ms: i64,
}

struct CacheState {
    epoch: i64,
    epoch_checked_at_ms: i64,
    epoch_retry_at_ms: i64,
    entries: HashMap<String, Cached>,
}

/// A bounded, node-local cache of control-plane session rows.
pub struct SessionCache {
    control: Arc<ControlStore>,
    clock: Arc<dyn MillisClock>,
    state: Mutex<CacheState>,
    epoch_refresh: tokio::sync::Mutex<()>,
}

impl SessionCache {
    /// Build a cache with the production millisecond clock.
    pub fn new(control: Arc<ControlStore>) -> Self {
        Self::with_clock(control, Arc::new(SystemMillisClock))
    }

    /// Build a cache with an injectable clock for deterministic expiry tests.
    pub fn with_clock(control: Arc<ControlStore>, clock: Arc<dyn MillisClock>) -> Self {
        let now_ms = clock.now_ms();
        Self {
            control,
            clock,
            state: Mutex::new(CacheState {
                epoch: 0,
                epoch_checked_at_ms: now_ms.saturating_sub(SESSION_EPOCH_POLL_MS),
                epoch_retry_at_ms: 0,
                entries: HashMap::new(),
            }),
            epoch_refresh: tokio::sync::Mutex::new(()),
        }
    }

    /// Resolve a token hash, refreshing the shared epoch and stale cache rows.
    ///
    /// A control-plane outage does not fail an unexpired cached session: a
    /// failed epoch read backs off for `SESSION_EPOCH_RETRY_MS` and serves
    /// the cached row until its TTL. Expired or uncached tokens still read the
    /// session table and fail closed when it cannot be reached.
    pub async fn lookup(&self, token_hash: &str) -> Result<Option<Session>, ControlError> {
        let now_ms = self.clock.now_ms();
        let refresh_due = {
            let state = self.lock_state();
            now_ms.saturating_sub(state.epoch_checked_at_ms) >= SESSION_EPOCH_POLL_MS
                && now_ms >= state.epoch_retry_at_ms
        };
        // try_lock instead of lock: an in-flight epoch read must not serialize
        // every other request behind a slow or failing control call. Requests
        // that skip the refresh keep serving cached rows (or fail closed on a
        // cache miss) and the next attempt is bounded by the retry deadline.
        if refresh_due && let Ok(_refresh_guard) = self.epoch_refresh.try_lock() {
            let now_ms = self.clock.now_ms();
            let still_due = {
                let state = self.lock_state();
                now_ms.saturating_sub(state.epoch_checked_at_ms) >= SESSION_EPOCH_POLL_MS
                    && now_ms >= state.epoch_retry_at_ms
            };
            if still_due {
                match self.control.session_epoch().await {
                    Ok(epoch) => {
                        let checked_at_ms = self.clock.now_ms();
                        let mut state = self.lock_state();
                        if state.epoch != epoch {
                            state.entries.clear();
                            state.epoch = epoch;
                        }
                        state.epoch_checked_at_ms = checked_at_ms;
                        state.epoch_retry_at_ms = 0;
                    }
                    Err(error) => {
                        tracing::warn!(
                            error = %error,
                            "the session epoch could not be read; serving cached sessions until their TTL"
                        );
                        let retry_at_ms =
                            self.clock.now_ms().saturating_add(SESSION_EPOCH_RETRY_MS);
                        let mut state = self.lock_state();
                        state.epoch_retry_at_ms = retry_at_ms;
                    }
                }
            }
        }

        let now_ms = self.clock.now_ms();
        let cached = {
            let state = self.lock_state();
            state
                .entries
                .get(token_hash)
                .filter(|entry| now_ms.saturating_sub(entry.fetched_at_ms) < SESSION_CACHE_TTL_MS)
                .map(|entry| entry.session.clone())
        };
        if let Some(session) = cached {
            return Ok(session);
        }

        let session = self.control.session_by_token_hash(token_hash).await?;
        let fetched_at_ms = self.clock.now_ms();
        let mut state = self.lock_state();
        insert_cached(
            &mut state,
            token_hash.to_owned(),
            Cached {
                session: session.clone(),
                fetched_at_ms,
            },
            fetched_at_ms,
        );
        Ok(session)
    }

    /// Stop trusting this node's cached row for a locally revoked session.
    pub fn invalidate(&self, token_hash: &str) {
        self.lock_state().entries.remove(token_hash);
    }

    fn lock_state(&self) -> MutexGuard<'_, CacheState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn insert_cached(state: &mut CacheState, token_hash: String, entry: Cached, now_ms: i64) {
    state
        .entries
        .retain(|_, cached| now_ms.saturating_sub(cached.fetched_at_ms) < SESSION_CACHE_TTL_MS);
    if !state.entries.contains_key(&token_hash)
        && state.entries.len() >= SESSION_CACHE_CAPACITY
        && let Some(oldest) = state
            .entries
            .iter()
            .min_by_key(|(_, cached)| cached.fetched_at_ms)
            .map(|(key, _)| key.clone())
    {
        state.entries.remove(&oldest);
    }
    state.entries.insert(token_hash, entry);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eggui_control::Account;
    use rusqlite::Connection;
    use std::sync::Mutex;

    const START_MS: i64 = 1_000_000;

    struct ManualClock(Mutex<i64>);

    impl ManualClock {
        fn new(now_ms: i64) -> Self {
            Self(Mutex::new(now_ms))
        }

        fn advance(&self, milliseconds: i64) {
            let mut now_ms = self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *now_ms += milliseconds;
        }
    }

    impl MillisClock for ManualClock {
        fn now_ms(&self) -> i64 {
            *self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        }
    }

    async fn seeded_stores() -> (Arc<ControlStore>, Arc<ControlStore>, tempfile::TempDir) {
        let directory = tempfile::tempdir().expect("create temporary control directory");
        let path = directory.path().join("control.sqlite3");
        let node_a = Arc::new(ControlStore::open_sync(path.clone()).expect("open node A store"));
        let node_b = Arc::new(ControlStore::open_sync(path).expect("open node B store"));
        let account = Account {
            id: "account-one".into(),
            username: "cache-test".into(),
            display_name: "Cache Test".into(),
            password_hash: "unused-test-hash".into(),
            role: "admin".into(),
            role_id: "admin".into(),
            state: "active".into(),
            data_root: String::new(),
            disabled_at_ms: None,
            must_change_password: false,
            created_at_ms: START_MS,
            updated_at_ms: START_MS,
            last_login_at_ms: None,
        };
        node_a
            .insert_account(&account)
            .await
            .expect("insert account");
        node_a
            .insert_session(&Session {
                id: "session-one".into(),
                account_id: account.id,
                token_hash: "token-hash-one".into(),
                created_at_ms: START_MS,
                last_seen_at_ms: START_MS,
                expires_at_ms: START_MS + 86_400_000,
                revoked_at_ms: None,
                user_agent: None,
                source_addr: None,
            })
            .await
            .expect("insert session");
        (node_a, node_b, directory)
    }

    fn manual_clock() -> Arc<ManualClock> {
        Arc::new(ManualClock::new(START_MS))
    }

    #[tokio::test]
    async fn a_cached_session_is_served_without_a_second_read_until_the_ttl() {
        let (node_a, _node_b, directory) = seeded_stores().await;
        let clock = manual_clock();
        let cache = SessionCache::with_clock(node_a, clock.clone());
        let cached = cache
            .lookup("token-hash-one")
            .await
            .expect("look up session")
            .expect("session exists");
        assert_eq!(cached.last_seen_at_ms, START_MS);

        let connection = Connection::open(directory.path().join("control.sqlite3"))
            .expect("open direct SQLite connection");
        connection
            .execute(
                "UPDATE sessions SET last_seen_at_ms = ?1 WHERE token_hash = ?2",
                rusqlite::params![START_MS + 12_345, "token-hash-one"],
            )
            .expect("update session directly");

        let still_cached = cache
            .lookup("token-hash-one")
            .await
            .expect("look up cached session")
            .expect("session exists");
        assert_eq!(still_cached.last_seen_at_ms, START_MS);

        clock.advance(SESSION_CACHE_TTL_MS + 1);
        let refreshed = cache
            .lookup("token-hash-one")
            .await
            .expect("read expired cache row")
            .expect("session exists");
        assert_eq!(refreshed.last_seen_at_ms, START_MS + 12_345);
    }

    #[tokio::test]
    async fn a_revocation_on_another_node_is_visible_within_the_epoch_poll() {
        let (node_a, node_b, _directory) = seeded_stores().await;
        let clock = manual_clock();
        let cache = SessionCache::with_clock(node_a, clock.clone());
        let cached = cache
            .lookup("token-hash-one")
            .await
            .expect("look up session")
            .expect("session exists");
        assert_eq!(cached.revoked_at_ms, None);

        let revoked_at_ms = START_MS + 1;
        node_b
            .revoke_session("session-one", revoked_at_ms)
            .await
            .expect("revoke session on node B");
        clock.advance(4_999);
        let before_poll = cache
            .lookup("token-hash-one")
            .await
            .expect("look up before epoch poll")
            .expect("cached session exists");
        assert_eq!(before_poll.revoked_at_ms, None);

        clock.advance(2);
        let after_poll = cache
            .lookup("token-hash-one")
            .await
            .expect("look up after epoch poll")
            .expect("revoked session still exists");
        assert_eq!(after_poll.revoked_at_ms, Some(revoked_at_ms));
        assert!(
            clock.now_ms().saturating_sub(revoked_at_ms) < SESSION_CACHE_TTL_MS,
            "the revocation was not observed before the cache TTL"
        );
    }

    fn insert_synthetic_entry(cache: &SessionCache, token_hash: String, fetched_at_ms: i64) {
        let session = Session {
            id: token_hash.clone(),
            account_id: "synthetic-account".into(),
            token_hash: token_hash.clone(),
            created_at_ms: fetched_at_ms,
            last_seen_at_ms: fetched_at_ms,
            expires_at_ms: fetched_at_ms + SESSION_CACHE_TTL_MS,
            revoked_at_ms: None,
            user_agent: None,
            source_addr: None,
        };
        let mut state = cache.lock_state();
        insert_cached(
            &mut state,
            token_hash,
            Cached {
                session: Some(session),
                fetched_at_ms,
            },
            fetched_at_ms,
        );
    }

    #[tokio::test]
    async fn the_cache_is_bounded_and_evicts_the_oldest_entry() {
        let directory = tempfile::tempdir().expect("create temporary control directory");
        let control = Arc::new(
            ControlStore::open_sync(directory.path().join("control.sqlite3"))
                .expect("open control store"),
        );
        let cache = SessionCache::with_clock(control, manual_clock());
        for index in 0..=SESSION_CACHE_CAPACITY {
            insert_synthetic_entry(&cache, format!("synthetic-{index}"), index as i64);
        }

        let state = cache.lock_state();
        assert_eq!(state.entries.len(), SESSION_CACHE_CAPACITY);
        assert!(!state.entries.contains_key("synthetic-0"));
        assert!(
            state
                .entries
                .contains_key(&format!("synthetic-{SESSION_CACHE_CAPACITY}"))
        );
    }

    /// Make every control-plane session and epoch read fail deterministically
    /// by moving the tables out of the way on a second SQLite connection.
    fn hide_control_tables(directory: &tempfile::TempDir, tables: &[&str]) -> Connection {
        let connection = Connection::open(directory.path().join("control.sqlite3"))
            .expect("open direct SQLite connection");
        for table in tables {
            connection
                .execute_batch(&format!("ALTER TABLE {table} RENAME TO {table}_offline;"))
                .expect("hide control-plane table");
        }
        connection
    }

    #[tokio::test]
    async fn a_cached_session_survives_an_epoch_read_failure_until_the_ttl() {
        let (node_a, _node_b, directory) = seeded_stores().await;
        let clock = manual_clock();
        let cache = SessionCache::with_clock(node_a, clock.clone());
        let cached = cache
            .lookup("token-hash-one")
            .await
            .expect("seed the cache from a healthy control plane")
            .expect("session exists");
        assert_eq!(cached.last_seen_at_ms, START_MS);

        let _connection = hide_control_tables(&directory, &["session_epoch", "sessions"]);
        clock.advance(SESSION_EPOCH_POLL_MS + 1);
        let after_poll = cache
            .lookup("token-hash-one")
            .await
            .expect("a cached session must survive an epoch read failure")
            .expect("session exists");
        assert_eq!(after_poll.last_seen_at_ms, START_MS);

        clock.advance(SESSION_CACHE_TTL_MS);
        let expired = cache.lookup("token-hash-one").await;
        assert!(
            expired.is_err(),
            "a cached row past its TTL must fail closed, got {expired:?}"
        );
    }

    #[tokio::test]
    async fn a_slow_epoch_refresh_does_not_block_cached_lookups() {
        let (node_a, _node_b, _directory) = seeded_stores().await;
        let clock = manual_clock();
        let cache = SessionCache::with_clock(node_a, clock.clone());
        cache
            .lookup("token-hash-one")
            .await
            .expect("seed the cache from a healthy control plane")
            .expect("session exists");
        clock.advance(SESSION_EPOCH_POLL_MS + 1);

        // Hold the refresh slot as a slow failing control read would.
        let _guard = cache.epoch_refresh.lock().await;
        let cached = tokio::time::timeout(
            std::time::Duration::from_millis(250),
            cache.lookup("token-hash-one"),
        )
        .await
        .expect("a request must not queue behind an in-flight epoch refresh")
        .expect("cached lookup succeeds")
        .expect("session exists");
        assert_eq!(cached.last_seen_at_ms, START_MS);
    }

    #[tokio::test]
    async fn cached_negative_stays_none_and_an_uncached_token_fails_closed_during_an_outage() {
        let (node_a, _node_b, directory) = seeded_stores().await;
        let clock = manual_clock();
        let cache = SessionCache::with_clock(node_a, clock.clone());
        cache
            .lookup("token-hash-one")
            .await
            .expect("seed the positive cache entry")
            .expect("session exists");
        assert!(
            cache
                .lookup("missing-token-hash")
                .await
                .expect("seed the negative cache entry")
                .is_none()
        );

        let _connection = hide_control_tables(&directory, &["session_epoch", "sessions"]);
        clock.advance(SESSION_EPOCH_POLL_MS + 1);

        let cached = cache
            .lookup("token-hash-one")
            .await
            .expect("cached positive entry is served during the outage");
        assert_eq!(cached.expect("session exists").last_seen_at_ms, START_MS);
        assert!(
            cache
                .lookup("missing-token-hash")
                .await
                .expect("cached negative entry is served during the outage")
                .is_none()
        );
        let uncached = cache.lookup("never-seen-token-hash").await;
        assert!(
            uncached.is_err(),
            "an uncached token must fail closed during an outage, got {uncached:?}"
        );
    }

    #[tokio::test]
    async fn a_changed_epoch_after_recovery_clears_the_cached_session() {
        let (node_a, node_b, directory) = seeded_stores().await;
        let clock = manual_clock();
        let cache = SessionCache::with_clock(node_a, clock.clone());
        cache
            .lookup("token-hash-one")
            .await
            .expect("seed the cache from a healthy control plane")
            .expect("session exists");

        // Hide only the epoch table: the cached row is served after the poll
        // is due, while the session lookup itself remains available.
        let connection = hide_control_tables(&directory, &["session_epoch"]);
        clock.advance(SESSION_EPOCH_POLL_MS + 1);
        let stale = cache
            .lookup("token-hash-one")
            .await
            .expect("cached session is served while the epoch read fails")
            .expect("session exists");
        assert_eq!(stale.revoked_at_ms, None);
        assert_eq!(
            cache.lock_state().epoch_retry_at_ms,
            clock.now_ms() + SESSION_EPOCH_RETRY_MS,
            "a failed epoch read sets the retry deadline"
        );

        connection
            .execute_batch("ALTER TABLE session_epoch_offline RENAME TO session_epoch;")
            .expect("restore the epoch table");
        let revoked_at_ms = START_MS + 2;
        node_b
            .revoke_session("session-one", revoked_at_ms)
            .await
            .expect("revoke session on node B");
        clock.advance(SESSION_EPOCH_RETRY_MS - 1);
        let before_retry = cache
            .lookup("token-hash-one")
            .await
            .expect("cached session is still served before the retry deadline")
            .expect("session exists");
        assert_eq!(
            before_retry.revoked_at_ms, None,
            "the retry deadline suppresses an immediate control read"
        );
        clock.advance(1);

        let recovered = cache
            .lookup("token-hash-one")
            .await
            .expect("recovery reads the changed epoch")
            .expect("revoked session still exists");
        assert_eq!(
            recovered.revoked_at_ms,
            Some(revoked_at_ms),
            "the cached pre-revocation row must be cleared when the epoch changes"
        );
    }
}
