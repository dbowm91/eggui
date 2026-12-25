//! In-flight attachment publications that GC must not collect.
//!
//! A writer marks an object before its bucket PUT and keeps the mark until
//! the control-plane row is published (or the publication fails and cleans
//! up). GC takes the same registry's exclusive gate around its pending check
//! and deletion, so a mark cannot slip in after the check and have its
//! freshly written bytes deleted.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

use tokio::sync::{Mutex as AsyncMutex, MutexGuard as AsyncMutexGuard};

use crate::blob::object_key;

/// Objects currently between a bucket write and their catalogue publication.
#[derive(Default)]
pub struct PendingPublications {
    /// Serializes marking an object pending against a GC check-and-delete.
    gate: AsyncMutex<()>,
    /// How many in-flight publications name each object key.
    pending: Mutex<HashMap<String, usize>>,
}

impl PendingPublications {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Mark one object pending before its bytes are written.
    ///
    /// Waits for an in-progress GC check-and-delete to finish, then records
    /// the mark so the next GC check skips the object.
    pub async fn mark(self: &Arc<Self>, account_id: &str, sha256: &str) -> PendingPublication {
        let key = object_key(account_id, sha256);
        let gate = self.gate.lock().await;
        {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *pending.entry(key.clone()).or_insert(0) += 1;
        }
        drop(gate);
        PendingPublication {
            registry: self.clone(),
            key,
        }
    }

    /// Whether an object is currently between a write and its row.
    pub fn is_pending(&self, account_id: &str, sha256: &str) -> bool {
        let key = object_key(account_id, sha256);
        let pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.get(&key).is_some_and(|count| *count > 0)
    }

    /// Hold the gate GC uses around its pending check and deletion.
    ///
    /// A mark waits for this guard to drop, so it cannot occur after GC's
    /// check and before the delete.
    pub async fn exclusive(&self) -> AsyncMutexGuard<'_, ()> {
        self.gate.lock().await
    }

    fn release(&self, key: &str) {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(count) = pending.get_mut(key) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                pending.remove(key);
            }
        }
    }
}

/// A mark that clears when the publication completes or is dropped.
pub struct PendingPublication {
    registry: Arc<PendingPublications>,
    key: String,
}

impl Drop for PendingPublication {
    fn drop(&mut self) {
        self.registry.release(&self.key);
    }
}

/// The node-wide pending registry shared by uploads and GC sweeps.
///
/// The key includes the account id, so accounts never contend over the same
/// object and a reopened account runtime still shares the marks of the
/// process.
pub fn node_registry() -> Arc<PendingPublications> {
    static NODE_PENDING: OnceLock<Arc<PendingPublications>> = OnceLock::new();
    NODE_PENDING
        .get_or_init(|| Arc::new(PendingPublications::new()))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::PendingPublications;
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test]
    async fn pending_marks_block_until_gc_gate_releases_and_clear_on_drop() {
        let registry = Arc::new(PendingPublications::new());
        let held = registry.exclusive().await;
        let mark_registry = registry.clone();
        let waiter = tokio::spawn(async move {
            let guard = mark_registry.mark("account", "aaaa").await;
            (mark_registry, guard)
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!waiter.is_finished(), "a mark must wait for the GC gate");
        assert!(!registry.is_pending("account", "aaaa"));
        drop(held);
        let (registry, guard) = tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("mark completes after the gate drops")
            .expect("mark task joins");
        assert!(registry.is_pending("account", "aaaa"));
        drop(guard);
        assert!(!registry.is_pending("account", "aaaa"));
    }

    #[tokio::test]
    async fn nested_marks_clear_only_after_the_last_guard_drops() {
        let registry = Arc::new(PendingPublications::new());
        let first = registry.mark("account", "bbbb").await;
        let second = registry.mark("account", "bbbb").await;
        assert!(registry.is_pending("account", "bbbb"));
        drop(first);
        assert!(
            registry.is_pending("account", "bbbb"),
            "one live publication must keep the object pending"
        );
        drop(second);
        assert!(!registry.is_pending("account", "bbbb"));
    }
}
