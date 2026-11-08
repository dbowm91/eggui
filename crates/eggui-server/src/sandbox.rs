//! Loopback-only sandbox proxy origin for MCP Apps widgets (In-chat UI M004).
//!
//! This is a second HTTP listener with its own header builder. It deliberately
//! shares no middleware, router, SPA, attachment store, provider route, or
//! plugin API with the application origin. It serves exactly three routes:
//!
//! - `GET /sandbox.html?session=<token>` — the proxy page plus a server-rendered
//!   session descriptor (HTML-escaped meta tags, never query text or referrer)
//! - `GET /sandbox.js` — the static proxy script
//! - `GET /healthz` — liveness
//!
//! Sessions are in-memory, expire after five minutes, and are bound to one
//! iframe: the first `sandbox.html` load marks the session active and a second
//! concurrent load is rejected with 409.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    extract::{Query, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use eggserve_server::{Server, config::RuntimeConfig, tower::TowerToEggserve};
use serde::Deserialize;
use uuid::Uuid;

use crate::AxumService;

/// A sandbox session lives for five minutes and is consumed by one iframe.
pub const SESSION_TTL_MS: i64 = 5 * 60 * 1000;
const MAX_SESSIONS: usize = 32;
const MAX_TOKEN_CHARS: usize = 128;

/// Everything the proxy origin needs to render one widget. Built server-side
/// from validated plugin metadata; the browser cannot supply any of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxDescriptor {
    pub plugin_id: String,
    pub resource_uri: String,
    pub host_origin: String,
    pub csp: String,
    pub permissions: Vec<String>,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionStatus {
    /// Created by `ui-session` but not yet loaded by the proxy page.
    Awaiting,
    /// The first `sandbox.html` load consumed the session.
    Active,
}

struct Session {
    descriptor: SandboxDescriptor,
    status: SessionStatus,
}

/// In-memory session store. Cloned handles share one map.
#[derive(Clone, Default)]
pub struct SandboxSessions {
    inner: Arc<Mutex<HashMap<String, Session>>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ClaimOutcome {
    Claimed(SandboxDescriptor),
    Missing,
    Expired,
    AlreadyActive,
}

impl SandboxSessions {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert a new session after purging expired ones. Refuses to exceed the
    /// bounded session count so a stuck page cannot grow memory without limit.
    pub fn create(&self, descriptor: SandboxDescriptor) -> Result<String, ()> {
        let now = now_ms();
        let mut guard = self.inner.lock().map_err(|_| ())?;
        guard.retain(|_, session| session.descriptor.expires_at_ms > now);
        if guard.len() >= MAX_SESSIONS {
            return Err(());
        }
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        guard.insert(
            token.clone(),
            Session {
                descriptor,
                status: SessionStatus::Awaiting,
            },
        );
        Ok(token)
    }

    /// Consume the session for one iframe load.
    pub fn claim(&self, token: &str) -> ClaimOutcome {
        if token.is_empty() || token.len() > MAX_TOKEN_CHARS {
            return ClaimOutcome::Missing;
        }
        let Ok(mut guard) = self.inner.lock() else {
            return ClaimOutcome::Missing;
        };
        let now = now_ms();
        let Some(session) = guard.get_mut(token) else {
            return ClaimOutcome::Missing;
        };
        if session.descriptor.expires_at_ms <= now {
            guard.remove(token);
            return ClaimOutcome::Expired;
        }
        match session.status {
            SessionStatus::Active => ClaimOutcome::AlreadyActive,
            SessionStatus::Awaiting => {
                session.status = SessionStatus::Active;
                ClaimOutcome::Claimed(session.descriptor.clone())
            }
        }
    }

    /// Drop every session that belongs to a removed plugin. Ephemeral sessions
    /// are not persisted, so this is best-effort cleanup rather than state.
    pub fn forget_plugin(&self, plugin_id: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.retain(|_, session| session.descriptor.plugin_id != plugin_id);
        }
    }

    /// Release one widget session as soon as its iframe is torn down, so
    /// repeated reloads do not consume the bounded session slots until expiry.
    pub fn release(&self, plugin_id: &str, token: &str) -> bool {
        if token.is_empty() || token.len() > MAX_TOKEN_CHARS {
            return false;
        }
        let Ok(mut guard) = self.inner.lock() else {
            return false;
        };
        let matches_plugin = guard
            .get(token)
            .is_some_and(|session| session.descriptor.plugin_id == plugin_id);
        matches_plugin && guard.remove(token).is_some()
    }

    #[cfg(test)]
    pub fn active_tokens(&self) -> usize {
        self.inner.lock().map(|guard| guard.len()).unwrap_or(0)
    }
}

/// Handle for a running sandbox listener. Dropping it does not stop the
/// listener; it lives for the process lifetime so widget iframes stay valid.
#[derive(Debug, Clone)]
pub struct SandboxListener {
    pub addr: SocketAddr,
}

/// Bind the sandbox listener and start serving in the background.
///
/// Binding happens synchronously so `main` can fail startup with a clear error
/// when plugins are enabled and the port is unavailable.
pub async fn start(addr: SocketAddr, sessions: SandboxSessions) -> Result<SandboxListener, String> {
    if !addr.ip().is_loopback() {
        return Err("the sandbox listener must bind to a loopback address".into());
    }
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|error| format!("cannot bind the widget sandbox at {addr}: {error}"))?;
    let bound = listener
        .local_addr()
        .map_err(|error| format!("cannot read the widget sandbox address: {error}"))?;
    let allowed_host: Arc<str> = bound.to_string().into();
    let state = SandboxState {
        sessions,
        allowed_host,
    };
    let router = Router::new()
        .route("/sandbox.html", get(sandbox_page))
        .route("/sandbox.js", get(sandbox_script))
        .route("/healthz", get(health))
        .fallback(not_found)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            sandbox_admission,
        ))
        .with_state(state);
    let runtime = RuntimeConfig::builder()
        .bind(bound)
        .max_request_body_bytes(64 * 1024)
        .max_headers(32)
        .max_header_bytes(8 * 1024)
        .build()
        .map_err(|error| format!("cannot configure the widget sandbox runtime: {error}"))?;
    let server = Server::builder()
        .runtime(runtime)
        .from_listener(listener)
        .build()
        .map_err(|error| format!("cannot build the widget sandbox server: {error}"))?;
    tokio::spawn(async move {
        match server
            .start_with_service(TowerToEggserve::new(AxumService(router)))
            .await
        {
            Ok(handle) => {
                // Keep the listener alive for the process lifetime.
                handle.wait().await;
            }
            Err(error) => tracing::error!(error = %error, "widget sandbox server failed"),
        }
    });
    Ok(SandboxListener { addr: bound })
}

#[derive(Clone)]
struct SandboxState {
    sessions: SandboxSessions,
    allowed_host: Arc<str>,
}

async fn sandbox_admission(
    State(state): State<SandboxState>,
    request: axum::extract::Request,
    next: Next,
) -> Response {
    // The sandbox origin has no cookies and no other authentication, but it
    // still refuses a Host header that does not name this exact listener, so a
    // DNS-rebinding page cannot reach it.
    let host_ok = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        == Some(state.allowed_host.as_ref());
    if !host_ok {
        return sandbox_response(
            StatusCode::MISDIRECTED_REQUEST,
            "text/plain; charset=utf-8",
            "Sandbox host mismatch.",
            "default-src 'none'; frame-ancestors 'none'",
        );
    }
    sandbox_headers(next.run(request).await)
}

/// Adds only the headers every sandbox response needs. The per-session CSP is
/// set by the page handler; responses without one get `default-src 'none'`.
fn sandbox_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers
        .entry(header::X_CONTENT_TYPE_OPTIONS)
        .or_insert_with(|| HeaderValue::from_static("nosniff"));
    headers
        .entry(header::REFERRER_POLICY)
        .or_insert_with(|| HeaderValue::from_static("no-referrer"));
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert_with(|| HeaderValue::from_static("no-store"));
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert_with(|| HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"));
    response
}

fn sandbox_response(status: StatusCode, content_type: &str, body: &str, csp: &str) -> Response {
    let mut response = (status, body.to_owned()).into_response();
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(content_type) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if let Ok(value) = HeaderValue::from_str(csp) {
        headers.insert(header::CONTENT_SECURITY_POLICY, value);
    }
    response
}

#[derive(Deserialize, Default)]
struct SessionQuery {
    #[serde(default)]
    session: String,
}

async fn sandbox_page(
    State(state): State<SandboxState>,
    Query(query): Query<SessionQuery>,
) -> Response {
    match state.sessions.claim(&query.session) {
        ClaimOutcome::Missing => sandbox_response(
            StatusCode::NOT_FOUND,
            "text/plain; charset=utf-8",
            "Sandbox session not found.",
            "default-src 'none'; frame-ancestors 'none'",
        ),
        ClaimOutcome::Expired => sandbox_response(
            StatusCode::GONE,
            "text/plain; charset=utf-8",
            "Sandbox session expired.",
            "default-src 'none'; frame-ancestors 'none'",
        ),
        ClaimOutcome::AlreadyActive => sandbox_response(
            StatusCode::CONFLICT,
            "text/plain; charset=utf-8",
            "Sandbox session is already in use.",
            "default-src 'none'; frame-ancestors 'none'",
        ),
        ClaimOutcome::Claimed(descriptor) => {
            let html = page_html(&descriptor);
            sandbox_response(
                StatusCode::OK,
                "text/html; charset=utf-8",
                &html,
                &descriptor.csp,
            )
        }
    }
}

async fn sandbox_script() -> Response {
    sandbox_response(
        StatusCode::OK,
        "text/javascript; charset=utf-8",
        include_str!("../assets/sandbox.js"),
        "default-src 'none'; script-src 'self'; object-src 'none'; base-uri 'none'",
    )
}

async fn health() -> Response {
    sandbox_response(
        StatusCode::OK,
        "application/json",
        "{\"status\":\"ok\"}",
        "default-src 'none'; frame-ancestors 'none'",
    )
}

async fn not_found() -> Response {
    sandbox_response(
        StatusCode::NOT_FOUND,
        "text/plain; charset=utf-8",
        "Sandbox route not found.",
        "default-src 'none'; frame-ancestors 'none'",
    )
}

fn page_html(descriptor: &SandboxDescriptor) -> String {
    // Every value is escaped for an attribute context. The descriptor comes
    // from server state, but escaping keeps a hostile plugin URI/CSP from
    // breaking out of the meta tag.
    let permissions = descriptor.permissions.join(",");
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"color-scheme\" content=\"light dark\">\n<meta name=\"eggui-host-origin\" content=\"{}\">\n<meta name=\"eggui-csp\" content=\"{}\">\n<meta name=\"eggui-permissions\" content=\"{}\">\n<meta name=\"eggui-resource-uri\" content=\"{}\">\n<title>Plugin widget sandbox</title>\n</head>\n<body>\n<div id=\"eggui-sandbox-root\"></div>\n<script src=\"/sandbox.js\"></script>\n</body>\n</html>\n",
        escape_attr(&descriptor.host_origin),
        escape_attr(&descriptor.csp),
        escape_attr(&permissions),
        escape_attr(&descriptor.resource_uri),
    )
}

fn escape_attr(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            _ => output.push(character),
        }
    }
    output
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// Build the fixed proxy CSP for one widget. Domain lists are already
/// validated origins; `frame-ancestors` names only the app origin.
pub fn proxy_csp(
    connect_domains: &[String],
    resource_domains: &[String],
    frame_domains: &[String],
    app_origin: &str,
) -> String {
    let join = |domains: &[String]| {
        if domains.is_empty() {
            String::new()
        } else {
            format!(" {}", domains.join(" "))
        }
    };
    let frame_src = if frame_domains.is_empty() {
        "'none'".to_owned()
    } else {
        frame_domains.join(" ")
    };
    format!(
        "default-src 'none'; script-src 'self' 'unsafe-inline'{}; style-src 'self' 'unsafe-inline'{}; img-src 'self' data:{}; font-src 'self'{}; media-src 'self' data:{}; connect-src 'none'{}; frame-src {}; object-src 'none'; base-uri 'self'; form-action 'none'; frame-ancestors {}",
        join(resource_domains),
        join(resource_domains),
        join(resource_domains),
        join(resource_domains),
        join(resource_domains),
        join(connect_domains),
        frame_src,
        app_origin,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn descriptor() -> SandboxDescriptor {
        SandboxDescriptor {
            plugin_id: "local-weather".into(),
            resource_uri: "ui://weather/current".into(),
            host_origin: "http://127.0.0.1:4173".into(),
            csp: "default-src 'none'; frame-ancestors http://127.0.0.1:4173".into(),
            permissions: vec!["clipboardWrite".into()],
            expires_at_ms: now_ms() + SESSION_TTL_MS,
        }
    }

    #[test]
    fn session_is_bound_to_one_iframe_and_reports_missing_or_expired() {
        let sessions = SandboxSessions::new();
        assert_eq!(sessions.claim("nope"), ClaimOutcome::Missing);
        let token = sessions.create(descriptor()).unwrap();
        assert!(matches!(
            sessions.claim(&token),
            ClaimOutcome::Claimed(ref claimed) if claimed.plugin_id == "local-weather"
        ));
        assert_eq!(sessions.claim(&token), ClaimOutcome::AlreadyActive);
        sessions.forget_plugin("local-weather");
        assert_eq!(sessions.claim(&token), ClaimOutcome::Missing);

        let mut expired = descriptor();
        expired.expires_at_ms = now_ms() - 1;
        let token = sessions.create(expired).unwrap();
        assert_eq!(sessions.claim(&token), ClaimOutcome::Expired);
    }

    #[test]
    fn page_escapes_every_descriptor_field() {
        let mut hostile = descriptor();
        hostile.host_origin = "http://127.0.0.1:4173\"><script>alert(1)</script>".into();
        hostile.resource_uri = "ui://x/\" onload=\"alert(1)".into();
        let html = page_html(&hostile);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("&quot;"));
    }

    #[test]
    fn proxy_csp_lists_only_validated_domains_and_the_app_origin() {
        let csp = proxy_csp(
            &["https://api.example.com".into()],
            &["https://cdn.example.com".into()],
            &[],
            "http://127.0.0.1:4173",
        );
        assert!(csp.starts_with("default-src 'none';"));
        assert!(csp.contains("connect-src 'none' https://api.example.com;"));
        assert!(csp.contains("script-src 'self' 'unsafe-inline' https://cdn.example.com;"));
        assert!(csp.contains("frame-src 'none';"));
        assert!(csp.ends_with("frame-ancestors http://127.0.0.1:4173"));
        assert!(!csp.contains("unsafe-eval"));
    }

    async fn start_test_listener() -> (SocketAddr, SandboxSessions) {
        let sessions = SandboxSessions::new();
        let listener = start("127.0.0.1:0".parse().unwrap(), sessions.clone())
            .await
            .unwrap();
        (listener.addr, sessions)
    }

    fn test_client() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    #[tokio::test]
    async fn sandbox_origin_serves_only_three_routes_and_rejects_a_foreign_host() {
        let (addr, _sessions) = start_test_listener().await;
        let client = test_client();
        let health = client
            .get(format!("http://{addr}/healthz"))
            .send()
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK);
        assert_eq!(
            health
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|value| value.to_str().ok()),
            Some("nosniff")
        );

        let script = client
            .get(format!("http://{addr}/sandbox.js"))
            .send()
            .await
            .unwrap();
        assert_eq!(script.status(), StatusCode::OK);
        assert!(
            script
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .starts_with("text/javascript")
        );

        for path in ["/", "/api/v1/healthz", "/api/v1/plugins", "/index.html"] {
            let response = client
                .get(format!("http://{addr}{path}"))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        }

        let rebound = client
            .get(format!("http://{addr}/healthz"))
            .header(header::HOST, "evil.example.com")
            .send()
            .await
            .unwrap();
        assert_eq!(rebound.status(), StatusCode::MISDIRECTED_REQUEST);
    }

    #[tokio::test]
    async fn sandbox_page_is_one_session_with_the_session_csp() {
        let (addr, sessions) = start_test_listener().await;
        let client = test_client();
        let descriptor = descriptor();
        let token = sessions.create(descriptor.clone()).unwrap();

        let page = client
            .get(format!("http://{addr}/sandbox.html?session={token}"))
            .send()
            .await
            .unwrap();
        assert_eq!(page.status(), StatusCode::OK);
        assert_eq!(
            page.headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|value| value.to_str().ok()),
            Some(descriptor.csp.as_str())
        );
        assert_eq!(
            page.headers()
                .get(header::REFERRER_POLICY)
                .and_then(|value| value.to_str().ok()),
            Some("no-referrer")
        );
        let body = page.text().await.unwrap();
        assert!(body.contains("eggui-host-origin"));
        assert!(body.contains("http://127.0.0.1:4173"));
        assert!(body.contains("ui://weather/current"));
        assert!(body.contains("/sandbox.js"));

        let second = client
            .get(format!("http://{addr}/sandbox.html?session={token}"))
            .send()
            .await
            .unwrap();
        assert_eq!(second.status(), StatusCode::CONFLICT);

        let missing = client
            .get(format!("http://{addr}/sandbox.html?session=missing"))
            .send()
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        let mut expired = descriptor;
        expired.expires_at_ms = now_ms() - 1;
        let token = sessions.create(expired).unwrap();
        let gone = client
            .get(format!("http://{addr}/sandbox.html?session={token}"))
            .send()
            .await
            .unwrap();
        assert_eq!(gone.status(), StatusCode::GONE);
    }

    #[test]
    fn sessions_are_bounded() {
        let sessions = SandboxSessions::new();
        for _ in 0..MAX_SESSIONS {
            sessions.create(descriptor()).unwrap();
        }
        assert!(sessions.create(descriptor()).is_err());
        assert_eq!(sessions.active_tokens(), MAX_SESSIONS);
    }
}
