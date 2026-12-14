//! A byte-budgeted, verified local read cache.

use std::{collections::HashMap, sync::Arc};

use tokio::sync::Mutex;

use crate::blob::sha256_hex;

/// Default bounded-cache budget: 1 GiB.
pub const DEFAULT_CACHE_BUDGET_BYTES: usize = 1024 * 1024 * 1024;

#[derive(Debug)]
struct CacheEntry {
    bytes: Vec<u8>,
    last_used: u64,
}

#[derive(Debug)]
struct CacheState {
    budget_bytes: usize,
    used_bytes: usize,
    clock: u64,
    entries: HashMap<String, CacheEntry>,
}

/// A cloneable cache shared safely across request handlers.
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
    /// Create a cache with a byte budget.
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            state: Arc::new(Mutex::new(CacheState {
                budget_bytes,
                used_bytes: 0,
                clock: 0,
                entries: HashMap::new(),
            })),
        }
    }

    /// Return a cached object, or None on a miss.
    ///
    /// Hashes are checked again on read so even an internally corrupted cache
    /// entry is removed rather than served.
    pub async fn get(&self, sha256: &str) -> Option<Vec<u8>> {
        let mut state = self.state.lock().await;
        let entry = state.entries.get(sha256)?;
        if sha256_hex(&entry.bytes) != sha256 {
            if let Some(entry) = state.entries.remove(sha256) {
                state.used_bytes = state.used_bytes.saturating_sub(entry.bytes.len());
            }
            return None;
        }
        state.clock = state.clock.saturating_add(1);
        let now = state.clock;
        let entry = state.entries.get_mut(sha256)?;
        entry.last_used = now;
        Some(entry.bytes.clone())
    }

    /// Insert verified bytes, evicting least-recently-used entries as needed.
    ///
    /// The key must be the lowercase SHA-256 of the byte vector. A mismatch
    /// (or an object larger than the whole budget) is not cached. Returns
    /// whether the bytes were retained.
    pub async fn put(&self, sha256: &str, bytes: Vec<u8>) -> bool {
        if sha256_hex(&bytes) != sha256 {
            return false;
        }
        let mut state = self.state.lock().await;
        let size = bytes.len();
        if size > state.budget_bytes {
            return false;
        }
        if let Some(old) = state.entries.remove(sha256) {
            state.used_bytes = state.used_bytes.saturating_sub(old.bytes.len());
        }
        while state.used_bytes.saturating_add(size) > state.budget_bytes {
            let Some(oldest) = state
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(old) = state.entries.remove(&oldest) {
                state.used_bytes = state.used_bytes.saturating_sub(old.bytes.len());
            }
        }
        state.clock = state.clock.saturating_add(1);
        let last_used = state.clock;
        state.used_bytes = state.used_bytes.saturating_add(size);
        state
            .entries
            .insert(sha256.to_owned(), CacheEntry { bytes, last_used });
        true
    }

    /// Return (budget bytes, currently used bytes).
    pub async fn cache_bytes(&self) -> (usize, usize) {
        let state = self.state.lock().await;
        (state.budget_bytes, state.used_bytes)
    }

    /// Remove one cached object, returning whether an entry was present.
    ///
    /// H020: a bucket delete that removes the last attachment referencing a
    /// SHA also drops its cache entry so memory stays bounded and stale bytes
    /// cannot linger after the object is gone.
    pub async fn remove(&self, sha256: &str) -> bool {
        let mut state = self.state.lock().await;
        match state.entries.remove(sha256) {
            Some(entry) => {
                state.used_bytes = state.used_bytes.saturating_sub(entry.bytes.len());
                true
            }
            None => false,
        }
    }

    /// Remove every cached object.
    pub async fn clear(&self) {
        let mut state = self.state.lock().await;
        state.entries.clear();
        state.used_bytes = 0;
    }

    /// Replace an entry's bytes without re-hashing, so tests can prove a hit
    /// whose bytes no longer match the key is dropped and re-fetched.
    #[cfg(test)]
    pub(crate) async fn overwrite_for_test(&self, sha256: &str, bytes: Vec<u8>) -> bool {
        let mut state = self.state.lock().await;
        let Some(old_len) = state.entries.get(sha256).map(|entry| entry.bytes.len()) else {
            return false;
        };
        state.used_bytes = state
            .used_bytes
            .saturating_sub(old_len)
            .saturating_add(bytes.len());
        if let Some(entry) = state.entries.get_mut(sha256) {
            entry.bytes = bytes;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::BlobReadCache;
    use crate::blob::sha256_hex;

    #[tokio::test]
    async fn cache_evicts_least_recently_used_and_enforces_hashes() {
        let cache = BlobReadCache::new(6);
        let first = b"one".to_vec();
        let second = b"two".to_vec();
        let third = b"tri".to_vec();
        let first_hash = sha256_hex(&first);
        let second_hash = sha256_hex(&second);
        let third_hash = sha256_hex(&third);

        assert!(cache.put(&first_hash, first).await);
        assert!(cache.put(&second_hash, second).await);
        assert_eq!(cache.get(&first_hash).await.as_deref(), Some(&b"one"[..]));
        assert!(cache.put(&third_hash, third).await);
        assert!(cache.get(&second_hash).await.is_none());
        assert_eq!(cache.get(&first_hash).await.as_deref(), Some(&b"one"[..]));
        assert_eq!(cache.get(&third_hash).await.as_deref(), Some(&b"tri"[..]));
        assert_eq!(cache.cache_bytes().await, (6, 6));
        assert!(!cache.put(&first_hash, b"bad".to_vec()).await);
        cache.clear().await;
        assert_eq!(cache.cache_bytes().await, (6, 0));
    }

    #[tokio::test]
    async fn cache_does_not_keep_an_object_larger_than_its_budget() {
        let cache = BlobReadCache::new(2);
        let bytes = b"large".to_vec();
        assert!(!cache.put(&sha256_hex(&bytes), bytes).await);
        assert_eq!(cache.cache_bytes().await, (2, 0));
    }
}
