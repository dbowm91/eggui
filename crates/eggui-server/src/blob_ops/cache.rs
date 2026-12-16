//! A node-wide byte-budgeted, verified attachment read cache.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex, MutexGuard},
};

use bytes::Bytes;

use crate::blob::sha256_hex;

/// Default node-wide cache budget: 1 GiB.
pub const DEFAULT_CACHE_BUDGET_BYTES: usize = 1024 * 1024 * 1024;
/// Maximum cached attachment entries, regardless of the byte budget.
pub const MAX_CACHE_ENTRIES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct CacheKey {
    account_id: String,
    sha256: String,
}

#[derive(Debug)]
struct CacheEntry {
    bytes: Bytes,
    last_used: u64,
}

#[derive(Debug)]
struct CacheState {
    budget_bytes: usize,
    used_bytes: usize,
    clock: u64,
    entries: HashMap<CacheKey, CacheEntry>,
    lru: BTreeSet<(u64, CacheKey)>,
}

/// A cloneable cache shared by every bucket-backed account on this node.
#[derive(Debug, Clone)]
pub struct BlobReadCache {
    state: Arc<Mutex<CacheState>>,
}

impl Default for BlobReadCache {
    fn default() -> Self {
        Self::new(DEFAULT_CACHE_BUDGET_BYTES)
    }
}

impl BlobReadCache {
    /// Create a cache with a node-wide byte budget. A zero budget disables it.
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            state: Arc::new(Mutex::new(CacheState {
                budget_bytes,
                used_bytes: 0,
                clock: 0,
                entries: HashMap::new(),
                lru: BTreeSet::new(),
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, CacheState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn next_clock(state: &mut CacheState) -> u64 {
        state.clock = state.clock.saturating_add(1);
        state.clock
    }

    /// Return a verified cached object as shared immutable bytes, or None on a miss.
    ///
    /// The lock is released before hashing. A corrupt entry is removed only if
    /// the key still points at the exact byte allocation that was verified.
    pub async fn get(&self, account_id: &str, sha256: &str) -> Option<Bytes> {
        let key = CacheKey {
            account_id: account_id.to_owned(),
            sha256: sha256.to_owned(),
        };
        let bytes = {
            let mut state = self.lock();
            if state.budget_bytes == 0 {
                return None;
            }
            let old_tick = state.entries.get(&key)?.last_used;
            state.lru.remove(&(old_tick, key.clone()));
            let tick = Self::next_clock(&mut state);
            let entry = state.entries.get_mut(&key)?;
            entry.last_used = tick;
            let bytes = entry.bytes.clone();
            state.lru.insert((tick, key.clone()));
            bytes
        };

        let expected = sha256.to_owned();
        let verified_bytes = bytes.clone();
        let checked = tokio::task::spawn_blocking(move || sha256_hex(&verified_bytes) == expected)
            .await
            .unwrap_or(false);
        if checked {
            return Some(bytes);
        }

        let mut state = self.lock();
        let same_generation = state.entries.get(&key).is_some_and(|entry| {
            entry.bytes.len() == bytes.len() && entry.bytes.as_ptr() == bytes.as_ptr()
        });
        if same_generation {
            Self::remove_locked(&mut state, &key);
        }
        None
    }

    /// Insert verified bytes, evicting least-recently-used entries as needed.
    /// Returns whether the bytes were retained.
    pub async fn put(&self, account_id: &str, sha256: &str, bytes: Bytes) -> bool {
        {
            let state = self.lock();
            if state.budget_bytes == 0 || bytes.len() > state.budget_bytes {
                return false;
            }
        }
        let expected = sha256.to_owned();
        let check_bytes = bytes.clone();
        if !tokio::task::spawn_blocking(move || sha256_hex(&check_bytes) == expected)
            .await
            .unwrap_or(false)
        {
            return false;
        }

        let key = CacheKey {
            account_id: account_id.to_owned(),
            sha256: sha256.to_owned(),
        };
        let mut state = self.lock();
        if state.budget_bytes == 0 || bytes.len() > state.budget_bytes {
            return false;
        }
        Self::remove_locked(&mut state, &key);
        while state.used_bytes.saturating_add(bytes.len()) > state.budget_bytes
            || state.entries.len() >= MAX_CACHE_ENTRIES
        {
            let Some((tick, oldest)) = state.lru.iter().next().cloned() else {
                break;
            };
            state.lru.remove(&(tick, oldest.clone()));
            if let Some(entry) = state.entries.remove(&oldest) {
                state.used_bytes = state.used_bytes.saturating_sub(entry.bytes.len());
            }
        }
        let tick = Self::next_clock(&mut state);
        state.used_bytes = state.used_bytes.saturating_add(bytes.len());
        state.lru.insert((tick, key.clone()));
        state.entries.insert(
            key,
            CacheEntry {
                bytes,
                last_used: tick,
            },
        );
        true
    }

    fn remove_locked(state: &mut CacheState, key: &CacheKey) -> bool {
        match state.entries.remove(key) {
            Some(entry) => {
                state.lru.remove(&(entry.last_used, key.clone()));
                state.used_bytes = state.used_bytes.saturating_sub(entry.bytes.len());
                true
            }
            None => false,
        }
    }

    /// Return (budget bytes, currently used bytes).
    pub async fn cache_bytes(&self) -> (usize, usize) {
        let state = self.lock();
        (state.budget_bytes, state.used_bytes)
    }

    /// Number of retained entries.
    pub async fn entry_count(&self) -> usize {
        self.lock().entries.len()
    }

    /// Remove one cached object, returning whether an entry was present.
    pub async fn remove(&self, account_id: &str, sha256: &str) -> bool {
        Self::remove_locked(
            &mut self.lock(),
            &CacheKey {
                account_id: account_id.to_owned(),
                sha256: sha256.to_owned(),
            },
        )
    }

    /// Remove every cached object belonging to one account.
    pub async fn remove_account(&self, account_id: &str) -> usize {
        self.remove_account_now(account_id)
    }

    /// Remove every cached object belonging to one account without awaiting.
    ///
    /// The registry's synchronous close/eviction hooks call this; it takes
    /// only the short cache lock and performs no backend I/O.
    pub fn remove_account_now(&self, account_id: &str) -> usize {
        let mut state = self.lock();
        let keys = state
            .entries
            .keys()
            .filter(|key| key.account_id == account_id)
            .cloned()
            .collect::<Vec<_>>();
        let removed = keys.len();
        for key in keys {
            Self::remove_locked(&mut state, &key);
        }
        removed
    }

    /// Remove every cached object.
    pub async fn clear(&self) {
        let mut state = self.lock();
        state.entries.clear();
        state.lru.clear();
        state.used_bytes = 0;
    }

    /// Replace an entry's bytes without re-hashing, for corruption tests.
    #[cfg(test)]
    pub(crate) async fn overwrite_for_test(
        &self,
        account_id: &str,
        sha256: &str,
        bytes: Bytes,
    ) -> bool {
        let key = CacheKey {
            account_id: account_id.to_owned(),
            sha256: sha256.to_owned(),
        };
        let mut state = self.lock();
        let Some(old_len) = state.entries.get(&key).map(|entry| entry.bytes.len()) else {
            return false;
        };
        state.used_bytes = state
            .used_bytes
            .saturating_sub(old_len)
            .saturating_add(bytes.len());
        if let Some(entry) = state.entries.get_mut(&key) {
            entry.bytes = bytes;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{BlobReadCache, MAX_CACHE_ENTRIES};
    use crate::blob::sha256_hex;
    use bytes::Bytes;

    #[tokio::test]
    async fn one_budget_is_shared_between_accounts_and_keys_are_isolated() {
        let cache = BlobReadCache::new(6);
        let first = Bytes::from_static(b"one");
        let second = Bytes::from_static(b"two");
        let first_hash = sha256_hex(&first);
        let second_hash = sha256_hex(&second);
        assert!(cache.put("a", &first_hash, first.clone()).await);
        assert!(cache.put("b", &second_hash, second.clone()).await);
        assert_eq!(cache.get("a", &first_hash).await, Some(first));
        assert_eq!(cache.get("b", &second_hash).await, Some(second));
        assert_eq!(cache.cache_bytes().await, (6, 6));
        assert_eq!(cache.get("b", &first_hash).await, None);
    }

    #[tokio::test]
    async fn cache_evicts_lru_and_rejects_digest_mismatch() {
        let cache = BlobReadCache::new(6);
        let first = Bytes::from_static(b"one");
        let second = Bytes::from_static(b"two");
        let third = Bytes::from_static(b"tri");
        let first_hash = sha256_hex(&first);
        let second_hash = sha256_hex(&second);
        let third_hash = sha256_hex(&third);
        assert!(cache.put("acct", &first_hash, first).await);
        assert!(cache.put("acct", &second_hash, second).await);
        assert!(cache.get("acct", &first_hash).await.is_some());
        assert!(cache.put("acct", &third_hash, third).await);
        assert!(cache.get("acct", &second_hash).await.is_none());
        assert!(
            !cache
                .put("acct", &first_hash, Bytes::from_static(b"bad"))
                .await
        );
        assert_eq!(cache.cache_bytes().await, (6, 6));
        cache.clear().await;
        assert_eq!(cache.entry_count().await, 0);
    }

    #[tokio::test]
    async fn cache_enforces_the_entry_count_bound() {
        let cache = BlobReadCache::new(usize::MAX);
        let bytes = Bytes::from_static(b"one");
        let hash = sha256_hex(&bytes);
        for index in 0..=MAX_CACHE_ENTRIES {
            let account_id = format!("acct-{index}");
            assert!(cache.put(&account_id, &hash, bytes.clone()).await);
        }
        assert_eq!(cache.entry_count().await, MAX_CACHE_ENTRIES);
        assert!(cache.get("acct-0", &hash).await.is_none());
        assert!(cache.get("acct-1", &hash).await.is_some());
    }

    #[tokio::test]
    async fn corruption_is_a_miss_and_only_the_same_generation_is_removed() {
        let cache = BlobReadCache::new(32);
        let bytes = Bytes::from_static(b"original");
        let hash = sha256_hex(&bytes);
        assert!(cache.put("acct", &hash, bytes).await);
        assert!(
            cache
                .overwrite_for_test("acct", &hash, Bytes::from_static(b"tampered"))
                .await
        );
        assert!(cache.get("acct", &hash).await.is_none());
        assert_eq!(cache.cache_bytes().await, (32, 0));
    }

    #[tokio::test]
    async fn disabled_cache_and_account_invalidation_do_not_retain_bytes() {
        let disabled = BlobReadCache::new(0);
        let bytes = Bytes::from_static(b"body");
        let hash = sha256_hex(&bytes);
        assert!(!disabled.put("acct", &hash, bytes.clone()).await);
        assert!(disabled.get("acct", &hash).await.is_none());
        assert_eq!(disabled.cache_bytes().await, (0, 0));

        let cache = BlobReadCache::new(32);
        assert!(cache.put("acct", &hash, bytes).await);
        assert_eq!(cache.remove_account("other").await, 0);
        assert_eq!(cache.remove_account("acct").await, 1);
        assert_eq!(cache.cache_bytes().await, (32, 0));
    }
}
