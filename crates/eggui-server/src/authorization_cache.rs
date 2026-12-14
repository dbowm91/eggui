//! Bounded process-local account and permission snapshots for request authorization.
//!
//! Entries share the session revocation epoch and expire no later than the
//! session-cache TTL. A control outage can serve only an unexpired snapshot;
//! misses and expired entries still fail closed.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use eggui_control::{Account, ControlError, ControlStore};

use crate::session_cache::{
    MillisClock, SESSION_CACHE_TTL_MS, SESSION_EPOCH_POLL_MS, SESSION_EPOCH_RETRY_MS,
    SystemMillisClock,
};

/// Maximum account/permission snapshots retained by one process.
pub const AUTHORIZATION_CACHE_CAPACITY: usize = 4_096;

#[derive(Debug, Clone)]
pub struct AuthorizationSnapshot {
    pub account: Account,
    pub permissions: Vec<String>,
}

#[derive(Clone)]
struct Cached {
    snapshot: Option<AuthorizationSnapshot>,
    fetched_at_ms: i64,
    epoch: Option<i64>,
}

struct CacheState {
    epoch: Option<i64>,
    epoch_checked_at_ms: i64,
    epoch_retry_at_ms: i64,
    generation: u64,
    entries: HashMap<String, Cached>,
}

/// A bounded cache of account state and effective permissions.
pub struct AuthorizationCache {
    control: Arc<ControlStore>,
    clock: Arc<dyn MillisClock>,
    state: Mutex<CacheState>,
    epoch_refresh: tokio::sync::Mutex<()>,
}

impl AuthorizationCache {
    pub fn new(control: Arc<ControlStore>) -> Self {
        Self::with_clock(control, Arc::new(SystemMillisClock))
    }

    pub fn with_clock(control: Arc<ControlStore>, clock: Arc<dyn MillisClock>) -> Self {
        let now = clock.now_ms();
        Self {
            control,
            clock,
            state: Mutex::new(CacheState {
                epoch: None,
                epoch_checked_at_ms: now.saturating_sub(SESSION_EPOCH_POLL_MS),
                epoch_retry_at_ms: 0,
                generation: 0,
                entries: HashMap::new(),
            }),
            epoch_refresh: tokio::sync::Mutex::new(()),
        }
    }

    /// Resolve one account snapshot; the boolean says whether it was a cache hit.
    pub async fn get(
        &self,
        account_id: &str,
    ) -> Result<(Option<AuthorizationSnapshot>, bool), ControlError> {
        self.refresh_epoch().await;
        for _ in 0..3 {
            let now = self.clock.now_ms();
            let (generation, epoch) = {
                let state = self.lock_state();
                let cached = state.entries.get(account_id).filter(|entry| {
                    entry.epoch == state.epoch
                        && now.saturating_sub(entry.fetched_at_ms) < SESSION_CACHE_TTL_MS
                });
                if let Some(entry) = cached {
                    return Ok((entry.snapshot.clone(), true));
                }
                (state.generation, state.epoch)
            };

            let account = self.control.account_by_id(account_id).await?;
            let snapshot = match account {
                Some(account) => {
                    let permissions = self.control.permissions_for_account(account_id).await?;
                    Some(AuthorizationSnapshot {
                        account,
                        permissions,
                    })
                }
                None => None,
            };
            let fetched_at_ms = self.clock.now_ms();
            let mut state = self.lock_state();
            if generation != state.generation || epoch != state.epoch {
                continue;
            }
            insert_cached(
                &mut state,
                account_id.to_owned(),
                Cached {
                    snapshot: snapshot.clone(),
                    fetched_at_ms,
                    epoch,
                },
                fetched_at_ms,
            );
            return Ok((snapshot, false));
        }
        Err(ControlError(
            "authorization_changed_during_read: retry the request".into(),
        ))
    }

    /// Invalidate one account after a local state/role/password mutation commits.
    pub fn invalidate_account(&self, account_id: &str) {
        let mut state = self.lock_state();
        state.generation = state.generation.wrapping_add(1);
        state.entries.remove(account_id);
    }

    /// Invalidate all entries after a local role-permission mutation commits.
    pub fn invalidate_all(&self) {
        let mut state = self.lock_state();
        state.generation = state.generation.wrapping_add(1);
        state.entries.clear();
    }

    async fn refresh_epoch(&self) {
        let now = self.clock.now_ms();
        let due = {
            let state = self.lock_state();
            now.saturating_sub(state.epoch_checked_at_ms) >= SESSION_EPOCH_POLL_MS
                && now >= state.epoch_retry_at_ms
        };
        if !due || self.epoch_refresh.try_lock().is_err() {
            return;
        }
        let now = self.clock.now_ms();
        let still_due = {
            let state = self.lock_state();
            now.saturating_sub(state.epoch_checked_at_ms) >= SESSION_EPOCH_POLL_MS
                && now >= state.epoch_retry_at_ms
        };
        if !still_due {
            return;
        }
        match self.control.session_epoch().await {
            Ok(epoch) => {
                let checked_at = self.clock.now_ms();
                let mut state = self.lock_state();
                if state.epoch != Some(epoch) {
                    state.entries.clear();
                    state.generation = state.generation.wrapping_add(1);
                    state.epoch = Some(epoch);
                }
                state.epoch_checked_at_ms = checked_at;
                state.epoch_retry_at_ms = 0;
            }
            Err(error) => {
                tracing::warn!(error = %error, "authorization epoch read failed; retaining only unexpired snapshots");
                let mut state = self.lock_state();
                state.epoch_retry_at_ms =
                    self.clock.now_ms().saturating_add(SESSION_EPOCH_RETRY_MS);
            }
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, CacheState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[cfg(test)]
    fn entry_count(&self) -> usize {
        self.lock_state().entries.len()
    }
}

fn insert_cached(state: &mut CacheState, key: String, entry: Cached, now_ms: i64) {
    state.entries.retain(|_, cached| {
        cached.epoch == state.epoch
            && now_ms.saturating_sub(cached.fetched_at_ms) < SESSION_CACHE_TTL_MS
    });
    if !state.entries.contains_key(&key)
        && state.entries.len() >= AUTHORIZATION_CACHE_CAPACITY
        && let Some(oldest) = state
            .entries
            .iter()
            .min_by_key(|(_, cached)| cached.fetched_at_ms)
            .map(|(key, _)| key.clone())
    {
        state.entries.remove(&oldest);
    }
    state.entries.insert(key, entry);
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;
    use eggui_control::{Role, now_ms};
    use rusqlite::Connection;

    struct ManualClock(AtomicI64);
    impl ManualClock {
        fn new() -> Self {
            Self(AtomicI64::new(10_000))
        }
        fn advance(&self, amount: i64) {
            self.0.fetch_add(amount, Ordering::SeqCst);
        }
    }
    impl MillisClock for ManualClock {
        fn now_ms(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    async fn setup() -> (
        Arc<ControlStore>,
        tempfile::TempDir,
        Arc<ManualClock>,
        AuthorizationCache,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let control = Arc::new(
            ControlStore::open(directory.path().join("control.sqlite3"))
                .await
                .unwrap(),
        );
        let now = now_ms();
        control
            .insert_account(&Account {
                id: "auth-cache-account".into(),
                username: "cache-user".into(),
                display_name: "Cache User".into(),
                password_hash: "hash".into(),
                role: "user".into(),
                role_id: "user".into(),
                state: "active".into(),
                data_root: String::new(),
                disabled_at_ms: None,
                must_change_password: false,
                created_at_ms: now,
                updated_at_ms: now,
                last_login_at_ms: None,
            })
            .await
            .unwrap();
        let clock = Arc::new(ManualClock::new());
        let cache = AuthorizationCache::with_clock(control.clone(), clock.clone());
        (control, directory, clock, cache)
    }

    #[tokio::test]
    async fn misses_then_hits_and_refetches_at_the_ttl() {
        let (control, _, clock, cache) = setup().await;
        let (first, first_hit) = cache.get("auth-cache-account").await.unwrap();
        assert!(!first_hit);
        assert_eq!(first.unwrap().account.state, "active");
        let (second, second_hit) = cache.get("auth-cache-account").await.unwrap();
        assert!(second_hit);
        assert!(second.is_some());
        assert_eq!(cache.entry_count(), 1);
        clock.advance(SESSION_CACHE_TTL_MS);
        let (_, expired_hit) = cache.get("auth-cache-account").await.unwrap();
        assert!(!expired_hit, "an entry at the TTL must be fetched again");
        assert_eq!(control.session_epoch().await.unwrap(), 0);
    }

    #[tokio::test]
    async fn local_invalidation_is_immediate_and_rejects_a_pre_mutation_fetch() {
        let (control, _, _, cache) = setup().await;
        cache.get("auth-cache-account").await.unwrap();
        control
            .update_account_audited(
                "auth-cache-account",
                None,
                Some("disabled"),
                None,
                None,
                now_ms(),
            )
            .await
            .unwrap();
        cache.invalidate_account("auth-cache-account");
        let (snapshot, hit) = cache.get("auth-cache-account").await.unwrap();
        assert!(!hit);
        assert_eq!(snapshot.unwrap().account.state, "disabled");
    }

    #[tokio::test]
    async fn shared_epoch_refreshes_role_and_state_changes() {
        let (control, _, clock, cache) = setup().await;
        cache.get("auth-cache-account").await.unwrap();
        control
            .update_account_audited(
                "auth-cache-account",
                None,
                Some("disabled"),
                None,
                None,
                now_ms(),
            )
            .await
            .unwrap();
        clock.advance(SESSION_EPOCH_POLL_MS);
        let (snapshot, hit) = cache.get("auth-cache-account").await.unwrap();
        assert!(!hit);
        assert_eq!(snapshot.unwrap().account.state, "disabled");

        let custom = Role {
            id: "cache-role".into(),
            name: "cache-role".into(),
            permissions: vec!["chat.use".into()],
            builtin: false,
            created_at_ms: 1,
            updated_at_ms: 1,
            member_count: 0,
        };
        control.create_role(custom, None, None).await.unwrap();
        control
            .update_account_audited(
                "auth-cache-account",
                Some("cache-role"),
                Some("active"),
                None,
                None,
                now_ms(),
            )
            .await
            .unwrap();
        clock.advance(SESSION_EPOCH_POLL_MS);
        cache.get("auth-cache-account").await.unwrap();
        control
            .update_role(
                "cache-role",
                "cache-role",
                vec!["server.read".into()],
                1,
                2,
                None,
                None,
            )
            .await
            .unwrap();
        clock.advance(SESSION_EPOCH_POLL_MS);
        let (role_snapshot, role_hit) = cache.get("auth-cache-account").await.unwrap();
        assert!(!role_hit);
        assert_eq!(role_snapshot.unwrap().permissions, vec!["server.read"]);
    }

    #[tokio::test]
    async fn password_reset_refreshes_must_change_password_even_without_live_sessions() {
        let (control, _, clock, cache) = setup().await;
        cache.get("auth-cache-account").await.unwrap();
        control
            .reset_password_audited("auth-cache-account", "new-hash", None, None, now_ms())
            .await
            .unwrap();
        clock.advance(SESSION_EPOCH_POLL_MS);
        let (snapshot, hit) = cache.get("auth-cache-account").await.unwrap();
        assert!(!hit);
        assert!(snapshot.unwrap().account.must_change_password);
    }

    #[tokio::test]
    async fn unexpired_entries_serve_during_outage_but_expired_entries_fail_closed() {
        let (control, directory, clock, cache) = setup().await;
        let (seeded, _) = cache.get("auth-cache-account").await.unwrap();
        assert!(seeded.is_some());
        let connection = Connection::open(directory.path().join("control.sqlite3")).unwrap();
        connection
            .execute_batch("ALTER TABLE accounts RENAME TO accounts_offline;")
            .unwrap();
        clock.advance(SESSION_EPOCH_POLL_MS);
        let (cached, hit) = cache.get("auth-cache-account").await.unwrap();
        assert!(hit);
        assert!(cached.is_some());
        clock.advance(SESSION_CACHE_TTL_MS);
        assert!(cache.get("auth-cache-account").await.is_err());
        drop(connection);
        drop(control);
    }
}
