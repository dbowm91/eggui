//! Loopback-only sandbox proxy origin for MCP Apps widgets (In-chat UI M004).
//!
//! This is a second HTTP listener with its own header builder. It deliberately
//! shares no middleware, router, SPA, attachment store, provider route, or
//! plugin API with the application origin. It serves the widget proxy plus the
//! Coding M004 preview origin:
//!
//! - `GET /sandbox.html?session=<token>` — the proxy page plus a server-rendered
//!   session descriptor (HTML-escaped meta tags, never query text or referrer)
//! - `GET /sandbox.js` — the static proxy script
//! - `GET/HEAD /preview/{token}` and `/preview/{token}/{path}` — one validated
//!   coding artifact and its sibling files, under a one-hour grant
//! - `GET /healthz` — liveness
//!
//! Widget sessions are in-memory, expire after five minutes, and are bound to
//! one iframe: the first `sandbox.html` load marks the session active and a
//! second concurrent load is rejected with 409. Preview grants are a separate
//! in-memory table owned by `coding::PreviewRegistry`; the same listener serves
//! both so one `frame-src` origin covers widgets and coding previews.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    body::Body,
    extract::{Path as AxumPath, Query, State},
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use eggserve_server::{Server, config::RuntimeConfig, tower::TowerToEggserve};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    AxumService,
    coding::{PreviewLookup, PreviewRegistry},
};

/// A sandbox session lives for five minutes and is consumed by one iframe.
pub const SESSION_TTL_MS: i64 = 5 * 60 * 1000;
/// Bounded client budget. The server cap is independent of the client-side
/// mounted-widget cap (24); one tab can legitimately hold more sessions than it
/// mounts at once, and a second tab shares this budget.
pub const MAX_SESSIONS: usize = 64;
/// An `Awaiting` session older than this was never loaded by an iframe and is
/// treated as an abandoned create. Recent loads in flight are never evicted.
pub const ABANDONED_AWAITING_MS: i64 = 30 * 1000;
/// Suggested client retry delay when the session budget is exhausted.
pub const SANDBOX_BUSY_RETRY_AFTER_MS: u64 = 2_000;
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
    created_at_ms: i64,
}

/// Why a session could not be created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCreateError {
    /// The store is full and no abandoned `Awaiting` session is eligible.
    Busy,
    /// The in-memory session map is unavailable.
    Unavailable,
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

    /// Insert a new session after purging expired ones. At the bounded cap, an
    /// `Awaiting` session older than `ABANDONED_AWAITING_MS` is evicted first;
    /// active sessions and recent loads in flight are never evicted.
    ///
    /// Tracing carries fields only: action, plugin id, age, and the store size.
    /// Session descriptors contain no HTML, arguments, or credentials.
    pub fn create(&self, descriptor: SandboxDescriptor) -> Result<String, SessionCreateError> {
        let now = now_ms();
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| SessionCreateError::Unavailable)?;

        let expired = guard
            .iter()
            .filter(|(_, session)| session.descriptor.expires_at_ms <= now)
            .map(|(token, session)| {
                (
                    token.clone(),
                    session.descriptor.plugin_id.clone(),
                    now - session.created_at_ms,
                )
            })
            .collect::<Vec<_>>();
        for (token, plugin_id, age_ms) in expired {
            guard.remove(&token);
            tracing::info!(
                action = "expired",
                plugin_id = %plugin_id,
                age_ms,
                sessions = guard.len(),
                "sandbox session"
            );
        }

        if guard.len() >= MAX_SESSIONS {
            let abandoned = guard
                .iter()
                .filter(|(_, session)| {
                    session.status == SessionStatus::Awaiting
                        && now.saturating_sub(session.created_at_ms) > ABANDONED_AWAITING_MS
                })
                .min_by_key(|(_, session)| session.created_at_ms)
                .map(|(token, session)| {
                    (
                        token.clone(),
                        session.descriptor.plugin_id.clone(),
                        now - session.created_at_ms,
                    )
                });
            match abandoned {
                Some((token, plugin_id, age_ms)) => {
                    guard.remove(&token);
                    tracing::info!(
                        action = "evicted_awaiting",
                        plugin_id = %plugin_id,
                        age_ms,
                        sessions = guard.len(),
                        "sandbox session"
                    );
                }
                None => {
                    tracing::warn!(
                        action = "busy",
                        plugin_id = %descriptor.plugin_id,
                        sessions = guard.len(),
                        "sandbox session"
                    );
                    return Err(SessionCreateError::Busy);
                }
            }
        }

        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        tracing::info!(
            action = "created",
            plugin_id = %descriptor.plugin_id,
            sessions = guard.len() + 1,
            "sandbox session"
        );
        guard.insert(
            token.clone(),
            Session {
                descriptor,
                status: SessionStatus::Awaiting,
                created_at_ms: now,
            },
        );
        Ok(token)
    }

    /// Consume the session for one iframe load.
    pub fn claim(&self, token: &str) -> ClaimOutcome {
        if token.is_empty() || token.len() > MAX_TOKEN_CHARS {
            tracing::info!(
                action = "rejected",
                reason = "invalid_token",
                "sandbox session"
            );
            return ClaimOutcome::Missing;
        }
        let Ok(mut guard) = self.inner.lock() else {
            tracing::info!(
                action = "rejected",
                reason = "unavailable",
                "sandbox session"
            );
            return ClaimOutcome::Missing;
        };
        let now = now_ms();
        let Some(session) = guard.get(token) else {
            tracing::info!(action = "rejected", reason = "missing", "sandbox session");
            return ClaimOutcome::Missing;
        };
        let plugin_id = session.descriptor.plugin_id.clone();
        let age_ms = now.saturating_sub(session.created_at_ms);
        if session.descriptor.expires_at_ms <= now {
            guard.remove(token);
            tracing::info!(
                action = "expired",
                plugin_id = %plugin_id,
                age_ms,
                "sandbox session"
            );
            return ClaimOutcome::Expired;
        }
        match session.status {
            SessionStatus::Active => {
                tracing::info!(
                    action = "rejected",
                    plugin_id = %plugin_id,
                    age_ms,
                    reason = "already_active",
                    "sandbox session"
                );
                ClaimOutcome::AlreadyActive
            }
            SessionStatus::Awaiting => {
                let descriptor = session.descriptor.clone();
                if let Some(session) = guard.get_mut(token) {
                    session.status = SessionStatus::Active;
                }
                tracing::info!(
                    action = "claimed",
                    plugin_id = %plugin_id,
                    age_ms,
                    "sandbox session"
                );
                ClaimOutcome::Claimed(descriptor)
            }
        }
    }

    /// Drop every session that belongs to a removed plugin. Ephemeral sessions
    /// are not persisted, so this is best-effort cleanup rather than state.
    pub fn forget_plugin(&self, plugin_id: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            let now = now_ms();
            let mut removed = Vec::new();
            guard.retain(|_, session| {
                if session.descriptor.plugin_id == plugin_id {
                    removed.push((
                        session.descriptor.plugin_id.clone(),
                        now - session.created_at_ms,
                    ));
                    false
                } else {
                    true
                }
            });
            for (id, age_ms) in removed {
                tracing::info!(
                    action = "released",
                    plugin_id = %id,
                    age_ms,
                    reason = "plugin_removed",
                    "sandbox session"
                );
            }
        }
    }

    /// Release one widget session as soon as its iframe is torn down, so
    /// repeated reloads do not consume the bounded session slots until expiry.
    pub fn release(&self, plugin_id: &str, token: &str) -> bool {
        if token.is_empty() || token.len() > MAX_TOKEN_CHARS {
            tracing::info!(
                action = "rejected",
                plugin_id = %plugin_id,
                reason = "invalid_token",
                "sandbox session"
            );
            return false;
        }
        let Ok(mut guard) = self.inner.lock() else {
            tracing::info!(
                action = "rejected",
                plugin_id = %plugin_id,
                reason = "unavailable",
                "sandbox session"
            );
            return false;
        };
        let now = now_ms();
        let age_ms = guard
            .get(token)
            .filter(|session| session.descriptor.plugin_id == plugin_id)
            .map(|session| now.saturating_sub(session.created_at_ms));
        let Some(age_ms) = age_ms else {
            tracing::info!(
                action = "rejected",
                plugin_id = %plugin_id,
                reason = "missing",
                "sandbox session"
            );
            return false;
        };
        guard.remove(token);
        tracing::info!(
            action = "released",
            plugin_id = %plugin_id,
            age_ms,
            "sandbox session"
        );
        true
    }

    #[cfg(test)]
    pub fn active_tokens(&self) -> usize {
        self.inner.lock().map(|guard| guard.len()).unwrap_or(0)
    }

    /// Test-only: move a session's creation time backwards without changing its
    /// expiry, so abandoned-`Awaiting` selection can be exercised.
    #[cfg(test)]
    pub fn backdate(&self, token: &str, age_ms: i64) {
        if let Ok(mut guard) = self.inner.lock()
            && let Some(session) = guard.get_mut(token)
        {
            session.created_at_ms = session.created_at_ms.saturating_sub(age_ms);
        }
    }

    #[cfg(test)]
    pub fn is_awaiting(&self, token: &str) -> bool {
        self.inner
            .lock()
            .map(|guard| {
                guard
                    .get(token)
                    .is_some_and(|session| session.status == SessionStatus::Awaiting)
            })
            .unwrap_or(false)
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
pub async fn start(
    addr: SocketAddr,
    sessions: SandboxSessions,
    previews: PreviewRegistry,
    app_origin: String,
) -> Result<SandboxListener, String> {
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
    let app_origin: Arc<str> = app_origin.into();
    let state = SandboxState {
        sessions,
        previews,
        allowed_host,
        app_origin,
    };
    let router = Router::new()
        .route("/sandbox.html", get(sandbox_page))
        .route("/sandbox.js", get(sandbox_script))
        .route("/preview/{token}", get(preview_entry))
        .route("/preview/{token}/", get(preview_entry))
        .route("/preview/{token}/{*path}", get(preview_file))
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
    /// Coding M004: the same in-memory grant table the API mints into.
    previews: PreviewRegistry,
    allowed_host: Arc<str>,
    app_origin: Arc<str>,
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
            &sandbox_error_csp(state.app_origin.as_ref()),
        );
    }
    sandbox_headers(next.run(request).await, state.app_origin.as_ref())
}

/// Adds only the headers every sandbox response needs. The per-session CSP is
/// set by the page handler; responses without one get an inert CSP allowing
/// only the app origin to frame the response.
fn sandbox_headers(mut response: Response, app_origin: &str) -> Response {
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
    let default_csp = sandbox_error_csp(app_origin);
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert_with(|| {
            HeaderValue::from_str(&default_csp).unwrap_or_else(|_| {
                HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'")
            })
        });
    response
}

/// The CSP for a sandbox page the app origin is allowed to frame. A
/// configured origin that cannot be a header value falls back to refusing
/// framing, so an unusable origin never panics a request handler and never
/// leaves a page without a CSP at all.
fn sandbox_error_csp(app_origin: &str) -> String {
    let candidate = format!("default-src 'none'; frame-ancestors {app_origin}");
    if HeaderValue::from_str(&candidate).is_ok() {
        candidate
    } else {
        "default-src 'none'; frame-ancestors 'none'".to_owned()
    }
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
            &sandbox_error_csp(state.app_origin.as_ref()),
        ),
        ClaimOutcome::Expired => sandbox_response(
            StatusCode::GONE,
            "text/plain; charset=utf-8",
            "Sandbox session expired.",
            &sandbox_error_csp(state.app_origin.as_ref()),
        ),
        ClaimOutcome::AlreadyActive => sandbox_response(
            StatusCode::CONFLICT,
            "text/plain; charset=utf-8",
            "Sandbox session is already in use.",
            &sandbox_error_csp(state.app_origin.as_ref()),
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

/// `GET/HEAD /preview/{token}` — the artifact's own file.
async fn preview_entry(
    State(state): State<SandboxState>,
    AxumPath(token): AxumPath<String>,
    method: Method,
) -> Response {
    preview_response(&state, token, None, method == Method::HEAD)
}

/// `GET/HEAD /preview/{token}/{path}` — a sibling file under the artifact's
/// parent directory.
async fn preview_file(
    State(state): State<SandboxState>,
    AxumPath((token, path)): AxumPath<(String, String)>,
    method: Method,
) -> Response {
    // A trailing slash (`/preview/<token>/`) addresses the artifact's own
    // file, exactly like the URL the token route returns.
    let path = if path.is_empty() {
        None
    } else {
        Some(path.as_str())
    };
    preview_response(&state, token, path, method == Method::HEAD)
}

fn preview_response(
    state: &SandboxState,
    token: String,
    path: Option<&str>,
    head: bool,
) -> Response {
    let csp = state.previews.csp();
    let mut response = match state.previews.serve(&token, path) {
        PreviewLookup::NotFound => sandbox_response(
            StatusCode::NOT_FOUND,
            "text/plain; charset=utf-8",
            "Preview not found.",
            &csp,
        ),
        PreviewLookup::TooLarge => sandbox_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "text/plain; charset=utf-8",
            "Preview file is too large.",
            &csp,
        ),
        PreviewLookup::Found {
            bytes,
            media_type,
            download,
        } => {
            let length = bytes.len();
            let body = if head {
                Body::empty()
            } else {
                Body::from(bytes)
            };
            let mut found = Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, media_type)
                .header(header::CONTENT_LENGTH, length)
                .body(body)
                .unwrap_or_else(|_| {
                    sandbox_response(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "text/plain; charset=utf-8",
                        "Preview is unavailable.",
                        &csp,
                    )
                });
            if download {
                found.headers_mut().insert(
                    header::CONTENT_DISPOSITION,
                    HeaderValue::from_static("attachment"),
                );
            }
            found
        }
    };
    // Every preview response carries the exact preview CSP and never a cookie.
    // The CSP is set again (rather than via the middleware's `entry`) because
    // the iframe is sandboxed to an opaque origin and needs the literal
    // preview origin.
    {
        let headers = response.headers_mut();
        if let Ok(value) = HeaderValue::from_str(&csp) {
            headers.insert(header::CONTENT_SECURITY_POLICY, value);
        }
        headers.insert(
            HeaderName::from_static("cross-origin-resource-policy"),
            HeaderValue::from_static("cross-origin"),
        );
        headers
            .entry(header::X_CONTENT_TYPE_OPTIONS)
            .or_insert_with(|| HeaderValue::from_static("nosniff"));
        headers
            .entry(header::REFERRER_POLICY)
            .or_insert_with(|| HeaderValue::from_static("no-referrer"));
        headers
            .entry(header::CACHE_CONTROL)
            .or_insert_with(|| HeaderValue::from_static("no-store"));
    }
    response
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

    /// The base-style helpers in `assets/sandbox.js` are plain JavaScript with
    /// no DOM access, so the browser asset is exercised through Node. Rust owns
    /// the file; Node proves the payload validation and the injected markup.
    /// Node ships with the web toolchain this repository already requires.
    fn base_style_helpers(payload: &str) -> Option<serde_json::Value> {
        let script = r##"
const helpers = require(process.argv[1]);
const style = helpers.baseStyle(JSON.parse(process.argv[2]));
const widget = '<!doctype html><html><head><title>Widget</title></head><body><main>plugin content</main></body></html>';
process.stdout.write(JSON.stringify({
  style: style,
  html: helpers.injectHead(widget, "default-src 'none'; style-src 'unsafe-inline'", style),
  bare: helpers.injectHead('<p>bare widget</p>', "default-src 'none'", style)
}));
"##;
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/sandbox.js");
        let output = std::process::Command::new("node")
            .arg("-e")
            .arg(script)
            .arg(path)
            .arg(payload)
            .output()
            .ok()?;
        assert!(
            output.status.success(),
            "sandbox.js helpers failed under node: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Some(serde_json::from_slice(&output.stdout).expect("node helper output is JSON"))
    }

    #[test]
    fn base_style_uses_validated_colors_and_follows_the_csp_meta() {
        let Some(result) = base_style_helpers(
            r##"{"theme":"dark","colors":{"background":"#0b1622","text":"#eef4f8"}}"##,
        ) else {
            eprintln!("node is unavailable; the sandbox proxy asset could not be exercised");
            return;
        };
        let style = result["style"].as_str().unwrap();
        assert_eq!(
            style,
            ":root { color-scheme: dark; }\nhtml { background: #0b1622; color: #eef4f8; }"
        );
        assert!(!style.contains("@media"));
        // The style must never reset plugin layout or typography.
        for forbidden in ["body", "box-sizing", "font", "line-height", "margin"] {
            assert!(!style.contains(forbidden), "{forbidden} in {style}");
        }

        let html = result["html"].as_str().unwrap();
        let csp = html.find("Content-Security-Policy").unwrap();
        let base = html.find("id=\"eggui-base-style\"").unwrap();
        let title = html.find("<title>Widget</title>").unwrap();
        let plugin = html.find("<main>plugin content</main>").unwrap();
        assert!(csp < base, "the style must follow the CSP meta");
        assert!(base < title, "the style must precede plugin content");
        assert!(title < plugin);
        assert!(html.contains("style-src 'unsafe-inline'"));
        assert_eq!(html.matches("eggui-base-style").count(), 1);

        // A document without <head> still gets the CSP meta and the style in
        // the generated head, in that order.
        let bare = result["bare"].as_str().unwrap();
        assert!(bare.starts_with("<!doctype html><html><head>"));
        let bare_csp = bare.find("Content-Security-Policy").unwrap();
        let bare_base = bare.find("id=\"eggui-base-style\"").unwrap();
        assert!(bare_csp < bare_base);
        assert!(bare_base < bare.find("</head>").unwrap());
        assert!(bare.contains("<p>bare widget</p>"));
    }

    #[test]
    fn base_style_falls_back_to_system_colors_for_malformed_payloads() {
        let payloads = [
            r##"{}"##,
            r##"{"theme":"light"}"##,
            r##"{"theme":"purple","colors":{"background":"#0b1622","text":"#eef4f8"}}"##,
            r##"{"theme":"dark","colors":{"background":"red","text":"#eef4f8"}}"##,
            r##"{"theme":"dark","colors":{"background":"#12345","text":"#eef4f8"}}"##,
            r##"{"theme":"dark","colors":{"background":"#0b1622","text":"rgb(0 0 0)"}}"##,
            r##"{"theme":"dark","colors":null}"##,
        ];
        for payload in payloads {
            let Some(result) = base_style_helpers(payload) else {
                eprintln!("node is unavailable; the sandbox proxy asset could not be exercised");
                return;
            };
            let style = result["style"].as_str().unwrap();
            assert!(
                style.contains(":root { color-scheme: light dark; }"),
                "{payload}"
            );
            assert!(
                style.contains("@media (prefers-color-scheme: dark)"),
                "{payload}"
            );
            assert!(!style.contains("red"), "{payload}");
            assert!(!style.contains("rgb("), "{payload}");
            // Even the fallback sets only html background and color.
            for forbidden in ["body", "box-sizing", "font", "line-height", "margin"] {
                assert!(!style.contains(forbidden), "{forbidden} in {payload}");
            }
        }
    }

    async fn start_test_listener() -> (SocketAddr, SandboxSessions, PreviewRegistry) {
        let sessions = SandboxSessions::new();
        let previews = PreviewRegistry::new(
            "http://127.0.0.1:4175",
            &["http://127.0.0.1:4173".to_owned()],
        );
        let listener = start(
            "127.0.0.1:0".parse().unwrap(),
            sessions.clone(),
            previews.clone(),
            "http://127.0.0.1:4173".to_owned(),
        )
        .await
        .unwrap();
        (listener.addr, sessions, previews)
    }

    fn test_client() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    fn assert_app_origin_frame_ancestors(headers: &axum::http::HeaderMap) {
        let csp = headers
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|value| value.to_str().ok())
            .expect("sandbox error response should carry a CSP");
        assert_eq!(
            csp,
            "default-src 'none'; frame-ancestors http://127.0.0.1:4173"
        );
        assert!(!csp.contains("frame-ancestors 'none'"));
    }

    #[test]
    fn sandbox_headers_default_allows_the_app_origin_and_preserves_existing_csp() {
        let response = sandbox_headers(Response::new(Body::empty()), "http://127.0.0.1:4173");
        assert_app_origin_frame_ancestors(response.headers());

        let mut response = Response::new(Body::empty());
        response.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; frame-ancestors http://widget.example"),
        );
        let response = sandbox_headers(response, "http://127.0.0.1:4173");
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|value| value.to_str().ok()),
            Some("default-src 'none'; frame-ancestors http://widget.example")
        );
    }

    #[tokio::test]
    async fn sandbox_origin_serves_only_three_routes_and_rejects_a_foreign_host() {
        let (addr, _sessions, _previews) = start_test_listener().await;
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
        assert_app_origin_frame_ancestors(rebound.headers());
    }

    #[tokio::test]
    async fn sandbox_page_is_one_session_with_the_session_csp() {
        let (addr, sessions, _previews) = start_test_listener().await;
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
        assert_app_origin_frame_ancestors(second.headers());

        let missing = client
            .get(format!("http://{addr}/sandbox.html?session=missing"))
            .send()
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        assert_app_origin_frame_ancestors(missing.headers());

        let mut expired = descriptor;
        expired.expires_at_ms = now_ms() - 1;
        let token = sessions.create(expired).unwrap();
        let gone = client
            .get(format!("http://{addr}/sandbox.html?session={token}"))
            .send()
            .await
            .unwrap();
        assert_eq!(gone.status(), StatusCode::GONE);
        assert_app_origin_frame_ancestors(gone.headers());
    }

    #[test]
    fn sessions_are_bounded() {
        let sessions = SandboxSessions::new();
        assert_eq!(MAX_SESSIONS, 64);
        for _ in 0..MAX_SESSIONS {
            sessions.create(descriptor()).unwrap();
        }
        assert_eq!(
            sessions.create(descriptor()).unwrap_err(),
            SessionCreateError::Busy
        );
        assert_eq!(sessions.active_tokens(), MAX_SESSIONS);
    }

    #[test]
    fn expired_sessions_are_purged_before_the_cap_is_applied() {
        let sessions = SandboxSessions::new();
        for _ in 1..MAX_SESSIONS {
            sessions.create(descriptor()).unwrap();
        }
        let mut expired = descriptor();
        expired.expires_at_ms = now_ms() - 1;
        // An expired descriptor is inserted as-is; the next create purges it.
        sessions.create(expired).unwrap();
        assert_eq!(sessions.active_tokens(), MAX_SESSIONS);
        // The expired slot is reclaimed by the purge, so this insert succeeds.
        sessions.create(descriptor()).unwrap();
        assert_eq!(sessions.active_tokens(), MAX_SESSIONS);
    }

    #[test]
    fn abandoned_awaiting_sessions_are_evicted_at_the_cap() {
        let sessions = SandboxSessions::new();
        let oldest = sessions.create(descriptor()).unwrap();
        for _ in 1..MAX_SESSIONS {
            sessions.create(descriptor()).unwrap();
        }
        sessions.backdate(&oldest, ABANDONED_AWAITING_MS + 1);
        assert!(sessions.is_awaiting(&oldest));

        let fresh = sessions.create(descriptor()).unwrap();
        assert_ne!(fresh, oldest);
        assert_eq!(sessions.active_tokens(), MAX_SESSIONS);
        assert_eq!(sessions.claim(&oldest), ClaimOutcome::Missing);
    }

    #[test]
    fn recent_awaiting_loads_are_never_evicted() {
        let sessions = SandboxSessions::new();
        let recent = sessions.create(descriptor()).unwrap();
        for _ in 1..MAX_SESSIONS {
            sessions.create(descriptor()).unwrap();
        }
        // Comfortably younger than 30 s: a load still in flight.
        sessions.backdate(&recent, ABANDONED_AWAITING_MS / 2);
        assert_eq!(
            sessions.create(descriptor()).unwrap_err(),
            SessionCreateError::Busy
        );
        assert!(sessions.is_awaiting(&recent));
        assert_eq!(sessions.active_tokens(), MAX_SESSIONS);
    }

    #[test]
    fn active_sessions_are_never_selected_for_eviction() {
        let sessions = SandboxSessions::new();
        let oldest = sessions.create(descriptor()).unwrap();
        for _ in 1..MAX_SESSIONS {
            sessions.create(descriptor()).unwrap();
        }
        sessions.backdate(&oldest, ABANDONED_AWAITING_MS + 1);
        assert!(matches!(sessions.claim(&oldest), ClaimOutcome::Claimed(_)));
        // The only abandoned candidate is now Active; the cap must return busy.
        assert_eq!(
            sessions.create(descriptor()).unwrap_err(),
            SessionCreateError::Busy
        );
        assert_eq!(sessions.active_tokens(), MAX_SESSIONS);
    }

    #[test]
    fn release_frees_a_slot_and_is_bound_to_the_plugin() {
        let sessions = SandboxSessions::new();
        let token = sessions.create(descriptor()).unwrap();
        assert!(!sessions.release("other", &token));
        assert!(sessions.release("local-weather", &token));
        assert!(!sessions.release("local-weather", &token));
        assert_eq!(sessions.claim(&token), ClaimOutcome::Missing);
        sessions.create(descriptor()).unwrap();
        assert_eq!(sessions.active_tokens(), 1);
    }

    #[tokio::test]
    async fn preview_routes_serve_files_with_the_exact_security_headers() {
        let (addr, _sessions, previews) = start_test_listener().await;
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("root");
        std::fs::create_dir_all(root.join("dist")).unwrap();
        std::fs::write(
            root.join("dist/index.html"),
            b"<!doctype html><html><body>game</body></html>",
        )
        .unwrap();
        std::fs::write(root.join("dist/app.js"), b"console.log('ok');").unwrap();
        std::fs::write(root.join("dist/data.xyz"), b"opaque").unwrap();
        let grant = previews
            .create_grant(
                "art_1",
                "ws_1",
                Some("lib_1"),
                Some("att_1"),
                "dist/index.html",
                &root,
            )
            .unwrap();
        let client = test_client();
        let entry = client
            .get(format!("http://{addr}{}", grant.url))
            .send()
            .await
            .unwrap();
        assert_eq!(entry.status(), StatusCode::OK);
        let headers = entry.headers();
        assert_eq!(
            headers
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|value| value.to_str().ok()),
            Some(previews.csp().as_str())
        );
        let csp = previews.csp();
        assert!(csp.contains("frame-ancestors http://127.0.0.1:4173;"));
        assert!(!csp.contains("frame-ancestors *"));
        assert_eq!(
            headers
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|value| value.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            headers
                .get(header::REFERRER_POLICY)
                .and_then(|value| value.to_str().ok()),
            Some("no-referrer")
        );
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(
            headers
                .get(HeaderName::from_static("cross-origin-resource-policy"))
                .and_then(|value| value.to_str().ok()),
            Some("cross-origin")
        );
        assert!(
            !headers.contains_key(header::SET_COOKIE),
            "the preview origin never sets a cookie"
        );
        assert_eq!(
            headers
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("text/html; charset=utf-8")
        );
        let body = entry.text().await.unwrap();
        assert!(body.contains("game"));

        // A sibling is served; an unknown extension becomes a download.
        let script = client
            .get(format!("http://{addr}/preview/{}/app.js", grant.token))
            .send()
            .await
            .unwrap();
        assert_eq!(script.status(), StatusCode::OK);
        assert!(!script.headers().contains_key(header::CONTENT_DISPOSITION));
        let opaque = client
            .get(format!("http://{addr}/preview/{}/data.xyz", grant.token))
            .send()
            .await
            .unwrap();
        assert_eq!(opaque.status(), StatusCode::OK);
        assert_eq!(
            opaque
                .headers()
                .get(header::CONTENT_DISPOSITION)
                .and_then(|value| value.to_str().ok()),
            Some("attachment")
        );

        // HEAD carries the headers and no body.
        let head = client
            .head(format!("http://{addr}{}", grant.url))
            .send()
            .await
            .unwrap();
        assert_eq!(head.status(), StatusCode::OK);
        assert_eq!(
            head.headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|value| value.to_str().ok()),
            Some(previews.csp().as_str())
        );
        assert!(head.bytes().await.unwrap().is_empty());

        // A revoked token is a 404, never a redirect.
        previews.revoke_artifact("art_1");
        let revoked = client
            .get(format!("http://{addr}{}", grant.url))
            .send()
            .await
            .unwrap();
        assert_eq!(revoked.status(), StatusCode::NOT_FOUND);
        assert!(revoked.headers().get(header::LOCATION).is_none());
        assert!(!revoked.headers().contains_key(header::SET_COOKIE));
    }

    #[tokio::test]
    async fn preview_route_rejects_traversal_and_oversized_files() {
        let (addr, _sessions, previews) = start_test_listener().await;
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("root");
        std::fs::create_dir_all(root.join("dist")).unwrap();
        std::fs::write(
            root.join("dist/index.html"),
            b"<!doctype html><html></html>",
        )
        .unwrap();
        std::fs::write(root.join("secret.txt"), b"outside").unwrap();
        let big = std::fs::File::create(root.join("dist/big.bin")).unwrap();
        big.set_len(crate::coding::MAX_PREVIEW_BYTES + 1).unwrap();
        drop(big);
        let grant = previews
            .create_grant("art_1", "ws_1", None, None, "dist/index.html", &root)
            .unwrap();
        let client = test_client();
        let escaped = client
            .get(format!(
                "http://{addr}/preview/{}/..%2Fsecret.txt",
                grant.token
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(escaped.status(), StatusCode::NOT_FOUND);
        let too_large = client
            .get(format!("http://{addr}/preview/{}/big.bin", grant.token))
            .send()
            .await
            .unwrap();
        assert_eq!(too_large.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert!(!too_large.headers().contains_key(header::SET_COOKIE));
    }
}
