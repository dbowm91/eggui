//! Poison-recovery helpers for shared in-process locks.
//!
//! A panic while a mutex or RwLock guard is held marks the lock poisoned.
//! Request handlers and worker loops must not turn that into a second panic.
//! Where the guarded value is still usable (cancellation senders, worker
//! registries, in-memory caches), production code recovers the guard and logs
//! only the lock identifier, never guarded content.

use std::sync::LockResult;

/// Recovers a poisoned lock after logging the lock identifier.
pub(crate) trait RecoverPoison<T> {
    fn recover(self, lock: &'static str) -> T;
}

impl<T> RecoverPoison<T> for LockResult<T> {
    fn recover(self, lock: &'static str) -> T {
        match self {
            Ok(guard) => guard,
            Err(poisoned) => {
                tracing::error!(
                    lock,
                    "Recovered a poisoned lock; the guarded value may be partially updated."
                );
                poisoned.into_inner()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, RwLock};

    use super::*;

    #[test]
    fn poisoned_mutex_guard_is_recovered_with_its_value() {
        let value = Arc::new(Mutex::new(7_u32));
        let poisoned = Arc::clone(&value);
        let _ = std::thread::spawn(move || {
            let mut guard = poisoned.lock().unwrap();
            *guard = 9;
            panic!("simulated panic while holding the lock");
        })
        .join();
        assert!(value.is_poisoned());
        let guard = value.lock().recover("test mutex");
        assert_eq!(*guard, 9);
    }

    #[test]
    fn poisoned_rwlock_guards_are_recovered() {
        let value = Arc::new(RwLock::new(String::from("before")));
        let poisoned = Arc::clone(&value);
        let _ = std::thread::spawn(move || {
            let mut guard = poisoned.write().unwrap();
            guard.push_str("-partial");
            panic!("simulated panic while holding the write lock");
        })
        .join();
        assert!(value.is_poisoned());
        let read = value.read().recover("test rwlock");
        assert_eq!(*read, "before-partial");
        drop(read);
        let mut write = value.write().recover("test rwlock");
        write.push_str("-recovered");
        assert_eq!(*write, "before-partial-recovered");
    }
}
