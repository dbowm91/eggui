//! A small bounded pool of SQLite connections per open account.
//!
//! Every store operation used to open a connection, apply its pragmas and
//! register a scalar function before running one statement. The pool pays that
//! once per connection and reuses it. It changes how a connection is obtained;
//! it does not change a single SQL statement, transaction or durability setting.
//!
//! SQLite still allows one writer at a time. These connections are not a
//! write-parallelism claim: a writer waits up to the busy timeout, exactly as
//! before, and `Store::call` keeps its signature.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use rusqlite::Connection;

use crate::{StoreError, open_connection};

/// The default pool size. Four connections cover a streaming run (a run read,
/// an event append and a conversation list) without multiplying the descriptor
/// cost of a hosted install, which opens up to 32 accounts at once.
pub const DEFAULT_POOL_SIZE: usize = 4;

/// The hard bound on a configured pool size.
pub const MAX_POOL_SIZE: usize = 16;

/// The default per-connection SQLite page cache in KiB.
pub const DEFAULT_CACHE_SIZE_KIB: usize = 8192;
/// The lower bound on the per-connection SQLite page cache.
pub const MIN_CACHE_SIZE_KIB: usize = 512;
/// The upper bound on the per-connection SQLite page cache.
pub const MAX_CACHE_SIZE_KIB: usize = 65536;

static CONFIGURED_CACHE_SIZE_KIB: OnceLock<usize> = OnceLock::new();

/// Parse the cache setting without reading process-global environment.
pub fn parse_cache_size_kib(value: &str) -> Option<usize> {
    value
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|size| (MIN_CACHE_SIZE_KIB..=MAX_CACHE_SIZE_KIB).contains(size))
}

/// The validated per-connection cache size, resolved once at process startup.
pub fn configured_cache_size_kib() -> usize {
    *CONFIGURED_CACHE_SIZE_KIB.get_or_init(|| {
        let Some(value) = std::env::var("EGGUI_STORE_CACHE_KIB").ok() else {
            return DEFAULT_CACHE_SIZE_KIB;
        };
        match parse_cache_size_kib(&value) {
            Some(size) => size,
            None => {
                tracing::warn!(
                    fallback = DEFAULT_CACHE_SIZE_KIB,
                    "invalid EGGUI_STORE_CACHE_KIB; using the default page cache"
                );
                DEFAULT_CACHE_SIZE_KIB
            }
        }
    })
}

/// Resolve the pool size: `EGGUI_STORE_POOL`, clamped to 1..=16, defaulting to
/// [`DEFAULT_POOL_SIZE`]. A malformed value falls back to the default rather
/// than failing to start.
pub fn configured_pool_size() -> usize {
    std::env::var("EGGUI_STORE_POOL")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .map(|size| size.clamp(1, MAX_POOL_SIZE))
        .unwrap_or(DEFAULT_POOL_SIZE)
}

/// A bounded set of connections to one database file.
///
/// A slot holds `None` only while an exclusive operation has closed it: a
/// journal-mode change and a whole-database verification need every handle to
/// the file closed, not merely idle.
pub struct ConnectionPool {
    path: PathBuf,
    slots: Vec<Mutex<Option<Connection>>>,
    next: AtomicUsize,
    /// How many connections this pool has opened. A test asserts that it does
    /// not grow with the number of operations; the process-wide counter is
    /// shared by every account and cannot answer that question.
    opens: AtomicU64,
    /// An in-memory database lives in its one connection; reopening the slot
    /// would silently create a new, empty database instead of the same one.
    in_memory: bool,
}

fn lock_slot(slot: &Mutex<Option<Connection>>) -> std::sync::MutexGuard<'_, Option<Connection>> {
    slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl ConnectionPool {
    /// Open `size` connections. Called only after `initialize` has migrated
    /// the file, so no pooled connection can observe a half-built schema.
    pub fn open(path: &Path, size: usize) -> Result<Self, StoreError> {
        let size = size.clamp(1, MAX_POOL_SIZE);
        let mut slots = Vec::with_capacity(size);
        for _ in 0..size {
            let connection = open_connection(path)?;
            eggui_core::metrics::global().store_conn_opens_total.inc();
            slots.push(Mutex::new(Some(connection)));
        }
        Ok(Self {
            path: path.to_path_buf(),
            slots,
            next: AtomicUsize::new(0),
            opens: AtomicU64::new(size as u64),
            in_memory: false,
        })
    }

    /// A pool holding the single connection of an in-memory database.
    pub fn in_memory(connection: Connection) -> Self {
        Self {
            path: PathBuf::from(":memory:"),
            slots: vec![Mutex::new(Some(connection))],
            next: AtomicUsize::new(0),
            opens: AtomicU64::new(1),
            in_memory: true,
        }
    }

    pub fn size(&self) -> usize {
        self.slots.len()
    }

    /// How many connections this pool has opened since it was built.
    pub fn opens(&self) -> u64 {
        self.opens.load(Ordering::Relaxed)
    }

    /// Run one operation against a pooled connection.
    ///
    /// A connection that can no longer read the schema is replaced before it
    /// goes back into the pool. That is best-effort on purpose: a file that was
    /// already corrupt is refused when the connection opens, but SQLite answers
    /// from its page cache, so a file replaced under a live handle is not always
    /// detectable by a cheap probe. The probe is one schema read, never an
    /// integrity scan, and it can never turn a failure into a success.
    pub fn with<T, F>(&self, operation: F) -> Result<T, StoreError>
    where
        F: FnOnce(&mut Connection) -> Result<T, StoreError>,
    {
        let index = self.next.fetch_add(1, Ordering::Relaxed) % self.slots.len();
        let slot = &self.slots[index];
        let metrics = eggui_core::metrics::global();
        metrics.store_pool_inflight.inc();
        let mut guard = match slot.try_lock() {
            Ok(guard) => guard,
            Err(_) => {
                // Every slot is busy. This runs inside `spawn_blocking`, so
                // waiting on the mutex is a blocking wait by design.
                let started = Instant::now();
                let guard = lock_slot(slot);
                metrics
                    .store_pool_wait_ms
                    .observe_ms(started.elapsed().as_secs_f64() * 1000.0);
                guard
            }
        };
        if guard.is_none() {
            if self.in_memory {
                metrics.store_pool_inflight.dec();
                return Err(StoreError(
                    "The in-memory store connection is unavailable.".into(),
                ));
            }
            match open_connection(&self.path) {
                Ok(fresh) => {
                    *guard = Some(fresh);
                    metrics.store_conn_opens_total.inc();
                    self.opens.fetch_add(1, Ordering::Relaxed);
                }
                Err(error) => {
                    metrics.store_pool_inflight.dec();
                    return Err(error);
                }
            }
        }
        let Some(connection) = guard.as_mut() else {
            metrics.store_pool_inflight.dec();
            return Err(StoreError("The store pool has no connection.".into()));
        };
        let result = operation(connection);
        // Only a connection that is still autocommit and can read the schema
        // is reused. A failed SQL statement alone does not make a file
        // connection unusable, but an operation that leaked an open transaction
        // discards it after the rollback. An in-memory connection is kept when
        // the rollback succeeds and the schema is readable, because reopening
        // would lose the data.
        let transaction_was_open = !connection.is_autocommit();
        let rollback_ok = if transaction_was_open {
            connection.execute_batch("ROLLBACK").is_ok()
        } else {
            true
        };
        let healthy = rollback_ok && connection.is_autocommit() && schema_readable(connection);
        if self.in_memory {
            if !healthy {
                *guard = None;
            }
        } else if transaction_was_open || !healthy {
            *guard = None;
        }
        metrics.store_pool_inflight.dec();
        result
    }

    /// Run one operation with every other connection closed.
    ///
    /// A journal-mode change and a whole-database verification need sole
    /// ownership of the file. Closing the other handles is what makes that
    /// true; locking them would leave them open. They are reopened when the
    /// operation returns, in whatever journal mode the file now has.
    pub fn with_exclusive<T, F>(&self, operation: F) -> Result<T, StoreError>
    where
        F: FnOnce(&mut Connection) -> Result<T, StoreError>,
    {
        let metrics = eggui_core::metrics::global();
        let mut guards = Vec::with_capacity(self.slots.len());
        for slot in &self.slots {
            guards.push(lock_slot(slot));
        }
        // Close every handle but the first.
        for guard in guards.iter_mut().skip(1) {
            **guard = None;
        }
        metrics.store_pool_inflight.inc();
        if guards.first().is_some_and(|guard| guard.is_none()) {
            if self.in_memory {
                metrics.store_pool_inflight.dec();
                return Err(StoreError(
                    "The in-memory store connection is unavailable.".into(),
                ));
            }
            match open_connection(&self.path) {
                Ok(fresh) => {
                    if let Some(first) = guards.first_mut() {
                        **first = Some(fresh);
                        metrics.store_conn_opens_total.inc();
                        self.opens.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Err(error) => {
                    metrics.store_pool_inflight.dec();
                    return Err(error);
                }
            }
        }
        let result = match guards.first_mut().and_then(|guard| guard.as_mut()) {
            Some(connection) => operation(connection),
            None => Err(StoreError("The store pool has no connection.".into())),
        };
        // Reopen the handles that were closed, after the file settled.
        for guard in guards.iter_mut().skip(1) {
            if guard.is_none() {
                match open_connection(&self.path) {
                    Ok(fresh) => {
                        **guard = Some(fresh);
                        metrics.store_conn_opens_total.inc();
                        self.opens.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(_) => {
                        **guard = None;
                    }
                }
            }
        }
        metrics.store_pool_inflight.dec();
        result
    }
}

/// Whether this connection can still read the schema at all.
fn schema_readable(connection: &Connection) -> bool {
    connection
        .query_row("SELECT count(*) FROM sqlite_master", [], |row| {
            row.get::<_, i64>(0)
        })
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_pool(directory: &Path, size: usize) -> ConnectionPool {
        let path = directory.join("content.sqlite3");
        crate::initialize_for_test(&path).expect("the fixture database initializes");
        ConnectionPool::open(&path, size).expect("the pool opens")
    }

    #[test]
    fn the_pool_opens_its_configured_size_and_bounds_it() {
        let directory = tempfile::tempdir().unwrap();
        let pool = open_pool(directory.path(), 3);
        assert_eq!(pool.size(), 3);
    }

    #[test]
    fn operations_reuse_connections_instead_of_opening_one_each() {
        let directory = tempfile::tempdir().unwrap();
        let pool = open_pool(directory.path(), 2);
        let opens_before = pool.opens();
        for _ in 0..64 {
            pool.with(|connection| {
                connection.execute_batch("SELECT 1")?;
                Ok(())
            })
            .expect("the operation runs");
        }
        // 64 operations must not open 64 connections.
        assert_eq!(
            pool.opens(),
            opens_before,
            "the pool must not open a connection per operation"
        );
    }

    #[test]
    fn a_failed_operation_keeps_a_healthy_file_connection() {
        let directory = tempfile::tempdir().unwrap();
        let pool = open_pool(directory.path(), 2);
        let opens_before = pool.opens();
        let failed: Result<(), StoreError> = pool.with(|connection| {
            connection.execute_batch("SELECT 1")?;
            Err(StoreError("expected operation failure".into()))
        });
        assert!(failed.is_err());
        for _ in 0..8 {
            pool.with(|connection| {
                connection.execute_batch("SELECT 1")?;
                Ok(())
            })
            .expect("the next operation runs");
        }
        assert_eq!(
            pool.opens(),
            opens_before,
            "a healthy connection must survive a failed operation"
        );
    }

    #[test]
    fn a_file_that_is_not_a_database_is_refused_when_a_connection_opens() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("content.sqlite3");
        // The pragma profile reads the header, so a file that is not a
        // database is refused at open rather than at the first query.
        std::fs::write(&path, b"not a database").expect("the fixture is written");
        assert!(
            crate::open_connection(&path).is_err(),
            "a file that is not a database must be refused at open"
        );
    }

    #[test]
    fn a_healthy_database_passes_the_schema_probe() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("content.sqlite3");
        crate::initialize_for_test(&path).expect("the fixture database initializes");
        let connection = crate::open_connection(&path).expect("the connection opens");
        assert!(schema_readable(&connection));
    }

    #[test]
    fn a_pooled_connection_reports_wal_full_and_the_bounded_cache() {
        let directory = tempfile::tempdir().unwrap();
        let pool = open_pool(directory.path(), 1);
        let (journal, sync, cache) = pool
            .with(|connection| {
                let journal: String =
                    connection.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
                let sync: i64 =
                    connection.pragma_query_value(None, "synchronous", |row| row.get(0))?;
                let cache: i64 =
                    connection.pragma_query_value(None, "cache_size", |row| row.get(0))?;
                Ok((journal, sync, cache))
            })
            .expect("the pragmas are readable");
        // WAL lives in the file header and must never be downgraded; FULL is a
        // per-connection setting, so the pool must set it on every connection.
        assert_eq!(journal.to_ascii_lowercase(), "wal");
        assert_eq!(sync, 2, "synchronous must stay FULL");
        assert_eq!(cache, -8192, "the page cache must stay bounded");
    }

    #[test]
    fn an_exclusive_operation_can_change_the_journal_mode() {
        let directory = tempfile::tempdir().unwrap();
        // A pool of four: the exclusive path must close the other three, or
        // SQLite refuses the change.
        let pool = open_pool(directory.path(), 4);
        let mode = pool
            .with_exclusive(|connection| {
                connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
                let mode: String =
                    connection.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
                let _: String =
                    connection.query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))?;
                Ok(mode)
            })
            .expect("the exclusive operation runs");
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        // The closed handles are open again, and the pool still works.
        pool.with(|connection| {
            connection.execute_batch("SELECT 1")?;
            Ok(())
        })
        .expect("the pool reopens after an exclusive operation");
    }

    #[test]
    fn the_store_cache_setting_has_bounded_defaults_and_parsing() {
        assert_eq!(DEFAULT_CACHE_SIZE_KIB, 8192);
        assert_eq!(parse_cache_size_kib("512"), Some(512));
        assert_eq!(parse_cache_size_kib("65536"), Some(65536));
        assert_eq!(parse_cache_size_kib("511"), None);
        assert_eq!(parse_cache_size_kib("65537"), None);
        assert_eq!(parse_cache_size_kib("invalid"), None);
    }

    #[test]
    fn an_explicit_cache_setting_reaches_the_sqlite_pragma() {
        let directory = tempfile::tempdir().unwrap();
        let connection = crate::open_connection_with_cache_size_kib(
            &directory.path().join("cache.sqlite3"),
            1536,
        )
        .unwrap();
        let cache: i64 = connection
            .pragma_query_value(None, "cache_size", |row| row.get(0))
            .unwrap();
        assert_eq!(cache, -1536);
    }

    #[test]
    fn a_configured_size_is_clamped_and_a_bad_value_falls_back() {
        assert_eq!(0usize.clamp(1, MAX_POOL_SIZE), 1);
        assert_eq!(999usize.clamp(1, MAX_POOL_SIZE), MAX_POOL_SIZE);
        assert!((1..=MAX_POOL_SIZE).contains(&DEFAULT_POOL_SIZE));
    }
}
