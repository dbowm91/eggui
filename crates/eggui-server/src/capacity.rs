//! Bounded, process-local content-node capacity.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use crate::{accounts::AccountRegistry, node_agent::CapacityReporter};

pub const DEFAULT_MAX_OPEN_ACCOUNTS: usize = 32;
pub const MIN_MAX_OPEN_ACCOUNTS: usize = 1;
pub const MAX_MAX_OPEN_ACCOUNTS: usize = 256;
pub const DEFAULT_NODE_MAX_STREAMS: usize = 256;
pub const MIN_NODE_MAX_STREAMS: usize = 1;
pub const MAX_NODE_MAX_STREAMS: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeCapacityConfig {
    pub max_open_accounts: usize,
    pub node_max_streams: usize,
}

impl Default for NodeCapacityConfig {
    fn default() -> Self {
        Self {
            max_open_accounts: DEFAULT_MAX_OPEN_ACCOUNTS,
            node_max_streams: DEFAULT_NODE_MAX_STREAMS,
        }
    }
}

impl NodeCapacityConfig {
    pub fn from_env() -> Self {
        let max_open_accounts = std::env::var("EGGUI_MAX_OPEN_ACCOUNTS").ok();
        let node_max_streams = std::env::var("EGGUI_NODE_MAX_STREAMS").ok();
        Self::from_values(max_open_accounts.as_deref(), node_max_streams.as_deref())
    }

    /// Parse explicit values so callers and tests need not mutate process env.
    pub fn from_values(max_open_accounts: Option<&str>, node_max_streams: Option<&str>) -> Self {
        Self {
            max_open_accounts: configured_limit(
                "EGGUI_MAX_OPEN_ACCOUNTS",
                max_open_accounts,
                DEFAULT_MAX_OPEN_ACCOUNTS,
                MIN_MAX_OPEN_ACCOUNTS,
                MAX_MAX_OPEN_ACCOUNTS,
            ),
            node_max_streams: configured_limit(
                "EGGUI_NODE_MAX_STREAMS",
                node_max_streams,
                DEFAULT_NODE_MAX_STREAMS,
                MIN_NODE_MAX_STREAMS,
                MAX_NODE_MAX_STREAMS,
            ),
        }
    }
}

fn configured_limit(
    variable: &'static str,
    value: Option<&str>,
    default: usize,
    min: usize,
    max: usize,
) -> usize {
    match value {
        None => default,
        Some(value) => match value.trim().parse::<usize>() {
            Ok(value) if (min..=max).contains(&value) => value,
            _ => {
                tracing::warn!(
                    variable,
                    fallback = default,
                    "invalid node capacity setting; using default"
                );
                default
            }
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamCapacityReached;

#[derive(Debug)]
struct NodeStreamState {
    limit: usize,
    active: AtomicUsize,
}

/// A node-local concurrent stream bound shared by every account state.
#[derive(Debug, Clone)]
pub struct NodeStreamLimiter {
    state: Arc<NodeStreamState>,
}

impl NodeStreamLimiter {
    pub fn new(limit: usize) -> Self {
        assert!((MIN_NODE_MAX_STREAMS..=MAX_NODE_MAX_STREAMS).contains(&limit));
        Self {
            state: Arc::new(NodeStreamState {
                limit,
                active: AtomicUsize::new(0),
            }),
        }
    }

    pub fn active_count(&self) -> usize {
        self.state.active.load(Ordering::Acquire)
    }

    pub fn try_acquire(&self) -> Result<NodeStreamPermit, StreamCapacityReached> {
        let mut active = self.state.active.load(Ordering::Acquire);
        loop {
            if active >= self.state.limit {
                return Err(StreamCapacityReached);
            }
            match self.state.active.compare_exchange_weak(
                active,
                active + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Ok(NodeStreamPermit {
                        state: self.state.clone(),
                    });
                }
                Err(observed) => active = observed,
            }
        }
    }
}

/// One live node-wide SSE slot.
pub struct NodeStreamPermit {
    state: Arc<NodeStreamState>,
}

impl Drop for NodeStreamPermit {
    fn drop(&mut self) {
        self.state.active.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Reports the registry and node-wide stream count to heartbeats.
pub struct NodeCapacityReporter {
    accounts: Arc<AccountRegistry>,
    streams: NodeStreamLimiter,
}

impl NodeCapacityReporter {
    pub fn new(accounts: Arc<AccountRegistry>, streams: NodeStreamLimiter) -> Self {
        Self { accounts, streams }
    }
}

impl CapacityReporter for NodeCapacityReporter {
    fn open_runtimes(&self) -> i64 {
        i64::try_from(self.accounts.open_count()).unwrap_or(i64::MAX)
    }

    fn active_streams(&self) -> i64 {
        i64::try_from(self.streams.active_count()).unwrap_or(i64::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_settings_default_validate_and_fall_back() {
        assert_eq!(
            NodeCapacityConfig::from_values(None, None),
            NodeCapacityConfig::default()
        );
        assert_eq!(
            NodeCapacityConfig::from_values(Some("1"), Some("1")),
            NodeCapacityConfig {
                max_open_accounts: 1,
                node_max_streams: 1
            }
        );
        assert_eq!(
            NodeCapacityConfig::from_values(Some("256"), Some("4096")),
            NodeCapacityConfig {
                max_open_accounts: 256,
                node_max_streams: 4096
            }
        );
        assert_eq!(
            NodeCapacityConfig::from_values(Some("0"), Some("4097")),
            NodeCapacityConfig::default()
        );
        assert_eq!(
            NodeCapacityConfig::from_values(Some("not-a-number"), Some("")),
            NodeCapacityConfig::default()
        );
    }

    #[tokio::test]
    async fn capacity_reporter_reads_open_runtimes_and_live_node_streams() {
        let directory = tempfile::tempdir().unwrap();
        let control = Arc::new(
            eggui_control::ControlStore::open_sync(directory.path().join("control.sqlite3"))
                .unwrap(),
        );
        let accounts = Arc::new(AccountRegistry::new_with_limit(
            control,
            directory.path().join("data"),
            2,
        ));
        accounts.runtime("tenant-a").await.unwrap();
        let streams = NodeStreamLimiter::new(2);
        let reporter = NodeCapacityReporter::new(accounts, streams.clone());
        assert_eq!(reporter.open_runtimes(), 1);
        assert_eq!(reporter.active_streams(), 0);
        let permit = streams.try_acquire().unwrap();
        assert_eq!(reporter.active_streams(), 1);
        drop(permit);
        assert_eq!(reporter.active_streams(), 0);
    }

    #[test]
    fn stream_limit_is_atomic_and_permits_release_on_drop() {
        let limiter = NodeStreamLimiter::new(1);
        let permit = limiter.try_acquire().unwrap();
        assert_eq!(limiter.active_count(), 1);
        assert!(limiter.try_acquire().is_err());
        drop(permit);
        assert_eq!(limiter.active_count(), 0);
        assert!(limiter.try_acquire().is_ok());
    }
}
