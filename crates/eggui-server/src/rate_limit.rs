//! Account, source-address, and SSE-stream budgets.
//!
//! The installation's budgets live in the control plane: a token bucket per
//! account and per source address, and one stream lease per account and node.
//! A node without a control plane (the unit-test build) keeps the process
//! limiter, which is also the fallback while the control plane is
//! unreachable, so an outage does not become an open door.

use std::{
    collections::HashMap,
    hash::Hash,
    net::IpAddr,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use eggui_control::{ControlError, ControlStore};

/// Sustained requests per minute for both API token buckets.
pub const REQUESTS_PER_MINUTE: u32 = 600;
/// Initial and maximum request burst for both API token buckets.
///
/// The burst allowance is one minute of budget, so a client may spend its
/// whole minute at once but not more than the sustained rate on average. A
/// smaller ceiling refused ordinary work: one page load issues its API
/// calls in parallel, and the agents, notifications and event surfaces poll
/// behind them, so a single screen could exceed a sixty-request burst and be
/// answered with `rate_limited` even though the client was well inside its
/// per-minute allowance.
pub const REQUEST_BURST: u32 = 600;
/// Maximum simultaneous server-sent-event streams per account.
pub const MAX_SSE_STREAMS_PER_ACCOUNT: usize = 8;
/// Maximum tracked account/address keys in each rate-limit table.
pub const MAX_TRACKED_KEYS: usize = 4096;

const IDLE_EVICTION_AFTER: Duration = Duration::from_secs(120);

/// Live API and SSE budgets, editable by an administrator in Server settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub account_requests_per_minute: u32,
    pub account_burst: u32,
    pub address_requests_per_minute: u32,
    pub address_burst: u32,
    pub max_sse_streams_per_account: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            account_requests_per_minute: REQUESTS_PER_MINUTE,
            account_burst: REQUEST_BURST,
            address_requests_per_minute: REQUESTS_PER_MINUTE,
            address_burst: REQUEST_BURST,
            max_sse_streams_per_account: MAX_SSE_STREAMS_PER_ACCOUNT,
        }
    }
}

/// Upper bounds keep editable budgets from disabling the limiter or allocating
/// unbounded per-account stream capacity.
pub const MAX_CONFIGURED_REQUESTS_PER_MINUTE: u32 = 60_000;
pub const MAX_CONFIGURED_BURST: u32 = 10_000;
pub const MAX_CONFIGURED_SSE_STREAMS_PER_ACCOUNT: usize = 128;

pub fn validate_limits(limits: Limits) -> Result<(), &'static str> {
    if !(1..=MAX_CONFIGURED_REQUESTS_PER_MINUTE).contains(&limits.account_requests_per_minute)
        || !(1..=MAX_CONFIGURED_BURST).contains(&limits.account_burst)
        || !(1..=MAX_CONFIGURED_REQUESTS_PER_MINUTE).contains(&limits.address_requests_per_minute)
        || !(1..=MAX_CONFIGURED_BURST).contains(&limits.address_burst)
        || !(1..=MAX_CONFIGURED_SSE_STREAMS_PER_ACCOUNT)
            .contains(&limits.max_sse_streams_per_account)
    {
        return Err("limits must be positive and within the supported maximums");
    }
    Ok(())
}

/// Restore administrator-edited budgets from the control database. Missing
/// rows retain the shipped defaults; malformed rows stop startup with a remedy.
pub async fn load_settings(control: &ControlStore) -> Result<Limits, ControlError> {
    let defaults = Limits::default();
    let limits = Limits {
        account_requests_per_minute: configured_u32(
            control,
            "account_requests_per_minute",
            defaults.account_requests_per_minute,
            MAX_CONFIGURED_REQUESTS_PER_MINUTE,
        )
        .await?,
        account_burst: configured_u32(
            control,
            "account_burst",
            defaults.account_burst,
            MAX_CONFIGURED_BURST,
        )
        .await?,
        address_requests_per_minute: configured_u32(
            control,
            "address_requests_per_minute",
            defaults.address_requests_per_minute,
            MAX_CONFIGURED_REQUESTS_PER_MINUTE,
        )
        .await?,
        address_burst: configured_u32(
            control,
            "address_burst",
            defaults.address_burst,
            MAX_CONFIGURED_BURST,
        )
        .await?,
        max_sse_streams_per_account: configured_usize(
            control,
            "max_sse_streams_per_account",
            defaults.max_sse_streams_per_account,
            MAX_CONFIGURED_SSE_STREAMS_PER_ACCOUNT,
        )
        .await?,
    };
    validate_limits(limits).map_err(|error| ControlError(error.into()))?;
    Ok(limits)
}

async fn configured_u32(
    control: &ControlStore,
    key: &str,
    default: u32,
    maximum: u32,
) -> Result<u32, ControlError> {
    let Some(raw) = control.server_setting(key).await? else {
        return Ok(default);
    };
    raw.parse::<u32>()
        .ok()
        .filter(|value| (1..=maximum).contains(value))
        .ok_or_else(|| {
            ControlError(format!(
                "invalid server setting {key}; remedy: set it to a whole number between 1 and {maximum} in the Server tab"
            ))
        })
}

async fn configured_usize(
    control: &ControlStore,
    key: &str,
    default: usize,
    maximum: usize,
) -> Result<usize, ControlError> {
    let Some(raw) = control.server_setting(key).await? else {
        return Ok(default);
    };
    raw.parse::<usize>()
        .ok()
        .filter(|value| (1..=maximum).contains(value))
        .ok_or_else(|| {
            ControlError(format!(
                "invalid server setting {key}; remedy: set it to a whole number between 1 and {maximum} in the Server tab"
            ))
        })
}

/// Injectable monotonic time source used by all limiter budgets.
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
}

/// Production clock backed by the standard monotonic clock.
#[derive(Debug, Default)]
pub struct MonotonicClock;

impl Clock for MonotonicClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Refusal value used by API and SSE callers to set Retry-After.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitRefusal {
    pub retry_after_seconds: u64,
}

impl RateLimitRefusal {
    /// Decimal seconds suitable for the HTTP Retry-After header.
    pub fn retry_after_header_value(self) -> String {
        self.retry_after_seconds.to_string()
    }
}

/// Round a retry duration up to whole seconds, never returning zero.
pub fn retry_after_seconds(wait: Duration) -> u64 {
    (wait.as_secs_f64().ceil() as u64).max(1)
}

#[derive(Debug)]
struct Bucket {
    tokens: f64,
    last_refill: Instant,
    last_used: Instant,
}

impl Bucket {
    fn full(now: Instant, burst: u32) -> Self {
        Self {
            tokens: f64::from(burst),
            last_refill: now,
            last_used: now,
        }
    }
}

#[derive(Debug)]
struct SseEntry {
    active: usize,
    last_used: Instant,
}

#[derive(Debug, Default)]
struct State {
    limits: Limits,
    account_requests: HashMap<Arc<str>, Bucket>,
    address_requests: HashMap<IpAddr, Bucket>,
    account_streams: HashMap<Arc<str>, SseEntry>,
}

struct Inner {
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
}

/// Thread-safe process-wide limiter. Clones share the same budgets.
#[derive(Clone)]
pub struct RateLimiter {
    inner: Arc<Inner>,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl RateLimiter {
    /// Create a limiter using the system monotonic clock.
    pub fn new() -> Self {
        Self::with_clock(Arc::new(MonotonicClock))
    }

    /// Create a limiter with an injectable clock for deterministic tests.
    pub fn with_clock(clock: Arc<dyn Clock>) -> Self {
        Self {
            inner: Arc::new(Inner {
                clock,
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// Charge one API request to an account's configured token bucket.
    pub fn check_account_request(&self, account_id: &str) -> Result<(), RateLimitRefusal> {
        let now = self.inner.clock.now();
        let mut state = lock(&self.inner.state);
        let limits = state.limits;
        if let Some(bucket) = state.account_requests.get_mut(account_id) {
            return consume(
                bucket,
                now,
                limits.account_requests_per_minute,
                limits.account_burst,
            );
        }
        if !make_bucket_room(&mut state.account_requests, now) {
            return Err(bucket_table_refusal(&state.account_requests, now));
        }
        let mut bucket = Bucket::full(now, limits.account_burst);
        let result = consume(
            &mut bucket,
            now,
            limits.account_requests_per_minute,
            limits.account_burst,
        );
        state.account_requests.insert(Arc::from(account_id), bucket);
        result
    }

    /// Charge one request to the configured source-address bucket shared by all accounts.
    pub fn check_address_request(&self, address: IpAddr) -> Result<(), RateLimitRefusal> {
        let now = self.inner.clock.now();
        let mut state = lock(&self.inner.state);
        let limits = state.limits;
        if let Some(bucket) = state.address_requests.get_mut(&address) {
            return consume(
                bucket,
                now,
                limits.address_requests_per_minute,
                limits.address_burst,
            );
        }
        if !make_bucket_room(&mut state.address_requests, now) {
            return Err(bucket_table_refusal(&state.address_requests, now));
        }
        let mut bucket = Bucket::full(now, limits.address_burst);
        let result = consume(
            &mut bucket,
            now,
            limits.address_requests_per_minute,
            limits.address_burst,
        );
        state.address_requests.insert(address, bucket);
        result
    }

    /// Acquire one live SSE stream. Drop the returned permit when the response
    /// stream closes to release its account slot.
    pub fn acquire_sse_stream(
        &self,
        account_id: &str,
    ) -> Result<SseStreamPermit, RateLimitRefusal> {
        let now = self.inner.clock.now();
        let mut state = lock(&self.inner.state);
        let max_streams = state.limits.max_sse_streams_per_account;
        if let Some(key) = state
            .account_streams
            .get_key_value(account_id)
            .map(|(key, _)| Arc::clone(key))
        {
            let entry = state
                .account_streams
                .get_mut(account_id)
                .expect("key was just found");
            if entry.active >= max_streams {
                return Err(RateLimitRefusal {
                    retry_after_seconds: 1,
                });
            }
            entry.active += 1;
            entry.last_used = now;
            return Ok(SseStreamPermit {
                inner: Arc::clone(&self.inner),
                account_id: key,
            });
        }

        make_stream_room(&mut state.account_streams, now);
        if state.account_streams.len() >= MAX_TRACKED_KEYS {
            return Err(stream_table_refusal(&state.account_streams, now));
        }
        let key: Arc<str> = Arc::from(account_id);
        state.account_streams.insert(
            Arc::clone(&key),
            SseEntry {
                active: 1,
                last_used: now,
            },
        );
        Ok(SseStreamPermit {
            inner: Arc::clone(&self.inner),
            account_id: key,
        })
    }

    /// Return the current budgets.
    pub fn limits(&self) -> Limits {
        lock(&self.inner.state).limits
    }

    /// Replace budgets atomically and clamp tokens already held by buckets.
    pub fn set_limits(&self, limits: Limits) {
        assert!(limits.account_requests_per_minute > 0 && limits.account_burst > 0);
        assert!(limits.address_requests_per_minute > 0 && limits.address_burst > 0);
        assert!(limits.max_sse_streams_per_account > 0);
        let mut state = lock(&self.inner.state);
        state.limits = limits;
        for bucket in state.account_requests.values_mut() {
            bucket.tokens = bucket.tokens.min(f64::from(limits.account_burst));
        }
        for bucket in state.address_requests.values_mut() {
            bucket.tokens = bucket.tokens.min(f64::from(limits.address_burst));
        }
    }
}

/// The lifetime of one SSE lease, and the interval at which a node renews
/// every lease it holds.
///
/// A node that is killed cannot release its slots, so the lease expires
/// instead: the cap is wrong for at most this long, and three beats fit
/// inside it so two lost heartbeats still do not drop a live stream.
pub const SSE_LEASE_MS: i64 = 30_000;
pub const SSE_HEARTBEAT_SECONDS: u64 = 15;

/// The process's node identity, which keys the SSE leases it holds.
///
/// It is generated once per process: a restart is a different holder of the
/// same account's streams, and its predecessor's leases expire rather than
/// being released by a process that no longer exists.
pub fn process_node_id() -> &'static str {
    static NODE_ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NODE_ID
        .get_or_init(|| uuid::Uuid::new_v4().to_string())
        .as_str()
}

/// The time one token takes to accumulate at a configured refill rate.
fn retry_after_for_rate(requests_per_minute: u32) -> u64 {
    let refill_ms = 60_000 / u64::from(requests_per_minute.max(1));
    retry_after_seconds(Duration::from_millis(refill_ms))
}

/// The installation's budgets, with the process limiter as the fallback.
///
/// Both paths are deliberate: a request charges the shared bucket when the
/// control plane answers, and the process bucket when it does not, so a
/// control-plane outage does not lift the account's budget. The shared
/// bucket is the authority under normal operation, and the fallback is
/// per-node protection during an outage, which is weaker across nodes but
/// never absent.
#[derive(Clone)]
pub struct SharedLimits {
    inner: Arc<SharedInner>,
}

struct SharedInner {
    control: ControlStore,
    node_id: String,
    fallback: RateLimiter,
}

impl SharedLimits {
    /// Build the shared limiter over one control plane and one node.
    pub fn new(control: ControlStore, node_id: impl Into<String>, fallback: RateLimiter) -> Self {
        Self {
            inner: Arc::new(SharedInner {
                control,
                node_id: node_id.into(),
                fallback,
            }),
        }
    }

    /// Charge one API request to the installation's account bucket.
    pub async fn check_account_request(&self, account_id: &str) -> Result<(), RateLimitRefusal> {
        let limits = self.inner.fallback.limits();
        let key = format!("account:{account_id}");
        match self
            .inner
            .control
            .charge_rate_bucket(
                &key,
                limits.account_requests_per_minute,
                limits.account_burst,
                eggui_control::now_ms(),
            )
            .await
        {
            Ok(Some(_remaining)) => Ok(()),
            Ok(None) => Err(RateLimitRefusal {
                retry_after_seconds: retry_after_for_rate(limits.account_requests_per_minute),
            }),
            Err(_) => self.inner.fallback.check_account_request(account_id),
        }
    }

    /// Charge one API request to the installation's source-address bucket.
    pub async fn check_address_request(&self, address: IpAddr) -> Result<(), RateLimitRefusal> {
        let limits = self.inner.fallback.limits();
        let key = format!("address:{address}");
        match self
            .inner
            .control
            .charge_rate_bucket(
                &key,
                limits.address_requests_per_minute,
                limits.address_burst,
                eggui_control::now_ms(),
            )
            .await
        {
            Ok(Some(_remaining)) => Ok(()),
            Ok(None) => Err(RateLimitRefusal {
                retry_after_seconds: retry_after_for_rate(limits.address_requests_per_minute),
            }),
            Err(_) => self.inner.fallback.check_address_request(address),
        }
    }

    /// Take one SSE stream slot from the installation's account cap.
    ///
    /// A lease is held for thirty seconds and renewed by the node's
    /// heartbeat. A node that cannot reach the control plane falls back to
    /// the process cap, so a stream still opens while the installation
    /// cannot be read; the next heartbeat makes the lease real again.
    pub async fn acquire_sse_stream(
        &self,
        account_id: &str,
    ) -> Result<SharedSsePermit, RateLimitRefusal> {
        let limits = self.inner.fallback.limits();
        let now_ms = eggui_control::now_ms();
        let max_streams = u32::try_from(limits.max_sse_streams_per_account).unwrap_or(u32::MAX);
        match self
            .inner
            .control
            .acquire_stream_lease(
                account_id,
                &self.inner.node_id,
                max_streams,
                now_ms + SSE_LEASE_MS,
                now_ms,
            )
            .await
        {
            Ok(true) => Ok(SharedSsePermit::Lease(SseLeasePermit {
                control: self.inner.control.clone(),
                node_id: self.inner.node_id.clone(),
                account_id: account_id.to_owned(),
            })),
            Ok(false) => Err(RateLimitRefusal {
                retry_after_seconds: 1,
            }),
            Err(_) => self
                .inner
                .fallback
                .acquire_sse_stream(account_id)
                .map(SharedSsePermit::Local),
        }
    }

    /// Renew this node's leases and reap expired ones, every fifteen
    /// seconds for the life of the process.
    ///
    /// One statement per beat rather than one per stream: the row belongs
    /// to this node, and the account's cap is the share of live rows.
    pub fn spawn_lease_heartbeat(&self) {
        let inner = Arc::clone(&self.inner);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(SSE_HEARTBEAT_SECONDS));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                interval.tick().await;
                let now_ms = eggui_control::now_ms();
                let _ = inner
                    .control
                    .heartbeat_stream_leases(&inner.node_id, now_ms + SSE_LEASE_MS, now_ms)
                    .await;
            }
        });
    }
}

/// One SSE stream slot: a shared lease, or the process fallback's permit.
///
/// The permit is held for its `Drop` and never read: releasing the slot is
/// the whole value, so the fields are not dead code to remove.
#[allow(dead_code)]
pub enum SharedSsePermit {
    Lease(SseLeasePermit),
    Local(SseStreamPermit),
}

/// A shared SSE lease, released on drop or by expiry after a crash.
pub struct SseLeasePermit {
    control: ControlStore,
    node_id: String,
    account_id: String,
}

impl Drop for SseLeasePermit {
    fn drop(&mut self) {
        // Releasing is one database write, and a drop cannot await. It runs
        // on the runtime the stream ran on; when that runtime is shutting
        // down the row expires instead, which is the path a killed node
        // already takes.
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let control = self.control.clone();
        let node_id = self.node_id.clone();
        let account_id = self.account_id.clone();
        handle.spawn(async move {
            let _ = control.release_stream_lease(&account_id, &node_id).await;
        });
    }
}

/// RAII slot for a live SSE response; dropping it releases the account slot.
pub struct SseStreamPermit {
    inner: Arc<Inner>,
    account_id: Arc<str>,
}

impl Drop for SseStreamPermit {
    fn drop(&mut self) {
        let now = self.inner.clock.now();
        let mut state = lock(&self.inner.state);
        if let Some(entry) = state.account_streams.get_mut(self.account_id.as_ref()) {
            entry.active = entry.active.saturating_sub(1);
            entry.last_used = now;
        }
    }
}

fn lock(mutex: &Mutex<State>) -> MutexGuard<'_, State> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn consume(
    bucket: &mut Bucket,
    now: Instant,
    requests_per_minute: u32,
    burst: u32,
) -> Result<(), RateLimitRefusal> {
    let elapsed = now
        .saturating_duration_since(bucket.last_refill)
        .as_secs_f64();
    let refill_per_second = f64::from(requests_per_minute) / 60.0;
    bucket.tokens = (bucket.tokens + elapsed * refill_per_second).min(f64::from(burst));
    bucket.last_refill = now;
    bucket.last_used = now;
    if bucket.tokens >= 1.0 {
        bucket.tokens -= 1.0;
        Ok(())
    } else {
        let wait = Duration::from_secs_f64((1.0 - bucket.tokens) / refill_per_second);
        Err(RateLimitRefusal {
            retry_after_seconds: retry_after_seconds(wait),
        })
    }
}

fn make_bucket_room<K: Eq + Hash>(map: &mut HashMap<K, Bucket>, now: Instant) -> bool {
    if map.len() < MAX_TRACKED_KEYS {
        return true;
    }
    map.retain(|_, bucket| now.saturating_duration_since(bucket.last_used) < IDLE_EVICTION_AFTER);
    map.len() < MAX_TRACKED_KEYS
}

fn make_stream_room(map: &mut HashMap<Arc<str>, SseEntry>, now: Instant) {
    if map.len() >= MAX_TRACKED_KEYS {
        map.retain(|_, entry| {
            entry.active > 0 || now.saturating_duration_since(entry.last_used) < IDLE_EVICTION_AFTER
        });
    }
}

fn bucket_table_refusal<K>(map: &HashMap<K, Bucket>, now: Instant) -> RateLimitRefusal {
    let wait = map
        .values()
        .map(|bucket| {
            IDLE_EVICTION_AFTER.saturating_sub(now.saturating_duration_since(bucket.last_used))
        })
        .min()
        .unwrap_or(IDLE_EVICTION_AFTER);
    RateLimitRefusal {
        retry_after_seconds: retry_after_seconds(wait),
    }
}

fn stream_table_refusal(map: &HashMap<Arc<str>, SseEntry>, now: Instant) -> RateLimitRefusal {
    let wait = map
        .values()
        .filter(|entry| entry.active == 0)
        .map(|entry| {
            IDLE_EVICTION_AFTER.saturating_sub(now.saturating_duration_since(entry.last_used))
        })
        .min()
        .unwrap_or(Duration::from_secs(1));
    RateLimitRefusal {
        retry_after_seconds: retry_after_seconds(wait),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        net::Ipv4Addr,
        sync::{Barrier, Mutex},
        thread,
    };

    struct ManualClock(Mutex<Instant>);

    impl ManualClock {
        fn new() -> Self {
            Self(Mutex::new(Instant::now()))
        }
        fn advance(&self, duration: Duration) {
            let mut now = self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *now += duration;
        }
    }

    impl Clock for ManualClock {
        fn now(&self) -> Instant {
            *self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        }
    }

    fn test_limiter() -> (Arc<ManualClock>, RateLimiter) {
        let clock = Arc::new(ManualClock::new());
        let limiter = RateLimiter::with_clock(clock.clone());
        (clock, limiter)
    }

    #[test]
    fn account_budget_allows_burst_then_returns_retry_after_and_recovers() {
        let (clock, limiter) = test_limiter();
        for _ in 0..REQUEST_BURST {
            assert!(limiter.check_account_request("account-a").is_ok());
        }
        let refused = limiter.check_account_request("account-a").unwrap_err();
        assert_eq!(refused.retry_after_seconds, 1);
        assert_eq!(refused.retry_after_header_value(), "1");
        clock.advance(Duration::from_millis(100));
        assert!(limiter.check_account_request("account-a").is_ok());
    }

    #[test]
    fn address_budget_is_global_per_source_and_separate_per_address() {
        let (_, limiter) = test_limiter();
        let first = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
        let second = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2));
        for _ in 0..REQUEST_BURST {
            assert!(limiter.check_address_request(first).is_ok());
        }
        assert_eq!(
            limiter
                .check_address_request(first)
                .unwrap_err()
                .retry_after_seconds,
            1
        );
        assert!(limiter.check_address_request(second).is_ok());
    }

    #[test]
    fn sse_cap_refuses_ninth_stream_and_drop_releases_a_slot() {
        let (_, limiter) = test_limiter();
        let permits: Vec<_> = (0..MAX_SSE_STREAMS_PER_ACCOUNT)
            .map(|_| limiter.acquire_sse_stream("account-a").unwrap())
            .collect();
        let refused = match limiter.acquire_sse_stream("account-a") {
            Err(refused) => refused,
            Ok(_permit) => panic!("ninth SSE stream should be refused"),
        };
        assert_eq!(refused.retry_after_seconds, 1);
        drop(permits.into_iter().next());
        assert!(limiter.acquire_sse_stream("account-a").is_ok());
    }

    #[test]
    fn account_budget_recovers_after_a_full_window() {
        let (clock, limiter) = test_limiter();
        for _ in 0..REQUEST_BURST {
            limiter.check_account_request("account-a").unwrap();
        }
        assert!(limiter.check_account_request("account-a").is_err());
        clock.advance(Duration::from_secs(60));
        assert!(limiter.check_account_request("account-a").is_ok());
    }

    #[test]
    fn concurrent_requests_share_one_budget_without_oversubscription() {
        let (_, limiter) = test_limiter();
        let limiter = Arc::new(limiter);
        let workers = 16;
        let attempts_per_worker = REQUEST_BURST as usize / workers + 1;
        let barrier = Arc::new(Barrier::new(workers));
        let mut handles = Vec::new();
        for _ in 0..workers {
            let limiter = Arc::clone(&limiter);
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                (0..attempts_per_worker)
                    .filter(|_| {
                        limiter
                            .check_address_request(IpAddr::V4(Ipv4Addr::LOCALHOST))
                            .is_ok()
                    })
                    .count()
            }));
        }
        let allowed: usize = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .sum();
        assert_eq!(allowed, REQUEST_BURST as usize);
        assert!(
            limiter
                .check_address_request(IpAddr::V4(Ipv4Addr::LOCALHOST))
                .is_err()
        );
    }

    #[test]
    fn retry_after_rounds_up_subsecond_waits() {
        assert_eq!(retry_after_seconds(Duration::from_millis(1)), 1);
        assert_eq!(retry_after_seconds(Duration::from_secs(2)), 2);
    }

    fn shared_limits_for(control: ControlStore, limits: Limits) -> SharedLimits {
        let fallback = RateLimiter::new();
        fallback.set_limits(limits);
        SharedLimits::new(control, "node-a", fallback)
    }

    #[tokio::test]
    async fn two_nodes_share_one_bucket_and_one_stream_cap() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("control.sqlite3");
        let node_a_control = ControlStore::open_sync(path.clone()).unwrap();
        let node_b_control = ControlStore::open_sync(path).unwrap();
        node_a_control
            .insert_account(&eggui_control::Account {
                id: "account-a".into(),
                username: "account-a".into(),
                display_name: "Account A".into(),
                password_hash: "unused-test-hash".into(),
                role: "admin".into(),
                role_id: "admin".into(),
                state: "active".into(),
                data_root: String::new(),
                disabled_at_ms: None,
                must_change_password: false,
                created_at_ms: 0,
                updated_at_ms: 0,
                last_login_at_ms: None,
            })
            .await
            .unwrap();
        let limits = Limits {
            account_requests_per_minute: 60,
            account_burst: 2,
            address_requests_per_minute: 60,
            address_burst: 2,
            max_sse_streams_per_account: 1,
        };
        let node_a = shared_limits_for(node_a_control, limits);
        let node_b = shared_limits_for(node_b_control, limits);
        assert!(node_a.check_account_request("account-a").await.is_ok());
        assert!(node_a.check_account_request("account-a").await.is_ok());
        assert!(
            node_b.check_account_request("account-a").await.is_err(),
            "the second node must not get a second burst"
        );
        // The stream cap is the installation's too: one live stream on one
        // node excludes a stream on the other.
        let permit = node_a.acquire_sse_stream("account-a").await.unwrap();
        assert!(node_b.acquire_sse_stream("account-a").await.is_err());
        drop(permit);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(
            node_b.acquire_sse_stream("account-a").await.is_ok(),
            "the released slot is reusable on the other node"
        );
    }

    #[tokio::test]
    async fn persisted_budgets_load_with_defaults_and_validate_ranges() {
        let directory = tempfile::tempdir().unwrap();
        let control = ControlStore::open_sync(directory.path().join("control.sqlite3")).unwrap();
        assert_eq!(load_settings(&control).await.unwrap(), Limits::default());
        for (key, value) in [
            ("account_requests_per_minute", "1200"),
            ("account_burst", "90"),
            ("address_requests_per_minute", "1800"),
            ("address_burst", "100"),
            ("max_sse_streams_per_account", "12"),
        ] {
            control.set_server_setting(key, value).await.unwrap();
        }
        assert_eq!(
            load_settings(&control).await.unwrap(),
            Limits {
                account_requests_per_minute: 1200,
                account_burst: 90,
                address_requests_per_minute: 1800,
                address_burst: 100,
                max_sse_streams_per_account: 12,
            }
        );
        control
            .set_server_setting("account_burst", "0")
            .await
            .unwrap();
        assert!(
            load_settings(&control)
                .await
                .unwrap_err()
                .0
                .contains("account_burst")
        );
        assert!(validate_limits(Limits::default()).is_ok());
    }
}
