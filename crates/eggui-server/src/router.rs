//! H012: the stateless router that fronts several content nodes.
//!
//! ADR-0045 decides that the router reads no content. It resolves the
//! session against the shared control plane, reads the placement of the
//! account the session names, and forwards the request to the node that owns
//! that account. It never opens an account database and never reads an
//! attachment.
//!
//! The router holds no content state, so a second router may run beside it
//! and a router crash is invisible to the content nodes.

use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Response},
    routing::get,
};
use eggui_control::{AccountPlacement, ControlStore, DEFAULT_SESSION_IDLE_MS, Node};
use serde_json::{Value, json};

/// How long a placement lookup stays cached on the router.
///
/// The placement cache is short by design: a move has to become visible
/// quickly, and the cost of a miss is one control-plane read.
pub const PLACEMENT_CACHE_TTL_MS: i64 = 2_000;

/// How long a node may stay silent before the router treats it as gone.
///
/// The plan's heartbeat is fifteen seconds, so three missed beats is a node
/// that is not coming back on its own.
pub const NODE_HEARTBEAT_GRACE_MS: i64 = 60_000;

/// Why a request could not be routed to the node that owns the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutingRefusal {
    /// Neither a session nor a username named an account.
    NoAccount,
    /// The account has no placement row, so no node owns it.
    NoPlacement,
    /// The account is moving between nodes.
    Moving,
    /// The node that owns the account is unreachable.
    Unreachable,
    /// The node that owns the account has no capacity left.
    NodeFull,
    /// The placement names a node the control plane does not know.
    UnknownNode,
}

impl RoutingRefusal {
    /// The named error code the response carries.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoAccount => "no_account",
            Self::NoPlacement => "account_unavailable",
            Self::Moving => "account_moving",
            Self::Unreachable => "account_unavailable",
            Self::NodeFull => "node_full",
            Self::UnknownNode => "account_unavailable",
        }
    }

    /// The status the refusal answers with.
    pub fn status(&self) -> StatusCode {
        match self {
            Self::NoAccount => StatusCode::UNAUTHORIZED,
            Self::Moving
            | Self::Unreachable
            | Self::NodeFull
            | Self::NoPlacement
            | Self::UnknownNode => StatusCode::SERVICE_UNAVAILABLE,
        }
    }

    /// The retry hint, when waiting is the right answer.
    pub fn retry_after_seconds(&self) -> Option<u64> {
        match self {
            Self::Moving => Some(5),
            _ => None,
        }
    }
}

/// Everything the router needs to route a request.
///
/// The router holds the shared control plane and nothing else: no account
/// database, no attachment directory and no per-account runtime.
#[derive(Clone)]
pub struct RouterState {
    /// The shared control plane. The router reads sessions and placement
    /// from it and writes nothing.
    pub control: Arc<ControlStore>,
    /// The node-local session cache, so a request does not read the control
    /// database on every hop.
    pub sessions: Arc<crate::session_cache::SessionCache>,
    /// The public authority the router answers on.
    pub hosting_config: Arc<crate::hosting::PublicConfig>,
    /// The Host and Origin sets the router admits.
    pub host_allowlist: Arc<crate::hosting::HostOriginAllowlist>,
    /// The installation's shared budgets.
    pub shared_limits: Arc<crate::rate_limit::SharedLimits>,
    /// How long a placement lookup is cached.
    pub placement_ttl_ms: i64,
    /// How long a node may stay silent before it is treated as gone.
    pub heartbeat_grace_ms: i64,
}

impl RouterState {
    /// Build the router state with the plan's defaults.
    pub fn new(
        control: Arc<ControlStore>,
        sessions: Arc<crate::session_cache::SessionCache>,
        hosting_config: Arc<crate::hosting::PublicConfig>,
        host_allowlist: Arc<crate::hosting::HostOriginAllowlist>,
        shared_limits: Arc<crate::rate_limit::SharedLimits>,
    ) -> Self {
        Self {
            control,
            sessions,
            hosting_config,
            host_allowlist,
            shared_limits,
            placement_ttl_ms: PLACEMENT_CACHE_TTL_MS,
            heartbeat_grace_ms: NODE_HEARTBEAT_GRACE_MS,
        }
    }
}

const LOGIN_BODY_LIMIT: usize = 64 * 1024;
const PLACEMENT_CACHE_CAPACITY: usize = 4_096;
const ROUTER_HOP_HEADERS: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "trailers",
    "transfer-encoding",
    "upgrade",
];

struct RouterInner {
    state: RouterState,
    client: reqwest::Client,
    placements: Mutex<HashMap<String, (AccountPlacement, i64)>>,
}

impl RouterInner {
    fn lock_placements(&self) -> MutexGuard<'_, HashMap<String, (AccountPlacement, i64)>> {
        self.placements
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn placement_for(
        &self,
        account_id: &str,
    ) -> Result<Option<AccountPlacement>, eggui_control::ControlError> {
        let now = eggui_control::now_ms();
        {
            let mut placements = self.lock_placements();
            placements.retain(|_, (_, fetched_at)| {
                now.saturating_sub(*fetched_at) < self.state.placement_ttl_ms
            });
            if let Some((placement, fetched_at)) = placements.get(account_id)
                && now.saturating_sub(*fetched_at) < self.state.placement_ttl_ms
            {
                return Ok(Some(placement.clone()));
            }
            placements.remove(account_id);
        }

        let placement = self.state.control.placement_for(account_id).await?;
        if let Some(placement) = placement.as_ref()
            && self.state.placement_ttl_ms > 0
        {
            let fetched_at = eggui_control::now_ms();
            let mut placements = self.lock_placements();
            placements.retain(|_, (_, cached_at)| {
                fetched_at.saturating_sub(*cached_at) < self.state.placement_ttl_ms
            });
            if !placements.contains_key(account_id)
                && placements.len() >= PLACEMENT_CACHE_CAPACITY
                && let Some(oldest) = placements
                    .iter()
                    .min_by_key(|(_, (_, cached_at))| *cached_at)
                    .map(|(key, _)| key.clone())
            {
                placements.remove(&oldest);
            }
            placements.insert(account_id.to_owned(), (placement.clone(), fetched_at));
        }
        Ok(placement)
    }
}

/// Build the router application.
///
/// The router serves the health and readiness routes itself and forwards
/// everything else to the node that owns the request's account.
pub fn router(state: RouterState) -> Router {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("the router HTTP client configuration is valid");
    let inner = Arc::new(RouterInner {
        state,
        client,
        placements: Mutex::new(HashMap::new()),
    });

    Router::new()
        .route("/api/v1/healthz", get(health))
        .route("/api/v1/readyz", get(readiness))
        .fallback(proxy_request)
        .layer(from_fn_with_state(inner.clone(), host_origin_guard))
        .with_state(inner)
}

async fn health() -> Json<Value> {
    Json(json!({"status": "ok", "role": "router"}))
}

async fn readiness(State(inner): State<Arc<RouterInner>>) -> Response {
    let nodes = match inner.state.control.list_nodes().await {
        Ok(nodes) => nodes,
        Err(_) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "status": "unready",
                    "role": "router",
                    "nodes": [],
                })),
            )
                .into_response();
        }
    };
    let now = eggui_control::now_ms();
    let mut any_reachable = false;
    let nodes: Vec<Value> = nodes
        .into_iter()
        .map(|node| {
            let heartbeat_age_ms = now.saturating_sub(node.heartbeat_at_ms).max(0);
            let reachable =
                node.state != "unreachable" && heartbeat_age_ms <= inner.state.heartbeat_grace_ms;
            any_reachable |= reachable;
            json!({
                "node_id": node.node_id,
                "state": node.state,
                "reachable": reachable,
                "heartbeat_age_ms": heartbeat_age_ms,
                "open_runtimes": node.open_runtimes,
                "capacity_runtimes": node.capacity_runtimes,
                "active_streams": node.active_streams,
                "capacity_streams": node.capacity_streams,
            })
        })
        .collect();
    let status = if any_reachable { "ready" } else { "unready" };
    let http_status = if any_reachable {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        http_status,
        Json(json!({"status": status, "role": "router", "nodes": nodes})),
    )
        .into_response()
}

async fn proxy_request(
    State(inner): State<Arc<RouterInner>>,
    peer: crate::auth::PeerAddr,
    mut request: Request,
) -> Response {
    let account_id = match resolve_account(&inner, &mut request).await {
        Ok(Some(account_id)) => account_id,
        Ok(None) => {
            return refusal_response(
                RoutingRefusal::NoAccount,
                "A valid session or login account is required.",
            );
        }
        Err(response) => return response,
    };

    if let Some(address) = peer.0.map(|address| address.ip())
        && let Err(refusal) = inner
            .state
            .shared_limits
            .check_address_request(address)
            .await
    {
        return rate_limited_response(refusal.retry_after_seconds);
    }
    if let Err(refusal) = inner
        .state
        .shared_limits
        .check_account_request(&account_id)
        .await
    {
        return rate_limited_response(refusal.retry_after_seconds);
    }

    let placement = match inner.placement_for(&account_id).await {
        Ok(Some(placement)) => placement,
        Ok(None) => {
            return refusal_response(
                RoutingRefusal::NoPlacement,
                "This account does not have an available content node.",
            );
        }
        Err(_) => {
            return refusal_response(
                RoutingRefusal::Unreachable,
                "The routing control plane is temporarily unavailable.",
            );
        }
    };
    if placement.state == "moving" {
        return refusal_response(
            RoutingRefusal::Moving,
            "This account is moving; retry the request shortly.",
        );
    }
    if placement.state == "unreachable" {
        return refusal_response(
            RoutingRefusal::Unreachable,
            "This account's content node is unavailable.",
        );
    }
    if placement.state != "ready" {
        return refusal_response(
            RoutingRefusal::Unreachable,
            "This account's placement is unavailable.",
        );
    }

    let node = match inner.state.control.node_by_id(&placement.node_id).await {
        Ok(Some(node)) => node,
        Ok(None) => {
            return refusal_response(
                RoutingRefusal::UnknownNode,
                "This account's content node is not registered.",
            );
        }
        Err(_) => {
            return refusal_response(
                RoutingRefusal::Unreachable,
                "The routing control plane is temporarily unavailable.",
            );
        }
    };
    let heartbeat_age_ms = eggui_control::now_ms().saturating_sub(node.heartbeat_at_ms);
    if node.state == "unreachable" || heartbeat_age_ms > inner.state.heartbeat_grace_ms {
        return refusal_response(
            RoutingRefusal::Unreachable,
            "This account's content node is unavailable.",
        );
    }
    if (node.capacity_runtimes > 0 && node.open_runtimes >= node.capacity_runtimes)
        || (node.capacity_streams > 0 && node.active_streams >= node.capacity_streams)
    {
        return refusal_response(
            RoutingRefusal::NodeFull,
            "This account's content node is at capacity.",
        );
    }

    forward_request(&inner, request, &placement, &node).await
}

async fn resolve_account(
    inner: &RouterInner,
    request: &mut Request,
) -> Result<Option<String>, Response> {
    if let Some(raw_token) = crate::auth::read_session_token(request.headers()) {
        let token_hash = eggui_control::token::hash_session_token(&raw_token);
        match inner.state.sessions.lookup(&token_hash).await {
            Ok(Some(session)) => {
                let now = eggui_control::now_ms();
                let session_valid = session.revoked_at_ms.is_none()
                    && session.expires_at_ms > now
                    && now.saturating_sub(session.last_seen_at_ms) <= DEFAULT_SESSION_IDLE_MS;
                if session_valid {
                    return Ok(Some(session.account_id));
                }
            }
            Ok(None) => {}
            Err(_) => {
                return Err(refusal_response(
                    RoutingRefusal::Unreachable,
                    "The session control plane is temporarily unavailable.",
                ));
            }
        }
    }

    if request.uri().path() == "/api/v1/auth/login" {
        let body = std::mem::replace(request.body_mut(), Body::empty());
        let body = match to_bytes(body, LOGIN_BODY_LIMIT).await {
            Ok(body) => body,
            Err(_) => {
                return Err(json_error_response(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "request_too_large",
                    "The login request body exceeds 64 KiB.",
                ));
            }
        };
        let parsed: Value = match serde_json::from_slice(&body) {
            Ok(parsed) => parsed,
            Err(_) => {
                return Err(json_error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid_login_request",
                    "The login request must contain valid JSON.",
                ));
            }
        };
        let Some(username) = parsed.get("username").and_then(Value::as_str) else {
            return Ok(None);
        };
        *request.body_mut() = Body::from(body);
        return match inner.state.control.account_by_username(username).await {
            Ok(Some(account)) => Ok(Some(account.id)),
            Ok(None) => Ok(None),
            Err(_) => Err(refusal_response(
                RoutingRefusal::Unreachable,
                "The account control plane is temporarily unavailable.",
            )),
        };
    }

    Ok(None)
}

async fn forward_request(
    inner: &RouterInner,
    request: Request,
    placement: &AccountPlacement,
    node: &Node,
) -> Response {
    let (parts, body) = request.into_parts();
    let path_and_query = parts
        .uri
        .path_and_query()
        .map(|path_and_query| path_and_query.as_str())
        .unwrap_or("/");
    let upstream_url = format!("{}{}", node.endpoint.trim_end_matches('/'), path_and_query);
    let request_hop_headers = connection_tokens(&parts.headers);
    let mut headers = HeaderMap::new();
    for (name, value) in &parts.headers {
        if name == header::HOST || is_hop_header(name, &request_hop_headers) {
            continue;
        }
        headers.append(name.clone(), value.clone());
    }
    let generation = match HeaderValue::from_str(&placement.generation.to_string()) {
        Ok(value) => value,
        Err(_) => return bad_gateway_response(),
    };
    let node_id = match HeaderValue::from_str(&node.node_id) {
        Ok(value) => value,
        Err(_) => return bad_gateway_response(),
    };
    headers.insert("x-eggui-placement-generation", generation);
    headers.insert("x-eggui-node-id", node_id);

    let body = reqwest::Body::wrap_stream(body.into_data_stream());
    let upstream = match inner
        .client
        .request(parts.method, &upstream_url)
        .headers(headers)
        .body(body)
        .send()
        .await
    {
        Ok(upstream) => upstream,
        Err(_) => {
            return refusal_response(
                RoutingRefusal::Unreachable,
                "The owning content node could not be reached.",
            );
        }
    };

    let status =
        StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let response_headers = upstream.headers().clone();
    let response_hop_headers = connection_tokens(&response_headers);
    let stream = upstream.bytes_stream();
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = status;
    for (name, value) in &response_headers {
        if name == header::CONTENT_LENGTH
            || name == header::TRANSFER_ENCODING
            || is_hop_header(name, &response_hop_headers)
        {
            continue;
        }
        response.headers_mut().append(name.clone(), value.clone());
    }
    response
}

fn connection_tokens(headers: &HeaderMap) -> HashSet<HeaderName> {
    headers
        .get_all(header::CONNECTION)
        .iter()
        .flat_map(|value| value.as_bytes().split(|byte| *byte == b','))
        .filter_map(|token| HeaderName::from_bytes(trim_ascii(token)).ok())
        .collect()
}

fn trim_ascii(mut value: &[u8]) -> &[u8] {
    while value.first().is_some_and(u8::is_ascii_whitespace) {
        value = &value[1..];
    }
    while value.last().is_some_and(u8::is_ascii_whitespace) {
        value = &value[..value.len() - 1];
    }
    value
}

fn is_hop_header(name: &HeaderName, connection_tokens: &HashSet<HeaderName>) -> bool {
    connection_tokens.contains(name)
        || ROUTER_HOP_HEADERS
            .iter()
            .any(|header| name.as_str() == *header)
}

fn refusal_response(refusal: RoutingRefusal, message: &str) -> Response {
    let mut response = json_error_response(refusal.status(), refusal.code(), message);
    if let Some(seconds) = refusal.retry_after_seconds()
        && let Ok(value) = HeaderValue::from_str(&seconds.to_string())
    {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

fn rate_limited_response(retry_after_seconds: u64) -> Response {
    let mut response = json_error_response(
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
        "The request budget for this address or account is exhausted.",
    );
    if let Ok(value) = HeaderValue::from_str(&retry_after_seconds.to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

fn json_error_response(status: StatusCode, code: &str, message: &str) -> Response {
    let mut response = (
        status,
        Json(json!({"error": {"code": code, "message": message}})),
    )
        .into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}

fn bad_gateway_response() -> Response {
    json_error_response(
        StatusCode::BAD_GATEWAY,
        "upstream_error",
        "The owning content node returned an invalid response.",
    )
}

/// The router's admission layer.
///
/// The router is the public authority, so it applies the same Host and
/// Origin rules the node applies. The node checks them again, but a request
/// that reached the wrong authority must not leave the router at all.
async fn host_origin_guard(
    State(inner): State<Arc<RouterInner>>,
    peer: crate::auth::PeerAddr,
    request: Request,
    next: Next,
) -> Response {
    let peer_address = peer
        .0
        .unwrap_or_else(|| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0));
    let effective = crate::hosting::effective_request(
        peer_address,
        request.headers(),
        &inner.state.hosting_config,
    );
    if !inner.state.host_allowlist.is_host_allowed(&effective.host) {
        return json_error_response(
            StatusCode::MISDIRECTED_REQUEST,
            "invalid_host",
            "Request host is not in the configured Host allowlist.",
        );
    }
    let safe_method = matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );
    let origin_ok = match request.headers().get(header::ORIGIN) {
        Some(origin) => origin
            .to_str()
            .ok()
            .is_some_and(|origin| inner.state.host_allowlist.is_origin_allowed(origin)),
        None => safe_method,
    };
    if !origin_ok {
        return json_error_response(
            StatusCode::FORBIDDEN,
            "invalid_origin",
            "Request Origin is not in the configured origin allowlist.",
        );
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{convert::Infallible, net::SocketAddr};

    use axum::{
        body::Bytes,
        extract::State,
        http::{Method, Request},
        response::IntoResponse,
    };
    use futures_util::StreamExt;
    use futures_util::stream;
    use tokio::{
        net::TcpListener,
        sync::{mpsc, oneshot},
    };
    use tower::ServiceExt;

    struct TestContext {
        app: Router,
        control: Arc<ControlStore>,
        directory: tempfile::TempDir,
    }

    #[derive(Debug)]
    struct CapturedRequest {
        method: Method,
        path_and_query: String,
        generation: Option<String>,
        node_id: Option<String>,
        body: Vec<u8>,
    }

    /// The Origin the router's test allowlist admits.
    ///
    /// The test bind is a loopback address, so the allowlist admits its
    /// http origin.
    const TEST_ORIGIN: &str = "http://127.0.0.1:0";

    async fn context() -> TestContext {
        let directory = tempfile::tempdir().expect("create temporary data directory");
        let control = Arc::new(
            ControlStore::open(directory.path().join("control.sqlite3"))
                .await
                .expect("open control store"),
        );
        let config = Arc::new(crate::hosting::PublicConfig {
            bind: "127.0.0.1:0".parse::<SocketAddr>().unwrap(),
            public_url: None,
            trust_proxy: None,
        });
        let allowlist = Arc::new(
            crate::hosting::HostOriginAllowlist::from_config(&config)
                .expect("build local host allowlist"),
        );
        let shared_limits = Arc::new(crate::rate_limit::SharedLimits::new(
            control.as_ref().clone(),
            "router-test",
            crate::rate_limit::RateLimiter::new(),
        ));
        let sessions = Arc::new(crate::session_cache::SessionCache::new(control.clone()));
        let mut state =
            RouterState::new(control.clone(), sessions, config, allowlist, shared_limits);
        state.heartbeat_grace_ms = 60_000;
        TestContext {
            app: router(state),
            control,
            directory,
        }
    }

    async fn add_account(control: &ControlStore, account_id: &str, username: &str) {
        let now = eggui_control::now_ms();
        control
            .insert_account(&eggui_control::Account {
                id: account_id.into(),
                username: username.into(),
                display_name: username.into(),
                password_hash: "unused-test-hash".into(),
                role: "admin".into(),
                role_id: "admin".into(),
                state: "active".into(),
                data_root: String::new(),
                disabled_at_ms: None,
                must_change_password: false,
                created_at_ms: now,
                updated_at_ms: now,
                last_login_at_ms: None,
            })
            .await
            .expect("insert test account");
    }

    async fn add_session(control: &ControlStore, account_id: &str, token: &str) {
        let now = eggui_control::now_ms();
        control
            .insert_session(&eggui_control::Session {
                id: format!("session-{account_id}"),
                account_id: account_id.into(),
                token_hash: eggui_control::token::hash_session_token(token),
                created_at_ms: now,
                last_seen_at_ms: now,
                expires_at_ms: now + 60 * 60 * 1_000,
                revoked_at_ms: None,
                user_agent: None,
                source_addr: None,
            })
            .await
            .expect("insert test session");
    }

    #[allow(clippy::too_many_arguments)]
    async fn add_node(
        control: &ControlStore,
        node_id: &str,
        endpoint: String,
        heartbeat_at_ms: i64,
        capacity_runtimes: i64,
        open_runtimes: i64,
        capacity_streams: i64,
        active_streams: i64,
    ) {
        control
            .register_node(&Node {
                node_id: node_id.into(),
                endpoint,
                node_role: "content".into(),
                generation: 1,
                capacity_runtimes,
                capacity_streams,
                open_runtimes,
                active_streams,
                state: "ready".into(),
                heartbeat_at_ms,
                release: "test".into(),
            })
            .await
            .expect("register test node");
    }

    async fn place(control: &ControlStore, account_id: &str, node_id: &str) {
        control
            .place_account(account_id, node_id, None, eggui_control::now_ms())
            .await
            .expect("place test account");
    }

    async fn start_fake_node(app: Router) -> String {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind fake node");
        let address = listener.local_addr().expect("get fake node address");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{address}")
    }

    fn request(method: Method, uri: &str, token: Option<&str>, body: Body) -> Request<Body> {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            builder = builder.header(
                header::COOKIE,
                format!("{}={token}", crate::auth::SESSION_COOKIE),
            );
        }
        // H012: the router applies the same Origin admission the node
        // applies, so a state-changing request carries an allowed Origin.
        builder = builder.header(header::ORIGIN, TEST_ORIGIN);
        builder.body(body).expect("build test request")
    }

    async fn capture_request(
        State(captured): State<mpsc::UnboundedSender<CapturedRequest>>,
        request: Request<Body>,
    ) -> Response {
        let method = request.method().clone();
        let path_and_query = request
            .uri()
            .path_and_query()
            .map(|value| value.as_str().to_owned())
            .unwrap_or_else(|| "/".into());
        let generation = request
            .headers()
            .get("x-eggui-placement-generation")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let node_id = request
            .headers()
            .get("x-eggui-node-id")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = to_bytes(request.into_body(), LOGIN_BODY_LIMIT)
            .await
            .expect("read fake-node request body")
            .to_vec();
        let _ = captured.send(CapturedRequest {
            method,
            path_and_query,
            generation,
            node_id,
            body,
        });
        (StatusCode::OK, "fake node").into_response()
    }

    fn fake_capture_app() -> (Router, mpsc::UnboundedReceiver<CapturedRequest>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (
            Router::new().fallback(capture_request).with_state(sender),
            receiver,
        )
    }

    async fn response_json(response: Response) -> Value {
        let body = to_bytes(response.into_body(), LOGIN_BODY_LIMIT)
            .await
            .expect("read response body");
        serde_json::from_slice(&body).expect("decode response JSON")
    }

    #[tokio::test]
    async fn protected_path_without_a_session_is_unauthorized() {
        let context = context().await;
        let response = context
            .app
            .oneshot(request(Method::GET, "/api/v1/auth/me", None, Body::empty()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response_json(response).await["error"]["code"], "no_account");
    }

    #[tokio::test]
    async fn a_session_routes_to_its_owning_node_with_generation() {
        let context = context().await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        let (fake, mut captured) = fake_capture_app();
        let endpoint = start_fake_node(fake).await;
        add_node(
            &context.control,
            "node-a",
            endpoint,
            eggui_control::now_ms(),
            8,
            0,
            8,
            0,
        )
        .await;
        place(&context.control, "account-a", "node-a").await;

        let response = context
            .app
            .oneshot(request(
                Method::GET,
                "/api/v1/conversations?limit=10",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let received = captured.recv().await.expect("fake node received request");
        assert_eq!(received.method, Method::GET);
        assert_eq!(received.path_and_query, "/api/v1/conversations?limit=10");
        assert_eq!(received.generation.as_deref(), Some("1"));
        assert_eq!(received.node_id.as_deref(), Some("node-a"));
        assert!(!context.directory.path().join("accounts").exists());
    }

    #[tokio::test]
    async fn moving_placement_is_refused_with_retry_after() {
        let context = context().await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        add_node(
            &context.control,
            "node-a",
            "http://127.0.0.1:9".into(),
            eggui_control::now_ms(),
            8,
            0,
            8,
            0,
        )
        .await;
        place(&context.control, "account-a", "node-a").await;
        context
            .control
            .set_placement_state("account-a", "moving", eggui_control::now_ms())
            .await
            .unwrap();

        let response = context
            .app
            .oneshot(request(
                Method::GET,
                "/api/v1/conversations",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()[header::RETRY_AFTER], "5");
        assert_eq!(
            response_json(response).await["error"]["code"],
            "account_moving"
        );
    }

    #[tokio::test]
    async fn stale_node_heartbeat_is_unavailable() {
        let context = context().await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        add_node(
            &context.control,
            "node-a",
            "http://127.0.0.1:9".into(),
            eggui_control::now_ms() - 60_001,
            8,
            0,
            8,
            0,
        )
        .await;
        place(&context.control, "account-a", "node-a").await;

        let response = context
            .app
            .oneshot(request(
                Method::GET,
                "/api/v1/conversations",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response_json(response).await["error"]["code"],
            "account_unavailable"
        );
    }

    #[tokio::test]
    async fn a_node_at_capacity_is_refused() {
        let context = context().await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        add_node(
            &context.control,
            "node-a",
            "http://127.0.0.1:9".into(),
            eggui_control::now_ms(),
            1,
            1,
            0,
            0,
        )
        .await;
        place(&context.control, "account-a", "node-a").await;

        let response = context
            .app
            .oneshot(request(
                Method::GET,
                "/api/v1/conversations",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response_json(response).await["error"]["code"], "node_full");
    }

    #[tokio::test]
    async fn an_account_without_a_placement_is_unavailable() {
        let context = context().await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;

        let response = context
            .app
            .oneshot(request(
                Method::GET,
                "/api/v1/conversations",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response_json(response).await["error"]["code"],
            "account_unavailable"
        );
    }

    #[tokio::test]
    async fn login_username_resolves_and_routes_to_the_account_node() {
        let context = context().await;
        add_account(&context.control, "account-a", "alice").await;
        let (fake, mut captured) = fake_capture_app();
        let endpoint = start_fake_node(fake).await;
        add_node(
            &context.control,
            "node-a",
            endpoint,
            eggui_control::now_ms(),
            8,
            0,
            8,
            0,
        )
        .await;
        place(&context.control, "account-a", "node-a").await;

        let login_body = br#"{"username":"alice","password":"not-checked-by-router"}"#;
        let response = context
            .app
            .oneshot(request(
                Method::POST,
                "/api/v1/auth/login",
                None,
                Body::from(login_body.as_slice()),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let received = captured.recv().await.expect("fake node received login");
        assert_eq!(received.path_and_query, "/api/v1/auth/login");
        assert_eq!(received.node_id.as_deref(), Some("node-a"));
        assert_eq!(received.body, login_body);
    }

    struct StreamNodeState {
        release_second: tokio::sync::Mutex<Option<oneshot::Receiver<()>>>,
        second_produced: mpsc::UnboundedSender<()>,
    }

    async fn streaming_node(State(state): State<Arc<StreamNodeState>>) -> Response {
        let stream_state = state.clone();
        let body = stream::unfold(0, move |step| {
            let state = stream_state.clone();
            async move {
                match step {
                    0 => Some((Ok::<Bytes, Infallible>(Bytes::from_static(b"first")), 1)),
                    1 => {
                        if let Some(release) = state.release_second.lock().await.take() {
                            let _ = release.await;
                        }
                        let _ = state.second_produced.send(());
                        Some((Ok(Bytes::from_static(b"second")), 2))
                    }
                    _ => None,
                }
            }
        });
        (StatusCode::OK, Body::from_stream(body)).into_response()
    }

    #[tokio::test]
    async fn response_chunks_reach_the_client_before_the_next_is_produced() {
        let context = context().await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        let (release_tx, release_rx) = oneshot::channel();
        let (second_tx, mut second_rx) = mpsc::unbounded_channel();
        let fake = Router::new()
            .fallback(streaming_node)
            .with_state(Arc::new(StreamNodeState {
                release_second: tokio::sync::Mutex::new(Some(release_rx)),
                second_produced: second_tx,
            }));
        let endpoint = start_fake_node(fake).await;
        add_node(
            &context.control,
            "node-a",
            endpoint,
            eggui_control::now_ms(),
            8,
            0,
            8,
            0,
        )
        .await;
        place(&context.control, "account-a", "node-a").await;

        let response = context
            .app
            .oneshot(request(
                Method::GET,
                "/api/v1/events",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let mut stream = response.into_body().into_data_stream();
        let first = tokio::time::timeout(Duration::from_secs(2), stream.next())
            .await
            .expect("first response chunk arrives while second is gated")
            .expect("first response chunk exists")
            .expect("first response chunk is valid");
        assert_eq!(first.as_ref(), b"first");
        assert!(second_rx.try_recv().is_err(), "second chunk is still gated");

        release_tx.send(()).expect("release second response chunk");
        let second = tokio::time::timeout(Duration::from_secs(2), stream.next())
            .await
            .expect("second response chunk arrives after release")
            .expect("second response chunk exists")
            .expect("second response chunk is valid");
        assert_eq!(second.as_ref(), b"second");
        second_rx
            .recv()
            .await
            .expect("fake node produced second chunk");
    }

    #[tokio::test]
    async fn health_and_readiness_report_router_and_node_status() {
        let context = context().await;
        add_node(
            &context.control,
            "node-a",
            "http://127.0.0.1:9".into(),
            eggui_control::now_ms(),
            4,
            1,
            5,
            2,
        )
        .await;
        let health = context
            .app
            .clone()
            .oneshot(request(Method::GET, "/api/v1/healthz", None, Body::empty()))
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK);
        assert_eq!(response_json(health).await["role"], "router");
        let ready = context
            .app
            .oneshot(request(Method::GET, "/api/v1/readyz", None, Body::empty()))
            .await
            .unwrap();
        assert_eq!(ready.status(), StatusCode::OK);
        let body = response_json(ready).await;
        assert_eq!(body["status"], "ready");
        assert_eq!(body["nodes"][0]["node_id"], "node-a");
        assert_eq!(body["nodes"][0]["reachable"], true);
        assert_eq!(body["nodes"][0]["capacity_streams"], 5);
    }
}
