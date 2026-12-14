//! Bounded off-runtime execution for password hashing and verification.

use std::sync::{Arc, OnceLock};

use eggui_control::{ControlError, password};
use tokio::sync::Semaphore;

const PASSWORD_HASH_CONCURRENCY: usize = 4;
static PASSWORD_HASH_SEMAPHORE: OnceLock<Arc<Semaphore>> = OnceLock::new();

fn process_semaphore() -> Arc<Semaphore> {
    PASSWORD_HASH_SEMAPHORE
        .get_or_init(|| Arc::new(Semaphore::new(PASSWORD_HASH_CONCURRENCY)))
        .clone()
}

async fn run_with<T, F>(semaphore: Arc<Semaphore>, operation: F) -> Result<T, ControlError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let permit = semaphore
        .acquire_owned()
        .await
        .map_err(|_| ControlError("Password hashing is unavailable.".to_owned()))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        operation()
    })
    .await
    .map_err(|error| {
        tracing::error!(error = %error, "Password hashing task failed.");
        ControlError("Password hashing is unavailable.".to_owned())
    })
}

/// Hash a new password off the async runtime under the process-wide gate.
pub(crate) async fn hash_password(password: &str) -> Result<String, ControlError> {
    let password = password.to_owned();
    run_with(process_semaphore(), move || {
        password::hash_password(&password)
    })
    .await?
}

/// Verify a stored password hash off the async runtime under the shared gate.
pub(crate) async fn verify_password(
    encoded_hash: &str,
    candidate: &str,
) -> Result<bool, ControlError> {
    let encoded_hash = encoded_hash.to_owned();
    let candidate = candidate.to_owned();
    run_with(process_semaphore(), move || {
        password::verify_password(&encoded_hash, &candidate)
    })
    .await
}

/// Perform the same gated verification work for an unknown username.
pub(crate) async fn verify_dummy_password(candidate: &str) -> Result<(), ControlError> {
    let candidate = candidate.to_owned();
    run_with(process_semaphore(), move || {
        password::verify_password(password::dummy_hash(), &candidate);
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
        time::Duration,
    };

    use tokio::sync::Semaphore;

    use super::run_with;

    #[tokio::test(flavor = "current_thread")]
    async fn blocking_work_does_not_stall_a_current_thread_runtime() {
        let semaphore = Arc::new(Semaphore::new(4));
        let work = tokio::spawn(run_with(semaphore, || {
            thread::sleep(Duration::from_millis(60));
        }));
        tokio::time::timeout(Duration::from_millis(20), tokio::task::yield_now())
            .await
            .expect("runtime task yielded while blocking work was running");
        work.await
            .expect("blocking task joined")
            .expect("work succeeded");
    }

    #[tokio::test]
    async fn blocking_work_never_exceeds_four_permits_and_releases_them() {
        let semaphore = Arc::new(Semaphore::new(4));
        let active = Arc::new(AtomicUsize::new(0));
        let maximum = Arc::new(AtomicUsize::new(0));
        let mut work = Vec::new();
        for _ in 0..8 {
            let active = active.clone();
            let maximum = maximum.clone();
            let semaphore = semaphore.clone();
            work.push(tokio::spawn(async move {
                run_with(semaphore, move || {
                    let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                    maximum.fetch_max(current, Ordering::SeqCst);
                    thread::sleep(Duration::from_millis(25));
                    active.fetch_sub(1, Ordering::SeqCst);
                })
                .await
            }));
        }
        for task in work {
            task.await.expect("worker joined").expect("work succeeded");
        }
        assert_eq!(maximum.load(Ordering::SeqCst), 4);
        assert_eq!(semaphore.available_permits(), 4);

        let failed = run_with(semaphore.clone(), || -> () {
            panic!("injected worker panic")
        })
        .await;
        assert!(failed.is_err());
        assert_eq!(semaphore.available_permits(), 4);
    }
}
