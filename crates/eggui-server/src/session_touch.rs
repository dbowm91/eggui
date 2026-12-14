//! Bounded asynchronous write-behind for last-seen session timestamps.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use eggui_control::{ControlStore, DEFAULT_SESSION_TTL_MS, Session};
use tokio::sync::mpsc;

/// Maximum queued session touch writes per process.
pub const SESSION_TOUCH_QUEUE_CAPACITY: usize = 256;
/// Maximum coalescing timestamps retained per process.
pub const SESSION_TOUCH_MAP_CAPACITY: usize = 4_096;
/// Minimum interval between enqueued touches for one session.
pub const SESSION_TOUCH_INTERVAL_MS: i64 = 60_000;

#[derive(Debug, Clone)]
struct Touch {
    session_id: String,
    last_seen_at_ms: i64,
    expires_at_ms: i64,
}

#[derive(Clone)]
pub struct SessionTouchQueue {
    sender: mpsc::Sender<Touch>,
    last_enqueued: Arc<Mutex<HashMap<String, i64>>>,
    map_capacity: usize,
}

impl SessionTouchQueue {
    pub fn new(control: Arc<ControlStore>) -> Self {
        Self::with_worker(
            control,
            SESSION_TOUCH_QUEUE_CAPACITY,
            SESSION_TOUCH_MAP_CAPACITY,
        )
    }

    fn with_worker(control: Arc<ControlStore>, queue_capacity: usize, map_capacity: usize) -> Self {
        let (sender, mut receiver) = mpsc::channel::<Touch>(queue_capacity.max(1));
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                while let Some(touch) = receiver.recv().await {
                    if let Err(error) = control
                        .touch_session(
                            &touch.session_id,
                            touch.last_seen_at_ms,
                            touch.expires_at_ms,
                        )
                        .await
                    {
                        tracing::warn!(error = %error, "session touch write-behind failed");
                    }
                }
            });
        }
        Self {
            sender,
            last_enqueued: Arc::new(Mutex::new(HashMap::new())),
            map_capacity: map_capacity.max(1),
        }
    }

    /// Queue a touch without waiting; false means it was coalesced or dropped.
    pub fn enqueue(&self, session: &Session, now_ms: i64) -> bool {
        if now_ms.saturating_sub(session.last_seen_at_ms) < SESSION_TOUCH_INTERVAL_MS {
            return false;
        }
        let mut timestamps = self.lock_timestamps();
        timestamps.retain(|_, last| now_ms.saturating_sub(*last) < SESSION_TOUCH_INTERVAL_MS);
        if timestamps
            .get(&session.id)
            .is_some_and(|last| now_ms.saturating_sub(*last) < SESSION_TOUCH_INTERVAL_MS)
            || (!timestamps.contains_key(&session.id) && timestamps.len() >= self.map_capacity)
        {
            return false;
        }
        let touch = Touch {
            session_id: session.id.clone(),
            last_seen_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(DEFAULT_SESSION_TTL_MS),
        };
        match self.sender.try_send(touch) {
            Ok(()) => {
                timestamps.insert(session.id.clone(), now_ms);
                true
            }
            Err(mpsc::error::TrySendError::Full(_)) | Err(mpsc::error::TrySendError::Closed(_)) => {
                false
            }
        }
    }

    fn lock_timestamps(&self) -> MutexGuard<'_, HashMap<String, i64>> {
        self.last_enqueued
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[cfg(test)]
    fn with_capacity(queue_capacity: usize, map_capacity: usize) -> (Self, mpsc::Receiver<Touch>) {
        let (sender, receiver) = mpsc::channel(queue_capacity.max(1));
        (
            Self {
                sender,
                last_enqueued: Arc::new(Mutex::new(HashMap::new())),
                map_capacity: map_capacity.max(1),
            },
            receiver,
        )
    }

    #[cfg(test)]
    fn pending_count(&self) -> usize {
        self.lock_timestamps().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str) -> Session {
        Session {
            id: id.into(),
            account_id: "account".into(),
            token_hash: "hash".into(),
            created_at_ms: 1,
            last_seen_at_ms: 1,
            expires_at_ms: 999_999,
            revoked_at_ms: None,
            user_agent: None,
            source_addr: None,
        }
    }

    #[tokio::test]
    async fn blocked_writer_does_not_block_requests_and_queue_and_coalescing_map_are_bounded() {
        let (queue, mut receiver) = SessionTouchQueue::with_capacity(2, 2);
        assert!(queue.enqueue(&session("one"), SESSION_TOUCH_INTERVAL_MS + 1));
        assert!(queue.enqueue(&session("two"), SESSION_TOUCH_INTERVAL_MS + 1));
        let started = std::time::Instant::now();
        assert!(!queue.enqueue(&session("three"), SESSION_TOUCH_INTERVAL_MS + 1));
        assert!(started.elapsed() < std::time::Duration::from_millis(50));
        assert_eq!(queue.pending_count(), 2);
        assert!(
            !queue.enqueue(&session("one"), SESSION_TOUCH_INTERVAL_MS + 2),
            "queued sessions coalesce"
        );
        let first = receiver.recv().await.unwrap();
        assert_eq!(first.session_id, "one");
    }
}
