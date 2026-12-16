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
            Self::UnknownNode => "account_unavailable",
        }
    }

    /// The status the refusal answers with.
    pub fn status(&self) -> StatusCode {
        match self {
            Self::NoAccount => StatusCode::UNAUTHORIZED,
            Self::Moving | Self::Unreachable | Self::NoPlacement | Self::UnknownNode => {
                StatusCode::SERVICE_UNAVAILABLE
            }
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
    /// H012/H021: the shared router trust token sent on forwarded requests.
    ///
    /// `Unconfigured` forwards no token (existing deployments);
    /// `Configured` adds `x-eggui-router-token`; `Invalid` refuses forwarding
    /// with `router_token_unavailable` instead of silently dropping the token.
    pub router_token: crate::auth::RouterTokenConfig,
    /// The app-shell CSP computed from the same plugin, widget and preview
    /// configuration the node uses. Router static responses and node static
    /// responses therefore share one policy for the same startup configuration.
    pub csp: Arc<str>,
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
            router_token: crate::auth::RouterTokenConfig::from_env(),
            csp: crate::plugins::BASE_APP_CSP.into(),
            placement_ttl_ms: PLACEMENT_CACHE_TTL_MS,
            heartbeat_grace_ms: NODE_HEARTBEAT_GRACE_MS,
        }
    }

    /// Supply the startup-computed app CSP (plugin/widget/preview origins).
    pub fn with_csp(mut self, csp: impl Into<Arc<str>>) -> Self {
        self.csp = csp.into();
        self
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

#[derive(Clone)]
struct CachedRoute {
    placement: AccountPlacement,
    node: Option<Node>,
    fetched_at_ms: i64,
}

struct RouterInner {
    state: RouterState,
    client: reqwest::Client,
    placements: Mutex<HashMap<String, CachedRoute>>,
}

impl RouterInner {
    fn lock_placements(&self) -> MutexGuard<'_, HashMap<String, CachedRoute>> {
        self.placements
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Resolve placement and its node together, sharing the existing short
    /// placement TTL. Heartbeat age is still checked by each caller.
    async fn route_for(
        &self,
        account_id: &str,
    ) -> Result<Option<(AccountPlacement, Option<Node>)>, eggui_control::ControlError> {
        let now = eggui_control::now_ms();
        {
            let mut placements = self.lock_placements();
            placements.retain(|_, cached| {
                now.saturating_sub(cached.fetched_at_ms) < self.state.placement_ttl_ms
            });
            if let Some(cached) = placements.get(account_id)
                && now.saturating_sub(cached.fetched_at_ms) < self.state.placement_ttl_ms
            {
                return Ok(Some((cached.placement.clone(), cached.node.clone())));
            }
            placements.remove(account_id);
        }

        let Some(placement) = self.state.control.placement_for(account_id).await? else {
            return Ok(None);
        };
        let node = if placement.state == "ready" {
            self.state.control.node_by_id(&placement.node_id).await?
        } else {
            None
        };
        if self.state.placement_ttl_ms > 0 {
            let fetched_at_ms = eggui_control::now_ms();
            let mut placements = self.lock_placements();
            placements.retain(|_, cached| {
                fetched_at_ms.saturating_sub(cached.fetched_at_ms) < self.state.placement_ttl_ms
            });
            if !placements.contains_key(account_id)
                && placements.len() >= PLACEMENT_CACHE_CAPACITY
                && let Some(oldest) = placements
                    .iter()
                    .min_by_key(|(_, cached)| cached.fetched_at_ms)
                    .map(|(key, _)| key.clone())
            {
                placements.remove(&oldest);
            }
            placements.insert(
                account_id.to_owned(),
                CachedRoute {
                    placement: placement.clone(),
                    node: node.clone(),
                    fetched_at_ms,
                },
            );
        }
        Ok(Some((placement, node)))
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

/// Opt-in loopback diagnostics listener for the router process's bounded
/// metrics registry. Unset disables the listener; a non-loopback bind is
/// refused at startup and never exposed through the public listener.
pub const ROUTER_METRICS_ADDR_ENV: &str = "EGGUI_ROUTER_METRICS_ADDR";

pub(crate) fn parse_router_metrics_addr(
    value: Option<&str>,
) -> Result<Option<SocketAddr>, &'static str> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let address = value
        .parse::<SocketAddr>()
        .map_err(|_| "router metrics address must be an IP socket address")?;
    if address.port() == 0 {
        return Err("router metrics port must not be zero");
    }
    if !address.ip().is_loopback() {
        return Err("router metrics listener must bind to loopback");
    }
    Ok(Some(address))
}

/// Serve the same bounded, identifier-free metrics text on the opt-in
/// loopback diagnostics listener. It opens no account database.
pub(crate) async fn start_router_metrics_listener(
    address: SocketAddr,
) -> Result<tokio::task::JoinHandle<()>, std::io::Error> {
    if !address.ip().is_loopback() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "router metrics listener must bind to loopback",
        ));
    }
    let listener = tokio::net::TcpListener::bind(address).await?;
    let app = Router::new().route("/metrics", get(router_metrics));
    Ok(tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, app).await {
            tracing::warn!(error = %error, "router metrics listener stopped");
        }
    }))
}

async fn router_metrics() -> Response {
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        eggui_core::metrics::global().render(),
    )
        .into_response()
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
    // The shell and assets are intentionally public, including when router
    // token configuration is invalid; the token protects API forwarding, not
    // static content. Keep their scheme-aware security headers in parity with
    // the node's static fallback without a control-plane read.
    let path = request.uri().path();
    if path != "/api" && !path.starts_with("/api/") {
        let effective = crate::hosting::effective_request(
            peer.0
                .unwrap_or_else(|| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)),
            request.headers(),
            &inner.state.hosting_config,
        );
        return crate::static_response_with_security_headers(
            request.method(),
            request.uri(),
            request.headers(),
            &effective.scheme,
            inner.state.csp.as_ref(),
        );
    }

    // H012/H021: a configured-but-unusable token file fails closed before
    // any account, placement or node work. Health and readiness are served
    // directly and stay available to the operator.
    if matches!(
        &inner.state.router_token,
        crate::auth::RouterTokenConfig::Invalid(_)
    ) {
        return router_token_unavailable_response();
    }
    let effective = crate::hosting::effective_request(
        peer.0
            .unwrap_or_else(|| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)),
        request.headers(),
        &inner.state.hosting_config,
    );
    // Charge every forwarded API request, including one with no resolved
    // transport peer. Missing peer resolves to the fixed unspecified sentinel
    // in effective_request, so it is one bounded bucket and never a skip.
    if let Err(refusal) = inner
        .state
        .shared_limits
        .check_address_request(effective.client_addr)
        .await
    {
        return rate_limited_response(refusal.retry_after_seconds);
    }

    // Charge API scans before login/session lookup. The account budget stays
    // charged exactly once by the owning node's require_session gate.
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

    let (placement, cached_node) = match inner.route_for(&account_id).await {
        Ok(Some(route)) => route,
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

    let Some(node) = cached_node else {
        return refusal_response(
            RoutingRefusal::UnknownNode,
            "This account's content node is not registered.",
        );
    };
    let heartbeat_age_ms = eggui_control::now_ms().saturating_sub(node.heartbeat_at_ms);
    if node.state == "unreachable" || heartbeat_age_ms > inner.state.heartbeat_grace_ms {
        return refusal_response(
            RoutingRefusal::Unreachable,
            "This account's content node is unavailable.",
        );
    }
    forward_request(&inner, request, &placement, &node, &effective).await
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
    effective: &crate::hosting::EffectiveRequest,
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
        if name == header::HOST
            || is_hop_header(name, &request_hop_headers)
            || matches!(
                name.as_str(),
                "x-forwarded-for" | "x-forwarded-proto" | "x-forwarded-host"
            )
            // H021: never forward a client-supplied router token. A configured
            // router inserts its own below; an unconfigured router forwards none.
            || name.as_str() == crate::auth::ROUTER_TOKEN_HEADER
        {
            continue;
        }
        headers.append(name.clone(), value.clone());
    }
    let forwarded_client = match HeaderValue::from_str(&effective.client_addr.to_string()) {
        Ok(value) => value,
        Err(_) => return bad_gateway_response(),
    };
    let forwarded_scheme = match HeaderValue::from_str(&effective.scheme) {
        Ok(value) => value,
        Err(_) => return bad_gateway_response(),
    };
    let forwarded_host = match HeaderValue::from_str(&effective.host) {
        Ok(value) => value,
        Err(_) => return bad_gateway_response(),
    };
    headers.insert("x-forwarded-for", forwarded_client);
    headers.insert("x-forwarded-proto", forwarded_scheme);
    headers.insert("x-forwarded-host", forwarded_host);

    let generation = match HeaderValue::from_str(&placement.generation.to_string()) {
        Ok(value) => value,
        Err(_) => return bad_gateway_response(),
    };
    let node_id = match HeaderValue::from_str(&node.node_id) {
        Ok(value) => value,
        Err(_) => return bad_gateway_response(),
    };
    let router_token = match &inner.state.router_token {
        crate::auth::RouterTokenConfig::Unconfigured => None,
        crate::auth::RouterTokenConfig::Configured(token) => {
            match HeaderValue::from_bytes(token.as_bytes()) {
                Ok(value) => Some(value),
                Err(_) => return router_token_unavailable_response(),
            }
        }
        crate::auth::RouterTokenConfig::Invalid(_) => {
            return router_token_unavailable_response();
        }
    };
    headers.insert("x-eggui-placement-generation", generation);
    headers.insert("x-eggui-node-id", node_id);
    if let Some(router_token) = router_token {
        headers.insert(crate::auth::ROUTER_TOKEN_HEADER, router_token);
    }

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
            || name.as_str() == crate::auth::ROUTER_TOKEN_HEADER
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

fn router_token_unavailable_response() -> Response {
    json_error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "router_token_unavailable",
        "The router's trust token file is missing, unreadable, malformed or not private.",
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
        extract::{ConnectInfo, State},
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
        router_token: Option<String>,
        forwarded_for: Option<String>,
        forwarded_proto: Option<String>,
        forwarded_host: Option<String>,
        body: Vec<u8>,
    }

    /// The Origin the router's test allowlist admits.
    ///
    /// The test bind is a loopback address, so the allowlist admits its
    /// http origin.
    const TEST_ORIGIN: &str = "http://127.0.0.1:0";

    async fn context() -> TestContext {
        context_with(None, |_| {}).await
    }

    async fn context_with_limits(limits: Option<crate::rate_limit::Limits>) -> TestContext {
        context_with(limits, |_| {}).await
    }

    async fn context_with(
        limits: Option<crate::rate_limit::Limits>,
        configure: impl FnOnce(&mut RouterState),
    ) -> TestContext {
        context_with_bind("127.0.0.1:0".parse().unwrap(), limits, configure).await
    }

    async fn context_with_bind(
        bind: SocketAddr,
        limits: Option<crate::rate_limit::Limits>,
        configure: impl FnOnce(&mut RouterState),
    ) -> TestContext {
        let directory = tempfile::tempdir().expect("create temporary data directory");
        let control = Arc::new(
            ControlStore::open(directory.path().join("control.sqlite3"))
                .await
                .expect("open control store"),
        );
        let config = Arc::new(crate::hosting::PublicConfig {
            bind,
            public_url: None,
            trust_proxy: None,
        });
        let allowlist = Arc::new(
            crate::hosting::HostOriginAllowlist::from_config(&config)
                .expect("build local host allowlist"),
        );
        let fallback = crate::rate_limit::RateLimiter::new();
        if let Some(limits) = limits {
            fallback.set_limits(limits);
        }
        let shared_limits = Arc::new(crate::rate_limit::SharedLimits::new(
            control.as_ref().clone(),
            "router-test",
            fallback,
        ));
        let sessions = Arc::new(crate::session_cache::SessionCache::new(control.clone()));
        let mut state =
            RouterState::new(control.clone(), sessions, config, allowlist, shared_limits);
        state.heartbeat_grace_ms = 60_000;
        // Keep tests deterministic even if the process environment names a
        // token file; the token tests configure the state explicitly.
        state.router_token = crate::auth::RouterTokenConfig::Unconfigured;
        configure(&mut state);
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

    fn test_limits(account_burst: u32, address_burst: u32) -> crate::rate_limit::Limits {
        crate::rate_limit::Limits {
            account_requests_per_minute: 60,
            account_burst,
            address_requests_per_minute: 60,
            address_burst,
            max_sse_streams_per_account: 8,
        }
    }

    /// A content node's session gate over the shared control plane, matching
    /// the middleware the router forwards a request to.
    fn node_gate_app(
        control: Arc<ControlStore>,
        node_id: &str,
        limits: crate::rate_limit::Limits,
    ) -> Router {
        node_gate_app_with_token(
            control,
            node_id,
            limits,
            crate::auth::RouterTokenConfig::Unconfigured,
        )
    }

    fn node_gate_app_with_token(
        control: Arc<ControlStore>,
        node_id: &str,
        limits: crate::rate_limit::Limits,
        router_token: crate::auth::RouterTokenConfig,
    ) -> Router {
        let fallback = crate::rate_limit::RateLimiter::new();
        fallback.set_limits(limits);
        let mut state = crate::auth::AuthState::new(control.clone());
        state.enforce = true;
        state.shared_limits =
            crate::rate_limit::SharedLimits::new(control.as_ref().clone(), node_id, fallback);
        state.router_token = router_token;
        state.placement = Some(Arc::new(crate::node_agent::PlacementGuard::new(
            control, node_id,
        )));
        Router::new()
            .route("/api/v1/auth/me", get(|| async { StatusCode::OK }))
            .layer(axum::middleware::from_fn_with_state(
                state.clone(),
                crate::auth::require_session,
            ))
            .with_state(state)
    }

    #[derive(Clone)]
    struct TestNodeAdmission {
        auth: crate::auth::AuthState,
        hosting_config: Arc<crate::hosting::PublicConfig>,
    }

    async fn test_node_address_admission(
        State(state): State<TestNodeAdmission>,
        request: Request<Body>,
        next: axum::middleware::Next,
    ) -> Response {
        let peer: SocketAddr = "127.0.0.1:40000".parse().unwrap();
        let effective =
            crate::hosting::effective_request(peer, request.headers(), &state.hosting_config);
        match crate::auth::admit_address_request(
            &state.auth,
            request.headers(),
            effective.client_addr,
        )
        .await
        {
            Ok(()) => next.run(request).await,
            Err(crate::auth::AddressAdmissionRefusal::RouterToken(response)) => response,
            Err(crate::auth::AddressAdmissionRefusal::RateLimit(refusal)) => {
                rate_limited_response(refusal.retry_after_seconds)
            }
        }
    }

    fn node_gate_app_with_address_admission(
        control: Arc<ControlStore>,
        node_id: &str,
        limits: crate::rate_limit::Limits,
        router_token: crate::auth::RouterTokenConfig,
    ) -> Router {
        let fallback = crate::rate_limit::RateLimiter::new();
        fallback.set_limits(limits);
        let mut auth = crate::auth::AuthState::new(control.clone());
        auth.enforce = true;
        auth.shared_limits =
            crate::rate_limit::SharedLimits::new(control.as_ref().clone(), node_id, fallback);
        auth.router_token = router_token;
        auth.placement = Some(Arc::new(crate::node_agent::PlacementGuard::new(
            control, node_id,
        )));
        let hosting_config = Arc::new(crate::hosting::PublicConfig {
            bind: "127.0.0.1:4173".parse().unwrap(),
            public_url: None,
            trust_proxy: Some("127.0.0.1:0".parse().unwrap()),
        });
        Router::new()
            .route("/api/v1/auth/me", get(|| async { StatusCode::OK }))
            .layer(axum::middleware::from_fn_with_state(
                auth.clone(),
                crate::auth::require_session,
            ))
            .layer(axum::middleware::from_fn_with_state(
                TestNodeAdmission {
                    auth: auth.clone(),
                    hosting_config,
                },
                test_node_address_admission,
            ))
            .with_state(auth)
    }

    fn bucket_tokens_milli(directory: &tempfile::TempDir, key: &str) -> Option<i64> {
        let connection = rusqlite::Connection::open(directory.path().join("control.sqlite3"))
            .expect("open control database directly");
        connection
            .query_row(
                "SELECT tokens_milli FROM rate_buckets WHERE key = ?1",
                rusqlite::params![key],
                |row| row.get(0),
            )
            .ok()
    }

    fn peer_request(
        method: Method,
        uri: &str,
        token: Option<&str>,
        peer: std::net::IpAddr,
    ) -> Request<Body> {
        let mut request = request(method, uri, token, Body::empty());
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(peer, 40_000)));
        request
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
        let router_token = request
            .headers()
            .get(crate::auth::ROUTER_TOKEN_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let forwarded_for = request
            .headers()
            .get("x-forwarded-for")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let forwarded_proto = request
            .headers()
            .get("x-forwarded-proto")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let forwarded_host = request
            .headers()
            .get("x-forwarded-host")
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
            router_token,
            forwarded_for,
            forwarded_proto,
            forwarded_host,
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

    async fn refusing_capture_request(
        State(captured): State<mpsc::UnboundedSender<CapturedRequest>>,
        request: Request<Body>,
    ) -> Response {
        let _ = capture_request(State(captured), request).await;
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "error": {
                    "code": "node_capacity_reached",
                    "message": "node runtime capacity reached"
                }
            })),
        )
            .into_response()
    }

    fn fake_refusing_node_app() -> (Router, mpsc::UnboundedReceiver<CapturedRequest>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (
            Router::new()
                .fallback(refusing_capture_request)
                .with_state(sender),
            receiver,
        )
    }

    async fn response_json(response: Response) -> Value {
        let body = to_bytes(response.into_body(), LOGIN_BODY_LIMIT)
            .await
            .expect("read response body");
        serde_json::from_slice(&body).expect("decode response JSON")
    }

    #[test]
    fn router_metrics_address_is_opt_in_and_loopback_only() {
        assert_eq!(parse_router_metrics_addr(None), Ok(None));
        assert_eq!(parse_router_metrics_addr(Some("")), Ok(None));
        assert_eq!(parse_router_metrics_addr(Some("  ")), Ok(None));
        assert_eq!(
            parse_router_metrics_addr(Some("127.0.0.1:9090")),
            Ok(Some("127.0.0.1:9090".parse().unwrap()))
        );
        assert_eq!(
            parse_router_metrics_addr(Some("[::1]:9090")),
            Ok(Some("[::1]:9090".parse().unwrap()))
        );
        for refused in [
            "0.0.0.0:9090",
            "192.0.2.1:9090",
            "[::]:9090",
            "127.0.0.1:0",
            "localhost:9090",
            "not-an-address",
        ] {
            assert!(
                parse_router_metrics_addr(Some(refused)).is_err(),
                "{refused} must be refused"
            );
        }
    }

    #[tokio::test]
    async fn router_metrics_listener_refuses_non_loopback_and_serves_identifier_free_text() {
        let refused: SocketAddr = "0.0.0.0:9090".parse().unwrap();
        let error = start_router_metrics_listener(refused).await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);

        let probe = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = probe.local_addr().unwrap();
        drop(probe);
        let handle = start_router_metrics_listener(address).await.unwrap();
        let response = reqwest::Client::new()
            .get(format!("http://{address}/metrics"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        assert!(
            response.headers()[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/plain; version=0.0.4")
        );
        let text = response.text().await.unwrap();
        assert!(text.contains("# HELP eggui_control_ops_total"));
        assert!(text.contains("eight closed instrumented families"));
        for identifier in ["account-1", "session-1", "alice", "token-a", "127.0.0.1"] {
            assert!(
                !text.contains(identifier),
                "the router metrics exposed {identifier}"
            );
        }
        handle.abort();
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
    async fn the_router_serves_the_shared_app_shell_assets_and_deep_routes_without_a_session() {
        let context = context().await;
        let asset_path = crate::Assets::iter()
            .find(|path| path.ends_with(".js"))
            .expect("the embedded bundle includes a JavaScript asset");
        let paths = [
            "/".to_owned(),
            format!("/{asset_path}"),
            "/conversations/deep/client-route".to_owned(),
        ];

        for path in paths {
            let uri = path.parse::<axum::http::Uri>().expect("valid static path");
            let expected = crate::static_response_with_security_headers(
                &Method::GET,
                &uri,
                &HeaderMap::new(),
                "http",
                crate::plugins::BASE_APP_CSP,
            );
            let actual = context
                .app
                .clone()
                .oneshot(request(Method::GET, &path, None, Body::empty()))
                .await
                .unwrap();
            assert_eq!(actual.status(), expected.status(), "path {path}");
            for name in [
                header::CONTENT_TYPE,
                header::CACHE_CONTROL,
                header::ETAG,
                header::CONTENT_ENCODING,
                header::VARY,
                header::CONTENT_SECURITY_POLICY,
                header::X_CONTENT_TYPE_OPTIONS,
                header::REFERRER_POLICY,
                header::STRICT_TRANSPORT_SECURITY,
            ] {
                assert_eq!(
                    actual.headers().get(&name),
                    expected.headers().get(&name),
                    "header {name} for path {path}"
                );
            }
            assert_eq!(
                actual.headers()[header::CONTENT_SECURITY_POLICY],
                crate::plugins::BASE_APP_CSP,
                "the app shell uses its default CSP"
            );
            assert_eq!(actual.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(actual.headers()[header::REFERRER_POLICY], "no-referrer");
            assert!(
                actual
                    .headers()
                    .get(header::STRICT_TRANSPORT_SECURITY)
                    .is_none(),
                "a direct HTTP request must not receive HSTS"
            );
            let actual_body = to_bytes(actual.into_body(), usize::MAX).await.unwrap();
            let expected_body = to_bytes(expected.into_body(), usize::MAX).await.unwrap();
            assert_eq!(actual_body, expected_body, "path {path}");
        }
    }

    #[tokio::test]
    async fn trusted_forwarded_https_static_response_has_hsts_and_default_security_headers() {
        let context = context_with(None, |state| {
            let config = Arc::new(crate::hosting::PublicConfig {
                bind: "127.0.0.1:0".parse().unwrap(),
                public_url: Some("https://eggui.example.test".into()),
                trust_proxy: Some("127.0.0.1:0".parse().unwrap()),
            });
            state.host_allowlist =
                Arc::new(crate::hosting::HostOriginAllowlist::from_config(&config).unwrap());
            state.hosting_config = config;
        })
        .await;
        let mut request = request(Method::GET, "/", None, Body::empty());
        request
            .headers_mut()
            .insert("x-forwarded-proto", HeaderValue::from_static("https"));
        request.headers_mut().insert(
            "x-forwarded-host",
            HeaderValue::from_static("eggui.example.test"),
        );
        request.headers_mut().insert(
            header::ORIGIN,
            HeaderValue::from_static("https://eggui.example.test"),
        );
        request.extensions_mut().insert(axum::extract::ConnectInfo(
            "127.0.0.1:40000".parse::<SocketAddr>().unwrap(),
        ));

        let response = context.app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            crate::plugins::BASE_APP_CSP
        );
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(
            response.headers()[header::STRICT_TRANSPORT_SECURITY],
            "max-age=31536000; includeSubDomains"
        );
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
    async fn a_node_at_capacity_gets_the_request_and_its_refusal_is_forwarded() {
        let context = context().await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        let (node, mut captured) = fake_refusing_node_app();
        let endpoint = start_fake_node(node).await;
        add_node(
            &context.control,
            "node-a",
            endpoint,
            eggui_control::now_ms(),
            1,
            1,
            1,
            1,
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
            "node_capacity_reached"
        );
        let forwarded = captured.recv().await.expect("router forwarded at capacity");
        assert_eq!(forwarded.path_and_query, "/api/v1/conversations");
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

    const THROUGH_ROUTER_BURST: u32 = 4;

    /// The shared bucket refills from the real clock at 60/minute, so a local
    /// loopback test accumulates a few milli-tokens between requests. Anything
    /// under a quarter token is refill; a second charge would cost a full token.
    const REFILL_TOLERANCE_MILLI: i64 = 250;

    fn assert_tokens_near(remaining: Option<i64>, expected_milli: i64, message: &str) {
        let remaining = remaining.expect("the rate bucket exists");
        assert!(
            (remaining - expected_milli).abs() <= REFILL_TOLERANCE_MILLI,
            "{message}: expected about {expected_milli} milli-tokens, got {remaining}"
        );
    }

    #[tokio::test]
    async fn a_request_through_the_router_consumes_exactly_one_account_token() {
        let limits = test_limits(THROUGH_ROUTER_BURST, 600);
        let context = context_with_limits(Some(limits)).await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        let node = node_gate_app(context.control.clone(), "node-a", limits);
        let endpoint = start_fake_node(node).await;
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

        for index in 0..THROUGH_ROUTER_BURST {
            let response = context
                .app
                .clone()
                .oneshot(request(
                    Method::GET,
                    "/api/v1/auth/me",
                    Some("token-a"),
                    Body::empty(),
                ))
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                StatusCode::OK,
                "request {} through the router must fit the account burst",
                index + 1
            );
            let expected_remaining = i64::from(THROUGH_ROUTER_BURST - index - 1) * 1_000;
            assert_tokens_near(
                bucket_tokens_milli(&context.directory, "account:account-a"),
                expected_remaining,
                &format!(
                    "after {} request(s) the account bucket must record one consumed token each, not two",
                    index + 1
                ),
            );
        }
        let refused = context
            .app
            .clone()
            .oneshot(request(
                Method::GET,
                "/api/v1/auth/me",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response_json(refused).await["code"], "rate_limited");
        assert_tokens_near(
            bucket_tokens_milli(&context.directory, "account:account-a"),
            0,
            "the refused request must not consume an account token",
        );
    }

    #[tokio::test]
    async fn a_direct_node_request_consumes_exactly_one_account_token() {
        let limits = test_limits(2, 600);
        let directory = tempfile::tempdir().expect("create temporary data directory");
        let control = Arc::new(
            ControlStore::open(directory.path().join("control.sqlite3"))
                .await
                .expect("open control store"),
        );
        add_account(&control, "account-a", "alice").await;
        add_session(&control, "account-a", "token-a").await;
        add_node(
            &control,
            "node-a",
            "http://127.0.0.1:9".into(),
            eggui_control::now_ms(),
            8,
            0,
            8,
            0,
        )
        .await;
        place(&control, "account-a", "node-a").await;
        let app = node_gate_app(control, "node-a", limits);

        for (expected_tokens_milli, index) in [(1_000, 1), (0, 2)] {
            let response = app
                .clone()
                .oneshot(request(
                    Method::GET,
                    "/api/v1/auth/me",
                    Some("token-a"),
                    Body::empty(),
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            assert_tokens_near(
                bucket_tokens_milli(&directory, "account:account-a"),
                expected_tokens_milli,
                &format!("direct request {index} must consume exactly one account token"),
            );
        }
        let refused = app
            .oneshot(request(
                Method::GET,
                "/api/v1/auth/me",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response_json(refused).await["code"], "rate_limited");
    }

    #[tokio::test]
    async fn the_router_still_enforces_the_source_address_budget_once() {
        let limits = test_limits(10, 1);
        let context = context_with_limits(Some(limits)).await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        let node = node_gate_app(context.control.clone(), "node-a", limits);
        let endpoint = start_fake_node(node).await;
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

        let peer = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
        let first = context
            .app
            .clone()
            .oneshot(peer_request(
                Method::GET,
                "/api/v1/auth/me",
                Some("token-a"),
                peer,
            ))
            .await
            .unwrap();
        assert_eq!(first.status(), StatusCode::OK);
        let second = context
            .app
            .clone()
            .oneshot(peer_request(
                Method::GET,
                "/api/v1/auth/me",
                Some("token-a"),
                peer,
            ))
            .await
            .unwrap();
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response_json(second).await["error"]["code"], "rate_limited");
        assert_tokens_near(
            bucket_tokens_milli(&context.directory, "address:127.0.0.1"),
            0,
            "the router must consume exactly the single address token",
        );
        assert_tokens_near(
            bucket_tokens_milli(&context.directory, "account:account-a"),
            9_000,
            "the second request was refused before the node charged the account",
        );
    }

    #[tokio::test]
    async fn production_router_resolves_the_connection_peer_for_charge_and_forwarding() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let bind = listener.local_addr().unwrap();
        let limits = test_limits(10, 1);
        let context = context_with_bind(bind, Some(limits), |_| {}).await;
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
        let runtime = eggserve_server::config::RuntimeConfig::builder()
            .bind(bind)
            .build()
            .unwrap();
        let server = eggserve_server::Server::builder()
            .runtime(runtime)
            .from_listener(listener)
            .build()
            .unwrap();
        let handle = server
            .start_with_service(eggserve_server::tower::TowerToEggserve::new(
                crate::AxumService(context.app.clone()),
            ))
            .await
            .unwrap();
        let client = reqwest::Client::new();
        let response = client
            .get(format!("http://{bind}/api/v1/auth/me"))
            .header(
                header::COOKIE,
                format!("{}={}", crate::auth::SESSION_COOKIE, "token-a"),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let received = captured
            .recv()
            .await
            .expect("the router forwarded the request");
        let bind_host = bind.to_string();
        assert_eq!(received.forwarded_for.as_deref(), Some("127.0.0.1"));
        assert_eq!(received.forwarded_proto.as_deref(), Some("http"));
        assert_eq!(received.forwarded_host.as_deref(), Some(bind_host.as_str()));
        assert_tokens_near(
            bucket_tokens_milli(&context.directory, "address:127.0.0.1"),
            0,
            "the production transport peer must consume the single address token",
        );
        assert_eq!(
            bucket_tokens_milli(&context.directory, "address:0.0.0.0"),
            None,
            "the resolved transport peer must not fall back to the sentinel"
        );
        let refused = client
            .get(format!("http://{bind}/api/v1/auth/me"))
            .header(
                header::COOKIE,
                format!("{}={}", crate::auth::SESSION_COOKIE, "token-a"),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(refused.status(), reqwest::StatusCode::TOO_MANY_REQUESTS);
        let body: Value = refused.json().await.unwrap();
        assert_eq!(body["error"]["code"], "rate_limited");
        handle.shutdown();
        handle.wait().await;
    }

    #[tokio::test]
    async fn missing_transport_peer_uses_the_fixed_sentinel_and_ignores_forwarded_values() {
        let limits = test_limits(10, 1);
        let context = context_with(Some(limits), |state| {
            let config = Arc::new(crate::hosting::PublicConfig {
                bind: "127.0.0.1:0".parse().unwrap(),
                public_url: None,
                trust_proxy: Some("127.0.0.1:0".parse().unwrap()),
            });
            state.host_allowlist =
                Arc::new(crate::hosting::HostOriginAllowlist::from_config(&config).unwrap());
            state.hosting_config = config;
        })
        .await;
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
        let mut first = request(
            Method::GET,
            "/api/v1/auth/me",
            Some("token-a"),
            Body::empty(),
        );
        first
            .headers_mut()
            .insert("x-forwarded-for", HeaderValue::from_static("198.51.100.7"));
        first
            .headers_mut()
            .insert("x-forwarded-proto", HeaderValue::from_static("https"));
        first.headers_mut().insert(
            "x-forwarded-host",
            HeaderValue::from_static("spoofed.example"),
        );
        let response = context.app.clone().oneshot(first).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let received = captured
            .recv()
            .await
            .expect("the router forwarded the request");
        assert_eq!(received.forwarded_for.as_deref(), Some("0.0.0.0"));
        assert_eq!(received.forwarded_proto.as_deref(), Some("http"));
        assert_eq!(received.forwarded_host.as_deref(), Some("127.0.0.1:0"));
        assert_tokens_near(
            bucket_tokens_milli(&context.directory, "address:0.0.0.0"),
            0,
            "a missing peer must charge the fixed sentinel bucket once",
        );
        assert_eq!(
            bucket_tokens_milli(&context.directory, "address:198.51.100.7"),
            None,
            "a header address must not be trusted when the peer is missing"
        );
        let mut second = request(
            Method::GET,
            "/api/v1/auth/me",
            Some("token-a"),
            Body::empty(),
        );
        second
            .headers_mut()
            .insert("x-forwarded-for", HeaderValue::from_static("198.51.100.7"));
        let refused = context.app.oneshot(second).await.unwrap();
        assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            response_json(refused).await["error"]["code"],
            "rate_limited"
        );
    }

    #[tokio::test]
    async fn rightmost_trusted_client_is_canonicalized_for_forwarding_and_address_limits() {
        let limits = test_limits(10, 1);
        let context = context_with(Some(limits), |state| {
            let config = Arc::new(crate::hosting::PublicConfig {
                bind: "127.0.0.1:0".parse().unwrap(),
                public_url: Some("https://eggui.example.test".into()),
                trust_proxy: Some("127.0.0.1:0".parse().unwrap()),
            });
            state.host_allowlist =
                Arc::new(crate::hosting::HostOriginAllowlist::from_config(&config).unwrap());
            state.hosting_config = config;
        })
        .await;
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

        let mut first = peer_request(
            Method::GET,
            "/api/v1/auth/me",
            Some("token-a"),
            "127.0.0.1".parse().unwrap(),
        );
        first.headers_mut().insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.9, 198.51.100.7"),
        );
        first
            .headers_mut()
            .insert("x-forwarded-proto", HeaderValue::from_static("http, https"));
        first.headers_mut().insert(
            "x-forwarded-host",
            HeaderValue::from_static("spoofed.example.test, eggui.example.test"),
        );
        let response = context.app.clone().oneshot(first).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let received = captured.recv().await.expect("fake node received request");
        assert_eq!(received.forwarded_for.as_deref(), Some("198.51.100.7"));
        assert_eq!(received.forwarded_proto.as_deref(), Some("https"));
        assert_eq!(
            received.forwarded_host.as_deref(),
            Some("eggui.example.test")
        );
        assert_tokens_near(
            bucket_tokens_milli(&context.directory, "address:198.51.100.7"),
            0,
            "the address budget must use the effective rightmost client",
        );
        assert_eq!(
            bucket_tokens_milli(&context.directory, "address:203.0.113.9"),
            None,
            "a spoofed leftmost client must not get a separate budget",
        );

        let mut second = peer_request(
            Method::GET,
            "/api/v1/auth/me",
            Some("token-a"),
            "127.0.0.1".parse().unwrap(),
        );
        second.headers_mut().insert(
            "x-forwarded-for",
            HeaderValue::from_static("192.0.2.88, 198.51.100.7"),
        );
        second
            .headers_mut()
            .insert("x-forwarded-proto", HeaderValue::from_static("http, https"));
        second.headers_mut().insert(
            "x-forwarded-host",
            HeaderValue::from_static("spoofed.example.test, eggui.example.test"),
        );
        let refused = context.app.oneshot(second).await.unwrap();
        assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(
            captured.try_recv().is_err(),
            "the second request is refused at the router"
        );
    }

    #[tokio::test]
    async fn a_valid_router_token_skips_only_the_nodes_second_address_charge() {
        let secret = "single-address-charge-token";
        let limits = test_limits(10, 10);
        let context = context_with(Some(limits), |state| {
            state.router_token = configured_token(secret);
        })
        .await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        let node = node_gate_app_with_address_admission(
            context.control.clone(),
            "node-a",
            limits,
            configured_token(secret),
        );
        let endpoint = start_fake_node(node.clone()).await;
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

        let forwarded = context
            .app
            .clone()
            .oneshot(peer_request(
                Method::GET,
                "/api/v1/auth/me",
                Some("token-a"),
                "127.0.0.1".parse().unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(forwarded.status(), StatusCode::OK);
        assert_tokens_near(
            bucket_tokens_milli(&context.directory, "address:127.0.0.1"),
            9_000,
            "the router charges once and the configured node skips the verified hop",
        );

        let direct = node
            .oneshot(request(
                Method::GET,
                "/api/v1/auth/me",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(direct.status(), StatusCode::OK);
        assert_tokens_near(
            bucket_tokens_milli(&context.directory, "address:127.0.0.1"),
            8_000,
            "a direct node request without the placement marker still charges once",
        );
    }

    fn configured_token(secret: &str) -> crate::auth::RouterTokenConfig {
        crate::auth::RouterTokenConfig::Configured(Arc::new(
            crate::auth::RouterToken::from_text(secret).expect("test token is valid"),
        ))
    }

    fn request_with_router_token(
        method: Method,
        uri: &str,
        token: Option<&str>,
        router_token: &str,
    ) -> Request<Body> {
        let mut request = request(method, uri, token, Body::empty());
        request.headers_mut().insert(
            crate::auth::ROUTER_TOKEN_HEADER,
            HeaderValue::from_str(router_token).expect("test token is a header value"),
        );
        request
    }

    async fn read_response_without_secret(response: Response, secret: &str) -> Vec<u8> {
        let headers = response.headers().clone();
        let body = to_bytes(response.into_body(), LOGIN_BODY_LIMIT)
            .await
            .expect("read response body");
        assert!(
            !String::from_utf8_lossy(&body).contains(secret),
            "the response body must not contain the router token"
        );
        for value in headers.values() {
            assert!(
                !value
                    .as_bytes()
                    .windows(secret.len())
                    .any(|window| window == secret.as_bytes()),
                "a response header must not contain the router token"
            );
        }
        body.to_vec()
    }

    #[tokio::test]
    async fn the_router_sends_its_router_token_and_strips_client_supplied_tokens() {
        let secret = "router-shared-token-sent";
        let context = context_with(None, |state| {
            state.router_token = configured_token(secret);
        })
        .await;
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
            .clone()
            .oneshot(request_with_router_token(
                Method::GET,
                "/api/v1/conversations",
                Some("token-a"),
                "spoofed-client-token",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let received = captured.recv().await.expect("fake node received request");
        assert_eq!(received.router_token.as_deref(), Some(secret));
        assert_ne!(
            received.router_token.as_deref(),
            Some("spoofed-client-token")
        );
        let _ = read_response_without_secret(response, secret).await;
    }

    #[tokio::test]
    async fn an_unconfigured_router_does_not_forward_a_client_supplied_token() {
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
            .clone()
            .oneshot(request_with_router_token(
                Method::GET,
                "/api/v1/conversations",
                Some("token-a"),
                "client-supplied-token",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let received = captured.recv().await.expect("fake node received request");
        assert_eq!(received.router_token, None);
        let _ = read_response_without_secret(response, "client-supplied-token").await;
    }

    #[tokio::test]
    async fn a_router_with_an_unusable_token_file_refuses_to_forward() {
        let leaked_reason = "router_token_permissions: /private/path is mode 0644";
        let secret = "router-should-not-leak";
        let context = context_with(None, |state| {
            state.router_token = crate::auth::RouterTokenConfig::Invalid(leaked_reason.into());
        })
        .await;
        // The app shell is deliberately public; an invalid forwarding token
        // blocks API routing but does not disable static assets.
        let static_response = context
            .app
            .clone()
            .oneshot(request(Method::GET, "/", None, Body::empty()))
            .await
            .unwrap();
        assert_eq!(static_response.status(), StatusCode::OK);
        assert_eq!(
            static_response.headers()[header::CONTENT_SECURITY_POLICY],
            crate::plugins::BASE_APP_CSP
        );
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
            .clone()
            .oneshot(request(
                Method::GET,
                "/api/v1/conversations",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = read_response_without_secret(response, secret).await;
        let body: Value = serde_json::from_slice(&body).expect("decode refusal JSON");
        assert_eq!(body["error"]["code"], "router_token_unavailable");
        assert!(!body.to_string().contains(leaked_reason));
        assert!(
            captured.try_recv().is_err(),
            "the request must not reach the node"
        );
    }

    #[tokio::test]
    async fn a_configured_router_token_is_accepted_by_a_configured_node_and_a_mismatch_is_refused()
    {
        let limits = test_limits(600, 600);
        let secret = "router-node-shared-token";

        // Same token on both sides: accepted through the router.
        let context = context_with(Some(limits), |state| {
            state.router_token = configured_token(secret);
        })
        .await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        let node = node_gate_app_with_token(
            context.control.clone(),
            "node-a",
            limits,
            configured_token(secret),
        );
        let endpoint = start_fake_node(node).await;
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
        let accepted = context
            .app
            .clone()
            .oneshot(request(
                Method::GET,
                "/api/v1/auth/me",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(accepted.status(), StatusCode::OK);
        let _ = read_response_without_secret(accepted, secret).await;

        // Node configured, router unconfigured: the missing token is refused
        // by the node with the named error.
        let context = context_with(Some(limits), |_| {}).await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        let node = node_gate_app_with_token(
            context.control.clone(),
            "node-a",
            limits,
            configured_token(secret),
        );
        let endpoint = start_fake_node(node).await;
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
        let refused = context
            .app
            .clone()
            .oneshot(request(
                Method::GET,
                "/api/v1/auth/me",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        let body = read_response_without_secret(refused, secret).await;
        let body: Value = serde_json::from_slice(&body).expect("decode refusal JSON");
        assert_eq!(body["code"], "router_token_refused");

        // Router configured, node unconfigured: the existing admission rule
        // still accepts the request during a rolling upgrade.
        let context = context_with(Some(limits), |state| {
            state.router_token = configured_token(secret);
        })
        .await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        let node = node_gate_app(context.control.clone(), "node-a", limits);
        let endpoint = start_fake_node(node).await;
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
        let accepted = context
            .app
            .clone()
            .oneshot(request(
                Method::GET,
                "/api/v1/auth/me",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(accepted.status(), StatusCode::OK);
        let _ = read_response_without_secret(accepted, secret).await;

        // Different tokens on the two sides: wrong token is refused.
        let other_secret = "router-node-different-token";
        let context = context_with(Some(limits), |state| {
            state.router_token = configured_token(secret);
        })
        .await;
        add_account(&context.control, "account-a", "alice").await;
        add_session(&context.control, "account-a", "token-a").await;
        let node = node_gate_app_with_token(
            context.control.clone(),
            "node-a",
            limits,
            configured_token(other_secret),
        );
        let endpoint = start_fake_node(node).await;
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
        let refused = context
            .app
            .clone()
            .oneshot(request(
                Method::GET,
                "/api/v1/auth/me",
                Some("token-a"),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        let body = read_response_without_secret(refused, secret).await;
        let body: Value = serde_json::from_slice(&body).expect("decode refusal JSON");
        assert_eq!(body["code"], "router_token_refused");
        assert!(!body.to_string().contains(other_secret));
    }
}
