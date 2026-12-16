//! H001 — the account boundary: opaque sessions, the login gate and the
//! forced first password change.
//!
//! The control plane lives in its own database beside the content database
//! (see the `eggui_control` crate). This module is the HTTP face of it: it
//! resolves the session cookie, decides whether a route may be reached and
//! owns the four auth routes.
//!
//! The default is closed. A route answers without a session only when the
//! permission table in `crate::permissions` declares it public; every other
//! route needs a live session and the permission the table names. While an
//! account still has to change its password, only the session read, the
//! password change and the logout stay reachable.

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    str::FromStr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{ConnectInfo, Extension, FromRequestParts, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use eggui_control::{
    Account, ControlError, ControlStore, DEFAULT_SESSION_IDLE_MS, DEFAULT_SESSION_TTL_MS,
    MAX_SESSIONS_PER_ACCOUNT, MIN_PASSWORD_LENGTH, Session, token,
};
use eggui_core::ApiError;
use eggui_core::client_api_dtos as client_dto;
use uuid::Uuid;

/// The name of the session cookie.
pub const SESSION_COOKIE: &str = "eggui_session";

/// H012: the header the router forwards the placement generation in.
///
/// The node compares it with the generation it holds, so a router working
/// from a stale placement is refused rather than served.
pub const PLACEMENT_GENERATION_HEADER: &str = "x-eggui-placement-generation";

/// H012/H021: the header the router sends its shared trust token in.
pub const ROUTER_TOKEN_HEADER: &str = "x-eggui-router-token";

/// H012/H021: the environment variable naming the shared router trust token
/// file. The router and every content node read the same owner-only file.
pub const ROUTER_TOKEN_FILE_ENV: &str = "EGGUI_ROUTER_TOKEN_FILE";

const ROUTER_TOKEN_MAX_BYTES: usize = 4_096;

/// A router trust token read from a private file.
///
/// The value never appears in formatted output, a response, or a log line;
/// `Debug` prints `<redacted>`.
#[derive(Clone)]
pub struct RouterToken(String);

impl RouterToken {
    /// Validate one token read from the file.
    pub(crate) fn from_text(raw: &str) -> Result<Self, &'static str> {
        let token = raw.trim_matches(|character: char| character.is_ascii_whitespace());
        if token.is_empty() {
            return Err("is empty");
        }
        if token.len() > ROUTER_TOKEN_MAX_BYTES {
            return Err("holds an over-long token");
        }
        if !token.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err("must hold one token with no internal whitespace or control characters");
        }
        Ok(Self(token.to_owned()))
    }

    /// The token bytes for comparison or the forwarded header.
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    /// Compare a presented header value without leaking where it differs.
    pub fn matches(&self, presented: &[u8]) -> bool {
        let expected = self.0.as_bytes();
        if expected.len() != presented.len() {
            return false;
        }
        let mut difference = 0u8;
        for (left, right) in expected.iter().zip(presented.iter()) {
            difference |= left ^ right;
        }
        difference == 0
    }
}

impl std::fmt::Debug for RouterToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("RouterToken(<redacted>)")
    }
}

/// How the router trust token is configured for this process.
///
/// `Unconfigured` keeps the existing admission rule for deployments with no
/// token file. When `EGGUI_ROUTER_TOKEN_FILE` is set, a valid file makes a
/// node require the matching header on every request carrying
/// `x-eggui-placement-generation`; a malformed or non-private file is
/// `Invalid` and refuses those requests rather than silently dropping the
/// check.
#[derive(Clone)]
pub enum RouterTokenConfig {
    /// No token file is configured; existing admission applies.
    Unconfigured,
    /// The shared token loaded from the private file.
    Configured(Arc<RouterToken>),
    /// A token file was configured but could not be used. The message names
    /// the reason and remedy, never the token value; a startup refusal hook
    /// can report it, and the request path refuses without echoing it.
    Invalid(#[allow(dead_code)] String),
}

impl RouterTokenConfig {
    /// Read the token configuration from `EGGUI_ROUTER_TOKEN_FILE`.
    pub fn from_env() -> Self {
        Self::from_env_path(std::env::var(ROUTER_TOKEN_FILE_ENV).ok().as_deref())
    }

    /// Resolve an environment value; tests call this directly rather than
    /// mutating the process environment.
    pub fn from_env_path(path: Option<&str>) -> Self {
        let Some(path) = path.map(str::trim).filter(|path| !path.is_empty()) else {
            return Self::Unconfigured;
        };
        match load_router_token_file(std::path::Path::new(path)) {
            Ok(token) => Self::Configured(Arc::new(token)),
            Err(error) => {
                tracing::warn!(%error, "the router trust token file could not be loaded");
                Self::Invalid(error)
            }
        }
    }
}

/// Load the shared router trust token from an owner-only file.
///
/// This follows the credential-file rule: every group or world permission is
/// refused. The file must be a regular file holding one visible-ASCII token;
/// errors name the path and remedy and never include the token.
pub fn load_router_token_file(path: &std::path::Path) -> Result<RouterToken, String> {
    let metadata = std::fs::metadata(path).map_err(|error| {
        format!(
            "router_token_unreadable: cannot read {}: {error}; remedy: create the token file with mode 0600",
            path.display()
        )
    })?;
    if !metadata.is_file() {
        return Err(format!(
            "router_token_invalid: {} is not a regular file; remedy: point {ROUTER_TOKEN_FILE_ENV} at a 0600 token file",
            path.display()
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(format!(
                "router_token_permissions: {} is mode {mode:04o} and must not be accessible by group or world; remedy: chmod 600 {}",
                path.display(),
                path.display()
            ));
        }
    }
    let raw = std::fs::read_to_string(path).map_err(|error| {
        format!(
            "router_token_unreadable: cannot read {}: {error}; remedy: write one token to the 0600 file",
            path.display()
        )
    })?;
    RouterToken::from_text(&raw).map_err(|reason| {
        format!(
            "router_token_invalid: {} {reason}; remedy: write one visible-ASCII token to the 0600 file",
            path.display()
        )
    })
}

/// How many failed logins one username and source address may make inside
/// `LOGIN_FAILURE_WINDOW`.
pub const LOGIN_FAILURE_LIMIT: usize = 5;

/// The window the failed logins are counted in.
pub const LOGIN_FAILURE_WINDOW: Duration = Duration::from_secs(15 * 60);

/// The administrator name created on a fresh install.
pub const BOOTSTRAP_USERNAME: &str = "admin";

/// The administrator password created on a fresh install. It only ever
/// exists together with the forced change.
pub const BOOTSTRAP_PASSWORD: &str = "admin";

/// The account the request belongs to. The middleware inserts it into the
/// request extensions; a handler reads it with `Extension<AccountContext>`.
// The account fields are the context the later hosting milestones read; H001
// only fills them.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct AccountContext {
    pub account_id: String,
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub must_change_password: bool,
    pub session_id: String,
    pub session_expires_at_ms: i64,
    /// Permissions resolved from the current control-plane role on this request.
    pub permissions: Vec<String>,
    /// H002: the account's content runtime. It is resolved from the
    /// session, so no route ever names an account.
    pub runtime: Option<Arc<crate::accounts::AccountRuntime>>,
}

impl AccountContext {
    /// Whether this request's current role holds a permission.
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    /// Whether the account holds the administrator role.
    #[allow(dead_code)]
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
}

/// The transport-authenticated peer, preferring EggServe's connection
/// metadata and falling back to axum's framework metadata for direct tests.
pub(crate) fn transport_peer(extensions: &axum::http::Extensions) -> Option<SocketAddr> {
    extensions
        .get::<eggserve_server::interop::ConnectionInfoExt>()
        .and_then(|info| info.0.remote_addr)
        .or_else(|| {
            extensions
                .get::<ConnectInfo<SocketAddr>>()
                .map(|info| info.0)
        })
}

/// Resolve the peer used by both roles. An absent peer becomes one fixed
/// loopback-ineligible sentinel, never a skipped charge or a header-derived
/// value.
pub(crate) fn preferred_peer(
    transport: Option<SocketAddr>,
    framework: Option<SocketAddr>,
) -> SocketAddr {
    transport
        .or(framework)
        .unwrap_or_else(|| SocketAddr::new(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED), 0))
}

/// The single request-peer helper shared by the node and router.
pub(crate) fn request_peer<B>(request: &axum::http::Request<B>) -> SocketAddr {
    let transport = request
        .extensions()
        .get::<eggserve_server::interop::ConnectionInfoExt>()
        .and_then(|info| info.0.remote_addr);
    let framework = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0);
    preferred_peer(transport, framework)
}

/// The peer address when the listener provides one. Some adapters do not,
/// so it is optional and never required to answer a request.
#[derive(Debug, Clone, Copy)]
pub struct PeerAddr(pub Option<SocketAddr>);

/// Request transport properties established by the outer admission middleware.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestSecurity {
    pub secure_cookies: bool,
    /// The trusted effective client address used for limits and audit sources.
    pub effective_client_addr: Option<IpAddr>,
}

impl<S> FromRequestParts<S> for PeerAddr
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        Ok(PeerAddr(transport_peer(&parts.extensions)))
    }
}

/// The control-plane state the auth routes and the middleware need.
#[derive(Clone)]
pub struct AuthState {
    /// The control database. It never holds content data.
    pub control: Arc<ControlStore>,
    /// The failed-login counter.
    pub limiter: Arc<LoginLimiter>,
    /// The node-local cache of control-plane session rows.
    pub sessions: Arc<crate::session_cache::SessionCache>,
    /// Bounded account and permission snapshots, invalidated by auth changes.
    pub authorization: Arc<crate::authorization_cache::AuthorizationCache>,
    /// Bounded write-behind for last-seen session updates.
    pub session_touches: crate::session_touch::SessionTouchQueue,
    /// Process-wide API and SSE budgets shared with request admission.
    pub rate_limiter: crate::rate_limit::RateLimiter,
    /// The installation's API and SSE budgets, with the process limiter as
    /// the fallback while the control plane is unreachable.
    pub shared_limits: crate::rate_limit::SharedLimits,
    /// The cookie carries the Secure flag only when the owner says the
    /// session really is encrypted in transit. A reverse proxy that
    /// terminates TLS sets it; the server itself never guesses from a
    /// header it does not trust.
    pub secure_cookies: bool,
    /// H002: the open account runtimes. `None` keeps the single-account
    /// build working: the request then uses the default state.
    pub accounts: Option<Arc<crate::accounts::AccountRegistry>>,
    /// H012/H021: the shared router trust token configuration.
    ///
    /// A node with a configured token refuses a request that carries
    /// `x-eggui-placement-generation` without the matching
    /// `x-eggui-router-token` header, before any session, account or account
    /// database access. An unconfigured node keeps the existing admission.
    pub router_token: RouterTokenConfig,
    /// H012: the node-side ownership check.
    ///
    /// It is absent in single-host mode and on a router, and present on a
    /// content node in a cluster: there it refuses a request for an account
    /// this node does not own, before the account database is opened.
    pub placement: Option<Arc<crate::node_agent::PlacementGuard>>,
    /// Whether the gate refuses a request without a session.
    ///
    /// The shipped binary always enforces it. The crate's own unit-test build
    /// does not, because those tests build the whole router and assert on
    /// route behaviour rather than on the account boundary; the gate itself is
    /// covered by this module's tests, which turn it on explicitly, and the
    /// browser suite signs in for real.
    pub enforce: bool,
}

impl AuthState {
    /// Build the auth state around a control store.
    pub fn new(control: Arc<ControlStore>) -> Self {
        let sessions = Arc::new(crate::session_cache::SessionCache::new(control.clone()));
        let authorization = Arc::new(crate::authorization_cache::AuthorizationCache::new(
            control.clone(),
        ));
        let session_touches = crate::session_touch::SessionTouchQueue::new(control.clone());
        let rate_limiter = crate::rate_limit::RateLimiter::new();
        let shared_limits = crate::rate_limit::SharedLimits::new(
            control.as_ref().clone(),
            crate::rate_limit::process_node_id(),
            rate_limiter.clone(),
        );
        Self {
            control,
            sessions,
            authorization,
            session_touches,
            limiter: Arc::new(LoginLimiter::new()),
            rate_limiter,
            shared_limits,
            secure_cookies: secure_cookies_from_env(),
            accounts: None,
            router_token: RouterTokenConfig::from_env(),
            placement: None,
            enforce: !cfg!(test),
        }
    }
}

/// Refuse a router-forwarded request that does not carry the configured
/// router trust token.
///
/// Runs before path policy, session lookup and the account database open.
/// A node with no token file keeps the existing admission rule; a node that
/// configured one requires the matching header whenever a request carries
/// `x-eggui-placement-generation`. Missing and wrong tokens share one refusal
/// so the response does not say which part failed.
#[derive(Debug, Clone, Copy)]
enum RouterTokenRefusal {
    Unavailable,
    Refused,
}

impl RouterTokenRefusal {
    fn into_response(self) -> Response {
        match self {
            Self::Unavailable => error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "router_token_unavailable",
                "The node's router trust token is not configured correctly.",
            ),
            Self::Refused => error_response(
                StatusCode::FORBIDDEN,
                "router_token_refused",
                "The request did not carry a valid router trust token.",
            ),
        }
    }
}

fn verified_router_forward(
    state: &AuthState,
    headers: &HeaderMap,
) -> Result<bool, RouterTokenRefusal> {
    if !headers.contains_key(PLACEMENT_GENERATION_HEADER) {
        return Ok(false);
    }
    match &state.router_token {
        // Without a configured token, retain the existing admission behavior
        // and charge this node's address budget.
        RouterTokenConfig::Unconfigured => Ok(false),
        RouterTokenConfig::Invalid(_) => Err(RouterTokenRefusal::Unavailable),
        RouterTokenConfig::Configured(expected) => {
            let presented = headers
                .get(ROUTER_TOKEN_HEADER)
                .and_then(|value| value.to_str().ok())
                .map(str::as_bytes);
            match presented {
                Some(presented) if expected.matches(presented) => Ok(true),
                _ => Err(RouterTokenRefusal::Refused),
            }
        }
    }
}

pub(crate) async fn admit_address_request(
    state: &AuthState,
    headers: &HeaderMap,
    effective_client_addr: IpAddr,
) -> Result<(), AddressAdmissionRefusal> {
    let verified_forward = verified_router_forward(state, headers)
        .map_err(|refusal| AddressAdmissionRefusal::RouterToken(refusal.into_response()))?;
    if !verified_forward {
        state
            .shared_limits
            .check_address_request(effective_client_addr)
            .await
            .map_err(AddressAdmissionRefusal::RateLimit)?;
    }
    Ok(())
}

pub(crate) enum AddressAdmissionRefusal {
    RouterToken(Response),
    RateLimit(crate::rate_limit::RateLimitRefusal),
}

fn router_token_refusal(state: &AuthState, headers: &HeaderMap) -> Option<Response> {
    verified_router_forward(state, headers)
        .err()
        .map(RouterTokenRefusal::into_response)
}

/// H012: the node refuses a request for an account it does not own.
///
/// The refusal happens before the account database is opened, so a
/// misrouted request never opens a database it must not write to.
fn ownership_refused(refusal: &crate::node_agent::OwnershipRefusal, node_id: &str) -> Response {
    let message = match refusal {
        crate::node_agent::OwnershipRefusal::Moving => {
            "This account is moving between nodes.".to_owned()
        }
        crate::node_agent::OwnershipRefusal::Unreachable => {
            "The node that serves this account is unavailable.".to_owned()
        }
        crate::node_agent::OwnershipRefusal::StaleGeneration { current } => format!(
            "This request carries a stale placement generation; node {node_id} holds generation {current}."
        ),
        crate::node_agent::OwnershipRefusal::WrongNode { owning_node } => {
            format!("This account is served by node {owning_node}, not by node {node_id}.")
        }
        crate::node_agent::OwnershipRefusal::NotPlaced => {
            "This account is not placed on any node.".to_owned()
        }
    };
    error_response(refusal.status(), refusal.code(), &message)
}

/// The failed-login counter. It lives in memory on purpose: a restart
/// clears it, and a restart ends the continuity of every live session
/// anyway.
pub const MAX_LOGIN_FAILURE_KEYS: usize = 4_096;
const MAX_LOGIN_FAILURE_TIMESTAMPS: usize = LOGIN_FAILURE_LIMIT + 1;

#[derive(Debug, Default)]
pub struct LoginLimiter {
    failures: Mutex<HashMap<String, Vec<Instant>>>,
}

impl LoginLimiter {
    /// An empty counter.
    pub fn new() -> Self {
        Self::default()
    }

    /// The counter key. The username is case-folded so a caller cannot buy
    /// extra attempts by changing the case.
    fn key(username: &str, source: &str) -> String {
        format!("{}\u{0}{}", username.trim().to_lowercase(), source)
    }

    /// The number of failures still inside the window.
    #[allow(dead_code)]
    pub fn failure_count(&self, username: &str, source: &str) -> usize {
        let key = Self::key(username, source);
        let mut failures = self
            .failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        failures.retain(|_, stamps| {
            stamps.retain(|stamp| now.duration_since(*stamp) < LOGIN_FAILURE_WINDOW);
            !stamps.is_empty()
        });
        failures.get(&key).map(|stamps| stamps.len()).unwrap_or(0)
    }

    /// The wait before another attempt is allowed, or `None` when the
    /// account is not locked.
    #[cfg(test)]
    pub fn retry_after(&self, username: &str, source: &str) -> Option<Duration> {
        let key = Self::key(username, source);
        let mut failures = self
            .failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        failures.retain(|_, stamps| {
            stamps.retain(|stamp| now.duration_since(*stamp) < LOGIN_FAILURE_WINDOW);
            !stamps.is_empty()
        });
        let stamps = failures.get_mut(&key)?;
        if stamps.len() < LOGIN_FAILURE_LIMIT {
            return None;
        }
        let oldest = stamps.first().copied().unwrap_or(now);
        Some(LOGIN_FAILURE_WINDOW.saturating_sub(now.duration_since(oldest)))
    }

    fn prune_expired(failures: &mut HashMap<String, Vec<Instant>>, now: Instant) {
        failures.retain(|_, stamps| {
            stamps.retain(|stamp| now.duration_since(*stamp) < LOGIN_FAILURE_WINDOW);
            !stamps.is_empty()
        });
    }

    /// Admit one key under the map's existing bound. A locked key is refused
    /// with its remaining wait; an unseen key is refused when every slot is
    /// occupied by an active lockout. No locked key is evicted.
    fn admit_locked(
        failures: &mut HashMap<String, Vec<Instant>>,
        key: &str,
        now: Instant,
    ) -> Result<(), Duration> {
        if let Some(stamps) = failures.get(key) {
            if stamps.len() >= LOGIN_FAILURE_LIMIT {
                let oldest = stamps.first().copied().unwrap_or(now);
                return Err(LOGIN_FAILURE_WINDOW.saturating_sub(now.duration_since(oldest)));
            }
            return Ok(());
        }
        if failures.len() >= MAX_LOGIN_FAILURE_KEYS {
            // Expired keys were removed by the caller. Reclaim an unlocked key
            // only when one exists; never evict an active lockout.
            let oldest_unlocked = failures
                .iter()
                .filter(|(_, stamps)| stamps.len() < LOGIN_FAILURE_LIMIT)
                .min_by_key(|(_, stamps)| stamps.first().copied().unwrap_or(now))
                .map(|(key, _)| key.clone());
            match oldest_unlocked {
                Some(oldest) => {
                    failures.remove(&oldest);
                }
                None => {
                    let wait = failures
                        .values()
                        .filter_map(|stamps| stamps.first().copied())
                        .map(|oldest| {
                            LOGIN_FAILURE_WINDOW.saturating_sub(now.duration_since(oldest))
                        })
                        .min()
                        .unwrap_or(LOGIN_FAILURE_WINDOW)
                        .max(Duration::from_millis(1));
                    return Err(wait);
                }
            }
        }
        failures.insert(key.to_owned(), Vec::new());
        Ok(())
    }

    /// Reserve or admit the key before the password hash runs. At capacity an
    /// unseen key is refused fail-closed, without looking up the username or
    /// touching Argon2.
    pub fn begin_attempt(&self, username: &str, source: &str) -> Result<(), Duration> {
        let key = Self::key(username, source);
        let mut failures = self
            .failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        Self::prune_expired(&mut failures, now);
        Self::admit_locked(&mut failures, &key, now)
    }

    /// Drop an empty reservation when a login request ends in a control or
    /// verification error before it records a failure.
    pub fn release_attempt(&self, username: &str, source: &str) {
        let key = Self::key(username, source);
        let mut failures = self
            .failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if failures.get(&key).is_some_and(Vec::is_empty) {
            failures.remove(&key);
        }
    }

    /// Record one failed login. Returns the bounded retry wait instead of
    /// dropping the failure when the map is full of active lockouts.
    pub fn record_failure(&self, username: &str, source: &str) -> Result<(), Duration> {
        let key = Self::key(username, source);
        let mut failures = self
            .failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        Self::prune_expired(&mut failures, now);
        Self::admit_locked(&mut failures, &key, now)?;
        let stamps = failures.entry(key).or_default();
        if stamps.len() < MAX_LOGIN_FAILURE_TIMESTAMPS {
            stamps.push(now);
        }
        Ok(())
    }

    /// Forget the failures of one key after a successful login.
    pub fn reset(&self, username: &str, source: &str) {
        let key = Self::key(username, source);
        let mut failures = self
            .failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        failures.remove(&key);
    }
}

/// The session gate. It runs after the host and origin checks and before
/// every route handler.
pub async fn require_session(
    State(state): State<AuthState>,
    mut request: axum::extract::Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_owned();
    if !state.enforce {
        // The unit-test build runs the routes without an account. The gate is
        // still exercised by this module's own tests, which enforce it.
        return next.run(request).await;
    }
    // H012/H021: a router-forwarded request must prove it came from a router
    // holding the shared token before any session, account or database work.
    if let Some(response) = router_token_refusal(&state, request.headers()) {
        return response;
    }
    if !path.starts_with("/api/") {
        // The app shell and its assets are public: the login screen has to
        // load before a session exists.
        return next.run(request).await;
    }
    let method = request.method().as_str().to_owned();
    let Some(policy) = crate::permissions::policy_for(&method, &path) else {
        // A path with no declared policy is not a production route. The gate
        // answers it like the router does, with the not-found fallback, so a
        // traversal attempt reads as a missing route rather than as a
        // forbidden one. `permissions::every_production_route_has_a_declared_policy`
        // keeps every real route covered by a policy.
        return next.run(request).await;
    };
    if policy == crate::permissions::Policy::Public {
        return next.run(request).await;
    }
    let Some(raw_token) = read_session_token(request.headers()) else {
        return unauthenticated("A valid session is required.");
    };
    let hash = token::hash_session_token(&raw_token);
    let session = match state.sessions.lookup(&hash).await {
        Ok(Some(session)) => session,
        Ok(None) => return unauthenticated("A valid session is required."),
        Err(error) => return control_failure(&error),
    };
    let now = eggui_control::now_ms();
    if session.revoked_at_ms.is_some() {
        return unauthenticated("This session has been signed out.");
    }
    if session.expires_at_ms <= now {
        return unauthenticated("This session has expired.");
    }
    if now.saturating_sub(session.last_seen_at_ms) > DEFAULT_SESSION_IDLE_MS {
        return unauthenticated("This session has expired.");
    }
    let (snapshot, _) = match state.authorization.get(&session.account_id).await {
        Ok(snapshot) => snapshot,
        Err(error) => return control_failure(&error),
    };
    let Some(snapshot) = snapshot else {
        return unauthenticated("A valid session is required.");
    };
    let account = snapshot.account;
    let permissions = snapshot.permissions;
    if account.state != "active" {
        return account_disabled("This account is disabled.");
    }
    // H021: the single account rate-limit charge for both direct requests and
    // requests forwarded by the router. The router owns only the source-address
    // check; charging the account bucket there as well would spend two tokens
    // per proxied request.
    if let Err(refusal) = state.shared_limits.check_account_request(&account.id).await {
        return rate_limited(Duration::from_secs(refusal.retry_after_seconds));
    }
    if !matches!(
        policy,
        crate::permissions::Policy::Public | crate::permissions::Policy::Session
    ) && account.must_change_password
    {
        return password_change_required(
            "The password must be changed before this route can be used.",
        );
    }
    if let crate::permissions::Policy::Permission(required) = policy {
        if !permissions
            .iter()
            .all(|value| crate::permissions::Permission::from_str(value).is_ok())
        {
            return error_response(
                StatusCode::FORBIDDEN,
                "forbidden",
                "The account role contains an invalid permission.",
            );
        }
        if !permissions.iter().any(|value| value == required.as_str()) {
            return error_response(
                StatusCode::FORBIDDEN,
                "forbidden",
                "This action is not permitted for the current role.",
            );
        }
    }
    // H012: the ownership check runs before the runtime is opened, so a
    // request that reached the wrong node never opens a database it must
    // not write to. The generation the router forwarded is checked too, so a
    // router working from a stale placement is refused rather than served.
    if let Some(guard) = state.placement.as_ref() {
        let expected = request
            .headers()
            .get(PLACEMENT_GENERATION_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<i64>().ok());
        if let Err(refusal) = guard.check(&account.id, expected).await {
            return ownership_refused(&refusal, guard.node_id());
        }
    }
    // H002: the account's content runtime. A runtime that cannot be opened
    // fails this account only: the other accounts keep serving.
    let runtime = match state.accounts.as_ref() {
        Some(accounts) => match accounts.runtime(&account.id).await {
            Ok(runtime) => Some(runtime),
            Err(crate::accounts::registry::RuntimeError::NodeCapacityReached) => {
                return node_capacity_reached();
            }
            Err(crate::accounts::registry::RuntimeError::Account(error)) => {
                return account_unavailable(&error);
            }
        },
        None => None,
    };
    state.session_touches.enqueue(&session, now);
    request.extensions_mut().insert(AccountContext {
        account_id: account.id.clone(),
        username: account.username.clone(),
        display_name: account.display_name.clone(),
        role: account.role.clone(),
        must_change_password: account.must_change_password,
        session_id: session.id.clone(),
        session_expires_at_ms: session.expires_at_ms,
        permissions,
        runtime,
    });
    next.run(request).await
}

/// `POST /api/v1/auth/login`
pub async fn login(
    State(state): State<AuthState>,
    PeerAddr(peer): PeerAddr,
    security: Option<Extension<RequestSecurity>>,
    Json(payload): Json<client_dto::LoginRequest>,
) -> Response {
    let secure_cookies = security
        .map(|Extension(security)| security.secure_cookies)
        .unwrap_or(state.secure_cookies);
    let username = payload.username.trim().to_owned();
    let source = source_for_request(peer, security.as_ref());
    // Admission runs before the account lookup and the hash comparison: a
    // locked key and a full map both refuse with the same bounded response
    // and cost no Argon2 work. A new key is reserved so concurrent attempts
    // cannot bypass the bound.
    if let Err(wait) = state.limiter.begin_attempt(&username, &source) {
        return rate_limited(wait);
    }
    let account = match state.control.account_by_username(&username).await {
        Ok(account) => account,
        Err(error) => {
            state.limiter.release_attempt(&username, &source);
            return control_failure(&error);
        }
    };
    let verified = match &account {
        Some(account) => {
            match crate::password_hash::verify_password(&account.password_hash, &payload.password)
                .await
            {
                Ok(verified) => verified,
                Err(error) => {
                    state.limiter.release_attempt(&username, &source);
                    return control_failure(&error);
                }
            }
        }
        None => {
            // An unknown username costs the same gated verification as a known one.
            if let Err(error) = crate::password_hash::verify_dummy_password(&payload.password).await
            {
                state.limiter.release_attempt(&username, &source);
                return control_failure(&error);
            }
            false
        }
    };
    if !verified {
        if let Err(wait) = state.limiter.record_failure(&username, &source) {
            return rate_limited(wait);
        }
        return invalid_credentials();
    }
    let account = match account {
        Some(account) => account,
        None => {
            state.limiter.release_attempt(&username, &source);
            return invalid_credentials();
        }
    };
    if account.state != "active" {
        state.limiter.release_attempt(&username, &source);
        return account_disabled("This account is disabled.");
    }
    state.limiter.reset(&username, &source);
    match issue_session(&state, &account, source, secure_cookies).await {
        Ok(response) => response,
        Err(error) => control_failure(&error),
    }
}

/// `POST /api/v1/auth/logout`. It answers even without a live session, so
/// a client can always drop its cookie.
pub async fn logout(
    State(state): State<AuthState>,
    PeerAddr(peer): PeerAddr,
    security: Option<Extension<RequestSecurity>>,
    headers: HeaderMap,
) -> Response {
    let mut revoked = false;
    if let Some(raw_token) = read_session_token(&headers) {
        let hash = token::hash_session_token(&raw_token);
        let session = match state.control.session_by_token_hash(&hash).await {
            Ok(found) => found,
            Err(error) => return control_failure(&error),
        };
        if let Some(session) = session.filter(|session| session.revoked_at_ms.is_none()) {
            match state
                .control
                .logout_session_audited(
                    &session.id,
                    Some(&session.account_id),
                    Some(&source_for_request(peer, security.as_ref())),
                    eggui_control::now_ms(),
                )
                .await
            {
                Ok(value) => {
                    state.sessions.invalidate(&hash);
                    revoked = value;
                }
                Err(error) => return control_failure(&error),
            }
        }
    }
    let body = client_dto::LogoutResponse { revoked };
    let secure_cookies = security
        .map(|Extension(security)| security.secure_cookies)
        .unwrap_or(state.secure_cookies);
    clear_session_cookie((StatusCode::OK, Json(body)).into_response(), secure_cookies)
}

/// `GET /api/v1/auth/me`
pub async fn me(
    State(state): State<AuthState>,
    Extension(context): Extension<AccountContext>,
) -> Response {
    let account = match state.control.account_by_id(&context.account_id).await {
        Ok(Some(account)) => account,
        Ok(None) => return unauthenticated("A valid session is required."),
        Err(error) => return control_failure(&error),
    };
    (
        StatusCode::OK,
        Json(client_dto::AuthSession {
            account: account_dto(&account, context.permissions.clone()),
            expires_at_ms: context.session_expires_at_ms,
        }),
    )
        .into_response()
}

/// `POST /api/v1/auth/password`. It changes the password, rotates the
/// session token and drops every other session of the account.
pub async fn change_password(
    State(state): State<AuthState>,
    PeerAddr(peer): PeerAddr,
    security: Option<Extension<RequestSecurity>>,
    Extension(context): Extension<AccountContext>,
    headers: HeaderMap,
    Json(payload): Json<client_dto::PasswordChangeRequest>,
) -> Response {
    let secure_cookies = security
        .map(|Extension(security)| security.secure_cookies)
        .unwrap_or(state.secure_cookies);
    if let Err(reason) = validate_new_password(&payload.new_password) {
        return weak_password(&reason);
    }
    let source = source_for_request(peer, security.as_ref());
    let account = match state.control.account_by_id(&context.account_id).await {
        Ok(Some(account)) => account,
        Ok(None) => return unauthenticated("A valid session is required."),
        Err(error) => return control_failure(&error),
    };
    if let Err(wait) = state.limiter.begin_attempt(&account.username, &source) {
        return rate_limited(wait);
    }
    let verified = match crate::password_hash::verify_password(
        &account.password_hash,
        &payload.current_password,
    )
    .await
    {
        Ok(verified) => verified,
        Err(error) => {
            state.limiter.release_attempt(&account.username, &source);
            return control_failure(&error);
        }
    };
    if !verified {
        if let Err(wait) = state.limiter.record_failure(&account.username, &source) {
            return rate_limited(wait);
        }
        return invalid_credentials();
    }
    let hash = match crate::password_hash::hash_password(&payload.new_password).await {
        Ok(hash) => hash,
        Err(error) => return control_failure(&error),
    };
    let now = eggui_control::now_ms();
    if let Err(error) = state
        .control
        .change_password_audited(&account.id, &hash, Some(&account.id), Some(&source), now)
        .await
    {
        return control_failure(&error);
    }
    state.authorization.invalidate_account(&account.id);
    if let Some(raw_token) = read_session_token(&headers) {
        let session_hash = token::hash_session_token(&raw_token);
        state.sessions.invalidate(&session_hash);
    }
    state.limiter.reset(&account.username, &source);
    // The change rotates the session token: every session of the account goes.
    let updated = Account {
        must_change_password: false,
        ..account
    };
    match issue_session_with_agent(
        &state,
        &updated,
        user_agent(&headers),
        Some(source),
        secure_cookies,
    )
    .await
    {
        Ok(response) => response,
        Err(error) => control_failure(&error),
    }
}

/// The rules a new password has to meet.
pub fn validate_new_password(password: &str) -> Result<(), String> {
    if password.chars().count() < MIN_PASSWORD_LENGTH {
        return Err(format!(
            "The new password must be at least {MIN_PASSWORD_LENGTH} characters."
        ));
    }
    if password == BOOTSTRAP_PASSWORD {
        return Err("The new password must differ from the default password.".into());
    }
    Ok(())
}

/// What the bootstrap did.
#[derive(Debug, Clone)]
pub struct Bootstrap {
    /// Whether this call created the first account.
    pub created: bool,
    /// The administrator name.
    pub username: String,
    /// The account id. H002: the account owns a data root.
    pub account_id: String,
    /// Whether the account still has to change its password.
    pub must_change_password: bool,
}

/// Create the first administrator when the control plane holds no account.
pub async fn bootstrap(control: &ControlStore) -> Result<Bootstrap, ControlError> {
    let count = control.account_count().await?;
    if count > 0 {
        let existing = control.account_by_username(BOOTSTRAP_USERNAME).await?;
        let account_id = existing
            .as_ref()
            .map(|account| account.id.clone())
            .unwrap_or_default();
        return Ok(Bootstrap {
            created: false,
            username: BOOTSTRAP_USERNAME.to_owned(),
            account_id,
            must_change_password: existing
                .as_ref()
                .is_some_and(|account| account.must_change_password),
        });
    }
    let (plain, must_change_password) =
        bootstrap_password(std::env::var("EGGUI_BOOTSTRAP_ADMIN_PASSWORD").ok())?;
    let hash = crate::password_hash::hash_password(&plain).await?;
    let now = eggui_control::now_ms();
    let account = Account {
        id: Uuid::new_v4().to_string(),
        username: BOOTSTRAP_USERNAME.to_owned(),
        display_name: "Administrator".to_owned(),
        password_hash: hash,
        role: "admin".to_owned(),
        role_id: "admin".to_owned(),
        state: "active".to_owned(),
        must_change_password,
        created_at_ms: now,
        updated_at_ms: now,
        last_login_at_ms: None,
        // H002: the control plane fills the account's data root.
        data_root: String::new(),
        disabled_at_ms: None,
    };
    control.insert_account(&account).await?;
    Ok(Bootstrap {
        created: true,
        username: account.username,
        account_id: account.id,
        must_change_password,
    })
}

/// The bootstrap password. The default one only ever exists together with
/// the forced change. An owner who sets a password at deploy time already
/// owns it, so it does not force a second change.
fn bootstrap_password(override_password: Option<String>) -> Result<(String, bool), ControlError> {
    match override_password {
        Some(value) if !value.trim().is_empty() => {
            let plain = value.trim().to_owned();
            if plain.chars().count() < MIN_PASSWORD_LENGTH {
                return Err(ControlError(
                    "The bootstrap administrator password must be at least 12 characters.".into(),
                ));
            }
            Ok((plain, false))
        }
        _ => Ok((BOOTSTRAP_PASSWORD.to_owned(), true)),
    }
}

/// A remote listener refuses to start while the default password stands.
pub fn ensure_bind_allowed(bind: SocketAddr, must_change_password: bool) -> Result<(), String> {
    if !bind.ip().is_loopback() && must_change_password {
        return Err(
            "the default administrator password is still in place; change it before the server listens on a non-loopback address"
                .into(),
        );
    }
    Ok(())
}

/// The source address a failed login is counted against.
fn source_of(peer: Option<SocketAddr>) -> String {
    peer.map(|addr| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".to_owned())
}

fn source_for_request(
    peer: Option<SocketAddr>,
    security: Option<&Extension<RequestSecurity>>,
) -> String {
    security
        .and_then(|Extension(security)| security.effective_client_addr)
        .map(|address| address.to_string())
        .unwrap_or_else(|| source_of(peer))
}

/// The user agent a session records.
fn user_agent(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(255).collect())
}

/// Create a session for an account and answer with the session cookie.
async fn issue_session(
    state: &AuthState,
    account: &Account,
    source: String,
    secure_cookies: bool,
) -> Result<Response, ControlError> {
    issue_session_with_agent(state, account, None, Some(source), secure_cookies).await
}

/// Create a session for an account and answer with the session cookie.
async fn issue_session_with_agent(
    state: &AuthState,
    account: &Account,
    agent: Option<String>,
    source: Option<String>,
    secure_cookies: bool,
) -> Result<Response, ControlError> {
    let permissions = state.control.permissions_for_account(&account.id).await?;
    let now = eggui_control::now_ms();
    let raw_token = token::generate_session_token();
    let session = Session {
        id: Uuid::new_v4().to_string(),
        account_id: account.id.clone(),
        token_hash: token::hash_session_token(&raw_token),
        created_at_ms: now,
        last_seen_at_ms: now,
        expires_at_ms: now + DEFAULT_SESSION_TTL_MS,
        revoked_at_ms: None,
        user_agent: agent,
        source_addr: source.clone(),
    };
    state
        .control
        .insert_session_audited(&session, source.as_deref())
        .await?;
    // The per-account cap evicts the oldest sessions.
    let live = state.control.active_session_count(&account.id).await?;
    let cap = MAX_SESSIONS_PER_ACCOUNT as i64;
    if live > cap {
        let excess = (live - cap) as usize;
        let oldest = state
            .control
            .oldest_live_sessions(&account.id, excess)
            .await?;
        for stale in oldest {
            state.control.revoke_session(&stale.id, now).await?;
        }
    }
    let body = client_dto::AuthSession {
        account: account_dto(account, permissions),
        expires_at_ms: session.expires_at_ms,
    };
    Ok(set_session_cookie(
        (StatusCode::OK, Json(body)).into_response(),
        &raw_token,
        secure_cookies,
    ))
}

/// The account as the client sees it.
fn account_dto(account: &Account, permissions: Vec<String>) -> client_dto::AuthAccount {
    client_dto::AuthAccount {
        id: account.id.clone(),
        username: account.username.clone(),
        display_name: account.display_name.clone(),
        role: account.role.clone(),
        permissions,
        must_change_password: account.must_change_password,
    }
}

/// Read the session token from the cookie header.
pub fn read_session_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        let Some((name, value)) = part.split_once('=') else {
            continue;
        };
        if name.trim() == SESSION_COOKIE {
            let value = value.trim().trim_matches('"');
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

/// The session cookie. It is HttpOnly, SameSite=Lax and Path=/, and it
/// carries the Secure flag only when the session really is encrypted.
fn session_cookie(value: &str, max_age_seconds: i64, secure: bool) -> Option<HeaderValue> {
    let mut cookie = format!(
        "{SESSION_COOKIE}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_seconds}"
    );
    if secure {
        cookie.push_str("; Secure");
    }
    HeaderValue::from_str(&cookie).ok()
}

/// Answer with the session cookie set.
fn set_session_cookie(mut response: Response, raw_token: &str, secure: bool) -> Response {
    let max_age = (DEFAULT_SESSION_TTL_MS / 1000).max(0);
    if let Some(value) = session_cookie(raw_token, max_age, secure) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

/// Answer with the session cookie cleared.
fn clear_session_cookie(mut response: Response, secure: bool) -> Response {
    if let Some(value) = session_cookie("", 0, secure) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

/// Whether the session cookie carries the Secure flag.
fn secure_cookies_from_env() -> bool {
    std::env::var("EGGUI_SECURE_COOKIES")
        .ok()
        .is_some_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
}

/// The versioned error body the client reads.
fn error_response(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(ApiError::new(code, message))).into_response()
}

/// No session, or a session that is not usable any more.
fn unauthenticated(message: &str) -> Response {
    error_response(StatusCode::UNAUTHORIZED, "unauthenticated", message)
}

/// The username or the password was wrong. The same answer is returned for
/// an unknown username.
fn invalid_credentials() -> Response {
    error_response(
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
        "The username or the password is wrong.",
    )
}

/// The account exists but is disabled.
fn account_disabled(message: &str) -> Response {
    error_response(StatusCode::FORBIDDEN, "account_disabled", message)
}

/// The node cannot admit another account runtime while all slots are pinned.
fn node_capacity_reached() -> Response {
    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "node_capacity_reached",
        "This node is at its account-runtime capacity. Retry shortly or contact the operator.",
    )
}

/// The account's content could not be opened. The other accounts keep
/// serving.
fn account_unavailable(error: &crate::accounts::AccountError) -> Response {
    tracing::error!(error = %error, "the account content could not be opened");
    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "account_unavailable",
        "This account is not available right now.",
    )
}

/// The account still has to change its password.
fn password_change_required(message: &str) -> Response {
    error_response(StatusCode::FORBIDDEN, "password_change_required", message)
}

/// The new password does not meet the rules.
fn weak_password(message: &str) -> Response {
    error_response(StatusCode::BAD_REQUEST, "weak_password", message)
}

/// Too many failed logins.
fn rate_limited(wait: Duration) -> Response {
    let mut error = ApiError::new(
        "rate_limited",
        "Too many failed logins. Try again in a moment.",
    );
    error.retry_after_ms = Some(wait.as_millis() as u64);
    let mut response = (StatusCode::TOO_MANY_REQUESTS, Json(error)).into_response();
    let retry_after = crate::rate_limit::retry_after_seconds(wait).to_string();
    if let Ok(value) = HeaderValue::from_str(&retry_after) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

/// The control plane could not answer.
fn control_failure(error: &ControlError) -> Response {
    tracing::error!(error = %error, "the control plane could not answer");
    error_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        "control_plane_error",
        "The control plane could not answer.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use axum::{
        Router,
        body::Body,
        http::Request,
        routing::{get, post},
    };
    use eggui_control::{ControlStore, password};
    use tower::ServiceExt;

    async fn control() -> (ControlStore, tempfile::TempDir) {
        let directory = tempfile::tempdir().unwrap();
        let store = ControlStore::open(directory.path().join("control.sqlite3"))
            .await
            .unwrap();
        (store, directory)
    }

    fn router(state: AuthState) -> Router {
        Router::new()
            .route("/api/v1/healthz", get(|| async { StatusCode::OK }))
            .route("/api/v1/auth/login", post(login))
            .route("/api/v1/auth/logout", post(logout))
            .route("/api/v1/auth/me", get(me))
            .route("/api/v1/auth/password", post(change_password))
            .route("/api/v1/conversations", get(|| async { StatusCode::OK }))
            .layer(axum::middleware::from_fn_with_state(
                state.clone(),
                require_session,
            ))
            .with_state(state)
    }

    async fn state() -> (AuthState, ControlStore, tempfile::TempDir) {
        let (store, directory) = control().await;
        // The gate is what these tests are about, so it runs even though the
        // crate's unit-test build leaves it off for the route tests.
        let state = AuthState {
            enforce: true,
            ..AuthState::new(Arc::new(store.clone()))
        };
        (state, store, directory)
    }

    fn request(
        method: &str,
        path: &str,
        body: Option<&str>,
        cookie: Option<&str>,
    ) -> Request<Body> {
        let mut builder = Request::builder().method(method).uri(path);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap(),
            None => builder.body(Body::empty()).unwrap(),
        }
    }

    async fn body_json(response: axum::response::Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    }

    async fn login_call(
        router: &Router,
        username: &str,
        password: &str,
    ) -> axum::response::Response {
        let body = serde_json::json!({ "username": username, "password": password }).to_string();
        router
            .clone()
            .oneshot(request("POST", "/api/v1/auth/login", Some(&body), None))
            .await
            .unwrap()
    }

    fn session_cookie_of(response: &axum::response::Response) -> Option<String> {
        response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find_map(|value| {
                value.strip_prefix(SESSION_COOKIE).and_then(|rest| {
                    rest.split(';')
                        .next()
                        .map(|token| token.trim_start_matches('=').to_owned())
                })
            })
    }

    #[test]
    fn the_public_paths_are_the_only_ones_without_a_session() {
        use crate::permissions::Policy;
        assert_eq!(
            crate::permissions::policy_for("GET", "/api/v1/healthz"),
            Some(Policy::Public)
        );
        assert_eq!(
            crate::permissions::policy_for("POST", "/api/v1/auth/login"),
            Some(Policy::Public)
        );
        assert_eq!(
            crate::permissions::policy_for("POST", "/api/v1/auth/logout"),
            Some(Policy::Public)
        );
        // The session read and the password change stay reachable while the
        // account still has to change its password.
        assert_eq!(
            crate::permissions::policy_for("GET", "/api/v1/auth/me"),
            Some(Policy::Session)
        );
        assert_eq!(
            crate::permissions::policy_for("POST", "/api/v1/auth/password"),
            Some(Policy::Session)
        );
        assert_eq!(
            crate::permissions::policy_for("GET", "/api/v1/conversations"),
            Some(Policy::Permission(crate::permissions::Permission::ChatUse))
        );
    }

    #[test]
    fn the_login_counter_locks_after_five_failures_and_ignores_the_case() {
        let limiter = LoginLimiter::new();
        for _ in 0..LOGIN_FAILURE_LIMIT {
            assert!(limiter.retry_after("admin", "127.0.0.1").is_none());
            limiter.record_failure("admin", "127.0.0.1").unwrap();
        }
        let wait = limiter.retry_after("admin", "127.0.0.1").unwrap();
        assert!(wait <= LOGIN_FAILURE_WINDOW);
        assert!(limiter.retry_after("ADMIN", "127.0.0.1").is_some());
        assert!(limiter.retry_after("admin", "127.0.0.2").is_none());
        assert!(limiter.begin_attempt("admin", "127.0.0.1").is_err());
    }

    #[test]
    fn request_security_makes_the_effective_client_the_login_source() {
        let peer: SocketAddr = "127.0.0.1:44321".parse().unwrap();
        let effective_client_addr = "198.51.100.7".parse().unwrap();
        let security = Extension(RequestSecurity {
            secure_cookies: true,
            effective_client_addr: Some(effective_client_addr),
        });
        assert_eq!(
            source_for_request(Some(peer), Some(&security)),
            "198.51.100.7"
        );
        assert_eq!(source_for_request(Some(peer), None), "127.0.0.1");
    }

    #[test]
    fn the_login_failure_map_and_each_key_stay_bounded() {
        let limiter = LoginLimiter::new();
        for index in 0..=MAX_LOGIN_FAILURE_KEYS {
            limiter
                .record_failure(&format!("user-{index}"), "192.0.2.1")
                .unwrap();
        }
        let failures = limiter
            .failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(failures.len(), MAX_LOGIN_FAILURE_KEYS);
        assert!(
            failures
                .values()
                .all(|stamps| { stamps.len() <= MAX_LOGIN_FAILURE_TIMESTAMPS })
        );
    }

    #[test]
    fn a_full_set_of_active_lockouts_refuses_new_usernames_and_preserves_lockouts() {
        let limiter = LoginLimiter::new();
        let now = Instant::now();
        {
            let mut failures = limiter
                .failures
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for index in 0..MAX_LOGIN_FAILURE_KEYS {
                failures.insert(
                    LoginLimiter::key(&format!("locked-{index}"), "192.0.2.1"),
                    vec![now; LOGIN_FAILURE_LIMIT],
                );
            }
        }
        let before: Vec<String> = limiter.failures.lock().unwrap().keys().cloned().collect();
        // Every unseen username, whether or not it exists in the account table,
        // is refused before hashing; the map and all existing lockouts stay.
        let locked_wait = limiter
            .begin_attempt("locked-0", "192.0.2.1")
            .expect_err("an active lockout is refused");
        let unseen_wait = limiter
            .begin_attempt("new-user", "192.0.2.1")
            .expect_err("an unseen username is refused at capacity");
        assert_eq!(
            crate::rate_limit::retry_after_seconds(locked_wait),
            crate::rate_limit::retry_after_seconds(unseen_wait),
            "existing and unseen usernames must not be distinguishable by the bounded retry"
        );
        assert!(
            locked_wait.abs_diff(unseen_wait) < Duration::from_millis(50),
            "the refusal wait must not depend on the username"
        );
        assert!(unseen_wait >= Duration::from_millis(1));
        assert!(unseen_wait <= LOGIN_FAILURE_WINDOW);
        assert!(limiter.record_failure("new-user", "192.0.2.1").is_err());
        assert_eq!(
            limiter.failures.lock().unwrap().len(),
            MAX_LOGIN_FAILURE_KEYS
        );
        let after: Vec<String> = limiter.failures.lock().unwrap().keys().cloned().collect();
        assert_eq!(before.len(), after.len());
        assert!(before.iter().all(|key| after.contains(key)));
        assert!(limiter.retry_after("locked-0", "192.0.2.1").is_some());
        assert_eq!(limiter.failure_count("new-user", "192.0.2.1"), 0);
    }

    #[test]
    fn an_empty_admission_reservation_is_released_on_control_failure() {
        let limiter = LoginLimiter::new();
        limiter.begin_attempt("unseen", "192.0.2.1").unwrap();
        assert_eq!(
            limiter.failures.lock().unwrap().len(),
            1,
            "admission reserves the slot while hashing"
        );
        limiter.release_attempt("unseen", "192.0.2.1");
        assert!(limiter.failures.lock().unwrap().is_empty());
        assert!(limiter.retry_after("unseen", "192.0.2.1").is_none());
    }

    #[test]
    fn a_successful_login_clears_the_counter() {
        let limiter = LoginLimiter::new();
        limiter.record_failure("admin", "127.0.0.1").unwrap();
        limiter.reset("admin", "127.0.0.1");
        assert_eq!(limiter.failure_count("admin", "127.0.0.1"), 0);
        assert!(limiter.retry_after("admin", "127.0.0.1").is_none());
    }

    #[test]
    fn a_new_password_needs_twelve_characters_and_a_new_value() {
        assert!(validate_new_password("short").is_err());
        assert!(validate_new_password("elevenchars").is_err());
        assert!(validate_new_password("twelvechars!").is_ok());
        assert!(validate_new_password(BOOTSTRAP_PASSWORD).is_err());
    }

    #[test]
    fn the_session_cookie_round_trips_and_is_hardened() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            "other=1; eggui_session=abc123; more=2".parse().unwrap(),
        );
        assert_eq!(read_session_token(&headers).as_deref(), Some("abc123"));
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, "other=1".parse().unwrap());
        assert!(read_session_token(&headers).is_none());
        let cookie = session_cookie("abc123", 60, false)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("SameSite=Lax"));
        assert!(cookie.contains("Path=/"));
        assert!(!cookie.contains("Secure"));
        let secure = session_cookie("abc123", 60, true)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        assert!(secure.contains("Secure"));
    }

    #[test]
    fn a_remote_bind_is_refused_while_the_default_password_stands() {
        let loopback: SocketAddr = "127.0.0.1:4173".parse().unwrap();
        let remote: SocketAddr = "203.0.113.10:4173".parse().unwrap();
        assert!(ensure_bind_allowed(loopback, true).is_ok());
        assert!(ensure_bind_allowed(remote, true).is_err());
        assert!(ensure_bind_allowed(remote, false).is_ok());
    }

    #[tokio::test]
    async fn the_bootstrap_creates_the_admin_with_the_forced_change() {
        let (store, _directory) = control().await;
        let outcome = bootstrap(&store).await.unwrap();
        assert!(outcome.created);
        assert!(outcome.must_change_password);
        let account = store
            .account_by_username(BOOTSTRAP_USERNAME)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(account.role, "admin");
        assert!(account.must_change_password);
        // A second bootstrap never touches the account again.
        let again = bootstrap(&store).await.unwrap();
        assert!(!again.created);
        assert!(again.must_change_password);
    }

    #[tokio::test]
    async fn a_protected_route_needs_a_session() {
        let (state, _store, _directory) = state().await;
        let router = router(state);
        let response = router
            .clone()
            .oneshot(request("GET", "/api/v1/conversations", None, None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let body = body_json(response).await;
        assert_eq!(body["code"], "unauthenticated");
    }

    #[tokio::test]
    async fn the_health_route_stays_public() {
        let (state, _store, _directory) = state().await;
        let router = router(state);
        let response = router
            .clone()
            .oneshot(request("GET", "/api/v1/healthz", None, None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn runtime_capacity_is_a_typed_503_after_login() {
        let (mut state, store, directory) = state().await;
        let bootstrap = bootstrap(&store).await.unwrap();
        let login = login_call(
            &router(state.clone()),
            BOOTSTRAP_USERNAME,
            BOOTSTRAP_PASSWORD,
        )
        .await;
        assert_eq!(login.status(), StatusCode::OK);
        let cookie = session_cookie_of(&login).unwrap();

        let accounts = Arc::new(crate::accounts::AccountRegistry::new_with_limit(
            Arc::new(store.clone()),
            directory.path(),
            1,
        ));
        accounts.runtime("other-account").await.unwrap();
        let pin = accounts.pin("other-account");
        state.accounts = Some(accounts);

        let response = router(state)
            .oneshot(request(
                "GET",
                "/api/v1/auth/me",
                None,
                Some(&format!("{SESSION_COOKIE}={cookie}")),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body_json(response).await["code"], "node_capacity_reached");
        drop(pin);
        assert!(bootstrap.created);
    }

    #[tokio::test]
    async fn a_wrong_password_and_an_unknown_user_answer_the_same() {
        let (state, store, _directory) = state().await;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        let wrong = login_call(&router, BOOTSTRAP_USERNAME, "wrong").await;
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
        let unknown = login_call(&router, "nobody", "wrong").await;
        assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);
        let wrong_body = body_json(wrong).await;
        let unknown_body = body_json(unknown).await;
        assert_eq!(wrong_body["code"], "invalid_credentials");
        assert_eq!(unknown_body["code"], "invalid_credentials");
        assert_eq!(wrong_body["message"], unknown_body["message"]);
    }

    #[tokio::test]
    async fn six_failed_logins_are_rate_limited() {
        let (state, store, _directory) = state().await;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        for _ in 0..LOGIN_FAILURE_LIMIT {
            let response = login_call(&router, BOOTSTRAP_USERNAME, "wrong").await;
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }
        let locked = login_call(&router, BOOTSTRAP_USERNAME, "wrong").await;
        assert_eq!(locked.status(), StatusCode::TOO_MANY_REQUESTS);
        let body = body_json(locked).await;
        assert_eq!(body["code"], "rate_limited");
        assert!(body["retry_after_ms"].as_u64().unwrap() > 0);
    }

    #[tokio::test]
    async fn the_default_login_cannot_reach_a_protected_route_until_the_password_changes() {
        let (state, store, _directory) = state().await;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        let response = login_call(&router, BOOTSTRAP_USERNAME, BOOTSTRAP_PASSWORD).await;
        assert_eq!(response.status(), StatusCode::OK);
        let cookie = session_cookie_of(&response).expect("the login sets the session cookie");
        let body = body_json(response).await;
        assert_eq!(body["account"]["must_change_password"], true);
        let blocked = router
            .clone()
            .oneshot(request(
                "GET",
                "/api/v1/conversations",
                None,
                Some(&format!("{SESSION_COOKIE}={cookie}")),
            ))
            .await
            .unwrap();
        assert_eq!(blocked.status(), StatusCode::FORBIDDEN);
        assert_eq!(body_json(blocked).await["code"], "password_change_required");
    }

    #[tokio::test]
    async fn a_path_without_a_declared_policy_is_a_missing_route_not_a_forbidden_one() {
        let (state, store, _directory) = state().await;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        // H003: a path with no declared policy is not a production route, so
        // the gate must answer it with the not-found fallback instead of a
        // forbidden answer. A traversal attempt is a missing route.
        for path in ["/api/etc/passwd", "/api/v1/no-such-route"] {
            let response = router
                .clone()
                .oneshot(request("GET", path, None, None))
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                StatusCode::NOT_FOUND,
                "{path} must read as a missing route"
            );
        }
    }

    #[tokio::test]
    async fn a_changed_password_rotates_the_session_and_opens_the_routes() {
        let (state, store, _directory) = state().await;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        let response = login_call(&router, BOOTSTRAP_USERNAME, BOOTSTRAP_PASSWORD).await;
        let first = session_cookie_of(&response).expect("the login sets the session cookie");
        let change = serde_json::json!({
            "current_password": BOOTSTRAP_PASSWORD,
            "new_password": "a-much-better-password"
        })
        .to_string();
        let changed = router
            .clone()
            .oneshot(request(
                "POST",
                "/api/v1/auth/password",
                Some(&change),
                Some(&format!("{SESSION_COOKIE}={first}")),
            ))
            .await
            .unwrap();
        assert_eq!(changed.status(), StatusCode::OK);
        let second = session_cookie_of(&changed).expect("the change rotates the session cookie");
        assert_ne!(first, second);
        let body = body_json(changed).await;
        assert_eq!(body["account"]["must_change_password"], false);
        // The old session is gone.
        let stale = router
            .clone()
            .oneshot(request(
                "GET",
                "/api/v1/conversations",
                None,
                Some(&format!("{SESSION_COOKIE}={first}")),
            ))
            .await
            .unwrap();
        assert_eq!(stale.status(), StatusCode::UNAUTHORIZED);
        // The new one works.
        let fresh = router
            .clone()
            .oneshot(request(
                "GET",
                "/api/v1/conversations",
                None,
                Some(&format!("{SESSION_COOKIE}={second}")),
            ))
            .await
            .unwrap();
        assert_eq!(fresh.status(), StatusCode::OK);
        let me = router
            .clone()
            .oneshot(request(
                "GET",
                "/api/v1/auth/me",
                None,
                Some(&format!("{SESSION_COOKIE}={second}")),
            ))
            .await
            .unwrap();
        assert_eq!(me.status(), StatusCode::OK);
        assert_eq!(body_json(me).await["account"]["username"], "admin");
    }

    #[tokio::test]
    async fn a_weak_password_is_refused() {
        let (state, store, _directory) = state().await;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        let response = login_call(&router, BOOTSTRAP_USERNAME, BOOTSTRAP_PASSWORD).await;
        let cookie = session_cookie_of(&response).expect("the login sets the session cookie");
        let change = serde_json::json!({
            "current_password": BOOTSTRAP_PASSWORD,
            "new_password": "short"
        })
        .to_string();
        let refused = router
            .clone()
            .oneshot(request(
                "POST",
                "/api/v1/auth/password",
                Some(&change),
                Some(&format!("{SESSION_COOKIE}={cookie}")),
            ))
            .await
            .unwrap();
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
        assert_eq!(body_json(refused).await["code"], "weak_password");
    }

    /// A concrete path for a route pattern. The parameters are filled with a
    /// placeholder so the route matches and the middleware runs.
    fn concrete_path(path: &str) -> String {
        let mut concrete = String::new();
        let mut rest = path;
        while let Some(start) = rest.find('{') {
            concrete.push_str(&rest[..start]);
            let Some(end) = rest[start..].find('}') else {
                concrete.push_str(&rest[start..]);
                return concrete;
            };
            concrete.push_str("test-id");
            rest = &rest[start + end + 1..];
        }
        concrete.push_str(rest);
        concrete
    }

    /// The route inventory is the gate: every route the server publishes
    /// answers `unauthenticated` without a session, and the only routes
    /// that do not are the ones the permission table declares public.
    #[tokio::test]
    async fn every_route_without_a_session_is_closed() {
        let directory = tempfile::tempdir().unwrap();
        let providers =
            eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
                .await
                .unwrap();
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let mut state = crate::AppState::new("127.0.0.1:1", providers, store);
        // The gate is what this test is about, so it runs even though the
        // crate's unit-test build leaves it off for the route tests.
        state.auth.enforce = true;
        let router = crate::app(state);
        let routes = crate::client_api_contract::production_routes();
        let mut closed = 0usize;
        let mut public = 0usize;
        for (method, path) in &routes {
            let path = path.as_str();
            if crate::permissions::policy_for(method.as_str(), path)
                == Some(crate::permissions::Policy::Public)
            {
                public += 1;
                continue;
            }
            let mut request = Request::builder()
                .method(method.as_str())
                .uri(concrete_path(path))
                .header(header::HOST, "127.0.0.1:1")
                .header(header::ORIGIN, "http://127.0.0.1:1")
                .body(Body::empty())
                .unwrap();
            // Each route gets a distinct synthetic peer so the address-budget
            // middleware does not exhaust one bucket during this auth-only sweep.
            let peer_ip = std::net::Ipv4Addr::from(0x0a00_0000_u32 + closed as u32);
            request
                .extensions_mut()
                .insert(ConnectInfo(SocketAddr::new(peer_ip.into(), 0)));
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "{method} {path} answered without a session"
            );
            let body = body_json(response).await;
            assert_eq!(body["code"], "unauthenticated", "{method} {path}");
            closed += 1;
        }
        assert_eq!(closed, routes.len() - public);
    }

    /// The public routes answer without a session, and the login route never
    /// answers with `unauthenticated`.
    #[tokio::test]
    async fn the_public_routes_answer_without_a_session() {
        let (state, store, _directory) = state().await;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        let health = router
            .clone()
            .oneshot(request("GET", "/api/v1/healthz", None, None))
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK);
        let out = router
            .clone()
            .oneshot(request("POST", "/api/v1/auth/logout", None, None))
            .await
            .unwrap();
        assert_eq!(out.status(), StatusCode::OK);
        assert_eq!(body_json(out).await["revoked"], false);
        let attempt = login_call(&router, BOOTSTRAP_USERNAME, "wrong").await;
        assert_eq!(attempt.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(body_json(attempt).await["code"], "invalid_credentials");
    }

    #[tokio::test]
    async fn a_logout_revokes_the_session_and_clears_the_cookie() {
        let (state, store, _directory) = state().await;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        let response = login_call(&router, BOOTSTRAP_USERNAME, BOOTSTRAP_PASSWORD).await;
        let cookie = session_cookie_of(&response).expect("the login sets the session cookie");
        let out = router
            .clone()
            .oneshot(request(
                "POST",
                "/api/v1/auth/logout",
                None,
                Some(&format!("{SESSION_COOKIE}={cookie}")),
            ))
            .await
            .unwrap();
        assert_eq!(out.status(), StatusCode::OK);
        assert_eq!(body_json(out).await["revoked"], true);
        let after = router
            .clone()
            .oneshot(request(
                "GET",
                "/api/v1/auth/me",
                None,
                Some(&format!("{SESSION_COOKIE}={cookie}")),
            ))
            .await
            .unwrap();
        assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn revoking_a_named_session_takes_effect_on_the_next_request() {
        let (state, store, _directory) = state().await;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        let login = login_call(&router, BOOTSTRAP_USERNAME, BOOTSTRAP_PASSWORD).await;
        let raw_token = session_cookie_of(&login).expect("the login sets the session cookie");
        let token_hash = token::hash_session_token(&raw_token);
        let session = store
            .session_by_token_hash(&token_hash)
            .await
            .unwrap()
            .unwrap();
        store
            .revoke_session_audited(
                &session.id,
                Some(&session.account_id),
                Some("127.0.0.1"),
                eggui_control::now_ms(),
            )
            .await
            .unwrap();
        let response = router
            .clone()
            .oneshot(request(
                "GET",
                "/api/v1/auth/me",
                None,
                Some(&format!("{SESSION_COOKIE}={raw_token}")),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(body_json(response).await["code"], "unauthenticated");
    }

    #[tokio::test]
    async fn auth_sessions_report_role_permissions_without_secrets() {
        let (state, store, _directory) = state().await;
        bootstrap(&store).await.unwrap();
        let router = router(state);

        let admin_login = login_call(&router, BOOTSTRAP_USERNAME, BOOTSTRAP_PASSWORD).await;
        assert_eq!(admin_login.status(), StatusCode::OK);
        let admin_cookie =
            session_cookie_of(&admin_login).expect("the login sets the session cookie");
        let admin = store
            .account_by_username(BOOTSTRAP_USERNAME)
            .await
            .unwrap()
            .unwrap();
        let admin_permissions = store.permissions_for_account(&admin.id).await.unwrap();
        assert!(!admin_permissions.is_empty());
        let admin_body = body_json(admin_login).await;
        assert_eq!(
            admin_body["account"]["permissions"],
            serde_json::json!(admin_permissions)
        );

        let admin_me = router
            .clone()
            .oneshot(request(
                "GET",
                "/api/v1/auth/me",
                None,
                Some(&format!("{SESSION_COOKIE}={admin_cookie}")),
            ))
            .await
            .unwrap();
        assert_eq!(admin_me.status(), StatusCode::OK);
        assert_eq!(
            body_json(admin_me).await["account"]["permissions"],
            serde_json::json!(admin_permissions)
        );

        let created_at_ms = eggui_control::now_ms();
        let user_password = "test-user-password-123";
        let user = Account {
            id: "plain-user-id".into(),
            username: "plain-user".into(),
            display_name: "Plain User".into(),
            password_hash: password::hash_password(user_password).unwrap(),
            role: "user".into(),
            role_id: String::new(),
            state: "active".into(),
            data_root: String::new(),
            disabled_at_ms: None,
            must_change_password: false,
            created_at_ms,
            updated_at_ms: created_at_ms,
            last_login_at_ms: None,
        };
        store.insert_account(&user).await.unwrap();
        let user_login = login_call(&router, &user.username, user_password).await;
        assert_eq!(user_login.status(), StatusCode::OK);
        let user_cookie =
            session_cookie_of(&user_login).expect("the login sets the session cookie");
        let user_permissions = store.permissions_for_account(&user.id).await.unwrap();
        assert!(
            !user_permissions.is_empty(),
            "the builtin user keeps its content permissions"
        );
        assert!(user_permissions.iter().all(|permission| {
            !matches!(
                permission.as_str(),
                "server.read"
                    | "server.manage"
                    | "accounts.read"
                    | "accounts.write"
                    | "roles.read"
                    | "roles.write"
                    | "sessions.read"
                    | "sessions.revoke"
                    | "audit.read"
                    | "providers.global.read"
                    | "providers.global.write"
                    | "providers.global.use"
            )
        }));
        let user_body = body_json(user_login).await;
        assert_eq!(
            user_body["account"]["permissions"],
            serde_json::json!(user_permissions)
        );
        for secret in ["hash", "token", "key"] {
            assert!(
                user_body["account"]["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|value| {
                        !value
                            .as_str()
                            .unwrap()
                            .to_ascii_lowercase()
                            .contains(secret)
                    })
            );
            assert!(
                !user_body["account"]
                    .to_string()
                    .to_ascii_lowercase()
                    .contains(secret)
            );
        }

        let user_me = router
            .clone()
            .oneshot(request(
                "GET",
                "/api/v1/auth/me",
                None,
                Some(&format!("{SESSION_COOKIE}={user_cookie}")),
            ))
            .await
            .unwrap();
        assert_eq!(user_me.status(), StatusCode::OK);
        assert_eq!(
            body_json(user_me).await["account"]["permissions"],
            serde_json::json!(user_permissions)
        );
    }

    #[test]
    fn router_token_file_loading_enforces_private_permissions_and_rejects_malformed_files() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("router-token");
        let secret = "router-token-valid-secret";
        std::fs::write(&path, format!("  {secret}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for mode in [0o640, 0o604, 0o660, 0o620] {
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
                let error = load_router_token_file(&path).unwrap_err();
                assert!(error.contains("router_token_permissions"), "{error}");
                assert!(error.contains(&format!("{mode:04o}")), "{error}");
                assert!(
                    !error.contains(secret),
                    "the error must not leak the token: {error}"
                );
                match RouterTokenConfig::from_env_path(Some(path.to_str().unwrap())) {
                    RouterTokenConfig::Invalid(error) => {
                        assert!(error.contains("router_token_permissions"), "{error}");
                    }
                    _ => panic!("a non-private token file must be Invalid"),
                }
            }
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let token = load_router_token_file(&path).expect("a 0600 token file loads");
        assert_eq!(token.as_bytes(), secret.as_bytes());
        assert!(token.matches(secret.as_bytes()));
        assert!(!token.matches(b"router-token-valid-secre"));
        assert!(!token.matches(b"router-token-valid-secreT"));
        assert!(!format!("{token:?}").contains(secret));
        match RouterTokenConfig::from_env_path(Some(path.to_str().unwrap())) {
            RouterTokenConfig::Configured(configured) => {
                assert!(configured.matches(secret.as_bytes()));
            }
            _ => panic!("a valid 0600 file must be Configured"),
        }
        assert!(matches!(
            RouterTokenConfig::from_env_path(None),
            RouterTokenConfig::Unconfigured
        ));
        assert!(matches!(
            RouterTokenConfig::from_env_path(Some("   ")),
            RouterTokenConfig::Unconfigured
        ));

        for malformed in ["", " \n\t", "two tokens", "line-one\nline-two", "token-é"] {
            std::fs::write(&path, malformed).unwrap();
            let error = load_router_token_file(&path).unwrap_err();
            assert!(error.contains("router_token_invalid"), "{error}");
            assert!(!error.contains(secret));
            assert!(
                !error.contains("two tokens"),
                "the error must not include file content: {error}"
            );
        }
        let missing = directory.path().join("absent");
        let error = load_router_token_file(&missing).unwrap_err();
        assert!(error.contains("router_token_unreadable"), "{error}");
        let error = load_router_token_file(directory.path()).unwrap_err();
        assert!(error.contains("router_token_invalid"), "{error}");
    }

    #[tokio::test]
    async fn a_placement_generation_request_without_the_router_token_is_refused() {
        let secret = "router-trust-token-node-secret";
        let configured = RouterTokenConfig::Configured(Arc::new(
            RouterToken::from_text(secret).expect("test token is valid"),
        ));
        let (mut state, store, _directory) = state().await;
        state.router_token = configured;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        let login = login_call(&router, BOOTSTRAP_USERNAME, BOOTSTRAP_PASSWORD).await;
        let cookie = session_cookie_of(&login).expect("login sets the session cookie");
        let cookie_header = format!("{SESSION_COOKIE}={cookie}");

        // Missing token is refused before session authentication.
        let mut no_session = request("GET", "/api/v1/auth/me", None, None);
        no_session
            .headers_mut()
            .insert(PLACEMENT_GENERATION_HEADER, HeaderValue::from_static("1"));
        let refused_no_session = router.clone().oneshot(no_session).await.unwrap();
        assert_eq!(refused_no_session.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            body_json(refused_no_session).await["code"],
            "router_token_refused"
        );

        let mut missing = request("GET", "/api/v1/auth/me", None, Some(&cookie_header));
        missing
            .headers_mut()
            .insert(PLACEMENT_GENERATION_HEADER, HeaderValue::from_static("1"));
        let refused_missing = router.clone().oneshot(missing).await.unwrap();
        assert_eq!(refused_missing.status(), StatusCode::FORBIDDEN);
        let body = body_json(refused_missing).await;
        assert_eq!(body["code"], "router_token_refused");
        assert!(!body.to_string().contains(secret));

        let wrong_secret = "router-trust-token-wrong";
        let mut wrong = request("GET", "/api/v1/auth/me", None, Some(&cookie_header));
        wrong
            .headers_mut()
            .insert(PLACEMENT_GENERATION_HEADER, HeaderValue::from_static("1"));
        wrong
            .headers_mut()
            .insert(ROUTER_TOKEN_HEADER, HeaderValue::from_static(wrong_secret));
        let refused_wrong = router.clone().oneshot(wrong).await.unwrap();
        assert_eq!(refused_wrong.status(), StatusCode::FORBIDDEN);
        let body = body_json(refused_wrong).await;
        assert_eq!(body["code"], "router_token_refused");
        assert!(!body.to_string().contains(secret));
        assert!(!body.to_string().contains(wrong_secret));

        let mut valid = request("GET", "/api/v1/auth/me", None, Some(&cookie_header));
        valid
            .headers_mut()
            .insert(PLACEMENT_GENERATION_HEADER, HeaderValue::from_static("1"));
        valid
            .headers_mut()
            .insert(ROUTER_TOKEN_HEADER, HeaderValue::from_static(secret));
        let accepted = router.clone().oneshot(valid).await.unwrap();
        assert_eq!(accepted.status(), StatusCode::OK);
        let accepted_body = body_json(accepted).await;
        assert!(!accepted_body.to_string().contains(secret));

        // A direct request without a placement generation does not need the
        // router token.
        let direct = router
            .clone()
            .oneshot(request(
                "GET",
                "/api/v1/auth/me",
                None,
                Some(&cookie_header),
            ))
            .await
            .unwrap();
        assert_eq!(direct.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn an_unconfigured_node_keeps_existing_admission_for_placement_generation_requests() {
        let (mut state, store, _directory) = state().await;
        state.router_token = RouterTokenConfig::Unconfigured;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        let login = login_call(&router, BOOTSTRAP_USERNAME, BOOTSTRAP_PASSWORD).await;
        let cookie = session_cookie_of(&login).expect("login sets the session cookie");
        let mut req = request(
            "GET",
            "/api/v1/auth/me",
            None,
            Some(&format!("{SESSION_COOKIE}={cookie}")),
        );
        req.headers_mut()
            .insert(PLACEMENT_GENERATION_HEADER, HeaderValue::from_static("1"));
        let response = router.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_node_with_an_unusable_router_token_file_refuses_placement_generation_requests() {
        let directory = tempfile::tempdir().unwrap();
        let token_path = directory.path().join("router-token");
        let secret = "router-token-nonprivate-secret";
        std::fs::write(&token_path, format!("{secret}\n")).unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&token_path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        let config = RouterTokenConfig::from_env_path(Some(token_path.to_str().unwrap()));
        assert!(matches!(config, RouterTokenConfig::Invalid(_)));
        let (mut state, store, _directory) = state().await;
        state.router_token = config;
        bootstrap(&store).await.unwrap();
        let router = router(state);
        let login = login_call(&router, BOOTSTRAP_USERNAME, BOOTSTRAP_PASSWORD).await;
        let cookie = session_cookie_of(&login).expect("login sets the session cookie");
        let mut req = request(
            "GET",
            "/api/v1/auth/me",
            None,
            Some(&format!("{SESSION_COOKIE}={cookie}")),
        );
        req.headers_mut()
            .insert(PLACEMENT_GENERATION_HEADER, HeaderValue::from_static("1"));
        req.headers_mut()
            .insert(ROUTER_TOKEN_HEADER, HeaderValue::from_static(secret));
        let response = router.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = body_json(response).await;
        assert_eq!(body["code"], "router_token_unavailable");
        assert!(!body.to_string().contains(secret));
    }
}
